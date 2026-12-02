//! Logging: stderr + daily-rotated file `deltax-pro.<date>.log` in the app log dir
//! (macOS `~/Library/Logs/com.deltaxrobotics.softwarepro`, Windows
//! `%LOCALAPPDATA%\com.deltaxrobotics.softwarepro\logs`, Linux
//! `~/.local/share/com.deltaxrobotics.softwarepro/logs`). Filter with `RUST_LOG`.
//!
//! Logging starts before Tauri does, so that a failure while the window and its webview are
//! created (a missing WebView2 runtime, for example) is in the file too. Panics on any thread
//! are written to the log before the default hook prints them.

use std::path::PathBuf;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::prelude::*;
use tracing_subscriber::{fmt, EnvFilter};

const DEFAULT_FILTER: &str = "info";
const KEEP_LOG_FILES: usize = 7;
const FILE_PREFIX: &str = "deltax-pro";

/// The folder Tauri calls `app_log_dir()`, computed without an app handle (same rule as
/// Tauri's path resolver; `setup` warns if the two ever differ).
pub fn log_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let dir = dirs::home_dir().map(|home| {
        home.join("Library")
            .join("Logs")
            .join(deltax_core::APP_IDENTIFIER)
    });
    #[cfg(not(target_os = "macos"))]
    let dir =
        dirs::data_local_dir().map(|data| data.join(deltax_core::APP_IDENTIFIER).join("logs"));
    dir
}

/// Start logging and install the panic hook. Safe to call more than once.
pub fn init() {
    let filter =
        || EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_FILTER));

    let file_layer = log_dir()
        .and_then(|dir| {
            std::fs::create_dir_all(&dir).ok()?;
            RollingFileAppender::builder()
                .rotation(Rotation::DAILY)
                .filename_prefix(FILE_PREFIX)
                .filename_suffix("log")
                .max_log_files(KEEP_LOG_FILES)
                .build(dir)
                .ok()
        })
        .map(|appender| {
            // The appender writes each line straight to the file (no background worker), so
            // the last lines before a crash or `process::exit` are never lost.
            fmt::layer()
                .with_ansi(false)
                .with_writer(appender)
                .with_filter(filter())
        });

    let stderr_layer = fmt::layer()
        .with_writer(std::io::stderr)
        .with_filter(filter());

    // `try_init` fails when a subscriber is already installed (a second call, tests): then
    // the panic hook is in place as well.
    if tracing_subscriber::registry()
        .with(stderr_layer)
        .with(file_layer)
        .try_init()
        .is_err()
    {
        return;
    }

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        tracing::error!(thread = thread.name().unwrap_or("unnamed"), "panic: {info}");
        default_hook(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_dir_is_inside_the_app_folder() {
        let dir = log_dir().expect("this platform has a home folder");
        assert!(dir.is_absolute());
        let text = dir.to_string_lossy();
        assert!(text.contains(deltax_core::APP_IDENTIFIER), "{text}");
        #[cfg(target_os = "macos")]
        assert!(text.ends_with(&format!("Library/Logs/{}", deltax_core::APP_IDENTIFIER)));
        #[cfg(not(target_os = "macos"))]
        assert!(dir.ends_with("logs"));
    }
}
