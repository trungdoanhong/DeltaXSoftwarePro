//! The access token and the discovery file that lets `<app> mcp` find the running app.
//!
//! Both live in the app's data dir (the one given to `Engine::new`):
//! - `mcp-token`: 64 hex characters, created when the server is first enabled, replaced by
//!   "regenerate token". Readable by the owner only on Unix (0600).
//! - `mcp.json`: `{url, token, pid, version}`, present only while the in-app server runs
//!   (0600 on Unix). It can be stale after a crash, so readers must check it:
//!   [`read_live_discovery`] drops a file whose process is gone, and the stdio proxy treats
//!   a refused connection as "the app is not running".

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::Path;

pub(crate) const DISCOVERY_FILE: &str = "mcp.json";
pub(crate) const TOKEN_FILE: &str = "mcp-token";
/// Shortest token the HTTP server accepts to start with.
pub(crate) const MIN_TOKEN_LEN: usize = 32;

/// Written by the app while its MCP server runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Discovery {
    /// `http://127.0.0.1:<port>/mcp`.
    pub url: String,
    pub token: String,
    /// Process that serves `url`.
    pub pid: u32,
    /// App version, for a warning when the app and the CLI differ.
    pub version: String,
}

pub(crate) fn write_discovery(dir: &Path, discovery: &Discovery) -> io::Result<()> {
    let json = serde_json::to_string_pretty(discovery).map_err(io::Error::other)?;
    write_private(&dir.join(DISCOVERY_FILE), json.as_bytes())
}

/// The discovery file as written, without checking that it is still true.
pub(crate) fn read_discovery(dir: &Path) -> Option<Discovery> {
    let text = fs::read_to_string(dir.join(DISCOVERY_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Why no running app was found through the discovery file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NoApp {
    /// No (readable) discovery file: the app is closed or its AI control server is off.
    Missing,
    /// The file names a process that no longer exists (the app crashed or was killed).
    Stale { pid: u32 },
}

impl std::fmt::Display for NoApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoApp::Missing => f.write_str("no running AI control server was found"),
            NoApp::Stale { pid } => write!(
                f,
                "the app that wrote the discovery file (process {pid}) is no longer running"
            ),
        }
    }
}

/// The discovery file, only when the process that wrote it is still alive.
pub(crate) fn read_live_discovery(dir: &Path) -> Result<Discovery, NoApp> {
    let discovery = read_discovery(dir).ok_or(NoApp::Missing)?;
    if pid_alive(discovery.pid) {
        Ok(discovery)
    } else {
        Err(NoApp::Stale { pid: discovery.pid })
    }
}

/// Delete the discovery file unless another live process owns it.
pub(crate) fn remove_discovery(dir: &Path) {
    match read_discovery(dir) {
        Some(other) if other.pid != std::process::id() && pid_alive(other.pid) => {}
        _ => {
            let _ = fs::remove_file(dir.join(DISCOVERY_FILE));
        }
    }
}

/// 32 random bytes as 64 lowercase hex characters.
pub(crate) fn generate_token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| io::Error::other(format!("no random numbers from the OS: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The saved token, if any. Empty or malformed files count as missing.
pub(crate) fn read_token(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join(TOKEN_FILE)).ok()?;
    let token = text.trim();
    (token.len() >= MIN_TOKEN_LEN && token.chars().all(|c| c.is_ascii_alphanumeric()))
        .then(|| token.to_string())
}

pub(crate) fn load_or_create_token(dir: &Path) -> io::Result<String> {
    match read_token(dir) {
        Some(token) => Ok(token),
        None => regenerate_token(dir),
    }
}

/// Replace the token file with a fresh token.
pub(crate) fn regenerate_token(dir: &Path) -> io::Result<String> {
    let token = generate_token()?;
    write_private(&dir.join(TOKEN_FILE), token.as_bytes())?;
    Ok(token)
}

/// Atomic write (temp file + rename); the file is readable by its owner only on Unix.
fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        io::Write::write_all(&mut file, contents)?;
        file.sync_all()?;
    }
    #[cfg(unix)]
    {
        // `mode` above is ignored when a leftover temp file already existed.
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Whether a process with this id exists.
pub(crate) fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }
    pid_alive_os(pid)
}

#[cfg(unix)]
fn pid_alive_os(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 sends nothing; it only checks that the process exists.
    let result = unsafe { libc::kill(pid, 0) };
    // EPERM: the process exists but belongs to someone else.
    result == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(windows)]
fn pid_alive_os(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    const ERROR_ACCESS_DENIED: i32 = 5;
    // SAFETY: plain Win32 calls; the handle is closed before returning.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            // Access denied still means that the process exists.
            return io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED);
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        ok && code == STILL_ACTIVE as u32
    }
}

#[cfg(not(any(unix, windows)))]
fn pid_alive_os(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A process id that cannot exist (above every OS's pid range, still a valid `pid_t`).
    const DEAD_PID: u32 = i32::MAX as u32 - 1;

    #[test]
    fn token_is_created_once_kept_private_and_replaced_on_demand() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_token(dir.path()).is_none());
        let token = load_or_create_token(dir.path()).unwrap();
        assert_eq!(token.len(), 64);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(load_or_create_token(dir.path()).unwrap(), token);

        let replaced = regenerate_token(dir.path()).unwrap();
        assert_ne!(replaced, token);
        assert_eq!(read_token(dir.path()).unwrap(), replaced);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join(TOKEN_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn tokens_are_random() {
        let a = generate_token().unwrap();
        let b = generate_token().unwrap();
        assert_ne!(a, b);
        assert_ne!(a, "0".repeat(64));
    }

    #[test]
    fn a_damaged_token_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["", "short", "has spaces in the middle of the token text!!"] {
            fs::write(dir.path().join(TOKEN_FILE), bad).unwrap();
            assert!(read_token(dir.path()).is_none(), "{bad:?}");
        }
        let token = load_or_create_token(dir.path()).unwrap();
        assert_eq!(token.len(), 64);
        // Surrounding whitespace (an editor's trailing newline) is fine.
        fs::write(dir.path().join(TOKEN_FILE), format!("{token}\n")).unwrap();
        assert_eq!(read_token(dir.path()).unwrap(), token);
    }

    #[test]
    fn discovery_roundtrip_is_private_and_removed_by_its_owner() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_live_discovery(dir.path()), Err(NoApp::Missing));
        let discovery = Discovery {
            url: "http://127.0.0.1:38440/mcp".into(),
            token: "t".repeat(64),
            pid: std::process::id(),
            version: "3.0.0".into(),
        };
        write_discovery(dir.path(), &discovery).unwrap();
        assert_eq!(read_live_discovery(dir.path()), Ok(discovery.clone()));
        let text = fs::read_to_string(dir.path().join(DISCOVERY_FILE)).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        let mut keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["pid", "token", "url", "version"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join(DISCOVERY_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        remove_discovery(dir.path());
        assert!(read_discovery(dir.path()).is_none());
    }

    #[test]
    fn a_stale_discovery_file_is_recognised_and_cleaned_up() {
        let dir = tempfile::tempdir().unwrap();
        let stale = Discovery {
            url: "http://127.0.0.1:9/mcp".into(),
            token: "t".repeat(64),
            pid: DEAD_PID,
            version: "3.0.0".into(),
        };
        write_discovery(dir.path(), &stale).unwrap();
        assert_eq!(
            read_live_discovery(dir.path()),
            Err(NoApp::Stale { pid: DEAD_PID })
        );
        // Nobody owns it any more, so anyone may delete it.
        remove_discovery(dir.path());
        assert!(read_discovery(dir.path()).is_none());

        // Garbage is treated as missing and removed too.
        fs::write(dir.path().join(DISCOVERY_FILE), "{ not json").unwrap();
        assert_eq!(read_live_discovery(dir.path()), Err(NoApp::Missing));
        remove_discovery(dir.path());
        assert!(!dir.path().join(DISCOVERY_FILE).exists());
    }

    #[test]
    fn another_live_process_keeps_its_discovery_file() {
        let dir = tempfile::tempdir().unwrap();
        // The parent of the test process is alive for as long as the test runs.
        #[cfg(unix)]
        let other = std::os::unix::process::parent_id();
        #[cfg(not(unix))]
        let other = std::process::id();
        let theirs = Discovery {
            url: "http://127.0.0.1:38440/mcp".into(),
            token: "t".repeat(64),
            pid: other,
            version: "3.0.0".into(),
        };
        write_discovery(dir.path(), &theirs).unwrap();
        remove_discovery(dir.path());
        #[cfg(unix)]
        assert_eq!(read_discovery(dir.path()), Some(theirs));
    }

    #[test]
    fn process_liveness() {
        assert!(pid_alive(std::process::id()));
        assert!(!pid_alive(0));
        assert!(!pid_alive(DEAD_PID));
    }
}
