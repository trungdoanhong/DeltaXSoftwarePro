//! The `dxplugin:` scheme: the page of an installed plugin, for the sealed frame the
//! interface shows it in (`src/features/plugins/PluginFrame.tsx`).
//!
//! `dxplugin://localhost/<id>` (`http://dxplugin.localhost/<id>` on Windows) answers the page
//! of a plugin that is on, with a content security policy that allows its own inline script
//! and style and nothing from anywhere: no network, no other page, no form, no frame. The
//! frame adds `sandbox="allow-scripts"`, so the page has no origin of its own and cannot
//! reach the app's window, its storage or its commands (Tauri's own script and key are
//! given only to the main frame). It talks to the interface only with `postMessage`, and
//! the interface turns that into [`deltax_core::Engine::plugin_call`].

use deltax_core::Engine;
use std::sync::Arc;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

pub const SCHEME: &str = "dxplugin";

/// What a plugin page may load: its own inline code and styles, pictures and fonts it makes
/// itself, workers from its own blobs, WebAssembly. Nothing over a network.
pub const PAGE_CSP: &str =
    "default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval' blob:; \
style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; \
worker-src blob:; connect-src 'none'; frame-src 'none'; child-src blob:; object-src 'none'; \
form-action 'none'; base-uri 'none'";

/// The plugin id of a request path: `/com.example.draw`, `/com.example.draw/`,
/// `/com.example.draw/index.html`.
pub fn plugin_of(path: &str) -> Option<&str> {
    let rest = path.strip_prefix('/')?;
    let id = match rest.split_once('/') {
        Some((id, "" | "index.html")) => id,
        Some(_) => return None,
        None => rest,
    };
    (!id.is_empty()).then_some(id)
}

fn answer(status: StatusCode, body: Vec<u8>, kind: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, kind)
        .header(header::CONTENT_SECURITY_POLICY, PAGE_CSP)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::REFERRER_POLICY, "no-referrer")
        .body(body)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn problem(status: StatusCode, text: &str) -> Response<Vec<u8>> {
    answer(
        status,
        text.as_bytes().to_vec(),
        "text/plain; charset=utf-8",
    )
}

/// The handler given to `register_asynchronous_uri_scheme_protocol`.
pub fn handle<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let engine = ctx
        .app_handle()
        .try_state::<Arc<Engine>>()
        .map(|e| e.inner().clone());
    let path = request.uri().path().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let response = match (engine, plugin_of(&path)) {
            (None, _) => problem(StatusCode::SERVICE_UNAVAILABLE, "the app is starting"),
            (_, None) => problem(StatusCode::NOT_FOUND, "no such page"),
            (Some(engine), Some(id)) => match engine.plugin_page(id) {
                Ok(page) => answer(
                    StatusCode::OK,
                    page.into_bytes(),
                    "text/html; charset=utf-8",
                ),
                Err(e) => {
                    tracing::warn!(plugin = id, error = %e, "plugin page refused");
                    problem(StatusCode::FORBIDDEN, &e.message)
                }
            },
        };
        responder.respond(response);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_name_one_plugin() {
        assert_eq!(plugin_of("/com.example.draw"), Some("com.example.draw"));
        assert_eq!(plugin_of("/com.example.draw/"), Some("com.example.draw"));
        assert_eq!(
            plugin_of("/com.example.draw/index.html"),
            Some("com.example.draw")
        );
        assert_eq!(plugin_of("/com.example.draw/other.js"), None);
        assert_eq!(plugin_of("/"), None);
        assert_eq!(plugin_of(""), None);
    }

    #[test]
    fn the_page_may_not_reach_anything() {
        for rule in [
            "default-src 'none'",
            "connect-src 'none'",
            "frame-src 'none'",
            "form-action 'none'",
        ] {
            assert!(PAGE_CSP.contains(rule), "{rule}");
        }
        assert!(!PAGE_CSP.contains("http"), "no address is allowed");
        assert!(
            !PAGE_CSP.contains("'self'"),
            "the page has no origin to trust"
        );
    }
}
