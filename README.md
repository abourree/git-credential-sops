# git-credential-sops

A read-only Git credential helper that serves credentials from files decrypted by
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

## Build and test

The Rust application has no third-party dependencies:

```bash
cargo test
cargo build --release
```

The Nix flake exports the executable as `packages.x86_64-linux.default`.
