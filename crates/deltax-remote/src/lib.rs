//! The remote door: the app's own interface in the browser of a phone or laptop on the same
//! network.
//!
//! - Off by default (`settings.remote`), like every door. `deltax-pro serve` runs the app
//!   without a window; there the door is the interface and is always open.
//! - By default a browser must be **paired** once with a six-digit code shown at the app.
//!   Installations can also opt into temporary Operator sessions on a trusted subnet.
//!   An **operator** gets the operator screen and can run, stop and home the
//!   cell. With the engineer password it becomes an **engineer** for a few hours.
//! - Every call goes to the same [`Engine`] methods the app's window uses, with the origin
//!   [`deltax_core::CommandOrigin::Api`] (the door `remote` in the production journal).
//!
//! See [`server`] for what is checked on every request and what is not (no encryption).

mod dispatch;
mod server;
mod store;

use deltax_core::{Engine, Error, RemoteSettings, RemoteStatus, Result};
use server::Door;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use store::PAIRING_TTL_MS;

/// One file of the interface.
pub struct Asset {
    pub bytes: Vec<u8>,
    /// The content type, e.g. `text/html`.
    pub mime: String,
}

/// Where the interface's files come from: `index.html`, `assets/index-abc123.js`…
pub type Assets = Arc<dyn Fn(&str) -> Option<Asset> + Send + Sync>;

/// The files of a built interface in a folder (`dist`).
pub fn assets_from_dir(dir: PathBuf) -> Assets {
    Arc::new(move |path: &str| {
        // Only plain relative paths: nothing leaves the folder.
        if path.is_empty()
            || Path::new(path)
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return None;
        }
        let bytes = std::fs::read(dir.join(path)).ok()?;
        Some(Asset {
            bytes,
            mime: mime_of(path).to_string(),
        })
    })
}

/// No interface files (a build made for development): the door explains what is missing.
pub fn no_assets() -> Assets {
    Arc::new(|_| None)
}

/// The content type of a file of the interface, by its extension.
pub fn mime_of(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// How the app runs without a window.
#[derive(Clone, Copy, Debug, Default)]
pub struct Headless {
    /// Listen here instead of the saved port.
    pub port: Option<u16>,
}

/// Opens and closes the door to match the settings, and answers for it at the app.
pub struct RemoteController {
    door: Arc<Door>,
    headless: Option<Headless>,
    /// Serialises `apply` and the setters.
    state: tokio::sync::Mutex<Option<server::Server>>,
}

impl RemoteController {
    /// `headless`: the app has no window; the door is always open.
    pub fn new(engine: Arc<Engine>, assets: Assets, headless: Option<Headless>) -> Arc<Self> {
        Arc::new(Self {
            door: Arc::new(Door::new(engine, assets, headless.is_some())),
            headless,
            state: tokio::sync::Mutex::new(None),
        })
    }

    fn engine(&self) -> &Arc<Engine> {
        &self.door.engine
    }

    /// Open or close the door so that it matches `settings.remote` (call once at startup).
    pub async fn apply(&self) -> RemoteStatus {
        let mut state = self.state.lock().await;
        self.apply_locked(&mut state).await
    }

    async fn apply_locked(&self, state: &mut Option<server::Server>) -> RemoteStatus {
        let settings = self.engine().get_settings().remote;
        let wanted = self.headless.is_some() || settings.enabled;
        let port = self.headless.and_then(|h| h.port).unwrap_or(settings.port);
        let open_on = state.as_ref().map(server::Server::port);
        // Port 0 (tests): any port that is open is the right one.
        let right_port = open_on.is_some_and(|open| port == 0 || open == port);
        if wanted && right_port {
            return self.door.status(true);
        }
        if let Some(server) = state.take() {
            server.shutdown().await;
            self.door.set_listening(None, None);
        }
        if wanted {
            match server::serve(self.door.clone(), port).await {
                Ok(server) => {
                    self.door.set_listening(Some(server.port()), None);
                    *state = Some(server);
                }
                Err(e) => {
                    let reason = if e.kind() == std::io::ErrorKind::AddrInUse {
                        format!("Port {port} is used by another program. Choose another port.")
                    } else {
                        format!("The remote door could not open on port {port}: {e}")
                    };
                    tracing::warn!(error = %e, port, "remote door did not open");
                    self.door.set_listening(None, Some(reason));
                }
            }
        }
        self.door.status(true)
    }

    pub async fn status(&self) -> RemoteStatus {
        self.door.status(true)
    }

    /// The port the door listens on now, if it is open.
    pub async fn port(&self) -> Option<u16> {
        self.state.lock().await.as_ref().map(server::Server::port)
    }

    pub async fn set_enabled(&self, enabled: bool) -> Result<RemoteStatus> {
        self.change(|remote| remote.enabled = enabled).await
    }

    /// Change the port (the door moves at once when it is open).
    pub async fn set_port(&self, port: u16) -> Result<RemoteStatus> {
        self.change(|remote| remote.port = port).await
    }

    async fn change(&self, edit: impl FnOnce(&mut RemoteSettings)) -> Result<RemoteStatus> {
        if self.headless.is_some() {
            return Err(Error::new(
                deltax_core::ErrorCode::Unsupported,
                "The app runs without a window: the remote door is its interface. Its port is set where the app is started.",
            ));
        }
        let mut state = self.state.lock().await;
        let mut remote = self.engine().get_settings().remote;
        edit(&mut remote);
        self.engine()
            .set_remote_settings(remote, deltax_core::CommandOrigin::Manual)?;
        Ok(self.apply_locked(&mut state).await)
    }

    /// Show a new pairing code (valid for [`PAIRING_TTL_MS`]).
    pub async fn start_pairing(&self) -> Result<RemoteStatus> {
        self.door.start_pairing()
    }

    pub async fn cancel_pairing(&self) -> Result<RemoteStatus> {
        self.door.cancel_pairing()
    }

    /// Unpair a browser: its next request is refused and its event stream ends.
    pub async fn remove_device(&self, id: &str) -> Result<RemoteStatus> {
        self.door.remove_device(id)
    }

    /// Give a paired device exactly these extra rights.
    pub async fn set_grants(
        &self,
        id: &str,
        grants: Vec<deltax_core::DeviceGrant>,
    ) -> Result<RemoteStatus> {
        self.door.set_grants(id, grants)
    }

    pub async fn shutdown(&self) {
        let mut state = self.state.lock().await;
        if let Some(server) = state.take() {
            server.shutdown().await;
        }
        self.door.set_listening(None, None);
    }
}

/// Make a pairing code for the door of the app whose data is in `data_dir`, from a command
/// line (`deltax-pro remote pair`). A door that is running takes it at once.
pub fn pairing_code_for(data_dir: &Path) -> Result<deltax_core::PairingCode> {
    store::Store::load(data_dir).start_pairing()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_only_from_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("ui")).unwrap();
        std::fs::write(dir.path().join("ui/index.html"), "<html>").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "no").unwrap();
        let assets = assets_from_dir(dir.path().join("ui"));
        assert_eq!(
            assets("index.html").unwrap().mime,
            "text/html; charset=utf-8"
        );
        assert!(assets("../secret.txt").is_none());
        assert!(assets("/etc/passwd").is_none());
        assert!(assets("").is_none());
        assert!(assets("missing.js").is_none());
    }

    #[test]
    fn content_types_follow_the_extension() {
        assert_eq!(
            mime_of("assets/index-abc.js"),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(mime_of("assets/index-abc.css"), "text/css; charset=utf-8");
        assert_eq!(mime_of("favicon.svg"), "image/svg+xml");
        assert_eq!(mime_of("file"), "application/octet-stream");
    }
}
