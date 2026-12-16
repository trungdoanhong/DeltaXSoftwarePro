//! External detector permissions, launch, samples and plugin responses.

use super::*;

impl VisionService {
    /// Where the finders of installed plugins answer now (plugin id → port); a plugin whose
    /// helper does not run is left out.
    pub fn set_plugin_finders(&self, finders: HashMap<String, u16>) {
        *self.plugin_finders.lock() = finders;
    }

    /// How the engine tells how far the robots reach, for the answers of plugins' finders.
    pub fn set_plugin_reach(&self, reach: ReachFn) {
        *self.plugin_reach.lock() = Some(reach);
    }

    /// Keep the operator's approvals of detector commands in `file` (in the app's data
    /// folder, never in a project).
    pub fn use_detector_approvals(&self, file: PathBuf) {
        self.launcher.use_approvals(file);
    }

    /// Start the allowed detectors of the open project's jobs that do not run, stop those
    /// whose job is gone or changed.
    pub(super) fn launch_detectors(&self) {
        if self.practice_only() {
            return;
        }
        let (dir, jobs) = {
            let inner = self.inner.lock();
            (inner.dir.clone(), inner.stored.jobs.clone())
        };
        self.launcher.sync(dir.as_deref(), &jobs);
    }

    /// The jobs with an external detector, and where the app asks each one: its address, or
    /// the port of the command the app starts.
    fn detector_jobs(&self, jobs: &[VisionJob]) -> Vec<external::Job> {
        jobs.iter()
            .filter_map(|job| {
                let Some(Detector::External(detector)) = &job.detector else {
                    return None;
                };
                if let Some(plugin) = &detector.plugin {
                    let port = self.plugin_finders.lock().get(plugin).copied();
                    return Some(external::Job {
                        id: job.id.clone(),
                        name: job.name.clone(),
                        url: port.map(|port| crate::http::Url {
                            host: "127.0.0.1".into(),
                            port,
                            base: String::new(),
                        }),
                    });
                }
                let url = match detector.url.as_deref() {
                    Some(url) => crate::http::Url::parse(url).ok(),
                    None if detector.start.is_some() => {
                        self.launcher.port_of(&job.id).map(|port| crate::http::Url {
                            host: "127.0.0.1".into(),
                            port,
                            base: String::new(),
                        })
                    }
                    None => None,
                };
                Some(external::Job {
                    id: job.id.clone(),
                    name: job.name.clone(),
                    url,
                })
            })
            .collect()
    }

    pub(super) fn external_state(&self, jobs: &[VisionJob]) -> ExternalState {
        ExternalState {
            detectors: self.external.state(&self.detector_jobs(jobs)),
            runs: self.launcher.runs(),
        }
    }

    /// The operator allows the start command of `job` on this computer; it starts at once.
    pub fn allow_detector(&self, job: &str) -> Result<ExternalState> {
        let found = self.job(job)?;
        let dir = self
            .inner
            .lock()
            .dir
            .clone()
            .ok_or_else(|| Error::invalid("no project is open"))?;
        let Some(Detector::External(ExternalDetector {
            start: Some(start), ..
        })) = &found.detector
        else {
            return Err(Error::invalid(format!(
                "job {} has no command for the app to start",
                found.name
            )));
        };
        self.launcher.allow(&dir, start)?;
        Ok(self.detectors())
    }

    /// The operator starts (`on`) or stops the detector the app runs for `job`.
    pub fn run_detector(&self, job: &str, on: bool) -> Result<ExternalState> {
        let id = self.job(job)?.id;
        self.launch_detectors();
        self.launcher.set_running(&id, on)?;
        Ok(self.detectors())
    }

    /// A detector to start from, for `job`: `detectors/detector.py` (one box in the middle,
    /// with how to write your own) and its helper `deltax_detector.py` in the project folder
    /// (files already there are kept), run by the app with Python. The operator asked for it
    /// on this computer: it is allowed and starts at once.
    pub fn create_detector(&self, job: &str) -> Result<VisionJob> {
        let mut found = self.job(job)?;
        let dir = self
            .inner
            .lock()
            .dir
            .clone()
            .ok_or_else(|| Error::invalid("no project is open"))?;
        let Some(Detector::External(detector)) = &mut found.detector else {
            return Err(Error::invalid(format!(
                "Vision job \"{}\" finds its parts itself: choose \"External detector\" first.",
                found.name
            )));
        };
        let folder = dir.join(DETECTOR_FOLDER);
        std::fs::create_dir_all(folder.join(SAMPLE_FOLDER))?;
        for (name, text) in [
            ("deltax_detector.py", DETECTOR_HELPER),
            ("detector.py", DETECTOR_TEMPLATE),
            // What an AI coding assistant opened in the folder reads first (Codex and others:
            // AGENTS.md; Claude Code: CLAUDE.md, which points to it).
            ("AGENTS.md", DETECTOR_AGENTS),
            ("CLAUDE.md", DETECTOR_CLAUDE),
        ] {
            let path = folder.join(name);
            if !path.exists() {
                std::fs::write(&path, text)?;
            }
        }
        let start = DetectorStart {
            command: if cfg!(windows) { "python" } else { "python3" }.into(),
            args: vec!["detector.py".into()],
            folder: Some(DETECTOR_FOLDER.into()),
            env: Default::default(),
        };
        detector.start = Some(start.clone());
        detector.url = None;
        let saved = self.save_job(found)?;
        self.launcher.allow(&dir, &start)?;
        self.launch_detectors();
        Ok(saved)
    }

    /// Save the picture `job`'s detector would get now (its search area, at most its
    /// *Send pictures at most* wide, a JPEG) into the project's `detectors/samples/`, to try a
    /// detector on it without the app (`python3 detector.py --try`). Returns the file's path in
    /// the project, with `/`.
    pub fn save_detector_sample(&self, job: &str, tool: Option<[f64; 2]>) -> Result<String> {
        let found = self.job(job)?;
        let Some(Detector::External(detector)) = &found.detector else {
            return Err(Error::invalid(format!(
                "Vision job \"{}\" finds its parts itself: choose \"External detector\" first.",
                found.name
            )));
        };
        let dir = self
            .inner
            .lock()
            .dir
            .clone()
            .ok_or_else(|| Error::invalid("no project is open"))?;
        let detector = detector.clone();
        let (job, _, shot) = self.shoot(job, tool)?;
        let (_, picture) = detector_picture(&shot.frame, &job, &detector)?;
        let folder = dir.join(DETECTOR_FOLDER).join(SAMPLE_FOLDER);
        std::fs::create_dir_all(&folder)?;
        let stem = file_stem(&job.name);
        let name = (1..)
            .map(|n| format!("{stem}-{n}.jpg"))
            .find(|name| !folder.join(name).exists())
            .unwrap_or_default();
        std::fs::write(folder.join(&name), picture.jpeg)?;
        Ok(format!("{DETECTOR_FOLDER}/{SAMPLE_FOLDER}/{name}"))
    }

    /// A new picture of `job`'s search area as its finder sees it, as a JPEG: the job, its
    /// width and height.
    pub fn search_picture(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
    ) -> Result<(VisionJob, u32, u32, Vec<u8>)> {
        let (job, _, shot) = self.shoot(job, tool)?;
        let window = detect::Window::of(
            &shot.frame,
            job.region.as_ref(),
            detect::job_scale(&shot.frame, &job),
        );
        let picture = shot.frame.crop(window.x0, window.y0, window.x1, window.y1);
        let jpeg = picture.to_jpeg(92)?;
        Ok((job, picture.width, picture.height, jpeg))
    }

    /// [`Self::search_picture`], and the parts the job's finder sees on it: for a plugin that
    /// proposes boxes to a person (Delta X Learn). The parts are in pixels of that picture;
    /// they need no calibration.
    pub fn search_found(&self, job: &str, tool: Option<[f64; 2]>) -> Result<SearchFound> {
        let (job, camera, shot) = self.shoot(job, tool)?;
        let window = detect::Window::of(
            &shot.frame,
            job.region.as_ref(),
            detect::job_scale(&shot.frame, &job),
        );
        let picture = shot.frame.crop(window.x0, window.y0, window.x1, window.y1);
        let jpeg = picture.to_jpeg(92)?;
        // A calibration only adds robot mm; without one the parts are still found.
        let fit = self.fit_now(&camera, &shot.frame).ok().flatten();
        let (found, _) = self.locate(&shot, &job, fit.as_ref(), false)?;
        let (dx, dy) = (window.x0 as f64, window.y0 as f64);
        let found = found
            .into_iter()
            .map(|mut part| {
                part.u -= dx;
                part.v -= dy;
                if let Some(c) = part.box_centre.as_mut() {
                    c[0] -= dx;
                    c[1] -= dy;
                }
                part
            })
            .collect();
        Ok(SearchFound {
            job,
            width: picture.width,
            height: picture.height,
            jpeg,
            found,
        })
    }

    /// Stop every detector the app started (the app quits).
    pub fn stop_detectors(&self) {
        self.launcher.stop_all();
    }

    /// The external detectors of the open project's jobs, and those the app runs.
    pub fn detectors(&self) -> ExternalState {
        self.launch_detectors();
        let jobs = self.inner.lock().stored.jobs.clone();
        self.external_state(&jobs)
    }

    /// Send the picture of the job's region to its external detector and read its answer.
    pub(super) fn ask_detector(
        &self,
        shot: &Shot,
        job: &VisionJob,
        detector: &ExternalDetector,
        _for_program: bool,
    ) -> Result<(Vec<FoundPart>, Vec<IgnoredObject>)> {
        if self.practice_only() {
            return Err(Error::unsupported(format!(
                "A dry run asks no external detector: vision job \"{}\" uses one.",
                job.name
            )));
        }
        let (window, picture) = detector_picture(&shot.frame, job, detector)?;
        let jpeg = &picture.jpeg;
        let request = external::Request {
            job: &job.name,
            jpeg,
            width: picture.width,
            height: picture.height,
        };
        let timeout = std::time::Duration::from_millis(detector.timeout_ms.max(1) as u64);
        let target = self
            .detector_jobs(std::slice::from_ref(job))
            .pop()
            .ok_or_else(|| Error::internal("the job has no external detector"))?;
        let objects = self
            .external
            .ask(&target, &request, timeout)
            .map_err(|e| self.with_run_hint(job, e))?;
        Ok(external::to_found(
            &objects,
            job,
            window,
            [picture.width, picture.height],
            detector.min_confidence,
        ))
    }

    /// A detector that does not answer, when the app is the one to run it: why it does not.
    fn with_run_hint(&self, job: &VisionJob, mut error: Error) -> Error {
        if error.code != ErrorCode::NotConnected {
            return error;
        }
        if let Some(Detector::External(ExternalDetector {
            plugin: Some(plugin),
            ..
        })) = &job.detector
        {
            if !self.plugin_finders.lock().contains_key(plugin) {
                error.message = format!(
                    "{} The finder of plugin {plugin} does not run: it is not installed, it is off, or its helper program could not start (Plugins panel).",
                    error.message
                );
            }
            return error;
        }
        let Some(run) = self.launcher.runs().into_iter().find(|r| r.job == job.id) else {
            return error;
        };
        let hint = match run.state {
            DetectorRunState::NeedsApproval => {
                "The app has not started it: its command is not allowed on this computer yet (Vision, step Parts)."
                    .to_string()
            }
            DetectorRunState::Stopped => {
                "The app has not started it: it was stopped (Vision, step Parts).".to_string()
            }
            DetectorRunState::Failed => format!(
                "The app could not keep it running: {}",
                run.problem.unwrap_or_default()
            ),
            DetectorRunState::Restarting => "It ended and is starting again.".to_string(),
            DetectorRunState::Running => match run.started_ms {
                Some(at) if now_ms().saturating_sub(at) < 60_000 => {
                    "It was started a moment ago and may still be loading its model.".to_string()
                }
                _ => return error,
            },
        };
        error.message = format!("{} {hint}", error.message);
        error
    }
}

/// Move the parts that lie further than `reach` from the robot's base (robot mm) to the left
/// out objects. Parts without robot coordinates (no calibration) stay.
pub(super) fn out_of_reach(
    job: &VisionJob,
    found: &mut Vec<FoundPart>,
    ignored: &mut Vec<IgnoredObject>,
    reach: f64,
) {
    found.retain(|part| {
        let (Some(x), Some(y)) = (part.x, part.y) else {
            return true;
        };
        if x.hypot(y) <= reach {
            return true;
        }
        ignored.push(IgnoredObject {
            class: job
                .parts
                .iter()
                .find(|p| p.id == part.part)
                .and_then(|p| match p.finder {
                    Finder::External { class } => Some(class),
                    _ => None,
                })
                .unwrap_or(-1),
            label: Some(part.name.clone()),
            confidence: part.confidence,
            u: part.u,
            v: part.v,
            width: part.width,
            length: part.length,
            angle: part.angle,
            why: IgnoredWhy::OutOfReach,
        });
        false
    });
}

/// What an external detector is sent for `frame`: the job's search area, scaled down to the
/// detector's widest picture, as a JPEG. First: where it is in the frame.
fn detector_picture(
    frame: &Frame,
    job: &VisionJob,
    detector: &ExternalDetector,
) -> Result<(detect::Window, SentPicture)> {
    let window = detect::Window::of(frame, job.region.as_ref(), detect::job_scale(frame, job));
    let mut picture = frame.crop(window.x0, window.y0, window.x1, window.y1);
    if let Some(max) = detector.max_image_width {
        picture = picture.scaled_down(max);
    }
    Ok((
        window,
        SentPicture {
            jpeg: picture.to_jpeg(90)?,
            width: picture.width,
            height: picture.height,
        },
    ))
}

struct SentPicture {
    jpeg: Vec<u8>,
    width: u32,
    height: u32,
}

/// A job's name as a file name: letters and digits, the rest as `-`.
pub(super) fn file_stem(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let stem = stem
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if stem.is_empty() {
        "picture".into()
    } else {
        stem.chars().take(40).collect()
    }
}

/// Where [`VisionService::create_detector`] puts a new detector, in the project folder.
const DETECTOR_FOLDER: &str = "detectors";
/// Pictures saved for trying a detector, in [`DETECTOR_FOLDER`].
const SAMPLE_FOLDER: &str = "samples";
const DETECTOR_HELPER: &str = include_str!("../../../../examples/detectors/deltax_detector.py");
const DETECTOR_TEMPLATE: &str = include_str!("../../../../examples/detectors/my_detector.py");
const DETECTOR_AGENTS: &str = include_str!("../../../../examples/detectors/template/AGENTS.md");
const DETECTOR_CLAUDE: &str = include_str!("../../../../examples/detectors/template/CLAUDE.md");
