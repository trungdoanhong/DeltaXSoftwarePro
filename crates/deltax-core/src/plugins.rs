//! Plugins installed on this computer: reading a plugin file, keeping it in the data folder
//! and answering the calls of its page under the permissions it was installed with.
//!
//! - A plugin lives in `<data dir>/plugins/<id>/`: `plugin.json` (a [`PluginInfo`]) and
//!   `index.html` (its page). Installing a newer file of the same plugin replaces both and
//!   keeps whether it is turned on.
//! - The page runs in a sealed frame of the interface. Everything it asks of the app goes
//!   through [`Engine::plugin_call`], which is the whole policy: the plugin must be
//!   installed and on, the call must be one of the list below and its permission must have
//!   been granted. Only the person at the computer reaches it (the remote door and AI
//!   clients do not).
//! - A plugin writes what a user could write by hand: taught points under its namespace and
//!   programs. It replaces only programs whose first line still names it, never one that is
//!   running, and it has no call that reaches a device.
//! - What a plugin keeps for a project (the paper, the pens) is `<project>/plugins/<id>.json`;
//!   with `files`, the folder `<project>/plugins/<id>/` is its own.
//! - The calls of the data, control and helper steps are in `plugin_rights.rs`.
//! - A plugin with a helper program keeps its files in `<data dir>/plugins/<id>/helper/`. From
//!   a file it is installed only in developer mode.
//! - The store's list may withdraw a plugin ([`PluginStore::apply_withdrawals`]): it is turned
//!   off, cannot be turned on, and that version cannot be installed again, from the store or
//!   from a file. See `plugin_market.rs`.

use crate::Engine;
use deltax_contract::files::{self, JsonFile};
use deltax_contract::*;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The largest plugin file without a helper program.
pub const MAX_PLUGIN_FILE: u64 = 20 * 1024 * 1024;
/// The largest plugin file that brings a helper program (its files, a model…).
pub const MAX_HELPER_PLUGIN_FILE: u64 = 256 * 1024 * 1024;
const MAX_ICON: usize = 256 * 1024;
/// The most a plugin keeps per project.
const MAX_STORAGE: usize = 1024 * 1024;
/// The longest program a plugin may write.
const MAX_PROGRAM: usize = 8 * 1024 * 1024;
const MAX_NAME: usize = 60;
const MAX_DESCRIPTION: usize = 400;

/// The first line of every program a plugin writes, up to the plugin's id.
const MARK: &str = "; Made by the plugin ";

/// The first line of a program written by plugin `id`.
pub fn program_mark(id: &str) -> String {
    format!("{MARK}{id}. Saving it again from the plugin replaces this program.")
}

/// Whether `source` was written by plugin `id` and still says so on its first line.
pub(crate) fn made_by(source: &str, id: &str) -> bool {
    let first = source.lines().next().unwrap_or("").trim();
    first
        .strip_prefix(MARK)
        .and_then(|rest| rest.strip_prefix(id))
        .is_some_and(|rest| rest.is_empty() || rest == "." || rest.starts_with(". "))
}

// ───────────────────────────── the file ─────────────────────────────

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginFile {
    format: String,
    manifest: RawManifest,
    #[serde(default)]
    icon: Option<String>,
    page: String,
    /// The helper program's files: path (with `/`) → base64.
    #[serde(default)]
    files: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawManifest {
    id: String,
    version: String,
    sdk: u32,
    name: BTreeMap<String, String>,
    description: BTreeMap<String, String>,
    author: String,
    #[serde(default)]
    homepage: Option<String>,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    keywords: Vec<String>,
    namespace: String,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    network: Vec<String>,
    #[serde(default)]
    panel: Option<PluginPanel>,
    #[serde(default)]
    helper: Option<PluginHelper>,
}

/// A plugin file that passed every check.
pub(crate) struct Package {
    pub manifest: PluginManifest,
    pub icon: Option<String>,
    pub page: String,
    pub sha256: String,
    /// The helper program's files, by path inside `helper/`.
    pub files: Vec<(String, Vec<u8>)>,
}

impl Package {
    fn helper_size(&self) -> u64 {
        self.files.iter().map(|(_, b)| b.len() as u64).sum()
    }
}

/// `https://host`, `http://host:port`: what a plugin may name in `network`, as it is kept
/// (lowercase, no trailing `/`). A path is not part of it: the whole host is allowed.
pub(crate) fn network_origin(address: &str) -> Option<String> {
    let address = address.trim().trim_end_matches('/').to_ascii_lowercase();
    let (scheme, rest) = address.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ', '\\']) {
        return None;
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(']') || rest.starts_with('[') => {
            if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            port.parse::<u16>().ok().filter(|p| *p > 0)?;
            (host, Some(port))
        }
        _ => (rest, None),
    };
    let host_ok = !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '[' | ']' | ':'));
    host_ok.then(|| match port {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    })
}

/// A path inside the helper's folder or a plugin's own folder: `a/b.txt`, no `..`, no root.
pub(crate) fn plain_path(path: &str) -> bool {
    let path = path.trim();
    !path.is_empty()
        && path.len() <= 240
        && !path.starts_with('/')
        && !path.contains('\\')
        && path.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.starts_with('.')
                && part.chars().all(|c| {
                    !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')
                })
        })
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `com.deltaxrobot.art`: two or more parts of lowercase letters, digits and dashes.
pub(crate) fn valid_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    id.len() <= 64
        && parts.len() >= 2
        && parts.iter().all(|p| {
            let mut chars = p.chars();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
}

/// `1.2.3` or `1.2.3-beta.1`.
pub(crate) fn valid_version(version: &str) -> bool {
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let numbers: Vec<&str> = core.split('.').collect();
    version.len() <= 40
        && numbers.len() == 3
        && numbers
            .iter()
            .all(|n| !n.is_empty() && n.len() <= 9 && n.chars().all(|c| c.is_ascii_digit()))
        && pre.is_none_or(|pre| {
            !pre.is_empty()
                && pre
                    .split('.')
                    .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric()))
        })
}

/// `Art`: a capital letter, then 1 to 15 letters or digits.
pub(crate) fn valid_namespace(namespace: &str) -> bool {
    let mut chars = namespace.chars();
    (2..=16).contains(&namespace.len())
        && chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_alphanumeric())
}

fn texts(
    field: &str,
    texts: BTreeMap<String, String>,
    max: usize,
) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (lang, text) in texts {
        let text = text.trim().to_string();
        let lang_ok = (2..=8).contains(&lang.len())
            && lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !lang_ok {
            return Err(Error::invalid(format!(
                "{field}: {lang:?} is not a language code"
            )));
        }
        if text.chars().count() > max {
            return Err(Error::invalid(format!(
                "{field} ({lang}) is longer than {max} characters"
            )));
        }
        if !text.is_empty() {
            out.insert(lang, text);
        }
    }
    if !out.contains_key("en") {
        return Err(Error::invalid(format!(
            "{field} has no English (\"en\") text"
        )));
    }
    Ok(out)
}

pub(crate) fn manifest(raw: RawManifest) -> Result<PluginManifest> {
    if !valid_id(&raw.id) {
        return Err(Error::invalid(format!(
            "{:?} is not a plugin id (lowercase, with dots: com.example.drawing)",
            raw.id
        )));
    }
    if !valid_version(&raw.version) {
        return Err(Error::invalid(format!(
            "{:?} is not a version (1.2.0 or 1.2.0-beta.1)",
            raw.version
        )));
    }
    if raw.sdk == 0 {
        return Err(Error::invalid("sdk must be 1 or more"));
    }
    if raw.sdk > PLUGIN_SDK {
        return Err(Error::unsupported(format!(
            "this plugin needs a newer Delta X Software Pro (plugin calls {}, this app has {PLUGIN_SDK})",
            raw.sdk
        )));
    }
    let author = raw.author.trim().to_string();
    if author.is_empty() || author.chars().count() > 100 {
        return Err(Error::invalid("author must be 1 to 100 characters"));
    }
    if !valid_namespace(&raw.namespace) {
        return Err(Error::invalid(format!(
            "{:?} is not a namespace (a capital letter, then 1 to 15 letters or digits)",
            raw.namespace
        )));
    }
    let homepage = raw
        .homepage
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty());
    if let Some(home) = &homepage {
        if !home.starts_with("https://") || home.len() > 300 {
            return Err(Error::invalid("homepage must be an https:// address"));
        }
    }
    let license = raw
        .license
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty());
    if license.as_ref().is_some_and(|l| l.len() > 60) {
        return Err(Error::invalid("license must be at most 60 characters"));
    }
    let mut permissions = Vec::new();
    for name in &raw.permissions {
        let permission = PluginPermission::parse(name).ok_or_else(|| {
            Error::unsupported(format!(
                "the plugin asks for {name:?}, which this app does not know (it may be too old)"
            ))
        })?;
        if !permissions.contains(&permission) {
            permissions.push(permission);
        }
    }
    permissions.sort();
    let mut network = Vec::new();
    for address in &raw.network {
        let origin = network_origin(address).ok_or_else(|| {
            Error::invalid(format!(
                "{address:?} is not a network address a plugin may name (https://host or http://host:port, no path)"
            ))
        })?;
        if !network.contains(&origin) {
            network.push(origin);
        }
    }
    if network.len() > 20 {
        return Err(Error::invalid(
            "a plugin names at most 20 network addresses",
        ));
    }
    let asks = |p: PluginPermission| permissions.contains(&p);
    if !network.is_empty() && !asks(PluginPermission::Network) {
        return Err(Error::invalid(
            "the plugin names network addresses but does not ask for \"network\"",
        ));
    }
    if network.is_empty() && asks(PluginPermission::Network) {
        return Err(Error::invalid(
            "the plugin asks for \"network\" but names no address in \"network\"",
        ));
    }
    let helper = match raw.helper {
        Some(mut helper) => {
            helper.command = helper.command.trim().to_string();
            if helper.command.is_empty() || helper.command.len() > 200 {
                return Err(Error::invalid("helper.command must be 1 to 200 characters"));
            }
            if helper.args.len() > 40 || helper.args.iter().any(|a| a.len() > 400) {
                return Err(Error::invalid(
                    "helper.args: at most 40, each at most 400 characters",
                ));
            }
            Some(helper)
        }
        None => None,
    };
    if helper.is_some() != asks(PluginPermission::Helper) {
        return Err(Error::invalid(
            "a plugin with a helper program asks for \"helper\", and only such a plugin does",
        ));
    }
    if raw.keywords.len() > 24
        || raw.keywords.iter().any(|term| {
            term.trim().is_empty()
                || term.chars().count() > 64
                || term.chars().any(char::is_control)
        })
    {
        return Err(Error::invalid(
            "keywords: at most 24 nonempty search terms of up to 64 printable characters",
        ));
    }
    Ok(PluginManifest {
        id: raw.id,
        version: raw.version,
        sdk: raw.sdk,
        name: texts("name", raw.name, MAX_NAME)?,
        description: texts("description", raw.description, MAX_DESCRIPTION)?,
        author,
        homepage,
        license,
        keywords: raw.keywords,
        namespace: raw.namespace,
        permissions,
        network,
        panel: raw.panel,
        helper,
    })
}

pub(crate) fn icon(icon: Option<String>) -> Result<Option<String>> {
    let Some(icon) = icon.map(|i| i.trim().to_string()).filter(|i| !i.is_empty()) else {
        return Ok(None);
    };
    if icon.len() > MAX_ICON {
        return Err(Error::invalid("the icon is larger than 256 KB"));
    }
    let svg = icon.starts_with("<svg") || (icon.starts_with("<?xml") && icon.contains("<svg"));
    if !svg && !icon.starts_with("data:image/png;base64,") {
        return Err(Error::invalid(
            "the icon must be an SVG text or a data:image/png;base64 address",
        ));
    }
    Ok(Some(icon))
}

/// Read and check a plugin file.
pub(crate) fn read_package(bytes: &[u8]) -> Result<Package> {
    if bytes.len() as u64 > MAX_HELPER_PLUGIN_FILE {
        return Err(Error::invalid(
            "a plugin file is at most 256 MB (20 MB without a helper program)",
        ));
    }
    let file: PluginFile = serde_json::from_slice(bytes)
        .map_err(|e| Error::invalid(format!("this is not a Delta X plugin file: {e}")))?;
    if file.files.is_empty() && bytes.len() as u64 > MAX_PLUGIN_FILE {
        return Err(Error::invalid(
            "a plugin file without a helper program is at most 20 MB",
        ));
    }
    if file.format != PLUGIN_FILE_FORMAT {
        return Err(Error::unsupported(format!(
            "unknown plugin file format {:?} (this app reads {PLUGIN_FILE_FORMAT})",
            file.format
        )));
    }
    if file.page.trim().is_empty() {
        return Err(Error::invalid("the plugin has no page"));
    }
    let manifest = manifest(file.manifest)?;
    if manifest.helper.is_none() && !file.files.is_empty() {
        return Err(Error::invalid(
            "the plugin carries files but has no helper program",
        ));
    }
    if file.files.len() > 500 {
        return Err(Error::invalid("a plugin carries at most 500 files"));
    }
    use base64::Engine as _;
    let mut files = Vec::new();
    for (path, data) in file.files {
        if !plain_path(&path) {
            return Err(Error::invalid(format!(
                "{path:?} is not a file path a plugin may carry"
            )));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .map_err(|e| Error::invalid(format!("{path}: not base64 ({e})")))?;
        files.push((path.trim().to_string(), bytes));
    }
    if let Some(helper) = &manifest.helper {
        // A command with a path is one of its files; a bare name is looked up on the system.
        if helper.command.contains('/') && !files.iter().any(|(p, _)| *p == helper.command) {
            return Err(Error::invalid(format!(
                "the helper program {:?} is not among the plugin's files",
                helper.command
            )));
        }
    }
    Ok(Package {
        manifest,
        icon: icon(file.icon)?,
        page: file.page,
        sha256: hex(&Sha256::digest(bytes)),
        files,
    })
}

// ───────────────────────────── the store ─────────────────────────────

/// The plugins of this computer, in `<data dir>/plugins`.
pub(crate) struct PluginStore {
    dir: PathBuf,
    pub(crate) helper_data: PathBuf,
    /// Serialize changes with helper discovery so an old snapshot cannot restart a
    /// helper while its files are being replaced or removed.
    pub(crate) lock: parking_lot::Mutex<()>,
    /// What the store's list withdraws, as last read.
    withdrawn: parking_lot::RwLock<Vec<PluginWithdrawal>>,
}

fn withdrawn_error(id: &str, version: &str, w: &PluginWithdrawal) -> Error {
    Error::new(
        ErrorCode::PermissionDenied,
        format!(
            "the plugin store withdrew {id} {version}: {}",
            w.reason
                .get("en")
                .map(String::as_str)
                .unwrap_or("no reason given")
        ),
    )
}

const INFO_FILE: &str = "plugin.json";
const PAGE_FILE: &str = "index.html";
/// The helper program's files, in the plugin's folder.
pub(crate) const HELPER_DIR: &str = "helper";

/// Installing a plugin with a helper program from a file needs developer mode.
fn developer_mode_error(id: &str) -> Error {
    Error::new(
        ErrorCode::PermissionDenied,
        format!(
            "{id} brings a helper program, which has this computer's full rights: turn on developer mode (Plugins panel) to install it from a file"
        ),
    )
}

impl PluginStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("plugins"),
            helper_data: data_dir.join("plugin-data"),
            lock: parking_lot::Mutex::new(()),
            withdrawn: parking_lot::RwLock::new(Vec::new()),
        }
    }

    /// The folder of a plugin's helper program.
    pub fn helper_folder(&self, id: &str) -> Result<PathBuf> {
        Ok(self.folder(id)?.join(HELPER_DIR))
    }

    fn folder(&self, id: &str) -> Result<PathBuf> {
        if !valid_id(id) {
            return Err(Error::not_found(format!("plugin {id:?}")));
        }
        Ok(self.dir.join(id))
    }

    /// Every installed plugin, by name. A folder that cannot be read is left out.
    pub fn list(&self) -> Vec<PluginInfo> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut out: Vec<PluginInfo> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !valid_id(&name) {
                    return None;
                }
                match self.get(&name) {
                    Ok(info) => Some(info),
                    Err(e) => {
                        tracing::warn!("plugin {name} cannot be read: {e}");
                        None
                    }
                }
            })
            .collect();
        out.sort_by(|a, b| {
            let name = |p: &PluginInfo| p.manifest.name["en"].to_lowercase();
            name(a)
                .cmp(&name(b))
                .then_with(|| a.manifest.id.cmp(&b.manifest.id))
        });
        out
    }

    pub fn get(&self, id: &str) -> Result<PluginInfo> {
        let path = self.folder(id)?.join(INFO_FILE);
        let bytes = std::fs::read(&path).map_err(|_| Error::not_found(format!("plugin {id}")))?;
        let info: PluginInfo = serde_json::from_slice(&bytes)
            .map_err(|e| Error::internal(format!("plugin {id}: {e}")))?;
        if info.manifest.id != id {
            return Err(Error::internal(format!(
                "plugin {id}: the folder holds another id"
            )));
        }
        Ok(info)
    }

    fn read_file(path: &str) -> Result<Vec<u8>> {
        let size = std::fs::metadata(path)?.len();
        if size > MAX_HELPER_PLUGIN_FILE {
            return Err(Error::invalid(
                "a plugin file is at most 256 MB (20 MB without a helper program)",
            ));
        }
        Ok(std::fs::read(path)?)
    }

    /// The withdrawal that covers this version of this plugin, if any.
    fn withdrawal(&self, id: &str, version: &str) -> Option<PluginWithdrawal> {
        self.withdrawn
            .read()
            .iter()
            .find(|w| w.covers(id, version))
            .cloned()
    }

    pub fn inspect(&self, path: &str, developer_mode: bool) -> Result<PluginPreview> {
        self.preview(read_package(&Self::read_file(path)?)?, None, developer_mode)
    }

    /// What installing `package` would grant. `tier` is set for a plugin from the store.
    pub fn preview(
        &self,
        package: Package,
        tier: Option<PluginTier>,
        developer_mode: bool,
    ) -> Result<PluginPreview> {
        let m = &package.manifest;
        if let Some(w) = self.withdrawal(&m.id, &m.version) {
            return Err(withdrawn_error(&m.id, &m.version, &w));
        }
        let installed = self.get(&m.id).ok();
        let new_permissions = m
            .permissions
            .iter()
            .copied()
            .filter(|p| {
                installed
                    .as_ref()
                    .is_none_or(|i| !i.manifest.permissions.contains(p))
            })
            .collect();
        let new_network = m
            .network
            .iter()
            .filter(|a| {
                installed
                    .as_ref()
                    .is_none_or(|i| !i.manifest.network.contains(a))
            })
            .cloned()
            .collect();
        let needs_developer_mode = m.helper.is_some() && tier.is_none() && !developer_mode;
        Ok(PluginPreview {
            helper_size: package.helper_size(),
            new_network,
            needs_developer_mode,
            size: package.page.len() as u64,
            manifest: package.manifest,
            source: if tier.is_some() {
                PluginSource::Store
            } else {
                PluginSource::File
            },
            sha256: package.sha256,
            icon: package.icon,
            installed: installed.map(|i| i.manifest.version),
            new_permissions,
            tier,
        })
    }

    pub fn install(
        &self,
        path: &str,
        developer_mode: bool,
        before_remove: impl FnOnce(&str),
    ) -> Result<PluginInfo> {
        self.install_package(
            read_package(&Self::read_file(path)?)?,
            None,
            developer_mode,
            before_remove,
        )
    }

    /// Install `package`, replacing any installed version. `tier` is set for a plugin from
    /// the store.
    pub fn install_package(
        &self,
        package: Package,
        tier: Option<PluginTier>,
        developer_mode: bool,
        before_remove: impl FnOnce(&str),
    ) -> Result<PluginInfo> {
        let _guard = self.lock.lock();
        let id = package.manifest.id.clone();
        if package.manifest.helper.is_some() && tier.is_none() && !developer_mode {
            return Err(developer_mode_error(&id));
        }
        if let Some(w) = self.withdrawal(&id, &package.manifest.version) {
            return Err(withdrawn_error(&id, &package.manifest.version, &w));
        }
        let enabled = self.get(&id).map(|old| old.enabled).unwrap_or(true);
        let info = PluginInfo {
            helper_size: package.helper_size(),
            control: false,
            helper_run: None,
            size: package.page.len() as u64,
            manifest: package.manifest,
            enabled,
            installed_at: now_ms(),
            source: if tier.is_some() {
                PluginSource::Store
            } else {
                PluginSource::File
            },
            sha256: package.sha256,
            icon: package.icon,
            tier,
            withdrawn: None,
        };
        // Write the new version beside the old one, then swap the folders.
        let folder = self.folder(&id)?;
        let mut suffix = [0u8; 6];
        let _ = getrandom::fill(&mut suffix);
        let fresh = self.dir.join(format!(".{id}.{}", hex(&suffix)));
        std::fs::create_dir_all(&fresh)?;
        let written = (|| -> Result<()> {
            std::fs::write(fresh.join(PAGE_FILE), package.page.as_bytes())?;
            for (path, bytes) in &package.files {
                let to = fresh.join(HELPER_DIR).join(path);
                if let Some(parent) = to.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&to, bytes)?;
                #[cfg(unix)]
                if info
                    .manifest
                    .helper
                    .as_ref()
                    .is_some_and(|h| h.command == *path)
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755))?;
                }
            }
            std::fs::write(fresh.join(INFO_FILE), serde_json::to_vec_pretty(&info)?)?;
            if folder.exists() {
                // Stop the old helper only once the replacement is ready. Its command
                // can stay the same even when the program itself has changed.
                before_remove(&id);
                std::fs::remove_dir_all(&folder)?;
            }
            std::fs::rename(&fresh, &folder)?;
            Ok(())
        })();
        if let Err(e) = written {
            let _ = std::fs::remove_dir_all(&fresh);
            return Err(e);
        }
        Ok(info)
    }

    /// Take the store's list of withdrawn plugins: an installed plugin it covers is turned
    /// off and marked; one it no longer covers loses the mark (and stays off until the user
    /// turns it on). Returns whether any installed plugin changed.
    pub fn apply_withdrawals(&self, withdrawn: Vec<PluginWithdrawal>) -> bool {
        *self.withdrawn.write() = withdrawn;
        let _guard = self.lock.lock();
        let mut changed = false;
        for mut info in self.list() {
            let now = self.withdrawal(&info.manifest.id, &info.manifest.version);
            if now == info.withdrawn {
                continue;
            }
            if now.is_some() {
                tracing::warn!(
                    "the plugin store withdrew {} {}: turned off",
                    info.manifest.id,
                    info.manifest.version
                );
                info.enabled = false;
            }
            info.withdrawn = now;
            let saved = self.folder(&info.manifest.id).and_then(|folder| {
                files::write_bytes(&folder.join(INFO_FILE), &serde_json::to_vec_pretty(&info)?)
            });
            match saved {
                Ok(()) => changed = true,
                Err(e) => tracing::warn!("plugin {}: {e}", info.manifest.id),
            }
        }
        changed
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<PluginInfo> {
        let _guard = self.lock.lock();
        let mut info = self.get(id)?;
        if enabled {
            if let Some(w) = &info.withdrawn {
                return Err(withdrawn_error(id, &info.manifest.version, w));
            }
        }
        info.enabled = enabled;
        files::write_bytes(
            &self.folder(id)?.join(INFO_FILE),
            &serde_json::to_vec_pretty(&info)?,
        )?;
        Ok(info)
    }

    pub fn uninstall(&self, id: &str, before_remove: impl FnOnce(&str)) -> Result<()> {
        let _guard = self.lock.lock();
        self.get(id)?;
        before_remove(id);
        std::fs::remove_dir_all(self.folder(id)?)?;
        // Keep the lock until cleanup finishes so a reinstall cannot lose its data.
        let _ = std::fs::remove_dir_all(self.helper_data.join(id));
        Ok(())
    }

    /// The page of a plugin that is on.
    pub fn page(&self, id: &str) -> Result<String> {
        let info = self.get(id)?;
        if !info.enabled {
            return Err(Error::new(
                ErrorCode::PermissionDenied,
                format!("plugin {id} is turned off"),
            ));
        }
        Ok(std::fs::read_to_string(self.folder(id)?.join(PAGE_FILE))?)
    }
}

/// Esc is STOP in every page: while a plugin's page has the keyboard the app does not see the
/// key, so the page itself asks for the stop, whether its author thought of it or not. The
/// same text as `ESC_STOP` in `src/features/plugins/escStop.ts` (a test compares them).
const ESC_STOP: &str = r#"<script>addEventListener("keydown",(e)=>{if(e.key==="Escape")parent.postMessage({dx:"plugin/1",id:0,method:"app.stop"},"*")},true)</script>"#;

/// `page` with [`ESC_STOP`] before anything of its own, after the doctype.
fn with_esc_stop(page: &str) -> String {
    let start = page.len() - page.trim_start_matches('\u{feff}').trim_start().len();
    let doctype = page[start..]
        .get(..9)
        .filter(|head| head.eq_ignore_ascii_case("<!doctype"))
        .and_then(|_| page[start..].find('>'));
    let at = doctype.map_or(start, |end| start + end + 1);
    format!("{}{ESC_STOP}{}", &page[..at], &page[at..])
}

// ───────────────────────────── the calls ─────────────────────────────

#[derive(Deserialize)]
struct SavePoint {
    name: String,
    x: f64,
    y: f64,
    z: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveProgram {
    name: String,
    source: String,
    #[serde(default)]
    device: Option<String>,
}

#[derive(Deserialize)]
struct SetStorage {
    value: Value,
}

fn params<T: serde::de::DeserializeOwned>(method: &str, value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|e| Error::invalid(format!("{method}: {e}")))
}

/// A name a program may use as `#Name.X`: letters, digits and `_`, not starting with a digit.
fn plain_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Engine {
    /// Plugins installed on this computer, with what they do now (control, helper).
    pub fn plugin_list(&self) -> Vec<PluginInfo> {
        self.plugins
            .list()
            .into_iter()
            .map(|info| self.plugin_now(info))
            .collect()
    }

    /// Read a plugin file without installing it: what installing it would grant.
    pub fn plugin_inspect(&self, path: &str) -> Result<PluginPreview> {
        self.plugins.inspect(path, self.plugin_developer_mode())
    }

    /// Install a plugin file (or a newer or older file of one already installed), granting
    /// what it asks for. Only the person at the computer can.
    pub fn plugin_install(&self, path: &str, origin: CommandOrigin) -> Result<PluginInfo> {
        Self::ensure_at_the_computer(&origin, "install, run or change plugins")?;
        let info = self
            .plugins
            .install(path, self.plugin_developer_mode(), |id| {
                self.plugin_stop_helper(id)
            })
            .inspect_err(|_| self.plugin_file_error())?;
        self.plugin_changed(&info.manifest.id);
        Ok(self.plugin_now(info))
    }

    pub fn plugin_set_enabled(
        &self,
        id: &str,
        enabled: bool,
        origin: CommandOrigin,
    ) -> Result<PluginInfo> {
        Self::ensure_at_the_computer(&origin, "install, run or change plugins")?;
        let info = self.plugins.set_enabled(id, enabled)?;
        self.plugin_changed(id);
        Ok(self.plugin_now(info))
    }

    /// Remove a plugin. What it wrote (points, programs, its project files) stays.
    pub fn plugin_uninstall(&self, id: &str, origin: CommandOrigin) -> Result<()> {
        Self::ensure_at_the_computer(&origin, "install, run or change plugins")?;
        self.plugins
            .uninstall(id, |id| {
                self.plugin_revoke_control(id);
                self.plugin_stop_helper(id);
            })
            .inspect_err(|_| self.plugin_file_error())?;
        self.plugin_changed(id);
        Ok(())
    }

    /// The page of a plugin that is on, for the frame that shows it.
    pub fn plugin_page(&self, id: &str) -> Result<String> {
        Ok(with_esc_stop(&self.plugins.page(id)?))
    }

    /// A call from the page of plugin `id`. See the module documentation for the policy.
    ///
    /// | `method` | permission | `params` | answer |
    /// |---|---|---|---|
    /// | `project.info` | `project.read` | – | name, robots (reach, position, state, an arm's tools and work frames), taught points |
    /// | `points.save` | `points.write` | `{ name, x, y, z }` | – (the name starts with the namespace) |
    /// | `programs.save` | `programs.write` | `{ name, source, device? }` | the program |
    /// | `storage.get` | – | – | what it kept for this project, or `null` |
    /// | `storage.set` | – | `{ value }` | – |
    ///
    /// The calls of the data, control and helper steps are listed in `plugin_rights.rs`.
    pub async fn plugin_call(
        &self,
        id: &str,
        method: &str,
        params_value: Value,
        origin: CommandOrigin,
    ) -> Result<Value> {
        Self::ensure_at_the_computer(&origin, "install, run or change plugins")?;
        let plugin = self.plugins.get(id)?;
        if !plugin.enabled {
            return Err(Error::new(
                ErrorCode::PermissionDenied,
                format!("plugin {id} is turned off"),
            ));
        }
        let needs = |permission: PluginPermission| -> Result<()> {
            if plugin.manifest.permissions.contains(&permission) {
                Ok(())
            } else {
                Err(Error::new(
                    ErrorCode::PermissionDenied,
                    format!(
                        "plugin {id} was not given {:?}, which {method} needs",
                        permission.as_str()
                    ),
                ))
            }
        };
        let Some((_, permissions)) = crate::policy::PLUGIN_CALLS
            .iter()
            .find(|(m, _)| *m == method)
        else {
            return Err(Error::unsupported(format!(
                "{method:?} is not a plugin call"
            )));
        };
        for permission in *permissions {
            needs(*permission)?;
        }
        match method {
            "project.info" => Ok(self.plugin_project_view()),
            "points.save" => {
                let point: SavePoint = params(method, params_value)?;
                let namespace = &plugin.manifest.namespace;
                let ours = point.name.len() > namespace.len()
                    && point.name[..namespace.len()].eq_ignore_ascii_case(namespace);
                if !plain_name(&point.name) || point.name.len() > 40 || !ours {
                    return Err(Error::invalid(format!(
                        "{:?}: a plugin's point is named {namespace}… with letters, digits and _ (at most 40)",
                        point.name
                    )));
                }
                if ![point.x, point.y, point.z].iter().all(|v| v.is_finite()) {
                    return Err(Error::invalid("a point needs finite x, y and z"));
                }
                let value = VarValue::Point3(Point3::at(point.x, point.y, point.z));
                self.set_var(&point.name, value, true, CommandOrigin::Manual)?;
                Ok(Value::Null)
            }
            "programs.save" => {
                let save: SaveProgram = params(method, params_value)?;
                let meta = self.plugin_save_program(id, save)?;
                Ok(serde_json::to_value(meta)?)
            }
            "storage.get" => {
                let path = self.plugin_storage_path(id)?;
                Ok(match files::load::<Value>(&path) {
                    JsonFile::Ok(value) => value,
                    JsonFile::Missing | JsonFile::Corrupt(_) => Value::Null,
                })
            }
            "storage.set" => {
                let set: SetStorage = params(method, params_value)?;
                let bytes = serde_json::to_vec_pretty(&set.value)?;
                if bytes.len() > MAX_STORAGE {
                    return Err(Error::invalid("a plugin keeps at most 1 MB per project"));
                }
                files::write_bytes(&self.plugin_storage_path(id)?, &bytes)?;
                Ok(Value::Null)
            }
            _ => self.plugin_call_more(&plugin, method, params_value).await,
        }
    }

    fn plugin_storage_path(&self, id: &str) -> Result<PathBuf> {
        if !valid_id(id) {
            return Err(Error::not_found(format!("plugin {id:?}")));
        }
        Ok(Path::new(&self.project_info().path)
            .join("plugins")
            .join(format!("{id}.json")))
    }

    /// The widest reach of the project's robots (mm from their base), if any has one.
    pub(crate) fn plugin_project_reach(&self) -> Option<f64> {
        self.plugin_project_view()["robots"]
            .as_array()?
            .iter()
            .filter_map(|r| r["workspace"]["radius"].as_f64())
            .reduce(f64::max)
    }

    /// What `project.info` gives: no file paths, no links, no settings.
    fn plugin_project_view(&self) -> Value {
        let profiles = self.list_profiles();
        let robots: Vec<Value> = self
            .list_devices()
            .into_iter()
            .filter(|d| d.config.kind == DeviceKind::Robot)
            .map(|d| {
                let profile = profiles.iter().find(|p| p.id == d.config.profile);
                let workspace = match (
                    profile.and_then(|p| p.workspace.clone()),
                    d.config.options.workspace.clone(),
                ) {
                    (Some(p), Some(o)) => Some(Workspace {
                        radius: p.radius.min(o.radius),
                        z_min: p.z_min.max(o.z_min),
                        z_max: p.z_max.min(o.z_max),
                        ..p
                    }),
                    (p, o) => p.or(o),
                };
                let connected = d.connection == ConnectionState::Connected;
                let robot = d.state.robot.as_ref();
                json!({
                    "id": d.config.id,
                    "name": d.config.name,
                    "model": d.config.profile,
                    "modelName": profile.map(|p| p.name.clone()),
                    "connected": connected,
                    "simulated": matches!(d.config.link, LinkConfig::Simulated { .. }),
                    "homed": robot.is_some_and(|r| r.homed == HomeState::Homed),
                    "workspace": workspace.map(|w| json!({
                        "radius": w.radius, "zMin": w.z_min, "zMax": w.z_max,
                    })),
                    "position": robot
                        .filter(|_| connected)
                        .and_then(|r| r.position.as_ref())
                        .map(|p| json!({ "x": p.x, "y": p.y, "z": p.z })),
                    // A six-joint arm's named tools and work frames, and those in use: a
                    // plugin writes `useTool` / `useFrame` with these names and lays its work
                    // out in a frame.
                    "arm": profile.is_some_and(|p| p.joints.len() == 6),
                    "tools": d.config.options.tools,
                    "toolName": d.config.options.tool_name,
                    "frames": d.config.options.frames,
                    "frameName": d.config.options.frame_name,
                })
            })
            .collect();
        let points: Vec<Value> = self
            .list_vars(None)
            .into_iter()
            .filter_map(|v| match v.value {
                VarValue::Point3(p) => {
                    Some(json!({ "name": v.name, "x": p.x, "y": p.y, "z": p.z }))
                }
                _ => None,
            })
            .collect();
        json!({ "name": self.project_info().name, "robots": robots, "points": points })
    }

    fn plugin_save_program(&self, id: &str, save: SaveProgram) -> Result<ProgramMeta> {
        let name = save.name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            return Err(Error::invalid("a program name is 1 to 80 characters"));
        }
        if save.source.len() > MAX_PROGRAM {
            return Err(Error::invalid("a plugin's program is at most 8 MB"));
        }
        if let Some(device) = &save.device {
            self.get_device(device)?;
        }
        let source = format!("{}\n{}", program_mark(id), save.source);
        let existing = self
            .list_programs()
            .into_iter()
            .find(|p| p.name.trim().eq_ignore_ascii_case(name));
        let manual = CommandOrigin::Manual;
        let meta = match existing {
            Some(meta) => {
                let doc = self.get_program(&meta.id)?;
                if !made_by(&doc.source, id) {
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        format!(
                            "the program {name:?} was not made by this plugin (or its first line was changed); choose another name"
                        ),
                    ));
                }
                self.ensure_program_idle(&meta.id)?;
                self.save_program(&meta.id, &source, None, manual.clone())?
            }
            None => self.create_program(name, Some(source), manual.clone())?,
        };
        match save.device {
            Some(device) if meta.default_device.as_deref() != Some(device.as_str()) => {
                self.set_program_device(&meta.id, Some(device), manual)
            }
            _ => Ok(meta),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_stops_the_cell_on_esc() {
        for (page, before) in [
            ("<!doctype html>\n<p>é</p>", "<!doctype html>"),
            (
                "\u{feff}\n<!DOCTYPE HTML><p>a</p>",
                "\u{feff}\n<!DOCTYPE HTML>",
            ),
            ("<html><p>no doctype</p></html>", ""),
            ("é", ""),
            ("", ""),
        ] {
            let served = with_esc_stop(page);
            assert!(
                served.starts_with(&format!("{before}{ESC_STOP}")),
                "{served}"
            );
            assert_eq!(served.replace(ESC_STOP, ""), page);
        }
    }

    pub(crate) fn file(manifest: Value) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "format": PLUGIN_FILE_FORMAT,
            "manifest": manifest,
            "icon": "<svg xmlns='http://www.w3.org/2000/svg'/>",
            "page": "<!doctype html><title>t</title>",
        }))
        .unwrap()
    }

    fn manifest_json() -> Value {
        json!({
            "id": "com.example.draw",
            "version": "1.0.0",
            "sdk": 1,
            "name": { "en": "Draw", "vi": "Vẽ" },
            "description": { "en": "Draws." },
            "author": "Example",
            "namespace": "Draw",
            "permissions": ["programs.write", "project.read", "project.read"],
        })
    }

    #[test]
    fn ids_versions_and_namespaces() {
        for ok in ["com.deltaxrobot.art", "io.x-y.p2", "a.b"] {
            assert!(valid_id(ok), "{ok}");
        }
        for bad in [
            "art",
            "Com.x.y",
            "com..x",
            "com.x/../y",
            ".a.b",
            "a.-b",
            "a.b c",
            "",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
        for ok in ["1.0.0", "0.12.3", "1.0.0-beta.1", "2.0.0-rc1"] {
            assert!(valid_version(ok), "{ok}");
        }
        for bad in ["1.0", "1.0.0.0", "v1.0.0", "1.0.0-", "1.0.0-a..b", "1.x.0"] {
            assert!(!valid_version(bad), "{bad}");
        }
        assert!(valid_namespace("Art"));
        assert!(valid_namespace("Draw2"));
        for bad in ["art", "A", "Art_x", "Ärt", "ArtArtArtArtArtAr"] {
            assert!(!valid_namespace(bad), "{bad}");
        }
    }

    #[test]
    fn search_terms_are_optional_bounded_and_survive_loading() {
        let mut raw = manifest_json();
        assert!(read_package(&file(raw.clone()))
            .unwrap()
            .manifest
            .keywords
            .is_empty());
        raw["keywords"] = json!(["weld", "hàn"]);
        assert_eq!(
            read_package(&file(raw.clone())).unwrap().manifest.keywords,
            ["weld", "hàn"]
        );
        for invalid in [
            json!([" "]),
            json!(["a\nb"]),
            json!([1]),
            json!(["a".repeat(65)]),
            json!(vec!["a"; 25]),
        ] {
            raw["keywords"] = invalid;
            assert!(read_package(&file(raw.clone())).is_err());
        }
    }

    #[test]
    fn a_file_is_read_and_checked() {
        let package = read_package(&file(manifest_json())).unwrap();
        assert_eq!(package.manifest.id, "com.example.draw");
        assert_eq!(
            package.manifest.permissions,
            vec![
                PluginPermission::ProjectRead,
                PluginPermission::ProgramsWrite
            ],
            "sorted, once each"
        );
        assert_eq!(package.sha256.len(), 64);

        let mut newer = manifest_json();
        newer["sdk"] = json!(PLUGIN_SDK + 1);
        let e = read_package(&file(newer)).err().unwrap();
        assert!(
            e.is(ErrorCode::Unsupported) && e.message.contains("newer"),
            "{e}"
        );

        let mut unknown = manifest_json();
        unknown["permissions"] = json!(["devices.write"]);
        let e = read_package(&file(unknown)).err().unwrap();
        assert!(
            e.is(ErrorCode::Unsupported) && e.message.contains("devices.write"),
            "{e}"
        );

        let mut no_english = manifest_json();
        no_english["name"] = json!({ "vi": "Vẽ" });
        assert!(read_package(&file(no_english)).is_err());

        let mut bad_icon = serde_json::from_slice::<Value>(&file(manifest_json())).unwrap();
        bad_icon["icon"] = json!("javascript:alert(1)");
        assert!(read_package(&serde_json::to_vec(&bad_icon).unwrap()).is_err());

        let mut other = serde_json::from_slice::<Value>(&file(manifest_json())).unwrap();
        other["format"] = json!("zip");
        assert!(read_package(&serde_json::to_vec(&other).unwrap()).is_err());
        assert!(read_package(b"PK\x03\x04").is_err());
    }

    #[test]
    fn install_upgrade_turn_off_and_remove() {
        let data = tempfile::tempdir().unwrap();
        let store = PluginStore::new(data.path());
        let path = data.path().join("draw.dxplugin");
        std::fs::write(&path, file(manifest_json())).unwrap();
        let path = path.to_string_lossy().into_owned();

        let preview = store.inspect(&path, false).unwrap();
        assert_eq!(preview.installed, None);
        assert_eq!(preview.new_permissions.len(), 2);
        let info = store.install(&path, false, |_| {}).unwrap();
        assert!(info.enabled);
        assert_eq!(store.list().len(), 1);
        assert!(store.page("com.example.draw").unwrap().contains("<title>t"));

        store.set_enabled("com.example.draw", false).unwrap();
        assert!(store
            .page("com.example.draw")
            .unwrap_err()
            .is(ErrorCode::PermissionDenied));

        // A newer file that asks for one more permission: only that one is new, and the
        // plugin stays off.
        let mut newer = manifest_json();
        newer["version"] = json!("1.1.0");
        newer["permissions"] = json!(["project.read", "programs.write", "points.write"]);
        std::fs::write(&path, file(newer)).unwrap();
        let preview = store.inspect(&path, false).unwrap();
        assert_eq!(preview.installed.as_deref(), Some("1.0.0"));
        assert_eq!(preview.new_permissions, vec![PluginPermission::PointsWrite]);
        let info = store.install(&path, false, |_| {}).unwrap();
        assert_eq!(info.manifest.version, "1.1.0");
        assert!(!info.enabled);
        let leftovers = std::fs::read_dir(data.path().join("plugins"))
            .unwrap()
            .count();
        assert_eq!(leftovers, 1, "no temporary folder is left behind");

        store.uninstall("com.example.draw", |_| {}).unwrap();
        assert!(store.list().is_empty());
        assert!(store
            .get("com.example.draw")
            .unwrap_err()
            .is(ErrorCode::NotFound));
        assert!(store
            .get("../escape.x")
            .unwrap_err()
            .is(ErrorCode::NotFound));
    }

    #[test]
    fn the_mark_names_one_plugin() {
        let mark = program_mark("com.example.draw");
        assert!(made_by(&format!("{mark}\nG28"), "com.example.draw"));
        assert!(!made_by(&format!("{mark}\nG28"), "com.example.dr"));
        assert!(!made_by(&format!("{mark}\nG28"), "com.example"));
        assert!(!made_by("G28", "com.example.draw"));
        assert!(!made_by(&format!("\n{mark}"), "com.example.draw"));
    }
}
