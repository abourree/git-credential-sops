use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after the Unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "git-credential-sops-test-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_helper(action: &str, config: &Path, input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_git-credential-sops"))
        .arg(action)
        .env("GIT_CREDENTIAL_SOPS_CONFIG", config)
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start credential helper");

    child
        .stdin
        .take()
        .expect("child stdin")
        .write_all(input.as_bytes())
        .expect("write credential request");
    child
        .wait_with_output()
        .expect("wait for credential helper")
}

fn write_account_mapping(dir: &Path, host: &str, username: &str, secret_file: &Path) -> PathBuf {
    let config = dir.join("accounts.tsv");
    fs::write(
        &config,
        format!("{host}\t{username}\t{}\n", secret_file.display()),
    )
    .expect("write account mapping");
    config
}

#[test]
fn get_returns_the_secret_for_the_matching_https_host() {
    let dir = TestDir::new();
    let secret = dir.path().join("github-token");
    fs::write(&secret, "test-token-123\n").expect("write fake secret");
    let config = write_account_mapping(dir.path(), "github.com", "test-user", &secret);

    let output = run_helper(
        "get",
        &config,
        "protocol=https\nhost=github.com\npath=owner/repo.git\n\n",
    );

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).expect("UTF-8 output"),
        "username=test-user\npassword=test-token-123\n\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn get_does_not_return_credentials_for_an_unknown_host() {
    let dir = TestDir::new();
    let secret = dir.path().join("github-token");
    fs::write(&secret, "test-token-123\n").expect("write fake secret");
    let config = write_account_mapping(dir.path(), "github.com", "test-user", &secret);

    let output = run_helper("get", &config, "protocol=https\nhost=example.com\n\n");

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
}

#[test]
fn get_does_not_return_credentials_over_http() {
    let dir = TestDir::new();
    let secret = dir.path().join("github-token");
    fs::write(&secret, "test-token-123\n").expect("write fake secret");
    let config = write_account_mapping(dir.path(), "github.com", "test-user", &secret);

    let output = run_helper("get", &config, "protocol=http\nhost=github.com\n\n");

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
}

#[test]
fn store_and_erase_never_modify_sops_secret_files() {
    let dir = TestDir::new();
    let secret = dir.path().join("github-token");
    fs::write(&secret, "test-token-123\n").expect("write fake secret");
    let config = write_account_mapping(dir.path(), "github.com", "test-user", &secret);
    let request = "protocol=https\nhost=github.com\nusername=test-user\npassword=other-token\n\n";

    for action in ["store", "erase"] {
        let output = run_helper(action, &config, request);
        assert!(output.status.success());
        assert!(output.stdout.is_empty());
        assert_eq!(
            fs::read_to_string(&secret).expect("read fake secret"),
            "test-token-123\n"
        );
    }
}

#[test]
fn empty_sops_secret_returns_no_credentials() {
    let dir = TestDir::new();
    let secret = dir.path().join("github-token");
    fs::write(&secret, "\n").expect("write empty fake secret");
    let config = write_account_mapping(dir.path(), "github.com", "test-user", &secret);

    let output = run_helper("get", &config, "protocol=https\nhost=github.com\n\n");

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
}
