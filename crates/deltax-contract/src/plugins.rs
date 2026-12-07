//! Plugins: what a plugin file declares, what is installed on this computer, and what a
//! plugin may ask for.
//!
//! A plugin is one `.dxplugin` file: a JSON object with the [`PluginManifest`], an optional
//! icon and one self-contained web page. The app shows the page in a sealed frame (no
//! network, no access to the app) that talks to the app only through a short list of calls,
//! each behind a [`PluginPermission`] the user saw before installing it. A plugin never
//! moves a device: like the other helpers it writes taught points and GScript programs the
//! user reads and runs.
//!
//! Mirrored 1:1 in `src/api/types.ts` (camelCase).
//!
//! OWNER: lead (contract).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Version of the calls a plugin page may make. A plugin written for a newer one is refused
/// with "update the app"; the app keeps answering older ones.
pub const PLUGIN_SDK: u32 = 1;
/// `format` of a `.dxplugin` file.
pub const PLUGIN_FILE_FORMAT: &str = "dxplugin/1";
/// Extension of a plugin file, without the dot.
pub const PLUGIN_FILE_EXTENSION: &str = "dxplugin";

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
}

impl PluginPermission {
    pub const ALL: [PluginPermission; 3] = [
        PluginPermission::ProjectRead,
        PluginPermission::PointsWrite,
        PluginPermission::ProgramsWrite,
    ];

    /// The name used in plugin files and calls: `project.read`.
    pub fn as_str(self) -> &'static str {
        match self {
            PluginPermission::ProjectRead => "project.read",
            PluginPermission::PointsWrite => "points.write",
            PluginPermission::ProgramsWrite => "programs.write",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == name)
    }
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
    /// How the names of the taught points it saves begin: `Art` for `ArtPaperA`.
    pub namespace: String,
    pub permissions: Vec<PluginPermission>,
}

/// Where an installed plugin came from.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PluginSource {
    /// A file the user chose: nobody reviewed it.
    #[default]
    File,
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
        assert_eq!(PluginPermission::parse("devices.control"), None);
    }
}
