//! The Vision service: the jobs and calibrations of the open project, pictures on request,
//! and the parts found on them in robot coordinates.
//!
//! Everything is saved in `vision.json` in the project folder as soon as it changes.
//! Pictures are taken when asked for (the panel asks a few times a second while it shows
//! one; a program asks once per `detect`), so nothing runs when nobody looks.

use crate::belt;
use crate::belt_speed;
use crate::bin;
use crate::calib;
use crate::detect;
use crate::external;
use crate::frame::Frame;
use crate::inspect;
use crate::light;
use crate::scene::Scene;
use crate::shape;
use crate::teach;
use base64::Engine as _;
use deltax_contract::files::{self, JsonFile};
use deltax_contract::*;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// How far the practice belt has run at a moment, mm; `None` when the source does not know.
pub type BeltDrive = Arc<dyn Fn(tokio::time::Instant) -> Option<f64> + Send + Sync>;
/// A camera that is not a device: it draws the picture of a moment itself (a virtual cell).
pub type CameraSource = Arc<dyn Fn(tokio::time::Instant) -> Frame + Send + Sync>;
/// Where a robot stands now (X, Y, Z, mm), for a camera that rides on it: the robot of the
/// camera's calibration, or with `None` the only robot. An error says why it is not known
/// (not homed, moving, no robot).
pub type RobotAt = Arc<dyn Fn(Option<&str>) -> Result<[f64; 3]> + Send + Sync>;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

mod calibration;
mod cameras;
mod capture;
mod detection;
mod detectors;
mod jobs;
mod parts;
mod practice;
mod training;

/// Id of the practice camera.
pub const SIM_CAMERA: &str = "sim";
/// Id of the practice camera over the practice belt.
pub const SIM_BELT_CAMERA: &str = "sim:belt";
/// Id of the practice camera over parts the colour of the table (to find by their shape).
pub const SIM_SHAPES_CAMERA: &str = "sim:shapes";
/// The practice camera over plates to check, good and bad.
pub const SIM_CHECKS_CAMERA: &str = "sim:checks";
/// The practice camera over labels with printed codes.
pub const SIM_CODES_CAMERA: &str = "sim:codes";
/// The practice camera over labels with a lot number and a date printed on them.
pub const SIM_TEXT_CAMERA: &str = "sim:text";
/// The practice camera over glossy parts whose reflections burn out.
pub const SIM_SHINY_CAMERA: &str = "sim:shiny";
/// The practice camera over clear parts on a backlight.
pub const SIM_CLEAR_CAMERA: &str = "sim:clear";
/// The practice depth camera over a bin with a pile of boxes.
pub const SIM_BIN_CAMERA: &str = "sim:bin";
/// The practice camera on the arm of the robot, over a table wider than one picture.
pub const SIM_ARM_CAMERA: &str = "sim:arm";
/// Two practice cameras side by side over the same wide table.
pub const SIM_LEFT_CAMERA: &str = "sim:left";
pub const SIM_RIGHT_CAMERA: &str = "sim:right";
/// Where the practice robot stands when the arm camera is calibrated, and where it is taken
/// to be when no simulated robot is connected (X, Y, Z, mm).
pub const PRACTICE_ARM_AT: [f64; 3] = [0.0, 0.0, -340.0];
/// Where the arm camera's picture is centred from the tool, mm.
pub const ARM_MOUNT: [f64; 2] = [25.0, -10.0];
/// Where the two side by side cameras look (the middle of their pictures, robot mm), and how
/// each is turned, degrees.
const LEFT_VIEW: ([f64; 2], f64) = ([-75.0, -5.0], 1.0);
const RIGHT_VIEW: ([f64; 2], f64) = ([75.0, -5.0], -1.5);
/// A robot at a Z this far from the one an arm camera was calibrated at gives no positions:
/// the camera sees the table bigger or smaller.
pub const ARM_Z_TOLERANCE: f64 = 0.5;
/// The practice camera over look-alike brass discs, laid out anew on request.
pub const SIM_KINDS_CAMERA: &str = "sim:kinds";
/// The most cameras a job adds to its own.
pub const MAX_MORE_CAMERAS: usize = 3;
const FILE: &str = "vision.json";
/// Name of the job [`VisionService::practice`] makes.
pub const PRACTICE_JOB: &str = "Practice";
/// Name of the job [`VisionService::practice`] makes for the practice belt.
pub const BELT_PRACTICE_JOB: &str = "Belt practice";
/// The job made by "Try checking parts": plates checked on the checking practice camera.
pub const CHECKS_PRACTICE_JOB: &str = "Checks practice";
/// The job made by "Try reading codes": the labels of the codes practice camera.
pub const CODES_PRACTICE_JOB: &str = "Codes practice";
/// Name of the job [`VisionService::practice_text`] makes.
pub const TEXT_PRACTICE_JOB: &str = "Text practice";
/// The jobs made by "Try shiny and clear parts": glossy parts with their glare left out,
/// and clear parts on a backlight.
pub const GLOSSY_PRACTICE_JOB: &str = "Glossy practice";
pub const CLEAR_PRACTICE_JOB: &str = "Clear practice";
/// The job made by "Try picking from a bin": the boxes of the practice bin.
pub const BIN_PRACTICE_JOB: &str = "Bin practice";
/// The jobs made by "Try a camera on the arm and two cameras": the wide table seen by the
/// camera on the arm, and by two cameras side by side.
pub const ARM_PRACTICE_JOB: &str = "Arm practice";
pub const WIDE_PRACTICE_JOB: &str = "Two cameras practice";
/// The job made by "Try telling look-alike parts apart".
pub const KINDS_PRACTICE_JOB: &str = "Kinds practice";
/// The most kinds a part is sorted into.
pub const MAX_KINDS: usize = 12;
/// The first `detect` of a job whose camera waits for its input line takes a picture the
/// line fired at most this long before.
pub const FIRED_LOOK_BACK: std::time::Duration = std::time::Duration::from_secs(2);

/// True for depth cameras: the practice bin, a 16-bit depth picture file (`depth:<path>`)
/// and a 3D camera's own program answering the Delta X 3D API (`3d:<address>`).
pub fn is_depth_camera(camera: &str) -> bool {
    camera == SIM_BIN_CAMERA || camera.starts_with("depth:") || camera.starts_with("3d:")
}

/// True for the ids of industrial cameras (GigE Vision, USB3 Vision).
pub fn is_industrial(camera: &str) -> bool {
    CameraKind::of(camera).0 == CameraKind::Industrial
}

/// The cameras the app draws itself, as they are listed.
const PRACTICE_CAMERAS: [(&str, &str); 13] = [
    (SIM_CAMERA, "Practice camera"),
    (SIM_BELT_CAMERA, "Practice belt"),
    (SIM_SHAPES_CAMERA, "Practice shapes"),
    (SIM_CHECKS_CAMERA, "Practice checks"),
    (SIM_CODES_CAMERA, "Practice codes"),
    (SIM_TEXT_CAMERA, "Practice text"),
    (SIM_SHINY_CAMERA, "Practice glossy"),
    (SIM_CLEAR_CAMERA, "Practice clear"),
    (SIM_BIN_CAMERA, "Practice bin (3D)"),
    (SIM_KINDS_CAMERA, "Practice look-alikes"),
    (SIM_ARM_CAMERA, "Practice on the arm"),
    (SIM_LEFT_CAMERA, "Practice wide, left"),
    (SIM_RIGHT_CAMERA, "Practice wide, right"),
];

/// True for the cameras over a scene of the practice hall: every one the app draws but the bin,
/// which has a place of its own.
pub fn is_practice_camera(camera: &str) -> bool {
    camera != SIM_BIN_CAMERA && PRACTICE_CAMERAS.iter().any(|(id, _)| *id == camera)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct Stored {
    version: u32,
    setups: Vec<CameraSetup>,
    jobs: Vec<VisionJob>,
    camera_settings: Vec<CameraSettings>,
    /// Practice parts made from 3D files (stage 33); their files are in `objects/`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    practice_parts: Vec<PracticePart>,
    /// The number of the last job made (see `next_id`).
    #[serde(skip_serializing_if = "is_zero")]
    last_job: u32,
    /// The highest revision given to a job or a calibration: one counter, never reused.
    revision: u64,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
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
    /// What a depth camera measured; `frame` is it drawn to look at.
    depth: Option<Arc<bin::DepthMap>>,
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

/// Where a program is in the pictures of a camera that waits for its input line: what it
/// has been handed so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TriggerCursor {
    /// The practice belt: up to when its sensor was looked at.
    at: Option<tokio::time::Instant>,
    /// An industrial camera: the number of the last picture handed over.
    seq: Option<u64>,
}

/// How far the project's robots reach from their base (mm), when the engine knows it.
pub type ReachFn = Arc<dyn Fn() -> Option<f64> + Send + Sync>;

/// The search area of a job as the camera sees it now, and the parts its finder sees there
/// ([`VisionService::search_found`]).
pub struct SearchFound {
    pub job: VisionJob,
    pub width: u32,
    pub height: u32,
    /// JPEG.
    pub jpeg: Vec<u8>,
    /// In pixels of the picture.
    pub found: Vec<FoundPart>,
}

pub struct VisionService {
    /// Told of every change of the set-up, whoever made it.
    bus: Bus,
    inner: Mutex<Inner>,
    scene: Scene,
    /// The table of the shapes practice camera.
    shapes: Scene,
    /// The table of the checking practice camera.
    checks: Scene,
    /// The labels of the codes practice camera.
    codes: Scene,
    texts: Scene,
    glossy: Scene,
    clear: Scene,
    /// The wide table of the arm camera and of the two cameras side by side.
    wide: Scene,
    /// Where a robot stands, for cameras on the arm (set by the engine).
    robot_at: Mutex<Option<RobotAt>>,
    /// The look-alike discs as they lie now: which layout, and its scene.
    kinds_layout: Mutex<(u64, Arc<Scene>)>,
    /// The practice bin, emptied as a program picks from it.
    pile: Mutex<bin::Pile>,
    /// When the practice belt started.
    belt_started: tokio::time::Instant,
    belt_drive: Mutex<Option<BeltDrive>>,
    /// The practice cameras show the practice chessboard instead of the table.
    practice_board: std::sync::atomic::AtomicBool,
    /// The lamp over the checking practice camera.
    checks_lamp: Mutex<crate::scene::Lamp>,
    frames: AtomicU64,
    /// The last picture of every camera: what the user is looking at when they teach.
    last: Mutex<HashMap<String, Arc<Shot>>>,
    /// The latest pictures given to programs, with their parts, newest last: a part a
    /// program writes down as failed is drawn on its own picture.
    given: Mutex<std::collections::VecDeque<(Arc<Shot>, Vec<FoundPart>)>>,
    /// Decoded picture files, until the file changes.
    files: Mutex<HashMap<String, PictureFile>>,
    /// Folder cameras: folder → the place of the picture each shows now.
    folders: Mutex<HashMap<String, usize>>,
    /// Cameras drawn by virtual cells: id → (name, source).
    virtual_cameras: Mutex<Vec<(String, String, CameraSource)>>,
    /// What the app knows of the jobs' external detectors.
    external: external::Detectors,
    /// The detectors the app starts itself (`detector.start`), once allowed on this computer.
    launcher: crate::launch::Launcher,
    /// The finders of installed plugins (set by the engine): plugin id → the port its helper
    /// answers at, when it runs.
    plugin_finders: Mutex<HashMap<String, u16>>,
    /// How far the project's robots reach from their base (mm), asked when a plugin's finder
    /// answers: a part further away is left out.
    plugin_reach: Mutex<Option<ReachFn>>,
    /// Only cameras the app draws or reads from a file, no external detector: the service of
    /// a dry run, which must not take a real camera from the app or start a program.
    practice_only: std::sync::atomic::AtomicBool,
    /// Where the practice parts truly are and what the simulated robots did to them.
    world: Mutex<crate::world::World>,
    /// The simulated robots' tools, hall X, Y, while the engine plays the practice world;
    /// `None`: it does not, and the practice cameras draw the tool they are given.
    world_tools: Mutex<Option<Vec<[f64; 2]>>>,
    /// The project's practice parts read from their files: id → model number.
    part_models: Mutex<HashMap<String, u32>>,
    /// The project's parts laid on the practice table; `None`: the parts built in.
    table_parts: Mutex<Option<Vec<crate::scene::SceneItem>>>,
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
        Self::with_bus(Bus::new())
    }

    /// A service whose changes are announced on `bus`.
    pub fn with_bus(bus: Bus) -> Self {
        Self {
            bus,
            inner: Mutex::new(Inner::default()),
            scene: Scene::new(),
            shapes: Scene::shapes(),
            checks: Scene::checks(),
            codes: Scene::codes(),
            texts: Scene::texts(),
            glossy: Scene::glossy(),
            clear: Scene::clear(),
            wide: Scene::wide(),
            robot_at: Mutex::new(None),
            kinds_layout: Mutex::new((0, Arc::new(Scene::kinds(0)))),
            pile: Mutex::new(bin::Pile::practice()),
            belt_started: tokio::time::Instant::now(),
            belt_drive: Mutex::new(None),
            practice_board: std::sync::atomic::AtomicBool::new(false),
            checks_lamp: Mutex::new(crate::scene::Lamp::SAME),
            frames: AtomicU64::new(0),
            last: Mutex::new(HashMap::new()),
            given: Mutex::new(std::collections::VecDeque::new()),
            files: Mutex::new(HashMap::new()),
            folders: Mutex::new(HashMap::new()),
            virtual_cameras: Mutex::new(Vec::new()),
            external: external::Detectors::new(),
            launcher: crate::launch::Launcher::new(),
            plugin_finders: Mutex::new(HashMap::new()),
            plugin_reach: Mutex::new(None),
            practice_only: std::sync::atomic::AtomicBool::new(false),
            world: Mutex::new(crate::world::World::new()),
            world_tools: Mutex::new(None),
            part_models: Mutex::new(HashMap::new()),
            table_parts: Mutex::new(None),
            #[cfg(feature = "camera")]
            cameras: crate::camera::Cameras::default(),
            #[cfg(feature = "industrial")]
            industrial: crate::industrial::Industrial::default(),
        }
    }

    /// Switch to the project in `dir`: read its `vision.json`, or start empty.
    pub fn open(&self, dir: &Path) {
        let path = dir.join(FILE);
        let stored = match files::load::<Stored>(&path) {
            JsonFile::Ok(stored) => stored,
            JsonFile::Missing | JsonFile::Corrupt(_) => Stored::default(),
        };
        let mut inner = self.inner.lock();
        inner.dir = Some(dir.to_path_buf());
        inner.stored = stored;
        // Fits are worked out, never trusted from the file.
        for setup in &mut inner.stored.setups {
            setup.calibration = calib::solved(setup.calibration.clone());
        }
        keep_practice_speed(&mut inner.stored);
        let Stored { jobs, setups, .. } = &inner.stored;
        let given = jobs.iter().map(|j| j.revision);
        let highest = given
            .chain(setups.iter().map(|s| s.calibration.revision))
            .max();
        inner.stored.revision = inner.stored.revision.max(highest.unwrap_or(0));
        drop(inner);
        self.last.lock().clear();
        self.load_practice_parts();
        self.lay_out_practice();
        // Another project's hall: its practice parts laid out afresh.
        self.world.lock().reset();
        self.launch_detectors();
    }

    /// Write the set-up and say that it changed: the only way it is saved. Said also when
    /// writing failed, since what the app works with has changed.
    fn keep(&self, inner: &Inner) -> Result<()> {
        let kept = write(inner);
        self.bus.emit(CoreEvent::Vision {});
        kept
    }
}

impl Stored {
    fn next_revision(&mut self) -> u64 {
        self.revision += 1;
        self.revision
    }
}

/// Before version 2 the practice belt took its speed from its job when that found marked
/// pouches, and ran at 30 mm/s whatever the job said when it did not. A project made for
/// pouches keeps the speed it was made for, now as the belt's own.
fn keep_practice_speed(stored: &mut Stored) {
    if stored.version >= 2 {
        return;
    }
    stored.version = 2;
    let Some(job) = stored.jobs.iter().find(|j| j.name == BELT_PRACTICE_JOB) else {
        return;
    };
    let Some(belt) = job.belt.as_ref().filter(|b| b.encoder.is_none()) else {
        return;
    };
    let [speed, across] = belt.velocity;
    let of_camera = |s: &CameraSettings| s.camera == SIM_BELT_CAMERA;
    let laid_out = stored.camera_settings.iter().position(of_camera);
    let pouches = job.parts.iter().any(|p| p.shape == PartShape::Marked)
        || laid_out
            .and_then(|i| stored.camera_settings[i].sim_parts.as_ref())
            .is_some_and(|l| l.parts.iter().any(|p| p.part.starts_with("pouch:")));
    if job.camera.as_deref() != Some(SIM_BELT_CAMERA)
        || !pouches
        || across != 0.0
        || !(10.0..=50.0).contains(&speed)
        || speed == belt::BELT_VELOCITY[0]
    {
        return;
    }
    match laid_out {
        Some(i) => stored.camera_settings[i].sim_speed = Some(speed),
        None => stored.camera_settings.push(CameraSettings {
            camera: SIM_BELT_CAMERA.to_string(),
            sim_speed: Some(speed),
            ..CameraSettings::default()
        }),
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn write(inner: &Inner) -> Result<()> {
    let Some(dir) = &inner.dir else {
        return Ok(());
    };
    let mut stored = Stored {
        version: 2,
        ..inner.stored.clone()
    };
    // Worked out when the project opens.
    for part in &mut stored.practice_parts {
        part.problem = None;
    }
    files::write_json(&dir.join(FILE), &stored)
}

#[cfg(test)]
mod tests;
