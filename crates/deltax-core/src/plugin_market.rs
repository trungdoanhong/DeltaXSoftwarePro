//! The plugin store: a list of reviewed plugins kept on GitHub, signed with the store's key.
//!
//! - The store is a folder at [`STORE_URL`]: `index.json` (the list, [`PLUGIN_STORE_FORMAT`]),
//!   `index.json.sig` (its signature, as `npx tauri signer sign` writes it) and the plugin
//!   files the list names. `scripts/store.mjs` builds the list from the files.
//! - Nothing in the list is believed before its signature is checked against
//!   [`STORE_PUBLIC_KEY`]. A plugin file is believed only if its SHA-256 and size are the ones
//!   the list gives, so the files themselves need no signature.
//! - Every list has a number (`sequence`). The app keeps the last list it read and refuses
//!   one with a smaller number, so an old signed list cannot bring back a withdrawn plugin.
//! - The list is read when the user opens the store or asks again, and once a day when the
//!   app starts ([`Engine::plugin_store_check`]). Plugins are never updated by themselves:
//!   the user installs each new version.
//! - What the list withdraws is turned off on this computer, also while offline, from the
//!   last list read ([`crate::plugins::PluginStore::apply_withdrawals`]).

use crate::plugins::{self, hex, read_package, Package, RawManifest};
use crate::Engine;
use deltax_contract::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::Duration;

/// Where the store lives: `index.json`, `index.json.sig` and the plugin files.
pub const STORE_URL: &str =
    "https://raw.githubusercontent.com/trungdoanhong/DeltaXSoftwarePro/main/store/";

/// The store's public key, base64, as `npx tauri signer generate` writes it to the `.pub`
/// file (`~/.tauri/deltax-store.key.pub`, key id 80834227D935FAF1). Empty would mean the
/// store is not set up.
pub const STORE_PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDgwODM0MjI3RDkzNUZBRjEKUldUeCtqWFpKMEtEZ0hlbzBHZ3VnMnpyV1FNcGs5MW9nRTZHZnlGSmNzUHBqQURXQ1Z2UnFqc1cK";

const INDEX_FILE: &str = "index.json";
const SIGNATURE_FILE: &str = "index.json.sig";
const STATE_FILE: &str = "state.json";
const MAX_INDEX: u64 = 4 * 1024 * 1024;
const MAX_SIGNATURE: u64 = 8 * 1024;
const MAX_ENTRIES: usize = 2000;
/// How often the app reads the list by itself, at start.
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const TIMEOUT: Duration = Duration::from_secs(30);

/// Where a store is and the key its list is signed with.
#[derive(Clone, Debug)]
pub struct StoreAddress {
    /// The folder: `https://…/store/` or `file:///…/store/`.
    pub url: String,
    /// Base64, as in a `.pub` file of `npx tauri signer generate`.
    pub public_key: String,
}

impl StoreAddress {
    /// The store this build of the app uses.
    pub fn official() -> Self {
        Self {
            url: STORE_URL.into(),
            public_key: STORE_PUBLIC_KEY.into(),
        }
    }

    fn configured(&self) -> bool {
        !self.url.is_empty() && !self.public_key.trim().is_empty()
    }

    fn join(&self, file: &str) -> String {
        format!("{}/{file}", self.url.trim_end_matches('/'))
    }
}

// ───────────────────────────── the list ─────────────────────────────

#[derive(Deserialize)]
struct RawIndex {
    format: String,
    sequence: u64,
    updated: String,
    #[serde(default)]
    plugins: Vec<serde_json::Value>,
    #[serde(default)]
    withdrawn: Vec<PluginWithdrawal>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEntry {
    tier: PluginTier,
    file: String,
    sha256: String,
    size: u64,
    published: String,
    manifest: RawManifest,
    #[serde(default)]
    icon: Option<String>,
}

/// One plugin of a checked list.
#[derive(Clone, Debug)]
struct Entry {
    /// Its file, relative to the store's folder: `plugins/com.deltaxrobot.art-0.1.0.dxplugin`.
    file: String,
    plugin: StorePlugin,
}

/// A list whose signature was checked.
#[derive(Clone, Debug)]
pub(crate) struct Index {
    sequence: u64,
    updated: String,
    entries: Vec<Entry>,
    withdrawn: Vec<PluginWithdrawal>,
    /// The bytes it was read from.
    bytes: Vec<u8>,
}

/// Check `signature` (the `.sig` file) over `data` with `public_key` (the `.pub` file's
/// text), both base64 as the Tauri signer writes them.
fn verify(public_key: &str, data: &[u8], signature: &[u8]) -> Result<()> {
    use base64::Engine as _;
    let bad = |what: &str| {
        Error::new(
            ErrorCode::PermissionDenied,
            format!("the plugin store's list is not signed by the store ({what})"),
        )
    };
    let text = |b64: &[u8]| -> Option<String> {
        let raw = base64::engine::general_purpose::STANDARD
            .decode(b64.trim_ascii())
            .ok()?;
        String::from_utf8(raw).ok()
    };
    let key = text(public_key.as_bytes())
        .and_then(|k| minisign_verify::PublicKey::decode(&k).ok())
        .ok_or_else(|| Error::internal("the plugin store's key in this app cannot be read"))?;
    let signature = text(signature)
        .and_then(|s| minisign_verify::Signature::decode(&s).ok())
        .ok_or_else(|| bad("the signature cannot be read"))?;
    key.verify(data, &signature, true)
        .map_err(|_| bad("the signature does not match"))
}

/// `plugins/<name>.dxplugin`, where the name is lowercase letters, digits, dots and dashes.
fn valid_file(file: &str) -> bool {
    file.strip_prefix("plugins/")
        .and_then(|f| f.strip_suffix(".dxplugin"))
        .is_some_and(|name| {
            !name.is_empty()
                && name.len() <= 100
                && !name.starts_with('.')
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
        })
}

/// `2026-12-08`.
fn valid_date(date: &str) -> bool {
    let b = date.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

fn entry(value: serde_json::Value) -> Result<Entry> {
    let raw: RawEntry = serde_json::from_value(value).map_err(|e| Error::invalid(e.to_string()))?;
    if !valid_file(&raw.file) {
        return Err(Error::invalid(format!(
            "{:?} is not a plugin file name",
            raw.file
        )));
    }
    if raw.sha256.len() != 64
        || !raw
            .sha256
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    {
        return Err(Error::invalid("sha256 must be 64 lowercase hex digits"));
    }
    if raw.size == 0 || raw.size > plugins::MAX_HELPER_PLUGIN_FILE {
        return Err(Error::invalid("size must be 1 byte to 256 MB"));
    }
    if !valid_date(&raw.published) {
        return Err(Error::invalid("published must be a date like 2026-12-08"));
    }
    Ok(Entry {
        file: raw.file,
        plugin: StorePlugin {
            manifest: plugins::manifest(raw.manifest)?,
            tier: raw.tier,
            sha256: raw.sha256,
            size: raw.size,
            icon: plugins::icon(raw.icon)?,
            published: raw.published,
            installed: None,
            update: false,
        },
    })
}

/// Read a list: its signature first, then its contents. A plugin this app cannot use (it
/// needs newer calls, or the entry is wrong) is left out; a wrong withdrawal fails the list.
pub(crate) fn read_index(public_key: &str, bytes: &[u8], signature: &[u8]) -> Result<Index> {
    verify(public_key, bytes, signature)?;
    let raw: RawIndex = serde_json::from_slice(bytes)
        .map_err(|e| Error::invalid(format!("the plugin store's list cannot be read: {e}")))?;
    if raw.format != PLUGIN_STORE_FORMAT {
        return Err(Error::unsupported(format!(
            "the plugin store's list is {:?}; this app reads {PLUGIN_STORE_FORMAT} (it may need an update)",
            raw.format
        )));
    }
    if !valid_date(&raw.updated) {
        return Err(Error::invalid("the plugin store's list has no valid date"));
    }
    if raw.plugins.len() > MAX_ENTRIES || raw.withdrawn.len() > MAX_ENTRIES {
        return Err(Error::invalid("the plugin store's list is too long"));
    }
    let mut entries: Vec<Entry> = Vec::new();
    for value in raw.plugins {
        match entry(value) {
            Ok(e)
                if entries
                    .iter()
                    .any(|o| o.plugin.manifest.id == e.plugin.manifest.id) =>
            {
                return Err(Error::invalid(format!(
                    "the plugin store lists {} twice",
                    e.plugin.manifest.id
                )));
            }
            Ok(e) => entries.push(e),
            Err(e) => tracing::warn!("plugin store: an entry is left out: {e}"),
        }
    }
    for w in &raw.withdrawn {
        if !plugins::valid_id(&w.id) || !w.reason.contains_key("en") {
            return Err(Error::invalid(format!(
                "the plugin store's withdrawal of {:?} needs a plugin id and an English reason",
                w.id
            )));
        }
    }
    Ok(Index {
        sequence: raw.sequence,
        updated: raw.updated,
        entries,
        withdrawn: raw.withdrawn,
        bytes: bytes.to_vec(),
    })
}

/// Whether `a` is a later version than `b` (`1.2.0-beta.1` comes before `1.2.0`).
pub(crate) fn newer(a: &str, b: &str) -> bool {
    fn parts(v: &str) -> (Vec<u64>, Option<&str>) {
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (v, None),
        };
        (
            core.split('.').map(|n| n.parse().unwrap_or(0)).collect(),
            pre,
        )
    }
    let (ca, pa) = parts(a);
    let (cb, pb) = parts(b);
    match ca.cmp(&cb) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (pa, pb) {
            (None, Some(_)) => true,
            (Some(_), None) | (None, None) => false,
            (Some(x), Some(y)) => {
                let key = |s: &str| {
                    s.split('.')
                        .map(|p| p.parse::<u64>().map_err(|_| p.to_string()))
                        .collect::<Vec<_>>()
                };
                // Numbers before words, numbers by value, words by letters.
                let order = |p: &std::result::Result<u64, String>,
                             q: &std::result::Result<u64, String>| {
                    match (p, q) {
                        (Ok(m), Ok(n)) => m.cmp(n),
                        (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                        (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                        (Err(m), Err(n)) => m.cmp(n),
                    }
                };
                let (kx, ky) = (key(x), key(y));
                for (p, q) in kx.iter().zip(ky.iter()) {
                    match order(p, q) {
                        std::cmp::Ordering::Equal => continue,
                        other => return other.is_gt(),
                    }
                }
                kx.len() > ky.len()
            }
        },
    }
}

// ───────────────────────────── reading the store ─────────────────────────────

fn network(url: &str, e: impl std::fmt::Display) -> Error {
    Error::new(
        ErrorCode::Io,
        format!("could not reach the plugin store ({url}): {e}"),
    )
}

/// reqwest panics when it is built with rustls but no crypto provider is installed (the
/// updater turns that on for the whole workspace). Install ring's if none is set.
pub(crate) fn ensure_tls_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

/// The bytes at `url` (`https://` or `file://`), at most `max`.
async fn get(url: &str, max: u64) -> Result<Vec<u8>> {
    let too_big = || Error::invalid(format!("{url} is larger than the store allows"));
    if let Some(path) = url.strip_prefix("file://") {
        let size = tokio::fs::metadata(path)
            .await
            .map_err(|e| network(url, e))?
            .len();
        if size > max {
            return Err(too_big());
        }
        return tokio::fs::read(path).await.map_err(|e| network(url, e));
    }
    if !url.starts_with("https://") {
        return Err(Error::invalid(format!(
            "the plugin store must be an https:// address, not {url}"
        )));
    }
    ensure_tls_provider();
    let client = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .user_agent(concat!("DeltaXSoftwarePro/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| network(url, e))?;
    let mut response = client.get(url).send().await.map_err(|e| network(url, e))?;
    if !response.status().is_success() {
        return Err(network(url, response.status()));
    }
    if response.content_length().is_some_and(|n| n > max) {
        return Err(too_big());
    }
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| network(url, e))? {
        out.extend_from_slice(&chunk);
        if out.len() as u64 > max {
            return Err(too_big());
        }
    }
    Ok(out)
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SavedState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checked_at: Option<u64>,
}

#[derive(Default)]
struct MarketState {
    index: Option<Index>,
    checked_at: Option<u64>,
    error: Option<String>,
}

/// The store as this computer knows it: the last list read, kept in `<data dir>/store`.
pub(crate) struct Market {
    dir: PathBuf,
    address: parking_lot::RwLock<StoreAddress>,
    state: parking_lot::Mutex<MarketState>,
    /// One reading of the store at a time.
    reading: tokio::sync::Mutex<()>,
}

impl Market {
    pub fn new(data_dir: &std::path::Path, address: StoreAddress) -> Self {
        let market = Self {
            dir: data_dir.join("store"),
            address: parking_lot::RwLock::new(address),
            state: parking_lot::Mutex::new(MarketState::default()),
            reading: tokio::sync::Mutex::new(()),
        };
        market.load();
        market
    }

    /// Take the list kept on this computer, if it is still signed by the store's key.
    fn load(&self) {
        let address = self.address.read().clone();
        let mut state = MarketState::default();
        if address.configured() {
            let index = std::fs::read(self.dir.join(INDEX_FILE));
            let signature = std::fs::read(self.dir.join(SIGNATURE_FILE));
            if let (Ok(index), Ok(signature)) = (index, signature) {
                match read_index(&address.public_key, &index, &signature) {
                    Ok(i) => state.index = Some(i),
                    Err(e) => tracing::warn!("the plugin store's saved list is not used: {e}"),
                }
            }
            if state.index.is_some() {
                state.checked_at = std::fs::read(self.dir.join(STATE_FILE))
                    .ok()
                    .and_then(|b| serde_json::from_slice::<SavedState>(&b).ok())
                    .and_then(|s| s.checked_at);
            }
        }
        *self.state.lock() = state;
    }

    pub fn set_address(&self, address: StoreAddress) {
        *self.address.write() = address;
        self.load();
    }

    /// What the last list read withdraws.
    pub fn withdrawn(&self) -> Vec<PluginWithdrawal> {
        self.state
            .lock()
            .index
            .as_ref()
            .map(|i| i.withdrawn.clone())
            .unwrap_or_default()
    }

    fn due(&self) -> bool {
        let state = self.state.lock();
        state
            .checked_at
            .is_none_or(|at| now_ms().saturating_sub(at) >= DAY_MS)
    }

    /// Read the list from the store. On success it replaces the one kept; on failure the
    /// kept one stays and the failure is remembered for the view.
    pub async fn refresh(&self) -> Result<()> {
        let _reading = self.reading.lock().await;
        let address = self.address.read().clone();
        if !address.configured() {
            return Err(Error::unsupported(
                "the plugin store is not set up in this build of the app",
            ));
        }
        let read = async {
            let signature = get(&address.join(SIGNATURE_FILE), MAX_SIGNATURE).await?;
            let bytes = get(&address.join(INDEX_FILE), MAX_INDEX).await?;
            let index = read_index(&address.public_key, &bytes, &signature)?;
            if let Some(kept) = &self.state.lock().index {
                if index.sequence < kept.sequence {
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        format!(
                            "the plugin store sent an older list (number {}) than the one this computer has (number {}); it is not used",
                            index.sequence, kept.sequence
                        ),
                    ));
                }
                if index.sequence == kept.sequence && index.bytes != kept.bytes {
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        format!(
                            "the plugin store sent another list with the same number ({}); it is not used",
                            index.sequence
                        ),
                    ));
                }
            }
            files::write_bytes(&self.dir.join(INDEX_FILE), &bytes)?;
            files::write_bytes(&self.dir.join(SIGNATURE_FILE), &signature)?;
            Ok(index)
        };
        match read.await {
            Ok(index) => {
                let at = now_ms();
                let _ = files::write_bytes(
                    &self.dir.join(STATE_FILE),
                    &serde_json::to_vec(&SavedState {
                        checked_at: Some(at),
                    })?,
                );
                let mut state = self.state.lock();
                state.index = Some(index);
                state.checked_at = Some(at);
                state.error = None;
                Ok(())
            }
            Err(e) => {
                tracing::warn!("plugin store: {e}");
                self.state.lock().error = Some(e.message.clone());
                Err(e)
            }
        }
    }

    fn view(&self, installed: &[PluginInfo]) -> PluginStoreView {
        let address = self.address.read().clone();
        let state = self.state.lock();
        let Some(index) = &state.index else {
            return PluginStoreView {
                configured: address.configured(),
                error: state.error.clone(),
                ..Default::default()
            };
        };
        let plugins = index
            .entries
            .iter()
            .map(|e| {
                let mut p = e.plugin.clone();
                let mine = installed.iter().find(|i| i.manifest.id == p.manifest.id);
                p.installed = mine.map(|i| i.manifest.version.clone());
                p.update = p
                    .installed
                    .as_deref()
                    .is_some_and(|v| newer(&p.manifest.version, v));
                p
            })
            .collect();
        PluginStoreView {
            configured: address.configured(),
            sequence: index.sequence,
            updated: Some(index.updated.clone()),
            checked_at: state.checked_at,
            plugins,
            withdrawn: index.withdrawn.clone(),
            error: state.error.clone(),
        }
    }

    fn entry(&self, id: &str) -> Result<Entry> {
        self.state
            .lock()
            .index
            .as_ref()
            .and_then(|i| i.entries.iter().find(|e| e.plugin.manifest.id == id))
            .cloned()
            .ok_or_else(|| Error::not_found(format!("plugin {id} in the plugin store")))
    }

    /// The file of a plugin of the store, checked against the list. Kept in
    /// `<data dir>/store/files` until it is installed.
    async fn download(&self, id: &str) -> Result<(Package, PluginTier)> {
        let entry = self.entry(id)?;
        let p = &entry.plugin;
        let cached = self
            .dir
            .join("files")
            .join(format!("{}.dxplugin", p.sha256));
        let matches =
            |bytes: &[u8]| bytes.len() as u64 == p.size && hex(&Sha256::digest(bytes)) == p.sha256;
        let bytes = match std::fs::read(&cached) {
            Ok(bytes) if matches(&bytes) => bytes,
            _ => {
                let url = self.address.read().join(&entry.file);
                let bytes = get(&url, p.size).await?;
                if !matches(&bytes) {
                    return Err(Error::new(
                        ErrorCode::PermissionDenied,
                        format!(
                            "the file of {id} from the plugin store is not the one its list names; it is not installed"
                        ),
                    ));
                }
                files::write_bytes(&cached, &bytes)?;
                bytes
            }
        };
        let package = read_package(&bytes)?;
        let m = &package.manifest;
        if m.id != p.manifest.id
            || m.version != p.manifest.version
            || m.permissions != p.manifest.permissions
        {
            return Err(Error::new(
                ErrorCode::PermissionDenied,
                format!("the file of {id} says something else than the plugin store's list; it is not installed"),
            ));
        }
        Ok((package, p.tier))
    }

    fn forget_file(&self, sha256: &str) {
        let _ = std::fs::remove_file(self.dir.join("files").join(format!("{sha256}.dxplugin")));
    }
}

// ───────────────────────────── the engine ─────────────────────────────

impl Engine {
    /// Use another store: for tests, and for a debug build pointed at a local folder.
    pub fn set_plugin_store(&self, address: StoreAddress) {
        self.market.set_address(address);
        self.apply_withdrawals();
    }

    fn apply_withdrawals(&self) {
        if self.plugins.apply_withdrawals(self.market.withdrawn()) {
            self.plugin_helpers_sync();
            self.bus.emit(CoreEvent::Plugins {});
        }
    }

    /// What the store offers. With `refresh`, read its list first; a failure to read is
    /// reported in the view (`error`), with the list read before.
    pub async fn plugin_store(&self, refresh: bool) -> Result<PluginStoreView> {
        if refresh && self.market.refresh().await.is_ok() {
            self.apply_withdrawals();
        }
        Ok(self.market.view(&self.plugins.list()))
    }

    /// Read the store's list if it was not read in the last day. The app calls it when it
    /// starts, so a withdrawn plugin is turned off without the user opening the store.
    pub async fn plugin_store_check(&self) {
        if self.market.due() && self.market.refresh().await.is_ok() {
            self.apply_withdrawals();
        }
    }

    /// Fetch the file of a plugin of the store, check it against the list and say what
    /// installing it would grant.
    pub async fn plugin_store_inspect(&self, id: &str) -> Result<PluginPreview> {
        let (package, tier) = self.market.download(id).await?;
        self.plugins.preview(package, Some(tier), false)
    }

    /// Install (or update) a plugin from the store. Only the person at the computer can.
    pub async fn plugin_store_install(
        &self,
        id: &str,
        origin: CommandOrigin,
    ) -> Result<PluginInfo> {
        Self::ensure_at_the_computer(&origin, "install, run or change plugins")?;
        let (package, tier) = self.market.download(id).await?;
        let sha256 = package.sha256.clone();
        let info = self
            .plugins
            .install_package(package, Some(tier), false, |id| self.plugin_stop_helper(id))
            .inspect_err(|_| self.plugin_file_error())?;
        self.market.forget_file(&sha256);
        self.plugin_changed(&info.manifest.id);
        Ok(self.plugin_now(info))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_in_order() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("1.0.0", "1.0.0-beta.2"));
        assert!(newer("1.0.0-beta.10", "1.0.0-beta.9"));
        assert!(newer("1.0.0-rc.1", "1.0.0-beta.9"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("0.9.0", "1.0.0"));
        assert!(!newer("1.0.0-beta.1", "1.0.0"));
    }

    /// `store/` of this repository is what the app reads: its list names its own files, and
    /// once the store has a key, the list is signed with it.
    #[test]
    fn the_app_store_lists_its_own_files() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../store");
        let bytes = std::fs::read(dir.join(INDEX_FILE)).unwrap();
        let raw: RawIndex = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(raw.format, PLUGIN_STORE_FORMAT);
        assert!(!raw.plugins.is_empty());
        for value in raw.plugins {
            let e = entry(value).unwrap();
            let file = std::fs::read(dir.join(&e.file)).unwrap();
            assert_eq!(file.len() as u64, e.plugin.size, "{}", e.file);
            assert_eq!(hex(&Sha256::digest(&file)), e.plugin.sha256, "{}", e.file);
            assert_eq!(read_package(&file).unwrap().manifest, e.plugin.manifest);
        }
        if !STORE_PUBLIC_KEY.is_empty() {
            let signature = std::fs::read(dir.join(SIGNATURE_FILE))
                .expect("store/index.json.sig: sign the list with the store's key");
            read_index(STORE_PUBLIC_KEY, &bytes, &signature).unwrap();
        }
    }

    /// The store as published on GitHub, over HTTPS: run after pushing `store/` with
    /// `cargo test -p deltax-core --lib published -- --ignored`.
    #[tokio::test]
    #[ignore = "reads the published store over the network"]
    async fn the_published_store_reads() {
        let index = get(&format!("{STORE_URL}{INDEX_FILE}"), MAX_INDEX)
            .await
            .unwrap();
        let signature = get(&format!("{STORE_URL}{SIGNATURE_FILE}"), MAX_SIGNATURE)
            .await
            .unwrap();
        let list = read_index(STORE_PUBLIC_KEY, &index, &signature).unwrap();
        assert!(!list.entries.is_empty());
    }

    #[test]
    fn file_names_and_dates() {
        assert!(valid_file("plugins/com.deltaxrobot.art-0.1.0.dxplugin"));
        assert!(!valid_file("plugins/../x.dxplugin"));
        assert!(!valid_file("plugins/a/b.dxplugin"));
        assert!(!valid_file("https://evil.example/x.dxplugin"));
        assert!(!valid_file("plugins/.dxplugin"));
        assert!(valid_date("2026-12-08"));
        assert!(!valid_date("2026-12-8"));
    }
}
