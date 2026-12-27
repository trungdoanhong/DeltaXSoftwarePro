//! A point and all programs using it are one project edit.
use super::*;

impl ProjectStore {
    /// Serialize against program saves, loads and project switches. The caller supplies the
    /// language-specific rewrite. Variable writers remain free during file I/O, so recheck
    /// the source and destination under the state lock before publishing any events.
    pub fn rename_point(
        &self,
        old: &str,
        new: &str,
        updated_at: u64,
        point: Point3,
        rewrite: impl Fn(&str, &str, &str) -> Result<String>,
    ) -> Result<usize> {
        let shared = &self.shared;
        let _ops = shared.ops.lock();
        if normalize_var_name(new)? != new
            || old == new
            || ![
                Some(point.x),
                Some(point.y),
                Some(point.z),
                point.w,
                point.u,
                point.v,
            ]
            .into_iter()
            .flatten()
            .all(f64::is_finite)
        {
            return Err(fsio::invalid("Invalid point edit"));
        }
        let validate = |st: &State| -> Result<()> {
            if !st.vars.get(old).is_some_and(|e| {
                e.updated_at == updated_at && matches!(e.value, VarValue::Point3(_))
            }) {
                return Err(Error::new(
                    ErrorCode::Conflict,
                    format!("Point {old} changed. Reopen the editor."),
                ));
            }
            let dest = new.to_ascii_lowercase();
            if st.vars.keys().any(|key| {
                let k = key.to_ascii_lowercase();
                key != old
                    && (k == dest
                        || k.starts_with(&format!("{dest}."))
                        || dest.starts_with(&format!("{k}.")))
            }) || new.starts_with(&format!("{old}."))
                || old.starts_with(&format!("{new}."))
            {
                return Err(Error::new(
                    ErrorCode::Conflict,
                    format!("Point name {new} conflicts with a variable."),
                ));
            }
            Ok(())
        };
        let (dir, ids) = {
            let st = shared.state.lock();
            validate(&st)?;
            (
                st.dir.clone(),
                st.programs.keys().cloned().collect::<Vec<_>>(),
            )
        };
        let mut edits = Vec::new();
        for id in ids {
            let path = program_path(&dir, &id);
            let source = fs::read_to_string(&path).map_err(|e| fsio::io_error(&path, e))?;
            let next = rewrite(&source, old, new)?;
            if next != source {
                edits.push((id, path, source, next));
            }
        }
        let mut vars = {
            let st = shared.state.lock();
            validate(&st)?;
            st.vars.clone()
        };
        let original = variable_bytes(&vars)?;
        let mut entry = vars[old].clone();
        entry.name = new.to_owned();
        entry.persistent = true;
        entry.updated_at = now_ms();
        entry.value = VarValue::Point3(point);
        vars.insert(new.to_owned(), entry.clone());
        // A power cut between program writes must leave both spellings resolvable.
        let both = variable_bytes(&vars)?;
        vars.remove(old);
        let final_vars = variable_bytes(&vars)?;
        let variables = dir.join(VARIABLES_FILE);
        let backup = dir
            .join(TRASH_DIR)
            .join(format!("point-{}-{}", now_ms(), std::process::id()));
        fs::create_dir_all(&backup).map_err(|e| fsio::io_error(&backup, e))?;
        fsio::write_bytes(&backup.join(VARIABLES_FILE), &original)?;
        for (id, _, source, _) in &edits {
            fsio::write_bytes(&backup.join(program_file_name(id)), source.as_bytes())?;
        }
        let mut written = 0;
        fsio::write_bytes(&variables, &both)?;
        let result = (|| -> Result<()> {
            for (_, path, source, next) in &edits {
                if fs::read(path).map_err(|e| fsio::io_error(path, e))? != source.as_bytes() {
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        "Program changed during rename",
                    ));
                }
                fsio::write_bytes(path, next.as_bytes())?;
                written += 1;
            }
            fsio::write_bytes(&variables, &final_vars)?;
            let mut st = shared.state.lock();
            validate(&st)?;
            st.vars.remove(old);
            st.vars.insert(new.to_owned(), entry.clone());
            shared.var_changed(&mut st, old, None);
            shared.var_changed(&mut st, new, Some(entry));
            let now = now_ms();
            for (id, _, _, _) in &edits {
                let record = st.programs.get_mut(id).expect("program under ops lock");
                record.revision += 1;
                record.updated_at = now;
                record.check = None;
                shared.bus.emit(CoreEvent::Program {
                    program: record.meta(id),
                });
            }
            shared.point_moved(&mut st, old, Writer::Anyone);
            shared.point_moved(&mut st, new, Writer::Anyone);
            st.touch(now);
            st.dirty.programs |= !edits.is_empty();
            Ok(())
        })();
        if let Err(error) = result {
            fsio::write_bytes(&variables, &both)?;
            for (_, path, source, _) in edits[..written].iter().rev() {
                fsio::write_bytes(path, source.as_bytes())?;
            }
            fsio::write_bytes(&variables, &original)?;
            return Err(error);
        }
        shared.schedule_files();
        Ok(edits.len())
    }
}
