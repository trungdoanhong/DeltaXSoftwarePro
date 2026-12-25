//! Plugins: what a plugin file declares, what is installed on this computer, and what a
//! plugin may ask for.
//!
//! A plugin is one `.dxplugin` file: a JSON object with the [`PluginManifest`], an optional
//! icon, one self-contained web page and, for a plugin with a helper program, that program's
//! files. The app shows the page in a sealed frame (no network of its own, no access to the
//! app) that talks to the app only through a list of calls, each behind a
//! [`PluginPermission`] the user saw before installing it and the core checks on every call.
//!
//! Three steps of trust:
//! - **Data** (`camera.read`, `journal.read`, `devices.read`, `variables.*`, `files*`,
//!   `network`, `phone`): the plugin reads and keeps data; it moves nothing.
//! - **Control** (`devices.control`): the plugin is a door of its own, like AI control. It
//!   moves devices only while the person at the computer turned on its switch, which is off
//!   again whenever the app starts, and only through the engine's commands and their checks.
//! - **Helper** (`helper`): a program outside the sealed frame, with the computer's full
//!   rights. From a file only in developer mode; the store lists one only after a review.
//!
//! The plugin store is a list of reviewed plugins kept on GitHub and signed with the store's
//! key ([`PLUGIN_STORE_FORMAT`]). The app reads it when asked, installs from it, and turns
//! off any installed plugin the list withdraws.
//!
//! Mirrored 1:1 in `src/api/types.ts` (camelCase).
//!
//! OWNER: lead (contract).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Version of the calls a plugin page may make. A plugin written for a newer one is refused
/// with "update the app"; the app keeps answering older ones. 4: a program the plugin writes
/// is checked with the tick next to Run, no longer by a line in its text.
pub const PLUGIN_SDK: u32 = 4;
/// `format` of a `.dxplugin` file.
pub const PLUGIN_FILE_FORMAT: &str = "dxplugin/1";
/// Extension of a plugin file, without the dot.
pub const PLUGIN_FILE_EXTENSION: &str = "dxplugin";
/// `format` of the store's list (`index.json`).
pub const PLUGIN_STORE_FORMAT: &str = "dxstore/1";

/// What a plugin may do besides drawing its own page. Each is shown before installing.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PluginPermission {
    /// See the project: its name, the robots with their reach, position and state, the
    /// taught points.
    #[serde(rename = "project.read")]
    ProjectRead,
    /// Save taught points whose names start with the plugin's namespace.
    #[serde(rename = "points.write")]
    PointsWrite,
    /// Create programs, and replace the programs it made itself.
    #[serde(rename = "programs.write")]
    ProgramsWrite,
    /// Try a program on the robots' simulated twins (a dry run: collisions, reach, the cycle
    /// time): a text, or a program it made itself. Nothing moves.
    #[serde(rename = "programs.try")]
    ProgramsTry,
    /// Show a path it planned, or one of its dry runs, on the robot in the 3D view of the
    /// Workspace panel. Nothing moves.
    #[serde(rename = "view.draw")]
    ViewDraw,
    /// See the pictures of the Vision jobs (the search area as the job sees it) and the
    /// pictures of failed parts the production journal keeps. Never changes a camera.
    #[serde(rename = "camera.read")]
    CameraRead,
    /// Read the production journal: runs, faults, parts.
    #[serde(rename = "journal.read")]
    JournalRead,
    /// Read the devices: their state, position and inputs, and the log of what was sent
    /// and received.
    #[serde(rename = "devices.read")]
    DevicesRead,
    /// Read the project's variables.
    #[serde(rename = "variables.read")]
    VariablesRead,
    /// Change the project's variables (not the taught points of other plugins).
    #[serde(rename = "variables.write")]
    VariablesWrite,
    /// Keep files in a folder of its own in the project, of any size.
    #[serde(rename = "files")]
    Files,
    /// Open a file, or save one, where the user picks in the system's dialog.
    #[serde(rename = "files.pick")]
    FilesPick,
    /// Reach the network, only at the addresses its manifest names
    /// ([`PluginManifest::network`]).
    #[serde(rename = "network")]
    Network,
    /// Link a phone (a QR code on the local network) and see where it is and which of its
    /// buttons are held. With `devices.control` too, let the phone move a robot's tool (the
    /// app's drive, with its rules) while its switch is on. Since SDK 3.
    #[serde(rename = "phone")]
    Phone,
    /// Move devices: home, jog, move, outputs, belts, run and stop programs. Only while its
    /// switch is on, the cell is in Manual, and through the engine's checks.
    #[serde(rename = "devices.control")]
    DevicesControl,
    /// Run a program of its own outside the sealed frame ([`PluginManifest::helper`]): it has
    /// the computer's full rights.
    #[serde(rename = "helper")]
    Helper,
}

impl PluginPermission {
    pub const ALL: [PluginPermission; 16] = [
        PluginPermission::ProjectRead,
        PluginPermission::PointsWrite,
        PluginPermission::ProgramsWrite,
        PluginPermission::ProgramsTry,
        PluginPermission::ViewDraw,
        PluginPermission::CameraRead,
        PluginPermission::JournalRead,
        PluginPermission::DevicesRead,
        PluginPermission::VariablesRead,
        PluginPermission::VariablesWrite,
        PluginPermission::Files,
        PluginPermission::FilesPick,
        PluginPermission::Network,
        PluginPermission::Phone,
        PluginPermission::DevicesControl,
        PluginPermission::Helper,
    ];

    /// The name used in plugin files and calls: `project.read`.
    pub fn as_str(self) -> &'static str {
        match self {
            PluginPermission::ProjectRead => "project.read",
            PluginPermission::PointsWrite => "points.write",
            PluginPermission::ProgramsWrite => "programs.write",
            PluginPermission::ProgramsTry => "programs.try",
            PluginPermission::ViewDraw => "view.draw",
            PluginPermission::CameraRead => "camera.read",
            PluginPermission::JournalRead => "journal.read",
            PluginPermission::DevicesRead => "devices.read",
            PluginPermission::VariablesRead => "variables.read",
            PluginPermission::VariablesWrite => "variables.write",
            PluginPermission::Files => "files",
            PluginPermission::FilesPick => "files.pick",
            PluginPermission::Network => "network",
            PluginPermission::Phone => "phone",
            PluginPermission::DevicesControl => "devices.control",
            PluginPermission::Helper => "helper",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == name)
    }

    /// Which step of trust it belongs to.
    pub fn level(self) -> PluginLevel {
        match self {
            PluginPermission::DevicesControl => PluginLevel::Control,
            PluginPermission::Helper => PluginLevel::Helper,
            _ => PluginLevel::Data,
        }
    }
}

/// The steps of trust of a plugin's permissions.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum PluginLevel {
    /// Reads and keeps data; moves nothing.
    Data,
    /// Moves devices while its switch is on.
    Control,
    /// Runs a program with the computer's full rights.
    Helper,
}

/// Where a plugin's page goes when it is a panel of the workbench.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PluginPanelPlace {
    #[default]
    Center,
    Right,
    Bottom,
}

/// The plugin's page is offered under "+ Add panel" with the app's own panels.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PluginPanel {
    #[serde(default)]
    pub place: PluginPanelPlace,
}

/// A program the app starts for a plugin, outside the sealed frame.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginHelper {
    /// A program name looked up on the system (`python3`), or a path in the plugin's files
    /// (`bin/driver`).
    pub command: String,
    /// `{port}` and `{host}` are replaced by where the app expects it to answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// It answers the Delta X Detector API: Vision jobs may use it to find their parts.
    #[serde(default)]
    pub finder: bool,
}

/// What a plugin says about itself.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    /// Reverse domain name, lowercase: `com.deltaxrobot.art`.
    pub id: String,
    /// `1.2.0`, `1.0.0-beta.1`.
    pub version: String,
    /// The calls it was written for ([`PLUGIN_SDK`]).
    pub sdk: u32,
    /// Name by language code; `en` is always there.
    pub name: BTreeMap<String, String>,
    /// One or two sentences, by language code; `en` is always there.
    pub description: BTreeMap<String, String>,
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Optional search terms in any supported language. Never grant capabilities.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// How the names of the taught points it saves begin: `Art` for `ArtPaperA`.
    pub namespace: String,
    pub permissions: Vec<PluginPermission>,
    /// The addresses it may reach with `network`: `https://host`, `http://host:port`. Nothing
    /// else, and only these: the list is shown before installing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub network: Vec<String>,
    /// Its page is also a panel of the workbench.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<PluginPanel>,
    /// A program the app starts while the plugin is on (needs `helper`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper: Option<PluginHelper>,
}

impl PluginManifest {
    /// The highest step of trust it asks for.
    pub fn level(&self) -> PluginLevel {
        self.permissions
            .iter()
            .map(|p| p.level())
            .max()
            .unwrap_or(PluginLevel::Data)
    }
}

/// Where an installed plugin came from.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PluginSource {
    /// A file the user chose: nobody reviewed it.
    #[default]
    File,
    /// The plugin store: reviewed, and checked against the store's signed list.
    Store,
}

/// How a plugin of the store was reviewed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PluginTier {
    /// Made by Delta X.
    Official,
    /// Made by someone else and reviewed by Delta X.
    Reviewed,
}

/// A plugin the store's list withdraws: the app turns it off and it cannot be turned on.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginWithdrawal {
    pub id: String,
    /// The versions withdrawn; none means every version.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<String>,
    /// Why, by language code; `en` is always there.
    pub reason: BTreeMap<String, String>,
}

impl PluginWithdrawal {
    /// Whether this withdraws `version` of plugin `id`.
    pub fn covers(&self, id: &str, version: &str) -> bool {
        self.id == id && (self.versions.is_empty() || self.versions.iter().any(|v| v == version))
    }
}

/// A plugin installed on this computer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub manifest: PluginManifest,
    /// A turned-off plugin keeps its files but its page does not open.
    pub enabled: bool,
    /// Milliseconds since the Unix epoch.
    pub installed_at: u64,
    pub source: PluginSource,
    /// SHA-256 of the file it was installed from, hex.
    pub sha256: String,
    /// Bytes of its page.
    pub size: u64,
    /// An SVG text or a `data:image/png;base64,…` URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// For a plugin from the store: how it was reviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<PluginTier>,
    /// Withdrawn by the store: turned off, and it stays off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawn: Option<PluginWithdrawal>,
    /// Bytes of its helper program's files.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub helper_size: u64,
    /// Now: the person at the computer let it control the cell (`devices.control`). Never
    /// kept: off whenever the app starts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub control: bool,
    /// Now: its helper program, as the app runs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper_run: Option<crate::vision::DetectorRun>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// A plugin file read before it is installed: what the user is asked to agree to.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginPreview {
    pub manifest: PluginManifest,
    pub source: PluginSource,
    pub sha256: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The version installed now, if this plugin is installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
    /// Permissions this file asks for that the installed version did not have (all of them
    /// for a new plugin).
    pub new_permissions: Vec<PluginPermission>,
    /// Network addresses this file names that the installed version did not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub new_network: Vec<String>,
    /// For a plugin from the store: how it was reviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<PluginTier>,
    /// Bytes of its helper program's files.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub helper_size: u64,
    /// It has a helper program and comes from a file while developer mode is off: it cannot
    /// be installed until developer mode is on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_developer_mode: bool,
}

/// A plugin offered by the store.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StorePlugin {
    pub manifest: PluginManifest,
    pub tier: PluginTier,
    /// SHA-256 of its file, hex: the file is refused unless it matches.
    pub sha256: String,
    /// Bytes of its file.
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// When this version entered the store: `2026-12-08`.
    pub published: String,
    /// The version installed on this computer, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
    /// The store has a newer version than the one installed.
    pub update: bool,
}

/// What the store offers, as this computer last read it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PluginStoreView {
    /// This build of the app knows the store's address and key.
    pub configured: bool,
    /// The list's number: each new list has a larger one, and an older list is refused.
    pub sequence: u64,
    /// When the list was last changed: `2026-12-08`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    /// When this computer last read it, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<u64>,
    pub plugins: Vec<StorePlugin>,
    pub withdrawn: Vec<PluginWithdrawal>,
    /// Why the last attempt to read the list failed (the list shown is the one read before).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_are_named_as_in_plugin_files() {
        for p in PluginPermission::ALL {
            let json = serde_json::to_string(&p).unwrap();
            assert_eq!(json, format!("\"{}\"", p.as_str()));
            assert_eq!(PluginPermission::parse(p.as_str()), Some(p));
        }
        assert_eq!(PluginPermission::parse("devices.write"), None);
        assert_eq!(
            PluginPermission::DevicesControl.level(),
            PluginLevel::Control
        );
        assert_eq!(PluginPermission::Helper.level(), PluginLevel::Helper);
        assert_eq!(PluginPermission::CameraRead.level(), PluginLevel::Data);
    }

    #[test]
    fn a_withdrawal_without_versions_covers_every_version() {
        let all = PluginWithdrawal {
            id: "com.example.a".into(),
            versions: vec![],
            reason: BTreeMap::from([("en".into(), "unsafe".into())]),
        };
        assert!(all.covers("com.example.a", "0.1.0"));
        assert!(!all.covers("com.example.b", "0.1.0"));
        let one = PluginWithdrawal {
            versions: vec!["1.0.0".into()],
            ..all
        };
        assert!(one.covers("com.example.a", "1.0.0"));
        assert!(!one.covers("com.example.a", "1.0.1"));
    }
}
