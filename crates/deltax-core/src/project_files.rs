//! What the app says about its files: the ones that are damaged and the ones that cannot be
//! saved, from one place, whatever part of the app they belong to.
use super::*;
use deltax_contract::files;

impl Engine {
    /// Files of the project and of the app that are damaged (until someone has seen it) or
    /// whose last save failed (until saving works).
    pub fn file_problems(&self) -> Vec<FileProblem> {
        let project = PathBuf::from(self.project.info().path);
        let mut problems: Vec<FileProblem> = self
            .project
            .not_saved()
            .into_iter()
            .chain(self.production.not_saved())
            .map(|(path, reason)| FileProblem {
                id: path.display().to_string(),
                file: file_name(&path),
                state: FileState::NotSaved { reason },
            })
            .collect();
        let folders = [
            project.clone(),
            project.join("programs"),
            project.join("plugins"),
            self.data_dir.clone(),
        ];
        for (file, copy) in folders.iter().flat_map(|dir| files::kept_aside(dir)) {
            problems.push(FileProblem {
                id: copy.display().to_string(),
                file,
                state: FileState::Damaged {
                    kept_as: file_name(&copy),
                },
            });
        }
        problems
    }

    /// Someone has seen that a file was damaged: it leaves the list, the copy stays.
    pub fn file_problem_seen(&self, id: &str, origin: CommandOrigin) -> Result<()> {
        Self::ensure_in_app(&origin, "put a message about a damaged file away")?;
        // Only what is on the list: the id is a path.
        let listed = self
            .file_problems()
            .into_iter()
            .any(|p| p.id == id && matches!(p.state, FileState::Damaged { .. }));
        if !listed {
            return Err(Error::not_found("that message about a file"));
        }
        files::seen(Path::new(id))?;
        self.bus.emit(CoreEvent::Files {});
        Ok(())
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
