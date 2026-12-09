//! The stdio server as an AI client runs it: the `deltax-mcp` binary, JSON-RPC lines on its
//! stdin/stdout. Proxy mode against an in-process "app" (engine + controller on a temp data
//! dir), and headless mode with its own engine. Simulated devices only.

mod common;

use common::*;
use serde_json::{json, Value};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

const BIN: &str = env!("CARGO_BIN_EXE_deltax-mcp");

struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Lines<BufReader<ChildStdout>>,
    next_id: u64,
}

impl Server {
    async fn spawn(args: &[&str]) -> Self {
        let mut child = Command::new(BIN)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .expect("server starts");
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut server = Self {
            child,
            stdin,
            stdout,
            next_id: 0,
        };
        let init = server
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": {"name": "stdio-test", "version": "1"},
                }),
            )
            .await;
        assert_eq!(init["result"]["serverInfo"]["name"], "delta-x", "{init}");
        assert!(init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("get_status"));
        server
            .send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await;
        server
    }

    async fn send(&mut self, message: Value) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        stdin
            .write_all(format!("{message}\n").as_bytes())
            .await
            .unwrap();
        stdin.flush().await.unwrap();
    }

    /// One request; returns the whole response (`result` or `error`).
    async fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        let read = async {
            loop {
                let line = self
                    .stdout
                    .next_line()
                    .await
                    .unwrap()
                    .expect("stdout closed: the server must print only JSON-RPC there");
                let message: Value = serde_json::from_str(&line)
                    .unwrap_or_else(|e| panic!("not JSON-RPC on stdout ({e}): {line}"));
                if message["id"] == json!(id) {
                    return message;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(90), read)
            .await
            .expect("answered in time")
    }

    /// `(is_error, text)` of a tool call.
    async fn call(&mut self, tool: &str, args: Value) -> (bool, String) {
        let response = self
            .request("tools/call", json!({"name": tool, "arguments": args}))
            .await;
        let result = &response["result"];
        assert!(result.is_object(), "{tool}: {response}");
        let text = result["content"][0]["text"].as_str().unwrap().to_string();
        (result["isError"] == json!(true), text)
    }

    async fn ok(&mut self, tool: &str, args: Value) -> Value {
        let (failed, text) = self.call(tool, args).await;
        assert!(!failed, "{tool} failed: {text}");
        serde_json::from_str(text.split_once('\n').unwrap().1).unwrap()
    }

    async fn fails(&mut self, tool: &str, args: Value, code: &str) -> String {
        let (failed, text) = self.call(tool, args).await;
        assert!(failed, "{tool} should fail: {text}");
        assert!(
            text.starts_with(&format!("Error [{code}]")),
            "{tool}: {text}"
        );
        text
    }

    fn running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    /// Close stdin like an AI client that quits; returns the exit code.
    async fn close(mut self) -> i32 {
        drop(self.stdin.take());
        tokio::time::timeout(Duration::from_secs(20), self.child.wait())
            .await
            .expect("exits when stdin closes")
            .unwrap()
            .code()
            .unwrap_or(-1)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_proxy_waits_for_the_app_and_follows_it() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let data_arg = data.display().to_string();
    let mut proxy = Server::spawn(&["mcp", "--data-dir", &data_arg]).await;

    // The app is not running: the tools are listed, every call says what to do.
    let tools = proxy.request("tools/list", json!({})).await;
    assert_eq!(
        tools["result"]["tools"].as_array().unwrap().len(),
        deltax_mcp::tools().len()
    );
    let missing = proxy.fails("get_status", json!({}), "appUnavailable").await;
    assert!(
        missing.contains(
            "Open Delta X Software Pro and turn on the AI control server in Settings → AI control"
        ),
        "{missing}"
    );
    proxy
        .fails("home", json!({"device": "robot0"}), "appUnavailable")
        .await;
    assert!(proxy.running(), "the proxy stays up");

    // The app comes up: the same proxy now works, without a restart.
    let app = App::in_dir(dir).await;
    app.start().await;
    let status = proxy.ok("get_status", json!({})).await;
    assert_eq!(status["app"]["mode"], "app");
    assert_eq!(status["aiControl"]["allowed"], false);
    proxy
        .fails("start_demo", json!({}), "controlDisabled")
        .await;
    proxy.ok("stop_all", json!({})).await;

    app.controller.set_allow_control(true).await.unwrap();
    let demo = proxy.ok("start_demo", json!({})).await;
    let robot = demo["config"]["id"].as_str().unwrap().to_string();
    proxy.ok("home", json!({"device": robot})).await;
    // What the AI did is what the app shows.
    assert!(app
        .activity_through("home")
        .await
        .iter()
        .any(|a| a.tool == "home" && a.ok && a.summary == format!("home {robot}")));
    assert_eq!(app.engine.list_devices().len(), 1);

    // The operator turns the server off: the proxy says so and stays up.
    app.controller.set_enabled(false).await.unwrap();
    proxy.fails("get_status", json!({}), "appUnavailable").await;
    assert!(proxy.running());
    // On again (same port, new sessions): the proxy reconnects by itself.
    app.controller.set_enabled(true).await.unwrap();
    proxy.ok("get_status", json!({})).await;
    // A new token: the proxy reads it from the discovery file.
    app.controller.regenerate_token().await.unwrap();
    let devices = proxy.ok("list_devices", json!({})).await;
    assert_eq!(devices["devices"][0]["config"]["id"], json!(robot));

    assert_eq!(proxy.close().await, 0);
    app.controller.shutdown().await;
    app.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn headless_runs_its_own_engine_and_restores_the_setting() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data").display().to_string();

    // Without --allow-control: read-only, stop still works.
    let mut server = Server::spawn(&["--headless", "--data-dir", &data]).await;
    let status = server.ok("get_status", json!({})).await;
    assert_eq!(status["app"]["mode"], "headless");
    assert_eq!(status["aiControl"]["allowed"], false);
    server
        .fails("start_demo", json!({}), "controlDisabled")
        .await;
    server.ok("stop_all", json!({})).await;
    assert_eq!(server.close().await, 0);

    // With it: a simulated robot is driven end to end.
    let mut server = Server::spawn(&["--headless", "--data-dir", &data, "--allow-control"]).await;
    let demo = server.ok("start_demo", json!({})).await;
    let robot = demo["config"]["id"].as_str().unwrap().to_string();
    server.ok("home", json!({"device": robot})).await;
    let moved = server
        .ok(
            "move_to",
            json!({"device": robot, "x": 0, "y": 20, "z": -380}),
        )
        .await;
    assert!((moved["device"]["position"]["y"].as_f64().unwrap() - 20.0).abs() < 0.01);
    server.ok("stop_all", json!({})).await;
    server
        .fails(
            "move_to",
            json!({"device": robot, "x": 0, "y": 0, "z": -380}),
            "stopped",
        )
        .await;
    assert_eq!(server.close().await, 0);

    // The data dir's own setting is back to what it was.
    let engine = deltax_core::Engine::with_dirs(
        dir.path().join("data"),
        dir.path().join("data").join("projects"),
    )
    .await
    .unwrap();
    assert!(!engine.get_settings().mcp.allow_control);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn headless_refuses_to_run_beside_the_app() {
    let app = App::new().await;
    app.start().await;
    let data = app.data_dir().display().to_string();
    let output = tokio::time::timeout(
        Duration::from_secs(20),
        Command::new(BIN)
            .args(["--headless", "--data-dir", &data])
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .expect("exits at once")
    .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("is running"), "{stderr}");
    assert!(output.stdout.is_empty());
    app.controller.shutdown().await;
}

#[test]
fn help_and_bad_arguments() {
    let help = std::process::Command::new(BIN)
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--headless"));
    let bad = std::process::Command::new(BIN)
        .args(["mcp", "--bogus"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    let refused = std::process::Command::new(BIN)
        .arg("--allow-control")
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(2));
}
