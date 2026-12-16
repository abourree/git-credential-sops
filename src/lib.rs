use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
struct Account {
    host: String,
    username: String,
    secret_file: PathBuf,
}

pub fn run() -> Result<(), String> {
    let action = env::args()
        .nth(1)
        .ok_or_else(|| "expected one of: get, store, erase".to_owned())?;

    match action.as_str() {
        "get" => get_credentials(&mut io::stdin().lock(), &mut io::stdout().lock()),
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

fn get_credentials(input: &mut impl BufRead, output: &mut impl Write) -> Result<(), String> {
    let request =
        read_request(input).map_err(|_| "could not read credential request".to_owned())?;

    if !request
        .get("protocol")
        .is_some_and(|protocol| protocol.eq_ignore_ascii_case("https"))
    {
        return Ok(());
    }

    let Some(host) = request.get("host") else {
        return Ok(());
    };

    let config_path = config_path()?;
    let accounts = read_accounts(&config_path)?;
    let Some(account) = accounts
        .iter()
        .find(|account| account.host.eq_ignore_ascii_case(host))
    else {
        return Ok(());
    };

    let secret = fs::read_to_string(&account.secret_file).map_err(|_| {
        format!(
            "could not read the configured secret for host {}",
            account.host
        )
    })?;
    let password = secret.trim_end_matches(['\r', '\n']);

    // Empty SOPS values are useful while a new account is being configured;
    // leave Git to its next helper or interactive prompt until it is filled.
    if password.is_empty() {
        return Ok(());
    }
    if password.contains(['\r', '\n']) || account.username.contains(['\r', '\n']) {
        return Err(format!(
            "credential for host {} contains a line break",
            account.host
        ));
    }

    writeln!(output, "username={}", account.username)
        .and_then(|_| writeln!(output, "password={password}"))
        .and_then(|_| writeln!(output))
        .map_err(|_| "could not write credential response".to_owned())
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

fn config_path() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("GIT_CREDENTIAL_SOPS_CONFIG") {
        return Ok(PathBuf::from(path));
    }

    let config_home = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| {
            "neither GIT_CREDENTIAL_SOPS_CONFIG, XDG_CONFIG_HOME nor HOME is set".to_owned()
        })?;

    Ok(config_home.join("git-credential-sops/accounts.tsv"))
}

fn read_accounts(path: &Path) -> Result<Vec<Account>, String> {
    let contents = fs::read_to_string(path)
        .map_err(|_| format!("could not read account mapping at {}", path.display()))?;
    let mut accounts = Vec::new();
    let mut hosts = HashSet::new();

    for (index, line) in contents.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let mut fields = line.splitn(3, '\t');
        let host = fields.next().unwrap_or_default();
        let username = fields.next().unwrap_or_default();
        let secret_file = fields.next().unwrap_or_default();

        if host.is_empty()
            || username.is_empty()
            || secret_file.is_empty()
            || host.contains(['\r', '\n'])
            || username.contains(['\r', '\n'])
        {
            return Err(format!(
                "invalid account mapping at {}:{} (expected host<TAB>username<TAB>secret-file)",
                path.display(),
                index + 1
            ));
        }
        if !hosts.insert(host.to_ascii_lowercase()) {
            return Err(format!(
                "duplicate account mapping for host {host} at {}:{}",
                path.display(),
                index + 1
            ));
        }

        accounts.push(Account {
            host: host.to_owned(),
            username: username.to_owned(),
            secret_file: PathBuf::from(secret_file),
        });
    }

    Ok(accounts)
}
