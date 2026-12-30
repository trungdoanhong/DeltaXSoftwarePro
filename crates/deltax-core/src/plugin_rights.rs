//! What a plugin may do beyond its first calls (roadmap stages 24 to 26): read the cell's
//! data, keep files, reach the network, control the cell, run a helper program.
//!
//! Every call comes through [`Engine::plugin_call`], which has checked that the plugin is
//! installed, on, and called by the person at the computer. Here each call checks its own
//! permission, and the control calls go through the engine's commands with
//! [`CommandOrigin::Plugin`], so [`Engine::ensure_control_allowed`] refuses them unless the
//! plugin's switch is on, and the cell refuses them in Auto, after a stop, out of reach.
//!
//! | `method` | permission | `params` | answer |
//! |---|---|---|---|
//! | `programs.dryRun` | `programs.try` (+ `view.draw` with `show`) | `{ program? / source?, device?, maxSeconds?, homed?, path?, pathPoints?, show? }` | the dry run's report; `program` only one it made |
//! | `view.show` | `view.draw` | `{ device, name?, points: [{ x, y, z, tool? }] }` | the path, for the window to draw on the robot |
//! | `vision.jobs` | `camera.read` | – | the Vision jobs: id, name, camera, calibrated, finder |
//! | `vision.picture` | `camera.read` | `{ job }` | `{ job, name, width, height, jpeg, at }` (base64) |
//! | `journal.picture` | `camera.read` | `{ path }` | `{ dataUrl }`: a failed part's picture |
//! | `journal.report` | `journal.read` | `{ from?, to? }` | the production report (default: the last day) |
//! | `devices.list` | `devices.read` | – | the devices with their state |
//! | `devices.log` | `devices.read` | `{ afterSeq?, device?, limit? }` | a page of the log |
//! | `variables.list` | `variables.read` | `{ prefix? }` | the variables |
//! | `variables.get` | `variables.read` | `{ name }` | one variable |
//! | `variables.set` | `variables.write` | `{ name, value, persistent? }` | – |
//! | `files.list` | `files` | `{ path? }` | its folder's entries |
//! | `files.read` | `files` | `{ path, encoding? }` | `{ text }` or `{ base64 }` |
//! | `files.write` | `files` | `{ path, text? / base64?, append? }` | `{ size }` |
//! | `files.delete` | `files` | `{ path }` | – |
//! | `picked.read` | `files.pick` | `{ path, encoding? }` | a file the user picked (the window asks) |
//! | `picked.write` | `files.pick` | `{ path, text? / base64? }` | – |
//! | `picked.export` | `files.pick` + `files` | `{ from, to }` | `{ files }`: copies a folder of its own |
//! | `net.fetch` | `network` | `{ url, method?, headers?, text? / base64? / file?, timeoutMs?, encoding?, saveTo? }` | `{ status, headers, text? / base64? / size }` |
//! | `control.state` | `devices.control` | – | `{ allowed, cell }` |
//! | `control.act` | `devices.control` | `{ device, action }` | the outcome |
//! | `control.run` | `devices.control` | `{ program, device? }` | the program's worker |
//! | `control.stopProgram` | `devices.control` | `{ program }` | the program's worker |
//! | `phone.follow` | `phone` + `devices.control` | `{ device, feed? }` | the lease of the follow |
//! | `helper.state` | `helper` | – | how the app runs its helper program |
//! | `helper.fetch` | `helper` | like `net.fetch`, `{ path }` instead of `url` | like `net.fetch` |
//!
//! `picked.*` are reached only by the window's side of the bridge, after the user chose the
//! file in the system's dialog: the page cannot name a path itself. So is `phone.follow`: the
//! window's drive keeps the rules of a robot that follows a phone.
//!
//! OWNER: ui-plugins with lead (the control gate is the engine's).

use crate::plugins::plain_path;
use crate::Engine;
use base64::Engine as _;
use deltax_contract::*;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The most one call reads or writes in one go (a message of the page is at most 16 MB,
/// base64 makes it a third larger).
const MAX_CHUNK: usize = 12 * 1024 * 1024;
/// The most a plugin keeps in its own folder of a project.
const MAX_FOLDER: u64 = 20 * 1024 * 1024 * 1024;
/// The most a network answer may be, kept in memory or written to its folder.
const MAX_ANSWER: u64 = 2 * 1024 * 1024 * 1024;
const MAX_TIMEOUT: Duration = Duration::from_secs(600);
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// What plugins do now: which may control the cell, and their helper programs.
pub(crate) struct PluginRuntime {
    /// The plugins the person at the computer let control the cell. Never kept.
    control: Mutex<BTreeSet<String>>,
    /// The helper programs, run like the detectors the app starts (one "job" per plugin).
    helpers: deltax_vision::launch::Launcher,
}

impl Default for PluginRuntime {
    fn default() -> Self {
        Self {
            control: Mutex::new(BTreeSet::new()),
            helpers: deltax_vision::launch::Launcher::new(),
        }
    }
}

impl PluginRuntime {
    pub fn stop_helpers(&self) {
        self.helpers.stop_all();
    }
}

fn refused(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::PermissionDenied, message)
}

fn params<T: serde::de::DeserializeOwned>(method: &str, value: Value) -> Result<T> {
    let value = if value.is_null() { json!({}) } else { value };
    serde_json::from_value(value).map_err(|e| Error::invalid(format!("{method}: {e}")))
}

/// `programs.dryRun`: what to try, as `dry_run`'s request; `show` also plays it in the 3D view.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct TryArgs {
    program: Option<String>,
    source: Option<String>,
    device: Option<DeviceId>,
    max_seconds: Option<f64>,
    homed: Option<bool>,
    path: bool,
    path_points: Option<usize>,
    preview_tool_length: Option<f64>,
    show: bool,
}

/// The most points of a path a plugin shows in the 3D view.
pub const MAX_SHOWN_POINTS: usize = 3000;

/// `view.show`: a path planned by a plugin, at the tool's tip in the robot's own mm.
#[derive(Deserialize)]
struct ShowPath {
    device: DeviceId,
    #[serde(default)]
    name: Option<String>,
    points: Vec<ShownPoint>,
}

#[derive(Deserialize)]
struct ShownPoint {
    x: f64,
    y: f64,
    z: f64,
    #[serde(default)]
    tool: Option<bool>,
}

#[derive(Deserialize)]
struct JobArg {
    job: String,
}

#[derive(Deserialize)]
struct PathArg {
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UseFinderArgs {
    job: String,
    /// The names of the finder's classes, by class number.
    classes: Vec<String>,
    #[serde(default)]
    min_confidence: Option<f64>,
}

/// The most classes `vision.useFinder` makes parts for.
const MAX_FINDER_CLASSES: usize = 64;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ReportArgs {
    from: Option<u64>,
    to: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct LogArgs {
    after_seq: Option<u64>,
    device: Option<String>,
    limit: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct PrefixArg {
    prefix: Option<String>,
}

#[derive(Deserialize)]
struct NameArg {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetVar {
    name: String,
    value: VarValue,
    #[serde(default)]
    persistent: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ListArgs {
    path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadArgs {
    path: String,
    #[serde(default)]
    encoding: Encoding,
}

#[derive(Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Encoding {
    #[default]
    Text,
    Base64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WriteArgs {
    path: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    base64: Option<String>,
    #[serde(default)]
    append: bool,
}

#[derive(Deserialize)]
struct ExportArgs {
    from: String,
    to: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchArgs {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    base64: Option<String>,
    /// A file of its own folder sent as the body.
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    encoding: Encoding,
    /// Write the answer's body to this file of its own folder instead of answering it.
    #[serde(default)]
    save_to: Option<String>,
}

#[derive(Deserialize)]
struct ActArgs {
    device: String,
    action: DeviceAction,
}

#[derive(Deserialize)]
struct RunArgs {
    program: String,
    #[serde(default)]
    device: Option<String>,
}

#[derive(Deserialize)]
struct ProgramArg {
    program: String,
}

fn decode(text: Option<String>, base64: Option<String>) -> Result<Vec<u8>> {
    match (text, base64) {
        (Some(text), None) => Ok(text.into_bytes()),
        (None, Some(data)) => base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .map_err(|e| Error::invalid(format!("not base64 ({e})"))),
        (None, None) => Ok(Vec::new()),
        (Some(_), Some(_)) => Err(Error::invalid("give text or base64, not both")),
    }
}

fn encoded(bytes: Vec<u8>, encoding: Encoding) -> Value {
    match encoding {
        Encoding::Text => json!({ "text": String::from_utf8_lossy(&bytes) }),
        Encoding::Base64 => {
            json!({ "base64": base64::engine::general_purpose::STANDARD.encode(bytes) })
        }
    }
}

/// The size of everything under `dir`.
fn folder_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_size(&e.path()),
            Ok(_) => e.metadata().map(|m| m.len()).unwrap_or(0),
            Err(_) => 0,
        })
        .sum()
}

/// Copy `from` into `to`, folders too; symbolic links are left out. Returns the files copied.
fn copy_tree(from: &Path, to: &Path) -> Result<u64> {
    std::fs::create_dir_all(to)?;
    let mut copied = 0;
    for entry in std::fs::read_dir(from)?.flatten() {
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copied += copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target)?;
            copied += 1;
        }
    }
    Ok(copied)
}

/// Whether `url` is at one of `allowed` (`https://host[:port]`), compared as origins.
pub(crate) fn url_allowed(url: &str, allowed: &[String]) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let (Some(host), Some(port)) = (parsed.host_str(), parsed.port_or_known_default()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") || !parsed.username().is_empty() {
        return false;
    }
    allowed.iter().any(|origin| {
        reqwest::Url::parse(origin).is_ok_and(|o| {
            o.scheme() == parsed.scheme()
                && o.host_str().is_some_and(|h| h.eq_ignore_ascii_case(host))
                && o.port_or_known_default() == Some(port)
        })
    })
}

impl Engine {
    // ───────────────────────────── switches ─────────────────────────────

    /// Plugins with a helper program may be installed from a file, and theirs run.
    pub fn plugin_developer_mode(&self) -> bool {
        self.settings.get().plugins.developer_mode
    }

    /// Turn developer mode on or off. Only the person at the computer.
    pub fn plugin_set_developer_mode(&self, on: bool, origin: CommandOrigin) -> Result<Settings> {
        Self::ensure_at_the_computer(&origin, "install, run or change plugins")?;
        let saved = self
            .settings
            .set_plugins(PluginSettings { developer_mode: on })?;
        self.plugin_helpers_sync();
        self.bus.emit(CoreEvent::Plugins {});
        Ok(saved)
    }

    /// Whether plugin `id` may control the cell now: its switch is on, and it is still
    /// installed, on and given `devices.control`.
    pub fn plugin_may_control(&self, id: &str) -> bool {
        if !self.plugin_now.control.lock().contains(id) {
            return false;
        }
        self.plugins.get(id).is_ok_and(|p| {
            p.enabled
                && p.withdrawn.is_none()
                && p.manifest
                    .permissions
                    .contains(&PluginPermission::DevicesControl)
        })
    }

    /// The person at the computer lets plugin `id` control the cell (`on`), or not. Off
    /// again whenever the app starts.
    pub fn plugin_set_control(
        &self,
        id: &str,
        on: bool,
        origin: CommandOrigin,
    ) -> Result<PluginInfo> {
        Self::ensure_at_the_computer(&origin, "install, run or change plugins")?;
        // A grant must not race removal and outlive the plugin it was granted to.
        // Turning control off never waits for an install or a helper to stop.
        let grant = on.then(|| self.plugins.lock.lock());
        let info = self.plugins.get(id)?;
        if on {
            if !info
                .manifest
                .permissions
                .contains(&PluginPermission::DevicesControl)
            {
                return Err(refused(format!(
                    "plugin {id} was not given \"devices.control\""
                )));
            }
            if !info.enabled || info.withdrawn.is_some() {
                return Err(refused(format!("plugin {id} is turned off")));
            }
        }
        let changed = {
            let mut control = self.plugin_now.control.lock();
            if on {
                control.insert(id.to_string())
            } else {
                control.remove(id)
            }
        };
        drop(grant);
        if changed {
            self.production.note_plugin(PluginCommand {
                at: now_ms(),
                plugin: id.to_string(),
                name: info.manifest.name["en"].clone(),
                what: if on {
                    "allowed to control the cell".into()
                } else {
                    "no longer allowed to control the cell".into()
                },
                error: None,
            });
            self.bus.emit(CoreEvent::Plugins {});
        }
        Ok(self.plugin_now(info))
    }

    /// `info` with what it does now.
    pub(crate) fn plugin_now(&self, mut info: PluginInfo) -> PluginInfo {
        let id = info.manifest.id.clone();
        info.control = self.plugin_now.control.lock().contains(&id) && info.enabled;
        info.helper_run = self
            .plugin_now
            .helpers
            .runs()
            .into_iter()
            .find(|r| r.job == id);
        info
    }

    /// A plugin was installed, turned on or off, or removed.
    pub(crate) fn plugin_changed(&self, id: &str) {
        let keep = self
            .plugins
            .get(id)
            .is_ok_and(|p| p.enabled && p.withdrawn.is_none());
        if !keep {
            self.plugin_revoke_control(id);
        }
        self.plugin_helpers_sync();
        self.bus.emit(CoreEvent::Plugins {});
    }

    pub(crate) fn plugin_revoke_control(&self, id: &str) {
        if self.plugin_now.control.lock().remove(id) {
            self.production.note_plugin(PluginCommand {
                at: now_ms(),
                plugin: id.to_string(),
                name: self
                    .plugins
                    .get(id)
                    .map(|p| p.manifest.name["en"].clone())
                    .unwrap_or_else(|_| id.to_string()),
                what: "no longer allowed to control the cell (turned off or removed)".into(),
                error: None,
            });
        }
    }

    /// A failed filesystem change can leave a stopped helper or revoked control.
    /// Refresh the panel without restarting a helper from a partially removed folder.
    pub(crate) fn plugin_file_error(&self) {
        self.bus.emit(CoreEvent::Plugins {});
    }

    /// Called under the store lock. Windows keeps a running helper's working directory
    /// open. Drop its job (including the supervisor) and finder before deleting files.
    pub(crate) fn plugin_stop_helper(&self, id: &str) {
        if self.plugin_now.helpers.port_of(id).is_some() {
            self.sync_helpers_except(Some(id));
        }
    }

    /// Run the helper programs of the plugins that may run one, stop the others, and tell
    /// Vision where the finders answer.
    pub(crate) fn plugin_helpers_sync(&self) {
        let _guard = self.plugins.lock.lock();
        self.sync_helpers_except(None);
    }

    fn sync_helpers_except(&self, removing: Option<&str>) {
        let developer = self.plugin_developer_mode();
        let dir = self.data_dir.join("plugins");
        let mut jobs = Vec::new();
        let mut finders = Vec::new();
        for info in self.plugins.list() {
            let Some(helper) = &info.manifest.helper else {
                continue;
            };
            let id = info.manifest.id.clone();
            let allowed = removing != Some(id.as_str())
                && info.enabled
                && info.withdrawn.is_none()
                && info
                    .manifest
                    .permissions
                    .contains(&PluginPermission::Helper)
                && (info.source == PluginSource::Store || developer);
            if !allowed {
                continue;
            }
            let Ok(folder) = self.plugins.helper_folder(&id) else {
                continue;
            };
            // Kept when the plugin is updated (its own folder is replaced), gone when removed.
            let data = self.plugins.helper_data.join(&id);
            let _ = std::fs::create_dir_all(&data);
            let start = DetectorStart {
                command: helper.command.clone(),
                args: helper.args.clone(),
                folder: Some(folder.display().to_string()),
                env: BTreeMap::from([
                    ("DELTAX_PLUGIN".to_string(), id.clone()),
                    ("DELTAX_PLUGIN_DATA".to_string(), data.display().to_string()),
                ]),
            };
            // Installing it was the approval (from the store, or in developer mode).
            let _ = self.plugin_now.helpers.allow(&dir, &start);
            if helper.finder {
                finders.push(id.clone());
            }
            jobs.push(VisionJob {
                id,
                name: info.manifest.name["en"].clone(),
                detector: Some(Detector::External(ExternalDetector {
                    start: Some(start),
                    ..ExternalDetector::default()
                })),
                ..VisionJob::default()
            });
        }
        self.plugin_now.helpers.sync(Some(&dir), &jobs);
        let ports: HashMap<String, u16> = finders
            .into_iter()
            .filter_map(|id| self.plugin_now.helpers.port_of(&id).map(|p| (id, p)))
            .collect();
        self.vision.set_plugin_finders(ports);
    }

    /// How far the project's robots reach from their base, mm: the widest of them.
    pub(crate) fn robots_reach(&self) -> Option<f64> {
        self.plugin_project_reach()
    }

    /// `view.show`: the path checked (a robot of the project, 2 to 3000 finite points, a
    /// short name) and given back for the window to draw. Nothing is kept or sent.
    fn plugin_path(&self, args: ShowPath) -> Result<Value> {
        let robot = self
            .list_devices()
            .into_iter()
            .any(|d| d.config.id == args.device && d.config.kind == DeviceKind::Robot);
        if !robot {
            return Err(Error::not_found(format!("robot {}", args.device)));
        }
        if !(2..=MAX_SHOWN_POINTS).contains(&args.points.len()) {
            return Err(Error::invalid(format!(
                "a path has 2 to {MAX_SHOWN_POINTS} points"
            )));
        }
        let finite = args.points.iter().all(|p| {
            [p.x, p.y, p.z]
                .iter()
                .all(|v| v.is_finite() && v.abs() < 1e6)
        });
        if !finite {
            return Err(Error::invalid("a path's points need finite x, y and z"));
        }
        let name = args.name.unwrap_or_default();
        if name.chars().count() > 60 {
            return Err(Error::invalid("a path's name has at most 60 characters"));
        }
        let points: Vec<Value> = args
            .points
            .iter()
            .map(|p| match p.tool {
                Some(tool) => json!({ "x": p.x, "y": p.y, "z": p.z, "tool": tool }),
                None => json!({ "x": p.x, "y": p.y, "z": p.z }),
            })
            .collect();
        Ok(json!({ "device": args.device, "name": name, "points": points }))
    }

    // ───────────────────────────── the calls ─────────────────────────────

    /// The calls beyond the first ones; `plugin` is installed and on.
    pub(crate) async fn plugin_call_more(
        &self,
        plugin: &PluginInfo,
        method: &str,
        value: Value,
    ) -> Result<Value> {
        let id = plugin.manifest.id.as_str();
        let needs = |permission: PluginPermission| -> Result<()> {
            if plugin.manifest.permissions.contains(&permission) {
                Ok(())
            } else {
                Err(refused(format!(
                    "plugin {id} was not given {:?}, which {method} needs",
                    permission.as_str()
                )))
            }
        };
        match method {
            "vision.jobs" => {
                let jobs: Vec<Value> = self
                    .vision_state()
                    .jobs
                    .into_iter()
                    .map(|job| {
                        let finder = match &job.detector {
                            Some(Detector::External(d)) if d.plugin.is_some() => "plugin",
                            Some(Detector::External(_)) => "detector",
                            None => "app",
                        };
                        json!({
                            "id": job.id,
                            "name": job.name,
                            "camera": job.camera,
                            "finder": finder,
                        })
                    })
                    .collect();
                Ok(Value::Array(jobs))
            }
            "vision.picture" => {
                let arg: JobArg = params(method, value)?;
                let (vision, tool) = (
                    self.vision.clone(),
                    crate::vision_ext::sim_tool(&self.devices),
                );
                let (job, width, height, jpeg) =
                    crate::vision_ext::blocking(move || vision.search_picture(&arg.job, tool))
                        .await?;
                Ok(json!({
                    "job": job.id,
                    "name": job.name,
                    "width": width,
                    "height": height,
                    "jpeg": base64::engine::general_purpose::STANDARD.encode(jpeg),
                    "at": now_ms(),
                }))
            }
            "vision.found" => {
                let arg: JobArg = params(method, value)?;
                let (vision, tool) = (
                    self.vision.clone(),
                    crate::vision_ext::sim_tool(&self.devices),
                );
                let deltax_vision::SearchFound {
                    job,
                    width,
                    height,
                    jpeg,
                    found,
                } = crate::vision_ext::blocking(move || vision.search_found(&arg.job, tool))
                    .await?;
                let names: HashMap<u32, String> =
                    job.parts.iter().map(|p| (p.id, p.name.clone())).collect();
                let parts: Vec<Value> = found
                    .iter()
                    .map(|f| {
                        let [cx, cy] = f.box_centre.unwrap_or([f.u, f.v]);
                        json!({
                            "part": f.part,
                            "name": names.get(&f.part).cloned().unwrap_or_else(|| f.name.clone()),
                            "cx": cx,
                            "cy": cy,
                            "length": f.length,
                            "width": f.width,
                            "angle": f.angle,
                            "unclear": f.unclear.is_some(),
                        })
                    })
                    .collect();
                Ok(json!({
                    "job": job.id,
                    "name": job.name,
                    "width": width,
                    "height": height,
                    "jpeg": base64::engine::general_purpose::STANDARD.encode(jpeg),
                    "at": now_ms(),
                    "parts": parts,
                }))
            }
            "vision.useFinder" => {
                if !plugin.manifest.helper.as_ref().is_some_and(|h| h.finder) {
                    return Err(refused(format!(
                        "plugin {id} brings no finder for Vision (\"helper\": {{ \"finder\": true }})"
                    )));
                }
                let args: UseFinderArgs = params(method, value)?;
                self.plugin_use_finder(id, args)
            }
            "journal.picture" => {
                let arg: PathArg = params(method, value)?;
                Ok(json!({ "dataUrl": self.production_picture(&arg.path)? }))
            }
            "journal.report" => {
                let args: ReportArgs = params(method, value)?;
                let to = args.to.unwrap_or_else(|| now_ms() + 1);
                let from = args.from.unwrap_or(to.saturating_sub(24 * 3600 * 1000));
                Ok(serde_json::to_value(self.production_report(from, to))?)
            }
            "devices.list" => {
                let devices: Vec<Value> = self
                    .list_devices()
                    .into_iter()
                    .map(|d| {
                        json!({
                            "id": d.config.id,
                            "name": d.config.name,
                            "kind": d.config.kind,
                            "model": d.config.profile,
                            "connection": d.connection,
                            "simulated": matches!(d.config.link, LinkConfig::Simulated { .. }),
                            "state": d.state,
                        })
                    })
                    .collect();
                Ok(Value::Array(devices))
            }
            "devices.log" => {
                let args: LogArgs = params(method, value)?;
                let page = self.log_query(LogQuery {
                    device: args.device,
                    after_seq: args.after_seq,
                    limit: args.limit.unwrap_or(200).min(1000),
                    ..LogQuery::default()
                });
                Ok(serde_json::to_value(page)?)
            }
            "programs.dryRun" => {
                let args: TryArgs = params(method, value)?;
                if args.show {
                    // The window shows it; the core only checks the plugin may.
                    needs(PluginPermission::ViewDraw)?;
                }
                if let Some(program) = &args.program {
                    let doc = self.get_program(program)?;
                    if !crate::plugins::made_by(&doc.source, id) {
                        return Err(refused(format!(
                            "plugin {id} tries only the programs it made, or a text"
                        )));
                    }
                }
                let report = self
                    .dry_run(crate::dry_run::DryRunRequest {
                        program: args.program,
                        source: args.source,
                        device: args.device,
                        max_seconds: args.max_seconds,
                        homed: args.homed,
                        path: args.path || args.show,
                        path_points: args.path_points,
                        preview_tool_length: args.preview_tool_length,
                    })
                    .await?;
                Ok(serde_json::to_value(report)?)
            }
            "view.show" => {
                let args: ShowPath = params(method, value)?;
                self.plugin_path(args)
            }
            "variables.list" => {
                let args: PrefixArg = params(method, value)?;
                Ok(serde_json::to_value(self.list_vars(args.prefix))?)
            }
            "variables.get" => {
                let arg: NameArg = params(method, value)?;
                Ok(serde_json::to_value(self.get_var(&arg.name)?)?)
            }
            "variables.set" => {
                let set: SetVar = params(method, value)?;
                self.plugin_set_var(plugin, set)?;
                Ok(Value::Null)
            }
            "files.list" | "files.read" | "files.write" | "files.delete" => {
                let folder = self.plugin_folder(id)?;
                let method = method.to_string();
                crate::vision_ext::blocking(move || files_call(&folder, &method, value)).await
            }
            "picked.read" => {
                let args: ReadArgs = params(method, value)?;
                let size = std::fs::metadata(&args.path)?.len();
                if size > MAX_CHUNK as u64 {
                    return Err(Error::invalid(
                        "the file is larger than 12 MB: a plugin reads larger files from its own folder",
                    ));
                }
                Ok(encoded(std::fs::read(&args.path)?, args.encoding))
            }
            "picked.write" => {
                let args: WriteArgs = params(method, value)?;
                let bytes = decode(args.text, args.base64)?;
                std::fs::write(&args.path, bytes)?;
                Ok(Value::Null)
            }
            "picked.export" => {
                let args: ExportArgs = params(method, value)?;
                let folder = self.plugin_folder(id)?;
                let from = if args.from.trim().is_empty() || args.from.trim() == "." {
                    folder.clone()
                } else {
                    own_path(&folder, &args.from)?
                };
                let to = PathBuf::from(&args.to);
                let files = crate::vision_ext::blocking(move || copy_tree(&from, &to)).await?;
                Ok(json!({ "files": files }))
            }
            "net.fetch" => {
                let args: FetchArgs = params(method, value)?;
                let url = args
                    .url
                    .clone()
                    .ok_or_else(|| Error::invalid("net.fetch: url is missing"))?;
                if !url_allowed(&url, &plugin.manifest.network) {
                    return Err(refused(format!(
                        "plugin {id} may reach only {}: not {url}",
                        plugin.manifest.network.join(", ")
                    )));
                }
                self.plugin_fetch(plugin, &url, args).await
            }
            "helper.state" => Ok(serde_json::to_value(
                self.plugin_now(plugin.clone()).helper_run,
            )?),
            "helper.fetch" => {
                let args: FetchArgs = params(method, value)?;
                let port = self.plugin_now.helpers.port_of(id).ok_or_else(|| {
                    Error::new(
                        ErrorCode::NotConnected,
                        format!("the helper program of plugin {id} does not run"),
                    )
                })?;
                let path = args.path.clone().unwrap_or_default();
                let path = path.trim_start_matches('/');
                let url = format!("http://127.0.0.1:{port}/{path}");
                self.plugin_fetch(plugin, &url, args).await
            }
            "control.state" => Ok(json!({
                "allowed": self.plugin_may_control(id),
                "cell": self.cell_state(),
            })),
            "control.act" | "control.run" | "control.stopProgram" | "phone.follow" => {
                self.plugin_control(plugin, method, value).await
            }
            _ => Err(Error::unsupported(format!(
                "{method:?} is not a plugin call"
            ))),
        }
    }

    /// Vision job `args.job` finds its parts with plugin `id`'s finder: one part for each of
    /// its classes (the parts it already has for a class are kept as the person set them).
    /// The person at the computer asked for it in the plugin's page; refused while a program
    /// runs, as the job may be the one it uses.
    fn plugin_use_finder(&self, id: &str, args: UseFinderArgs) -> Result<Value> {
        const COLOURS: [&str; 6] = [
            "#22c55e", "#3b82f6", "#f59e0b", "#ec4899", "#14b8a6", "#a855f7",
        ];
        let cell = self.cell_state();
        if cell.mode != CellMode::Ready {
            return Err(Error::new(
                ErrorCode::CellAuto,
                "a vision job changes only while no program runs and the cell is not faulted",
            ));
        }
        if args.classes.is_empty() || args.classes.len() > MAX_FINDER_CLASSES {
            return Err(Error::invalid(format!(
                "vision.useFinder: 1 to {MAX_FINDER_CLASSES} classes"
            )));
        }
        let mut job = self.vision.job(&args.job)?;
        let ours =
            matches!(&job.detector, Some(Detector::External(d)) if d.plugin.as_deref() == Some(id));
        let mut detector = match (&job.detector, ours) {
            (Some(Detector::External(d)), true) => d.clone(),
            _ => {
                // Another finder's parts mean nothing to this one (as in the Parts step).
                job.parts.clear();
                ExternalDetector {
                    plugin: Some(id.to_string()),
                    ..ExternalDetector::default()
                }
            }
        };
        if let Some(c) = args.min_confidence {
            if !(0.0..=1.0).contains(&c) {
                return Err(Error::invalid("vision.useFinder: minConfidence is 0 to 1"));
            }
            detector.min_confidence = c;
        }
        job.detector = Some(Detector::External(detector));
        let count = args.classes.len() as i32;
        for part in job.parts.iter_mut() {
            if let Finder::External { class } = part.finder {
                if class >= count {
                    // The model has no such class any more.
                    part.enabled = false;
                }
            }
        }
        for (class, name) in args.classes.iter().enumerate() {
            let class = class as i32;
            if job
                .parts
                .iter()
                .any(|p| p.finder == Finder::External { class })
            {
                continue;
            }
            let next = job.parts.iter().map(|p| p.id).max().unwrap_or(0) + 1;
            let name = name.trim();
            job.parts.push(VisionPart {
                id: next,
                name: if name.is_empty() {
                    format!("Type {class}")
                } else {
                    name.chars().take(60).collect()
                },
                color: COLOURS[(next as usize - 1) % COLOURS.len()].to_string(),
                finder: Finder::External { class },
                tolerance: 0.3,
                enabled: true,
                ..VisionPart::default()
            });
        }
        let saved = self.vision_save_job(job, CommandOrigin::Manual)?;
        let parts: Vec<Value> = saved
            .parts
            .iter()
            .map(|p| {
                let class = match p.finder {
                    Finder::External { class } => Some(class),
                    _ => None,
                };
                json!({ "id": p.id, "name": p.name, "class": class, "enabled": p.enabled })
            })
            .collect();
        Ok(json!({ "job": saved.id, "name": saved.name, "parts": parts }))
    }

    /// `<project>/plugins/<id>/`, made when first used.
    fn plugin_folder(&self, id: &str) -> Result<PathBuf> {
        let project = self.project_info().path;
        if project.trim().is_empty() {
            return Err(Error::invalid("no project is open"));
        }
        let folder = Path::new(&project).join("plugins").join(id);
        std::fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    fn plugin_set_var(&self, plugin: &PluginInfo, set: SetVar) -> Result<()> {
        let name = set.name.trim();
        if name.is_empty() || name.len() > 64 {
            return Err(Error::invalid("a variable's name is 1 to 64 characters"));
        }
        // The taught points of another plugin are that plugin's.
        let theirs = self.plugins.list().into_iter().find(|other| {
            let ns = &other.manifest.namespace;
            other.manifest.id != plugin.manifest.id
                && name.len() > ns.len()
                && name[..ns.len()].eq_ignore_ascii_case(ns)
        });
        if let Some(other) = theirs {
            return Err(refused(format!(
                "{name} belongs to plugin {} (its names begin with {})",
                other.manifest.id, other.manifest.namespace
            )));
        }
        self.set_var(name, set.value, set.persistent, CommandOrigin::Manual)
    }

    async fn plugin_fetch(&self, plugin: &PluginInfo, url: &str, args: FetchArgs) -> Result<Value> {
        let id = plugin.manifest.id.as_str();
        let method = reqwest::Method::from_bytes(
            args.method
                .as_deref()
                .unwrap_or("GET")
                .to_ascii_uppercase()
                .as_bytes(),
        )
        .map_err(|_| Error::invalid("not an HTTP method"))?;
        let body = match &args.file {
            Some(file) => {
                if !plugin
                    .manifest
                    .permissions
                    .contains(&PluginPermission::Files)
                {
                    return Err(refused(format!(
                        "plugin {id} was not given \"files\", which sending a file needs"
                    )));
                }
                let path = own_path(&self.plugin_folder(id)?, file)?;
                tokio::fs::read(&path).await?
            }
            None => decode(args.text.clone(), args.base64.clone())?,
        };
        let save_to = match &args.save_to {
            Some(to) => {
                if !plugin
                    .manifest
                    .permissions
                    .contains(&PluginPermission::Files)
                {
                    return Err(refused(format!(
                        "plugin {id} was not given \"files\", which saving an answer needs"
                    )));
                }
                Some(own_path(&self.plugin_folder(id)?, to)?)
            }
            None => None,
        };
        let timeout = args
            .timeout_ms
            .map(Duration::from_millis)
            .unwrap_or(DEFAULT_TIMEOUT)
            .min(MAX_TIMEOUT);
        crate::plugin_market::ensure_tls_provider();
        let client = reqwest::Client::builder()
            .timeout(timeout)
            // A redirect could lead anywhere: the page follows one itself, if it may.
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("DeltaXSoftwarePro/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| Error::new(ErrorCode::NotConnected, e.to_string()))?;
        let mut request = client.request(method, url);
        for (name, value) in &args.headers {
            let lower = name.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "host" | "cookie" | "connection" | "content-length"
            ) {
                continue;
            }
            request = request.header(name, value);
        }
        let mut response = request
            .body(body)
            .send()
            .await
            .map_err(|e| Error::new(ErrorCode::NotConnected, format!("{url}: {e}")))?;
        let status = response.status().as_u16();
        let headers: BTreeMap<String, String> = response
            .headers()
            .iter()
            .filter(|(name, _)| name.as_str() != "set-cookie")
            .filter_map(|(name, value)| {
                value
                    .to_str()
                    .ok()
                    .map(|v| (name.as_str().to_string(), v.to_string()))
            })
            .collect();
        let limit = if save_to.is_some() {
            MAX_ANSWER
        } else {
            MAX_CHUNK as u64
        };
        let mut out = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| Error::new(ErrorCode::NotConnected, format!("{url}: {e}")))?
        {
            out.extend_from_slice(&chunk);
            if out.len() as u64 > limit {
                return Err(Error::invalid(if save_to.is_some() {
                    "the answer is larger than 2 GB"
                } else {
                    "the answer is larger than 12 MB: save it to a file (saveTo)"
                }));
            }
        }
        match save_to {
            Some(path) => {
                let size = out.len();
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                files::write_bytes(&path, &out)?;
                Ok(json!({ "status": status, "headers": headers, "size": size }))
            }
            None => {
                let mut answer = encoded(out, args.encoding);
                answer["status"] = json!(status);
                answer["headers"] = json!(headers);
                Ok(answer)
            }
        }
    }

    async fn plugin_control(
        &self,
        plugin: &PluginInfo,
        method: &str,
        value: Value,
    ) -> Result<Value> {
        let id = plugin.manifest.id.clone();
        let origin = CommandOrigin::Plugin { plugin: id.clone() };
        let (what, result) = match method {
            "control.act" => {
                let args: ActArgs = params(method, value)?;
                let what = format!("{} {}", args.device.trim(), action_text(&args.action));
                let result = self
                    .device_action(args.device.trim(), args.action, origin)
                    .await
                    .and_then(|outcome| Ok(serde_json::to_value(outcome)?));
                (what, result)
            }
            "control.run" => {
                let args: RunArgs = params(method, value)?;
                let what = format!("run program {}", args.program.trim());
                let result = self
                    .run_program(
                        args.program.trim(),
                        RunOptions {
                            default_device: args.device,
                            from_line: None,
                        },
                        origin,
                    )
                    .and_then(|worker| Ok(serde_json::to_value(worker)?));
                (what, result)
            }
            "phone.follow" => {
                let args: FollowRequest = params(method, value)?;
                let what = format!("{} follows the phone", args.device.trim());
                let result = self
                    .follow_start(args, origin)
                    .await
                    .and_then(|lease| Ok(serde_json::to_value(lease)?));
                (what, result)
            }
            _ => {
                let args: ProgramArg = params(method, value)?;
                let what = format!("stop program {}", args.program.trim());
                let result = self
                    .stop_program(args.program.trim())
                    .await
                    .and_then(|worker| Ok(serde_json::to_value(worker)?));
                (what, result)
            }
        };
        self.production.note_plugin(PluginCommand {
            at: now_ms(),
            plugin: id,
            name: plugin.manifest.name["en"].clone(),
            what,
            error: result.as_ref().err().map(|e| e.message.clone()),
        });
        result
    }
}

/// How an action reads in the journal: `home`, `move to X10 Y0 Z-300`.
fn action_text(action: &DeviceAction) -> String {
    match serde_json::to_value(action) {
        Ok(Value::Object(map)) => {
            let kind = map
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("action")
                .to_string();
            let rest: Vec<String> = map
                .iter()
                .filter(|(k, _)| k.as_str() != "type")
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            if rest.is_empty() {
                kind
            } else {
                format!("{kind} {}", rest.join(" "))
            }
        }
        Ok(Value::String(kind)) => kind,
        _ => "action".into(),
    }
}

/// `path` inside `folder`, refused when it would leave it.
fn own_path(folder: &Path, path: &str) -> Result<PathBuf> {
    if !plain_path(path) {
        return Err(Error::invalid(format!(
            "{path:?} is not a path in the plugin's folder (a/b.txt: no .., no leading / or .)"
        )));
    }
    Ok(folder.join(path.trim()))
}

fn files_call(folder: &Path, method: &str, value: Value) -> Result<Value> {
    match method {
        "files.list" => {
            let args: ListArgs = params(method, value)?;
            let dir = match args.path.as_deref().map(str::trim) {
                None | Some("") | Some(".") => folder.to_path_buf(),
                Some(path) => own_path(folder, path)?,
            };
            let mut entries: Vec<Value> = Vec::new();
            for entry in std::fs::read_dir(&dir)
                .map_err(|_| Error::not_found(format!("no folder {}", dir.display())))?
                .flatten()
            {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64);
                entries.push(json!({
                    "name": name,
                    "dir": meta.is_dir(),
                    "size": if meta.is_dir() { 0 } else { meta.len() },
                    "modified": modified,
                }));
            }
            entries.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
            Ok(Value::Array(entries))
        }
        "files.read" => {
            let args: ReadArgs = params(method, value)?;
            let path = own_path(folder, &args.path)?;
            let size = std::fs::metadata(&path)
                .map_err(|_| Error::not_found(format!("no file {}", args.path)))?
                .len();
            if size > MAX_CHUNK as u64 {
                return Err(Error::invalid(
                    "the file is larger than 12 MB: send it with net.fetch (file) instead of reading it",
                ));
            }
            Ok(encoded(std::fs::read(&path)?, args.encoding))
        }
        "files.write" => {
            let args: WriteArgs = params(method, value)?;
            let path = own_path(folder, &args.path)?;
            let bytes = decode(args.text, args.base64)?;
            if bytes.len() > MAX_CHUNK {
                return Err(Error::invalid(
                    "one write is at most 12 MB (append the rest)",
                ));
            }
            if folder_size(folder) + bytes.len() as u64 > MAX_FOLDER {
                return Err(Error::invalid("a plugin keeps at most 20 GB in a project"));
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if args.append {
                use std::io::Write;
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)?
                    .write_all(&bytes)?;
            } else {
                files::write_bytes(&path, &bytes)?;
            }
            Ok(json!({ "size": std::fs::metadata(&path)?.len() }))
        }
        _ => {
            let args: PathArg = params(method, value)?;
            let path = own_path(folder, &args.path)?;
            match std::fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&path)?,
                Ok(_) => std::fs::remove_file(&path)?,
                Err(_) => return Err(Error::not_found(format!("no file {}", args.path))),
            }
            Ok(Value::Null)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_compared_as_origins() {
        let allowed = vec![
            "https://train.example.com".to_string(),
            "http://192.168.1.50:8000".to_string(),
        ];
        for ok in [
            "https://train.example.com/upload",
            "https://TRAIN.example.com:443/x?y=1",
            "http://192.168.1.50:8000/detect",
        ] {
            assert!(url_allowed(ok, &allowed), "{ok}");
        }
        for bad in [
            "http://train.example.com/upload",
            "https://train.example.com.evil.net/",
            "https://evil.net/?https://train.example.com",
            "http://192.168.1.50:8001/",
            "https://user@train.example.com/",
            "file:///etc/passwd",
            "not a url",
        ] {
            assert!(!url_allowed(bad, &allowed), "{bad}");
        }
    }

    #[test]
    fn own_paths_stay_inside() {
        let folder = Path::new("/p/plugins/com.x.y");
        assert_eq!(
            own_path(folder, "data/a.jpg").unwrap(),
            folder.join("data/a.jpg")
        );
        for bad in ["../a", "/etc/passwd", "a/../../b", ".hidden", "a\\b", ""] {
            assert!(own_path(folder, bad).is_err(), "{bad}");
        }
    }
}
