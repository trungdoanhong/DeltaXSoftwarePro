//! A project as one file (`<name>.dxproject`, a zip of its folder): to carry it to another
//! computer or send it to a colleague.
//!
//! The file holds the folder as it is on disk, under the folder's name, without its
//! `.trash` folder and hidden files. Opening it unpacks it next to the other projects, under
//! a name no other folder there has.

use deltax_contract::{Error, Result};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Extension of a project file, without the dot.
pub const PROJECT_FILE_EXTENSION: &str = "dxproject";
/// A project file whose content unpacks to more than this is refused (programs, pictures of
/// a few vision jobs and their settings stay far below).
const MAX_UNPACKED_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;
const PROJECT_FILE: &str = "project.json";

/// Write the project folder `dir` to `dest` as one file. The caller saves pending changes
/// first.
pub fn export_project(dir: &Path, dest: &Path) -> Result<()> {
    if !dir.join(PROJECT_FILE).is_file() {
        return Err(Error::not_found(format!(
            "project folder {}",
            dir.display()
        )));
    }
    let root = dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| Error::invalid(format!("{} has no folder name", dir.display())))?
        .to_string();
    if dest.starts_with(dir) {
        return Err(Error::invalid(
            "Save the project file outside the project's own folder.",
        ));
    }
    let mut files = Vec::new();
    collect(dir, Path::new(""), &mut files).map_err(|e| io_error(dir, e))?;

    // Written next to `dest` first: a failed export never leaves half a file under its name.
    let partial = dest.with_extension(format!("{PROJECT_FILE_EXTENSION}.partial"));
    let written = (|| -> io::Result<()> {
        let mut zip = ZipWriter::new(File::create(&partial)?);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o644);
        zip.add_directory(format!("{root}/"), options)?;
        for relative in &files {
            let name = format!("{root}/{}", slash_path(relative));
            let source = dir.join(relative);
            if source.is_dir() {
                zip.add_directory(format!("{name}/"), options)?;
            } else {
                zip.start_file(name, options)?;
                io::copy(&mut File::open(&source)?, &mut zip)?;
            }
        }
        zip.finish()?.flush()
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&partial);
        return Err(io_error(dest, e));
    }
    fs::rename(&partial, dest).map_err(|e| {
        let _ = fs::remove_file(&partial);
        io_error(dest, e)
    })
}

/// Unpack a project file into a new folder inside `projects_dir`; returns that folder.
/// The folder takes the project's folder name, with ` (2)`, ` (3)` … when it is taken.
pub fn unpack_project(file: &Path, projects_dir: &Path) -> Result<PathBuf> {
    let not_a_project = || {
        Error::invalid(format!(
            "{} is not a Delta X Software Pro project file.",
            file.display()
        ))
    };
    let mut zip = ZipArchive::new(File::open(file).map_err(|e| io_error(file, e))?)
        .map_err(|_| not_a_project())?;
    if zip.len() > MAX_ENTRIES {
        return Err(not_a_project());
    }

    // Every entry lies in one top folder that holds project.json.
    let mut entries = Vec::with_capacity(zip.len());
    let mut root: Option<String> = None;
    let mut total = 0u64;
    let mut has_project = false;
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|_| not_a_project())?;
        let path = entry.enclosed_name().ok_or_else(not_a_project)?;
        let mut parts = path.components();
        let Some(Component::Normal(top)) = parts.next() else {
            return Err(not_a_project());
        };
        let top = top.to_str().ok_or_else(not_a_project)?.to_string();
        if root.get_or_insert_with(|| top.clone()) != &top {
            return Err(not_a_project());
        }
        let inner: PathBuf = parts.collect();
        if inner.as_os_str().is_empty() {
            continue;
        }
        if inner == Path::new(PROJECT_FILE) {
            has_project = true;
        }
        total = total.saturating_add(entry.size());
        entries.push((index, inner, entry.is_dir()));
    }
    let root = root.ok_or_else(not_a_project)?;
    if !has_project {
        return Err(not_a_project());
    }
    if total > MAX_UNPACKED_BYTES {
        return Err(Error::invalid(format!(
            "{} unpacks to more than 2 GB.",
            file.display()
        )));
    }

    fs::create_dir_all(projects_dir).map_err(|e| io_error(projects_dir, e))?;
    let target = free_folder(projects_dir, &root);
    // Unpacked in a hidden folder first: a broken file never leaves half a project behind.
    let staging = projects_dir.join(format!(
        ".unpacking-{}-{}",
        std::process::id(),
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project")
    ));
    let _ = fs::remove_dir_all(&staging);
    let unpacked = (|| -> io::Result<()> {
        fs::create_dir_all(&staging)?;
        for (index, inner, is_dir) in &entries {
            let out = staging.join(inner);
            if *is_dir {
                fs::create_dir_all(&out)?;
                continue;
            }
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut entry = zip.by_index(*index).map_err(io::Error::other)?;
            let size = entry.size();
            let mut file = File::create(&out)?;
            // Never more than the entry says it holds.
            io::copy(&mut (&mut entry).take(size), &mut file)?;
        }
        Ok(())
    })();
    match unpacked.and_then(|()| fs::rename(&staging, &target)) {
        Ok(()) => Ok(target),
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            Err(io_error(file, e))
        }
    }
}

/// `name`, else `name (2)`, `name (3)` … : the first that does not exist in `dir`.
fn free_folder(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{name} ({n})")))
        .find(|p| !p.exists())
        .expect("some number is free")
}

/// Files and folders under `dir/relative`, parents before children, sorted by name; skips
/// the trash and hidden entries.
fn collect(dir: &Path, relative: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut names: Vec<_> = fs::read_dir(dir.join(relative))?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name())
        .filter(|n| !n.to_string_lossy().starts_with('.'))
        .collect();
    names.sort();
    for name in names {
        let path = relative.join(&name);
        let full = dir.join(&path);
        if full.is_symlink() {
            continue;
        }
        out.push(path.clone());
        if full.is_dir() {
            collect(dir, &path, out)?;
        }
    }
    Ok(())
}

fn slash_path(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn io_error(path: &Path, e: io::Error) -> Error {
    Error::internal(format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn a_project_goes_through_a_file_and_comes_back_the_same() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("Belt cell");
        write(&project.join("project.json"), "{\"name\":\"Belt cell\"}\n");
        write(&project.join("devices.json"), "[]\n");
        write(&project.join("programs/gắp.gscript"), "G28\n");
        write(&project.join("programs/programs.json"), "{}\n");
        write(&project.join(".trash/old.gscript"), "old\n");
        write(&project.join(".DS_Store"), "x");
        let file = tmp.path().join("Belt cell.dxproject");
        export_project(&project, &file).unwrap();

        let elsewhere = tmp.path().join("other computer");
        let opened = unpack_project(&file, &elsewhere).unwrap();
        assert_eq!(opened, elsewhere.join("Belt cell"));
        let read = |p: &str| fs::read_to_string(opened.join(p)).unwrap();
        assert_eq!(read("project.json"), "{\"name\":\"Belt cell\"}\n");
        assert_eq!(read("programs/gắp.gscript"), "G28\n");
        assert!(!opened.join(".trash").exists());
        assert!(!opened.join(".DS_Store").exists());

        // Opened twice: a second folder, the first one untouched.
        let again = unpack_project(&file, &elsewhere).unwrap();
        assert_eq!(again, elsewhere.join("Belt cell (2)"));
        assert_eq!(
            fs::read_dir(&elsewhere).unwrap().count(),
            2,
            "no staging folder left behind"
        );
    }

    #[test]
    fn a_file_that_is_not_a_project_is_refused_and_leaves_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("notes.dxproject");
        {
            let mut zip = ZipWriter::new(File::create(&file).unwrap());
            zip.start_file("notes/readme.txt", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"hello").unwrap();
            zip.finish().unwrap();
        }
        let into = tmp.path().join("projects");
        assert!(unpack_project(&file, &into).is_err());
        fs::write(tmp.path().join("plain.dxproject"), "not a zip").unwrap();
        assert!(unpack_project(&tmp.path().join("plain.dxproject"), &into).is_err());
        assert!(!into.exists() || fs::read_dir(&into).unwrap().count() == 0);
    }

    #[test]
    fn a_file_cannot_write_outside_its_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("evil.dxproject");
        {
            let mut zip = ZipWriter::new(File::create(&file).unwrap());
            let options = SimpleFileOptions::default();
            zip.start_file("p/project.json", options).unwrap();
            zip.write_all(b"{}").unwrap();
            zip.start_file("p/../../escaped.txt", options).unwrap();
            zip.write_all(b"x").unwrap();
            zip.finish().unwrap();
        }
        assert!(unpack_project(&file, &tmp.path().join("projects")).is_err());
        assert!(!tmp.path().join("escaped.txt").exists());
    }

    #[test]
    fn the_file_is_not_saved_inside_the_project() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("P");
        write(&project.join("project.json"), "{}");
        assert!(export_project(&project, &project.join("P.dxproject")).is_err());
    }
}
