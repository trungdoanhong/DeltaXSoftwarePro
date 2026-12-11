//! Importer for data of the legacy Delta X Software (C++/Qt): its `settings.ini` and program
//! files. Read-only on the legacy side — never writes to or deletes legacy files.
//!
//! The legacy app kept everything in one `settings.ini`:
//!
//! - `[General]` holds every project variable as a flat key `<project>.<name>`, where
//!   `<project>` is `project0`, `project1`, … (or `cell_<32 hex digits>` in newer builds).
//!   Devices are variables too: `project0.robot0.COM.Name`, `project0.robot0.Model`, …
//! - `[__variable_types]` says which Qt type each variable had (`double`, `QPointF`, …),
//!   because the values themselves are stored as text.
//! - Every other section is an app preference (editor colours, camera options, …).
//!
//! OWNER: core-project.

mod ini;
mod qvariant;
#[cfg(test)]
mod tests;

use crate::fsio;
use crate::project::{is_finite_value, normalize_var_name};
use crate::ProjectStore;
use deltax_contract::*;
use ini::IniFile;
use qvariant::QtValue;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::path::{Path, PathBuf};

/// `QCoreApplication::organizationName` of the legacy app (set since April 2026).
const ORGANIZATION: &str = "DeltaXRobotics";
/// `QCoreApplication::applicationName` of the legacy app.
const APPLICATION: &str = "DeltaRobotSoftware";
const SETTINGS_FILE: &str = "settings.ini";
/// A settings file larger than this is not a settings file.
const MAX_SETTINGS_BYTES: u64 = 64 * 1024 * 1024;
/// Baud rate of every Delta X device unless the legacy project says otherwise.
const DEFAULT_BAUD: u32 = 115_200;
const GENERIC_PROFILE: &str = "generic";
/// Sections of the settings file that describe the variables, not preferences.
const BOOKKEEPING_GROUPS: [&str; 2] = ["__variables", "__variable_types"];

const ROBOT_MODELS: [&str; 7] = [
    "Delta X 1",
    "Delta X 2",
    "Delta X 3",
    "Delta X S",
    "Custom",
    "Delta X S V6",
    "Delta X S V4",
];
const CONVEYOR_TYPES: [&str; 4] = ["Desktop Conveyor", "X Conveyor", "Conveyor Hub X", "Custom"];
const ENCODER_TYPES: [&str; 3] = ["X Encoder", "Sub Encoder", "Virtual Encoder"];

/// Where the legacy app keeps `settings.ini` on this OS, if that file exists.
///
/// The legacy app stores it in Qt's `AppDataLocation`: `<data>/DeltaXRobotics/
/// DeltaRobotSoftware` in current builds, `<data>/DeltaRobotSoftware` in builds from before
/// it set an organization name, where `<data>` is `~/Library/Application Support` (macOS),
/// `%APPDATA%` (Windows) or `~/.local/share` (Linux). The newest location that exists wins.
pub fn default_settings_path() -> Option<PathBuf> {
    candidate_paths(dirs::data_dir().as_deref(), dirs::home_dir().as_deref())
        .into_iter()
        .find(|path| path.is_file())
}

/// Every place a legacy `settings.ini` can be, newest layout first.
fn candidate_paths(data_dir: Option<&Path>, home_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(data) = data_dir {
        paths.push(
            data.join(ORGANIZATION)
                .join(APPLICATION)
                .join(SETTINGS_FILE),
        );
        paths.push(data.join(APPLICATION).join(SETTINGS_FILE));
    }
    if let Some(home) = home_dir {
        // The legacy app's last resort when the OS reports no data folder.
        paths.push(home.join(format!(".{APPLICATION}")).join(SETTINGS_FILE));
    }
    paths
}

/// Read a legacy `settings.ini` (`None` = the default location) and list what can be
/// imported. A missing file is not an error: `found == false`.
pub fn scan(path: Option<&Path>) -> Result<LegacyScan> {
    match path {
        Some(path) => scan_file(path, &[]),
        None => scan_default(&candidate_paths(
            dirs::data_dir().as_deref(),
            dirs::home_dir().as_deref(),
        )),
    }
}

/// Scan the first of the default locations that has a settings file.
fn scan_default(candidates: &[PathBuf]) -> Result<LegacyScan> {
    let mut existing = candidates.iter().filter(|path| path.is_file());
    match existing.next() {
        Some(path) => {
            let others: Vec<PathBuf> = existing.cloned().collect();
            scan_file(path, &others)
        }
        None => Ok(LegacyScan {
            found: false,
            path: None,
            projects: Vec::new(),
            notes: vec![
                "No data of the legacy Delta X Software was found on this computer.".to_string(),
            ],
        }),
    }
}

/// Scan one settings file. `others` are further legacy settings files on this computer.
fn scan_file(path: &Path, others: &[PathBuf]) -> Result<LegacyScan> {
    if !path.is_file() {
        return Ok(LegacyScan {
            found: false,
            path: Some(path.display().to_string()),
            projects: Vec::new(),
            notes: vec![format!("{} does not exist.", path.display())],
        });
    }
    let legacy = Legacy::read(path)?;
    let mut notes = Vec::new();
    let mut projects = Vec::new();
    for scope in &legacy.scopes {
        let plan = legacy.plan(scope);
        projects.push(LegacyProject {
            name: scope.listed.clone(),
            devices: plan.device_summaries.clone(),
            variable_count: plan.variables.len() as u32,
        });
        notes.extend(plan.scan_notes(scope));
    }
    if legacy.scopes.is_empty() {
        notes.push("This settings file has no project that can be imported.".to_string());
    }
    let preferences = legacy.preference_groups();
    if !preferences.is_empty() {
        let count: usize = preferences.values().sum();
        let groups: Vec<&str> = preferences.keys().map(String::as_str).collect();
        notes.push(format!(
            "{} of the legacy app ({}) {} not imported; set them again in Settings.",
            count_of(count, "app preference"),
            groups.join(", "),
            if count == 1 { "is" } else { "are" }
        ));
    }
    if legacy.ini.unreadable_lines > 0 {
        notes.push(format!(
            "{} of the settings file could not be read and {} ignored.",
            count_of(legacy.ini.unreadable_lines, "line"),
            if legacy.ini.unreadable_lines == 1 {
                "was"
            } else {
                "were"
            }
        ));
    }
    for other in others {
        notes.push(format!(
            "Another legacy settings file exists at {}; choose it to import from it instead.",
            other.display()
        ));
    }
    Ok(LegacyScan {
        found: true,
        path: Some(path.display().to_string()),
        projects,
        notes,
    })
}

/// Create a new project from one legacy project: devices, variables and the given program
/// files. Switches `store` to the new project and reports what was imported and what was
/// skipped, with reasons.
pub fn import(store: &ProjectStore, request: &LegacyImportRequest) -> Result<LegacyImportReport> {
    let path = match &request.path {
        Some(path) => PathBuf::from(path),
        None => default_settings_path().ok_or_else(|| {
            Error::not_found("data of the legacy Delta X Software on this computer")
        })?,
    };
    if !path.is_file() {
        return Err(Error::not_found(format!(
            "legacy settings file {}",
            path.display()
        )));
    }
    let legacy = Legacy::read(&path)?;
    let scope = legacy.find_scope(&request.project).ok_or_else(|| {
        Error::not_found(format!(
            "legacy project \"{}\" in {}",
            request.project,
            path.display()
        ))
    })?;
    // Everything is worked out before the first file is written.
    let plan = legacy.plan(scope);
    let mut imported = Vec::new();
    let mut skipped = Vec::new();

    create_project(store, &scope.display)?;

    store.set_devices(plan.devices.clone())?;
    imported.extend(plan.device_items);
    skipped.extend(plan.skipped);

    for variable in plan.variables {
        match store.set(&variable.name, variable.value, true) {
            Ok(()) => imported.push(item("variable", &variable.name, variable.detail)),
            Err(e) => skipped.push(item("variable", &variable.name, e.message)),
        }
    }

    let mut program_ids = Vec::new();
    for program in plan.programs {
        let result = match &program.source {
            Some(source) => store.create_program(&program.name, Some(source)),
            None => store.import_program(Path::new(&program.path)),
        };
        match result {
            Ok(meta) => {
                let origin = match &program.source {
                    Some(_) => format!("program \"{}\" of the legacy project", program.name),
                    None => format!("copied from {}", program.path),
                };
                imported.push(item("program", &meta.file, origin));
                program_ids.push(meta.id);
            }
            Err(e) => skipped.push(item("program", &program.name, e.message)),
        }
    }
    for file in &request.program_files {
        match store.import_program(Path::new(file)) {
            Ok(meta) => {
                imported.push(item("program", &meta.file, format!("copied from {file}")));
                program_ids.push(meta.id);
            }
            Err(e) => skipped.push(item("program", file, e.message)),
        }
    }

    if let Some(device) = plan.default_device {
        if !program_ids.is_empty() {
            for id in &program_ids {
                store.set_program_device(id, Some(device.clone()))?;
            }
            imported.push(item(
                "setting",
                "Program.DefaultRobot",
                format!("{device} is the default device of the imported programs"),
            ));
        }
    }

    for (group, count) in legacy.preference_groups() {
        skipped.push(item(
            "setting",
            &group,
            format!(
                "{} of the legacy app; not part of a project — set them again in Settings",
                count_of(count, "app preference")
            ),
        ));
    }

    // The import is complete on disk before it is reported as done.
    store.flush()?;
    Ok(LegacyImportReport {
        project: store.info(),
        imported,
        skipped,
    })
}

/// "1 program", "3 programs".
fn count_of(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

fn item(kind: &str, name: &str, detail: impl Into<String>) -> ImportItem {
    ImportItem {
        kind: kind.to_string(),
        name: name.to_string(),
        detail: detail.into(),
    }
}

/// Create (and switch to) a project named after the legacy one. When that name is taken,
/// the legacy data goes into "<name> (imported)" rather than into an existing project.
fn create_project(store: &ProjectStore, display: &str) -> Result<ProjectInfo> {
    let base: String = display
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    let base = base.trim();
    let base = if base.is_empty() { "Imported" } else { base };
    let mut name = base.to_string();
    for attempt in 1..=50 {
        match store.create(&name, None) {
            Err(e) if e.code == ErrorCode::Conflict => {
                name = if attempt == 1 {
                    format!("{base} (imported)")
                } else {
                    format!("{base} (imported {attempt})")
                };
            }
            other => return other,
        }
    }
    Err(Error::new(
        ErrorCode::Conflict,
        format!("too many projects are already named \"{base}\""),
    ))
}

// ───────────────────────────── the legacy file ─────────────────────────────

/// One project of the legacy app.
#[derive(Debug, Clone, PartialEq)]
struct Scope {
    /// Prefix of its keys: `project0`, `cell_<hex>`.
    id: String,
    /// The name the user gave it; the id when it has none.
    display: String,
    /// The name shown in a scan: unique among the projects of the file.
    listed: String,
}

struct Legacy {
    ini: IniFile,
    scopes: Vec<Scope>,
}

/// A variable ready to be stored.
struct PlannedVariable {
    name: String,
    value: VarValue,
    detail: String,
}

/// A program to bring over: text saved inside the legacy project, or a file it points to.
struct PlannedProgram {
    name: String,
    source: Option<String>,
    path: String,
}

/// What importing one legacy project will do.
#[derive(Default)]
struct Plan {
    devices: Vec<DeviceConfig>,
    device_items: Vec<ImportItem>,
    /// `robot0 — COM5 @115200`, one per device of the legacy project.
    device_summaries: Vec<String>,
    variables: Vec<PlannedVariable>,
    programs: Vec<PlannedProgram>,
    default_device: Option<DeviceId>,
    skipped: Vec<ImportItem>,
}

impl Plan {
    /// What the user should know before importing.
    fn scan_notes(&self, scope: &Scope) -> Vec<String> {
        let mut notes: Vec<String> = self
            .skipped
            .iter()
            .filter(|skipped| skipped.kind != "variable")
            .map(|skipped| format!("{}: {} — {}", scope.listed, skipped.name, skipped.detail))
            .collect();
        let variables = self
            .skipped
            .iter()
            .filter(|skipped| skipped.kind == "variable")
            .count();
        if variables > 0 {
            notes.push(format!(
                "{}: {} cannot be converted and will be skipped.",
                scope.listed,
                count_of(variables, "variable")
            ));
        }
        if !self.programs.is_empty() {
            notes.push(format!(
                "{}: {} saved in the legacy project will be imported.",
                scope.listed,
                count_of(self.programs.len(), "program")
            ));
        }
        notes
    }
}

impl Legacy {
    fn read(path: &Path) -> Result<Self> {
        let size = std::fs::metadata(path)
            .map_err(|e| fsio::io_error(path, e))?
            .len();
        if size > MAX_SETTINGS_BYTES {
            return Err(fsio::invalid(format!(
                "{} is too large to be a settings file ({} MB)",
                path.display(),
                size / (1024 * 1024)
            )));
        }
        let bytes = std::fs::read(path).map_err(|e| fsio::io_error(path, e))?;
        Ok(Self::parse(&bytes))
    }

    fn parse(bytes: &[u8]) -> Self {
        let ini = ini::parse(bytes);
        let scopes = discover_scopes(&ini);
        Self { ini, scopes }
    }

    /// The project the user means: by the name shown in the scan, by its key prefix, or by
    /// its own name.
    fn find_scope(&self, wanted: &str) -> Option<&Scope> {
        let wanted = wanted.trim();
        let lowercase = wanted.to_lowercase();
        let tests: [&dyn Fn(&Scope) -> bool; 4] = [
            &|scope| scope.listed == wanted,
            &|scope| scope.id == wanted,
            &|scope| scope.display == wanted,
            &|scope| scope.listed.to_lowercase() == lowercase,
        ];
        tests
            .iter()
            .find_map(|test| self.scopes.iter().find(|scope| test(scope)))
    }

    /// Keys of one project without the `<project>.` prefix.
    fn scope_keys(&self, scope: &Scope) -> BTreeMap<&str, &QtValue> {
        let prefix = format!("{}.", scope.id);
        self.ini
            .values
            .range::<str, _>((Bound::Included(prefix.as_str()), Bound::Unbounded))
            .take_while(|(key, _)| key.starts_with(&prefix))
            .filter(|(key, _)| !key.contains('/'))
            .map(|(key, value)| (&key[prefix.len()..], value))
            .collect()
    }

    /// The Qt type the legacy app recorded for a variable.
    fn type_tag(&self, scope: &Scope, key: &str) -> Option<&str> {
        match self
            .ini
            .values
            .get(&format!("__variable_types/{}.{key}", scope.id))
        {
            Some(QtValue::Text(tag)) if !tag.trim().is_empty() => Some(tag.trim()),
            _ => None,
        }
    }

    /// App preferences in the file: group name → number of keys.
    fn preference_groups(&self) -> BTreeMap<String, usize> {
        let mut groups: BTreeMap<String, usize> = BTreeMap::new();
        for key in self.ini.values.keys() {
            let group = match key.split_once('/') {
                Some((group, _)) if BOOKKEEPING_GROUPS.contains(&group) => continue,
                Some((group, _)) => group,
                None => {
                    let root = key.split('.').next().unwrap_or(key);
                    if key == "Workspace.Projects" || self.scopes.iter().any(|s| s.id == root) {
                        continue;
                    }
                    // `Operator.fullScreen` → "Operator"; a bare key belongs to "General".
                    if key.contains('.') {
                        root
                    } else {
                        "General"
                    }
                }
            };
            *groups.entry(group.to_string()).or_default() += 1;
        }
        groups
    }

    fn plan(&self, scope: &Scope) -> Plan {
        let keys = self.scope_keys(scope);
        let mut plan = Plan::default();
        let mut consumed: BTreeSet<&str> =
            ["DisplayName", "Devices.Inventory", "Devices.RemovedSerial"]
                .into_iter()
                .filter(|key| keys.contains_key(key))
                .collect();

        self.plan_devices(&keys, &mut plan, &mut consumed);
        self.plan_programs(scope, &keys, &mut plan, &mut consumed);

        let mut names = BTreeSet::new();
        for (key, value) in &keys {
            if consumed.contains(key) {
                continue;
            }
            let Some((name, renamed)) = variable_name(key) else {
                plan.skipped.push(item(
                    "variable",
                    key,
                    "its name cannot be used as a variable name",
                ));
                continue;
            };
            if !names.insert(name.clone()) {
                plan.skipped.push(item(
                    "variable",
                    key,
                    format!("another variable is already named {name}"),
                ));
                continue;
            }
            match convert_value(value, self.type_tag(scope, key)) {
                Ok(value) => {
                    let mut detail = describe(&value);
                    if renamed {
                        detail.push_str(&format!(" (was named \"{key}\")"));
                    }
                    plan.variables.push(PlannedVariable {
                        name,
                        value,
                        detail,
                    });
                }
                Err(reason) => plan.skipped.push(item("variable", key, reason)),
            }
        }
        plan
    }

    fn plan_devices<'a>(
        &self,
        keys: &BTreeMap<&'a str, &'a QtValue>,
        plan: &mut Plan,
        consumed: &mut BTreeSet<&'a str>,
    ) {
        // Connection and model keys describe devices; they are not project variables.
        let mut with_keys: BTreeSet<&str> = BTreeSet::new();
        for key in keys.keys().copied() {
            let Some((first, rest)) = key.split_once('.') else {
                continue;
            };
            let owner = first.strip_prefix("Conveyor_").unwrap_or(first);
            let Some(kind) = device_kind(owner) else {
                continue;
            };
            let describes_device = rest.starts_with("COM.")
                || rest == "DisplayName"
                || matches!(
                    (kind, rest),
                    (DeviceKind::Robot, "Model" | "DOF")
                        | (DeviceKind::Conveyor, "ConveyorType")
                        | (DeviceKind::Encoder, "EncoderType")
                );
            if describes_device {
                consumed.insert(key);
            }
            if first == owner {
                with_keys.insert(owner);
            }
        }

        // The legacy app's own rule: its saved device list, else every device with data,
        // minus the devices the user removed.
        let removed = string_list(keys.get("Devices.RemovedSerial").copied());
        let listed: Vec<String> = match keys.get("Devices.Inventory").copied() {
            // In the order the user added them.
            Some(saved) if *saved != QtValue::Invalid => string_list(Some(saved)),
            _ => {
                let mut found: Vec<String> = with_keys.iter().map(|id| id.to_string()).collect();
                found.sort_by_key(|id| device_order(id));
                found
            }
        };
        let mut ids: Vec<String> = Vec::new();
        for id in listed {
            if device_kind(&id).is_some() && !removed.contains(&id) && !ids.contains(&id) {
                ids.push(id);
            }
        }

        let default_baud = self
            .ini
            .values
            .get("Device/defaultBaudrate")
            .and_then(number_of)
            .and_then(baud_of)
            .unwrap_or(DEFAULT_BAUD);

        for id in &ids {
            let Some(kind) = device_kind(id) else {
                continue;
            };
            let get = |suffix: &str| keys.get(format!("{id}.{suffix}").as_str()).copied();
            let (profile, attention) = match kind {
                DeviceKind::Robot => robot_profile(get("Model")),
                DeviceKind::Conveyor => conveyor_profile(get("ConveyorType").or_else(|| {
                    keys.get(format!("Conveyor_{id}.ConveyorType").as_str())
                        .copied()
                })),
                DeviceKind::Encoder => encoder_profile(get("EncoderType")),
                DeviceKind::Slider => ("slider-x", None),
                // The legacy app had no PLC devices: `device_kind` never gives this.
                DeviceKind::Generic | DeviceKind::Io => (GENERIC_PROFILE, None),
            };
            let baud = get("COM.Baudrate")
                .and_then(number_of)
                .and_then(baud_of)
                .unwrap_or(default_baud);
            let saved_ports: Vec<String> = ["COM.Name", "COM.Address", "COM.LastSerialPort"]
                .into_iter()
                .filter_map(|key| text_of(get(key)))
                .collect();
            let simulated = saved_ports
                .first()
                .is_some_and(|port| port.eq_ignore_ascii_case("simulation"));
            let link = if simulated && profile != GENERIC_PROFILE {
                Some(LinkConfig::Simulated {
                    model: profile.to_string(),
                })
            } else {
                saved_ports
                    .iter()
                    .find(|port| is_real_port(port))
                    .map(|port| parse_link(port, baud, cfg!(unix)))
            };
            let Some(link) = link else {
                plan.device_summaries.push(format!("{id} — no saved port"));
                plan.skipped.push(item(
                    "device",
                    id,
                    "the legacy project has no port or address for it; add it again in Devices",
                ));
                continue;
            };
            plan.device_summaries
                .push(format!("{id} — {}", link_text(&link)));
            plan.device_items.push(item(
                "device",
                id,
                format!("{} on {}", profile_name(profile), link_text(&link)),
            ));
            if let Some(attention) = attention {
                let key = match kind {
                    DeviceKind::Robot => "Model",
                    DeviceKind::Conveyor => "ConveyorType",
                    _ => "EncoderType",
                };
                plan.skipped
                    .push(item("setting", &format!("{id}.{key}"), attention));
            }
            plan.devices.push(DeviceConfig {
                id: id.clone(),
                name: text_of(get("DisplayName")).unwrap_or_else(|| friendly_name(id, kind)),
                kind,
                profile: profile.to_string(),
                link,
                auto_connect: get("COM.ConnectOnStartup").is_some_and(is_true),
                options: DeviceOptions {
                    // The legacy "DOF" choice: how many of W, U, V the robot has (0–3).
                    extra_axes: match kind {
                        DeviceKind::Robot => get("DOF")
                            .and_then(number_of)
                            .map(|n| n.clamp(0.0, 3.0) as u8),
                        _ => None,
                    },
                    ..DeviceOptions::default()
                },
                usb: None,
            });
        }

        // Devices the user removed in the legacy app still have keys; say so once each.
        for id in with_keys {
            if !ids.iter().any(|kept| kept == id) {
                plan.skipped.push(item(
                    "device",
                    id,
                    "it was removed from the legacy project; its old connection settings were \
                     ignored",
                ));
            }
        }
    }

    fn plan_programs<'a>(
        &self,
        scope: &Scope,
        keys: &BTreeMap<&'a str, &'a QtValue>,
        plan: &mut Plan,
        consumed: &mut BTreeSet<&'a str>,
    ) {
        if let Some((&key, &value)) = keys.get_key_value("Programs.Sources") {
            consumed.insert(key);
            // A list of { name, source, path }, stored as JSON text.
            let tag = self.type_tag(scope, key).or(Some("QVariantList"));
            let entries = match convert_value(value, tag) {
                Ok(VarValue::List(entries)) => entries,
                _ => Vec::new(),
            };
            for (index, entry) in entries.iter().enumerate() {
                let VarValue::Map(entry) = entry else {
                    continue;
                };
                let field = |name: &str| match entry.get(name) {
                    Some(VarValue::Text(text)) => text.clone(),
                    Some(VarValue::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                let (source, path) = (field("source"), field("path"));
                let name = program_name(&field("name"), &path, index);
                if !source.trim().is_empty() {
                    plan.programs.push(PlannedProgram {
                        name,
                        source: Some(source),
                        path,
                    });
                } else if !path.trim().is_empty() && Path::new(&path).is_file() {
                    plan.programs.push(PlannedProgram {
                        name,
                        source: None,
                        path,
                    });
                } else if !path.trim().is_empty() {
                    plan.skipped.push(item(
                        "program",
                        &name,
                        format!("its file {path} no longer exists"),
                    ));
                }
                // An entry with neither text nor a file is an empty editor tab.
            }
        }
        if let Some((&key, &value)) = keys.get_key_value("Program.DefaultRobot") {
            consumed.insert(key);
            match text_of(Some(value)) {
                Some(device) if plan.devices.iter().any(|d| d.id == device) => {
                    plan.default_device = Some(device);
                }
                Some(device) => plan.skipped.push(item(
                    "setting",
                    key,
                    format!("{device} is not one of the imported devices"),
                )),
                None => {}
            }
        }
    }
}

/// `project12` or `cell_` + 32 lowercase hex digits: the only key prefixes the legacy app
/// uses for projects.
fn is_scope_id(id: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    id.strip_prefix("project").is_some_and(digits)
        || id.strip_prefix("cell_").is_some_and(|hex| {
            hex.len() == 32
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// `project2` before `project10`; other ids after, by name.
fn scope_order(id: &str) -> (u8, u64, String) {
    match id
        .strip_prefix("project")
        .and_then(|n| n.parse::<u64>().ok())
    {
        Some(n) => (0, n, String::new()),
        None => (1, 0, id.to_string()),
    }
}

/// The projects of the file: the legacy app's own list first, then every other project
/// whose data is still in the file.
fn discover_scopes(ini: &IniFile) -> Vec<Scope> {
    let mut ids: Vec<String> = Vec::new();
    for id in string_list(ini.values.get("Workspace.Projects")) {
        if is_scope_id(&id) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    let mut others: Vec<&str> = ini
        .values
        .keys()
        .filter(|key| !key.contains('/'))
        .filter_map(|key| key.split_once('.'))
        .map(|(root, _)| root)
        .filter(|root| {
            is_scope_id(root)
                || ini
                    .values
                    .contains_key(&format!("{root}.Devices.Inventory"))
        })
        .filter(|root| !ids.iter().any(|id| id.as_str() == *root))
        .collect();
    others.sort_by_key(|id| scope_order(id));
    others.dedup();
    ids.extend(others.into_iter().map(str::to_string));

    let displays: Vec<String> = ids
        .iter()
        .map(|id| {
            text_of(ini.values.get(&format!("{id}.DisplayName"))).unwrap_or_else(|| id.clone())
        })
        .collect();
    ids.iter()
        .zip(&displays)
        .map(|(id, display)| {
            let unique = displays.iter().filter(|other| *other == display).count() == 1;
            Scope {
                id: id.clone(),
                display: display.clone(),
                listed: if unique || display == id {
                    display.clone()
                } else {
                    format!("{display} ({id})")
                },
            }
        })
        .collect()
}

// ───────────────────────────── devices ─────────────────────────────

/// `robot0`, `conveyor3`, `device12`: the legacy app's device ids.
fn device_kind(id: &str) -> Option<DeviceKind> {
    let kinds = [
        ("robot", DeviceKind::Robot),
        ("conveyor", DeviceKind::Conveyor),
        ("encoder", DeviceKind::Encoder),
        ("slider", DeviceKind::Slider),
        ("device", DeviceKind::Generic),
    ];
    kinds.into_iter().find_map(|(prefix, kind)| {
        let number = id.strip_prefix(prefix)?;
        let canonical = !number.is_empty()
            && number.len() <= 4
            && number.bytes().all(|b| b.is_ascii_digit())
            && (number == "0" || !number.starts_with('0'));
        canonical.then_some(kind)
    })
}

/// Robots first, then conveyors, encoders, sliders, other devices; by number within a kind.
fn device_order(id: &str) -> (u8, u32) {
    let digits = id.trim_start_matches(|c: char| !c.is_ascii_digit());
    let rank = match device_kind(id) {
        Some(DeviceKind::Robot) => 0,
        Some(DeviceKind::Conveyor) => 1,
        Some(DeviceKind::Encoder) => 2,
        Some(DeviceKind::Slider) => 3,
        _ => 4,
    };
    (rank, digits.parse().unwrap_or(u32::MAX))
}

/// The name the legacy app showed for a device: "Robot 1" for `robot0`.
fn friendly_name(id: &str, kind: DeviceKind) -> String {
    let label = match kind {
        DeviceKind::Robot => "Robot",
        DeviceKind::Conveyor => "Conveyor",
        DeviceKind::Encoder => "Encoder",
        DeviceKind::Slider => "Slider",
        DeviceKind::Generic | DeviceKind::Io => "External device",
    };
    format!("{label} {}", u64::from(device_order(id).1) + 1)
}

fn profile_name(profile: &str) -> &str {
    match profile {
        "delta-x-2" => "Delta X 2",
        "delta-x-3" => "Delta X 3",
        "x-conveyor" => "X Conveyor",
        "x-encoder" => "X Encoder",
        "slider-x" => "Slider X",
        _ => "generic device",
    }
}

/// A choice saved as the index of a list (or, in some builds, as its text).
fn choice(value: Option<&QtValue>, names: &[&str]) -> Option<(Option<usize>, String)> {
    let value = value?;
    if let Some(index) = number_of(value).filter(|n| n.fract() == 0.0 && *n >= 0.0) {
        let index = index as usize;
        let name = names
            .get(index)
            .map_or_else(|| format!("number {index}"), |name| name.to_string());
        return Some((Some(index), name));
    }
    let text = text_of(Some(value))?;
    let simple = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    let index = names.iter().position(|name| simple(name) == simple(&text));
    Some((index, text))
}

/// Profile of a robot, and what the user must check when there is no profile for its model.
fn robot_profile(model: Option<&QtValue>) -> (&'static str, Option<String>) {
    match choice(model, &ROBOT_MODELS) {
        Some((Some(1), _)) => ("delta-x-2", None),
        Some((Some(2), _)) => ("delta-x-3", None),
        Some((_, name)) => (
            GENERIC_PROFILE,
            Some(format!(
                "there is no profile for the model \"{name}\" yet; the robot was imported as a \
                 generic device — choose its profile in Devices"
            )),
        ),
        None => (
            GENERIC_PROFILE,
            Some(
                "the legacy project does not say which robot model this is; the robot was \
                 imported as a generic device — choose its profile in Devices"
                    .to_string(),
            ),
        ),
    }
}

fn conveyor_profile(kind: Option<&QtValue>) -> (&'static str, Option<String>) {
    match choice(kind, &CONVEYOR_TYPES) {
        None | Some((Some(1), _)) => ("x-conveyor", None),
        Some((Some(0), name)) => (
            "x-conveyor",
            Some(format!(
                "\"{name}\" was imported with the X Conveyor profile; check that it responds"
            )),
        ),
        Some((_, name)) => (
            GENERIC_PROFILE,
            Some(format!(
                "there is no profile for the conveyor type \"{name}\"; it was imported as a \
                 generic device"
            )),
        ),
    }
}

fn encoder_profile(kind: Option<&QtValue>) -> (&'static str, Option<String>) {
    match choice(kind, &ENCODER_TYPES) {
        None | Some((Some(0), _)) => ("x-encoder", None),
        Some((_, name)) => (
            GENERIC_PROFILE,
            Some(format!(
                "there is no profile for the encoder type \"{name}\"; it was imported as a \
                 generic device"
            )),
        ),
    }
}

/// A saved port the device can really be reached at (not a placeholder of the legacy UI).
fn is_real_port(port: &str) -> bool {
    !["", "none", "auto", "simulation"]
        .iter()
        .any(|placeholder| port.eq_ignore_ascii_case(placeholder))
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// What the legacy app does with a saved port: `host:port` and `tcp://host:port` are TCP,
/// everything else is a serial port name.
fn parse_link(saved: &str, baud: u32, unix: bool) -> LinkConfig {
    let scheme = strip_prefix_ignore_case(saved, "tcp://");
    let address = scheme.unwrap_or(saved).trim();
    let windows_port = strip_prefix_ignore_case(address, "COM").is_some();
    if scheme.is_some() || !(windows_port || address.starts_with('/')) {
        if let Some((host, port)) = address.rsplit_once(':') {
            let port = port.trim().parse::<u16>().ok().filter(|port| *port > 0);
            if let (false, Some(port)) = (host.trim().is_empty(), port) {
                return LinkConfig::Tcp {
                    host: host.trim().to_string(),
                    port,
                };
            }
        }
    }
    LinkConfig::Serial {
        port: serial_port_name(address, unix),
        baud,
    }
}

/// The legacy app saved Qt's short port name (`cu.usbserial-10`, `ttyUSB0`); the OS name
/// on macOS and Linux is that name under `/dev/`.
fn serial_port_name(name: &str, unix: bool) -> String {
    let windows_port = strip_prefix_ignore_case(name, "COM")
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
    if unix && !windows_port && !name.contains('/') && !name.contains('\\') {
        format!("/dev/{name}")
    } else {
        name.to_string()
    }
}

fn link_text(link: &LinkConfig) -> String {
    match link {
        LinkConfig::Serial { port, baud } => format!("{port} @{baud}"),
        LinkConfig::Tcp { host, port } => format!("{host}:{port} (TCP)"),
        LinkConfig::Simulated { .. } => "the built-in simulator".to_string(),
        LinkConfig::ModbusTcp { host, port, .. } => format!("{host}:{port} (Modbus TCP)"),
        LinkConfig::ModbusRtu { port, baud, .. } => format!("{port} @{baud} (Modbus RTU)"),
    }
}

fn baud_of(number: f64) -> Option<u32> {
    (number.fract() == 0.0 && (1.0..=f64::from(u32::MAX)).contains(&number))
        .then_some(number as u32)
}

// ───────────────────────────── reading values ─────────────────────────────

/// A value as trimmed text; `None` when it is empty or not a single value.
fn text_of(value: Option<&QtValue>) -> Option<String> {
    let text = match value? {
        QtValue::Text(text) => text.trim().to_string(),
        QtValue::Int(n) => n.to_string(),
        QtValue::UInt(n) => n.to_string(),
        QtValue::Double(n) => n.to_string(),
        QtValue::Bool(b) => b.to_string(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

fn number_of(value: &QtValue) -> Option<f64> {
    let number = match value {
        QtValue::Int(n) => *n as f64,
        QtValue::UInt(n) => *n as f64,
        QtValue::Double(n) => *n,
        QtValue::Bool(b) => f64::from(u8::from(*b)),
        QtValue::Text(text) => text.trim().parse().ok()?,
        _ => return None,
    };
    number.is_finite().then_some(number)
}

fn is_true(value: &QtValue) -> bool {
    match value {
        QtValue::Bool(b) => *b,
        QtValue::Text(text) => matches!(text.trim().to_ascii_lowercase().as_str(), "true" | "1"),
        other => number_of(other).is_some_and(|n| n != 0.0),
    }
}

/// A Qt string list. QSettings stores a list of one item as plain text and an empty list
/// as an invalid value.
fn string_list(value: Option<&QtValue>) -> Vec<String> {
    match value {
        Some(QtValue::StringList(items)) => items.clone(),
        Some(QtValue::List(items)) => items.iter().filter_map(|i| text_of(Some(i))).collect(),
        Some(single) => text_of(Some(single)).into_iter().collect(),
        None => Vec::new(),
    }
}

// ───────────────────────────── variables ─────────────────────────────

/// A legacy key as a variable name of this app, and whether it had to change.
fn variable_name(key: &str) -> Option<(String, bool)> {
    if let Ok(name) = normalize_var_name(key) {
        let renamed = name != key;
        return Some((name, renamed));
    }
    let cleaned: String = key
        .chars()
        .map(|c| {
            if c.is_whitespace() || c.is_control() || c == '#' {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned: Vec<&str> = cleaned.split('.').filter(|part| !part.is_empty()).collect();
    normalize_var_name(&cleaned.join("."))
        .ok()
        .map(|name| (name, true))
}

/// Name for a program saved in the legacy project.
fn program_name(name: &str, path: &str, index: usize) -> String {
    let clean = |text: &str| -> String {
        let text: String = text.chars().filter(|c| !c.is_control()).take(80).collect();
        text.trim().to_string()
    };
    let name = clean(name);
    if !name.is_empty() {
        return name;
    }
    let stem = Path::new(path)
        .file_stem()
        .map(|stem| clean(&stem.to_string_lossy()))
        .unwrap_or_default();
    if stem.is_empty() {
        format!("program{index}")
    } else {
        stem
    }
}

/// What a variable became, for the report.
fn describe(value: &VarValue) -> String {
    match value {
        VarValue::Null => "empty".to_string(),
        VarValue::Number(_) => "number".to_string(),
        VarValue::Text(_) => "text".to_string(),
        VarValue::Bool(_) => "true/false".to_string(),
        VarValue::Point2(_) => "point (x, y)".to_string(),
        VarValue::Point3(_) => "point (x, y, z)".to_string(),
        VarValue::Matrix(rows) => {
            format!("matrix {}×{}", rows.len(), rows.first().map_or(0, Vec::len))
        }
        VarValue::List(items) => format!("list of {}", items.len()),
        VarValue::Map(map) => format!("map with {} entries", map.len()),
    }
}

/// Text that is a plain decimal number (`12`, `-0.5`, `1e-05`). `007` and very long digit
/// strings are names or codes, not numbers.
fn canonical_number(text: &str) -> Option<f64> {
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (unsigned, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let plain_whole =
        all_digits(whole) && whole.len() <= 15 && (whole.len() == 1 || !whole.starts_with('0'));
    let plain_fraction = fraction.is_none_or(all_digits);
    let plain_exponent =
        exponent.is_none_or(|e| all_digits(e.strip_prefix(['+', '-']).unwrap_or(e)));
    if !(plain_whole && plain_fraction && plain_exponent) {
        return None;
    }
    text.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Comma-separated numbers, as the legacy app writes points and transforms.
fn numbers(text: &str) -> Option<Vec<f64>> {
    text.split(',')
        .map(|part| part.trim().parse::<f64>().ok().filter(|n| n.is_finite()))
        .collect()
}

fn text_or_number(text: &str) -> VarValue {
    match canonical_number(text) {
        Some(number) => VarValue::Number(number),
        None => VarValue::Text(text.to_string()),
    }
}

fn json_to_var(json: &serde_json::Value) -> VarValue {
    use serde_json::Value;
    match json {
        Value::Null => VarValue::Null,
        Value::Bool(b) => VarValue::Bool(*b),
        Value::Number(n) => VarValue::Number(n.as_f64().unwrap_or(0.0)),
        Value::String(text) => VarValue::Text(text.clone()),
        Value::Array(items) => VarValue::List(items.iter().map(json_to_var).collect()),
        Value::Object(map) => VarValue::Map(
            map.iter()
                .map(|(key, value)| (key.clone(), json_to_var(value)))
                .collect(),
        ),
    }
}

fn parse_json(text: &str) -> Option<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(text.trim())
        .ok()
        .filter(|json| !json.is_null())
}

fn rect_map(x: f64, y: f64, width: f64, height: f64) -> VarValue {
    VarValue::Map(BTreeMap::from([
        ("x".to_string(), VarValue::Number(x)),
        ("y".to_string(), VarValue::Number(y)),
        ("width".to_string(), VarValue::Number(width)),
        ("height".to_string(), VarValue::Number(height)),
    ]))
}

fn point_list(points: impl IntoIterator<Item = (f64, f64)>) -> VarValue {
    VarValue::List(
        points
            .into_iter()
            .map(|(x, y)| VarValue::Point2(Point2 { x, y }))
            .collect(),
    )
}

/// Text of a variable the legacy app saved before it recorded types. It guessed, and this
/// guesses the same way: JSON, then 2, 3 or 6 numbers, then a single number or true/false.
fn convert_untyped_text(text: &str) -> VarValue {
    let trimmed = text.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Some(json) = parse_json(trimmed) {
            return json_to_var(&json);
        }
    }
    if let Some(values) = numbers(trimmed) {
        match values[..] {
            [x, y] => return VarValue::Point2(Point2 { x, y }),
            [x, y, z] => return VarValue::Point3(Point3::at(x, y, z)),
            [_, _, _, _, _, _] => return VarValue::Matrix(qvariant::affine_matrix(&values)),
            _ => {}
        }
    }
    match trimmed {
        "true" => VarValue::Bool(true),
        "false" => VarValue::Bool(false),
        _ => text_or_number(text),
    }
}

/// Text of a variable whose Qt type the legacy app recorded.
fn convert_typed_text(text: &str, tag: &str) -> VarValue {
    let trimmed = text.trim();
    let values = numbers(trimmed).unwrap_or_default();
    let converted = match tag {
        // Many numbers were typed into text boxes: "115200" is a number to every script.
        "QString" => Some(text_or_number(text)),
        "QUrl" | "QDate" | "QTime" | "QDateTime" | "QByteArray" => {
            Some(VarValue::Text(text.to_string()))
        }
        "bool" => match trimmed.to_ascii_lowercase().as_str() {
            "true" | "1" => Some(VarValue::Bool(true)),
            "false" | "0" => Some(VarValue::Bool(false)),
            _ => None,
        },
        "int" | "uint" | "qlonglong" | "qulonglong" | "double" | "float" | "short" | "ushort"
        | "long" | "ulong" => match values[..] {
            [number] => Some(VarValue::Number(number)),
            _ => None,
        },
        "QPointF" | "QPoint" | "QVector2D" => match values[..] {
            [x, y] => Some(VarValue::Point2(Point2 { x, y })),
            _ => None,
        },
        "QVector3D" => match values[..] {
            [x, y, z] => Some(VarValue::Point3(Point3::at(x, y, z))),
            _ => None,
        },
        "QRectF" | "QRect" => match values[..] {
            [x, y, width, height] => Some(rect_map(x, y, width, height)),
            _ => None,
        },
        "QTransform" | "QMatrix" => match values.len() {
            9 => Some(VarValue::Matrix(
                values.chunks(3).map(<[f64]>::to_vec).collect(),
            )),
            6 => Some(VarValue::Matrix(qvariant::affine_matrix(&values))),
            _ => None,
        },
        "QPolygonF" => parse_json(trimmed).and_then(|json| {
            let points = json
                .as_array()?
                .iter()
                .filter_map(|point| match &point.as_array()?[..] {
                    [x, y] => Some((x.as_f64()?, y.as_f64()?)),
                    _ => None,
                });
            Some(point_list(points.collect::<Vec<_>>()))
        }),
        "QVariantMap" | "QVariantList" => parse_json(trimmed).map(|json| json_to_var(&json)),
        "QStringList" => Some(VarValue::List(vec![VarValue::Text(text.to_string())])),
        _ => None,
    };
    // A value that does not fit its recorded type is still the user's data.
    converted.unwrap_or_else(|| convert_untyped_text(text))
}

/// Convert a legacy value. `Err` is the reason it cannot become a variable, in words a
/// user understands.
fn convert_value(value: &QtValue, tag: Option<&str>) -> std::result::Result<VarValue, String> {
    let converted = match value {
        QtValue::Invalid => match tag {
            Some("QStringList" | "QVariantList") => VarValue::List(Vec::new()),
            _ => VarValue::Null,
        },
        QtValue::Bool(b) => VarValue::Bool(*b),
        QtValue::Int(n) => VarValue::Number(*n as f64),
        QtValue::UInt(n) => VarValue::Number(*n as f64),
        QtValue::Double(n) => VarValue::Number(*n),
        QtValue::Text(text) => match tag {
            Some(tag) => convert_typed_text(text, tag),
            None => convert_untyped_text(text),
        },
        QtValue::StringList(items) => match tag {
            // A point or transform that lost its quotes (a file edited by hand).
            Some(
                "QPointF" | "QPoint" | "QVector2D" | "QVector3D" | "QRectF" | "QRect"
                | "QTransform" | "QMatrix",
            ) => convert_typed_text(&items.join(","), tag.unwrap_or_default()),
            _ => VarValue::List(items.iter().cloned().map(VarValue::Text).collect()),
        },
        QtValue::List(items) => VarValue::List(
            items
                .iter()
                .map(|item| convert_value(item, None))
                .collect::<std::result::Result<_, _>>()?,
        ),
        QtValue::Map(map) => VarValue::Map(
            map.iter()
                .map(|(key, value)| Ok((key.clone(), convert_value(value, None)?)))
                .collect::<std::result::Result<_, String>>()?,
        ),
        QtValue::Bytes(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) if !text.chars().any(|c| c.is_control() && !c.is_whitespace()) => {
                VarValue::Text(text.to_string())
            }
            _ => {
                return Err(format!(
                    "it is binary data ({} bytes) that only the legacy app can read",
                    bytes.len()
                ))
            }
        },
        QtValue::Point { x, y } => VarValue::Point2(Point2 { x: *x, y: *y }),
        QtValue::Size { width, height } => VarValue::Map(BTreeMap::from([
            ("width".to_string(), VarValue::Number(*width)),
            ("height".to_string(), VarValue::Number(*height)),
        ])),
        QtValue::Rect {
            x,
            y,
            width,
            height,
        } => rect_map(*x, *y, *width, *height),
        QtValue::Vector(values) => match values[..] {
            [x, y] => VarValue::Point2(Point2 { x, y }),
            [x, y, z] => VarValue::Point3(Point3::at(x, y, z)),
            _ => VarValue::List(values.iter().copied().map(VarValue::Number).collect()),
        },
        QtValue::Matrix(rows) => VarValue::Matrix(rows.clone()),
        QtValue::Polygon(points) => point_list(points.iter().copied()),
        QtValue::Unsupported(kind) => {
            return Err(format!(
                "it is a {kind} value, which only the legacy app can read"
            ))
        }
    };
    if !is_finite_value(&converted) {
        return Err("it holds a number that is not finite (NaN or infinity)".to_string());
    }
    Ok(converted)
}
