//! Docker credential helper, also used by Podman, Skopeo and Buildah.
//!
//! The protocol passes the operation as an argument and only the registry on
//! standard input, so the options come from a `docker-credential-*` wrapper.

use std::io::{BufRead, Write};

use serde_json::json;

use crate::{SecretError, read_secret};

const USAGE: &str =
    "expected --docker --server=NAME --username=NAME --secret=NAME and get, store, erase or list";
/// Message by which Docker and containers clients recognize a missing entry.
const NOT_FOUND: &str = "credentials not found in native keychain";

pub(crate) fn run(
    args: impl Iterator<Item = String>,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<(), String> {
    let mut server = None;
    let mut username = None;
    let mut secret_name = None;
    let mut action = None;

    for arg in args.filter(|arg| arg != "--docker") {
        let (slot, value) = if let Some(value) = arg.strip_prefix("--server=") {
            (&mut server, value)
        } else if let Some(value) = arg.strip_prefix("--username=") {
            (&mut username, value)
        } else if let Some(value) = arg.strip_prefix("--secret=") {
            (&mut secret_name, value)
        } else if matches!(arg.as_str(), "get" | "store" | "erase" | "list") {
            (&mut action, arg.as_str())
        } else {
            return Err(USAGE.to_owned());
        };
        if value.is_empty() || slot.replace(value.to_owned()).is_some() {
            return Err(USAGE.to_owned());
        }
    }

    let (Some(server), Some(username), Some(secret_name), Some(action)) =
        (server, username, secret_name, action)
    else {
        return Err(USAGE.to_owned());
    };

    let mut request = String::new();
    if action != "list" {
        input
            .read_to_string(&mut request)
            .map_err(|_| "could not read credential request".to_owned())?;
    }
    let password = || match read_secret(&secret_name) {
        Ok(password) => Ok(password),
        Err(SecretError::Missing(_)) => Ok(None),
        Err(SecretError::Invalid(message)) => Err(message),
    };

    let response = match action.as_str() {
        "get" => {
            let password = if request.trim() == server {
                password()?
            } else {
                None
            };
            let Some(password) = password else {
                // The client reads this message on standard output.
                writeln!(output, "{NOT_FOUND}")
                    .map_err(|_| "could not write credential response".to_owned())?;
                return Err(NOT_FOUND.to_owned());
            };
            json!({ "ServerURL": server, "Username": username, "Secret": password })
        }
        "list" => match password()? {
            Some(_) => json!({ server: username }),
            None => json!({}),
        },
        // `login` and `logout` must not look successful: SOPS is the source of truth.
        _ => return Err("read-only helper: edit the SOPS secret instead".to_owned()),
    };

    writeln!(output, "{response}").map_err(|_| "could not write credential response".to_owned())
}
