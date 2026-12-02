//! Shared helpers: an engine on a temp dir with its controller, and an MCP client.
#![allow(dead_code)]

use deltax_core::{CoreEvent, Engine, McpActivity, McpStatus};
use deltax_mcp::McpController;
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, Implementation,
};
use rmcp::service::RunningService;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{RoleClient, ServiceExt};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub type Client = RunningService<RoleClient, ClientConfig>;

/// The desktop app, as far as MCP is concerned: an engine on a temp dir and its controller.
pub struct App {
    pub engine: Arc<Engine>,
    pub controller: Arc<McpController>,
    pub dir: tempfile::TempDir,
    pub activity: Arc<Mutex<Vec<McpActivity>>>,
}

/// The test clients are built with reqwest, which panics without a rustls crypto provider
/// once the app's updater is in the workspace (`deltax-pro mcp` installs one the same way).
pub fn tls_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

impl App {
    pub async fn new() -> Self {
        tls_provider();
        Self::in_dir(tempfile::tempdir().expect("temp dir")).await
    }

    /// The app with its data in `dir/data`.
    pub async fn in_dir(dir: tempfile::TempDir) -> Self {
        let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
            .await
            .expect("engine starts");
        let controller = McpController::new(engine.clone(), PathBuf::from("/opt/delta-x/app"));
        let activity = Arc::new(Mutex::new(Vec::new()));
        let sink = activity.clone();
        let mut events = engine.subscribe();
        tokio::spawn(async move {
            while let Ok(event) = events.recv().await {
                if let CoreEvent::McpActivity { activity } = event {
                    sink.lock().unwrap().push(activity);
                }
            }
        });
        Self {
            engine,
            controller,
            dir,
            activity,
        }
    }

    pub fn data_dir(&self) -> &Path {
        self.engine.data_dir()
    }

    /// Turn the server on, on a free port.
    pub async fn start(&self) -> McpStatus {
        self.controller
            .set_port(free_port())
            .await
            .expect("port saved");
        let status = self.controller.set_enabled(true).await.expect("enabled");
        assert!(status.running, "server runs: {status:?}");
        status
    }

    pub fn activity(&self) -> Vec<McpActivity> {
        self.activity.lock().unwrap().clone()
    }

    /// The activity list once a call of `tool` is in it. Events reach the list through a
    /// task of their own, which a slow machine may run after the test's next line; events
    /// arrive in order, so waiting for the last call means every earlier one is there too.
    pub async fn activity_through(&self, tool: &str) -> Vec<McpActivity> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let activity = self.activity();
            if activity.iter().any(|a| a.tool == tool) {
                return activity;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "no {tool} call in the activity list: {activity:?}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }
}

/// A port nothing listens on right now.
pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("free port")
        .port()
}

pub async fn connect(url: &str, token: &str) -> Client {
    tls_provider();
    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(url.to_string())
            .auth_header(token.to_string()),
    );
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("deltax-mcp-test", "0.0.0"),
    )
    .serve(transport)
    .await
    .expect("client connects")
}

pub async fn call_raw(client: &Client, tool: &str, args: Value) -> CallToolResult {
    let params = match args {
        Value::Object(map) => CallToolRequestParams::new(tool.to_string()).with_arguments(map),
        Value::Null => CallToolRequestParams::new(tool.to_string()),
        other => panic!("arguments must be an object: {other}"),
    };
    client.call_tool(params).await.expect("tools/call answered")
}

pub fn text(result: &CallToolResult) -> String {
    result
        .content
        .first()
        .and_then(|c| c.as_text())
        .map(|t| t.text.clone())
        .expect("text content")
}

/// The JSON after the summary line.
pub fn data(result: &CallToolResult) -> Value {
    let text = text(result);
    let json = text
        .split_once('\n')
        .map(|(_, json)| json)
        .unwrap_or("null");
    serde_json::from_str(json).unwrap_or_else(|e| panic!("bad JSON in {text}: {e}"))
}

/// Call a tool that must succeed; returns its JSON.
pub async fn call(client: &Client, tool: &str, args: Value) -> Value {
    let result = call_raw(client, tool, args).await;
    assert_ne!(
        result.is_error,
        Some(true),
        "{tool} failed: {}",
        text(&result)
    );
    data(&result)
}

/// Call a tool that must fail with `code`; returns the whole text.
pub async fn call_err(client: &Client, tool: &str, args: Value, code: &str) -> String {
    let result = call_raw(client, tool, args).await;
    let text = text(&result);
    assert_eq!(result.is_error, Some(true), "{tool} should fail: {text}");
    assert!(
        text.starts_with(&format!("Error [{code}]")),
        "{tool} should fail with {code}: {text}"
    );
    text
}
