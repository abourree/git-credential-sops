fn main() {
    if let Err(error) = git_credential_sops::run() {
        eprintln!("git-credential-sops: {error}");
        std::process::exit(1);
    }
}
