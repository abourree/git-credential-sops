# git-credential-sops

A read-only Git credential helper that serves credentials from files decrypted by
SOPS-nix. It does not decrypt SOPS files itself and never writes credentials to
`~/.git-credentials`.

## Git credential protocol

Git invokes the helper with `get`, `store`, or `erase`:

- `get` reads the request from standard input, selects an exact HTTPS host from
  the account mapping, reads that account's SOPS-nix secret file, and returns
  `username` and `password` fields to Git.
- `store` and `erase` consume their request and exit successfully without
  modifying anything. SOPS remains the source of truth; rotate or revoke a token
  by updating the encrypted SOPS file and activating the configuration.
- Unknown hosts and empty secrets return no credentials.

The helper never writes credential values to its logs. Secret contents are read
only for a matching `get` request and are sent to Git over the credential helper
protocol's standard output.

## Account mapping

The helper reads a non-secret, tab-separated file from
`${XDG_CONFIG_HOME:-$HOME/.config}/git-credential-sops/accounts.tsv`. Each
non-empty line has these three fields:

```text
host<TAB>username<TAB>absolute-secret-file-path
```

For example, using fake values only:

```text
github.com<TAB>example-user<TAB>/home/example/.config/sops-nix/secrets/git-github-token
gitlab.example.com<TAB>example-user<TAB>/home/example/.config/sops-nix/secrets/git-gitlab-token
```

The NixOS/Home Manager configuration should generate these paths from
`config.sops.secrets.<name>.path`; do not hard-code the runtime directory ID.
Each SOPS secret file contains only the corresponding raw token. Usernames and
host mappings are non-secret configuration.

`GIT_CREDENTIAL_SOPS_CONFIG` can override the default mapping-file path, which
is useful for tests and standalone installations.

## Build and test

The Rust application has no third-party dependencies:

```bash
cargo test
cargo build --release
```

The Nix flake exports the executable as `packages.x86_64-linux.default`.
