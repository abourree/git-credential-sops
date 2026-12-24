mod cargo;
mod docker;
mod go;

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

pub fn run() -> Result<(), String> {
    if env::args().nth(1).as_deref() == Some("--cargo-plugin") {
        return cargo::run(io::stdin().lock(), &mut io::stdout().lock());
    }
    if env::args().skip(1).any(|arg| arg == "--go") {
        // After a failed request Go also sends the HTTP response, which is not needed.
        let result = go::run(env::args().skip(1), &mut io::stdout().lock());
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        return result;
    }

    if env::args().skip(1).any(|arg| arg == "--docker") {
        return docker::run(
            env::args().skip(1),
            &mut io::stdin().lock(),
            &mut io::stdout().lock(),
        );
    }

    let (action, secret_name, allow_http) = parse_args()?;

    match action.as_str() {
        "get" => get_credentials(
            &mut io::stdin().lock(),
            &mut io::stdout().lock(),
            secret_name.as_deref(),
            allow_http,
        ),
        "store" | "erase" => {
            // SOPS is the source of truth. Git's notifications must not write
            // credentials into the encrypted secret paths or another file.
            io::copy(&mut io::stdin().lock(), &mut io::sink())
                .map(|_| ())
                .map_err(|_| "could not read credential request".to_owned())
        }
        _ => Err("expected one of: get, store, erase".to_owned()),
    }
}

fn parse_args() -> Result<(String, Option<String>, bool), String> {
    let mut action = None;
    let mut secret_name = None;
    let mut allow_http = false;

    for arg in env::args().skip(1) {
        if let Some(name) = arg.strip_prefix("--secret=") {
            if secret_name.replace(name.to_owned()).is_some() {
                return Err("--secret may only be specified once".to_owned());
            }
        } else if arg == "--allow-http" {
            allow_http = true;
        } else if matches!(arg.as_str(), "get" | "store" | "erase") {
            if action.replace(arg).is_some() {
                return Err("expected one operation: get, store, or erase".to_owned());
            }
        } else {
            return Err(
                "expected --secret=NAME [--allow-http] followed by get, store, or erase".to_owned(),
            );
        }
    }

    let action = action.ok_or_else(|| "expected one of: get, store, erase".to_owned())?;
    Ok((action, secret_name, allow_http))
}

fn get_credentials(
    input: &mut impl BufRead,
    output: &mut impl Write,
    secret_name: Option<&str>,
    allow_http: bool,
) -> Result<(), String> {
    let request =
        read_request(input).map_err(|_| "could not read credential request".to_owned())?;

    // Plain HTTP is opt-in: Git uses it to ask for HTTP proxy credentials.
    if !request.get("protocol").is_some_and(|protocol| {
        protocol.eq_ignore_ascii_case("https")
            || (allow_http && protocol.eq_ignore_ascii_case("http"))
    }) {
        return Ok(());
    }

    if request.get("host").is_none_or(|host| host.is_empty()) {
        return Ok(());
    }

    let secret_name =
        secret_name.ok_or_else(|| "missing required --secret=NAME helper option".to_owned())?;
    // Empty SOPS values are useful while a new account is being configured;
    // leave Git to its next helper or interactive prompt until it is filled.
    let Some(password) = read_secret(secret_name).map_err(SecretError::into_message)? else {
        return Ok(());
    };

    writeln!(output, "password={password}")
        .and_then(|_| writeln!(output))
        .map_err(|_| "could not write credential response".to_owned())
}

pub(crate) enum SecretError {
    Missing(String),
    Invalid(String),
}

impl SecretError {
    fn into_message(self) -> String {
        match self {
            Self::Missing(message) | Self::Invalid(message) => message,
        }
    }
}

/// Reads a secret without its final line break; `None` if it is empty.
pub(crate) fn read_secret(name: &str) -> Result<Option<String>, SecretError> {
    let secret_file = secret_path(name).map_err(SecretError::Invalid)?;

    let secret = fs::read_to_string(&secret_file).map_err(|error| {
        let message = format!(
            "could not read configured secret at {}",
            secret_file.display()
        );
        if error.kind() == io::ErrorKind::NotFound {
            SecretError::Missing(message)
        } else {
            SecretError::Invalid(message)
        }
    })?;
    let value = secret.trim_end_matches(['\r', '\n']);

    if value.contains(['\r', '\n']) {
        return Err(SecretError::Invalid(
            "configured secret contains a line break".to_owned(),
        ));
    }
    Ok((!value.is_empty()).then(|| value.to_owned()))
}

fn secret_path(name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\r', '\n']) {
        return Err("secret name must be a single file name".to_owned());
    }

    let config_home = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| "neither XDG_CONFIG_HOME nor HOME is set".to_owned())?;

    Ok(config_home.join("sops-nix/secrets").join(name))
}

fn read_request(input: &mut impl BufRead) -> io::Result<HashMap<String, String>> {
    let mut fields = HashMap::new();
    let mut line = String::new();

    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 || line == "\n" || line == "\r\n" {
            break;
        }

        if let Some((key, value)) = line.trim_end_matches(['\r', '\n']).split_once('=') {
            fields.insert(key.to_owned(), value.to_owned());
        }
    }

    Ok(fields)
}

/// Value of an HTTP `Authorization` header for Basic authentication.
pub(crate) fn basic_auth(username: &str, password: &str) -> Result<String, String> {
    if username.contains(':') {
        return Err("the username of Basic authentication cannot contain ':'".to_owned());
    }
    Ok(format!(
        "Basic {}",
        base64(format!("{username}:{password}").as_bytes())
    ))
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);

    for chunk in bytes.chunks(3) {
        let mut block = [0u8; 4];
        block[1..=chunk.len()].copy_from_slice(chunk);
        let value = u32::from_be_bytes(block);
        for position in 0..4 {
            if position <= chunk.len() {
                let index = (value >> (18 - 6 * position)) & 0x3f;
                encoded.push(char::from(ALPHABET[index as usize]));
            } else {
                encoded.push('=');
            }
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_matches_the_rfc_4648_vectors() {
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(input.as_bytes()), expected, "input={input:?}");
        }
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
    }
}
