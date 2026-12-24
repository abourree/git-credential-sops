//! Go `GOAUTH` command (see `go help goauth`).
//!
//! Each configured command serves one URL. Go runs it without further argument
//! before its first request, and again with the failing URL after a `4xx`.

use std::io::Write;

use crate::{SecretError, basic_auth, read_secret};

const USAGE: &str = "expected --go --url=https://... --username=NAME --secret=NAME";

pub(crate) fn run(
    args: impl Iterator<Item = String>,
    output: &mut impl Write,
) -> Result<(), String> {
    let mut url = None;
    let mut username = None;
    let mut secret_name = None;
    let mut requested = None;

    for arg in args.filter(|arg| arg != "--go") {
        let (slot, value) = if let Some(value) = arg.strip_prefix("--url=") {
            (&mut url, value)
        } else if let Some(value) = arg.strip_prefix("--username=") {
            (&mut username, value)
        } else if let Some(value) = arg.strip_prefix("--secret=") {
            (&mut secret_name, value)
        } else if arg.starts_with("https://") {
            (&mut requested, arg.as_str())
        } else {
            return Err(USAGE.to_owned());
        };
        if value.is_empty() || slot.replace(value.to_owned()).is_some() {
            return Err(USAGE.to_owned());
        }
    }

    let (Some(url), Some(username), Some(secret_name)) = (url, username, secret_name) else {
        return Err(USAGE.to_owned());
    };
    if !url.starts_with("https://") {
        return Err(USAGE.to_owned());
    }
    if requested.is_some_and(|requested| !is_within(&requested, &url)) {
        return Ok(());
    }

    // Without a secret, stay silent: Go then goes on without credentials.
    let password = match read_secret(&secret_name) {
        Ok(Some(password)) => password,
        Ok(None) | Err(SecretError::Missing(_)) => return Ok(()),
        Err(SecretError::Invalid(message)) => return Err(message),
    };

    let token = basic_auth(&username, &password)?;
    write!(output, "{url}\n\nAuthorization: {token}\n\n")
        .map_err(|_| "could not write GOAUTH response".to_owned())
}

/// Whether `requested` is `url` or below it, on whole path segments.
fn is_within(requested: &str, url: &str) -> bool {
    requested
        .strip_prefix(url.trim_end_matches('/'))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}
