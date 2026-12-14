//! Sans-IO device protocols.
//!
//! This crate knows what to say to each device model and how to read what it says back; it
//! never touches a port, a clock or a task. It implements the [`Protocol`] and
//! [`ProfileSource`] traits of `deltax-contract`, which `deltax-device` drives from its
//! session loop.
//!
//! A *profile* is a declarative data file in `profiles/` (model name, axes, workspace, limits,
//! I/O counts, defaults, command table) bound to a *family*: the Rust implementation of
//! [`Protocol`] for one firmware dialect. New models of a known family need only a data file;
//! the file format is described in `profiles/README.md`.
//!
//! OWNER: core-protocol. Public signatures below are the contract with `deltax-device` and
//! `deltax-core`; change them only through the lead ("contract issue").

pub mod arm;
mod family;
pub mod kinematics;
mod line;
mod profile;
mod table;

use deltax_contract::{
    DeviceIdentity, DeviceKind, ProbeStep, ProfileInfo, ProfileSource, Protocol,
};
use profile::{version_cmp, version_parts, CommandDef, ProfileFile, UnsolicitedDef};
use regex::Regex;
use std::cmp::Ordering;
use std::sync::Arc;

/// The profile files built into the binary, most common device first. This order is the
/// order of `list()` and of the handshakes in `probe_steps()`.
const EMBEDDED: &[(&str, &str)] = &[
    (
        "delta-x-3.toml",
        include_str!("../../../profiles/delta-x-3.toml"),
    ),
    (
        "delta-x-2.toml",
        include_str!("../../../profiles/delta-x-2.toml"),
    ),
    // After Delta X 3 and Delta X 2, which share the handshake: those keep probing as before.
    (
        "delta-x-s-d400.toml",
        include_str!("../../../profiles/delta-x-s-d400.toml"),
    ),
    (
        "delta-x-s-d600.toml",
        include_str!("../../../profiles/delta-x-s-d600.toml"),
    ),
    (
        "delta-x-s-d800.toml",
        include_str!("../../../profiles/delta-x-s-d800.toml"),
    ),
    (
        "x-conveyor.toml",
        include_str!("../../../profiles/x-conveyor.toml"),
    ),
    (
        "desktop-conveyor.toml",
        include_str!("../../../profiles/desktop-conveyor.toml"),
    ),
    (
        "x-encoder.toml",
        include_str!("../../../profiles/x-encoder.toml"),
    ),
    (
        "slider-x.toml",
        include_str!("../../../profiles/slider-x.toml"),
    ),
    (
        "generic.toml",
        include_str!("../../../profiles/generic.toml"),
    ),
    (
        "modbus-io.toml",
        include_str!("../../../profiles/modbus-io.toml"),
    ),
    // After the other robots, so the devices found before it are probed as they always were.
    ("elbot.toml", include_str!("../../../profiles/elbot.toml")),
    (
        "welder-sim.toml",
        include_str!("../../../profiles/welder-sim.toml"),
    ),
];

/// How a profile is recognised from what a device says about itself.
struct MatchRule {
    models: Vec<Regex>,
    firmware_min: Option<Vec<u64>>,
    firmware_below: Option<Vec<u64>>,
}

impl MatchRule {
    fn accepts(&self, identity: &DeviceIdentity) -> bool {
        if !self.models.is_empty() {
            let Some(model) = identity.model.as_deref() else {
                return false;
            };
            if !self.models.iter().any(|rule| rule.is_match(model.trim())) {
                return false;
            }
        }
        if self.firmware_min.is_none() && self.firmware_below.is_none() {
            return true;
        }
        // A firmware bound can only be met by a firmware version that is known.
        let Some(firmware) = identity.firmware.as_deref().and_then(version_parts) else {
            return false;
        };
        let above = self
            .firmware_min
            .as_ref()
            .is_none_or(|min| version_cmp(&firmware, min) != Ordering::Less);
        let below = self
            .firmware_below
            .as_ref()
            .is_none_or(|limit| version_cmp(&firmware, limit) == Ordering::Less);
        above && below
    }
}

/// The profiles built into this binary (from `profiles/*.toml`).
pub struct ProfileRegistry {
    profiles: Vec<Arc<dyn Protocol>>,
    rules: Vec<MatchRule>,
}

/// The command and unsolicited tables of a profile with what it inherits: its own entries
/// first (first match wins), then the parent's, minus the excluded commands.
fn tables(
    files: &[ProfileFile],
    index: usize,
    depth: usize,
) -> Result<(Vec<CommandDef>, Vec<UnsolicitedDef>), String> {
    let file = &files[index];
    let mut commands = file.commands.clone();
    let mut notes = file.unsolicited.clone();
    let Some(parent_id) = &file.inherit else {
        if !file.exclude.is_empty() {
            return Err("`exclude` needs `inherit`".into());
        }
        return Ok((commands, notes));
    };
    if depth >= files.len() {
        return Err(format!("`inherit = \"{parent_id}\"` forms a loop"));
    }
    let parent = files
        .iter()
        .position(|f| &f.id == parent_id)
        .ok_or_else(|| format!("inherited profile `{parent_id}` does not exist"))?;
    let (parent_commands, parent_notes) = tables(files, parent, depth + 1)?;

    let excluded: Vec<String> = file
        .exclude
        .iter()
        .map(|name| line::canonical_head(name))
        .collect();
    for name in &excluded {
        if !parent_commands
            .iter()
            .any(|c| &line::canonical_head(&c.name) == name)
        {
            return Err(format!("excluded command `{name}` is not in `{parent_id}`"));
        }
    }
    let own: Vec<(String, Option<String>)> = file
        .commands
        .iter()
        .map(|c| (line::canonical_head(&c.name), c.rest.clone()))
        .collect();
    for command in parent_commands {
        let head = line::canonical_head(&command.name);
        let overridden = own.contains(&(head.clone(), command.rest.clone()));
        if !excluded.contains(&head) && !overridden {
            commands.push(command);
        }
    }
    for note in parent_notes {
        if !notes.iter().any(|n| n.pattern == note.pattern) {
            notes.push(note);
        }
    }
    Ok((commands, notes))
}

impl ProfileRegistry {
    /// Load the embedded profiles. Panics only on a malformed embedded file (a build bug,
    /// covered by a unit test).
    pub fn builtin() -> Self {
        match Self::load(EMBEDDED) {
            Ok(registry) => registry,
            Err(error) => panic!("embedded device profile is malformed: {error}"),
        }
    }

    /// Build a registry from `(file name, TOML text)` pairs.
    fn load(sources: &[(&str, &str)]) -> Result<Self, String> {
        let mut files = Vec::with_capacity(sources.len());
        for (name, text) in sources {
            let file = ProfileFile::parse(text).map_err(|e| format!("{name}: {e}"))?;
            if format!("{}.toml", file.id) != *name {
                return Err(format!("{name}: the file must be named `{}.toml`", file.id));
            }
            if files.iter().any(|f: &ProfileFile| f.id == file.id) {
                return Err(format!("{name}: profile id `{}` is used twice", file.id));
            }
            files.push(file);
        }
        let mut profiles = Vec::with_capacity(files.len());
        let mut rules = Vec::with_capacity(files.len());
        for (index, file) in files.iter().enumerate() {
            let context = |e: String| format!("{}.toml: {e}", file.id);
            let (commands, unsolicited) = tables(&files, index, 0).map_err(context)?;
            let resolved = ProfileFile {
                commands,
                unsolicited,
                ..file.clone()
            };
            profiles.push(family::build(&resolved).map_err(context)?);

            let version = |text: &Option<String>| match text {
                Some(text) => version_parts(text)
                    .map(Some)
                    .ok_or_else(|| context(format!("`{text}` is not a firmware version"))),
                None => Ok(None),
            };
            rules.push(MatchRule {
                models: file
                    .matching
                    .models
                    .iter()
                    .map(|m| Regex::new(m).map_err(|e| context(e.to_string())))
                    .collect::<Result<_, _>>()?,
                firmware_min: version(&file.matching.firmware_min)?,
                firmware_below: version(&file.matching.firmware_below)?,
            });
        }
        Ok(Self { profiles, rules })
    }
}

impl ProfileSource for ProfileRegistry {
    fn list(&self) -> Vec<ProfileInfo> {
        self.profiles.iter().map(|p| p.info().clone()).collect()
    }

    fn get(&self, profile_id: &str) -> Option<Arc<dyn Protocol>> {
        self.profiles
            .iter()
            .find(|p| p.info().id == profile_id)
            .cloned()
    }

    fn probe_steps(&self) -> Vec<ProbeStep> {
        let mut steps: Vec<ProbeStep> = Vec::new();
        for profile in &self.profiles {
            let step = profile.handshake();
            // Profiles without a handshake (slider, generic) are added by hand, never probed.
            if step.send.is_empty() || steps.iter().any(|s| s.send == step.send) {
                continue;
            }
            steps.push(step);
        }
        steps
    }

    fn match_profile(&self, kind: DeviceKind, identity: &DeviceIdentity) -> Option<String> {
        let mut matches = self
            .profiles
            .iter()
            .zip(&self.rules)
            .filter(|(profile, rule)| profile.info().kind == kind && rule.accepts(identity))
            .map(|(profile, _)| profile.info().id.clone());
        let first = matches.next()?;
        // Two candidates mean the identity is not enough to tell them apart.
        matches.next().is_none().then_some(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GENERIC: &str = r#"
        id = "generic"
        name = "Generic device"
        kind = "generic"
        family = "generic"
        description = "Any line-based device."
        baud = 115200
    "#;

    fn error(sources: &[(&str, &str)]) -> String {
        match ProfileRegistry::load(sources) {
            Ok(_) => panic!("the profiles should not load"),
            Err(error) => error,
        }
    }

    #[test]
    fn every_profile_file_is_embedded() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles");
        let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
            .expect("profiles directory")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".toml"))
            .collect();
        on_disk.sort();
        let mut embedded: Vec<String> = EMBEDDED.iter().map(|(name, _)| name.to_string()).collect();
        embedded.sort();
        assert_eq!(on_disk, embedded, "profiles/*.toml and EMBEDDED differ");
    }

    #[test]
    fn embedded_profiles_load() {
        let registry = ProfileRegistry::load(EMBEDDED).expect("embedded profiles");
        assert_eq!(registry.profiles.len(), EMBEDDED.len());
        // builtin() must not panic either.
        assert_eq!(ProfileRegistry::builtin().list().len(), EMBEDDED.len());
    }

    #[test]
    fn broken_profiles_are_refused_with_the_file_name() {
        let cases: Vec<(Vec<(&str, String)>, &str)> = vec![
            (vec![("generic.toml", "id = ".to_string())], "generic.toml"),
            (
                vec![("other.toml", GENERIC.to_string())],
                "must be named `generic.toml`",
            ),
            (
                vec![
                    ("generic.toml", GENERIC.to_string()),
                    ("generic.toml", GENERIC.to_string()),
                ],
                "used twice",
            ),
            (
                vec![("generic.toml", format!("{GENERIC}\ninherit = \"nothing\""))],
                "does not exist",
            ),
            (
                vec![("generic.toml", format!("{GENERIC}\ninherit = \"generic\""))],
                "forms a loop",
            ),
            (
                vec![("generic.toml", format!("{GENERIC}\nexclude = [\"M1\"]"))],
                "`exclude` needs `inherit`",
            ),
            (
                vec![(
                    "generic.toml",
                    GENERIC.replace("family = \"generic\"", "family = \"warp-drive\""),
                )],
                "unknown family",
            ),
            (
                vec![(
                    "generic.toml",
                    GENERIC.replace("family = \"generic\"", "family = \"slider-x\""),
                )],
                "cannot drive",
            ),
            (
                vec![(
                    "generic.toml",
                    format!("{GENERIC}\n[match]\nfirmware_min = \"new\""),
                )],
                "not a firmware version",
            ),
            (
                vec![(
                    "generic.toml",
                    format!(
                        "{GENERIC}\n[[commands]]\nname = \"M1\"\nclass = \"change\"\n\
                         completion = \"ack\"\neffect = \"teleport\""
                    ),
                )],
                "unknown effect",
            ),
            (
                vec![(
                    "generic.toml",
                    format!(
                        "{GENERIC}\n[[commands]]\nname = \"G1\"\nclass = \"motion\"\n\
                         completion = \"optional\""
                    ),
                )],
                "cannot have an optional reply",
            ),
        ];
        for (sources, expected) in cases {
            let borrowed: Vec<(&str, &str)> =
                sources.iter().map(|(n, t)| (*n, t.as_str())).collect();
            let message = error(&borrowed);
            assert!(message.contains(expected), "{message:?} lacks {expected:?}");
        }
    }

    /// Connecting must work on a robot in its software stop, and Home is the only way out
    /// of it: a profile that would break either does not load.
    #[test]
    fn a_robot_profile_connects_with_questions_and_homes_out_of_a_stop() {
        let (name, text) = EMBEDDED
            .iter()
            .find(|(name, _)| *name == "delta-x-3.toml")
            .expect("the Delta X 3 profile");
        let home = r#"home = ["Emergency:Resume", "G28", "G90", "{motion}", "Position"]"#;
        let connect = r#"connect_queries = ["DeltaState"]"#;
        assert!(text.contains(home) && text.contains(connect));
        let cases = [
            (
                home,
                r#"home = ["G28", "G90", "Position"]"#,
                "must start with the line that leaves the software stop",
            ),
            (
                home,
                r#"home = ["Emergency:Resume", "G90", "Position"]"#,
                "must contain the homing command",
            ),
            (
                home,
                r#"home = ["Emergency:Resume", "{motion}", "G28", "G90"]"#,
                "must come after the homing command",
            ),
            (
                home,
                r#"home = ["Emergency:Resume", "G28", "{motion}", "{motion}"]"#,
                "only once",
            ),
            (
                home,
                r#"home = ["Emergency:Resume", "G28", "G90", "M9999"]"#,
                "not in the command table",
            ),
            // Not a question.
            (
                connect,
                r#"connect_queries = ["DeltaState", "G90"]"#,
                "only text queries",
            ),
            (
                connect,
                r#"connect_queries = ["Emergency:Resume"]"#,
                "only text queries",
            ),
            // A question, but asked with a code a stopped robot keeps waiting.
            (
                connect,
                r#"connect_queries = ["M220 I0"]"#,
                "only text queries",
            ),
        ];
        for (old, new, expected) in cases {
            let changed = text.replace(old, new);
            let message = error(&[(name, &changed)]);
            assert!(
                message.contains(expected),
                "{new}: {message:?} lacks {expected:?}"
            );
        }
    }

    #[test]
    fn inherited_tables_keep_own_entries_first() {
        let parent = format!(
            "{}\n{}",
            GENERIC.replace("\"generic\"\n        name", "\"base\"\n        name"),
            r#"
            [[commands]]
            name = "A"
            summary = "parent A"
            class = "query"
            completion = "reply"
            [[commands]]
            name = "B"
            summary = "parent B"
            class = "query"
            completion = "reply"
            [[commands]]
            name = "C"
            summary = "parent C"
            class = "query"
            completion = "reply"
            [[unsolicited]]
            pattern = "^boot$"
            "#
        );
        assert!(parent.contains("id = \"base\""), "{parent}");
        let child = format!(
            "{GENERIC}\ninherit = \"base\"\nexclude = [\"C\"]\n{}",
            r#"
            [[commands]]
            name = "A"
            summary = "child A"
            class = "change"
            completion = "ack"
            "#
        );
        let registry =
            ProfileRegistry::load(&[("base.toml", &parent), ("generic.toml", &child)]).unwrap();
        let reference = registry.get("generic").unwrap().reference();
        let summaries: Vec<&str> = reference.iter().map(|r| r.summary.as_str()).collect();
        assert_eq!(summaries, ["child A", "parent B"]);
        assert!(reference
            .iter()
            .all(|r| r.profile.as_deref() == Some("generic")));

        let missing = child.replace("exclude = [\"C\"]", "exclude = [\"Z\"]");
        let message = error(&[("base.toml", &parent), ("generic.toml", &missing)]);
        assert!(message.contains("is not in `base`"), "{message}");
    }
}
