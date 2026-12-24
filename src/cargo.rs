//! Cargo credential provider, protocol version 1.
//!
//! Cargo starts the provider with `--cargo-plugin`, then exchanges one JSON
//! object per line. The arguments of the `credential-provider` setting arrive
//! in the `args` field of each request.
//! <https://doc.rust-lang.org/cargo/reference/credential-provider-protocol.html>

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::{SecretError, basic_auth, read_secret};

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
        Ok(Some(password)) => match basic_auth(&username, &password) {
            Ok(token) => json!({
                "Ok": {
                    "kind": "get",
                    "token": token,
                    "cache": "session",
                    "operation_independent": true,
                }
            }),
            Err(message) => failure(&message),
        },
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

    Ok(username.zip(secret_name).ok_or(USAGE)?)
}

fn failure(message: &str) -> Value {
    json!({ "Err": { "kind": "other", "message": message, "caused-by": [] } })
}
