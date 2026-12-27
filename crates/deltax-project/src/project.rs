//! The open project: a folder of plain text files that saves itself, and the project's
//! variable store.
//!
//! Locks, in the only order they are ever nested:
//!
//! ```text
//! ops  (one disk operation / project switch at a time)
//!   └─ state  (in-memory project; held for microseconds, never across file I/O)
//!        └─ signal  (wake-up times of the autosave thread)
//! ```
//!
//! Variable reads and writes take `state` only, so a script that writes variables at a high
//! rate never waits for the disk.

use crate::fsio::{self, JsonFile};
use crate::recent::RecentList;
use deltax_contract::*;
use parking_lot::{Condvar, Mutex, MutexGuard};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Version of the project folder layout written by this build.
pub(crate) const SCHEMA_VERSION: u64 = 1;

const PROJECT_FILE: &str = "project.json";
const DEVICES_FILE: &str = "devices.json";
const VARIABLES_FILE: &str = "variables.json";
const LAYOUT_FILE: &str = "layout.json";
const PROGRAMS_DIR: &str = "programs";
const PROGRAMS_INDEX: &str = "programs.json";
const TRASH_DIR: &str = ".trash";
const PROGRAM_EXT: &str = "gscript";
/// Program files `import_program` accepts.
const IMPORT_EXTENSIONS: [&str; 5] = ["gcode", "gscript", "nc", "dtgc", "txt"];
/// Larger files are refused: they are not hand-written programs.
const MAX_PROGRAM_BYTES: u64 = 32 * 1024 * 1024;
/// Folder name of the implicit first project.
const DEFAULT_PROJECT_NAME: &str = "Default";
const MAX_NAME_CHARS: usize = 100;
const MAX_VAR_NAME_BYTES: usize = 200;

/// A change reaches the disk at most this long after it was made.
const AUTOSAVE_DELAY: Duration = Duration::from_millis(250);
/// A save that failed is tried again after this long, also when nothing changes.
const RETRY_SAVE: Duration = Duration::from_secs(5);
/// Variable changes that follow each other faster than this are sent as one `vars` event.
const VAR_EVENT_WINDOW: Duration = Duration::from_millis(50);

// ───────────────────────────── in-memory project ─────────────────────────────

/// Which files have changes that are not on disk yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Dirty {
    project: bool,
    devices: bool,
    variables: bool,
    layout: bool,
    programs: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Project,
    Devices,
    Variables,
    Layout,
    Programs,
}

impl Dirty {
    fn any(&self) -> bool {
        self.project || self.devices || self.variables || self.layout || self.programs
    }

    fn set(&mut self, part: Part) {
        match part {
            Part::Project => self.project = true,
            Part::Devices => self.devices = true,
            Part::Variables => self.variables = true,
            Part::Layout => self.layout = true,
            Part::Programs => self.programs = true,
        }
    }

    fn merge(&mut self, other: Dirty) {
        self.project |= other.project;
        self.devices |= other.devices;
        self.variables |= other.variables;
        self.layout |= other.layout;
        self.programs |= other.programs;
    }
}

/// A person has checked a program on its real devices.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ProgramCheck {
    /// SHA-256 of the text that was checked: another text is another program.
    text: String,
    devices: Vec<DeviceId>,
    /// The variables the text names: a point among them that moves takes the check back.
    #[serde(default)]
    names: Vec<String>,
}

impl ProgramCheck {
    /// The program goes by the variable `name` (or a coordinate or an item of it).
    fn names(&self, name: &str) -> bool {
        self.names.iter().any(|n| {
            n.strip_prefix(name)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
    }
}

fn text_id(source: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(source.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Who writes a variable, for the checks of the programs that go by it.
#[derive(Clone, Copy)]
enum Writer<'a> {
    /// A person, a plugin, an AI assistant: every program that goes by a moved point has to
    /// be checked again.
    Anyone,
    /// A running program: it was checked with what it does itself.
    Program(&'a str),
    /// The operator, a value the engineer lets them change: that is part of the check.
    Allowed,
}

/// What `programs/programs.json` remembers about one program.
#[derive(Clone, Debug, PartialEq)]
struct ProgramRecord {
    /// The name the user typed; the id is its slug.
    name: String,
    default_device: Option<DeviceId>,
    /// Place in the start list of **Run project** (1 first).
    start_order: Option<u32>,
    revision: u64,
    updated_at: u64,
    /// File name the program was imported from (keeps the original extension).
    imported_from: Option<String>,
    /// Anything the user should know about how the text was stored.
    note: Option<String>,
    check: Option<ProgramCheck>,
    /// The entry was written before programs had a check of their own (1.0.0-beta.8).
    no_check_yet: bool,
}

impl ProgramRecord {
    fn new(name: &str, now: u64) -> Self {
        Self {
            name: name.to_string(),
            default_device: None,
            start_order: None,
            revision: 1,
            updated_at: now,
            imported_from: None,
            note: None,
            check: None,
            no_check_yet: false,
        }
    }

    fn meta(&self, id: &str) -> ProgramMeta {
        ProgramMeta {
            id: id.to_string(),
            name: self.name.clone(),
            file: program_file_name(id),
            default_device: self.default_device.clone(),
            start_order: self.start_order,
            checked_on: self
                .check
                .as_ref()
                .map_or_else(Vec::new, |c| c.devices.clone()),
            revision: self.revision,
            updated_at: self.updated_at,
        }
    }
}

/// Variable changes waiting to be sent as one event.
#[derive(Default)]
struct VarBatch {
    /// Name → new entry, or `None` when it was removed.
    pending: BTreeMap<String, Option<VarEntry>>,
    last_emit: Option<Instant>,
}

struct State {
    dir: PathBuf,
    is_default: bool,
    name: String,
    created_at: u64,
    updated_at: u64,
    /// Fields of `project.json` this version does not know; written back untouched.
    extra: Map<String, Value>,
    devices: Vec<DeviceConfig>,
    programs: BTreeMap<ProgramId, ProgramRecord>,
    /// Persistent and runtime variables together.
    vars: BTreeMap<String, VarEntry>,
    layout: Option<Value>,
    dirty: Dirty,
    var_batch: VarBatch,
}

impl State {
    fn info(&self) -> ProjectInfo {
        ProjectInfo {
            name: self.name.clone(),
            path: self.dir.display().to_string(),
            is_default: self.is_default,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }

    /// Something of the project's content (name, devices, programs) changed.
    fn touch(&mut self, now: u64) {
        self.updated_at = self.updated_at.max(now);
        self.dirty.project = true;
    }
}

/// A project read from disk (or a new one), before it becomes the open project.
struct Loaded {
    dir: PathBuf,
    name: String,
    created_at: u64,
    updated_at: u64,
    extra: Map<String, Value>,
    devices: Vec<DeviceConfig>,
    programs: BTreeMap<ProgramId, ProgramRecord>,
    vars: BTreeMap<String, VarEntry>,
    layout: Option<Value>,
    dirty: Dirty,
}

impl Loaded {
    fn fresh(dir: PathBuf, name: String, now: u64) -> Self {
        Self {
            dir,
            name,
            created_at: now,
            updated_at: now,
            extra: Map::new(),
            devices: Vec::new(),
            programs: BTreeMap::new(),
            vars: BTreeMap::new(),
            layout: None,
            dirty: Dirty {
                project: true,
                ..Dirty::default()
            },
        }
    }

    fn into_state(self, projects_dir: &Path) -> State {
        let is_default = fsio::same_path(&self.dir, &projects_dir.join(DEFAULT_PROJECT_NAME));
        State {
            dir: self.dir,
            is_default,
            name: self.name,
            created_at: self.created_at,
            updated_at: self.updated_at,
            extra: self.extra,
            devices: self.devices,
            programs: self.programs,
            vars: self.vars,
            layout: self.layout,
            dirty: self.dirty,
            var_batch: VarBatch::default(),
        }
    }
}

// ───────────────────────────── file formats ─────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectOut<'a> {
    schema_version: u64,
    name: &'a str,
    created_at: u64,
    updated_at: u64,
    #[serde(flatten)]
    extra: &'a Map<String, Value>,
}

/// One entry of `variables.json`: the value's own JSON (`type`, `value`) plus a timestamp.
#[derive(Serialize)]
struct VarOut<'a> {
    #[serde(flatten)]
    value: &'a VarValue,
    #[serde(rename = "updatedAt")]
    updated_at: u64,
    #[serde(rename = "taughtBy", skip_serializing_if = "Option::is_none")]
    taught_by: Option<&'a str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgramOut<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    default_device: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    start_order: Option<u32>,
    revision: u64,
    updated_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    imported_from: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'a str>,
    /// Written always: an entry without it is from before.
    check: Option<&'a ProgramCheck>,
}

mod rename;

fn variable_bytes(vars: &BTreeMap<String, VarEntry>) -> Result<Vec<u8>> {
    let out: BTreeMap<&str, VarOut<'_>> = vars
        .values()
        .filter(|entry| entry.persistent)
        .map(|entry| {
            (
                entry.name.as_str(),
                VarOut {
                    value: &entry.value,
                    updated_at: entry.updated_at,
                    taught_by: entry.taught_by.as_deref(),
                },
            )
        })
        .collect();
    fsio::to_pretty_json(&out)
}

enum Action {
    Write(Vec<u8>),
    Remove,
}

struct Job {
    part: Part,
    path: PathBuf,
    action: Action,
}

/// Serialise every part marked in `dirty`.
fn build_jobs(st: &State, dirty: Dirty) -> Result<Vec<Job>> {
    let mut jobs = Vec::new();
    if dirty.project {
        let out = ProjectOut {
            schema_version: SCHEMA_VERSION,
            name: &st.name,
            created_at: st.created_at,
            updated_at: st.updated_at,
            extra: &st.extra,
        };
        jobs.push(Job {
            part: Part::Project,
            path: st.dir.join(PROJECT_FILE),
            action: Action::Write(fsio::to_pretty_json(&out)?),
        });
    }
    if dirty.devices {
        jobs.push(Job {
            part: Part::Devices,
            path: st.dir.join(DEVICES_FILE),
            action: Action::Write(fsio::to_pretty_json(&st.devices)?),
        });
    }
    if dirty.variables {
        jobs.push(Job {
            part: Part::Variables,
            path: st.dir.join(VARIABLES_FILE),
            action: Action::Write(variable_bytes(&st.vars)?),
        });
    }
    if dirty.layout {
        let action = match &st.layout {
            Some(layout) => Action::Write(fsio::to_pretty_json(layout)?),
            None => Action::Remove,
        };
        jobs.push(Job {
            part: Part::Layout,
            path: st.dir.join(LAYOUT_FILE),
            action,
        });
    }
    if dirty.programs {
        let out: BTreeMap<&str, ProgramOut<'_>> = st
            .programs
            .iter()
            .map(|(id, record)| {
                (
                    id.as_str(),
                    ProgramOut {
                        name: &record.name,
                        default_device: record.default_device.as_deref(),
                        start_order: record.start_order,
                        revision: record.revision,
                        updated_at: record.updated_at,
                        imported_from: record.imported_from.as_deref(),
                        note: record.note.as_deref(),
                        check: record.check.as_ref(),
                    },
                )
            })
            .collect();
        jobs.push(Job {
            part: Part::Programs,
            path: st.dir.join(PROGRAMS_DIR).join(PROGRAMS_INDEX),
            action: Action::Write(fsio::to_pretty_json(&out)?),
        });
    }
    Ok(jobs)
}

fn program_file_name(id: &str) -> String {
    format!("{id}.{PROGRAM_EXT}")
}

fn program_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(PROGRAMS_DIR).join(program_file_name(id))
}

/// Ids are exactly the strings `slugify` produces.
fn is_program_id(text: &str) -> bool {
    !text.is_empty() && fsio::slugify(text) == text
}

// ───────────────────────────── reading a project folder ─────────────────────────────

/// A folder we may treat as a project: it has at least one of our files.
fn looks_like_project(dir: &Path) -> bool {
    [PROJECT_FILE, DEVICES_FILE, VARIABLES_FILE, LAYOUT_FILE]
        .iter()
        .any(|file| dir.join(file).is_file())
        || dir.join(PROGRAMS_DIR).is_dir()
}

/// An unusable file: keep it as `<name>.bad` and say so.
fn set_aside(path: &Path, reason: &str) {
    let kept = fsio::keep_aside(path);
    tracing::warn!(
        file = %path.display(),
        kept_as = ?kept.map(|p| p.display().to_string()),
        reason,
        "project file is unreadable; this part of the project starts empty"
    );
}

/// A file with some unusable entries: keep a copy as `<name>.bad`, use the rest.
fn note_partial(path: &Path, dropped: usize) {
    let kept = fsio::keep_aside(path);
    tracing::warn!(
        file = %path.display(),
        kept_as = ?kept.map(|p| p.display().to_string()),
        dropped,
        "project file has entries that cannot be read; they were left out"
    );
}

/// Read a project folder. A missing or damaged file never fails the load; only a project
/// written by a newer version of the app is refused.
fn load_project(dir: &Path) -> Result<Loaded> {
    let now = now_ms();
    let mut dirty = Dirty::default();
    let folder_name = dir
        .file_name()
        .map(|n| n.to_string_lossy().trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Project".to_string());

    let project_path = dir.join(PROJECT_FILE);
    let (name, created_at, updated_at, extra) = match fsio::read_json(&project_path) {
        JsonFile::Ok(Value::Object(mut map)) => {
            let version = match map.remove("schemaVersion") {
                Some(v) => v.as_u64().unwrap_or(SCHEMA_VERSION),
                None => {
                    dirty.project = true;
                    SCHEMA_VERSION
                }
            };
            if version > SCHEMA_VERSION {
                return Err(Error::unsupported(format!(
                    "{} was saved by a newer version of the app (project format {version}, \
                     this version reads up to {SCHEMA_VERSION})",
                    dir.display()
                )));
            }
            // Formats older than SCHEMA_VERSION are upgraded here, in memory; the files are
            // rewritten in the current format by the next save.
            let name = map
                .remove("name")
                .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty());
            let created_at = map.remove("createdAt").and_then(|v| v.as_u64());
            let updated_at = map.remove("updatedAt").and_then(|v| v.as_u64());
            if name.is_none() || created_at.is_none() || updated_at.is_none() {
                dirty.project = true;
            }
            let created_at = created_at.unwrap_or(now);
            (
                name.unwrap_or_else(|| folder_name.clone()),
                created_at,
                updated_at.unwrap_or(created_at),
                map,
            )
        }
        JsonFile::Missing => {
            dirty.project = true;
            (folder_name.clone(), now, now, Map::new())
        }
        other => {
            let reason = match other {
                JsonFile::Corrupt(reason) => reason,
                _ => "not a JSON object".to_string(),
            };
            set_aside(&project_path, &reason);
            dirty.project = true;
            (folder_name.clone(), now, now, Map::new())
        }
    };

    fsio::sweep_temp_files(dir);
    let devices = load_devices(&dir.join(DEVICES_FILE));
    let mut vars = load_variables(&dir.join(VARIABLES_FILE));
    vars::merge_same_values(&mut vars);
    let layout = load_layout(&dir.join(LAYOUT_FILE));
    let programs = load_programs(dir, now, &mut dirty);

    Ok(Loaded {
        dir: dir.to_path_buf(),
        name,
        created_at,
        updated_at,
        extra,
        devices,
        programs,
        vars,
        layout,
        dirty,
    })
}

fn load_devices(path: &Path) -> Vec<DeviceConfig> {
    match fsio::read_json(path) {
        JsonFile::Missing => Vec::new(),
        JsonFile::Ok(Value::Array(items)) => {
            let total = items.len();
            let mut seen = BTreeSet::new();
            let devices: Vec<DeviceConfig> = items
                .into_iter()
                .filter_map(|item| serde_json::from_value::<DeviceConfig>(item).ok())
                .filter(|device| !device.id.trim().is_empty() && seen.insert(device.id.clone()))
                .collect();
            if devices.len() != total {
                note_partial(path, total - devices.len());
            }
            devices
        }
        JsonFile::Ok(_) => {
            set_aside(path, "not a JSON list");
            Vec::new()
        }
        JsonFile::Corrupt(reason) => {
            set_aside(path, &reason);
            Vec::new()
        }
    }
}

fn load_variables(path: &Path) -> BTreeMap<String, VarEntry> {
    match fsio::read_json(path) {
        JsonFile::Missing => BTreeMap::new(),
        JsonFile::Ok(Value::Object(map)) => {
            let total = map.len();
            let vars: BTreeMap<String, VarEntry> = map
                .into_iter()
                .filter_map(|(name, entry)| parse_var_entry(&name, entry))
                .map(|entry| (entry.name.clone(), entry))
                .collect();
            if vars.len() != total {
                note_partial(path, total - vars.len());
            }
            vars
        }
        JsonFile::Ok(_) => {
            set_aside(path, "not a JSON object");
            BTreeMap::new()
        }
        JsonFile::Corrupt(reason) => {
            set_aside(path, &reason);
            BTreeMap::new()
        }
    }
}

fn parse_var_entry(name: &str, entry: Value) -> Option<VarEntry> {
    let name = normalize_var_name(name).ok()?;
    let Value::Object(mut map) = entry else {
        return None;
    };
    let updated_at = map
        .remove("updatedAt")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let taught_by = match map.remove("taughtBy") {
        Some(Value::String(robot)) => Some(robot),
        _ => None,
    };
    let value = serde_json::from_value::<VarValue>(Value::Object(map)).ok()?;
    Some(VarEntry {
        name,
        value,
        persistent: true,
        updated_at,
        taught_by,
    })
}

fn load_layout(path: &Path) -> Option<Value> {
    match fsio::read_json(path) {
        JsonFile::Missing | JsonFile::Ok(Value::Null) => None,
        JsonFile::Ok(layout) => Some(layout),
        JsonFile::Corrupt(reason) => {
            set_aside(path, &reason);
            None
        }
    }
}

fn record_from_value(id: &str, value: &Value) -> ProgramRecord {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    ProgramRecord {
        name: text("name").unwrap_or_else(|| id.to_string()),
        default_device: text("defaultDevice"),
        start_order: value
            .get("startOrder")
            .and_then(Value::as_u64)
            .filter(|n| (1..=u32::MAX as u64).contains(n))
            .map(|n| n as u32),
        revision: value
            .get("revision")
            .and_then(Value::as_u64)
            .filter(|r| *r > 0)
            .unwrap_or(1),
        updated_at: value.get("updatedAt").and_then(Value::as_u64).unwrap_or(0),
        imported_from: text("importedFrom"),
        note: text("note"),
        check: value
            .get("check")
            .and_then(|c| serde_json::from_value(c.clone()).ok()),
        no_check_yet: value.get("check").is_none(),
    }
}

fn modified_ms(path: &Path) -> Option<u64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let since_epoch = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since_epoch.as_millis() as u64)
}

/// Read `programs/`: the index plus the program files that are really there. Files dropped
/// in by hand are adopted (and renamed when their name is not a valid id); index entries
/// without a file are forgotten.
fn load_programs(dir: &Path, now: u64, dirty: &mut Dirty) -> BTreeMap<ProgramId, ProgramRecord> {
    let programs_dir = dir.join(PROGRAMS_DIR);
    if !programs_dir.is_dir() {
        if let Err(e) = fs::create_dir_all(&programs_dir) {
            tracing::warn!(dir = %programs_dir.display(), error = %e, "cannot create the programs folder");
        }
        return BTreeMap::new();
    }
    fsio::sweep_temp_files(&programs_dir);

    let index_path = programs_dir.join(PROGRAMS_INDEX);
    let mut index: BTreeMap<String, ProgramRecord> = match fsio::read_json(&index_path) {
        JsonFile::Missing => BTreeMap::new(),
        JsonFile::Ok(Value::Object(map)) => map
            .iter()
            .map(|(id, value)| (id.clone(), record_from_value(id, value)))
            .collect(),
        JsonFile::Ok(_) => {
            set_aside(&index_path, "not a JSON object");
            dirty.programs = true;
            BTreeMap::new()
        }
        JsonFile::Corrupt(reason) => {
            set_aside(&index_path, &reason);
            dirty.programs = true;
            BTreeMap::new()
        }
    };

    // (file stem, path) of every program file, in a stable order.
    let mut files: Vec<(String, PathBuf)> = fs::read_dir(&programs_dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_file())
                .filter_map(|path| {
                    let name = path.file_name()?.to_str()?.to_string();
                    let (stem, ext) = name.rsplit_once('.')?;
                    (!name.starts_with('.') && ext.eq_ignore_ascii_case(PROGRAM_EXT))
                        .then(|| (stem.to_string(), path.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();

    let mut programs = BTreeMap::new();
    let mut odd = Vec::new();
    for (stem, path) in files {
        let canonical = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy() == program_file_name(&stem));
        if !(canonical && is_program_id(&stem)) {
            odd.push((stem, path));
            continue;
        }
        let mut record = index.remove(&stem).unwrap_or_else(|| {
            dirty.programs = true;
            ProgramRecord::new(&stem, modified_ms(&path).unwrap_or(now))
        });
        // A text changed outside the app is not the one that was checked.
        if record.check.as_ref().is_some_and(|check| {
            read_program_text(&path).map_or(true, |text| text_id(&text) != check.text)
        }) {
            record.check = None;
            dirty.programs = true;
        }
        programs.insert(stem, record);
    }
    // Files whose name is not a valid id (capitals, spaces, accents…) get one.
    for (stem, path) in odd {
        let id = fsio::unique_slug(&fsio::slugify(&stem), |candidate| {
            programs.contains_key(candidate)
        });
        let target = programs_dir.join(program_file_name(&id));
        match fs::rename(&path, &target) {
            Ok(()) => {
                tracing::info!(from = %path.display(), to = %target.display(), "program file renamed to a file-safe id");
                let record = index.remove(&stem).unwrap_or_else(|| {
                    ProgramRecord::new(&stem, modified_ms(&target).unwrap_or(now))
                });
                programs.insert(id, record);
                dirty.programs = true;
            }
            Err(e) => {
                tracing::warn!(file = %path.display(), error = %e, "cannot adopt this program file; it is ignored");
            }
        }
    }
    if !index.is_empty() {
        dirty.programs = true;
        tracing::warn!(
            programs = ?index.keys().collect::<Vec<_>>(),
            "programs listed in programs.json have no file; they were removed from the list"
        );
    }
    programs
}

/// Text of a program file. A byte order mark is not part of the program; bytes that are not
/// UTF-8 (a file edited outside the app) are replaced rather than failing the read.
fn read_program_text(path: &Path) -> std::io::Result<String> {
    let text = match String::from_utf8(fs::read(path)?) {
        Ok(text) => text,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    };
    Ok(match text.strip_prefix('\u{FEFF}') {
        Some(rest) => rest.to_string(),
        None => text,
    })
}

/// Bytes to store for an imported program file, and a note when they are not the original.
fn decode_program_bytes(bytes: Vec<u8>) -> (Vec<u8>, Option<String>) {
    if std::str::from_utf8(&bytes).is_ok() {
        return (bytes, None);
    }
    if let Some(text) = decode_utf16(&bytes) {
        return (
            text.into_bytes(),
            Some("converted from UTF-16 to UTF-8".to_string()),
        );
    }
    (
        String::from_utf8_lossy(&bytes).into_owned().into_bytes(),
        Some(
            "the file was not UTF-8 text; unreadable bytes were replaced with \u{FFFD}".to_string(),
        ),
    )
}

/// UTF-16 with a byte order mark (what older Windows editors call "Unicode").
fn decode_utf16(bytes: &[u8]) -> Option<String> {
    let (little_endian, body) = match bytes {
        [0xFF, 0xFE, body @ ..] => (true, body),
        [0xFE, 0xFF, body @ ..] => (false, body),
        _ => return None,
    };
    if body.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = body
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes(*pair)
            } else {
                u16::from_be_bytes(*pair)
            }
        })
        .collect();
    String::from_utf16(&units).ok()
}

// ───────────────────────────── names ─────────────────────────────

/// A display name typed by the user: trimmed, not empty, no control characters.
fn clean_name(name: &str, what: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(fsio::invalid(format!("{what} must not be empty")));
    }
    if name.chars().any(char::is_control) {
        return Err(fsio::invalid(format!(
            "{what} must not contain control characters"
        )));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(fsio::invalid(format!(
            "{what} must be at most {MAX_NAME_CHARS} characters"
        )));
    }
    Ok(name.to_string())
}

/// Canonical variable name: no `#` sigil, dotted segments, no blanks.
pub(crate) fn normalize_var_name(name: &str) -> Result<String> {
    let name = name.trim();
    let name = name.strip_prefix('#').unwrap_or(name);
    if name.is_empty() {
        return Err(fsio::invalid("variable name must not be empty"));
    }
    if name.len() > MAX_VAR_NAME_BYTES {
        return Err(fsio::invalid(format!(
            "variable name is longer than {MAX_VAR_NAME_BYTES} bytes"
        )));
    }
    if name.split('.').any(str::is_empty) {
        return Err(fsio::invalid(format!(
            "variable name {name:?} has an empty part (check the dots)"
        )));
    }
    if name
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '#')
    {
        return Err(fsio::invalid(format!(
            "variable name {name:?} must not contain spaces, control characters or '#'"
        )));
    }
    Ok(name.to_string())
}

/// JSON cannot hold NaN or infinities, so a saved variable must not contain them.
pub(crate) fn is_finite_value(value: &VarValue) -> bool {
    match value {
        VarValue::Null | VarValue::Text(_) | VarValue::Bool(_) => true,
        VarValue::Number(n) => n.is_finite(),
        VarValue::Point2(p) => p.x.is_finite() && p.y.is_finite(),
        VarValue::Point3(p) => p.x.is_finite() && p.y.is_finite() && p.z.is_finite(),
        VarValue::Matrix(rows) => rows.iter().flatten().all(|n| n.is_finite()),
        VarValue::List(items) => items.iter().all(is_finite_value),
        VarValue::Map(map) => map.values().all(is_finite_value),
    }
}

// ───────────────────────────── shared core ─────────────────────────────

/// When the autosave thread has to wake up.
#[derive(Default)]
struct Signal {
    files_due: Option<Instant>,
    events_due: Option<Instant>,
    shutdown: bool,
}

struct Shared {
    projects_dir: PathBuf,
    bus: Bus,
    /// Serialises everything that touches the disk or replaces the open project.
    ops: Mutex<()>,
    state: Mutex<State>,
    recent: Mutex<RecentList>,
    signal: Mutex<Signal>,
    wake: Condvar,
    /// A file write is already scheduled: later changes ride along with it.
    files_scheduled: AtomicBool,
    /// Files whose last save failed, and why. They stay dirty.
    not_saved: Mutex<BTreeMap<PathBuf, String>>,
}

impl Shared {
    /// Ask the autosave thread to write the dirty files within [`AUTOSAVE_DELAY`].
    fn schedule_files(&self) {
        if self.files_scheduled.swap(true, Ordering::AcqRel) {
            return;
        }
        let mut signal = self.signal.lock();
        if signal.files_due.is_none() {
            signal.files_due = Some(Instant::now() + AUTOSAVE_DELAY);
            self.wake.notify_one();
        }
    }

    /// Record a variable change (`entry` = new value, `None` = removed) and tell the UI.
    /// A lone change is sent at once; a burst is collected and sent as one event per
    /// [`VAR_EVENT_WINDOW`], so a script in a tight loop cannot flood the event bus.
    /// Called with the state lock held, which keeps events in the order of the changes.
    fn var_changed(&self, st: &mut State, name: &str, entry: Option<VarEntry>) {
        let now = Instant::now();
        let quiet = st
            .var_batch
            .last_emit
            .is_none_or(|last| now.duration_since(last) >= VAR_EVENT_WINDOW);
        if quiet && st.var_batch.pending.is_empty() {
            st.var_batch.last_emit = Some(now);
            let (changed, removed) = match entry {
                Some(entry) => (vec![entry], Vec::new()),
                None => (Vec::new(), vec![name.to_string()]),
            };
            self.bus.emit(CoreEvent::Vars { changed, removed });
            return;
        }
        let first = st.var_batch.pending.is_empty();
        st.var_batch.pending.insert(name.to_string(), entry);
        if first {
            let mut signal = self.signal.lock();
            if signal.events_due.is_none() {
                signal.events_due = Some(now + VAR_EVENT_WINDOW);
                self.wake.notify_one();
            }
        }
    }

    /// Send the collected variable changes now.
    fn emit_pending_var_events(&self) {
        let mut st = self.state.lock();
        if st.var_batch.pending.is_empty() {
            return;
        }
        let mut changed = Vec::new();
        let mut removed = Vec::new();
        for (name, entry) in std::mem::take(&mut st.var_batch.pending) {
            match entry {
                Some(entry) => changed.push(entry),
                None => removed.push(name),
            }
        }
        st.var_batch.last_emit = Some(Instant::now());
        self.bus.emit(CoreEvent::Vars { changed, removed });
    }

    /// Write every dirty file. The caller holds `ops`.
    fn write_pending_locked(&self) -> Result<()> {
        let jobs = {
            let mut st = self.state.lock();
            let dirty = std::mem::take(&mut st.dirty);
            if !dirty.any() {
                return Ok(());
            }
            match build_jobs(&st, dirty) {
                Ok(jobs) => jobs,
                Err(e) => {
                    st.dirty.merge(dirty);
                    return Err(e);
                }
            }
        };
        let mut first_error = None;
        let mut not_saved = self.not_saved.lock();
        let before = not_saved.clone();
        for job in jobs {
            let result = match &job.action {
                Action::Write(bytes) => fsio::write_bytes(&job.path, bytes),
                Action::Remove => match fs::remove_file(&job.path) {
                    Ok(()) => Ok(()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(e) => Err(fsio::io_error(&job.path, e)),
                },
            };
            match result {
                Ok(()) => {
                    not_saved.remove(&job.path);
                }
                Err(e) => {
                    // Still dirty: the next save tries again.
                    self.state.lock().dirty.set(job.part);
                    not_saved.insert(job.path, e.message.clone());
                    first_error.get_or_insert(e);
                }
            }
        }
        let changed = *not_saved != before;
        drop(not_saved);
        if changed {
            self.bus.emit(CoreEvent::Files {});
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Everything pending, now: variable events and files.
    fn flush(&self) -> Result<()> {
        self.emit_pending_var_events();
        let _ops = self.ops.lock();
        self.write_pending_locked()
    }

    /// Save the open project before another one replaces it. One that cannot be saved stays
    /// open, so that nothing is lost; one whose folder is gone or may not be written to can
    /// be left, there is nothing to wait for. The caller holds `ops`.
    fn save_to_leave(&self) -> Result<()> {
        self.emit_pending_var_events();
        match self.write_pending_locked() {
            Err(e) if !matches!(e.code, ErrorCode::NotFound | ErrorCode::SystemDenied) => {
                Err(Error::new(
                    e.code,
                    format!(
                        "The open project cannot be saved, so it stays open: {}",
                        e.message
                    ),
                ))
            }
            _ => Ok(()),
        }
    }

    /// Make `loaded` the open project. The caller holds `ops`.
    fn switch_to(&self, loaded: Loaded) -> ProjectInfo {
        let mut attempts = 0;
        let mut st = loop {
            // Nothing of the project being closed may stay in memory only.
            self.emit_pending_var_events();
            if let Err(e) = self.write_pending_locked() {
                tracing::error!(error = %e, "cannot save the project that is being closed");
            }
            let st = self.state.lock();
            attempts += 1;
            let saved = !st.dirty.any() && st.var_batch.pending.is_empty();
            if saved || attempts >= 3 {
                break st;
            }
        };
        *st = loaded.into_state(&self.projects_dir);
        // What the closed project could not save is gone with it.
        self.not_saved.lock().clear();
        let info = st.info();
        self.bus.emit(CoreEvent::Project {
            project: info.clone(),
        });
        drop(st);
        // A new or repaired project gets its files right away.
        if let Err(e) = self.write_pending_locked() {
            tracing::error!(error = %e, "cannot write the project files");
        }
        self.recent
            .lock()
            .touch(&info.name, Path::new(&info.path), now_ms());
        info
    }

    fn set_var(
        &self,
        name: &str,
        expected: Option<Option<&VarValue>>,
        value: VarValue,
        persistent: bool,
        writer: Writer,
        robot: Option<&str>,
    ) -> Result<()> {
        let name = normalize_var_name(name)?;
        if persistent && !is_finite_value(&value) {
            return Err(fsio::invalid(format!(
                "variable {name} holds NaN or an infinite number, which cannot be saved"
            )));
        }
        let save = {
            let mut st = self.state.lock();
            let write = vars::plan_write(&st.vars, &name, value, persistent)?;
            if let Some(expected) = expected {
                if write.current.as_ref() != expected {
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        match write.current {
                            Some(_) => {
                                format!("variable {name} no longer holds the expected value")
                            }
                            None => format!("variable {name} does not exist"),
                        },
                    ));
                }
            }
            let mut save = false;
            for name in &write.removed {
                if let Some(entry) = st.vars.remove(name) {
                    save |= entry.persistent;
                    self.var_changed(&mut st, name, None);
                }
            }
            let current = st.vars.get(&write.name);
            let same_value = current.is_some_and(|c| c.value == write.value);
            // Whoever writes a new place and does not say for which robot leaves that open.
            let taught_by = match (robot, current) {
                _ if !matches!(write.value, VarValue::Point3(_)) => None,
                (Some(robot), _) => Some(robot.to_string()),
                (None, Some(c)) if same_value => c.taught_by.clone(),
                _ => None,
            };
            let same = same_value
                && current
                    .is_some_and(|c| c.persistent == write.persistent && c.taught_by == taught_by);
            if !same {
                save |= write.persistent || current.is_some_and(|c| c.persistent);
                if write.moves_a_place(&st.vars) {
                    self.point_moved(&mut st, &write.name, writer);
                }
                let entry = VarEntry {
                    name: write.name.clone(),
                    value: write.value,
                    persistent: write.persistent,
                    updated_at: now_ms(),
                    taught_by,
                };
                st.vars.insert(write.name.clone(), entry.clone());
                self.var_changed(&mut st, &write.name, Some(entry));
            }
            if save {
                st.dirty.variables = true;
            }
            save
        };
        if save {
            self.schedule_files();
        }
        Ok(())
    }

    /// A saved point or list of places is another one now: who goes there was checked for
    /// the old one.
    fn point_moved(&self, st: &mut State, name: &str, writer: Writer) {
        let own = match writer {
            Writer::Allowed => return,
            Writer::Program(id) => Some(id),
            Writer::Anyone => None,
        };
        self.drop_checks(st, |id, check| Some(id) != own && check.names(name));
    }

    fn drop_checks(&self, st: &mut State, gone: impl Fn(&str, &ProgramCheck) -> bool) -> bool {
        let mut any = false;
        for (id, record) in st.programs.iter_mut() {
            if record.check.as_ref().is_some_and(|check| gone(id, check)) {
                record.check = None;
                any = true;
                self.bus.emit(CoreEvent::Program {
                    program: record.meta(id),
                });
            }
        }
        st.dirty.programs |= any;
        any
    }

    fn forget_checks(&self, gone: impl Fn(&str, &ProgramCheck) -> bool) {
        let any = self.drop_checks(&mut self.state.lock(), gone);
        if any {
            self.schedule_files();
        }
    }
}

/// The autosave thread: sleeps until a write or an event batch is due.
fn autosave_loop(shared: Arc<Shared>) {
    let mut signal = shared.signal.lock();
    loop {
        if signal.shutdown {
            return;
        }
        let now = Instant::now();
        let events = signal.events_due.is_some_and(|due| due <= now);
        let files = signal.files_due.is_some_and(|due| due <= now);
        if events || files {
            if events {
                signal.events_due = None;
            }
            if files {
                signal.files_due = None;
            }
            MutexGuard::unlocked(&mut signal, || {
                if events {
                    shared.emit_pending_var_events();
                }
                if files {
                    // Cleared before the snapshot: a change made from here on schedules
                    // the next write itself.
                    shared.files_scheduled.store(false, Ordering::Release);
                    let _ops = shared.ops.lock();
                    if let Err(e) = shared.write_pending_locked() {
                        tracing::error!(error = %e, "autosave failed; it is tried again");
                        let mut signal = shared.signal.lock();
                        signal.files_due.get_or_insert(Instant::now() + RETRY_SAVE);
                    }
                }
            });
            continue;
        }
        let next = match (signal.events_due, signal.files_due) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        match next {
            Some(due) => {
                shared.wake.wait_until(&mut signal, due);
            }
            None => shared.wake.wait(&mut signal),
        }
    }
}

// ───────────────────────────── public API ─────────────────────────────

/// The open project. There is always exactly one: the last opened, else an implicit default
/// project created on first launch. Also the project's variable store.
pub struct ProjectStore {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl ProjectStore {
    /// Open the most recent project that still exists, else create/open the default project
    /// at `<projects_dir>/Default`. Must be called inside a tokio runtime (autosave task).
    pub fn open_last_or_default(
        data_dir: &Path,
        projects_dir: &Path,
        bus: Bus,
    ) -> Result<Arc<Self>> {
        fs::create_dir_all(data_dir).map_err(|e| fsio::io_error(data_dir, e))?;
        fs::create_dir_all(projects_dir).map_err(|e| fsio::io_error(projects_dir, e))?;
        let data_dir = fsio::absolute(data_dir);
        let projects_dir = fsio::absolute(projects_dir);
        let mut recent = RecentList::load(&data_dir);

        let mut loaded = None;
        for dir in recent.paths() {
            if !(dir.is_dir() && looks_like_project(&dir)) {
                continue;
            }
            match load_project(&dir) {
                Ok(project) => {
                    loaded = Some(project);
                    break;
                }
                Err(e) => {
                    tracing::warn!(project = %dir.display(), error = %e, "cannot reopen this project; trying the next one");
                }
            }
        }
        let loaded = match loaded {
            Some(project) => project,
            None => {
                let dir = projects_dir.join(DEFAULT_PROJECT_NAME);
                if dir.is_dir() && looks_like_project(&dir) {
                    load_project(&dir)?
                } else {
                    let programs = dir.join(PROGRAMS_DIR);
                    fs::create_dir_all(&programs).map_err(|e| fsio::io_error(&programs, e))?;
                    Loaded::fresh(dir, DEFAULT_PROJECT_NAME.to_string(), now_ms())
                }
            }
        };

        let state = loaded.into_state(&projects_dir);
        let info = state.info();
        recent.touch(&info.name, &state.dir, now_ms());
        let shared = Arc::new(Shared {
            projects_dir,
            bus,
            ops: Mutex::new(()),
            state: Mutex::new(state),
            recent: Mutex::new(recent),
            signal: Mutex::new(Signal::default()),
            wake: Condvar::new(),
            files_scheduled: AtomicBool::new(false),
            not_saved: Mutex::default(),
        });
        // The project is a valid folder on disk before anything else happens.
        shared.flush()?;

        let worker = std::thread::Builder::new()
            .name("deltax-autosave".to_string())
            .spawn({
                let shared = shared.clone();
                move || autosave_loop(shared)
            })
            .map_err(|e| Error::internal(format!("cannot start the autosave thread: {e}")))?;
        Ok(Arc::new(Self {
            shared,
            worker: Mutex::new(Some(worker)),
        }))
    }

    pub fn info(&self) -> ProjectInfo {
        self.shared.state.lock().info()
    }

    /// Files of the project whose last save failed, and why.
    pub fn not_saved(&self) -> Vec<(PathBuf, String)> {
        let not_saved = self.shared.not_saved.lock();
        not_saved
            .iter()
            .map(|(p, e)| (p.clone(), e.clone()))
            .collect()
    }

    pub fn recent(&self) -> Vec<RecentProject> {
        self.shared.recent.lock().list()
    }

    /// Create `<parent_dir or projects_dir>/<name>` and switch to it. `conflict` when the
    /// folder exists and is not empty. Flushes the previous project first. Emits `project`.
    pub fn create(&self, name: &str, parent_dir: Option<&Path>) -> Result<ProjectInfo> {
        let shared = &self.shared;
        let name = clean_name(name, "project name")?;
        let parent = match parent_dir {
            Some(dir) => fsio::absolute(dir),
            None => shared.projects_dir.clone(),
        };
        let _ops = shared.ops.lock();
        shared.save_to_leave()?;
        fs::create_dir_all(&parent).map_err(|e| fsio::io_error(&parent, e))?;
        let folder = fsio::safe_folder_name(&name);
        let dir = match fsio::find_case_insensitive(&parent, &folder) {
            Some(existing) => {
                let usable = existing.is_dir()
                    && fsio::dir_is_empty(&existing).map_err(|e| fsio::io_error(&existing, e))?;
                if !usable {
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        format!("{} already exists and is not empty", existing.display()),
                    ));
                }
                existing
            }
            None => parent.join(&folder),
        };
        let programs = dir.join(PROGRAMS_DIR);
        fs::create_dir_all(&programs).map_err(|e| fsio::io_error(&programs, e))?;
        Ok(shared.switch_to(Loaded::fresh(dir, name, now_ms())))
    }

    /// Switch to an existing project folder. Emits `project`.
    pub fn open(&self, path: &Path) -> Result<ProjectInfo> {
        let shared = &self.shared;
        let dir = fsio::absolute(path);
        if !dir.is_dir() {
            return Err(Error::not_found(format!(
                "project folder {}",
                dir.display()
            )));
        }
        if !looks_like_project(&dir) {
            return Err(Error::new(
                ErrorCode::NotFound,
                format!(
                    "{} is not a Delta X project folder (it has no {PROJECT_FILE})",
                    dir.display()
                ),
            ));
        }
        let _ops = shared.ops.lock();
        // Save before reading: `path` may be the project that is open right now.
        shared.save_to_leave()?;
        let loaded = load_project(&dir)?;
        Ok(shared.switch_to(loaded))
    }

    /// Rename the project (display name only; the folder stays). Emits `project`.
    pub fn rename(&self, name: &str) -> Result<ProjectInfo> {
        let shared = &self.shared;
        let name = clean_name(name, "project name")?;
        let info = {
            let mut st = shared.state.lock();
            if st.name == name {
                return Ok(st.info());
            }
            st.name = name;
            st.touch(now_ms());
            let info = st.info();
            shared.bus.emit(CoreEvent::Project {
                project: info.clone(),
            });
            info
        };
        shared.schedule_files();
        shared
            .recent
            .lock()
            .rename(Path::new(&info.path), &info.name);
        Ok(info)
    }

    // ── devices ──

    pub fn devices(&self) -> Vec<DeviceConfig> {
        self.shared.state.lock().devices.clone()
    }

    pub fn set_devices(&self, devices: Vec<DeviceConfig>) -> Result<()> {
        let mut seen = BTreeSet::new();
        for device in &devices {
            if device.id.trim().is_empty() {
                return Err(fsio::invalid("a device has an empty id"));
            }
            if !seen.insert(device.id.as_str()) {
                return Err(fsio::invalid(format!(
                    "device id {} is used twice",
                    device.id
                )));
            }
        }
        {
            let mut st = self.shared.state.lock();
            if st.devices == devices {
                return Ok(());
            }
            st.devices = devices;
            st.dirty.devices = true;
            st.touch(now_ms());
        }
        self.shared.schedule_files();
        Ok(())
    }

    // ── programs ──

    pub fn programs(&self) -> Vec<ProgramMeta> {
        let st = self.shared.state.lock();
        st.programs
            .iter()
            .map(|(id, record)| record.meta(id))
            .collect()
    }

    pub fn program(&self, id: &str) -> Result<ProgramDoc> {
        let shared = &self.shared;
        let _ops = shared.ops.lock();
        let (path, meta) = {
            let st = shared.state.lock();
            let record = st
                .programs
                .get(id)
                .ok_or_else(|| Error::not_found(format!("program {id}")))?;
            (program_path(&st.dir, id), record.meta(id))
        };
        let source = read_program_text(&path).map_err(|e| fsio::io_error(&path, e))?;
        let changed = !meta.checked_on.is_empty() && {
            let st = shared.state.lock();
            let check = st.programs.get(id).and_then(|r| r.check.as_ref());
            check.is_some_and(|c| c.text != text_id(&source))
        };
        if changed {
            shared.forget_checks(|of, _| of == id);
            let mut meta = meta;
            meta.checked_on.clear();
            return Ok(ProgramDoc { meta, source });
        }
        Ok(ProgramDoc { meta, source })
    }

    /// Remember that a person checked program `id`, as it is at `revision`, on `devices`;
    /// `names` are the variables its text goes by. No devices: it is not checked. Emits
    /// `program`.
    pub fn set_program_check(
        &self,
        id: &str,
        devices: Vec<DeviceId>,
        names: Vec<String>,
        revision: u64,
    ) -> Result<ProgramMeta> {
        let doc = self.program(id)?;
        if doc.meta.revision != revision {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!("program {id} was changed meanwhile: look at it again before you say that it is checked"),
            ));
        }
        let shared = &self.shared;
        let meta = {
            let mut st = shared.state.lock();
            let record = st
                .programs
                .get_mut(id)
                .filter(|r| r.revision == revision)
                .ok_or_else(|| Error::not_found(format!("program {id}")))?;
            record.no_check_yet = false;
            record.check = (!devices.is_empty()).then(|| ProgramCheck {
                text: text_id(&doc.source),
                devices,
                names,
            });
            let meta = record.meta(id);
            st.dirty.programs = true;
            shared.bus.emit(CoreEvent::Program {
                program: meta.clone(),
            });
            meta
        };
        shared.schedule_files();
        Ok(meta)
    }

    /// Take back the checks `gone` picks by program and devices.
    pub fn forget_checks(&self, gone: impl Fn(&str, &[DeviceId]) -> bool) {
        self.shared
            .forget_checks(|id, check| gone(id, &check.devices));
    }

    /// Programs saved before a program had a check of its own; the next save writes them the
    /// new way. Empty from then on.
    pub fn take_programs_without_check(&self) -> Vec<ProgramId> {
        let mut st = self.shared.state.lock();
        let old: Vec<ProgramId> = st
            .programs
            .iter_mut()
            .filter_map(|(id, r)| std::mem::take(&mut r.no_check_yet).then(|| id.clone()))
            .collect();
        if !old.is_empty() {
            st.dirty.programs = true;
            drop(st);
            self.shared.schedule_files();
        }
        old
    }

    /// [`VarStore::set`] for a point taught with `robot` (its id).
    pub fn set_taught(
        &self,
        name: &str,
        value: VarValue,
        persistent: bool,
        robot: Option<&str>,
    ) -> Result<()> {
        self.shared
            .set_var(name, None, value, persistent, Writer::Anyone, robot)
    }

    /// [`VarStore::compare_and_set`] for a point taught with `robot`.
    pub fn compare_and_set_taught(
        &self,
        name: &str,
        expected: Option<&VarValue>,
        value: VarValue,
        persistent: bool,
        robot: Option<&str>,
    ) -> Result<()> {
        self.shared.set_var(
            name,
            Some(expected),
            value,
            persistent,
            Writer::Anyone,
            robot,
        )
    }

    /// [`VarStore::set`] for a value the engineer lets the operator change: no program has to
    /// be checked again for it.
    pub fn set_allowed(&self, name: &str, value: VarValue, persistent: bool) -> Result<()> {
        self.shared
            .set_var(name, None, value, persistent, Writer::Allowed, None)
    }

    /// Create `programs/<slug>.gscript`. The id is a file-safe slug of `name`, made unique.
    /// Emits `program`.
    pub fn create_program(&self, name: &str, source: Option<&str>) -> Result<ProgramMeta> {
        let name = clean_name(name, "program name")?;
        let record = ProgramRecord::new(&name, now_ms());
        self.add_program(&name, source.unwrap_or("").as_bytes(), record)
    }

    /// Copy an external program file (`.gcode`, `.gscript`, `.nc`, `.dtgc`, `.txt`) into the
    /// project, keeping its text byte for byte. Emits `program`.
    pub fn import_program(&self, file: &Path) -> Result<ProgramMeta> {
        let file_name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| fsio::invalid(format!("{} is not a file", file.display())))?;
        let extension = file
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !IMPORT_EXTENSIONS.contains(&extension.as_str()) {
            return Err(fsio::invalid(format!(
                "{file_name} is not a program file (expected .{})",
                IMPORT_EXTENSIONS.join(", .")
            )));
        }
        let metadata = fs::metadata(file).map_err(|e| fsio::io_error(file, e))?;
        if !metadata.is_file() {
            return Err(fsio::invalid(format!("{} is not a file", file.display())));
        }
        if metadata.len() > MAX_PROGRAM_BYTES {
            return Err(fsio::invalid(format!(
                "{file_name} is larger than {} MB",
                MAX_PROGRAM_BYTES / (1024 * 1024)
            )));
        }
        let (bytes, note) =
            decode_program_bytes(fs::read(file).map_err(|e| fsio::io_error(file, e))?);
        if let Some(note) = &note {
            tracing::warn!(file = %file.display(), note, "imported program was re-encoded");
        }
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "program".to_string());
        let mut record = ProgramRecord::new(&stem, now_ms());
        record.imported_from = Some(file_name);
        record.note = note;
        self.add_program(&stem, &bytes, record)
    }

    /// Write a new program file and list it.
    fn add_program(&self, name: &str, bytes: &[u8], record: ProgramRecord) -> Result<ProgramMeta> {
        let shared = &self.shared;
        let _ops = shared.ops.lock();
        let dir = shared.state.lock().dir.clone();
        let id = {
            let st = shared.state.lock();
            // Also avoid a file that was put there by hand since the project was opened.
            fsio::unique_slug(&fsio::slugify(name), |candidate| {
                st.programs.contains_key(candidate) || program_path(&dir, candidate).exists()
            })
        };
        fsio::write_bytes(&program_path(&dir, &id), bytes)?;
        let meta = {
            let mut st = shared.state.lock();
            let meta = record.meta(&id);
            st.touch(record.updated_at);
            st.programs.insert(id, record);
            st.dirty.programs = true;
            shared.bus.emit(CoreEvent::Program {
                program: meta.clone(),
            });
            meta
        };
        shared.schedule_files();
        Ok(meta)
    }

    /// Save new text. With `expected_revision`, fails with `conflict` when the stored
    /// revision differs (someone else — the UI or an AI — saved in between). Emits `program`.
    pub fn save_program(
        &self,
        id: &str,
        source: &str,
        expected_revision: Option<u64>,
    ) -> Result<ProgramMeta> {
        let shared = &self.shared;
        let _ops = shared.ops.lock();
        let (path, current) = {
            let st = shared.state.lock();
            let record = st
                .programs
                .get(id)
                .ok_or_else(|| Error::not_found(format!("program {id}")))?;
            (program_path(&st.dir, id), record.meta(id))
        };
        if let Some(expected) = expected_revision {
            if expected != current.revision {
                return Err(Error::stale(
                    format!("program {id}"),
                    current.revision,
                    expected,
                ));
            }
        }
        if read_program_text(&path).is_ok_and(|existing| existing == source) {
            return Ok(current);
        }
        // The text is the user's work: it goes to disk before this call returns.
        fsio::write_bytes(&path, source.as_bytes())?;
        let meta = {
            let mut st = shared.state.lock();
            let now = now_ms();
            let record = st
                .programs
                .get_mut(id)
                .ok_or_else(|| Error::not_found(format!("program {id}")))?;
            record.revision += 1;
            record.updated_at = now;
            record.check = None;
            let meta = record.meta(id);
            st.touch(now);
            st.dirty.programs = true;
            shared.bus.emit(CoreEvent::Program {
                program: meta.clone(),
            });
            meta
        };
        shared.schedule_files();
        Ok(meta)
    }

    pub fn set_program_device(&self, id: &str, device: Option<DeviceId>) -> Result<ProgramMeta> {
        let shared = &self.shared;
        let device = device
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty());
        let meta = {
            let mut st = shared.state.lock();
            let now = now_ms();
            let record = st
                .programs
                .get_mut(id)
                .ok_or_else(|| Error::not_found(format!("program {id}")))?;
            if record.default_device == device {
                return Ok(record.meta(id));
            }
            record.default_device = device;
            record.updated_at = now;
            let meta = record.meta(id);
            st.touch(now);
            st.dirty.programs = true;
            shared.bus.emit(CoreEvent::Program {
                program: meta.clone(),
            });
            meta
        };
        shared.schedule_files();
        Ok(meta)
    }

    /// The programs **Run project** starts, in order: `ids` get places 1, 2, …; every other
    /// program leaves the list. Unknown or repeated ids are refused.
    pub fn set_start_list(&self, ids: &[ProgramId]) -> Result<Vec<ProgramMeta>> {
        let shared = &self.shared;
        let changed = {
            let mut st = shared.state.lock();
            for (n, id) in ids.iter().enumerate() {
                if !st.programs.contains_key(id) {
                    return Err(Error::not_found(format!("program {id}")));
                }
                if ids[..n].contains(id) {
                    return Err(Error::invalid(format!("program {id} is in the list twice")));
                }
            }
            let now = now_ms();
            let mut changed = Vec::new();
            for (id, record) in st.programs.iter_mut() {
                let order = ids
                    .iter()
                    .position(|other| other == id)
                    .map(|n| n as u32 + 1);
                if record.start_order != order {
                    record.start_order = order;
                    record.updated_at = now;
                    changed.push(record.meta(id));
                }
            }
            if !changed.is_empty() {
                st.touch(now);
                st.dirty.programs = true;
                for meta in &changed {
                    shared.bus.emit(CoreEvent::Program {
                        program: meta.clone(),
                    });
                }
            }
            changed
        };
        if !changed.is_empty() {
            shared.schedule_files();
        }
        Ok(self.start_list())
    }

    /// The programs **Run project** starts, in order.
    pub fn start_list(&self) -> Vec<ProgramMeta> {
        let mut list: Vec<ProgramMeta> = self
            .programs()
            .into_iter()
            .filter(|p| p.start_order.is_some())
            .collect();
        list.sort_by_key(|p| p.start_order);
        list
    }

    /// Rename the program (new id + file name). Emits `programRemoved` then `program`.
    pub fn rename_program(&self, id: &str, name: &str) -> Result<ProgramMeta> {
        let shared = &self.shared;
        let name = clean_name(name, "program name")?;
        let _ops = shared.ops.lock();
        let (dir, new_id) = {
            let st = shared.state.lock();
            if !st.programs.contains_key(id) {
                return Err(Error::not_found(format!("program {id}")));
            }
            let new_id = fsio::unique_slug(&fsio::slugify(&name), |candidate| {
                candidate != id
                    && (st.programs.contains_key(candidate)
                        || program_path(&st.dir, candidate).exists())
            });
            (st.dir.clone(), new_id)
        };
        if new_id != id {
            let from = program_path(&dir, id);
            let to = program_path(&dir, &new_id);
            fs::rename(&from, &to).map_err(|e| fsio::io_error(&from, e))?;
        }
        let meta = {
            let mut st = shared.state.lock();
            let now = now_ms();
            let mut record = st
                .programs
                .remove(id)
                .ok_or_else(|| Error::not_found(format!("program {id}")))?;
            let unchanged = new_id == id && record.name == name;
            record.name = name;
            if !unchanged {
                record.updated_at = now;
            }
            let meta = record.meta(&new_id);
            st.programs.insert(new_id.clone(), record);
            if unchanged {
                return Ok(meta);
            }
            st.touch(now);
            st.dirty.programs = true;
            if new_id != id {
                shared
                    .bus
                    .emit(CoreEvent::ProgramRemoved { id: id.to_string() });
            }
            shared.bus.emit(CoreEvent::Program {
                program: meta.clone(),
            });
            meta
        };
        shared.schedule_files();
        Ok(meta)
    }

    /// Move the file to `programs/.trash/` (never a hard delete). Emits `programRemoved`.
    pub fn delete_program(&self, id: &str) -> Result<()> {
        let shared = &self.shared;
        let _ops = shared.ops.lock();
        let dir = {
            let st = shared.state.lock();
            if !st.programs.contains_key(id) {
                return Err(Error::not_found(format!("program {id}")));
            }
            st.dir.clone()
        };
        let from = program_path(&dir, id);
        if from.exists() {
            let trash = dir.join(PROGRAMS_DIR).join(TRASH_DIR);
            fs::create_dir_all(&trash).map_err(|e| fsio::io_error(&trash, e))?;
            let stamp = fsio::timestamp_compact(now_ms());
            let mut to = trash.join(format!("{id}.{stamp}.{PROGRAM_EXT}"));
            let mut n = 2;
            while to.exists() {
                to = trash.join(format!("{id}.{stamp}-{n}.{PROGRAM_EXT}"));
                n += 1;
            }
            fs::rename(&from, &to).map_err(|e| fsio::io_error(&from, e))?;
        }
        {
            let mut st = shared.state.lock();
            st.programs.remove(id);
            st.touch(now_ms());
            st.dirty.programs = true;
            shared
                .bus
                .emit(CoreEvent::ProgramRemoved { id: id.to_string() });
        }
        shared.schedule_files();
        Ok(())
    }

    // ── layout ──

    pub fn layout(&self) -> Option<serde_json::Value> {
        self.shared.state.lock().layout.clone()
    }

    pub fn set_layout(&self, layout: serde_json::Value) -> Result<()> {
        // `null` means "no layout": the file goes away.
        let layout = (!layout.is_null()).then_some(layout);
        {
            let mut st = self.shared.state.lock();
            if st.layout == layout {
                return Ok(());
            }
            st.layout = layout;
            st.dirty.layout = true;
        }
        self.shared.schedule_files();
        Ok(())
    }

    /// Write everything pending now (before exit, relaunch or a project switch).
    pub fn flush(&self) -> Result<()> {
        self.shared.flush()
    }
}

impl Drop for ProjectStore {
    fn drop(&mut self) {
        {
            let mut signal = self.shared.signal.lock();
            signal.shutdown = true;
            self.shared.wake.notify_all();
        }
        if let Some(worker) = self.worker.lock().take() {
            let _ = worker.join();
        }
        if let Err(e) = self.shared.flush() {
            tracing::error!(error = %e, "cannot save the project while closing");
        }
    }
}

/// Variables of the open project. Persistent ones are saved in `variables.json`; runtime
/// ones live until the app closes or another project is opened. Emits `vars`.
impl VarStore for ProjectStore {
    fn get(&self, name: &str) -> Option<VarValue> {
        let name = normalize_var_name(name).ok()?;
        let st = self.shared.state.lock();
        st.vars.get(&name).map(|entry| entry.value.clone())
    }

    fn set(&self, name: &str, value: VarValue, persistent: bool) -> Result<()> {
        self.shared
            .set_var(name, None, value, persistent, Writer::Anyone, None)
    }

    fn set_from(&self, program: &str, name: &str, value: VarValue, persistent: bool) -> Result<()> {
        self.shared.set_var(
            name,
            None,
            value,
            persistent,
            Writer::Program(program),
            None,
        )
    }

    fn compare_and_set(
        &self,
        name: &str,
        expected: Option<&VarValue>,
        value: VarValue,
        persistent: bool,
    ) -> Result<()> {
        self.shared.set_var(
            name,
            Some(expected),
            value,
            persistent,
            Writer::Anyone,
            None,
        )
    }

    fn remove(&self, name: &str) -> bool {
        let Ok(name) = normalize_var_name(name) else {
            return false;
        };
        let shared = &self.shared;
        let save = {
            let mut st = shared.state.lock();
            let Some(entry) = st.vars.remove(&name) else {
                return false;
            };
            if entry.persistent {
                st.dirty.variables = true;
                if entry.value.is_place() {
                    shared.point_moved(&mut st, &name, Writer::Anyone);
                }
            }
            shared.var_changed(&mut st, &name, None);
            entry.persistent
        };
        if save {
            shared.schedule_files();
        }
        true
    }

    fn list(&self, prefix: Option<&str>) -> Vec<VarEntry> {
        let prefix = prefix
            .map(str::trim)
            .map(|p| p.strip_prefix('#').unwrap_or(p));
        let st = self.shared.state.lock();
        match prefix {
            Some(prefix) if !prefix.is_empty() => st
                .vars
                .range::<str, _>((Bound::Included(prefix), Bound::Unbounded))
                .take_while(|(name, _)| name.starts_with(prefix))
                .map(|(_, entry)| entry.clone())
                .collect(),
            _ => st.vars.values().cloned().collect(),
        }
    }
}
