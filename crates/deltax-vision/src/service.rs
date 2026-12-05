//! The Vision service: the jobs and calibrations of the open project, pictures on request,
//! and the parts found on them in robot coordinates.
//!
//! Everything is saved in `vision.json` in the project folder as soon as it changes.
//! Pictures are taken when asked for (the panel asks a few times a second while it shows
//! one; a program asks once per `detect`), so nothing runs when nobody looks.

use crate::belt;
use crate::belt_speed;
use crate::calib;
use crate::detect;
use crate::frame::Frame;
use crate::scene::Scene;
use crate::teach;
use base64::Engine as _;
use deltax_contract::*;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// How far the practice belt has run at a moment, mm; `None` when the source does not know.
pub type BeltDrive = Arc<dyn Fn(tokio::time::Instant) -> Option<f64> + Send + Sync>;
/// A camera that is not a device: it draws the picture of a moment itself (a virtual cell).
pub type CameraSource = Arc<dyn Fn(tokio::time::Instant) -> Frame + Send + Sync>;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

/// Id of the practice camera.
pub const SIM_CAMERA: &str = "sim";
/// Id of the practice camera over the practice belt.
pub const SIM_BELT_CAMERA: &str = "sim:belt";
const FILE: &str = "vision.json";
/// Name of the job [`VisionService::practice`] makes.
pub const PRACTICE_JOB: &str = "Practice";
/// Name of the job [`VisionService::practice`] makes for the practice belt.
pub const BELT_PRACTICE_JOB: &str = "Belt practice";

/// True for the ids of industrial cameras (GigE Vision, USB3 Vision).
pub fn is_industrial(camera: &str) -> bool {
    camera.starts_with("gige:") || camera.starts_with("u3v:")
}

/// True for the cameras the app draws itself.
pub fn is_practice_camera(camera: &str) -> bool {
    camera == SIM_CAMERA || camera == SIM_BELT_CAMERA
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct Stored {
    version: u32,
    setups: Vec<CameraSetup>,
    jobs: Vec<VisionJob>,
    camera_settings: Vec<CameraSettings>,
}

#[derive(Default)]
struct Inner {
    dir: Option<PathBuf>,
    stored: Stored,
}

/// A decoded picture file and when the file was last changed.
type PictureFile = (Option<SystemTime>, Arc<Frame>);

/// One picture taken.
struct Shot {
    frame: Frame,
    frame_id: u64,
    captured_ms: u64,
    /// When, on tokio's clock (the devices' clock).
    at: tokio::time::Instant,
}

/// One picture taken for a program.
#[derive(Clone, Debug)]
pub struct Sighting {
    /// The parts that may be picked, in pick order, in robot coordinates.
    pub detection: Detection,
    /// When the picture was taken, on tokio's clock (the devices' clock).
    pub at: tokio::time::Instant,
    /// The four corners of the area looked at, in robot coordinates, in order around it.
    pub view: [[f64; 2]; 4],
    /// The job as it was when the picture was taken.
    pub job: VisionJob,
}

pub struct VisionService {
    inner: Mutex<Inner>,
    scene: Scene,
    /// When the practice belt started.
    belt_started: tokio::time::Instant,
    belt_drive: Mutex<Option<BeltDrive>>,
    /// The practice cameras show the practice chessboard instead of the table.
    practice_board: std::sync::atomic::AtomicBool,
    frames: AtomicU64,
    /// The last picture of every camera: what the user is looking at when they teach.
    last: Mutex<HashMap<String, Arc<Shot>>>,
    /// Decoded picture files, until the file changes.
    files: Mutex<HashMap<String, PictureFile>>,
    /// Cameras drawn by virtual cells: id → (name, source).
    virtual_cameras: Mutex<Vec<(String, String, CameraSource)>>,
    #[cfg(feature = "camera")]
    cameras: crate::camera::Cameras,
    #[cfg(feature = "industrial")]
    industrial: crate::industrial::Industrial,
}

impl Default for VisionService {
    fn default() -> Self {
        Self::new()
    }
}

impl VisionService {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            scene: Scene::new(),
            belt_started: tokio::time::Instant::now(),
            belt_drive: Mutex::new(None),
            practice_board: std::sync::atomic::AtomicBool::new(false),
            frames: AtomicU64::new(0),
            last: Mutex::new(HashMap::new()),
            files: Mutex::new(HashMap::new()),
            virtual_cameras: Mutex::new(Vec::new()),
            #[cfg(feature = "camera")]
            cameras: crate::camera::Cameras::default(),
            #[cfg(feature = "industrial")]
            industrial: crate::industrial::Industrial::default(),
        }
    }

    /// Add a camera drawn by a virtual cell (or replace the one with this id). Its pictures
    /// are stamped with the moment they show, like the practice belt's.
    pub fn add_virtual_camera(&self, id: &str, name: &str, source: CameraSource) {
        let mut cameras = self.virtual_cameras.lock();
        cameras.retain(|(known, _, _)| known != id);
        cameras.push((id.to_string(), name.to_string(), source));
    }

    fn virtual_camera(&self, id: &str) -> Option<CameraSource> {
        self.virtual_cameras
            .lock()
            .iter()
            .find(|(known, _, _)| known == id)
            .map(|(_, _, source)| source.clone())
    }

    /// The practice scene (tests compare what is found with where its parts are).
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// The parts on the practice belt at `at` (tests compare where a robot picks with this).
    pub fn belt_parts(&self, at: tokio::time::Instant) -> Vec<belt::BeltPart> {
        belt::parts_after(self.belt_run(at))
    }

    /// Let the practice belt run as `drive` says (mm run at a moment; `None` = it does not
    /// know, the belt then runs on the clock). The engine drives it from the practice belt
    /// job's encoder, so a simulated conveyor moves it.
    pub fn drive_practice_belt(&self, drive: BeltDrive) {
        *self.belt_drive.lock() = Some(drive);
    }

    /// Lay the practice chessboard on the practice table (both practice cameras see it), or
    /// take it away.
    pub fn show_practice_board(&self, on: bool) {
        self.practice_board.store(on, Ordering::Relaxed);
    }

    pub fn practice_board_shown(&self) -> bool {
        self.practice_board.load(Ordering::Relaxed)
    }

    /// How far the practice belt has run at `at`, mm.
    fn belt_run(&self, at: tokio::time::Instant) -> f64 {
        let drive = self.belt_drive.lock().clone();
        if let Some(run) = drive.and_then(|drive| drive(at)) {
            return run;
        }
        let t = if at >= self.belt_started {
            (at - self.belt_started).as_secs_f64()
        } else {
            -(self.belt_started - at).as_secs_f64()
        };
        t * belt::BELT_VELOCITY[0]
    }

    /// Switch to the project in `dir`: read its `vision.json`, or start empty.
    pub fn open(&self, dir: &Path) {
        let path = dir.join(FILE);
        let stored = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Stored>(&bytes) {
                Ok(stored) => stored,
                Err(e) => {
                    // Keep what was there for a person to look at; never overwrite it blindly.
                    let bad = dir.join(format!("{FILE}.bad"));
                    let _ = std::fs::copy(&path, &bad);
                    tracing::error!(path = %path.display(), error = %e, "vision.json is damaged; a copy was kept as vision.json.bad");
                    Stored::default()
                }
            },
            Err(_) => Stored::default(),
        };
        let mut inner = self.inner.lock();
        inner.dir = Some(dir.to_path_buf());
        inner.stored = stored;
        // Fits are worked out, never trusted from the file.
        for setup in &mut inner.stored.setups {
            setup.calibration = calib::solved(setup.calibration.clone());
        }
        self.last.lock().clear();
    }

    pub fn state(&self) -> VisionState {
        let inner = self.inner.lock();
        let mut cameras = vec![
            CameraInfo {
                id: SIM_CAMERA.to_string(),
                name: "Practice camera".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_BELT_CAMERA.to_string(),
                name: "Practice belt".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
        ];
        cameras.extend(
            self.virtual_cameras
                .lock()
                .iter()
                .map(|(id, name, _)| CameraInfo {
                    id: id.clone(),
                    name: name.clone(),
                    kind: CameraKind::Simulated,
                    ..CameraInfo::default()
                }),
        );
        #[cfg(feature = "camera")]
        cameras.extend(crate::camera::Cameras::list());
        #[cfg(feature = "industrial")]
        cameras.extend(self.industrial.list());
        // Picture files and cameras that are unplugged stay listed while a job uses them.
        for id in inner.stored.jobs.iter().filter_map(|j| j.camera.as_ref()) {
            if cameras.iter().any(|c| &c.id == id) {
                continue;
            }
            let (name, kind) = match id.strip_prefix("file:") {
                Some(path) => (
                    Path::new(path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.to_string()),
                    CameraKind::File,
                ),
                None if is_industrial(id) => (
                    id.split_once(':')
                        .map_or(id.as_str(), |(_, rest)| rest)
                        .to_string(),
                    CameraKind::Industrial,
                ),
                None => (
                    id.strip_prefix("usb:").unwrap_or(id).to_string(),
                    CameraKind::Usb,
                ),
            };
            cameras.push(CameraInfo {
                id: id.clone(),
                name,
                missing: kind != CameraKind::File,
                kind,
                ..CameraInfo::default()
            });
        }
        VisionState {
            cameras,
            setups: inner.stored.setups.clone(),
            jobs: inner.stored.jobs.clone(),
            practice_board: self.practice_board_shown(),
            camera_settings: inner.stored.camera_settings.clone(),
        }
    }

    /// Search for industrial cameras now (GigE takes most of a second) and answer the state
    /// with what was found. Call it on a blocking thread.
    pub fn find_cameras(&self) -> VisionState {
        #[cfg(feature = "industrial")]
        self.industrial.find_now();
        self.state()
    }

    /// Also look for industrial cameras on the computer's own loopback address (tests).
    pub fn search_loopback(&self, on: bool) {
        #[cfg(feature = "industrial")]
        self.industrial.search_loopback(on);
        #[cfg(not(feature = "industrial"))]
        let _ = on;
    }

    /// Store the exposure and gain of an industrial camera; they are set on it with its next
    /// picture. Both `None` forgets the entry (the camera keeps what it has).
    pub fn set_camera_settings(&self, settings: CameraSettings) -> Result<VisionState> {
        if settings.camera.trim().is_empty() {
            return Err(Error::invalid("Say which camera the settings are for."));
        }
        if let Some(us) = settings.exposure_us {
            if !(us.is_finite() && us > 0.0) {
                return Err(Error::invalid("The exposure must be more than 0 µs."));
            }
        }
        if let Some(gain) = settings.gain {
            if !gain.is_finite() {
                return Err(Error::invalid("The gain must be a number."));
            }
        }
        // A value the camera is known not to take is refused here, saying what it takes,
        // rather than by the camera at its next picture.
        #[cfg(feature = "industrial")]
        {
            let takes = self.industrial.limits(&settings.camera);
            let outside = |value: Option<f64>, range: Option<[f64; 2]>| match (value, range) {
                (Some(v), Some([min, max])) => v < min || v > max,
                _ => false,
            };
            if outside(settings.exposure_us, takes.exposure) {
                let us = settings.exposure_us.unwrap_or_default();
                return Err(crate::industrial::refused(
                    "exposure",
                    us,
                    " µs",
                    takes.exposure,
                    "",
                ));
            }
            if outside(settings.gain, takes.gain) {
                let gain = settings.gain.unwrap_or_default();
                return Err(crate::industrial::refused("gain", gain, "", takes.gain, ""));
            }
        }
        {
            let mut inner = self.inner.lock();
            let list = &mut inner.stored.camera_settings;
            let at = list.iter().position(|s| s.camera == settings.camera);
            let empty = settings.exposure_us.is_none() && settings.gain.is_none();
            match (at, empty) {
                (Some(i), true) => {
                    list.remove(i);
                }
                (Some(i), false) => list[i] = settings,
                (None, false) => list.push(settings),
                (None, true) => {}
            }
            save(&inner)?;
        }
        Ok(self.state())
    }

    /// Give a GigE camera outside the computer's network a free address in it, until the
    /// camera is switched off. Call it on a blocking thread.
    pub fn camera_take_address(&self, camera: &str) -> Result<VisionState> {
        #[cfg(feature = "industrial")]
        {
            self.industrial.take_address(camera)?;
            Ok(self.state())
        }
        #[cfg(not(feature = "industrial"))]
        {
            let _ = camera;
            Err(Error::unsupported(
                "industrial cameras are not part of this build",
            ))
        }
    }

    fn settings_of(&self, camera: &str) -> Option<CameraSettings> {
        self.inner
            .lock()
            .stored
            .camera_settings
            .iter()
            .find(|s| s.camera == camera)
            .cloned()
    }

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
        let mut seen = Vec::new();
        for part in &mut job.parts {
            if part.id == 0 || seen.contains(&part.id) {
                return Err(Error::invalid("Every part needs its own number above 0."));
            }
            seen.push(part.id);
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
            let mut n = 1;
            while inner.stored.jobs.iter().any(|j| j.id == format!("job-{n}")) {
                n += 1;
            }
            job.id = format!("job-{n}");
            inner.stored.jobs.push(job.clone());
        } else {
            let slot = inner
                .stored
                .jobs
                .iter_mut()
                .find(|j| j.id == job.id)
                .ok_or_else(|| Error::not_found(format!("vision job {}", job.id)))?;
            // Another camera means another picture: sizes start again from its first one.
            if slot.camera != job.camera && slot.image_size == job.image_size {
                job.image_size = None;
            }
            *slot = job.clone();
        }
        save(&inner)?;
        Ok(job)
    }

    pub fn delete_job(&self, id: &str) -> Result<()> {
        let mut inner = self.inner.lock();
        let before = inner.stored.jobs.len();
        inner.stored.jobs.retain(|j| j.id != id);
        if inner.stored.jobs.len() == before {
            return Err(Error::not_found(format!("vision job {id}")));
        }
        save(&inner)
    }

    /// Store the calibration of a camera and return it with its fit. No points: forget it.
    pub fn set_calibration(
        &self,
        camera: &str,
        mut calibration: Calibration,
    ) -> Result<Calibration> {
        for p in &calibration.points {
            let all = [p.image[0], p.image[1], p.robot[0], p.robot[1]];
            if all.iter().any(|v| !v.is_finite()) {
                return Err(Error::invalid("A calibration point has no position."));
            }
        }
        if let Some(tool) = &calibration.tool {
            if !tool.gaps_mm.iter().all(|g| g.is_finite() && *g > 0.0) {
                return Err(Error::invalid(
                    "Give the tool's three gaps (P1–P2, P2–P3, P3–P4) in mm, each more than 0.",
                ));
            }
            let marks = tool
                .placements
                .iter()
                .flat_map(|p| p.image.iter().chain(&p.robot));
            if marks.flatten().any(|v| !v.is_finite())
                || tool
                    .placements
                    .iter()
                    .any(|p| p.image.len() > 2 || p.robot.len() > 2)
            {
                return Err(Error::invalid(
                    "A tool placement has a mark with no position, or more than 2 marks on one side.",
                ));
            }
        }
        if calibration.image_size.is_none() {
            calibration.image_size = self
                .last
                .lock()
                .get(camera)
                .map(|shot| [shot.frame.width, shot.frame.height]);
        }
        calibration.updated_ms = Some(now_ms());
        let calibration = calib::solved(calibration);
        let mut inner = self.inner.lock();
        // One calibration per camera and robot: it replaces the one it is for, in its place
        // (the camera's first stays first: parts are listed in its robot's coordinates).
        let same = |s: &CameraSetup| s.camera == camera && same_robot(&s.calibration, &calibration);
        let at = inner.stored.setups.iter().position(same);
        inner.stored.setups.retain(|s| !same(s));
        // A chessboard alone is kept too: the marks that place it come next.
        if !calibration.points.is_empty() || calibration.board.is_some() {
            let setup = CameraSetup {
                camera: camera.to_string(),
                calibration: calibration.clone(),
            };
            match at {
                Some(at) => inner.stored.setups.insert(at, setup),
                None => inner.stored.setups.push(setup),
            }
        }
        save(&inner)?;
        Ok(calibration)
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

    /// Take a picture for `job` and look for its parts. `tool` is where a simulated robot's
    /// tool is (robot X, Y): the practice camera shows it.
    pub fn frame(
        &self,
        job: &str,
        options: FrameOptions,
        tool: Option<[f64; 2]>,
    ) -> Result<VisionFrame> {
        self.frame_stamped(job, options, tool)
            .map(|(frame, _)| frame)
    }

    /// [`Self::frame`], and when the picture was taken on tokio's clock.
    pub fn frame_stamped(
        &self,
        job: &str,
        options: FrameOptions,
        tool: Option<[f64; 2]>,
    ) -> Result<(VisionFrame, tokio::time::Instant)> {
        let (job, camera, shot) = self.shoot(job, tool)?;
        let started = Instant::now();
        let fit = self.fit_for(&camera, &shot.frame);
        let found = if options.detect {
            locate(&shot.frame, &job, fit.as_ref())
        } else {
            Vec::new()
        };
        let took_ms = started.elapsed().as_secs_f64() * 1000.0;
        let jpeg = if options.image {
            let small = match options.max_width {
                Some(max) => shot.frame.scaled_down(max),
                None => shot.frame.clone(),
            };
            base64::engine::general_purpose::STANDARD.encode(small.to_jpeg(82)?)
        } else {
            String::new()
        };
        let frame = VisionFrame {
            job: job.id,
            camera,
            frame_id: shot.frame_id,
            width: shot.frame.width,
            height: shot.frame.height,
            jpeg,
            found,
            took_ms,
            sharpness: shot.frame.sharpness(),
            clipped: shot.frame.clipped(),
            calibrated: fit.is_some(),
            captured_ms: shot.captured_ms,
            belt: None,
        };
        Ok((frame, shot.at))
    }

    /// The first calibration of `camera` (parts are listed in its robot's coordinates), when
    /// it has one.
    pub fn calibration(&self, camera: &str) -> Option<Calibration> {
        self.calibrations(camera).into_iter().next()
    }

    /// Every calibration of `camera`, one per robot, the first one first.
    pub fn calibrations(&self, camera: &str) -> Vec<Calibration> {
        let inner = self.inner.lock();
        inner
            .stored
            .setups
            .iter()
            .filter(|s| s.camera == camera)
            .map(|s| s.calibration.clone())
            .collect()
    }

    /// What the sample inside `sample` would be as a part of `job`, on the picture the user
    /// is looking at (the last one of the job's camera).
    pub fn teach(
        &self,
        job: &str,
        sample: TeachBox,
        tool: Option<[f64; 2]>,
    ) -> Result<TeachProposal> {
        let found = self.job(job)?;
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
        if let Some(camera) = job.camera.as_deref() {
            proposal.part.size_mm = self.size_mm(camera, &shot.frame, &job, &proposal.part, sample);
        }
        Ok(proposal)
    }

    /// A part's short and long side in mm, measured on the blob in `sample` (job-image
    /// pixels) through the camera's calibration; `None` without one.
    fn size_mm(
        &self,
        camera: &str,
        frame: &Frame,
        job: &VisionJob,
        part: &VisionPart,
        sample: TeachBox,
    ) -> Option<[f64; 2]> {
        let mapping = self.fit_for(camera, frame)?;
        let scale = detect::job_scale(frame, job);
        let region = VisionRegion {
            x: sample.x,
            y: sample.y,
            width: sample.width,
            height: sample.height,
        };
        let window = detect::Window::of(frame, Some(&region), scale);
        let middle = [
            (sample.x + sample.width / 2.0) * scale,
            (sample.y + sample.height / 2.0) * scale,
        ];
        let blob = detect::find_part(frame, part, window, scale, None)
            .into_iter()
            .min_by(|a, b| {
                let d = |f: &FoundPart| (f.u - middle[0]).hypot(f.v - middle[1]);
                d(a).total_cmp(&d(b))
            })?;
        let at = [blob.u, blob.v];
        let angle = blob.angle.unwrap_or(0.0);
        let a = mapping.length_mm(at, angle, blob.length);
        let b = mapping.length_mm(at, angle + 90.0, blob.width);
        Some([a.min(b), a.max(b)])
    }

    /// What a program gets: a new picture, the parts that may be picked, in pick order, in
    /// robot coordinates. Fails when the camera has no calibration.
    pub fn detect(&self, job: &str, tool: Option<[f64; 2]>) -> Result<Detection> {
        self.detect_stamped(job, tool)
            .map(|(detection, _)| detection)
    }

    /// [`Self::detect`], and when the picture was taken on tokio's clock: a program on a
    /// moving belt follows each part from that moment.
    pub fn detect_stamped(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
    ) -> Result<(Detection, tokio::time::Instant)> {
        self.sight(job, tool)
            .map(|sighting| (sighting.detection, sighting.at))
    }

    /// One picture for a program: the parts that may be picked, when it was taken, and the
    /// area it covers in robot coordinates (so a part that is not on it can be told from a
    /// part that has left it).
    pub fn sight(&self, job: &str, tool: Option<[f64; 2]>) -> Result<Sighting> {
        let (job, camera, shot) = self.shoot(job, tool)?;
        let fit = self.fit_for(&camera, &shot.frame).ok_or_else(|| {
            Error::invalid(format!(
                "The camera of vision job \"{}\" is not calibrated, so it cannot give robot positions. Open Vision, step Calibration.",
                job.name
            ))
        })?;
        let all = locate(&shot.frame, &job, Some(&fit));
        let unclear = all.iter().filter(|f| f.unclear.is_some()).count() as u32;
        let mut parts: Vec<FoundPart> = all.into_iter().filter(|f| f.unclear.is_none()).collect();
        let key = |f: &FoundPart| -> f64 {
            let (x, y) = (f.x.unwrap_or(0.0), f.y.unwrap_or(0.0));
            match job.output.order {
                PickOrder::NearestRobot => x.hypot(y),
                PickOrder::ByX => x,
                PickOrder::ByY => y,
                PickOrder::Largest => -(f.width * f.length),
                PickOrder::FirstToLeave => match &job.belt {
                    // Furthest along the belt first.
                    Some(belt) if belt.velocity[0].hypot(belt.velocity[1]) > 0.0 => {
                        -(x * belt.velocity[0] + y * belt.velocity[1])
                    }
                    _ => x.hypot(y),
                },
            }
        };
        parts.sort_by(|a, b| key(a).total_cmp(&key(b)));
        // On a belt the parts listed before are left out first, then the list is cut.
        if let (Some(max), None) = (job.output.max_parts, &job.belt) {
            parts.truncate(max as usize);
        }
        let window = detect::Window::of(
            &shot.frame,
            job.region.as_ref(),
            detect::job_scale(&shot.frame, &job),
        );
        let corner = |u: u32, v: u32| fit.apply([u as f64, v as f64]);
        let view = [
            corner(window.x0, window.y0),
            corner(window.x1, window.y0),
            corner(window.x1, window.y1),
            corner(window.x0, window.y1),
        ];
        let detection = Detection {
            list: job.output.list.clone(),
            job: job.id.clone(),
            frame_id: shot.frame_id,
            captured_ms: shot.captured_ms,
            parts,
            unclear,
        };
        Ok(Sighting {
            detection,
            at: shot.at,
            view,
            job,
        })
    }

    /// Measure how fast the belt under the job's camera runs: pictures one after the other
    /// for `seconds`, the job's parts followed from picture to picture (robot mm). Nothing is
    /// saved; the job's belt velocity is the caller's to set.
    pub fn measure_belt(
        &self,
        job: &str,
        seconds: f64,
        tool: Option<[f64; 2]>,
    ) -> Result<BeltMeasurement> {
        let seconds = if seconds.is_finite() {
            seconds.clamp(0.5, 10.0)
        } else {
            3.0
        };
        let wanted = self.job(job)?;
        if !wanted.parts.iter().any(|p| p.enabled) {
            return Err(Error::invalid(format!(
                "Vision job \"{}\" has no parts to follow yet. Open Vision, step Parts.",
                wanted.name
            )));
        }
        let start = tokio::time::Instant::now();
        // Also by the wall clock: a paused tokio clock (tests) never runs out.
        let wall = Instant::now();
        let mut sightings = Vec::new();
        loop {
            let (job, camera, shot) = self.shoot(job, tool)?;
            let fit = self.fit_for(&camera, &shot.frame).ok_or_else(|| {
                Error::invalid(format!(
                    "The camera of vision job \"{}\" is not calibrated: the belt speed is measured in robot mm. Open Vision, step Calibration.",
                    job.name
                ))
            })?;
            let parts = locate(&shot.frame, &job, Some(&fit))
                .into_iter()
                .filter(|f| f.unclear.is_none())
                .filter_map(|f| Some((f.part, [f.x?, f.y?])))
                .collect();
            sightings.push(belt_speed::Sighting {
                at: shot.at.saturating_duration_since(start).as_secs_f64(),
                parts,
            });
            if start.elapsed().as_secs_f64() >= seconds || wall.elapsed().as_secs_f64() >= seconds {
                break;
            }
            // About 20 pictures a second: enough to follow parts, gentle on the camera.
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        belt_speed::measure(&sightings).map_err(Error::invalid)
    }

    /// Make (or put back) the ready-made job on the practice camera: its parts taught from
    /// the scene and the camera calibrated, so the example program runs at once. With `belt`
    /// the job is on the practice belt: the same parts, riding past.
    pub fn practice(&self, belt: bool) -> Result<VisionJob> {
        let frame = self.scene.render(None);
        let (name, camera) = if belt {
            (BELT_PRACTICE_JOB, SIM_BELT_CAMERA)
        } else {
            (PRACTICE_JOB, SIM_CAMERA)
        };
        let mut job = VisionJob {
            id: self.job(name).map(|j| j.id).unwrap_or_default(),
            name: name.to_string(),
            camera: Some(camera.to_string()),
            image_size: Some([frame.width, frame.height]),
            region: None,
            parts: Vec::new(),
            output: JobOutput::default(),
            belt: None,
        };
        if belt {
            job.belt = Some(Belt {
                velocity: belt::BELT_VELOCITY,
                encoder: None,
                encoder_scale: 1.0,
                conveyor: None,
                picture_delay_ms: 0.0,
            });
            job.output = JobOutput {
                list: "BeltParts".to_string(),
                order: PickOrder::FirstToLeave,
                max_parts: None,
            };
        }
        let mut kinds: Vec<&str> = Vec::new();
        for item in self.scene.items.iter().filter(|i| !i.touching) {
            if kinds.contains(&item.kind) {
                continue;
            }
            kinds.push(item.kind);
            let reach = match item.shape {
                crate::scene::Shape::Disc(d) => d / 2.0,
                crate::scene::Shape::Bar(l, w) => (l / 2.0).hypot(w / 2.0),
            } / self.scene.mm_per_px
                + 6.0;
            let [u, v] = self.scene.to_pixel(item.x, item.y);
            let sample = TeachBox {
                x: u - reach,
                y: v - reach,
                width: 2.0 * reach,
                height: 2.0 * reach,
            };
            let mut part = teach::propose(&frame, &job, sample)?.part;
            part.name = item.kind.to_string();
            job.parts.push(part);
        }
        let mut calibration = self.scene.calibration();
        calibration.updated_ms = Some(now_ms());
        self.set_calibration(camera, calibration)?;
        self.save_job(job)
    }

    fn shoot(&self, job: &str, tool: Option<[f64; 2]>) -> Result<(VisionJob, String, Arc<Shot>)> {
        let mut job = self.job(job)?;
        let camera = job
            .camera
            .clone()
            .filter(|c| !c.is_empty())
            .ok_or_else(|| {
                Error::invalid(format!(
                    "Vision job \"{}\" has no camera yet. Open Vision, step Image.",
                    job.name
                ))
            })?;
        // The practice belt is drawn as it is at one moment; a camera's picture is stamped
        // when it arrives (the newest frame it has).
        let before = tokio::time::Instant::now();
        let frame = self.capture(&camera, tool, before)?;
        let at = if camera == SIM_BELT_CAMERA || self.virtual_camera(&camera).is_some() {
            before
        } else {
            tokio::time::Instant::now()
        };
        let shot = Arc::new(Shot {
            frame_id: self.frames.fetch_add(1, Ordering::Relaxed) + 1,
            captured_ms: now_ms(),
            at,
            frame,
        });
        self.last.lock().insert(camera.clone(), shot.clone());
        if job.image_size.is_none() {
            // The first picture sets the size the job's region and part sizes are in.
            job.image_size = Some([shot.frame.width, shot.frame.height]);
            let mut inner = self.inner.lock();
            if let Some(slot) = inner.stored.jobs.iter_mut().find(|j| j.id == job.id) {
                slot.image_size = job.image_size;
                save(&inner)?;
            }
        }
        Ok((job, camera, shot))
    }

    fn capture(
        &self,
        camera: &str,
        tool: Option<[f64; 2]>,
        at: tokio::time::Instant,
    ) -> Result<Frame> {
        if is_practice_camera(camera) && self.practice_board.load(Ordering::Relaxed) {
            return Ok(self.scene.render_board(tool));
        }
        if camera == SIM_CAMERA {
            return Ok(self.scene.render(tool));
        }
        if camera == SIM_BELT_CAMERA {
            return Ok(belt::render(&self.scene, self.belt_run(at), tool));
        }
        if let Some(path) = camera.strip_prefix("file:") {
            return self.picture_file(path);
        }
        if let Some(source) = self.virtual_camera(camera) {
            return Ok(source(at));
        }
        if is_industrial(camera) {
            #[cfg(feature = "industrial")]
            return self.industrial.grab(camera, self.settings_of(camera));
            #[cfg(not(feature = "industrial"))]
            return Err(Error::unsupported(
                "industrial cameras are not part of this build",
            ));
        }
        #[cfg(feature = "camera")]
        {
            self.cameras.grab(camera)
        }
        #[cfg(not(feature = "camera"))]
        {
            Err(Error::unsupported("cameras are not part of this build"))
        }
    }

    fn picture_file(&self, path: &str) -> Result<Frame> {
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some((stamp, frame)) = self.files.lock().get(path) {
            if *stamp == modified && modified.is_some() {
                return Ok(frame.as_ref().clone());
            }
        }
        let bytes = std::fs::read(path).map_err(|e| {
            Error::new(
                ErrorCode::NotFound,
                format!("The picture {path} cannot be read ({e})."),
            )
        })?;
        let frame = Frame::decode(&bytes)?;
        let mut files = self.files.lock();
        files.clear();
        files.insert(path.to_string(), (modified, Arc::new(frame.clone())));
        Ok(frame)
    }

    /// Pixels of `frame` → robot mm, when the camera is calibrated.
    fn fit_for(&self, camera: &str, frame: &Frame) -> Option<calib::Mapping> {
        let inner = self.inner.lock();
        let calibration = &inner
            .stored
            .setups
            .iter()
            .find(|s| s.camera == camera)?
            .calibration;
        Some(calib::mapping(calibration)?.for_width(frame.width))
    }

    /// Find a chessboard in a new picture of `camera` and fit it (lens and plane). Nothing is
    /// stored: the calibration step saves it with its points.
    pub fn find_board(
        &self,
        camera: &str,
        spec: BoardSpec,
        tool: Option<[f64; 2]>,
    ) -> Result<BoardCalibration> {
        let frame = self.capture(camera, tool, tokio::time::Instant::now())?;
        calib::board_calibration(&frame, spec).map_err(|e| Error::new(ErrorCode::NotFound, e))
    }
}

/// The parts of `job` on `frame`, with robot coordinates when there is a calibration.
fn locate(frame: &Frame, job: &VisionJob, fit: Option<&calib::Mapping>) -> Vec<FoundPart> {
    let mut found = detect::find(frame, job, fit);
    let Some(m) = fit else {
        return found;
    };
    for part in &mut found {
        let at = [part.u, part.v];
        let [x, y] = m.apply(at);
        part.x = Some(x);
        part.y = Some(y);
        match part.angle {
            Some(angle) => {
                part.length_mm = Some(m.length_mm(at, angle, part.length));
                part.width_mm = Some(m.length_mm(at, angle + 90.0, part.width));
                part.angle_robot = Some(m.angle_robot(at, angle));
            }
            None => {
                let size = m.mm_per_px(at);
                part.length_mm = Some(part.length * size);
                part.width_mm = Some(part.width * size);
            }
        }
    }
    found
}

fn save(inner: &Inner) -> Result<()> {
    let Some(dir) = &inner.dir else {
        return Ok(());
    };
    let stored = Stored {
        version: 1,
        ..inner.stored.clone()
    };
    let bytes = serde_json::to_vec_pretty(&stored)
        .map_err(|e| Error::internal(format!("cannot write vision.json ({e})")))?;
    // Write beside, then swap: a crash never leaves half a file.
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, dir.join(FILE))?;
    Ok(())
}

/// Whether two calibrations of one camera are for the same robot. One made before robots
/// were told apart (no robot) stands for any.
fn same_robot(a: &Calibration, b: &Calibration) -> bool {
    match (a.robot.as_deref(), b.robot.as_deref()) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(name: &str) -> VisionJob {
        VisionJob {
            name: name.to_string(),
            camera: Some(SIM_CAMERA.to_string()),
            ..VisionJob::default()
        }
    }

    #[test]
    fn jobs_are_created_checked_and_saved_with_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let vision = VisionService::new();
        vision.open(dir.path());
        let a = vision.save_job(job("  Sorting ")).unwrap();
        assert_eq!((a.id.as_str(), a.name.as_str()), ("job-1", "Sorting"));
        let b = vision.save_job(job("Boxes")).unwrap();
        assert_eq!(b.id, "job-2");
        assert_eq!(
            vision.save_job(job("sorting")).unwrap_err().code,
            ErrorCode::Conflict
        );
        assert!(vision.save_job(job("")).is_err());
        let mut bad = job("List");
        bad.output.list = "my list".into();
        assert!(vision.save_job(bad).is_err());
        assert_eq!(vision.job("BOXES").unwrap().id, "job-2");
        vision.delete_job("job-1").unwrap();
        assert!(vision.delete_job("job-1").is_err());

        let again = VisionService::new();
        again.open(dir.path());
        let state = again.state();
        assert_eq!(state.jobs.len(), 1);
        assert_eq!(state.jobs[0].name, "Boxes");
        assert_eq!(state.cameras[0].id, SIM_CAMERA);
        // Another project folder starts empty.
        let other = tempfile::tempdir().unwrap();
        again.open(other.path());
        assert!(again.state().jobs.is_empty());
    }

    #[test]
    fn a_camera_a_job_uses_stays_listed_and_says_it_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let vision = VisionService::new();
        vision.open(dir.path());
        for (name, camera) in [
            ("Gone", "usb:No Such Camera 7f3"),
            ("Picture", "file:/nowhere/shot.png"),
        ] {
            vision
                .save_job(VisionJob {
                    camera: Some(camera.to_string()),
                    ..job(name)
                })
                .unwrap();
        }
        let cameras = vision.state().cameras;
        let gone = cameras
            .iter()
            .find(|c| c.id == "usb:No Such Camera 7f3")
            .unwrap();
        assert_eq!(
            (gone.name.as_str(), gone.kind, gone.missing),
            ("No Such Camera 7f3", CameraKind::Usb, true)
        );
        let file = cameras
            .iter()
            .find(|c| c.id == "file:/nowhere/shot.png")
            .unwrap();
        assert!(!file.missing);
        // Cameras that are there are not marked.
        assert!(cameras
            .iter()
            .filter(|c| c.kind == CameraKind::Simulated)
            .all(|c| !c.missing));
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), b"{ not json").unwrap();
        let vision = VisionService::new();
        vision.open(dir.path());
        assert!(vision.state().jobs.is_empty());
        assert!(dir.path().join("vision.json.bad").exists());
    }

    #[test]
    fn a_picture_shows_parts_and_gets_robot_positions_once_calibrated() {
        let dir = tempfile::tempdir().unwrap();
        let vision = VisionService::new();
        vision.open(dir.path());
        let made = vision.save_job(job("Table")).unwrap();
        let first = vision
            .frame(&made.id, FrameOptions::default(), None)
            .unwrap();
        assert_eq!((first.width, first.height), (800, 600));
        assert!(!first.jpeg.is_empty() && first.found.is_empty() && !first.calibrated);
        assert_eq!(vision.job(&made.id).unwrap().image_size, Some([800, 600]));

        // Teach the red disc at the top left from a box around it.
        let scene = vision.scene();
        let [u, v] = scene.to_pixel(-65.0, 40.0);
        let sample = TeachBox {
            x: u - 50.0,
            y: v - 50.0,
            width: 100.0,
            height: 100.0,
        };
        let proposal = vision.teach(&made.id, sample, None).unwrap();
        assert_eq!(proposal.found, 4, "{proposal:?}");
        assert_eq!(proposal.quality, TeachQuality::Good);
        let mut with_part = vision.job(&made.id).unwrap();
        with_part.parts.push(proposal.part);
        vision.save_job(with_part).unwrap();

        let options = FrameOptions {
            image: false,
            ..FrameOptions::default()
        };
        let seen = vision.frame(&made.id, options, None).unwrap();
        assert!(seen.jpeg.is_empty());
        assert_eq!(seen.found.iter().filter(|f| f.unclear.is_none()).count(), 4);
        assert!(seen.found.iter().all(|f| f.x.is_none()));
        assert!(vision.detect(&made.id, None).is_err(), "no calibration yet");

        let calibration = vision
            .set_calibration(SIM_CAMERA, scene.calibration())
            .unwrap();
        assert!(calibration.fit.is_some() && calibration.updated_ms.is_some());
        let detection = vision.detect("table", None).unwrap();
        assert_eq!(detection.list, "Parts");
        assert_eq!(detection.parts.len(), 4);
        assert_eq!(detection.unclear, 1, "the two discs that touch");
        // Nearest to the robot's centre first.
        let reach: Vec<f64> = detection
            .parts
            .iter()
            .map(|p| p.x.unwrap().hypot(p.y.unwrap()))
            .collect();
        assert!(reach.windows(2).all(|w| w[0] <= w[1]), "{reach:?}");
        assert!((detection.parts[0].width_mm.unwrap() - 20.0).abs() < 0.6);

        // Forgetting the calibration takes the robot positions away again.
        vision
            .set_calibration(SIM_CAMERA, Calibration::default())
            .unwrap();
        assert!(vision.state().setups.is_empty());
    }

    #[test]
    fn a_picture_file_is_a_camera_too() {
        let dir = tempfile::tempdir().unwrap();
        let vision = VisionService::new();
        vision.open(dir.path());
        let path = dir.path().join("table.jpg");
        std::fs::write(&path, vision.scene().render(None).to_jpeg(92).unwrap()).unwrap();
        let mut from_file = job("File");
        from_file.camera = Some(format!("file:{}", path.display()));
        let made = vision.save_job(from_file).unwrap();
        let frame = vision
            .frame(&made.id, FrameOptions::default(), None)
            .unwrap();
        assert_eq!((frame.width, frame.height), (800, 600));
        assert!(vision
            .state()
            .cameras
            .iter()
            .any(|c| c.kind == CameraKind::File && c.name == "table.jpg"));
        let mut missing = vision.job(&made.id).unwrap();
        missing.camera = Some("file:/nowhere/at/all.png".into());
        vision.save_job(missing).unwrap();
        assert!(vision
            .frame(&made.id, FrameOptions::default(), None)
            .is_err());
    }

    #[test]
    fn the_practice_job_is_ready_to_run() {
        let vision = VisionService::new();
        let made = vision.practice(false).unwrap();
        assert_eq!(made.parts.len(), 4);
        let detection = vision.detect(PRACTICE_JOB, None).unwrap();
        assert_eq!(detection.parts.len(), 11, "{:?}", detection.parts);
        assert_eq!(detection.unclear, 1);
        // Asking again keeps one job, not two.
        let again = vision.practice(false).unwrap();
        assert_eq!(again.id, made.id);
        assert_eq!(vision.state().jobs.len(), 1);
    }

    #[test]
    fn the_camera_measures_how_fast_the_practice_belt_really_runs() {
        let vision = VisionService::new();
        vision.practice(true).unwrap();
        // The belt runs at 24 mm/s, not the 30 the job says, already full of parts.
        let start = tokio::time::Instant::now();
        vision.drive_practice_belt(Arc::new(move |at: tokio::time::Instant| {
            Some(270.0 + 24.0 * at.saturating_duration_since(start).as_secs_f64())
        }));
        let m = vision.measure_belt(BELT_PRACTICE_JOB, 2.0, None).unwrap();
        println!("{m:?}");
        assert!((m.velocity[0] - 24.0).abs() < 0.3, "{m:?}");
        assert!(m.velocity[1].abs() < 0.3, "{m:?}");
        // Debug builds draw the practice picture slowly: a handful of pictures is enough.
        assert!(m.tracks >= 2 && m.pictures >= 4, "{m:?}");
        // A still table: nothing moves.
        vision.practice(false).unwrap();
        let still = vision.measure_belt(PRACTICE_JOB, 1.0, None).unwrap();
        assert!(still.speed < 0.1, "{still:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_belt_practice_job_finds_the_parts_riding_past() {
        let vision = VisionService::new();
        // A while after the belt started: a few parts in view.
        tokio::time::advance(std::time::Duration::from_secs(9)).await;
        let made = vision.practice(true).unwrap();
        assert_eq!(made.parts.len(), 4);
        assert_eq!(made.belt.map(|b| b.velocity), Some(belt::BELT_VELOCITY));
        let (detection, at) = vision.detect_stamped(BELT_PRACTICE_JOB, None).unwrap();
        // Parts cut by the edge of the picture are left out; the others are where they are.
        let truth = vision.belt_parts(at);
        for found in &detection.parts {
            let (x, y) = (found.x.unwrap(), found.y.unwrap());
            let near = truth
                .iter()
                .map(|p| (p.item.x - x).hypot(p.item.y - y))
                .fold(f64::INFINITY, f64::min);
            assert!(near < 0.5, "{found:?} is {near} mm from every part");
        }
        // The part furthest along the belt comes first.
        let xs: Vec<f64> = detection.parts.iter().map(|p| p.x.unwrap()).collect();
        assert!(xs.len() >= 2, "{xs:?}");
        assert!(xs.windows(2).all(|w| w[0] >= w[1]), "{xs:?}");
        assert_eq!(vision.state().jobs.len(), 1);
    }
}
