//! `gscore-cli control` against a real channel: the connection file is found, the request
//! goes over loopback TCP and the result comes back as JSON.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::PathBuf;
use std::process::{ChildStdin, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gscore_automation::{Link, Reply, token};
use gscore_cli::{CliError, run_cli};
use serde_json::{Value, json};

/// A folder removed when the test ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        // The clock can give two parallel tests the same time; the counter keeps
        // their folders apart.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let unique = format!(
            "gscore-cli-control-{}-{}-{n}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Serves requests on `link` until `stop`, echoing their parameters; a `boom` method fails
/// the way the app fails one.
fn serve(link: Link, stop: Arc<AtomicBool>) {
    let started = Instant::now();
    while !stop.load(Ordering::Relaxed) && started.elapsed() < Duration::from_secs(30) {
        match link.try_recv() {
            Some(inbound) => {
                let reply = if inbound.request.method == "boom" {
                    Reply::failed(inbound.request.id, "no-song", "no song is open")
                } else {
                    Reply::ok(inbound.request.id, inbound.request.params.clone())
                };
                inbound.answer(reply);
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

fn channel() -> (Link, Arc<AtomicBool>, TempDir, PathBuf) {
    let link = Link::start("127.0.0.1:0".parse().unwrap(), token::generate(), "test").unwrap();
    let dir = TempDir::new();
    let path = dir.0.join("control.json");
    let stop = Arc::new(AtomicBool::new(false));
    gscore_automation::connection::write(&path, &link.connection(std::process::id(), "test"))
        .unwrap();
    (link, stop, dir, path)
}

#[test]
fn a_connection_file_finds_the_app_and_prints_the_result() {
    let (link, stop, _dir, path) = channel();
    let server_stop = Arc::clone(&stop);
    let server = std::thread::spawn(move || serve(link, server_stop));
    let path_text = path.to_str().unwrap();
    let out = run_cli([
        "control",
        "echo",
        "--params",
        "{\"measure\": 11}",
        "--connection",
        path_text,
    ])
    .unwrap();
    let value: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value, json!({"measure": 11}));
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

#[test]
fn an_explicit_address_and_token_work_too() {
    let (link, stop, _dir, _path) = channel();
    let addr = link.addr().to_string();
    let secret = link.token().to_owned();
    let server_stop = Arc::clone(&stop);
    let server = std::thread::spawn(move || serve(link, server_stop));
    let out = run_cli([
        "control",
        "ping",
        "--addr",
        addr.as_str(),
        "--token",
        secret.as_str(),
    ])
    .unwrap();
    assert_eq!(out.trim(), "{}");
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

#[test]
fn an_app_error_is_a_failure_with_its_reason() {
    let (link, stop, _dir, path) = channel();
    let server_stop = Arc::clone(&stop);
    let server = std::thread::spawn(move || serve(link, server_stop));
    let error = run_cli(["control", "boom", "--connection", path.to_str().unwrap()]).unwrap_err();
    assert!(matches!(error, CliError::Failed(ref m) if m.contains("no song is open")));
    assert_eq!(error.exit_code(), 1);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

#[test]
fn bad_parameters_and_half_an_address_are_usage_errors() {
    let (_link, stop, _dir, path) = channel();
    let error = run_cli([
        "control",
        "echo",
        "--params",
        "not json",
        "--connection",
        path.to_str().unwrap(),
    ])
    .unwrap_err();
    assert!(matches!(error, CliError::Usage(_)), "{error:?}");
    assert_eq!(error.exit_code(), 2);

    let error = run_cli(["control", "echo", "--addr", "127.0.0.1:9"]).unwrap_err();
    assert!(matches!(error, CliError::Usage(_)), "{error:?}");
    let error = run_cli([
        "control",
        "echo",
        "--params",
        "[1, 2]",
        "--connection",
        path.to_str().unwrap(),
    ])
    .unwrap_err();
    assert!(matches!(error, CliError::Usage(_)), "{error:?}");
    stop.store(true, Ordering::Relaxed);
}

#[test]
fn a_missing_connection_file_says_to_start_the_app() {
    let dir = TempDir::new();
    let missing = dir.0.join("no.json");
    let error = run_cli([
        "control",
        "app.state",
        "--connection",
        missing.to_str().unwrap(),
    ])
    .unwrap_err();
    assert!(
        matches!(error, CliError::Failed(ref m) if m.contains("--control")),
        "{error:?}"
    );
}

#[test]
fn the_mcp_server_answers_initialize_list_and_tool_calls_on_stdout_only() {
    let (link, stop, _dir, path) = channel();
    let server_stop = Arc::clone(&stop);
    let server = std::thread::spawn(move || serve(link, server_stop));
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_gscore-cli"))
        .args(["mcp", "--connection", path.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input: ChildStdin = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let send = |input: &mut ChildStdin, line: &str| {
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
    };
    let mut read = || {
        let mut line = String::new();
        assert!(output.read_line(&mut line).unwrap() > 0, "stdout closed");
        serde_json::from_str::<Value>(&line).unwrap_or_else(|e| panic!("{e}: {line}"))
    };

    send(
        &mut input,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
    );
    let init = read();
    assert_eq!(init["result"]["serverInfo"]["name"], "guitarscore");
    assert!(init["result"]["capabilities"]["tools"].is_object());

    // A notification is not answered: the next line is the tools list.
    send(
        &mut input,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    );
    send(
        &mut input,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    );
    let list = read();
    assert_eq!(list["id"], 2);
    assert!(list["result"]["tools"].as_array().unwrap().len() >= 8);

    send(
        &mut input,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"guitarscore_state","arguments":{}}}"#,
    );
    let call = read();
    assert_eq!(call["id"], 3);
    assert_eq!(call["result"]["isError"], false);
    assert_eq!(call["result"]["content"][0]["text"], "{}");

    // An unknown tool is an error response, not a crash.
    send(
        &mut input,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"guitarscore_nope","arguments":{}}}"#,
    );
    let error = read();
    assert_eq!(error["error"]["code"], -32602);

    drop(input);
    assert!(child.wait().unwrap().success());
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}
