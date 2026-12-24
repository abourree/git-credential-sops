//! Cargo credential provider, protocol version 1.
//!
//! Cargo starts the provider with `--cargo-plugin`, then exchanges one JSON
//! object per line. The arguments of the `credential-provider` setting arrive
//! in the `args` field of each request.
//! <https://doc.rust-lang.org/cargo/reference/credential-provider-protocol.html>

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::{SecretError, read_secret};

pub(crate) fn run(input: impl BufRead, output: &mut impl Write) -> Result<(), String> {
    send(output, &json!({ "v": [1] }))?;

    for line in input.lines() {
        let line = line.map_err(|_| "could not read Cargo request".to_owned())?;
        send(output, &respond(&line))?;
    }
    Ok(())
}

fn send(output: &mut impl Write, message: &Value) -> Result<(), String> {
    writeln!(output, "{message}")
        .and_then(|_| output.flush())
        .map_err(|_| "could not write Cargo response".to_owned())
}

fn respond(line: &str) -> Value {
    let Ok(request) = serde_json::from_str::<Value>(line) else {
        return failure("invalid JSON request");
    };
    if request["v"] != 1 {
        return failure("unsupported protocol version");
    }

    match request["kind"].as_str() {
        Some("get") => get(&request["args"]),
        // Read-only: SOPS is the source of truth, so no `login` or `logout`.
        _ => json!({ "Err": { "kind": "operation-not-supported" } }),
    }
}

fn get(args: &Value) -> Value {
    let (username, secret_name) = match parse_args(args) {
        Ok(parsed) => parsed,
        Err(message) => return failure(&message),
    };

    match read_secret(&secret_name) {
        Ok(Some(password)) => json!({
            "Ok": {
                "kind": "get",
                "token": format!("Basic {}", base64(format!("{username}:{password}").as_bytes())),
                "cache": "session",
                "operation_independent": true,
            }
        }),
        Ok(None) | Err(SecretError::Missing(_)) => json!({ "Err": { "kind": "not-found" } }),
        Err(SecretError::Invalid(message)) => failure(&message),
    }
}

fn parse_args(args: &Value) -> Result<(String, String), String> {
    const USAGE: &str = "expected --username=NAME and --secret=NAME";
    let mut username = None;
    let mut secret_name = None;

    for arg in args.as_array().ok_or(USAGE)? {
        let arg = arg.as_str().ok_or(USAGE)?;
        let (slot, value) = if let Some(value) = arg.strip_prefix("--username=") {
            (&mut username, value)
        } else if let Some(value) = arg.strip_prefix("--secret=") {
            (&mut secret_name, value)
        } else {
            return Err(USAGE.to_owned());
        };
        if value.is_empty() || slot.replace(value.to_owned()).is_some() {
            return Err(USAGE.to_owned());
        }
    }

    let (username, secret_name) = username.zip(secret_name).ok_or(USAGE)?;
    if username.contains(':') {
        return Err("the username of Basic authentication cannot contain ':'".to_owned());
    }
    Ok((username, secret_name))
}

fn failure(message: &str) -> Value {
    json!({ "Err": { "kind": "other", "message": message, "caused-by": [] } })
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
