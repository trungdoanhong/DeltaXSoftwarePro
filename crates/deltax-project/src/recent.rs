//! Recently opened projects in `<data_dir>/recent.json`, most recent first.

use crate::fsio::{self, JsonFile};
use deltax_contract::RecentProject;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const RECENT_FILE: &str = "recent.json";
/// How many projects the list remembers.
pub(crate) const MAX_RECENT: usize = 15;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Item {
    name: String,
    path: String,
    #[serde(default)]
    opened_at: u64,
}

pub(crate) struct RecentList {
    file: PathBuf,
    items: Vec<Item>,
}

impl RecentList {
    /// Read the list. A missing file is an empty list; an unreadable one is kept as
    /// `recent.json.bad` and the list starts empty.
    pub(crate) fn load(data_dir: &Path) -> Self {
        let file = data_dir.join(RECENT_FILE);
        let items = match fsio::read_json(&file) {
            JsonFile::Missing => Vec::new(),
            JsonFile::Ok(serde_json::Value::Array(entries)) => entries
                .into_iter()
                // One odd entry does not cost the user the rest of the list.
                .filter_map(|entry| serde_json::from_value::<Item>(entry).ok())
                .filter(|item| !item.path.trim().is_empty())
                .take(MAX_RECENT)
                .collect(),
            JsonFile::Ok(_) => {
                Self::set_aside(&file, "not a list");
                Vec::new()
            }
            JsonFile::Corrupt(reason) => {
                Self::set_aside(&file, &reason);
                Vec::new()
            }
        };
        Self { file, items }
    }

    fn set_aside(file: &Path, reason: &str) {
        let kept = fsio::quarantine(file);
        tracing::warn!(
            file = %file.display(),
            kept_as = ?kept.map(|p| p.display().to_string()),
            reason,
            "recent projects list is unreadable; starting with an empty list"
        );
    }

    /// Folder paths, most recent first.
    pub(crate) fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|i| PathBuf::from(&i.path)).collect()
    }

    /// Put a project at the top (adding it if needed) and save.
    pub(crate) fn touch(&mut self, name: &str, path: &Path, now: u64) {
        self.items
            .retain(|i| !fsio::same_path(Path::new(&i.path), path));
        self.items.insert(
            0,
            Item {
                name: name.to_string(),
                path: path.display().to_string(),
                opened_at: now,
            },
        );
        self.items.truncate(MAX_RECENT);
        self.save();
    }

    /// The project at `path` got a new display name.
    pub(crate) fn rename(&mut self, path: &Path, name: &str) {
        let mut changed = false;
        for item in &mut self.items {
            if item.name != name && fsio::same_path(Path::new(&item.path), path) {
                item.name = name.to_string();
                changed = true;
            }
        }
        if changed {
            self.save();
        }
    }

    pub(crate) fn list(&self) -> Vec<RecentProject> {
        self.items
            .iter()
            .map(|i| RecentProject {
                name: i.name.clone(),
                path: i.path.clone(),
                opened_at: i.opened_at,
                missing: !Path::new(&i.path).is_dir(),
            })
            .collect()
    }

    /// The list is a convenience: failing to save it must not fail opening a project.
    fn save(&self) {
        if let Err(e) = fsio::write_json(&self.file, &self.items) {
            tracing::warn!(error = %e, "cannot save the recent projects list");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn most_recent_first_without_duplicates_and_capped() {
        let dir = tempfile::tempdir().unwrap();
        let mut list = RecentList::load(dir.path());
        assert!(list.list().is_empty());
        for n in 0..(MAX_RECENT + 5) {
            let project = dir.path().join(format!("p{n}"));
            fs::create_dir(&project).unwrap();
            list.touch(&format!("P{n}"), &project, n as u64);
        }
        // Re-open an older one: it moves to the top instead of appearing twice.
        list.touch("P10 again", &dir.path().join("p10"), 999);
        let got = list.list();
        assert_eq!(got.len(), MAX_RECENT);
        assert_eq!(got[0].name, "P10 again");
        assert_eq!(got[0].opened_at, 999);
        assert_eq!(got.iter().filter(|r| r.path.ends_with("p10")).count(), 1);
        assert_eq!(got[1].name, format!("P{}", MAX_RECENT + 4));
        assert!(got.iter().all(|r| !r.missing));

        // Saved: a new instance reads the same list.
        let again = RecentList::load(dir.path());
        assert_eq!(again.list(), got);
        let text = fs::read_to_string(dir.path().join(RECENT_FILE)).unwrap();
        assert!(
            text.starts_with("[\n  {\n    \"name\": \"P10 again\",\n    \"path\": "),
            "{text}"
        );
        assert!(text.ends_with("]\n"));
    }

    #[test]
    fn missing_folders_are_flagged_not_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("gone");
        fs::create_dir(&project).unwrap();
        let mut list = RecentList::load(dir.path());
        list.touch("Gone", &project, 1);
        fs::remove_dir(&project).unwrap();
        let got = list.list();
        assert_eq!(got.len(), 1);
        assert!(got[0].missing);
    }

    #[test]
    fn rename_updates_the_entry() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("p");
        fs::create_dir(&project).unwrap();
        let mut list = RecentList::load(dir.path());
        list.touch("Old", &project, 1);
        list.rename(&project, "New");
        assert_eq!(RecentList::load(dir.path()).list()[0].name, "New");
    }

    #[test]
    fn unreadable_list_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(RECENT_FILE), b"{{{{").unwrap();
        assert!(RecentList::load(dir.path()).list().is_empty());
        assert!(dir.path().join("recent.json.bad").exists());

        // A list with one broken entry keeps the good ones.
        fs::write(
            dir.path().join(RECENT_FILE),
            br#"[{"name":"A","path":"/x/a","openedAt":5}, 42, {"name":"B"}, {"name":"C","path":"/x/c"}]"#,
        )
        .unwrap();
        let got = RecentList::load(dir.path()).list();
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].name.as_str(), got[0].opened_at), ("A", 5));
        assert_eq!((got[1].name.as_str(), got[1].opened_at), ("C", 0));
        assert!(got[0].missing);
    }
}
