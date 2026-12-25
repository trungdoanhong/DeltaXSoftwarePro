//! Delta X Software Pro — Tauri shell: wires the `deltax-core` [`Engine`] to the webview.
//!
//! - one command per `src/api/commands.ts` entry ([`commands`]),
//! - batched event streaming over Tauri channels ([`events`]),
//! - the in-app MCP server for AI assistants, through [`McpController`] (off by default),
//! - the remote door (the interface in a browser on the same network), through
//!   [`RemoteController`] (off by default), and [`serve`]: the app without a window, where
//!   that door is the interface,
//! - plugins: single-instance, window-state, updater, dialog, opener, process,
//! - in-app updates from GitHub releases ([`updater`]), never while a device is connected,
//! - the macOS menu bar ([`menu`]),
//! - no App Nap or Windows slowing down while a device is connected ([`awake`]),
//! - startup: logging first, then the window (showing "starting"), then the engine in the
//!   background, so a slow start (macOS asking for access to Documents) happens in front of
//!   a window and not in its place; a failed start is shown in a native dialog instead of a
//!   silent exit,
//! - shutdown: AI control and the engine stop within [`SHUTDOWN_TIMEOUT`], and the project is
//!   saved even when a device does not answer.

mod awake;
mod commands;
mod events;
mod logging;
#[cfg(target_os = "macos")]
mod menu;
mod plugins;
mod updater;

use commands::{LocalRole, Mcp, Remote, Startup};
use deltax_core::Engine;
use deltax_mcp::McpController;
use deltax_remote::RemoteController;
use events::EventHub;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::webview::PageLoadEvent;
use tauri::{App, AppHandle, Manager, RunEvent, WebviewWindowBuilder};

/// Label of the main window (`tauri.conf.json`, `capabilities/default.json`).
const MAIN_WINDOW: &str = "main";
/// Upper bound for everything that runs on exit.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);
/// Part of [`SHUTDOWN_TIMEOUT`] that stopping the MCP server may take.
const MCP_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

mod headless;
pub use headless::{remote_cli, serve, USAGE};

/// The app's configuration and its built interface. One place: the macro embeds the files.
fn context() -> tauri::Context {
    tauri::generate_context!()
}

pub fn run() {
    logging::init();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        "Delta X Software Pro starting"
    );

    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        // Registered first: a second launch focuses the running window and exits.
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
                focus_main_window(app)
            }))
            .plugin(tauri_plugin_window_state::Builder::default().build())
            .plugin(tauri_plugin_updater::Builder::new().build());
    }

    builder = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init());

    #[cfg(target_os = "macos")]
    {
        builder = builder.menu(menu::build).on_menu_event(menu::handle);
    }

    let app = builder
        .manage(EventHub::default())
        .manage(LocalRole::default())
        .setup(|app| {
            if let Err(e) = start(app) {
                startup_failed(app.handle(), &e.to_string());
            }
            Ok(())
        })
        .on_page_load(|webview, payload| {
            // A reload or navigation replaces the document: the channels the old one
            // subscribed with have nobody listening any more, and it cannot unsubscribe.
            if payload.event() == PageLoadEvent::Started {
                let stopped = webview.state::<EventHub>().drop_webview(webview.label());
                if stopped > 0 {
                    tracing::debug!(
                        webview = webview.label(),
                        stopped,
                        "page reloaded; its event subscribers were stopped"
                    );
                }
            }
        })
        .invoke_handler(commands::handler())
        .register_asynchronous_uri_scheme_protocol(plugins::SCHEME, plugins::handle)
        .build(context());

    let app = match app {
        Ok(app) => app,
        Err(e) => {
            tracing::error!(error = %e, "the app could not start");
            show_fatal_error_without_app(&e.to_string());
            std::process::exit(1);
        }
    };

    let shut_down = AtomicBool::new(false);
    app.run(move |handle, event| {
        if let RunEvent::Exit = event {
            if !shut_down.swap(true, Ordering::SeqCst) {
                shutdown(handle);
            }
        }
    });
}

/// Window, then engine, AI control and auto-connect in the background. An error here is
/// shown to the operator.
fn start(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = app.path().app_config_dir()?;
    check_data_dir(&data_dir);
    if let Ok(log_dir) = app.path().app_log_dir() {
        if Some(&log_dir) != logging::log_dir().as_ref() {
            tracing::warn!(
                tauri = %log_dir.display(),
                "the log folder differs from the app's log folder"
            );
        }
    }

    // The window opens at once and shows "starting" until `wait_until_ready` answers: the
    // UI calls nothing else before.
    let (ready, startup) = tokio::sync::watch::channel(None);
    app.manage(Startup(startup));
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_WINDOW)
        .ok_or("tauri.conf.json has no main window")?
        .clone();
    WebviewWindowBuilder::from_config(app.handle(), &config)?.build()?;

    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let engine = match Engine::new(data_dir.clone()).await {
            Ok(engine) => engine,
            Err(e) => {
                let _ = ready.send(Some(Err(e.to_string())));
                startup_failed(&handle, &e.to_string());
                return;
            }
        };
        tracing::info!(data_dir = %data_dir.display(), "engine ready");
        // A debug build can be pointed at another plugin store (a folder of test plugins
        // signed with a test key); a release build always uses the app's own.
        #[cfg(debug_assertions)]
        if let (Ok(url), Ok(public_key)) = (
            std::env::var("DELTAX_STORE_URL"),
            std::env::var("DELTAX_STORE_KEY"),
        ) {
            tracing::info!(%url, "plugin store of this debug run");
            engine.set_plugin_store(deltax_core::plugin_market::StoreAddress { url, public_key });
        }
        handle.manage(engine.clone());
        start_services(&engine);
        handle.manage(start_mcp(&engine));
        handle.manage(start_remote(&engine, &handle));
        let _ = ready.send(Some(Ok(())));
        // Devices marked auto-connect: the window asks for them (`connect_project_devices`)
        // once it is up, and again after each project switch, to show what was not found.
    });
    Ok(())
}

/// `Engine::new` must use the folder command-line modes (`deltax-pro mcp`) look in.
fn check_data_dir(data_dir: &Path) {
    let core = deltax_core::default_data_dir();
    if core.as_deref() != Some(data_dir) {
        tracing::warn!(
            tauri = %data_dir.display(),
            core = ?core,
            "the app's data folder differs from deltax_core::default_data_dir(); \
             `deltax-pro mcp` will not find this app's settings"
        );
    }
}

/// What runs beside the engine for the life of the app, with a window or without one
/// (`deltax-pro serve`): keeping the computer from slowing the app down, and reading the
/// plugin store's list once a day, so a plugin it withdraws is turned off.
fn start_services(engine: &Arc<Engine>) {
    awake::watch(engine.clone());
    let engine = engine.clone();
    tokio::spawn(async move { engine.plugin_store_check().await });
}

/// Create the MCP controller and bring the server in line with the saved settings, in the
/// background. A failure here must not stop the app: AI control then reports it is
/// unavailable and the rest works.
fn start_mcp(engine: &Arc<Engine>) -> Mcp {
    let exe = std::env::current_exe().unwrap_or_else(|e| {
        tracing::warn!(error = %e, "cannot locate the app binary for the MCP client config");
        PathBuf::from("deltax-pro")
    });
    let engine = engine.clone();
    match std::panic::catch_unwind(AssertUnwindSafe(|| McpController::new(engine, exe))) {
        Ok(controller) => {
            let starting = controller.clone();
            tauri::async_runtime::spawn(async move {
                let status = starting.apply().await;
                tracing::info!(
                    enabled = status.enabled,
                    running = status.running,
                    port = status.port,
                    "AI control (MCP) applied"
                );
            });
            Mcp::new(controller)
        }
        Err(_) => {
            tracing::error!("AI control (MCP) could not be created; it is unavailable");
            Mcp::unavailable()
        }
    }
}

/// Create the remote door's controller and open the door if the saved settings say so, in
/// the background. The door serves the interface this app was built with.
fn start_remote(engine: &Arc<Engine>, app: &AppHandle) -> Remote {
    let resolver = app.clone();
    // The names of the built files. Empty in a development build, where the files are read
    // from the `dist` folder when it exists.
    let known: std::collections::HashSet<String> = app
        .asset_resolver()
        .iter()
        .map(|(name, _)| name.trim_start_matches('/').to_string())
        .collect();
    let assets: deltax_remote::Assets = Arc::new(move |path: &str| {
        // Asked by name only: Tauri would answer any unknown name with the page itself.
        if !known.is_empty() && !known.contains(path) {
            return None;
        }
        let asset = resolver.asset_resolver().get(path.to_string())?;
        Some(deltax_remote::Asset {
            bytes: asset.bytes,
            mime: deltax_remote::mime_of(path).to_string(),
        })
    });
    let controller = RemoteController::new(engine.clone(), assets, None);
    let starting = controller.clone();
    tauri::async_runtime::spawn(async move {
        let status = starting.apply().await;
        tracing::info!(
            enabled = status.enabled,
            running = status.running,
            port = status.port,
            "remote door applied"
        );
    });
    Remote::new(controller)
}

#[cfg(desktop)]
fn focus_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// The engine did not start: tell the operator where the details are, then quit.
fn startup_failed(app: &AppHandle, error: &str) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    tracing::error!(error, "startup failed");
    let log = logging::log_dir()
        .map(|dir| format!("\n\nDetails are in the log folder:\n{}", dir.display()))
        .unwrap_or_default();
    let handle = app.clone();
    app.dialog()
        .message(format!(
            "Delta X Software Pro could not start.\n\n{error}{log}"
        ))
        .title("Delta X Software Pro")
        .kind(MessageDialogKind::Error)
        .show(move |_| handle.exit(1));
}

/// Tauri itself could not start (no webview runtime, broken config): there is no app to
/// show a dialog with. The error is in the log and on stderr.
fn show_fatal_error_without_app(error: &str) {
    eprintln!("Delta X Software Pro could not start: {error}");
}

/// Stop event streams, AI control and the engine, bounded by [`SHUTDOWN_TIMEOUT`]. The
/// project is saved even when devices do not stop in time.
fn shutdown(app: &AppHandle) {
    tracing::info!("shutting down");
    app.state::<EventHub>().stop_all();
    let controller = app.try_state::<Mcp>().and_then(|mcp| mcp.controller());
    let door = app.try_state::<Remote>().map(|remote| remote.controller());
    let engine = app.try_state::<Arc<Engine>>().map(|e| e.inner().clone());

    let finished = tauri::async_runtime::block_on(async move {
        if let Some(door) = door {
            // Closing the door also ends the event streams of the browsers behind it.
            let stop = tauri::async_runtime::spawn(async move { door.shutdown().await });
            if tokio::time::timeout(MCP_SHUTDOWN_TIMEOUT, stop)
                .await
                .is_err()
            {
                tracing::warn!("the remote door did not close in {MCP_SHUTDOWN_TIMEOUT:?}");
            }
        }
        // Each part runs as its own task: a panic there is reported, not carried into the
        // event loop.
        if let Some(controller) = controller {
            let stop = tauri::async_runtime::spawn(async move { controller.shutdown().await });
            match tokio::time::timeout(MCP_SHUTDOWN_TIMEOUT, stop).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => tracing::error!(error = %e, "stopping AI control failed"),
                Err(_) => tracing::warn!("AI control did not stop in {MCP_SHUTDOWN_TIMEOUT:?}"),
            }
        }
        let Some(engine) = engine else {
            return true;
        };
        let stopping = engine.clone();
        let stop = tauri::async_runtime::spawn(async move { stopping.shutdown().await });
        let left = SHUTDOWN_TIMEOUT.saturating_sub(MCP_SHUTDOWN_TIMEOUT);
        match tokio::time::timeout(left, stop).await {
            Ok(Ok(())) => true,
            outcome => {
                match outcome {
                    Ok(Err(e)) => tracing::error!(error = %e, "engine shutdown failed"),
                    _ => tracing::warn!("the engine did not stop in {left:?}"),
                }
                // Devices may still be busy; the operator's work is saved regardless.
                if let Err(e) = engine.flush() {
                    tracing::error!(error = %e, "saving the project on exit failed");
                }
                false
            }
        }
    });
    if finished {
        tracing::info!("shutdown complete");
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    #[test]
    fn the_bundle_identifier_is_the_core_app_identifier() {
        let config: Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        assert_eq!(config["identifier"], deltax_core::APP_IDENTIFIER);
    }

    #[test]
    fn the_main_window_is_created_by_the_shell() {
        // `start` opens it once the `Startup` state it waits on exists.
        let config: Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        let windows = config["app"]["windows"].as_array().expect("windows");
        let main = windows
            .iter()
            .find(|w| w["label"] == super::MAIN_WINDOW)
            .expect("a main window");
        assert_eq!(main["create"], false);
    }

    #[test]
    fn the_core_data_dir_is_named_after_the_app() {
        let dir = deltax_core::default_data_dir().expect("a config folder");
        assert!(
            dir.ends_with(deltax_core::APP_IDENTIFIER),
            "{}",
            dir.display()
        );
    }
}
