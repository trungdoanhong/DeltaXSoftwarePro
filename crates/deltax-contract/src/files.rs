//! The one place that reads and writes the files the app keeps (settings, the project, each
//! part's own JSON file).
//!
//! Writing: a reader, or a crash, sees the old content or the new one, never a mix.
//!
//! Reading: a file that cannot be read is never dropped silently and never overwritten
//! unseen. [`keep_aside`] copies it as `<name>.bad` (then `.bad-2`, …: a later damage never
//! replaces an earlier copy) and the file itself stays until the next save replaces it, so
//! the damage is found again after a restart. [`kept_aside`] lists the copies nobody has
//! looked at, for the app to show; [`seen`] takes one off that list and still keeps it.

use crate::{Error, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Suffix of the temporary files `atomic_write` creates next to its target.
const TMP_SUFFIX: &str = ".dxtmp";
/// What a kept copy is called: `<name>.bad`, `<name>.bad-2`, …
const BAD: &str = ".bad";
/// A kept copy someone has looked at.
const SEEN: &str = ".seen";

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// An I/O error with the path it happened on.
pub fn io_error(path: &Path, e: io::Error) -> Error {
    let base = Error::from(e);
    Error::new(base.code, format!("{}: {}", path.display(), base.message))
}

// ───────────────────────────── writing ─────────────────────────────

/// Replace `path` with `bytes` so that a reader (or a crash) sees either the old content or
/// the new one, never a mix: write a temporary file in the same folder, sync it, rename it
/// over the target.
fn atomic_write(path: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let tmp = dir.join(format!(
        ".{}.{}-{}{}",
        file_name.to_string_lossy(),
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed),
        TMP_SUFFIX
    ));
    let written = (|| {
        let mut file = create_new(&tmp, private)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        rename_over(&tmp, path)
    })();
    match written {
        Ok(()) => {
            sync_dir(dir);
            Ok(())
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// A file that did not exist; `private` = only this user may read it, from its creation.
fn create_new(path: &Path, private: bool) -> io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    options.open(path)
}

/// `rename` that replaces the target. On Windows another process (indexer, antivirus) may
/// hold the target open for a moment, so a refused rename is retried briefly.
fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempt = 0;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e)
                if cfg!(windows) && attempt < 5 && e.kind() == io::ErrorKind::PermissionDenied =>
            {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(20 * attempt));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Make the rename durable where the OS allows syncing a directory. Best effort.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    {
        if let Ok(handle) = fs::File::open(dir) {
            let _ = handle.sync_all();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

/// Remove temporary files a crashed run left in `dir`. Best effort.
pub fn sweep_temp_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') && name.ends_with(TMP_SUFFIX) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Human-readable, diff-friendly JSON: two-space indent, one trailing newline.
pub fn to_pretty_json<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| Error::internal(format!("cannot serialise JSON: {e}")))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Serialise `value` (pretty) and write it atomically, creating the parent folder if needed.
pub fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<()> {
    write_bytes(path, &to_pretty_json(value)?)
}

/// Atomic write that creates the parent folder if needed and reports the path on failure.
pub fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    write(path, bytes, false)
}

/// [`write_bytes`] for a file only this user may read (passwords, tokens).
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    write(path, bytes, true)
}

fn write(path: &Path, bytes: &[u8], private: bool) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.is_dir() {
            fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
        }
    }
    atomic_write(path, bytes, private).map_err(|e| io_error(path, e))
}

// ───────────────────────────── reading ─────────────────────────────

/// Outcome of reading a JSON file that may be missing or damaged.
#[derive(Debug)]
pub enum JsonFile<T = Value> {
    Missing,
    Ok(T),
    /// Unreadable, not JSON, or not what it should hold. The message says why.
    Corrupt(String),
}

/// Read a JSON file. Keeps nothing aside: a caller that uses only a part of what is in it
/// decides what counts as damage. Most callers want [`load`].
pub fn read_json<T: DeserializeOwned>(path: &Path) -> JsonFile<T> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return JsonFile::Missing,
        Err(e) => return JsonFile::Corrupt(e.to_string()),
    };
    // Tolerate a UTF-8 byte order mark left by some editors.
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    match serde_json::from_slice::<T>(bytes) {
        Ok(v) => JsonFile::Ok(v),
        Err(e) => JsonFile::Corrupt(e.to_string()),
    }
}

/// Read a JSON file; a damaged one is kept aside ([`keep_aside`]) and logged.
pub fn load<T: DeserializeOwned>(path: &Path) -> JsonFile<T> {
    let read = read_json(path);
    if let JsonFile::Corrupt(why) = &read {
        let kept = keep_aside(path);
        tracing::error!(path = %path.display(), error = %why, kept = ?kept, "a file cannot be read");
    }
    read
}

/// Copy a damaged file under a name never used before and return that name. The same bytes
/// are kept once. The file stays where it is until the next save replaces it; one that
/// cannot be copied is moved instead.
pub fn keep_aside(path: &Path) -> Option<PathBuf> {
    let bytes = fs::read(path).ok();
    for n in 1..10_000u32 {
        let copy = copy_name(path, n);
        let seen = seen_name(&copy);
        if let Some(taken) = [&copy, &seen].into_iter().find(|p| p.exists()) {
            if bytes.is_some() && fs::read(taken).ok() == bytes {
                return Some(taken.clone());
            }
            continue;
        }
        let Some(bytes) = &bytes else {
            return fs::rename(path, &copy).is_ok().then_some(copy);
        };
        let private = fs::metadata(path).is_ok_and(|m| is_private(&m));
        let kept = create_new(&copy, private).and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        });
        if kept.is_err() {
            let _ = fs::remove_file(&copy);
            return None;
        }
        return Some(copy);
    }
    None
}

#[cfg(unix)]
fn is_private(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o077 == 0
}

#[cfg(not(unix))]
fn is_private(_: &fs::Metadata) -> bool {
    false
}

/// `settings.json` → `settings.json.bad`, `settings.json.bad-2`, …
fn copy_name(path: &Path, n: u32) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(BAD);
    if n > 1 {
        name.push(format!("-{n}"));
    }
    path.with_file_name(name)
}

fn seen_name(copy: &Path) -> PathBuf {
    let mut name = copy.file_name().unwrap_or_default().to_os_string();
    name.push(SEEN);
    copy.with_file_name(name)
}

/// The file a kept copy is a copy of, and whether someone has looked at the copy.
fn kept_name(name: &str) -> Option<(&str, bool)> {
    let (name, seen) = match name.strip_suffix(SEEN) {
        Some(name) => (name, true),
        None => (name, false),
    };
    let (file, rest) = name.rsplit_once(BAD)?;
    let numbered = rest.is_empty()
        || rest
            .strip_prefix('-')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    (numbered && !file.is_empty()).then_some((file, seen))
}

/// Whether a damaged version of `path` was ever kept, looked at or not.
pub fn has_kept_copy(path: &Path) -> bool {
    let (Some(dir), Some(file)) = (path.parent(), path.file_name()) else {
        return false;
    };
    let file = file.to_string_lossy();
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            kept_name(&entry.file_name().to_string_lossy()).is_some_and(|(of, _)| of == file)
        })
    })
}

/// The kept copies in `dir` nobody has looked at: `(the file's name, its copy)`, by name.
pub fn kept_aside(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            match kept_name(&name) {
                Some((file, false)) => Some((file.to_string(), entry.path())),
                _ => None,
            }
        })
        .collect();
    found.sort();
    found
}

/// Someone has looked at this copy: it leaves [`kept_aside`] and stays on the disk.
pub fn seen(copy: &Path) -> Result<()> {
    fs::rename(copy, seen_name(copy)).map_err(|e| io_error(copy, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_later_damage_never_replaces_an_earlier_copy() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("line.json");
        fs::write(&file, "{ first").unwrap();
        assert!(matches!(load::<Value>(&file), JsonFile::Corrupt(_)));
        // Found again after a restart, kept once.
        assert!(matches!(load::<Value>(&file), JsonFile::Corrupt(_)));
        assert_eq!(names(dir.path()), ["line.json", "line.json.bad"]);

        write_json(&file, &serde_json::json!({})).unwrap();
        assert!(matches!(load::<Value>(&file), JsonFile::Ok(_)));
        fs::write(&file, "{ second").unwrap();
        load::<Value>(&file);
        assert_eq!(
            fs::read_to_string(dir.path().join("line.json.bad")).unwrap(),
            "{ first"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("line.json.bad-2")).unwrap(),
            "{ second"
        );
    }

    #[test]
    fn a_copy_someone_looked_at_leaves_the_list_and_stays_on_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("vision.json");
        assert!(!has_kept_copy(&file));
        fs::write(&file, "{ x").unwrap();
        load::<Value>(&file);
        let listed = kept_aside(dir.path());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].0, "vision.json");
        seen(&listed[0].1).unwrap();
        assert!(kept_aside(dir.path()).is_empty());
        assert!(has_kept_copy(&file));
        // The same damage is not news; a new one is, under a name of its own.
        load::<Value>(&file);
        assert!(kept_aside(dir.path()).is_empty());
        fs::write(&file, "{ y").unwrap();
        load::<Value>(&file);
        assert_eq!(kept_aside(dir.path()).len(), 1);
        assert!(dir.path().join("vision.json.bad.seen").exists());
        assert!(dir.path().join("vision.json.bad-2").exists());
    }

    #[test]
    fn only_our_copies_are_listed() {
        for (name, kept) in [
            ("line.json.bad", Some(("line.json", false))),
            ("line.json.bad-12", Some(("line.json", false))),
            ("line.json.bad-2.seen", Some(("line.json", true))),
            ("line.json", None),
            ("my.badge", None),
            ("line.json.bad-x", None),
            (".bad", None),
        ] {
            assert_eq!(kept_name(name), kept, "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_and_its_copy_stay_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("access.json");
        write_private(&file, b"{ secret").unwrap();
        load::<Value>(&file);
        for name in ["access.json", "access.json.bad"] {
            let mode = fs::metadata(dir.path().join(name))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "{name}");
        }
    }

    #[test]
    fn atomic_write_replaces_content_and_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        write_bytes(&path, b"one").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one");
        write_bytes(&path, b"two, longer").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two, longer");
        write_bytes(&path, b"3").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"3");
        let names: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["data.json".to_string()]);
    }

    #[test]
    fn atomic_write_failure_keeps_the_old_file_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        // The target is a non-empty folder: the final rename must fail.
        let target = dir.path().join("taken");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep.txt"), b"keep").unwrap();
        assert!(write_bytes(&target, b"new").is_err());
        assert_eq!(fs::read(target.join("keep.txt")).unwrap(), b"keep");
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(TMP_SUFFIX))
            .collect();
        assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");

        // A missing parent folder is made.
        write_bytes(&dir.path().join("new").join("x.json"), b"x").unwrap();
    }

    #[test]
    fn concurrent_atomic_writes_never_expose_a_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shared.txt");
        let a = vec![b'a'; 64 * 1024];
        let b = vec![b'b'; 64 * 1024];
        write_bytes(&path, &a).unwrap();
        std::thread::scope(|s| {
            for payload in [&a, &b] {
                let path = &path;
                s.spawn(move || {
                    for _ in 0..20 {
                        write_bytes(path, payload).unwrap();
                    }
                });
            }
            let path = &path;
            s.spawn(move || {
                for _ in 0..200 {
                    let seen = fs::read(path).unwrap();
                    assert_eq!(seen.len(), 64 * 1024);
                    assert!(seen.iter().all(|&c| c == seen[0]), "mixed content");
                }
            });
        });
    }

    #[test]
    fn sweep_removes_only_our_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(".project.json.1-2.dxtmp"), b"x").unwrap();
        fs::write(dir.path().join("project.json"), b"{}").unwrap();
        fs::write(dir.path().join(".hidden"), b"x").unwrap();
        sweep_temp_files(dir.path());
        assert!(!dir.path().join(".project.json.1-2.dxtmp").exists());
        assert!(dir.path().join("project.json").exists());
        assert!(dir.path().join(".hidden").exists());
    }

    #[test]
    fn pretty_json_ends_with_exactly_one_newline() {
        let bytes = to_pretty_json(&serde_json::json!({"b": 1, "a": [1, 2]})).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert_eq!(text, "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": 1\n}\n");
    }

    #[test]
    fn read_json_reports_missing_corrupt_and_bom() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            read_json::<Value>(&dir.path().join("x.json")),
            JsonFile::Missing
        ));
        let path = dir.path().join("x.json");
        fs::write(&path, b"{ not json").unwrap();
        assert!(matches!(read_json::<Value>(&path), JsonFile::Corrupt(_)));
        fs::write(&path, b"\xEF\xBB\xBF{\"a\":1}").unwrap();
        assert!(matches!(read_json::<Value>(&path), JsonFile::Ok(v) if v["a"] == 1));
    }
}
