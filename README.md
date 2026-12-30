# git-credential-sops

A read-only Git credential helper, Cargo credential provider, Go `GOAUTH`
command and Docker credential helper that serves credentials from files decrypted by
SOPS-nix. It does not decrypt SOPS files itself and never writes credentials to
`~/.git-credentials`.

## Git credential protocol

Git invokes the helper with `get`, `store`, or `erase`:

- `get` reads the request from standard input and, for HTTPS with a host (or
  HTTP with `--allow-http`),
  returns the configured SOPS-nix secret as `password`. Git supplies `username`
  from its normal credential configuration.
- `store` and `erase` consume their request and exit successfully without
  modifying anything. SOPS remains the source of truth; rotate or revoke a token
  by updating the encrypted SOPS file and activating the configuration.
- Empty secrets return no credentials.

The helper never writes credential values to its logs. Secret contents are read
only for HTTPS `get` requests with a host (or HTTP ones with `--allow-http`) and
are sent to Git over the credential
helper protocol's standard output.

## Git configuration

Configure the helper and secret name for a credential URL. Git's URL matching
selects this section for the host, and Git appends the operation (`get`,
`store`, or `erase`) after the configured helper arguments:

```text
[credential "https://github.com"]
    username = example-user
    helper = sops --secret=git-github-token
```

The `sops` helper name resolves to `git-credential-sops` in `PATH`. `username` is
Git's standard credential option; `--secret=NAME` tells this helper which
decrypted secret to read. The secret file is
`${XDG_CONFIG_HOME:-$HOME/.config}/sops-nix/secrets/NAME`, so configure only its
filename, not an absolute path. The name must be a single filename, not a path.

Each SOPS secret file contains only the corresponding raw token.

## HTTP proxy credentials

For a proxy such as `http://proxy.example.test:8080`, Git asks for credentials
with `protocol=http`, which the helper ignores unless `--allow-http` is given:

```text
[credential "http://proxy.example.test:8080"]
    username = example-user
    helper = sops --secret=git-proxy-token --allow-http
```

The password then travels unencrypted to the proxy. Use this option only in a
URL-specific `credential` section, never in a global helper.

## Cargo credential provider

The same binary is a Cargo
[credential provider](https://doc.rust-lang.org/cargo/reference/credential-provider-protocol.html):

```toml
[registries.example]
index = "sparse+https://registry.example.test/index/"
credential-provider = ["git-credential-sops", "--username=example-user", "--secret=registry-password"]
```

Cargo starts it with `--cargo-plugin` and passes the two options in its JSON
requests. For `get`, the token is `Basic base64(user:secret)`, kept in memory for
one Cargo command. A missing or empty secret is reported as `not-found`.
`login` and `logout` are not supported. Cargo only asks for a token to download
from registries whose index requires authentication (`auth-required`).

## Go `GOAUTH` command

With `--go`, the binary is a `GOAUTH` command (`go help goauth`). Declare one
command per URL, separated by `;`:

```bash
GOAUTH="git-credential-sops --go --url=https://proxy.example.test --username=example-user --secret=go-proxy-password"
```

It answers with a Basic `Authorization` header for that HTTPS URL and everything
below it. When Go runs it again with a failing URL outside of `--url`, or when
the secret is missing or empty, it prints nothing.

## Docker credential helper

With `--docker`, the binary follows the Docker credential helper protocol, which
Podman, Skopeo and Buildah also use. That protocol passes no options, so declare
them in a `docker-credential-NAME` wrapper found in `PATH`:

```bash
#!/bin/sh
exec git-credential-sops --docker --server=registry.example.test \
  --username=example-user --secret=registry-password "$@"
```

```json
{ "credHelpers": { "registry.example.test": "NAME" } }
```

`get` and `list` only answer for `--server`. `store` and `erase` fail, so that
`login` and `logout` do not appear to work: edit the SOPS secret instead.

## Build and test

The only third-party dependency is `serde_json`, for the Cargo protocol:

```bash
cargo test
cargo build --release
```

The Nix flake exports the executable as `packages.x86_64-linux.default`.

## License

Copyright (C) 2026 Arnaud BOURRÉE <arnaud.bourree@gmail.com>.

This project is licensed under the GNU General Public License v3.0 only. See
[`LICENSE`](LICENSE) for the full text.
