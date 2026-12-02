//! The in-app streamable-HTTP endpoint: `http://127.0.0.1:<port>/mcp`.
//!
//! Security: bound to the IPv4 loopback only; every request needs
//! `Authorization: Bearer <token>` (compared in constant time); a request whose `Origin` or
//! `Host` is not a loopback name is refused, so a web page cannot reach the server through
//! DNS rebinding (rmcp checks both headers again).

use crate::discovery::MIN_TOKEN_LEN;
use crate::server::DeltaXMcp;
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

pub(crate) const MCP_PATH: &str = "/mcp";
const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);

/// A running server. Dropping it stops the server without waiting.
pub(crate) struct HttpServer {
    addr: SocketAddr,
    token: String,
    cancel: CancellationToken,
    task: Option<JoinHandle<()>>,
}

impl HttpServer {
    pub(crate) fn port(&self) -> u16 {
        self.addr.port()
    }

    /// `http://127.0.0.1:<port>/mcp`.
    pub(crate) fn url(&self) -> String {
        format!("http://{}{MCP_PATH}", self.addr)
    }

    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    /// Stop accepting connections, end the sessions and free the port.
    pub(crate) async fn shutdown(mut self) {
        self.cancel.cancel();
        if let Some(mut task) = self.task.take() {
            if tokio::time::timeout(SHUTDOWN_GRACE, &mut task)
                .await
                .is_err()
            {
                task.abort();
                let _ = task.await;
            }
        }
        tracing::info!(addr = %self.addr, "AI control server stopped");
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

struct Guard {
    token: String,
}

/// Serve `tools` on `127.0.0.1:port` (0 = any free port). Fails with `AddrInUse` when the
/// port is taken.
pub(crate) async fn serve_http(
    tools: DeltaXMcp,
    port: u16,
    token: String,
) -> std::io::Result<HttpServer> {
    if token.len() < MIN_TOKEN_LEN {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the access token is too short",
        ));
    }
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let addr = listener.local_addr()?;
    let cancel = CancellationToken::new();
    let config = StreamableHttpServerConfig::default()
        .with_cancellation_token(cancel.child_token())
        .with_allowed_hosts(["localhost", "127.0.0.1", "::1", "[::1]"])
        .with_allowed_origins([
            "http://localhost:*",
            "https://localhost:*",
            "http://127.0.0.1:*",
            "https://127.0.0.1:*",
            "http://[::1]:*",
            "https://[::1]:*",
        ])
        .enforce_origin_validation();
    let service: StreamableHttpService<DeltaXMcp, LocalSessionManager> = StreamableHttpService::new(
        move || Ok(tools.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let guard = Arc::new(Guard {
        token: token.clone(),
    });
    let router = axum::Router::new()
        .nest_service(MCP_PATH, service)
        .layer(axum::middleware::from_fn_with_state(guard, check_request));

    let stop = cancel.clone();
    let task = tokio::spawn(async move {
        let served = axum::serve(listener, router)
            .with_graceful_shutdown(async move { stop.cancelled_owned().await })
            .await;
        if let Err(e) = served {
            tracing::warn!("AI control server ended: {e}");
        }
    });
    tracing::info!(%addr, "AI control server listening");
    Ok(HttpServer {
        addr,
        token,
        cancel,
        task: Some(task),
    })
}

async fn check_request(State(guard): State<Arc<Guard>>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    if headers
        .get(header::ORIGIN)
        .is_some_and(|origin| !is_local_origin(origin))
    {
        return (StatusCode::FORBIDDEN, "Forbidden: origin not allowed").into_response();
    }
    if headers
        .get(header::HOST)
        .is_some_and(|host| !is_local_host(host))
    {
        return (StatusCode::FORBIDDEN, "Forbidden: host not allowed").into_response();
    }
    let authorized = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            let (scheme, rest) = value.trim().split_once(' ')?;
            scheme.eq_ignore_ascii_case("bearer").then(|| rest.trim())
        })
        .is_some_and(|token| ct_eq(token.as_bytes(), guard.token.as_bytes()));
    if !authorized {
        let mut response = (
            StatusCode::UNAUTHORIZED,
            "Unauthorized: send the token shown in Delta X Software Pro (Settings → AI control) as \"Authorization: Bearer <token>\".",
        )
            .into_response();
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Bearer realm=\"Delta X Software Pro\""),
        );
        return response;
    }
    next.run(request).await
}

/// Constant-time equality. The length is not secret: tokens have a fixed length.
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// `localhost`, `127.0.0.1` or `::1`, without the port.
fn is_loopback_name(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1"
    )
}

/// Host part of `host[:port]` or `[v6][:port]`; `None` when malformed.
fn host_part(authority: &str) -> Option<&str> {
    if let Some(v6) = authority.strip_prefix('[') {
        let (host, tail) = v6.split_once(']')?;
        let port_ok = tail.is_empty()
            || tail
                .strip_prefix(':')
                .is_some_and(|port| port.chars().all(|c| c.is_ascii_digit()));
        return port_ok.then_some(host);
    }
    match authority.split_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => Some(host),
        Some(_) => None,
        None => Some(authority),
    }
}

/// `http(s)://localhost|127.0.0.1|[::1][:port]`.
fn is_local_origin(origin: &HeaderValue) -> bool {
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let Some(rest) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    host_part(rest).is_some_and(is_loopback_name)
}

/// `localhost|127.0.0.1|[::1][:port]`.
fn is_local_host(host: &HeaderValue) -> bool {
    host.to_str()
        .ok()
        .and_then(|host| host_part(host.trim()))
        .is_some_and(is_loopback_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(text: &str) -> HeaderValue {
        HeaderValue::from_str(text).unwrap()
    }

    #[test]
    fn only_loopback_origins_are_accepted() {
        let ok = |text: &str| is_local_origin(&header(text));
        assert!(ok("http://localhost:3000"));
        assert!(ok("http://127.0.0.1"));
        assert!(ok("https://[::1]:8443"));
        assert!(ok("http://LOCALHOST:1420"));
        assert!(!ok("http://evil.example"));
        assert!(!ok("http://localhost.evil.example"));
        assert!(!ok("http://127.0.0.1.nip.io:38440"));
        assert!(!ok("http://localhost:80@evil.example"));
        assert!(!ok("null"));
        assert!(!ok("file://"));
        assert!(!ok("tauri://localhost"));
    }

    #[test]
    fn only_loopback_hosts_are_accepted() {
        let ok = |text: &str| is_local_host(&header(text));
        assert!(ok("127.0.0.1:38440"));
        assert!(ok("localhost:38440"));
        assert!(ok("localhost"));
        assert!(ok("[::1]:38440"));
        assert!(!ok("evil.example:38440"));
        assert!(!ok("rebind.evil.example"));
        assert!(!ok("127.0.0.1.evil.example"));
        assert!(!ok("localhost:abc"));
        assert!(!ok("[::1]x"));
    }

    #[test]
    fn tokens_compare_in_constant_time() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"abcd"));
        assert!(!ct_eq(b"", b"a"));
    }
}
