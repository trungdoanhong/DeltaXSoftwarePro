//! App-wide settings in `<data_dir>/settings.json`.

use crate::fsio::{self, JsonFile};
use deltax_contract::{
    Bus, CoreEvent, Error, ErrorCode, LineSettings, McpSettings, RemoteSettings, Result, Settings,
};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};

const SETTINGS_FILE: &str = "settings.json";
/// Ports below this need elevated rights on most systems.
const MIN_MCP_PORT: u16 = 1024;

/// App-wide settings in `<data_dir>/settings.json`.
pub struct SettingsStore {
    path: PathBuf,
    bus: Bus,
    current: Mutex<Settings>,
}

impl SettingsStore {
    /// Load (defaults when missing; a corrupt file is renamed `settings.json.bad` and
    /// defaults are used).
    pub fn load(data_dir: &Path, bus: Bus) -> Result<Self> {
        std::fs::create_dir_all(data_dir).map_err(|e| fsio::io_error(data_dir, e))?;
        let path = data_dir.join(SETTINGS_FILE);
        let current = match fsio::read_json(&path) {
            JsonFile::Missing => Settings::default(),
            JsonFile::Ok(value) => match serde_json::from_value::<Settings>(value) {
                Ok(settings) => repaired(settings, &path),
                Err(e) => recover(&path, &e.to_string()),
            },
            JsonFile::Corrupt(reason) => recover(&path, &reason),
        };
        Ok(Self {
            path,
            bus,
            current: Mutex::new(current),
        })
    }

    pub fn get(&self) -> Settings {
        self.current.lock().clone()
    }

    /// Replace everything **except** `settings.mcp`, `settings.line` and `settings.remote`,
    /// which are kept as stored: who else may control the cell changes only through
    /// [`Self::set_mcp`], [`Self::set_line`] and [`Self::set_remote`]. Validates (positive timeouts, non-empty jog steps). Saves and
    /// emits `settings`.
    pub fn set(&self, settings: Settings) -> Result<Settings> {
        let mut current = self.current.lock();
        let mut next = settings;
        next.mcp = current.mcp.clone();
        next.line = current.line.clone();
        next.remote = current.remote.clone();
        next.plugins = current.plugins.clone();
        validate(&next)?;
        self.store(&mut current, next)
    }

    /// Replace only `settings.mcp`. Saves and emits `settings`.
    pub fn set_mcp(&self, mcp: McpSettings) -> Result<Settings> {
        if mcp.port < MIN_MCP_PORT {
            return Err(fsio::invalid(format!(
                "MCP port must be {MIN_MCP_PORT} or higher, got {}",
                mcp.port
            )));
        }
        let mut current = self.current.lock();
        let mut next = current.clone();
        next.mcp = mcp;
        self.store(&mut current, next)
    }

    /// Replace only `settings.plugins` (developer mode). Saves and emits `settings`.
    pub fn set_plugins(&self, plugins: deltax_contract::PluginSettings) -> Result<Settings> {
        let mut current = self.current.lock();
        let mut next = current.clone();
        next.plugins = plugins;
        self.store(&mut current, next)
    }

    /// Replace only `settings.remote` (the remote door). Saves and emits `settings`.
    pub fn set_remote(&self, remote: RemoteSettings) -> Result<Settings> {
        if remote.port < MIN_MCP_PORT {
            return Err(fsio::invalid(format!(
                "The remote door's port must be {MIN_MCP_PORT} or higher, got {} (ports below \
                 need administrator rights)",
                remote.port
            )));
        }
        let mut current = self.current.lock();
        let mut next = current.clone();
        next.remote = remote;
        self.store(&mut current, next)
    }

    /// Replace only `settings.line` (the PLC door). Saves and emits `settings`.
    pub fn set_line(&self, line: LineSettings) -> Result<Settings> {
        if line.plc_port < MIN_MCP_PORT {
            return Err(fsio::invalid(format!(
                "The PLC door's port must be {MIN_MCP_PORT} or higher, got {} (ports below \
                 need administrator rights)",
                line.plc_port
            )));
        }
        let mut line = line;
        line.plc_only_from = match line.plc_only_from.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(address) => Some(
                address
                    .parse::<std::net::IpAddr>()
                    .map_err(|_| {
                        fsio::invalid(format!(
                            "\"{address}\" is not an IP address (for example 192.168.1.10)"
                        ))
                    })?
                    .to_string(),
            ),
        };
        let mut current = self.current.lock();
        let mut next = current.clone();
        next.line = line;
        self.store(&mut current, next)
    }

    /// Write first, then publish: a failed write leaves memory and disk in agreement.
    fn store(&self, current: &mut Settings, next: Settings) -> Result<Settings> {
        fsio::write_json(&self.path, &next)?;
        *current = next.clone();
        self.bus.emit(CoreEvent::Settings {
            settings: next.clone(),
        });
        Ok(next)
    }
}

/// What `set` accepts.
fn validate(settings: &Settings) -> Result<()> {
    let invalid = |message: &str| Err(Error::new(ErrorCode::InvalidArgument, message));
    if settings.safety.command_timeout_ms == 0 {
        return invalid("safety.commandTimeoutMs must be greater than 0");
    }
    if settings.safety.motion_timeout_ms == 0 {
        return invalid("safety.motionTimeoutMs must be greater than 0");
    }
    if !settings.safety.speed_limit.is_finite() || settings.safety.speed_limit <= 0.0 {
        return invalid("safety.speedLimit must be a finite number greater than 0");
    }
    if settings.jog.steps.is_empty() {
        return invalid("jog.steps must list at least one step size");
    }
    if settings
        .jog
        .steps
        .iter()
        .any(|s| !s.is_finite() || *s <= 0.0)
    {
        return invalid("jog.steps must be finite numbers greater than 0");
    }
    if !settings.jog.step.is_finite() || settings.jog.step <= 0.0 {
        return invalid("jog.step must be a finite number greater than 0");
    }
    if !settings.jog.feed.is_finite() || settings.jog.feed <= 0.0 {
        return invalid("jog.feed must be a finite number greater than 0");
    }
    if !settings.jog.hold_feed.is_finite() || settings.jog.hold_feed <= 0.0 {
        return invalid("jog.holdFeed must be a finite number greater than 0");
    }
    Ok(())
}

/// A file that parses but holds values `set` would refuse (edited by hand, or written by a
/// build with other rules): keep what is valid, reset the rest to defaults.
fn repaired(mut settings: Settings, path: &Path) -> Settings {
    let defaults = Settings::default();
    let mut fixed = Vec::new();
    if settings.safety.command_timeout_ms == 0 {
        settings.safety.command_timeout_ms = defaults.safety.command_timeout_ms;
        fixed.push("safety.commandTimeoutMs");
    }
    if settings.safety.motion_timeout_ms == 0 {
        settings.safety.motion_timeout_ms = defaults.safety.motion_timeout_ms;
        fixed.push("safety.motionTimeoutMs");
    }
    if !settings.safety.speed_limit.is_finite() || settings.safety.speed_limit <= 0.0 {
        settings.safety.speed_limit = defaults.safety.speed_limit;
        fixed.push("safety.speedLimit");
    }
    let steps_ok = !settings.jog.steps.is_empty()
        && settings.jog.steps.iter().all(|s| s.is_finite() && *s > 0.0);
    if !steps_ok {
        settings.jog.steps = defaults.jog.steps.clone();
        fixed.push("jog.steps");
    }
    if !settings.jog.step.is_finite() || settings.jog.step <= 0.0 {
        settings.jog.step = defaults.jog.step;
        fixed.push("jog.step");
    }
    if !settings.jog.feed.is_finite() || settings.jog.feed <= 0.0 {
        settings.jog.feed = defaults.jog.feed;
        fixed.push("jog.feed");
    }
    if !settings.jog.hold_feed.is_finite() || settings.jog.hold_feed <= 0.0 {
        settings.jog.hold_feed = defaults.jog.hold_feed;
        fixed.push("jog.holdFeed");
    }
    if settings.mcp.port < MIN_MCP_PORT {
        settings.mcp.port = defaults.mcp.port;
        fixed.push("mcp.port");
    }
    if !fixed.is_empty() {
        tracing::warn!(
            file = %path.display(),
            reset = ?fixed,
            "settings file holds invalid values; they were reset to defaults"
        );
    }
    settings
}

/// The file cannot be used at all: keep it as `settings.json.bad`, start from defaults.
fn recover(path: &Path, reason: &str) -> Settings {
    let kept = fsio::quarantine(path);
    tracing::warn!(
        file = %path.display(),
        kept_as = ?kept.as_deref().map(Path::display).map(|d| d.to_string()),
        reason,
        "settings file is unreadable; using defaults"
    );
    // Nothing can be trusted: start like a fresh install.
    Settings::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltax_contract::{Language, Theme};
    use std::fs;

    fn events(rx: &mut tokio::sync::broadcast::Receiver<CoreEvent>) -> Vec<CoreEvent> {
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            out.push(e);
        }
        out
    }

    #[test]
    fn defaults_when_the_file_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("not-created-yet");
        let store = SettingsStore::load(&data, Bus::new()).unwrap();
        // A fresh install moves at the speed each move asks for: the cap is opt-in.
        assert_eq!(store.get(), Settings::default());
        assert!(!store.get().safety.limit_speed);
        // Loading alone does not write anything.
        assert!(!data.join(SETTINGS_FILE).exists());
        assert!(data.is_dir());
    }

    #[test]
    fn corrupt_file_is_kept_as_bad_and_defaults_are_used() {
        for garbage in ["{ this is not json", "[1, 2, 3]", "{\"language\": 42}", ""] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(SETTINGS_FILE);
            fs::write(&path, garbage).unwrap();
            let store = SettingsStore::load(dir.path(), Bus::new()).unwrap();
            assert_eq!(store.get(), Settings::default(), "input {garbage:?}");
            assert!(!path.exists(), "input {garbage:?}");
            assert_eq!(
                fs::read_to_string(dir.path().join("settings.json.bad")).unwrap(),
                garbage
            );
            // The store works normally afterwards.
            let wanted = Settings {
                theme: Theme::Dark,
                ..Settings::default()
            };
            store.set(wanted.clone()).unwrap();
            let again = SettingsStore::load(dir.path(), Bus::new()).unwrap();
            assert_eq!(again.get(), wanted);
        }
    }

    #[test]
    fn set_saves_emits_and_keeps_the_stored_mcp_part() {
        let dir = tempfile::tempdir().unwrap();
        let bus = Bus::new();
        let mut rx = bus.subscribe();
        let store = SettingsStore::load(dir.path(), bus).unwrap();

        let mcp = McpSettings {
            enabled: true,
            allow_control: true,
            port: 40_000,
        };
        let after_mcp = store.set_mcp(mcp.clone()).unwrap();
        assert_eq!(after_mcp.mcp, mcp);

        // A caller that sends its own idea of `mcp` cannot change it through `set`.
        let mut wanted = Settings {
            language: Language::Vi,
            theme: Theme::Light,
            ..Settings::default()
        };
        wanted.safety.command_timeout_ms = 1_234;
        wanted.jog.steps = vec![0.5, 2.0];
        wanted.jog.step = 2.0;
        wanted.jog.feed = 50.0;
        wanted.legacy_import_offered = true;
        wanted.mcp = McpSettings {
            enabled: false,
            allow_control: false,
            port: 1,
        };
        let saved = store.set(wanted.clone()).unwrap();
        let mut expected = wanted;
        expected.mcp = mcp;
        assert_eq!(saved, expected);
        assert_eq!(store.get(), expected);

        let seen = events(&mut rx);
        assert_eq!(seen.len(), 2);
        assert_eq!(
            seen[1],
            CoreEvent::Settings {
                settings: expected.clone()
            }
        );

        // On disk: reloading gives the same settings, the file is pretty JSON with a newline.
        let reloaded = SettingsStore::load(dir.path(), Bus::new()).unwrap();
        assert_eq!(reloaded.get(), expected);
        let text = fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap();
        assert!(text.starts_with("{\n  \"language\": \"vi\",\n"), "{text}");
        assert!(text.ends_with("}\n") && !text.ends_with("\n\n"));
    }

    #[test]
    fn set_rejects_invalid_values_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let bus = Bus::new();
        let mut rx = bus.subscribe();
        let store = SettingsStore::load(dir.path(), bus).unwrap();
        let base = Settings::default();
        type Change = Box<dyn Fn(&mut Settings)>;
        let cases: Vec<(&str, Change)> = vec![
            (
                "command timeout 0",
                Box::new(|s| s.safety.command_timeout_ms = 0),
            ),
            (
                "motion timeout 0",
                Box::new(|s| s.safety.motion_timeout_ms = 0),
            ),
            ("no jog steps", Box::new(|s| s.jog.steps.clear())),
            ("zero jog step in list", Box::new(|s| s.jog.steps.push(0.0))),
            (
                "negative jog step in list",
                Box::new(|s| s.jog.steps.push(-1.0)),
            ),
            (
                "NaN jog step in list",
                Box::new(|s| s.jog.steps.push(f64::NAN)),
            ),
            (
                "infinite jog step in list",
                Box::new(|s| s.jog.steps.push(f64::INFINITY)),
            ),
            ("jog step 0", Box::new(|s| s.jog.step = 0.0)),
            ("jog step NaN", Box::new(|s| s.jog.step = f64::NAN)),
            ("feed 0", Box::new(|s| s.jog.feed = 0.0)),
            ("feed negative", Box::new(|s| s.jog.feed = -5.0)),
            ("feed infinite", Box::new(|s| s.jog.feed = f64::INFINITY)),
            ("speed limit 0", Box::new(|s| s.safety.speed_limit = 0.0)),
            (
                "speed limit NaN",
                Box::new(|s| s.safety.speed_limit = f64::NAN),
            ),
        ];
        for (label, change) in cases {
            let mut bad = base.clone();
            change(&mut bad);
            let err = store.set(bad).unwrap_err();
            assert_eq!(err.code, ErrorCode::InvalidArgument, "{label}");
        }
        assert_eq!(store.get(), base);
        assert!(events(&mut rx).is_empty());
        assert!(!dir.path().join(SETTINGS_FILE).exists());
    }

    #[test]
    fn set_mcp_requires_an_unprivileged_port() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::load(dir.path(), Bus::new()).unwrap();
        for port in [0, 80, 1023] {
            let err = store
                .set_mcp(McpSettings {
                    enabled: true,
                    allow_control: false,
                    port,
                })
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::InvalidArgument);
        }
        assert_eq!(store.get().mcp, McpSettings::default());
        let ok = store
            .set_mcp(McpSettings {
                enabled: true,
                allow_control: false,
                port: 1024,
            })
            .unwrap();
        assert_eq!(ok.mcp.port, 1024);
        assert!(ok.mcp.enabled);
    }

    #[test]
    fn old_and_newer_files_keep_loading() {
        let dir = tempfile::tempdir().unwrap();
        // Only some fields, plus one this version does not know.
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{ "theme": "dark", "jog": { "feed": 80 }, "futureOption": { "a": 1 } }"#,
        )
        .unwrap();
        let store = SettingsStore::load(dir.path(), Bus::new()).unwrap();
        let got = store.get();
        assert_eq!(got.theme, Theme::Dark);
        assert_eq!(got.jog.feed, 80.0);
        assert_eq!(got.jog.steps, Settings::default().jog.steps);
        assert_eq!(got.safety, Settings::default().safety);
        assert!(!dir.path().join("settings.json.bad").exists());
    }

    #[test]
    fn invalid_values_in_a_readable_file_are_reset_one_by_one() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{
                "language": "vi",
                "safety": { "commandTimeoutMs": 0, "motionTimeoutMs": 90000 },
                "jog": { "steps": [], "step": -1, "feed": 0 },
                "mcp": { "enabled": true, "port": 22 }
            }"#,
        )
        .unwrap();
        let got = SettingsStore::load(dir.path(), Bus::new()).unwrap().get();
        let defaults = Settings::default();
        assert_eq!(got.language, Language::Vi);
        assert_eq!(
            got.safety.command_timeout_ms,
            defaults.safety.command_timeout_ms
        );
        assert_eq!(got.safety.motion_timeout_ms, 90_000);
        assert_eq!(got.jog, defaults.jog);
        assert!(got.mcp.enabled);
        assert_eq!(got.mcp.port, defaults.mcp.port);
        // The file was readable, so it is not treated as corrupt.
        assert!(!dir.path().join("settings.json.bad").exists());
    }

    #[test]
    fn a_failed_write_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let bus = Bus::new();
        let mut rx = bus.subscribe();
        let store = SettingsStore::load(dir.path(), bus).unwrap();
        // Make the target impossible to replace: a non-empty folder with the file's name.
        let blocker = dir.path().join(SETTINGS_FILE);
        fs::create_dir(&blocker).unwrap();
        fs::write(blocker.join("x"), b"x").unwrap();
        let wanted = Settings {
            theme: Theme::Dark,
            ..Settings::default()
        };
        assert!(store.set(wanted).is_err());
        assert_eq!(store.get(), Settings::default());
        assert!(events(&mut rx).is_empty());
    }
}
