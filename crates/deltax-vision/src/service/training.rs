//! Teach parts, inspection checks and examples for the classifier.

use super::*;

impl VisionService {
    /// What the sample inside `sample` would be as a part of `job`, on the picture the user
    /// is looking at (the last one of the job's camera).
    pub fn teach(
        &self,
        job: &str,
        sample: TeachBox,
        tool: Option<[f64; 2]>,
    ) -> Result<TeachProposal> {
        let found = self.job(job)?;
        if found.detector.is_some() {
            return Err(Error::invalid(format!(
                "The parts of vision job \"{}\" are found by its external detector: add a part for each type the detector reports instead of drawing a sample.",
                found.name
            )));
        }
        if found.bin.is_some() {
            return Err(Error::invalid(format!(
                "The parts of vision job \"{}\" are in a bin: give the size of a part's top in step Parts instead of drawing a sample.",
                found.name
            )));
        }
        let seen = found
            .camera
            .as_ref()
            .and_then(|camera| self.last.lock().get(camera).cloned());
        let (job, shot) = match seen {
            Some(shot) => (found, shot),
            None => {
                let (job, _, shot) = self.shoot(job, tool)?;
                (job, shot)
            }
        };
        let mut proposal = teach::propose(&shot.frame, &job, sample)?;
        // On a calibrated camera the size is measured in mm where the sample lies, and the
        // parts in the picture are counted as detection will compare them: in mm. A part
        // found by its outline is found the same way with or without.
        let by_look = !matches!(proposal.part.finder, Finder::Shape { .. });
        if let Some(mapping) = job
            .camera
            .as_deref()
            .and_then(|camera| self.fit_for(camera, &shot.frame))
        {
            let scale = detect::job_scale(&shot.frame, &job);
            proposal.part.size_mm = detect::part_mm(&proposal.part, scale, &mapping);
            if !by_look {
                return Ok(proposal);
            }
            let window = detect::Window::of(&shot.frame, job.region.as_ref(), scale);
            proposal.found = detect::find_part(
                &detect::prepared(&shot.frame, &job, scale, None),
                &proposal.part,
                window,
                scale,
                Some(&mapping),
                job.light.backlight,
            )
            .iter()
            .filter(|f| f.unclear.is_none())
            .count() as u32;
            if proposal.found == 0 {
                proposal.quality = TeachQuality::Poor;
            }
        }
        Ok(proposal)
    }

    /// Learn good parts into check `check` of part `part` (a check learned from good parts),
    /// on the picture the user is looking at: the part found nearest `at` (frame pixels),
    /// or every part found whole when `at` is `None`. The job is saved with what was learned.
    pub fn learn_check(
        &self,
        job: &str,
        part: u32,
        check: u32,
        at: Option<[f64; 2]>,
    ) -> Result<VisionJob> {
        let mut found = self.job(job)?;
        let seen = found
            .camera
            .as_ref()
            .and_then(|camera| self.last.lock().get(camera).cloned());
        let shot = match seen {
            Some(shot) => shot,
            None => self.shoot(job, None)?.2,
        };
        let frame = &shot.frame;
        let index = found
            .parts
            .iter()
            .position(|p| p.id == part)
            .ok_or_else(|| {
                Error::not_found(format!("part {part} of vision job \"{}\"", found.name))
            })?;
        let target = &found.parts[index];
        let (Finder::Shape { min_score }, Some(model)) = (&target.finder, &target.model) else {
            return Err(Error::invalid(format!(
                "Part \"{}\" is not found by its shape: teach it by its outline to learn its good parts.",
                target.name
            )));
        };
        let scale = detect::job_scale(frame, &found);
        let window = detect::Window::of(frame, found.region.as_ref(), scale);
        let prepared = shape::Prepared::new(model, model.pixel * scale)?;
        let mut matches: Vec<shape::Match> = shape::search(frame, window, &prepared, *min_score)
            .into_iter()
            .filter(|m| !m.cut)
            .collect();
        if let Some([u, v]) = at {
            let reach = (target.width.hypot(target.length) / 2.0 * scale).max(8.0);
            matches.retain(|m| (m.u - u).hypot(m.v - v) <= reach);
            matches.sort_by(|a, b| {
                (a.u - u)
                    .hypot(a.v - v)
                    .total_cmp(&(b.u - u).hypot(b.v - v))
            });
            matches.truncate(1);
            if matches.is_empty() {
                return Err(Error::invalid(format!(
                    "No \"{}\" was found there: click the middle of a good one found whole on the picture.",
                    target.name
                )));
            }
        }
        let poses: Vec<inspect::Pose> = matches
            .iter()
            .map(|m| inspect::Pose::new(m, model, scale))
            .collect();
        let picture = shape::Gray::of(frame, detect::Window::whole(frame));
        let look = inspect::learn(target, check, &picture, &poses)?;
        if let Some(CheckKind::Learned { look: kept, .. }) = found.parts[index]
            .checks
            .iter_mut()
            .find(|c| c.id == check)
            .map(|c| &mut c.kind)
        {
            *kept = Some(look);
        }
        self.save_job(found)
    }

    /// Name the part of kind `part` found at `at` (frame pixels of the picture the user is
    /// looking at) as an example of `kind` (a new kind is added to the part's kinds). The
    /// kinds are to be trained again.
    pub fn add_kind_example(
        &self,
        job: &str,
        part: u32,
        kind: &str,
        at: [f64; 2],
    ) -> Result<VisionJob> {
        let kind = kind.trim();
        if kind.is_empty() {
            return Err(Error::invalid("Give the kind a name."));
        }
        let mut found = self.job(job)?;
        let seen = found
            .camera
            .as_ref()
            .and_then(|camera| self.last.lock().get(camera).cloned());
        let shot = match seen {
            Some(shot) => shot,
            None => self.shoot(job, None)?.2,
        };
        let index = found
            .parts
            .iter()
            .position(|p| p.id == part)
            .ok_or_else(|| {
                Error::not_found(format!("part {part} of vision job \"{}\"", found.name))
            })?;
        // The parts as found, before any kind is given them.
        let mut plain = found.clone();
        for p in &mut plain.parts {
            p.kinds = None;
        }
        let (parts, _) = self.locate(&shot, &plain, None, false)?;
        let target = &found.parts[index];
        let reach = |f: &FoundPart| f.width.max(f.length) / 2.0 + 8.0;
        let picked = parts
            .iter()
            .filter(|f| f.part == part && f.unclear.is_none())
            .map(|f| (f, (f.u - at[0]).hypot(f.v - at[1])))
            .filter(|(f, d)| *d <= reach(f))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(f, _)| f)
            .ok_or_else(|| {
                Error::invalid(format!(
                    "No \"{}\" was found whole there: click the middle of one found on the picture.",
                    target.name
                ))
            })?;
        let (centre, radius) = kind_circle(picked);
        let kinds = found.parts[index]
            .kinds
            .get_or_insert_with(PartKinds::default);
        let name = match kinds.names.iter().find(|n| n.eq_ignore_ascii_case(kind)) {
            Some(name) => name.clone(),
            None if kinds.names.len() >= MAX_KINDS => {
                return Err(Error::invalid(format!(
                    "A part is sorted into at most {MAX_KINDS} kinds."
                )))
            }
            None => {
                kinds.names.push(kind.to_string());
                kind.to_string()
            }
        };
        if kinds.min_agree == 0.0 {
            kinds.min_agree = 0.66;
        }
        kinds
            .samples
            .push(crate::kinds::example(&name, &shot.frame, centre, radius));
        kinds.trained = None;
        self.save_job(found)
    }

    /// Measure the examples of the kinds of `part` against each other (training): from then
    /// on the parts found are given their kind. The result says the share of examples the
    /// others put in another kind.
    pub fn train_kinds(&self, job: &str, part: u32) -> Result<VisionJob> {
        let mut found = self.job(job)?;
        let target = found
            .parts
            .iter_mut()
            .find(|p| p.id == part)
            .ok_or_else(|| Error::not_found(format!("part {part} of vision job \"{job}\"")))?;
        let name = target.name.clone();
        let kinds = target.kinds.as_mut().ok_or_else(|| {
            Error::invalid(format!(
                "Part \"{name}\" has no kinds yet: name examples on the picture first."
            ))
        })?;
        kinds.trained = Some(crate::kinds::train(kinds, now_ms()).map_err(Error::invalid)?);
        self.save_job(found)
    }
}

/// The middle of a part found and how far it reaches, frame pixels: what its kind is
/// read from.
pub(super) fn kind_circle(f: &FoundPart) -> ([f64; 2], f64) {
    (
        f.box_centre.unwrap_or([f.u, f.v]),
        f.width.max(f.length) / 2.0,
    )
}

/// Sort the parts found into their kinds (parts with trained kinds only); a part whose kind
/// is not sure is unclear.
pub(super) fn sort_kinds(frame: &Frame, job: &VisionJob, found: &mut [FoundPart]) {
    for f in found.iter_mut().filter(|f| f.unclear.is_none()) {
        let Some(kinds) = job
            .parts
            .iter()
            .find(|p| p.id == f.part)
            .and_then(|p| p.kinds.as_ref())
        else {
            continue;
        };
        let Some(model) = &kinds.trained else {
            continue;
        };
        let (centre, radius) = kind_circle(f);
        let features = crate::kinds::describe(frame, centre, radius);
        let Some(verdict) = crate::kinds::classify(kinds, model, &features) else {
            continue;
        };
        f.kind_score = Some(verdict.score);
        if !verdict.known || verdict.score < kinds.min_agree {
            f.unclear = Some(Unclear::Kind);
        }
        f.kind = Some(verdict.kind);
    }
}
