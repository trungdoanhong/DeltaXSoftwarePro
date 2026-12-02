//! File helpers shared by the stores: atomic writes, pretty JSON, quarantine of unreadable
//! files and file-safe names (also safe on Windows, whatever OS wrote them).

use deltax_contract::{Error, ErrorCode, Result};
use serde::Serialize;
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Suffix of the temporary files `atomic_write` creates next to its target.
const TMP_SUFFIX: &str = ".dxtmp";
/// Longest program id / slug.
pub(crate) const MAX_SLUG_LEN: usize = 64;
/// Longest project folder name we generate (characters).
const MAX_FOLDER_NAME_LEN: usize = 80;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// An I/O error with the path it happened on.
pub(crate) fn io_error(path: &Path, e: io::Error) -> Error {
    let base = Error::from(e);
    Error::new(base.code, format!("{}: {}", path.display(), base.message))
}

/// Replace `path` with `bytes` so that a reader (or a crash) sees either the old content or
/// the new one, never a mix: write a temporary file in the same folder, sync it, rename it
/// over the target.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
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
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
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
pub(crate) fn sweep_temp_files(dir: &Path) {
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
pub(crate) fn to_pretty_json<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| Error::internal(format!("cannot serialise JSON: {e}")))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Serialise `value` (pretty) and write it atomically, creating the parent folder if needed.
pub(crate) fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<()> {
    write_bytes(path, &to_pretty_json(value)?)
}

/// Atomic write that creates the parent folder if needed and reports the path on failure.
pub(crate) fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.is_dir() {
            fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
        }
    }
    atomic_write(path, bytes).map_err(|e| io_error(path, e))
}

/// Outcome of reading a JSON file that may be missing or damaged.
#[derive(Debug)]
pub(crate) enum JsonFile {
    Missing,
    Ok(Value),
    /// Unreadable or not JSON. The message says why.
    Corrupt(String),
}

pub(crate) fn read_json(path: &Path) -> JsonFile {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return JsonFile::Missing,
        Err(e) => return JsonFile::Corrupt(e.to_string()),
    };
    // Tolerate a UTF-8 byte order mark left by some editors.
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    match serde_json::from_slice::<Value>(bytes) {
        Ok(v) => JsonFile::Ok(v),
        Err(e) => JsonFile::Corrupt(e.to_string()),
    }
}

/// `<path>.bad`, e.g. `settings.json` → `settings.json.bad`.
pub(crate) fn bad_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bad");
    path.with_file_name(name)
}

/// Move an unreadable file aside as `<name>.bad` (replacing an older one) so the user can
/// still recover it by hand. Returns where it went.
pub(crate) fn quarantine(path: &Path) -> Option<PathBuf> {
    let bad = bad_path(path);
    let _ = fs::remove_file(&bad);
    if fs::rename(path, &bad).is_ok() {
        return Some(bad);
    }
    // Rename refused (for example across a mount): copy, then drop the original.
    if fs::copy(path, &bad).is_ok() {
        let _ = fs::remove_file(path);
        return Some(bad);
    }
    None
}

/// Keep a copy of a partly readable file as `<name>.bad`; the original stays in use.
pub(crate) fn keep_bad_copy(path: &Path) -> Option<PathBuf> {
    let bad = bad_path(path);
    fs::copy(path, &bad).ok().map(|_| bad)
}

/// Absolute form of `path` without resolving links (keeps the spelling the user chose and
/// avoids `\\?\` paths on Windows).
pub(crate) fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether two paths name the same folder. Uses the file system when both exist (so case
/// and links do not matter), else compares the text.
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => absolute(a) == absolute(b),
    }
}

/// Device names Windows reserves in every folder, with or without an extension.
pub(crate) fn is_reserved_windows_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let port = upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"));
    matches!(
        port,
        Some("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

/// ASCII letters for a Latin letter with diacritics (covers Western European languages and
/// Vietnamese). `None` = not a letter we can fold.
fn fold_latin(ch: char) -> Option<&'static str> {
    Some(match ch as u32 {
        0x00C0..=0x00C5 | 0x00E0..=0x00E5 | 0x0100..=0x0105 | 0x1EA0..=0x1EB7 => "a",
        0x00C6 | 0x00E6 => "ae",
        0x00C7 | 0x00E7 | 0x0106..=0x010D => "c",
        0x00D0 | 0x00F0 | 0x010E..=0x0111 => "d",
        0x00C8..=0x00CB | 0x00E8..=0x00EB | 0x0112..=0x011B | 0x1EB8..=0x1EC7 => "e",
        0x011C..=0x0123 => "g",
        0x0124..=0x0127 => "h",
        0x00CC..=0x00CF | 0x00EC..=0x00EF | 0x0128..=0x0131 | 0x1EC8..=0x1ECB => "i",
        0x0132 | 0x0133 => "ij",
        0x0134 | 0x0135 => "j",
        0x0136..=0x0138 => "k",
        0x0139..=0x0142 => "l",
        0x00D1 | 0x00F1 | 0x0143..=0x014B => "n",
        0x00D2..=0x00D6
        | 0x00D8
        | 0x00F2..=0x00F6
        | 0x00F8
        | 0x014C..=0x0151
        | 0x01A0
        | 0x01A1
        | 0x1ECC..=0x1EE3 => "o",
        0x0152 | 0x0153 => "oe",
        0x0154..=0x0159 => "r",
        0x015A..=0x0161 | 0x017F => "s",
        0x00DF => "ss",
        0x0162..=0x0167 => "t",
        0x00DE | 0x00FE => "th",
        0x00D9..=0x00DC | 0x00F9..=0x00FC | 0x0168..=0x0173 | 0x01AF | 0x01B0 | 0x1EE4..=0x1EF1 => {
            "u"
        }
        0x0174 | 0x0175 => "w",
        0x00DD | 0x00FD | 0x00FF | 0x0176..=0x0178 | 0x1EF2..=0x1EF9 => "y",
        0x0179..=0x017E => "z",
        _ => return None,
    })
}

/// File-safe id for a program name: lowercase ASCII letters, digits and single `-`
/// separators, at most [`MAX_SLUG_LEN`] long, never a Windows reserved name, never empty.
/// Accented Latin letters lose their accents (`Gắp thả` → `gap-tha`); other scripts are
/// dropped.
pub(crate) fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut gap = false;
    for ch in name.chars() {
        let mut buf = [0u8; 4];
        let piece: &str = if ch.is_ascii_alphanumeric() {
            ch.to_ascii_lowercase().encode_utf8(&mut buf)
        } else if ('\u{0300}'..='\u{036F}').contains(&ch) {
            // Combining accent of a decomposed letter (macOS file names): drop it.
            continue;
        } else if let Some(ascii) = fold_latin(ch) {
            ascii
        } else {
            gap = true;
            continue;
        };
        if gap && !slug.is_empty() {
            slug.push('-');
        }
        gap = false;
        slug.push_str(piece);
    }
    if slug.len() > MAX_SLUG_LEN {
        slug.truncate(MAX_SLUG_LEN);
        while slug.ends_with('-') {
            slug.pop();
        }
    }
    if slug.is_empty() {
        slug.push_str("program");
    }
    if is_reserved_windows_name(&slug) {
        slug.push_str("-program");
    }
    slug
}

/// `base`, or `base-2`, `base-3`, … — the first one `taken` does not claim.
pub(crate) fn unique_slug(base: &str, mut taken: impl FnMut(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    let mut n: u32 = 2;
    loop {
        let suffix = format!("-{n}");
        let mut stem = base.to_string();
        if stem.len() + suffix.len() > MAX_SLUG_LEN {
            stem.truncate(MAX_SLUG_LEN - suffix.len());
            while stem.ends_with('-') {
                stem.pop();
            }
        }
        let candidate = format!("{stem}{suffix}");
        if !taken(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Folder name for a project called `name`: keeps letters of any script, spaces and case,
/// but nothing a file system (Windows included) refuses.
pub(crate) fn safe_folder_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        let bad =
            ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
        out.push(if bad { '-' } else { ch });
    }
    let mut out: String = out.chars().take(MAX_FOLDER_NAME_LEN).collect();
    // Windows drops trailing dots and spaces, which would make two names collide.
    while out.ends_with('.') || out.ends_with(' ') {
        out.pop();
    }
    let out = out.trim_start().to_string();
    if out.is_empty() || out.chars().all(|c| c == '-' || c == '.') {
        return "Project".to_string();
    }
    if is_reserved_windows_name(&out) {
        // The reserved part is everything before the first dot, so only a prefix helps.
        return format!("_{out}");
    }
    out
}

/// An existing entry of `parent` whose name equals `name` when case is ignored (so that a
/// project made on Linux still fits next to its siblings on Windows or macOS).
pub(crate) fn find_case_insensitive(parent: &Path, name: &str) -> Option<PathBuf> {
    let exact = parent.join(name);
    if exact.exists() {
        return Some(exact);
    }
    let wanted = name.to_lowercase();
    fs::read_dir(parent)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().to_lowercase() == wanted)
        .map(|e| e.path())
}

/// A folder is "empty" when it holds nothing but the clutter desktop shells add.
pub(crate) fn dir_is_empty(dir: &Path) -> io::Result<bool> {
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        if !matches!(name.as_ref(), ".DS_Store" | "Thumbs.db" | "desktop.ini") {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `20261202-174512` (UTC) for file names.
pub(crate) fn timestamp_compact(ms: u64) -> String {
    let secs = ms / 1000;
    let (year, month, day) = civil_from_days((secs / 86_400) as i64);
    let rem = secs % 86_400;
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 → (year, month, day) in the proleptic Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Shorthand for an `invalidArgument` error.
pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::InvalidArgument, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_content_and_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        atomic_write(&path, b"one").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one");
        atomic_write(&path, b"two, longer").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two, longer");
        atomic_write(&path, b"3").unwrap();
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
        assert!(atomic_write(&target, b"new").is_err());
        assert_eq!(fs::read(target.join("keep.txt")).unwrap(), b"keep");
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(TMP_SUFFIX))
            .collect();
        assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");

        // A missing parent folder is an error too, not a panic.
        assert!(atomic_write(&dir.path().join("nope").join("x.json"), b"x").is_err());
    }

    #[test]
    fn concurrent_atomic_writes_never_expose_a_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shared.txt");
        let a = vec![b'a'; 64 * 1024];
        let b = vec![b'b'; 64 * 1024];
        atomic_write(&path, &a).unwrap();
        std::thread::scope(|s| {
            for payload in [&a, &b] {
                let path = &path;
                s.spawn(move || {
                    for _ in 0..20 {
                        atomic_write(path, payload).unwrap();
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
    fn quarantine_moves_the_file_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, b"first").unwrap();
        let bad = quarantine(&path).unwrap();
        assert_eq!(bad, dir.path().join("settings.json.bad"));
        assert!(!path.exists());
        // A second bad file replaces the first one.
        fs::write(&path, b"second").unwrap();
        quarantine(&path).unwrap();
        assert_eq!(fs::read(&bad).unwrap(), b"second");
    }

    #[test]
    fn read_json_reports_missing_corrupt_and_bom() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            read_json(&dir.path().join("x.json")),
            JsonFile::Missing
        ));
        let path = dir.path().join("x.json");
        fs::write(&path, b"{ not json").unwrap();
        assert!(matches!(read_json(&path), JsonFile::Corrupt(_)));
        fs::write(&path, b"\xEF\xBB\xBF{\"a\":1}").unwrap();
        assert!(matches!(read_json(&path), JsonFile::Ok(v) if v["a"] == 1));
    }

    #[test]
    fn slug_table() {
        let cases = [
            ("Pick & Place", "pick-place"),
            ("  hello   world  ", "hello-world"),
            ("Gắp thả sản phẩm", "gap-tha-san-pham"),
            // Decomposed form, as macOS file names often are.
            ("Ga\u{0306}\u{0301}p tha\u{0309}", "gap-tha"),
            ("ĐƯỜNG đi", "duong-di"),
            ("Straße Ærø Œuvre", "strasse-aero-oeuvre"),
            ("program_01.v2", "program-01-v2"),
            ("ALLCAPS", "allcaps"),
            ("---", "program"),
            ("", "program"),
            ("搬运", "program"),
            ("搬运 demo", "demo"),
            ("con", "con-program"),
            ("COM1", "com1-program"),
            ("lpt9", "lpt9-program"),
            ("nul", "nul-program"),
            ("console", "console"),
            ("com10", "com10"),
        ];
        for (input, expected) in cases {
            assert_eq!(slugify(input), expected, "slugify({input:?})");
            // A slug is its own slug: ids are stable.
            assert_eq!(slugify(expected), expected, "idempotent {expected:?}");
        }
        let long = slugify(&"ab-".repeat(60));
        assert!(long.len() <= MAX_SLUG_LEN && !long.ends_with('-'), "{long}");
    }

    #[test]
    fn unique_slug_adds_a_counter_and_stays_short() {
        let taken = ["a", "a-2", "a-3"];
        assert_eq!(unique_slug("b", |c| taken.contains(&c)), "b");
        assert_eq!(unique_slug("a", |c| taken.contains(&c)), "a-4");
        let base = "x".repeat(MAX_SLUG_LEN);
        let next = unique_slug(&base, |c| c == base);
        assert_eq!(next.len(), MAX_SLUG_LEN);
        assert!(next.ends_with("-2"));
    }

    #[test]
    fn reserved_windows_names() {
        for name in [
            "con",
            "CON",
            "Nul",
            "aux.txt",
            "COM1",
            "lpt0",
            "com9.gscript",
            "PRN ",
        ] {
            assert!(is_reserved_windows_name(name), "{name}");
        }
        for name in ["cons", "com", "com10", "lpt", "null", "a.con", "comet"] {
            assert!(!is_reserved_windows_name(name), "{name}");
        }
    }

    #[test]
    fn folder_name_table() {
        let cases = [
            ("Pick and place", "Pick and place"),
            ("  Dự án gắp thả  ", "Dự án gắp thả"),
            ("a/b\\c:d*e?f\"g<h>i|j", "a-b-c-d-e-f-g-h-i-j"),
            ("trailing dots...", "trailing dots"),
            ("tab\there", "tab-here"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("???", "Project"),
            ("..", "Project"),
            ("", "Project"),
        ];
        for (input, expected) in cases {
            assert_eq!(
                safe_folder_name(input),
                expected,
                "safe_folder_name({input:?})"
            );
        }
        assert_eq!(
            safe_folder_name(&"é".repeat(200)).chars().count(),
            MAX_FOLDER_NAME_LEN
        );
    }

    #[test]
    fn timestamps_for_file_names() {
        assert_eq!(timestamp_compact(0), "19700101-000000");
        assert_eq!(timestamp_compact(951_782_400_000), "20000229-000000");
        assert_eq!(timestamp_compact(1_700_000_000_999), "20231114-221320");
        assert_eq!(timestamp_compact(4_102_444_799_000), "20991231-235959");
    }

    #[test]
    fn case_insensitive_lookup_and_empty_folder_check() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("Demo")).unwrap();
        assert!(find_case_insensitive(dir.path(), "demo").is_some());
        assert!(find_case_insensitive(dir.path(), "DEMO").is_some());
        assert!(find_case_insensitive(dir.path(), "other").is_none());
        assert!(dir_is_empty(&dir.path().join("Demo")).unwrap());
        fs::write(dir.path().join("Demo").join(".DS_Store"), b"").unwrap();
        assert!(dir_is_empty(&dir.path().join("Demo")).unwrap());
        fs::write(dir.path().join("Demo").join("a.txt"), b"").unwrap();
        assert!(!dir_is_empty(&dir.path().join("Demo")).unwrap());
    }
}
