//! In-app updates from the project's GitHub releases (Tauri updater plugin).
//!
//! - The feed and the public key are in `tauri.conf.json` (`plugins.updater`). A build whose
//!   key is empty has updates switched off: it never checks and says so in Settings → About.
//! - The UI asks with [`check`]: release builds a few seconds after start, any build from
//!   Settings → About. Each result goes to the log.
//! - [`install`] downloads, verifies the signature, installs and restarts the app. It is
//!   refused while any device is connected or any program runs: restarting would drop the
//!   link to a machine that may be moving. The operator disconnects first, on purpose.
//! - Only the operator's UI can install: the updater plugin's own commands are not allowed
//!   in the webview (`capabilities/default.json`), and AI clients have no tool for it.

use deltax_core::{ConnectionState, DeviceInfo, Engine, Error, ErrorCode, WorkerInfo};
use serde::Serialize;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::UpdaterExt;

/// What [`check`] found.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum UpdateCheck {
    /// This build has no update key (development builds, forks): updates are off.
    NotConfigured,
    #[serde(rename_all = "camelCase")]
    UpToDate { current_version: String },
    #[serde(rename_all = "camelCase")]
    Available {
        version: String,
        current_version: String,
        notes: Option<String>,
    },
}

/// The updater is set up in this build: a feed and a public key to check downloads with.
pub fn configured<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(updater) = app.config().plugins.0.get("updater") else {
        return false;
    };
    let has = |key: &str| match &updater[key] {
        serde_json::Value::String(s) => !s.trim().is_empty(),
        serde_json::Value::Array(items) => !items.is_empty(),
        _ => false,
    };
    has("pubkey") && has("endpoints")
}

pub async fn check<R: Runtime>(app: &AppHandle<R>) -> Result<UpdateCheck, Error> {
    if !configured(app) {
        return Ok(UpdateCheck::NotConfigured);
    }
    let current_version = app.package_info().version.to_string();
    let found = async { app.updater()?.check().await };
    match found.await {
        Ok(Some(update)) => {
            tracing::info!(version = %update.version, "update available");
            Ok(UpdateCheck::Available {
                version: update.version,
                current_version,
                notes: update.body,
            })
        }
        Ok(None) => {
            tracing::info!("no update available");
            Ok(UpdateCheck::UpToDate { current_version })
        }
        Err(e) => {
            tracing::info!(error = %e, "update check failed");
            Err(failed(e))
        }
    }
}

/// Why installing now would be unsafe, in the operator's words; `None` when it is safe.
pub fn blocker(devices: &[DeviceInfo], workers: &[WorkerInfo]) -> Option<Error> {
    if workers.iter().any(|w| w.state.is_active()) {
        return Some(Error::new(
            ErrorCode::Busy,
            "a program is running: stop it before installing the update",
        ));
    }
    let connected: Vec<&str> = devices
        .iter()
        // A lost link holds nothing open; connecting/identifying ones are about to.
        .filter(|d| {
            !matches!(
                d.connection,
                ConnectionState::Disconnected | ConnectionState::Lost
            )
        })
        .map(|d| d.config.name.as_str())
        .collect();
    if !connected.is_empty() {
        return Some(Error::new(
            ErrorCode::Busy,
            format!(
                "disconnect every device before installing the update (still connected: {})",
                connected.join(", ")
            ),
        ));
    }
    None
}

/// Download, verify and install the newer version, then restart. Returns only on failure.
pub async fn install<R: Runtime>(app: &AppHandle<R>, engine: &Engine) -> Result<(), Error> {
    if let Some(error) = blocker(&engine.list_devices(), &engine.list_workers()) {
        return Err(error);
    }
    if !configured(app) {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "updates are not set up in this build",
        ));
    }
    let update = app
        .updater()
        .map_err(failed)?
        .check()
        .await
        .map_err(failed)?
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "there is no newer version"))?;
    tracing::info!(version = %update.version, "downloading the update");
    // Checked again just before the files are replaced: the download takes a while.
    let bytes = update.download(|_, _| {}, || {}).await.map_err(failed)?;
    if let Some(error) = blocker(&engine.list_devices(), &engine.list_workers()) {
        return Err(error);
    }
    update.install(bytes).map_err(failed)?;
    tracing::info!(version = %update.version, "update installed; restarting");
    // `restart` runs the normal exit (project saved, devices closed) first.
    app.restart()
}

fn failed(e: tauri_plugin_updater::Error) -> Error {
    Error::new(ErrorCode::Internal, format!("update failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_ui_receives_a_tagged_result() {
        let found = UpdateCheck::Available {
            version: "3.0.1".into(),
            current_version: "3.0.0".into(),
            notes: None,
        };
        assert_eq!(
            serde_json::to_value(found).unwrap(),
            json!({ "status": "available", "version": "3.0.1", "currentVersion": "3.0.0", "notes": null })
        );
        assert_eq!(
            serde_json::to_value(UpdateCheck::NotConfigured).unwrap(),
            json!({ "status": "notConfigured" })
        );
    }
}
