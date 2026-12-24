# Repository guidance

- This is one Rust package, not a workspace. `src/lib.rs` implements the credential protocol and `src/main.rs` is the thin executable entrypoint; integration tests are in `tests/helper.rs`.
- Run `cargo test` for the full suite. To target one integration test, use `cargo test --test helper <test-name>`; these tests execute the built helper binary with temporary config and fake secrets.
- `src/cargo.rs` is the Cargo credential provider mode (first argument `--cargo-plugin`); its options come from the JSON `args`, and it shares secret reading with the Git mode.
- `src/go.rs` is the Go `GOAUTH` mode (`--go`), one command per `--url`; Basic authentication is shared with the Cargo mode.
- `src/docker.rs` is the Docker credential helper mode (`--docker`), configured by a `docker-credential-*` wrapper; unlike Git's, its `store` and `erase` fail.
- The helper is deliberately read-only: `store` and `erase` must consume requests without writing. Git appends the action after configured helper arguments, so parse `--secret=NAME` before `get`/`store`/`erase`; scope the helper with a URL-specific `credential` section. `get` reads only HTTPS requests with a host (plus HTTP ones when `--allow-http` is given, for proxy credentials), from `$XDG_CONFIG_HOME/sops-nix/secrets/` (fallback `$HOME/.config/sops-nix/secrets/`). Never log secret contents.
- Build the Nix package with `nix build`; `flake.nix` currently exports only `packages.x86_64-linux.default`.
