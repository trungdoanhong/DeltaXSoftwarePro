//! Job edits and validation of the saved inspection and picking recipes.

use super::*;

impl VisionService {
    /// Create a job (empty `id`) or replace one.
    pub fn save_job(&self, mut job: VisionJob) -> Result<VisionJob> {
        job.name = job.name.trim().to_string();
        if job.name.is_empty() {
            return Err(Error::invalid("Give the job a name."));
        }
        job.output.list = job.output.list.trim().to_string();
        let list_ok = !job.output.list.is_empty()
            && job
                .output
                .list
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !list_ok {
            return Err(Error::invalid(
                "The list name can only have letters, digits and _ (programs read it as #VisionLists.<name>).",
            ));
        }
        if let Some(belt) = &job.belt {
            check_pictures(belt.pictures, job.camera.as_deref())?;
        }
        check_bin(&mut job)?;
        check_more_cameras(&mut job)?;
        let mut seen = Vec::new();
        let mut classes = Vec::new();
        if let Some(Detector::External(detector)) = &mut job.detector {
            detector.timeout_ms = detector.timeout_ms.clamp(100, 60_000);
            detector.min_confidence = if detector.min_confidence.is_finite() {
                detector.min_confidence.clamp(0.0, 1.0)
            } else {
                0.5
            };
            detector.max_image_width = detector.max_image_width.map(|w| w.max(64));
            detector.url = match detector.url.as_deref().map(str::trim) {
                None | Some("") => None,
                Some(url) => Some(
                    crate::http::Url::parse(url)
                        .map_err(|why| Error::invalid(format!("The detector's address {why}.")))?
                        .to_string(),
                ),
            };
        }
        for part in &mut job.parts {
            if part.id == 0 || seen.contains(&part.id) {
                return Err(Error::invalid("Every part needs its own number above 0."));
            }
            seen.push(part.id);
            crate::inspect::validate(part)?;
            check_kinds(part)?;
            match (part.finder.clone(), job.detector.is_some()) {
                (Finder::External { class }, true) => {
                    if part.enabled && classes.contains(&class) {
                        return Err(Error::invalid(format!(
                            "Two parts use type {class} of the external detector: give each part its own type."
                        )));
                    }
                    classes.push(class);
                    // The detector finds them; sizes are optional.
                    part.width = part.width.max(0.0);
                    part.length = part.length.max(0.0);
                    if part.width > part.length {
                        std::mem::swap(&mut part.width, &mut part.length);
                    }
                    part.tolerance = part.tolerance.clamp(0.02, 0.95);
                    continue;
                }
                (Finder::External { .. }, false) => {
                    return Err(Error::invalid(format!(
                        "Part \"{}\" is found by an external detector, but the job has none. Choose \"External detector\" for the job, or find the part by colour or brightness.",
                        part.name
                    )));
                }
                (_, true) => {
                    return Err(Error::invalid(format!(
                        "Part \"{}\" is found by colour, brightness or its shape, but the job's parts are found by its external detector. A job finds its parts one way: make a second job on the same camera for the other way.",
                        part.name
                    )));
                }
                (Finder::Shape { min_score }, false) => {
                    let Some(model) = &part.model else {
                        return Err(Error::invalid(format!(
                            "Part \"{}\" is found by its shape but has no outline: draw a box around one to teach it.",
                            part.name
                        )));
                    };
                    crate::shape::Prepared::new(model, model.pixel).map_err(|e| {
                        Error::invalid(format!("Part \"{}\": {}.", part.name, e.message))
                    })?;
                    let min_score = if min_score.is_finite() {
                        min_score
                    } else {
                        0.7
                    };
                    part.finder = Finder::Shape {
                        min_score: min_score.clamp(0.3, 0.99),
                    };
                }
                (Finder::Top, false) => {
                    let Some([w, l]) = part.size_mm.filter(|[w, l]| *w > 0.0 && *l > 0.0) else {
                        return Err(Error::invalid(format!(
                            "Part \"{}\" is found on top of a pile: give the size of its top in mm.",
                            part.name
                        )));
                    };
                    if job.bin.is_none() {
                        return Err(Error::invalid(format!(
                            "Part \"{}\" is found on top of a pile, but the job has no bin.",
                            part.name
                        )));
                    }
                    let (w, l) = (w.min(l), w.max(l));
                    part.size_mm = Some([w, l]);
                    part.width = w;
                    part.length = l;
                    part.tolerance = part.tolerance.clamp(0.02, 0.95);
                    continue;
                }
                (_, false) if job.bin.is_some() => {
                    return Err(Error::invalid(format!(
                        "Part \"{}\": the parts of a bin job are found on top of the pile, by the size of their top.",
                        part.name
                    )));
                }
                (Finder::Code { .. } | Finder::Text { .. }, false) => {
                    // A code or a line of text is read whatever its size.
                    part.width = part.width.max(0.0);
                    part.length = part.length.max(0.0);
                    continue;
                }
                (_, false) => {}
            }
            if !(part.width > 0.0 && part.length > 0.0) {
                return Err(Error::invalid(format!(
                    "Part \"{}\" has no size.",
                    part.name
                )));
            }
            if part.width > part.length {
                std::mem::swap(&mut part.width, &mut part.length);
            }
            part.tolerance = part.tolerance.clamp(0.02, 0.95);
        }
        let mut inner = self.inner.lock();
        let clash = inner
            .stored
            .jobs
            .iter()
            .any(|other| other.id != job.id && other.name.eq_ignore_ascii_case(&job.name));
        if clash {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!("There is already a job named \"{}\".", job.name),
            ));
        }
        if job.id.is_empty() {
            let Stored { jobs, last_job, .. } = &mut inner.stored;
            job.id = next_id("job", last_job, |id| jobs.iter().any(|j| j.id == id));
            job.revision = inner.stored.next_revision();
            inner.stored.jobs.push(job.clone());
        } else {
            let at = inner.stored.jobs.iter().position(|j| j.id == job.id);
            let at = at.ok_or_else(|| Error::not_found(format!("vision job {}", job.id)))?;
            let slot = &inner.stored.jobs[at];
            if slot.revision != job.revision {
                return Err(Error::stale(
                    format!("vision job \"{}\"", slot.name),
                    slot.revision,
                    job.revision,
                ));
            }
            // Another camera means another picture: sizes start again from its first one.
            if slot.camera != job.camera && slot.image_size == job.image_size {
                job.image_size = None;
            }
            if *slot == job {
                return Ok(job);
            }
            job.revision = inner.stored.next_revision();
            inner.stored.jobs[at] = job.clone();
        }
        self.keep(&inner)?;
        drop(inner);
        self.launch_detectors();
        Ok(job)
    }

    pub fn delete_job(&self, id: &str) -> Result<()> {
        let mut inner = self.inner.lock();
        let before = inner.stored.jobs.len();
        inner.stored.jobs.retain(|j| j.id != id);
        if inner.stored.jobs.len() == before {
            return Err(Error::not_found(format!("vision job {id}")));
        }
        self.keep(&inner)?;
        drop(inner);
        self.launch_detectors();
        Ok(())
    }

    /// Every job, in the order the Vision panel lists them.
    pub fn jobs(&self) -> Vec<VisionJob> {
        self.inner.lock().stored.jobs.clone()
    }

    /// A job by id, or by name (how programs call it), whatever the case.
    pub fn job(&self, job: &str) -> Result<VisionJob> {
        let inner = self.inner.lock();
        inner
            .stored
            .jobs
            .iter()
            .find(|j| j.id == job)
            .or_else(|| {
                inner
                    .stored
                    .jobs
                    .iter()
                    .find(|j| j.name.eq_ignore_ascii_case(job.trim()))
            })
            .cloned()
            .ok_or_else(|| Error::not_found(format!("vision job \"{job}\"")))
    }
}

/// A part's kinds: named once each, examples only of those kinds, the training kept only
/// while the examples are those it was trained on.
fn check_kinds(part: &mut VisionPart) -> Result<()> {
    let Some(kinds) = &mut part.kinds else {
        return Ok(());
    };
    if matches!(
        part.finder,
        Finder::Code { .. } | Finder::Text { .. } | Finder::Top
    ) {
        return Err(Error::invalid(format!(
            "Part \"{}\" is a code, a line of text or a part in a bin: it is not sorted into kinds.",
            part.name
        )));
    }
    let mut names: Vec<String> = Vec::new();
    for name in kinds.names.iter().map(|n| n.trim()) {
        if !name.is_empty() && !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            names.push(name.to_string());
        }
    }
    if names.len() > MAX_KINDS {
        return Err(Error::invalid(format!(
            "A part is sorted into at most {MAX_KINDS} kinds."
        )));
    }
    let before = kinds.samples.len();
    kinds.samples.retain_mut(|s| {
        match names.iter().find(|n| n.eq_ignore_ascii_case(s.kind.trim())) {
            Some(name) => {
                s.kind = name.clone();
                true
            }
            None => false,
        }
    });
    let stale = kinds.trained.as_ref().is_some_and(|m| {
        m.samples as usize != kinds.samples.len() || before != kinds.samples.len()
    });
    if stale {
        kinds.trained = None;
    }
    kinds.min_agree = if kinds.min_agree.is_finite() {
        kinds.min_agree.clamp(0.5, 1.0)
    } else {
        0.66
    };
    kinds.names = names;
    if kinds.names.is_empty() {
        part.kinds = None;
    }
    Ok(())
}

/// A job's other cameras: named once each, not its own camera, not too many, and only
/// for parts that stay put (a belt follows one camera's pictures; a bin is one depth camera).
fn check_more_cameras(job: &mut VisionJob) -> Result<()> {
    let mut cameras: Vec<String> = Vec::new();
    for camera in job.more_cameras.iter().map(|c| c.trim()) {
        if camera.is_empty()
            || job.camera.as_deref() == Some(camera)
            || cameras.iter().any(|c| c == camera)
        {
            continue;
        }
        cameras.push(camera.to_string());
    }
    job.more_cameras = cameras;
    if job.more_cameras.is_empty() {
        return Ok(());
    }
    if job.more_cameras.len() > MAX_MORE_CAMERAS {
        return Err(Error::invalid(format!(
            "A job takes at most {MAX_MORE_CAMERAS} more cameras."
        )));
    }
    if job.belt.is_some() {
        return Err(Error::invalid(
            "A job on a belt follows the pictures of one camera: make one job for each camera. Give both the same encoder or belt speed: a part both cameras see is then handed out once.",
        ));
    }
    if job.bin.is_some() || job.more_cameras.iter().any(|c| is_depth_camera(c)) {
        return Err(Error::invalid(
            "Picking from a bin uses one depth camera: more cameras are for pictures.",
        ));
    }
    Ok(())
}

/// The four inner corners of a bin, robot mm, in order around it.
pub(super) fn bin_corners(pick: &BinPick) -> [[f64; 2]; 4] {
    let (s, c) = pick.angle.to_radians().sin_cos();
    let (hl, hw) = (pick.length / 2.0, pick.width / 2.0);
    let at = |a: f64, w: f64| [pick.x + a * c - w * s, pick.y + a * s + w * c];
    [at(-hl, -hw), at(hl, -hw), at(hl, hw), at(-hl, hw)]
}

/// Refuse a bin that cannot be, and fit the depth camera's place from the points touched.
fn check_bin(job: &mut VisionJob) -> Result<()> {
    let Some(pick) = job.bin.as_mut() else {
        return Ok(());
    };
    if job.detector.is_some() || job.belt.is_some() {
        return Err(Error::invalid(
            "A bin job finds its parts on the depth picture itself: it has no external detector and no belt.",
        ));
    }
    if let Some(camera) = job.camera.as_deref().filter(|c| !c.is_empty()) {
        if !is_depth_camera(camera) {
            return Err(Error::invalid(
                "Picking from a bin needs a depth camera: the practice bin, a depth picture file or a 3D camera (step Image).",
            ));
        }
        if camera.starts_with("depth:") && pick.lens.is_none() {
            return Err(Error::invalid(
                "A depth picture file needs the depth camera's lens: fx, fy, cx and cy (pixels) and the mm in one unit.",
            ));
        }
    }
    let numbers = [
        pick.x,
        pick.y,
        pick.width,
        pick.length,
        pick.angle,
        pick.floor_z,
        pick.top_z,
        pick.tool_radius,
        pick.clearance,
        pick.step,
    ];
    if numbers.iter().any(|v| !v.is_finite()) {
        return Err(Error::invalid(
            "Every size of the bin and the tool is a number.",
        ));
    }
    if pick.width <= 0.0 || pick.length <= 0.0 {
        return Err(Error::invalid(
            "Give the inside of the bin: its width and length, more than 0 mm.",
        ));
    }
    if pick.top_z <= pick.floor_z {
        return Err(Error::invalid(
            "The top of the bin's walls is above its floor: give a higher Z for the top.",
        ));
    }
    if pick.tool_radius < 0.0 || pick.clearance < 0.0 || pick.step <= 0.0 {
        return Err(Error::invalid(
            "The tool's radius and its clearance are 0 mm or more, and the height step between parts more than 0 mm.",
        ));
    }
    if let Some(lens) = &pick.lens {
        bin::DepthMap::new(1, 1, vec![0.0], lens.clone())?;
    }
    pick.fit = if pick.points.len() >= 3 {
        Some(bin::fit(&pick.points)?)
    } else {
        None
    };
    Ok(())
}

/// Refuse a way of taking pictures the job's camera cannot follow.
pub(super) fn check_pictures(pictures: PictureTrigger, camera: Option<&str>) -> Result<()> {
    match pictures {
        PictureTrigger::Asked => Ok(()),
        PictureTrigger::Travel { mm } => {
            if mm.is_finite() && (1.0..=10_000.0).contains(&mm) {
                Ok(())
            } else {
                Err(Error::invalid(
                    "Give the belt travel between two pictures, from 1 to 10000 mm.",
                ))
            }
        }
        PictureTrigger::Line { line, strobe, .. } => {
            if line > 15 || strobe.is_some_and(|s| s > 15) {
                return Err(Error::invalid(
                    "A camera's lines are numbered from 0 to 15 (Line0, Line1 …).",
                ));
            }
            if strobe == Some(line) {
                return Err(Error::invalid(
                    "The strobe needs an output line of its own, not the trigger's input line.",
                ));
            }
            match camera {
                Some(c) if !c.is_empty() && !is_industrial(c) && c != SIM_BELT_CAMERA => {
                    Err(Error::invalid(
                        "Only an industrial camera has an input line to take pictures on a trigger (the practice belt has a simulated sensor). Choose \"When a program asks\" or \"Every … mm of belt\" for this camera.",
                    ))
                }
                _ => Ok(()),
            }
        }
    }
}
