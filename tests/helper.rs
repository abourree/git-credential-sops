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

fn run_helper(action: &str, config_home: &Path, secret_name: Option<&str>, input: &str) -> Output {
    run_helper_with_flags(&[], action, config_home, secret_name, input)
}

fn run_helper_with_flags(
    flags: &[&str],
    action: &str,
    config_home: &Path,
    secret_name: Option<&str>,
    input: &str,
) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_git-credential-sops"));
    command.args(flags);
    if let Some(secret_name) = secret_name {
        command.arg(format!("--secret={secret_name}"));
    }

    let mut child = command
        .arg(action)
        .env("XDG_CONFIG_HOME", config_home)
        .env_remove("HOME")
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

fn write_secret(config_home: &Path, name: &str, contents: &str) -> PathBuf {
    let secret = config_home.join("sops-nix/secrets").join(name);
    fs::create_dir_all(secret.parent().expect("secret parent directory"))
        .expect("create secret directory");
    fs::write(&secret, contents).expect("write fake secret");
    secret
}

#[test]
fn get_returns_the_secret_for_an_https_request() {
    let dir = TestDir::new();
    write_secret(dir.path(), "github-token", "test-token-123\n");

    let output = run_helper(
        "get",
        dir.path(),
        Some("github-token"),
        "protocol=https\nhost=github.com\nusername=test-user\npath=owner/repo.git\n\n",
    );

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).expect("UTF-8 output"),
        "password=test-token-123\n\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn get_does_not_read_a_secret_for_http_or_a_missing_host() {
    let dir = TestDir::new();

    let http = run_helper(
        "get",
        dir.path(),
        Some("missing-secret"),
        "protocol=http\nhost=github.com\n\n",
    );
    assert!(http.status.success());
    assert!(http.stdout.is_empty());

    let missing_host = run_helper(
        "get",
        dir.path(),
        Some("missing-secret"),
        "protocol=https\n\n",
    );
    assert!(missing_host.status.success());
    assert!(missing_host.stdout.is_empty());
}

#[test]
fn allow_http_serves_http_and_https_requests_only() {
    let dir = TestDir::new();
    write_secret(dir.path(), "proxy-token", "proxy-password\n");

    for (protocol, expected) in [
        ("http", "password=proxy-password\n\n"),
        ("https", "password=proxy-password\n\n"),
        ("ftp", ""),
    ] {
        let output = run_helper_with_flags(
            &["--allow-http"],
            "get",
            dir.path(),
            Some("proxy-token"),
            &format!("protocol={protocol}\nhost=proxy.example.test:8080\n\n"),
        );
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).expect("UTF-8 output"),
            expected,
            "protocol={protocol}"
        );
    }
}

#[test]
fn store_and_erase_never_modify_sops_secret_files() {
    let dir = TestDir::new();
    let secret = write_secret(dir.path(), "github-token", "test-token-123\n");
    let request = "protocol=https\nhost=github.com\nusername=test-user\npassword=other-token\n\n";

    for action in ["store", "erase"] {
        let output = run_helper(action, dir.path(), Some("github-token"), request);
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
    write_secret(dir.path(), "github-token", "\n");

    let output = run_helper(
        "get",
        dir.path(),
        Some("github-token"),
        "protocol=https\nhost=github.com\n\n",
    );

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
}

#[test]
fn secret_name_cannot_escape_the_sops_secrets_directory() {
    let dir = TestDir::new();

    let output = run_helper(
        "get",
        dir.path(),
        Some("../outside-token"),
        "protocol=https\nhost=github.com\n\n",
    );

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("single file name"));
}

#[test]
fn get_requires_a_secret_option_for_https_requests() {
    let dir = TestDir::new();

    let output = run_helper(
        "get",
        dir.path(),
        None,
        "protocol=https\nhost=github.com\n\n",
    );

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--secret=NAME"));
}

fn run_cargo_provider(config_home: &Path, requests: &[&str]) -> Vec<String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_git-credential-sops"))
        .arg("--cargo-plugin")
        .env("XDG_CONFIG_HOME", config_home)
        .env_remove("HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start credential provider");

    let mut stdin = child.stdin.take().expect("child stdin");
    for request in requests {
        writeln!(stdin, "{request}").expect("write Cargo request");
    }
    drop(stdin);

    let output = child.wait_with_output().expect("wait for provider");
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout)
        .expect("UTF-8 output")
        .lines()
        .map(str::to_owned)
        .collect()
}

fn cargo_request(kind: &str, args: &str) -> String {
    format!(
        r#"{{"v":1,"registry":{{"index-url":"sparse+https://example.test/index/","name":"test"}},"kind":"{kind}","args":{args}}}"#
    )
}

const ARGS: &str = r#"["--username=user","--secret=registry-token"]"#;

#[test]
fn cargo_get_returns_a_basic_token() {
    let dir = TestDir::new();
    write_secret(dir.path(), "registry-token", "fake-pass\n");

    let lines = run_cargo_provider(dir.path(), &[&cargo_request("get", ARGS)]);

    assert_eq!(lines[0], r#"{"v":[1]}"#);
    assert_eq!(
        lines[1],
        r#"{"Ok":{"cache":"session","kind":"get","operation_independent":true,"token":"Basic dXNlcjpmYWtlLXBhc3M="}}"#
    );
}

#[test]
fn cargo_reports_a_missing_or_empty_secret_as_not_found() {
    let dir = TestDir::new();
    let request = cargo_request("get", ARGS);
    let not_found = r#"{"Err":{"kind":"not-found"}}"#;

    assert_eq!(run_cargo_provider(dir.path(), &[&request])[1], not_found);
    write_secret(dir.path(), "registry-token", "\n");
    assert_eq!(run_cargo_provider(dir.path(), &[&request])[1], not_found);
}

#[test]
fn cargo_login_and_logout_never_modify_the_secret() {
    let dir = TestDir::new();
    let secret = write_secret(dir.path(), "registry-token", "fake-pass\n");

    let lines = run_cargo_provider(
        dir.path(),
        &[
            &cargo_request("login", ARGS),
            &cargo_request("logout", ARGS),
        ],
    );

    for line in &lines[1..] {
        assert_eq!(line, r#"{"Err":{"kind":"operation-not-supported"}}"#);
    }
    assert_eq!(lines.len(), 3);
    assert_eq!(
        fs::read_to_string(secret).expect("read fake secret"),
        "fake-pass\n"
    );
}

#[test]
fn cargo_rejects_bad_requests_without_leaking_the_secret() {
    let dir = TestDir::new();
    write_secret(dir.path(), "registry-token", "fake-pass\n");

    for request in [
        cargo_request("get", "[]"),
        cargo_request("get", r#"["--secret=registry-token"]"#),
        cargo_request("get", r#"["--username=a:b","--secret=registry-token"]"#),
        cargo_request("get", r#"["--username=user","--secret=../escape"]"#),
        "not json".to_owned(),
        r#"{"v":2,"kind":"get","args":[]}"#.to_owned(),
    ] {
        let lines = run_cargo_provider(dir.path(), &[&request]);
        assert!(
            lines[1].starts_with(r#"{"Err":{"caused-by":[],"kind":"other""#),
            "{request}"
        );
        assert!(!lines[1].contains("fake-pass"));
    }
}

fn run_go(config_home: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "--go",
        "--url=https://proxy.example.test/go",
        "--username=user",
        "--secret=go-token",
    ];
    args.extend_from_slice(extra);
    Command::new(env!("CARGO_BIN_EXE_git-credential-sops"))
        .args(args)
        .env("XDG_CONFIG_HOME", config_home)
        .env_remove("HOME")
        .stdin(Stdio::null())
        .output()
        .expect("run GOAUTH command")
}

const GO_RESPONSE: &str =
    "https://proxy.example.test/go\n\nAuthorization: Basic dXNlcjpmYWtlLXBhc3M=\n\n";

#[test]
fn go_returns_the_header_for_its_url_only() {
    let dir = TestDir::new();
    write_secret(dir.path(), "go-token", "fake-pass\n");

    for (requested, expected) in [
        (None, GO_RESPONSE),
        (Some("https://proxy.example.test/go"), GO_RESPONSE),
        (
            Some("https://proxy.example.test/go/mod/@v/list"),
            GO_RESPONSE,
        ),
        (Some("https://proxy.example.test/gopher"), ""),
        (Some("https://proxy.example.test.evil.test/go"), ""),
        (Some("https://other.example.test/go"), ""),
    ] {
        let extra: Vec<&str> = requested.into_iter().collect();
        let output = run_go(dir.path(), &extra);
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).expect("UTF-8 output"),
            expected,
            "requested={requested:?}"
        );
    }
}

#[test]
fn go_stays_silent_without_a_secret() {
    let dir = TestDir::new();

    for setup in [None, Some("\n")] {
        if let Some(contents) = setup {
            write_secret(dir.path(), "go-token", contents);
        }
        let output = run_go(dir.path(), &[]);
        assert!(output.status.success());
        assert!(output.stdout.is_empty());
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn go_rejects_bad_options() {
    let dir = TestDir::new();
    write_secret(dir.path(), "go-token", "fake-pass\n");

    for extra in [["--url=https://twice.example.test"], ["unexpected"]] {
        let output = run_go(dir.path(), &extra);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }

    let plain_http = Command::new(env!("CARGO_BIN_EXE_git-credential-sops"))
        .args([
            "--go",
            "--url=http://proxy.example.test",
            "--username=user",
            "--secret=go-token",
        ])
        .env("XDG_CONFIG_HOME", dir.path())
        .stdin(Stdio::null())
        .output()
        .expect("run GOAUTH command");
    assert!(!plain_http.status.success());
    assert!(plain_http.stdout.is_empty());
}

fn run_docker(config_home: &Path, action: &str, input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_git-credential-sops"))
        .args([
            "--docker",
            "--server=registry.example.test",
            "--username=user",
            "--secret=docker-token",
            action,
        ])
        .env("XDG_CONFIG_HOME", config_home)
        .env_remove("HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start Docker credential helper");
    child
        .stdin
        .take()
        .expect("child stdin")
        .write_all(input.as_bytes())
        .expect("write registry");
    child.wait_with_output().expect("wait for helper")
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).expect("UTF-8 output")
}

#[test]
fn docker_get_and_list_serve_the_configured_server() {
    let dir = TestDir::new();
    write_secret(dir.path(), "docker-token", "fake \"pass\"\n");

    let get = run_docker(dir.path(), "get", "registry.example.test\n");
    assert!(get.status.success());
    assert_eq!(
        stdout(&get),
        "{\"Secret\":\"fake \\\"pass\\\"\",\"ServerURL\":\"registry.example.test\",\"Username\":\"user\"}\n"
    );

    let list = run_docker(dir.path(), "list", "");
    assert!(list.status.success());
    assert_eq!(stdout(&list), "{\"registry.example.test\":\"user\"}\n");
}

#[test]
fn docker_reports_other_servers_and_missing_secrets_as_not_found() {
    let dir = TestDir::new();
    let not_found = "credentials not found in native keychain\n";

    let missing = run_docker(dir.path(), "get", "registry.example.test");
    assert!(!missing.status.success());
    assert_eq!(stdout(&missing), not_found);
    assert_eq!(stdout(&run_docker(dir.path(), "list", "")), "{}\n");

    write_secret(dir.path(), "docker-token", "fake-pass\n");
    let other = run_docker(dir.path(), "get", "registry.example.test.evil.test");
    assert!(!other.status.success());
    assert_eq!(stdout(&other), not_found);
}

#[test]
fn docker_store_and_erase_fail_without_modifying_the_secret() {
    let dir = TestDir::new();
    let secret = write_secret(dir.path(), "docker-token", "fake-pass\n");

    for action in ["store", "erase"] {
        let output = run_docker(dir.path(), action, "registry.example.test");
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert_eq!(
            fs::read_to_string(&secret).expect("read fake secret"),
            "fake-pass\n"
        );
    }
}
