//! MCP server: lets AI assistants see and (when the operator allows it) control the app.
//!
//! Two entry points on the same tool set:
//! - **in-app HTTP** on `127.0.0.1:<port>/mcp` with a bearer token, started and stopped by
//!   [`McpController`] from the operator's settings (off by default). While it runs, the
//!   discovery file `mcp.json` in the app's data dir says where it is (`{url, token, pid,
//!   version}`); it is removed when the server stops.
//! - **stdio** (`<app> mcp`): by default a proxy to the running app, found through the
//!   discovery file, so that the AI drives the window the operator sees. When the app is
//!   closed or its server is off, the proxy stays up, lists the same tools and answers every
//!   call with what to do; calls start working as soon as the app comes up, without
//!   restarting the AI client. It never starts an engine of its own.
//!   `<app> mcp --headless [--data-dir <dir>]` runs its own engine instead (scripts, CI). It
//!   **must not run while the app is open on the same data dir**: two engines would drive
//!   the same robots and write the same project. It refuses to start when it finds the
//!   app's server running there, but an app with its AI server off cannot be detected.
//!
//! Rules: tools are read-only unless "Allow AI control" is on (`controlDisabled` otherwise),
//! except `stop_all` and `stop_device`, which always work; no tool can change the AI-control
//! settings or the app settings, reset a fault, or switch projects; every call is reported
//! to the UI as an activity event.
//!
//! [`McpController`] setters return `Ok(status)` even when the server could not start (a
//! port in use, for example): the status then says `running: false` with `last_error` set.
//! `Err` means only that the settings could not be saved (or the token file written).
//!
//! OWNER: mcp. Public signatures below are the contract with the shell (`src-tauri`); change
//! them only through the lead ("contract issue").

mod cli;
mod discovery;
mod http;
mod outputs;
mod params;
mod render;
mod server;
mod stdio;

use deltax_core::{CommandOrigin, Engine, Error, McpSettings, McpStatus, Result};
use outputs::OutputTap;
use server::{access_of, Access, DeltaXMcp, Mode};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// One tool as listed to clients and in the app's settings page.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSummary {
    pub name: String,
    pub description: String,
    /// Needs "Allow AI control".
    pub control: bool,
}

/// Every tool this build serves.
pub fn tools() -> Vec<ToolSummary> {
    server::tool_list()
        .iter()
        .map(|tool| ToolSummary {
            name: tool.name.to_string(),
            description: tool.description.as_deref().unwrap_or_default().to_string(),
            control: access_of(&tool.name) == Access::Control,
        })
        .collect()
}

/// `<app> mcp [--headless] [--data-dir <dir>]`: serve MCP on stdio until stdin closes.
/// Returns the process exit code.
pub fn cli_main(args: impl Iterator<Item = String>) -> i32 {
    cli::run(args)
}

/// Runs the in-app HTTP server to match the operator's settings and keeps
/// `engine.mcp_status()` current.
pub struct McpController {
    engine: Arc<Engine>,
    exe: PathBuf,
    /// Program output kept for `wait_for_program`; created at the first start, inside the
    /// runtime (`new` may be called outside one).
    outputs: OnceLock<Arc<OutputTap>>,
    /// Serialises `apply` and the setters.
    state: tokio::sync::Mutex<Running>,
}

#[derive(Default)]
struct Running {
    server: Option<http::HttpServer>,
    last_error: Option<String>,
}

impl McpController {
    /// `exe` is the app binary, used in the ready-to-paste stdio client config.
    pub fn new(engine: Arc<Engine>, exe: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            engine,
            exe,
            outputs: OnceLock::new(),
            state: tokio::sync::Mutex::new(Running::default()),
        })
    }

    /// Start or stop the server so that it matches `settings.mcp` (call once at startup).
    pub async fn apply(&self) -> McpStatus {
        let mut state = self.state.lock().await;
        self.apply_locked(&mut state, false).await
    }

    pub async fn set_enabled(&self, enabled: bool) -> Result<McpStatus> {
        self.change(|mcp| mcp.enabled = enabled).await
    }

    /// Takes effect at once for connected clients: every tool call checks the setting.
    pub async fn set_allow_control(&self, allow: bool) -> Result<McpStatus> {
        self.change(|mcp| mcp.allow_control = allow).await
    }

    /// Change the port (restarts the server when running).
    pub async fn set_port(&self, port: u16) -> Result<McpStatus> {
        self.change(|mcp| mcp.port = port).await
    }

    /// New bearer token: existing clients must be reconfigured.
    pub async fn regenerate_token(&self) -> Result<McpStatus> {
        let mut state = self.state.lock().await;
        discovery::regenerate_token(self.engine.data_dir())
            .map_err(|e| Error::internal(format!("cannot write the AI control token file: {e}")))?;
        Ok(self.apply_locked(&mut state, true).await)
    }

    pub async fn shutdown(&self) {
        let mut state = self.state.lock().await;
        if let Some(server) = state.server.take() {
            server.shutdown().await;
        }
        discovery::remove_discovery(self.engine.data_dir());
        let status = self.status(&state);
        self.engine.set_mcp_status(status);
    }

    async fn change(&self, edit: impl FnOnce(&mut McpSettings)) -> Result<McpStatus> {
        let mut state = self.state.lock().await;
        let mut mcp = self.engine.get_settings().mcp;
        edit(&mut mcp);
        self.engine.set_mcp_settings(mcp, CommandOrigin::Manual)?;
        Ok(self.apply_locked(&mut state, false).await)
    }

    /// Make the server match the saved settings; `restart` forces a running server to
    /// start again (new token). Publishes and returns the status.
    async fn apply_locked(&self, state: &mut Running, restart: bool) -> McpStatus {
        let settings = self.engine.get_settings().mcp;
        let dir = self.engine.data_dir().to_path_buf();
        let keep = !restart
            && settings.enabled
            && state
                .server
                .as_ref()
                .is_some_and(|server| server.port() == settings.port);
        if !keep {
            if let Some(server) = state.server.take() {
                server.shutdown().await;
            }
            discovery::remove_discovery(&dir);
            state.last_error = None;
            if settings.enabled {
                match self.start(settings.port).await {
                    Ok(server) => state.server = Some(server),
                    Err(message) => {
                        tracing::warn!(%message, "AI control server not started");
                        state.last_error = Some(message);
                    }
                }
            }
        }
        let status = self.status(state);
        self.engine.set_mcp_status(status.clone());
        status
    }

    async fn start(&self, port: u16) -> std::result::Result<http::HttpServer, String> {
        let dir = self.engine.data_dir();
        let token = discovery::load_or_create_token(dir)
            .map_err(|e| format!("Cannot create the access token in {}: {e}", dir.display()))?;
        let outputs = self
            .outputs
            .get_or_init(|| OutputTap::spawn(self.engine.subscribe()))
            .clone();
        let tools = DeltaXMcp::new(self.engine.clone(), outputs, Mode::App);
        let server = http::serve_http(tools, port, token.clone())
            .await
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::AddrInUse => format!(
                    "Port {port} is already in use by another program. Choose another port for the AI control server."
                ),
                std::io::ErrorKind::PermissionDenied => format!(
                    "Not allowed to listen on port {port}. Choose a port above 1024."
                ),
                _ => format!("Cannot start the AI control server on port {port}: {e}"),
            })?;
        let written = discovery::write_discovery(
            dir,
            &discovery::Discovery {
                url: server.url(),
                token,
                pid: std::process::id(),
                version: server::VERSION.to_string(),
            },
        );
        if let Err(e) = written {
            // The server works for HTTP clients; only `<app> mcp` cannot find it.
            server.shutdown().await;
            return Err(format!(
                "Cannot write {} in {}: {e}",
                discovery::DISCOVERY_FILE,
                dir.display()
            ));
        }
        Ok(server)
    }

    fn status(&self, state: &Running) -> McpStatus {
        let settings = self.engine.get_settings().mcp;
        let server = state.server.as_ref();
        McpStatus {
            enabled: settings.enabled,
            running: server.is_some(),
            allow_control: settings.allow_control,
            port: server.map_or(settings.port, |s| s.port()),
            url: server.map(|s| s.url()),
            token: server.map(|s| s.token().to_string()),
            client_config: server.map(|_| client_config(&self.exe)),
            last_error: state.last_error.clone(),
        }
    }
}

/// The ready-to-paste config for stdio clients (Claude Desktop, Cursor…): the app binary
/// with `mcp`, which proxies to the running app.
fn client_config(exe: &std::path::Path) -> String {
    // Written by hand so that `command` comes before `args`, as in every client's docs.
    let command = serde_json::Value::from(exe.display().to_string());
    format!(
        "{{\n  \"mcpServers\": {{\n    \"{}\": {{\n      \"command\": {command},\n      \"args\": [\"mcp\"]\n    }}\n  }}\n}}",
        server::SERVER_NAME
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_match_the_access_rule() {
        let tools = tools();
        assert!(tools.len() > 40);
        let find = |name: &str| tools.iter().find(|t| t.name == name).unwrap();
        assert!(!find("get_status").control);
        assert!(!find("stop_all").control);
        assert!(!find("stop_device").control);
        assert!(find("home").control);
        assert!(find("send_command").control);
        assert!(tools.iter().all(|t| !t.description.is_empty()));
    }

    #[test]
    fn client_config_runs_the_app_in_mcp_mode() {
        let text = client_config(std::path::Path::new("/Applications/Delta X.app/x"));
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"mcpServers": {"delta-x": {"command": "/Applications/Delta X.app/x", "args": ["mcp"]}}})
        );
        assert!(text.find("command") < text.find("args"));
        // Windows paths keep their backslashes, escaped.
        let windows = client_config(std::path::Path::new(r"C:\Program Files\Delta X\app.exe"));
        let json: serde_json::Value = serde_json::from_str(&windows).unwrap();
        assert_eq!(
            json["mcpServers"]["delta-x"]["command"],
            r"C:\Program Files\Delta X\app.exe"
        );
    }
}
