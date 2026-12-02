//! `<app> mcp`: the stdio server. stdout carries JSON-RPC only; logs go to stderr.
//!
//! - **proxy** (default): forwards every tool call to the running app's HTTP server, found
//!   through the discovery file, so the AI drives the window the operator sees. It connects
//!   lazily and reconnects when the app restarts. While the app is closed (or its AI control
//!   server is off) it stays up: `initialize` and `tools/list` answer from the static tool
//!   list and every call returns an error result that says what to do. It never starts an
//!   engine: two processes must never drive the same robot or write the same project.
//! - **headless** (`--headless`): its own engine on the data dir, for scripts and CI. It
//!   must not run while the app is open on the same data dir; it refuses to start when the
//!   app's AI control server runs there, but cannot see an app whose server is off.

use crate::discovery::{read_live_discovery, Discovery};
use crate::outputs::OutputTap;
use crate::server::{
    access_of, error_result, server_config, tool_list, Access, DeltaXMcp, Mode, VERSION,
};
use deltax_core::{Engine, APP_NAME};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, ClientCapabilities, ClientConfig, ClientRequest,
    Implementation, ListToolsResult, PaginatedRequestParams, PingRequest, ServerConfig,
};
use rmcp::service::{RequestContext, RunningService, ServiceError};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{ErrorData, Peer, RoleClient, RoleServer, ServerHandler, ServiceExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PING_TIMEOUT: Duration = Duration::from_secs(2);

/// What every call answers while the app cannot be reached.
pub(crate) const OPEN_THE_APP: &str = "Open Delta X Software Pro and turn on the AI control server in Settings → AI control. Then call the tool again: the AI client does not need a restart.";

pub(crate) type BoxError = Box<dyn std::error::Error + Send + Sync>;

// ───────────────────────────── headless ─────────────────────────────

pub(crate) struct HeadlessOptions {
    pub data_dir: PathBuf,
    /// `true` when the data dir is not the app's own (a temp dir for CI).
    pub private_dir: bool,
    /// Turn "Allow AI control" on for this run (only with a private data dir).
    pub allow_control: bool,
}

/// Serve the tools on stdio with an engine of our own until stdin closes.
pub(crate) async fn run_headless(options: HeadlessOptions) -> Result<(), BoxError> {
    let dir = options.data_dir;
    if let Ok(app) = read_live_discovery(&dir) {
        return Err(format!(
            "{APP_NAME} is running on {} (process {}, {}). Two engines must never drive the same devices: run `mcp` without --headless to work through the app, or close the app first.",
            dir.display(),
            app.pid,
            app.url
        )
        .into());
    }
    let engine = if options.private_dir {
        Engine::with_dirs(dir.clone(), dir.join("projects")).await?
    } else {
        Engine::new(dir.clone()).await?
    };
    let previous = engine.get_settings().mcp;
    if options.allow_control && !previous.allow_control {
        let mut mcp = previous.clone();
        mcp.allow_control = true;
        engine.set_mcp_settings(mcp)?;
    }
    tracing::info!(data_dir = %dir.display(), allow_control = engine.get_settings().mcp.allow_control, "headless MCP server on stdio");

    let tools = DeltaXMcp::new(
        engine.clone(),
        OutputTap::spawn(engine.subscribe()),
        Mode::Headless,
    );
    let served = async {
        let service = tools.serve(rmcp::transport::stdio()).await?;
        service.waiting().await?;
        Ok::<(), BoxError>(())
    }
    .await;

    if engine.get_settings().mcp.allow_control != previous.allow_control {
        let mut mcp = engine.get_settings().mcp;
        mcp.allow_control = previous.allow_control;
        if let Err(e) = engine.set_mcp_settings(mcp) {
            tracing::warn!("could not restore \"Allow AI control\": {e}");
        }
    }
    if tokio::time::timeout(Duration::from_secs(5), engine.shutdown())
        .await
        .is_err()
    {
        tracing::warn!("engine shutdown took too long");
    }
    served
}

// ───────────────────────────── proxy ─────────────────────────────

/// Serve the tools on stdio by forwarding them to the running app.
pub(crate) async fn run_proxy(data_dir: PathBuf) -> Result<(), BoxError> {
    tracing::info!(data_dir = %data_dir.display(), "MCP proxy on stdio");
    let proxy = Proxy {
        inner: Arc::new(ProxyInner {
            dir: data_dir,
            upstream: Mutex::new(None),
        }),
    };
    let service = proxy.serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}

struct Upstream {
    discovery: Discovery,
    client: RunningService<RoleClient, ClientConfig>,
}

#[derive(Clone)]
struct Proxy {
    inner: Arc<ProxyInner>,
}

struct ProxyInner {
    dir: PathBuf,
    upstream: Mutex<Option<Upstream>>,
}

/// Why a call could not be answered by the app.
enum Failed {
    /// The app answered with a protocol error (unknown tool…): pass it on.
    Protocol(ErrorData),
    /// Nothing reached the app.
    Unavailable(String),
    /// The connection broke while the app had the call: it may have run.
    Unknown(String),
}

impl Proxy {
    /// A live connection to the app, made or remade as needed.
    async fn peer(&self) -> Result<Peer<RoleClient>, String> {
        let mut slot = self.inner.upstream.lock().await;
        let found = read_live_discovery(&self.inner.dir).map_err(|e| e.to_string());
        if let Some(upstream) = slot.as_ref() {
            let same_app = found.as_ref().is_ok_and(|d| *d == upstream.discovery);
            if same_app && alive(upstream.client.peer()).await {
                return Ok(upstream.client.peer().clone());
            }
            tracing::info!("connection to the app is gone; reconnecting");
            if let Some(old) = slot.take() {
                let _ = tokio::time::timeout(Duration::from_secs(1), old.client.cancel()).await;
            }
        }
        let discovery = found?;
        let upstream = connect(&discovery).await?;
        let peer = upstream.client.peer().clone();
        *slot = Some(upstream);
        Ok(peer)
    }

    async fn forget(&self) {
        if let Some(old) = self.inner.upstream.lock().await.take() {
            let _ = tokio::time::timeout(Duration::from_secs(1), old.client.cancel()).await;
        }
    }

    async fn call(&self, request: &CallToolRequestParams) -> Result<CallToolResponse, Failed> {
        let peer = self.peer().await.map_err(Failed::Unavailable)?;
        match peer.call_tool_once(request.clone()).await {
            Ok(response) => Ok(response),
            Err(ServiceError::McpError(error)) => Err(Failed::Protocol(error)),
            Err(error) => {
                self.forget().await;
                Err(Failed::Unknown(error.to_string()))
            }
        }
    }
}

async fn alive(peer: &Peer<RoleClient>) -> bool {
    if peer.is_transport_closed() {
        return false;
    }
    let ping = peer.send_request(ClientRequest::PingRequest(PingRequest::default()));
    matches!(tokio::time::timeout(PING_TIMEOUT, ping).await, Ok(Ok(_)))
}

async fn connect(discovery: &Discovery) -> Result<Upstream, String> {
    if discovery.version != VERSION {
        tracing::warn!(
            app = %discovery.version,
            cli = VERSION,
            "the app and this command are different versions"
        );
    }
    ensure_tls_provider();
    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(discovery.url.clone())
            .auth_header(discovery.token.clone()),
    );
    let info = ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("delta-x-stdio-proxy", VERSION),
    );
    let client = tokio::time::timeout(CONNECT_TIMEOUT, info.serve(transport))
        .await
        .map_err(|_| format!("the app did not answer at {}", discovery.url))?
        .map_err(|e| format!("the app refused the connection at {}: {e}", discovery.url))?;
    tracing::info!(url = %discovery.url, "connected to the app");
    Ok(Upstream {
        discovery: discovery.clone(),
        client,
    })
}

/// reqwest panics when it is built with rustls but no crypto provider is installed (the
/// updater turns that on for the whole workspace). Install ring's if none is set.
fn ensure_tls_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

impl ServerHandler for Proxy {
    fn get_info(&self) -> ServerConfig {
        server_config()
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        // Same build, same tools: answer without the app so the AI sees them while it is closed.
        Ok(ListToolsResult::with_all_items(tool_list().to_vec()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.to_string();
        let mut result = self.call(&request).await;
        // A read-only call is safe to send twice; anything else is not (it may have moved
        // a machine before the connection broke).
        if matches!(result, Err(Failed::Unknown(_))) && access_of(&name) == Access::Read {
            result = self.call(&request).await;
        }
        match result {
            Ok(response) => Ok(response),
            Err(Failed::Protocol(error)) => Err(error),
            Err(Failed::Unavailable(reason)) => Ok(error_result(
                "appUnavailable",
                &format!("{APP_NAME} is not reachable: {reason}. {OPEN_THE_APP}"),
            )
            .into()),
            Err(Failed::Unknown(reason)) => Ok(error_result(
                "appUnavailable",
                &format!(
                    "the connection to {APP_NAME} broke during the call ({reason}), so its outcome is unknown: do not repeat it blindly, call get_status first. If the app was closed: {OPEN_THE_APP}"
                ),
            )
            .into()),
        }
    }
}

/// `true` when `dir` is the app's own data dir.
pub(crate) fn is_app_dir(dir: &Path) -> bool {
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    deltax_core::default_data_dir().is_some_and(|app| canonical(&app) == canonical(dir))
}
