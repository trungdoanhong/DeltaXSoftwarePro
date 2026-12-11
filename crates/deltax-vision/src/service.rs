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

mod parts;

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
    camera.starts_with("gige:") || camera.starts_with("u3v:")
}

/// Refuse a way of taking pictures the job's camera cannot follow.
fn check_pictures(pictures: PictureTrigger, camera: Option<&str>) -> Result<()> {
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

/// True for the cameras the app draws itself.
pub fn is_practice_camera(camera: &str) -> bool {
    camera == SIM_CAMERA
        || camera == SIM_BELT_CAMERA
        || camera == SIM_SHAPES_CAMERA
        || camera == SIM_CHECKS_CAMERA
        || camera == SIM_CODES_CAMERA
        || camera == SIM_TEXT_CAMERA
        || camera == SIM_SHINY_CAMERA
        || camera == SIM_CLEAR_CAMERA
        || camera == SIM_ARM_CAMERA
        || camera == SIM_LEFT_CAMERA
        || camera == SIM_RIGHT_CAMERA
        || camera == SIM_KINDS_CAMERA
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
}

#[derive(Default)]
struct Inner {
    dir: Option<PathBuf>,
    stored: Stored,
}

/// A decoded picture file and when the file was last changed.
type PictureFile = (Option<SystemTime>, Arc<Frame>);

/// Pictures given to programs that are kept to draw a failed part on.
const GIVEN_PICTURES: usize = 24;

/// The pictures a folder camera shows, by file extension.
const FOLDER_PICTURES: [&str; 4] = ["png", "jpg", "jpeg", "bmp"];

/// The pictures of a folder, sorted by name; hidden files are left out.
fn folder_pictures(dir: &str) -> Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(dir).map_err(|e| {
        Error::new(
            ErrorCode::NotFound,
            format!("The folder {dir} cannot be read ({e})."),
        )
    })?;
    let mut found: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.is_file())
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().to_string();
            let picture = path
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| FOLDER_PICTURES.contains(&x.to_ascii_lowercase().as_str()));
            (picture && !name.starts_with('.')).then(|| (name.to_lowercase(), path))
        })
        .collect();
    found.sort();
    Ok(found.into_iter().map(|(_, path)| path).collect())
}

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
        Self {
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

    /// From now on take pictures only with cameras the app draws (the practice cameras, the
    /// virtual ones) or reads from a file, and ask no external detector: the service of a dry
    /// run. Detectors it started are stopped.
    pub fn keep_to_practice(&self) {
        self.practice_only.store(true, Ordering::SeqCst);
        self.launcher.stop_all();
    }

    /// True for a camera a dry run may use: one the app draws or a picture file.
    pub fn is_simulated_camera(&self, camera: &str) -> bool {
        is_practice_camera(camera)
            || camera == SIM_BIN_CAMERA
            || camera.starts_with("file:")
            || camera.starts_with("folder:")
            || camera.starts_with("depth:")
            || self.virtual_camera(camera).is_some()
    }

    fn practice_only(&self) -> bool {
        self.practice_only.load(Ordering::SeqCst)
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

    /// What the shapes practice camera shows.
    pub fn shapes_scene(&self) -> &Scene {
        &self.shapes
    }

    /// What the checking practice camera shows.
    pub fn checks_scene(&self) -> &Scene {
        &self.checks
    }

    /// What the codes practice camera shows.
    pub fn codes_scene(&self) -> &Scene {
        &self.codes
    }

    /// What the text practice camera shows.
    pub fn texts_scene(&self) -> &Scene {
        &self.texts
    }

    pub fn glossy_scene(&self) -> &Scene {
        &self.glossy
    }

    pub fn clear_scene(&self) -> &Scene {
        &self.clear
    }

    /// The parts on the practice belt at `at` (tests compare where a robot picks with this).
    pub fn belt_parts(&self, at: tokio::time::Instant) -> Vec<belt::BeltPart> {
        belt::parts_after(&self.belt_recipe_now(), self.belt_run(at))
    }

    /// Where robots stand, for cameras on the arm: the engine answers from its devices.
    pub fn use_robot_position(&self, robot_at: RobotAt) {
        *self.robot_at.lock() = Some(robot_at);
    }

    /// Where `robot` (or the only robot) stands now; `NotFound` when there is no robot.
    fn robot_now(&self, robot: Option<&str>) -> Result<[f64; 3]> {
        let source = self.robot_at.lock().clone();
        match source {
            Some(at) => at(robot),
            None => Err(Error::new(ErrorCode::NotFound, "No robot is connected.")),
        }
    }

    /// The look-alike discs as the practice camera sees them now.
    pub fn kinds_scene(&self) -> Arc<Scene> {
        self.kinds_layout.lock().1.clone()
    }

    /// Lay the look-alike discs out anew (another layout, a new picture to try the kinds
    /// on); answers which layout lies now.
    pub fn next_practice_layout(&self) -> u64 {
        let mut now = self.kinds_layout.lock();
        let next = now.0 + 1;
        *now = (next, Arc::new(Scene::kinds(next)));
        next
    }

    /// The wide practice table.
    pub fn wide_scene(&self) -> &Scene {
        &self.wide
    }

    /// The wide table as `camera` sees it now (`tool`: where the simulated robot is).
    pub fn wide_view(&self, camera: &str, tool: Option<[f64; 2]>) -> Option<Scene> {
        let (centre, turn) = match camera {
            SIM_ARM_CAMERA => {
                // It follows the robot whose place gives its parts' positions.
                let at = match self.robot_now(None) {
                    Ok(p) => [p[0], p[1]],
                    Err(_) => tool.unwrap_or([PRACTICE_ARM_AT[0], PRACTICE_ARM_AT[1]]),
                };
                ([at[0] + ARM_MOUNT[0], at[1] + ARM_MOUNT[1]], 0.0)
            }
            SIM_LEFT_CAMERA => LEFT_VIEW,
            SIM_RIGHT_CAMERA => RIGHT_VIEW,
            _ => return None,
        };
        Some(self.wide.seen_from(centre, turn))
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

    /// Put another lamp over the checking practice camera (to practise checking when the
    /// light changes).
    pub fn set_checks_lamp(&self, lamp: crate::scene::Lamp) {
        *self.checks_lamp.lock() = lamp;
    }

    pub fn practice_board_shown(&self) -> bool {
        self.practice_board.load(Ordering::Relaxed)
    }

    // ── the practice world ──

    /// The practice grounds in the hall at `at`: the table and the belt where their cameras
    /// hang, each only when a job looks with that camera.
    pub fn practice_grounds(&self, at: tokio::time::Instant) -> crate::world::Grounds {
        let (table, belt) = {
            let inner = self.inner.lock();
            let used = |camera: &str| {
                inner
                    .stored
                    .jobs
                    .iter()
                    .any(|j| j.camera.as_deref() == Some(camera))
            };
            let place = |camera: &str| {
                inner
                    .stored
                    .camera_settings
                    .iter()
                    .find(|s| s.camera == camera)
                    .and_then(|s| s.sim_place)
                    .unwrap_or_default()
            };
            (
                used(SIM_CAMERA).then(|| place(SIM_CAMERA)),
                used(SIM_BELT_CAMERA).then(|| place(SIM_BELT_CAMERA)),
            )
        };
        crate::world::Grounds {
            table,
            belt: belt.map(|place| (place, self.belt_run(at))),
        }
    }

    /// The engine plays the practice world with these tools (hall X, Y of every simulated
    /// robot), or stops with `None`: the practice cameras then draw the tool they are given.
    pub fn set_practice_tools(&self, tools: Option<Vec<[f64; 2]>>) {
        *self.world_tools.lock() = tools;
    }

    /// The tool of simulated robot `robot` switched on at hall X, Y and its own Z: it takes
    /// the practice part under it, if any. `None` when no practice ground is in the hall.
    pub fn practice_grab(
        &self,
        robot: &str,
        tool: [f64; 3],
        surface_z: Option<f64>,
    ) -> Option<crate::world::WorldEventKind> {
        let grounds = self.practice_grounds(tokio::time::Instant::now());
        if grounds == crate::world::Grounds::default() {
            return None;
        }
        let table = self.table_items();
        Some(
            self.world
                .lock()
                .grab(robot, tool, surface_z, &table, &grounds, now_ms()),
        )
    }

    /// The tool of simulated robot `robot` switched off at hall X, Y: what it held lies there.
    pub fn practice_release(&self, robot: &str, tool: [f64; 2], turned: f64) {
        let grounds = self.practice_grounds(tokio::time::Instant::now());
        self.world
            .lock()
            .release(robot, tool, turned, &grounds, now_ms());
    }

    /// What the practice world counted, its latest tool switches and what each robot holds.
    pub fn practice_world(
        &self,
    ) -> (
        crate::world::WorldCounts,
        Vec<crate::world::WorldEvent>,
        Vec<(String, crate::scene::SceneItem)>,
    ) {
        let world = self.world.lock();
        (world.counts(), world.events(), world.holding())
    }

    /// What the practice world counted, without its events.
    pub fn practice_counts(&self) -> crate::world::WorldCounts {
        self.world.lock().counts()
    }

    /// Whether a practice table or belt is in the hall (a vision job uses its camera).
    pub fn practice_hall_open(&self) -> bool {
        self.practice_grounds(tokio::time::Instant::now()) != crate::world::Grounds::default()
    }

    /// Lay the practice parts out again and count from zero.
    pub fn reset_practice_world(&self) {
        self.world.lock().reset();
    }

    /// The practice table or belt as the world has it now, with every simulated tool; `None`
    /// while the engine does not play the world.
    fn world_picture(&self, camera: &str, at: tokio::time::Instant) -> Option<Frame> {
        let tools = self.world_tools.lock().clone()?;
        let grounds = self.practice_grounds(at);
        let belt_camera = camera == SIM_BELT_CAMERA;
        let ground = if belt_camera {
            grounds.belt.map(|(p, _)| p)
        } else {
            grounds.table
        };
        let (place, items) = match ground {
            Some(place) => {
                let table = self.table_items();
                (
                    place,
                    self.world.lock().items_on(belt_camera, &table, &grounds),
                )
            }
            // No job looks with this camera yet: its parts as they are laid out.
            None => {
                let place = self
                    .settings_of(camera)
                    .and_then(|s| s.sim_place)
                    .unwrap_or_default();
                let items = if belt_camera {
                    belt::parts_after(&self.belt_recipe_now(), self.belt_run(at))
                        .into_iter()
                        .map(|p| p.item)
                        .collect()
                } else {
                    self.table_items()
                };
                (place, items)
            }
        };
        let mut frame = if belt_camera {
            belt::render_items(&self.scene, &items, None)
        } else {
            self.scene.render_items(&items, None)
        };
        let seen: Vec<[f64; 2]> = tools.iter().map(|&t| place.from_hall(t)).collect();
        self.scene.paint_tools(&mut frame, &seen);
        if belt_camera {
            return self.practice_hdr(camera, frame).ok();
        }
        Some(frame)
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
        drop(inner);
        self.last.lock().clear();
        self.load_practice_parts();
        self.lay_out_practice();
        // Another project's hall: its practice parts laid out afresh.
        self.world.lock().reset();
        self.launch_detectors();
    }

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
    fn launch_detectors(&self) {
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

    fn external_state(&self, jobs: &[VisionJob]) -> ExternalState {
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
            CameraInfo {
                id: SIM_SHAPES_CAMERA.to_string(),
                name: "Practice shapes".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_CHECKS_CAMERA.to_string(),
                name: "Practice checks".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_CODES_CAMERA.to_string(),
                name: "Practice codes".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_TEXT_CAMERA.to_string(),
                name: "Practice text".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_SHINY_CAMERA.to_string(),
                name: "Practice glossy".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_CLEAR_CAMERA.to_string(),
                name: "Practice clear".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_KINDS_CAMERA.to_string(),
                name: "Practice look-alikes".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_ARM_CAMERA.to_string(),
                name: "Practice on the arm".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_LEFT_CAMERA.to_string(),
                name: "Practice wide, left".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_RIGHT_CAMERA.to_string(),
                name: "Practice wide, right".to_string(),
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
            if let Some(dir) = id.strip_prefix("folder:") {
                let place = self.folder_place(dir);
                cameras.push(CameraInfo {
                    id: id.clone(),
                    name: Path::new(dir)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| dir.to_string()),
                    kind: CameraKind::Folder,
                    missing: place.is_err(),
                    folder: place.ok().map(|(place, _)| place),
                    ..CameraInfo::default()
                });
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
            practice_parts: inner.stored.practice_parts.clone(),
            external: self.external_state(&inner.stored.jobs),
        }
    }

    /// The picture a folder camera shows now, and its path (`None` when the folder holds
    /// none). An error when the folder cannot be read.
    fn folder_place(&self, dir: &str) -> Result<(FolderPlace, Option<PathBuf>)> {
        let pictures = folder_pictures(dir)?;
        let at = self
            .folders
            .lock()
            .get(dir)
            .copied()
            .unwrap_or(0)
            .min(pictures.len().saturating_sub(1));
        let path = pictures.get(at).cloned();
        let place = FolderPlace {
            at,
            count: pictures.len(),
            name: path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
        };
        Ok((place, path))
    }

    /// Move a folder camera (`folder:<path>`) `by` pictures on (back when negative), round
    /// from the last picture to the first. Other cameras: an error.
    pub fn turn_folder(&self, camera: &str, by: i64) -> Result<FolderPlace> {
        let Some(dir) = camera.strip_prefix("folder:") else {
            return Err(Error::invalid(format!(
                "Camera \"{camera}\" is not a folder of pictures."
            )));
        };
        let (place, _) = self.folder_place(dir)?;
        if place.count == 0 {
            return Err(Error::new(
                ErrorCode::NotFound,
                format!("The folder {dir} holds no pictures (png, jpg, jpeg, bmp)."),
            ));
        }
        let count = place.count as i64;
        let at = (place.at as i64 + by).rem_euclid(count) as usize;
        self.folders.lock().insert(dir.to_string(), at);
        Ok(self.folder_place(dir)?.0)
    }

    /// [`VisionService::turn_folder`], answering the state.
    pub fn step_folder(&self, camera: &str, by: i64) -> Result<VisionState> {
        self.turn_folder(camera, by)?;
        Ok(self.state())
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
        if let Some(place) = settings.sim_place {
            if !is_practice_camera(&settings.camera) {
                return Err(Error::invalid(
                    "Only a practice camera hangs in the practice hall: a real camera is where it is.",
                ));
            }
            if !place.is_valid() {
                return Err(Error::invalid(
                    "Where the practice camera hangs must be numbers within 100 m.",
                ));
            }
        }
        if let Some(layout) = &settings.sim_parts {
            self.check_practice_layout(&settings.camera, layout)?;
        }
        if settings.hdr && settings.exposure_us.is_none() && !is_practice_camera(&settings.camera) {
            return Err(Error::invalid(
                "HDR takes three pictures around the exposure set: give the camera an exposure first.",
            ));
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
            let empty = settings.exposure_us.is_none()
                && settings.gain.is_none()
                && !settings.hdr
                && settings.sim_place.is_none()
                && settings.sim_parts.is_none();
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
        self.lay_out_practice();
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
        save(&inner)?;
        drop(inner);
        self.launch_detectors();
        Ok(())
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
        let mut problem = None;
        // The picture still shows when a camera on the arm does not know where the robot is.
        let fit = self.fit_now(&camera, &shot.frame).unwrap_or_else(|e| {
            problem = Some(e.message);
            None
        });
        let (found, ignored) = if options.detect {
            // The panel still shows the picture when the detector cannot answer.
            self.locate(&shot, &job, fit.as_ref(), false)
                .unwrap_or_else(|e| {
                    problem = Some(e.message);
                    Default::default()
                })
        } else {
            Default::default()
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
            calibrated: match &job.bin {
                Some(pick) => pick.fit.is_some(),
                None => fit.is_some(),
            },
            captured_ms: shot.captured_ms,
            belt: None,
            problem,
            ignored,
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

    /// What a program gets: a new picture, the parts that may be picked, in pick order, in
    /// robot coordinates. Fails when the camera has no calibration.
    pub fn detect(&self, job: &str, tool: Option<[f64; 2]>) -> Result<Detection> {
        self.detect_stamped(job, tool)
            .map(|(detection, _)| detection)
    }

    /// Write picture `frame_id` (one given to a program lately) to `dest` as a JPEG, with the
    /// part at `at` (frame pixels) outlined in red. `false`: the picture is gone already.
    pub fn save_part_picture(&self, frame_id: u64, at: [f64; 2], dest: &Path) -> Result<bool> {
        let found = self
            .given
            .lock()
            .iter()
            .rev()
            .find(|(shot, _)| shot.frame_id == frame_id)
            .cloned();
        let Some((shot, parts)) = found else {
            return Ok(false);
        };
        let mut frame = shot.frame.clone();
        let part = parts.iter().min_by(|a, b| {
            let d = |p: &FoundPart| (p.u - at[0]).hypot(p.v - at[1]);
            d(a).total_cmp(&d(b))
        });
        if let Some(part) = part {
            let [cu, cv] = part.box_centre.unwrap_or([part.u, part.v]);
            // On screen v grows downwards, the angle is counter-clockwise.
            let a = part.angle.unwrap_or(0.0).to_radians();
            let (c, s) = (a.cos(), -a.sin());
            let (hl, hw) = (part.length / 2.0 + 4.0, part.width / 2.0 + 4.0);
            let corner = |x: f64, y: f64| [cu + x * c - y * s, cv + x * s + y * c];
            let box_ = [
                corner(hl, hw),
                corner(-hl, hw),
                corner(-hl, -hw),
                corner(hl, -hw),
            ];
            let thick = (frame.width.max(frame.height) as f64 / 300.0).max(2.0);
            for k in 0..4 {
                frame.draw_line(box_[k], box_[(k + 1) % 4], [230, 30, 30], thick);
            }
        }
        if let Some(folder) = dest.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(dest, frame.to_jpeg(85)?)?;
        Ok(true)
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
        self.sighting(job, &camera, &shot, tool)
    }

    /// The pictures the input line of `job`'s camera fired since `cursor`, oldest first, each
    /// stamped with the moment it was taken, and `cursor` moved past them. The first call
    /// sets the camera to wait for its line and hands over nothing. On the practice belt a
    /// sensor across the middle of the picture fires as each part's centre passes it.
    pub fn sight_triggered(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
        cursor: &mut TriggerCursor,
    ) -> Result<Vec<Sighting>> {
        let (job, camera, shots) = self.fired(job, tool, cursor, false)?;
        let mut sightings = Vec::new();
        for shot in shots {
            self.last.lock().insert(camera.clone(), shot.clone());
            sightings.push(self.sighting(job.clone(), &camera, &shot, None)?);
        }
        Ok(sightings)
    }

    /// What a program's `detect` takes when the camera of `job` waits for its input line:
    /// the newest picture the line fired since `cursor` (on the first call, one fired in the
    /// last [`FIRED_LOOK_BACK`]), and `cursor` moved past every one fired meanwhile. `None`:
    /// none fired since.
    pub fn sight_fired(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
        cursor: &mut TriggerCursor,
    ) -> Result<Option<Sighting>> {
        let (job, camera, shots) = self.fired(job, tool, cursor, true)?;
        let Some(shot) = shots.into_iter().last() else {
            return Ok(None);
        };
        self.last.lock().insert(camera.clone(), shot.clone());
        self.sighting(job, &camera, &shot, None).map(Some)
    }

    /// Whether the camera of `job` takes its pictures when its input line fires.
    pub fn waits_for_line(&self, job: &str) -> Result<bool> {
        Ok(matches!(
            self.job(job)?.belt.map(|b| b.pictures),
            Some(PictureTrigger::Line { .. })
        ))
    }

    /// The pictures the input line of `job`'s camera fired since `cursor`, oldest first,
    /// `cursor` moved past them. A first call hands over nothing (it sets the camera to
    /// wait), or with `look_back` what fired in the last [`FIRED_LOOK_BACK`].
    fn fired(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
        cursor: &mut TriggerCursor,
        look_back: bool,
    ) -> Result<(VisionJob, String, Vec<Arc<Shot>>)> {
        let job = self.job(job)?;
        let Some(PictureTrigger::Line {
            line,
            falling,
            strobe,
        }) = job.belt.as_ref().map(|b| b.pictures)
        else {
            return Err(Error::invalid(format!(
                "Vision job \"{}\" does not take its pictures on a trigger.",
                job.name
            )));
        };
        let camera = job.camera.clone().unwrap_or_default();
        let shots = if camera == SIM_BELT_CAMERA {
            let _ = (line, falling, strobe);
            let now = tokio::time::Instant::now();
            let back = look_back.then(|| now.checked_sub(FIRED_LOOK_BACK).unwrap_or(now));
            match cursor.at.replace(now).or(back) {
                Some(since) => self.sensor_shots(since, now, tool, look_back)?,
                None => Vec::new(),
            }
        } else if is_industrial(&camera) {
            #[cfg(feature = "industrial")]
            {
                let trigger = crate::industrial::LineTrigger {
                    line,
                    falling,
                    strobe,
                };
                let first = cursor.seq.is_none();
                let taken = self.industrial.triggered(
                    &camera,
                    self.settings_of(&camera),
                    trigger,
                    Some(cursor.seq.unwrap_or(0)),
                )?;
                cursor.seq = Some(taken.last().map_or(cursor.seq.unwrap_or(0), |t| t.seq));
                taken
                    .into_iter()
                    // Pictures kept before this program came are not its own, but `detect`
                    // takes one fired just before it asked.
                    .filter(|t| !first || (look_back && t.at.elapsed() <= FIRED_LOOK_BACK))
                    .map(|t| self.shot_of(t))
                    .collect()
            }
            #[cfg(not(feature = "industrial"))]
            {
                return Err(Error::unsupported(
                    "industrial cameras are not part of this build",
                ));
            }
        } else {
            return Err(Error::invalid(format!(
                "The camera of vision job \"{}\" has no input line: only an industrial camera (or the practice belt) takes pictures on a trigger.",
                job.name
            )));
        };
        Ok((job, camera, shots))
    }

    /// The practice belt's sensor: one picture as each part's centre passes the middle of
    /// the picture between `since` and `until` (or the last one only), taken at that moment;
    /// with HDR, merged from three exposures taken then.
    fn sensor_shots(
        &self,
        since: tokio::time::Instant,
        until: tokio::time::Instant,
        tool: Option<[f64; 2]>,
        newest_only: bool,
    ) -> Result<Vec<Arc<Shot>>> {
        let (from, to) = (self.belt_run(since), self.belt_run(until));
        let mut runs = belt::crossings(&self.belt_recipe_now(), self.scene.centre[0], from, to);
        if newest_only && runs.len() > 1 {
            runs.drain(..runs.len() - 1);
        }
        runs.into_iter()
            .map(|run| {
                // The belt only runs forward: halve the time until it had run that far.
                let (mut lo, mut hi) = (since, until);
                for _ in 0..48 {
                    let mid = lo + (hi - lo) / 2;
                    if self.belt_run(mid) < run {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let ago = (until - hi).as_millis() as u64;
                let frame = self.practice_hdr(
                    SIM_BELT_CAMERA,
                    belt::render(&self.scene, &self.belt_recipe_now(), run, tool),
                )?;
                Ok(Arc::new(Shot {
                    frame_id: self.frames.fetch_add(1, Ordering::Relaxed) + 1,
                    captured_ms: now_ms().saturating_sub(ago),
                    at: hi,
                    frame,
                    depth: None,
                }))
            })
            .collect()
    }

    /// A practice camera's picture `frame` as it shows it: with HDR on, merged from three
    /// exposures of it.
    fn practice_hdr(&self, camera: &str, frame: Frame) -> Result<Frame> {
        if !self.settings_of(camera).is_some_and(|s| s.hdr) {
            return Ok(frame);
        }
        let frames: Vec<Frame> = light::HDR_EXPOSURES
            .iter()
            .map(|&k| light::exposed(&frame, k))
            .collect();
        light::fuse(&frames)
    }

    #[cfg(feature = "industrial")]
    fn shot_of(&self, taken: crate::industrial::Taken) -> Arc<Shot> {
        let ago = taken.at.elapsed();
        Arc::new(Shot {
            frame_id: self.frames.fetch_add(1, Ordering::Relaxed) + 1,
            captured_ms: now_ms().saturating_sub(ago.as_millis() as u64),
            at: tokio::time::Instant::from_std(taken.at),
            frame: taken.frame,
            depth: None,
        })
    }

    fn sighting(
        &self,
        job: VisionJob,
        camera: &str,
        shot: &Arc<Shot>,
        tool: Option<[f64; 2]>,
    ) -> Result<Sighting> {
        let not_calibrated = |camera: &str| {
            Error::invalid(format!(
                "The camera {camera} of vision job \"{}\" is not calibrated, so it cannot give robot positions. Open Vision, step Calibration.",
                job.name
            ))
        };
        // A bin job has the depth camera's own calibration (checked by `locate`).
        let fit = match &job.bin {
            Some(_) => None,
            None => Some(
                self.fit_now(camera, &shot.frame)?
                    .ok_or_else(|| not_calibrated(camera))?,
            ),
        };
        let (all, _) = self.locate(shot, &job, fit.as_ref(), true)?;
        let (mut unclear, mut parts): (Vec<FoundPart>, Vec<FoundPart>) =
            all.into_iter().partition(|f| f.unclear.is_some());
        let mut views = Vec::new();
        // The job's other cameras: each its own picture, the whole of it (the search area is
        // drawn on the first camera's picture). A part two cameras see is listed once.
        let mut more_shots = Vec::new();
        for other in &job.more_cameras {
            let other_shot = self.shot_from(other, &job, tool)?;
            let other_fit = self
                .fit_now(other, &other_shot.frame)?
                .ok_or_else(|| not_calibrated(other))?;
            let whole = VisionJob {
                region: None,
                ..job.clone()
            };
            let (seen, _) = self.locate(&other_shot, &whole, Some(&other_fit), true)?;
            let mut kept = Vec::new();
            for part in seen {
                if part.unclear.is_some() {
                    unclear.push(part);
                } else if !parts.iter().any(|p| same_part(p, &part, false)) {
                    kept.push(part);
                }
            }
            parts.extend(kept.iter().cloned());
            views.push(view_of(&other_shot.frame, &whole, &other_fit));
            more_shots.push((other_shot, kept));
        }
        let key = |f: &FoundPart| -> f64 {
            let (x, y) = (f.x.unwrap_or(0.0), f.y.unwrap_or(0.0));
            match job.output.order {
                PickOrder::NearestRobot => x.hypot(y),
                PickOrder::ByX => x,
                PickOrder::ByY => y,
                PickOrder::Largest => -(f.width * f.length),
                PickOrder::Highest => -f.z.unwrap_or(0.0),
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
        // A part at the edge of one picture that another camera sees whole is not unclear.
        let unclear = if job.more_cameras.is_empty() {
            unclear.len() as u32
        } else {
            let mut doubtful: Vec<FoundPart> = Vec::new();
            for part in unclear {
                let near = |p: &FoundPart| same_part(p, &part, true);
                if !parts.iter().any(near) && !doubtful.iter().any(near) {
                    doubtful.push(part);
                }
            }
            doubtful.len() as u32
        };
        let mut view = match (&job.bin, &fit) {
            (_, Some(fit)) => view_of(&shot.frame, &job, fit),
            // The inside of the bin.
            (Some(pick), None) => bin_corners(pick),
            (None, None) => unreachable!("a job without a bin has a calibration here"),
        };
        if !views.is_empty() {
            // Several cameras: the box round everything they look at.
            views.push(view);
            let all = views.iter().flatten();
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in all {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            view = [
                [lo[0], lo[1]],
                [hi[0], lo[1]],
                [hi[0], hi[1]],
                [lo[0], hi[1]],
            ];
        }
        {
            let mut given = self.given.lock();
            let first: Vec<FoundPart> = parts
                .iter()
                .filter(|p| !more_shots.iter().any(|(_, kept)| kept.contains(p)))
                .cloned()
                .collect();
            for (one, its) in std::iter::once((shot.clone(), first)).chain(more_shots) {
                if given.len() >= GIVEN_PICTURES {
                    given.pop_front();
                }
                given.push_back((one, its));
            }
        }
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
            let fit = self.fit_now(&camera, &shot.frame)?.ok_or_else(|| {
                Error::invalid(format!(
                    "The camera of vision job \"{}\" is not calibrated: the belt speed is measured in robot mm. Open Vision, step Calibration.",
                    job.name
                ))
            })?;
            let parts = self
                .locate(&shot, &job, Some(&fit), true)?
                .0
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
            detector: None,
            light: Default::default(),
            bin: None,
            more_cameras: Vec::new(),
        };
        if belt {
            job.belt = Some(Belt {
                velocity: belt::BELT_VELOCITY,
                encoder: None,
                encoder_scale: 1.0,
                conveyor: None,
                picture_delay_ms: 0.0,
                pictures: Default::default(),
                width: None,
                sensor: None,
            });
            job.output = JobOutput {
                list: "BeltParts".to_string(),
                order: PickOrder::FirstToLeave,
                max_parts: None,
                keep_failed: false,
            };
        }
        let mut kinds: Vec<&str> = Vec::new();
        for item in self.scene.items.iter().filter(|i| !i.touching) {
            if kinds.contains(&item.kind) {
                continue;
            }
            kinds.push(item.kind);
            let reach = item.shape.reach() / self.scene.mm_per_px + 6.0;
            let [u, v] = self.scene.to_pixel(item.x, item.y);
            let sample = TeachBox {
                x: u - reach,
                y: v - reach,
                width: 2.0 * reach,
                height: 2.0 * reach,
                ..Default::default()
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

    /// A job on the checking practice camera, made the way a user would: a good plate taught
    /// by its outline, with its length, its hole, its mark and its surface checked, and the
    /// camera calibrated. Every bad plate then fails, every good one passes.
    pub fn practice_checks(&self) -> Result<VisionJob> {
        let scene = &self.checks;
        let frame = scene.render(None);
        let mut job = VisionJob {
            id: self
                .job(CHECKS_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: CHECKS_PRACTICE_JOB.to_string(),
            camera: Some(SIM_CHECKS_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Plates".to_string(),
                ..JobOutput::default()
            },
            ..VisionJob::default()
        };
        let good = *scene
            .items
            .iter()
            .find(|i| i.kind == "Good")
            .ok_or_else(|| Error::internal("the checking practice has no good plate"))?;
        let [u, v] = scene.to_pixel(good.x, good.y);
        let reach = good.shape.reach() / scene.mm_per_px + 8.0;
        let sample = TeachBox {
            x: (u - reach).round(),
            y: (v - reach).round(),
            width: (2.0 * reach).round(),
            height: (2.0 * reach).round(),
            by: Some(TeachBy::Shape),
            ..Default::default()
        };
        let mut part = teach::propose(&frame, &job, sample.clone())?.part;
        let model = part
            .model
            .as_ref()
            .ok_or_else(|| Error::internal("the practice plate has no outline"))?;
        // Sample pixels are frame pixels less the corner of the crop (kept whole: k = 1).
        let k = model.pixel;
        let crop = [sample.x - model.area.x * k, sample.y - model.area.y * k];
        let at = |along: f64, across: f64| {
            let (s, c) = good.angle.to_radians().sin_cos();
            let [u, v] = scene.to_pixel(
                good.x + along * c - across * s,
                good.y + along * s + across * c,
            );
            [(u - crop[0]) / k, (v - crop[1]) / k]
        };
        let square = |along: f64, side: f64| {
            let [x, y] = at(along, 0.0);
            let h = side / 2.0 / scene.mm_per_px / k;
            VisionRegion {
                x: x - h,
                y: y - h,
                width: 2.0 * h,
                height: 2.0 * h,
            }
        };
        let check = |id, name: &str, kind, min, max| PartCheck {
            id,
            name: name.to_string(),
            kind,
            min,
            max,
            enabled: true,
        };
        let hole_at = crate::scene::Plate::HOLE_AT;
        part.name = "Plate".to_string();
        // A bad plate looks less like the good one: found anyway, to be checked.
        part.finder = Finder::Shape { min_score: 0.6 };
        part.checks = vec![
            check(
                1,
                "Length",
                CheckKind::Distance {
                    from: at(-24.0, -7.0),
                    to: at(24.0, -7.0),
                },
                Some(39.5),
                Some(40.5),
            ),
            check(
                2,
                "Hole",
                CheckKind::Circle {
                    area: square(hole_at, 13.0),
                    max_offset: Some(0.5),
                },
                Some(7.6),
                Some(8.4),
            ),
            check(
                3,
                "Mark",
                CheckKind::Present {
                    area: square(-hole_at, 9.0),
                },
                Some(70.0),
                None,
            ),
            check(
                4,
                "Surface",
                CheckKind::Compare {
                    area: None,
                    threshold: 40.0,
                },
                None,
                Some(0.3),
            ),
        ];
        job.parts.push(part);
        let mut calibration = scene.calibration();
        calibration.updated_ms = Some(now_ms());
        self.set_calibration(SIM_CHECKS_CAMERA, calibration)?;
        self.save_job(job)
    }

    /// The codes practice: the labels of the codes practice camera read by two parts, the
    /// square codes (QR, Data Matrix) and the barcodes, on a calibrated camera.
    pub fn practice_codes(&self) -> Result<VisionJob> {
        let frame = self.codes.render(None);
        let reader = |id: u32, name: &str, color: &str, kinds: &[CodeKind]| VisionPart {
            id,
            name: name.to_string(),
            color: color.to_string(),
            finder: Finder::Code {
                kinds: CodeSet::of(kinds),
            },
            enabled: true,
            ..VisionPart::default()
        };
        let job = VisionJob {
            id: self
                .job(CODES_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: CODES_PRACTICE_JOB.to_string(),
            camera: Some(SIM_CODES_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Codes".to_string(),
                ..JobOutput::default()
            },
            parts: vec![
                reader(
                    1,
                    "Square codes",
                    "#22c55e",
                    &[CodeKind::Qr, CodeKind::DataMatrix],
                ),
                reader(
                    2,
                    "Barcodes",
                    "#3b82f6",
                    &[
                        CodeKind::Code128,
                        CodeKind::Ean13,
                        CodeKind::UpcA,
                        CodeKind::Code39,
                    ],
                ),
            ],
            ..VisionJob::default()
        };
        let mut calibration = self.codes.calibration();
        calibration.updated_ms = Some(now_ms());
        self.set_calibration(SIM_CODES_CAMERA, calibration)?;
        self.save_job(job)
    }

    /// The box round line `line` (0 the lot, 1 the date) of label `label` of the text
    /// practice camera, frame pixels: a sample to teach from on the labels lying straight.
    pub fn practice_text_box(&self, label: usize, line: usize) -> TeachBox {
        let scene = &self.texts;
        let item = &scene.items[label];
        let printed = &crate::scene::printed_texts()[label];
        let (along, across) = printed.line_centre(line);
        let (c, s) = (item.angle.to_radians().cos(), item.angle.to_radians().sin());
        let centre = scene.to_pixel(
            item.x + along * c - across * s,
            item.y + along * s + across * c,
        );
        let (cols, _) = crate::print::line(printed.lines[line]);
        let (length, height) = (
            cols as f64 * printed.dot / scene.mm_per_px + 8.0,
            crate::print::ROWS as f64 * printed.dot / scene.mm_per_px + 6.0,
        );
        TeachBox {
            x: centre[0] - length / 2.0,
            y: centre[1] - height / 2.0,
            width: length,
            height,
            by: Some(TeachBy::Text),
            text: Some(printed.lines[line].to_string()),
            ..TeachBox::default()
        }
    }

    /// The text practice: the lot number and the expiry date of the labels of the text
    /// practice camera, read by two parts whose characters were taught from the lines of
    /// the three labels lying straight, on a calibrated camera.
    pub fn practice_text(&self) -> Result<VisionJob> {
        let frame = self.texts.render(None);
        let mut font: Option<crate::ocr::Font> = None;
        for (label, line) in [(0, 0), (0, 1), (2, 0), (4, 0), (4, 1)] {
            let sample = self.practice_text_box(label, line);
            let window = detect::Window {
                x0: sample.x.round() as u32,
                y0: sample.y.round() as u32,
                x1: (sample.x + sample.width).round() as u32,
                y1: (sample.y + sample.height).round() as u32,
            };
            let gray = crate::shape::Gray::of(&frame, window);
            let text = sample.text.unwrap_or_default();
            font =
                Some(crate::ocr::teach(&gray, &text, font.as_ref(), None).map_err(Error::invalid)?);
        }
        let font = font.map(|f| f.stored(1.0));
        let reader = |id: u32, name: &str, color: &str, format: &str| VisionPart {
            id,
            name: name.to_string(),
            color: color.to_string(),
            finder: Finder::Text {
                format: format.to_string(),
                min_score: crate::teach::TEXT_SCORE,
            },
            font: font.clone(),
            enabled: true,
            ..VisionPart::default()
        };
        let job = VisionJob {
            id: self
                .job(TEXT_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: TEXT_PRACTICE_JOB.to_string(),
            camera: Some(SIM_TEXT_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Labels".to_string(),
                ..JobOutput::default()
            },
            parts: vec![
                reader(1, "Lot", "#22c55e", "LOT 9999-A"),
                reader(2, "Expiry", "#3b82f6", "EXP 9999-99-99"),
            ],
            ..VisionJob::default()
        };
        let mut calibration = self.texts.calibration();
        calibration.updated_ms = Some(now_ms());
        self.set_calibration(SIM_TEXT_CAMERA, calibration)?;
        self.save_job(job)
    }

    /// The shiny and clear practice: glossy discs and bars taught from matte samples and
    /// found with their glare left out, and clear discs found on a backlight by their dark
    /// rim, filled in. Both cameras calibrated. Gives back the glossy job.
    pub fn practice_shiny(&self) -> Result<VisionJob> {
        let scene = &self.glossy;
        let frame = scene.render(None);
        let mut job = VisionJob {
            id: self
                .job(GLOSSY_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: GLOSSY_PRACTICE_JOB.to_string(),
            camera: Some(SIM_SHINY_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Glossy".to_string(),
                ..JobOutput::default()
            },
            light: Light {
                glare: true,
                backlight: false,
            },
            ..VisionJob::default()
        };
        // Taught from the matte ones, as from a clean sample.
        let glinting: Vec<usize> = scene.glints.iter().map(|g| g.item).collect();
        let mut kinds: Vec<&str> = Vec::new();
        for (i, item) in scene.items.iter().enumerate() {
            if glinting.contains(&i) || kinds.contains(&item.kind) {
                continue;
            }
            kinds.push(item.kind);
            let reach = item.shape.reach() / scene.mm_per_px + 6.0;
            let [u, v] = scene.to_pixel(item.x, item.y);
            let sample = TeachBox {
                x: u - reach,
                y: v - reach,
                width: 2.0 * reach,
                height: 2.0 * reach,
                ..Default::default()
            };
            let mut part = teach::propose(&frame, &job, sample)?.part;
            part.name = item.kind.to_string();
            job.parts.push(part);
        }
        let mut calibration = scene.calibration();
        calibration.updated_ms = Some(now_ms());
        self.set_calibration(SIM_SHINY_CAMERA, calibration)?;
        let glossy = self.save_job(job)?;

        let scene = &self.clear;
        let frame = scene.render(None);
        let px = 18.0 / scene.mm_per_px;
        let job = VisionJob {
            id: self
                .job(CLEAR_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: CLEAR_PRACTICE_JOB.to_string(),
            camera: Some(SIM_CLEAR_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Clear".to_string(),
                ..JobOutput::default()
            },
            light: Light {
                glare: false,
                backlight: true,
            },
            parts: vec![VisionPart {
                id: 1,
                name: "Clear disc".to_string(),
                color: "#06b6d4".to_string(),
                // The rim is what shows: darker than the light through the part and around.
                finder: Finder::Brightness {
                    brighter: false,
                    threshold: 0.5,
                },
                shape: PartShape::Circle,
                width: px,
                length: px,
                tolerance: 0.2,
                size_mm: Some([18.0, 18.0]),
                enabled: true,
                ..VisionPart::default()
            }],
            ..VisionJob::default()
        };
        let mut calibration = scene.calibration();
        calibration.updated_ms = Some(now_ms());
        self.set_calibration(SIM_CLEAR_CAMERA, calibration)?;
        self.save_job(job)?;
        Ok(glossy)
    }

    /// The look-alike practice: brass discs of one size and colour found by their colour,
    /// sorted into five kinds by their marks from examples named on two layouts, trained;
    /// the practice camera then shows a layout not used for the examples.
    pub fn practice_kinds(&self) -> Result<VisionJob> {
        let first = Scene::kinds(0);
        let frame = first.render(None);
        let mut job = VisionJob {
            id: self
                .job(KINDS_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: KINDS_PRACTICE_JOB.to_string(),
            camera: Some(SIM_KINDS_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Kinds".to_string(),
                ..JobOutput::default()
            },
            ..VisionJob::default()
        };
        // Taught on a disc with a ring: its colour, mark and all.
        let ring = first
            .items
            .iter()
            .find(|i| i.shape == crate::scene::Shape::Look(crate::scene::Look::Ring))
            .ok_or_else(|| Error::internal("the practice has no ring"))?;
        let reach = ring.shape.reach() / first.mm_per_px + 6.0;
        let [u, v] = first.to_pixel(ring.x, ring.y);
        let sample = TeachBox {
            x: u - reach,
            y: v - reach,
            width: 2.0 * reach,
            height: 2.0 * reach,
            ..Default::default()
        };
        let mut part = teach::propose(&frame, &job, sample)?.part;
        part.name = "Brass disc".to_string();
        job.parts.push(part);
        let mut kinds = PartKinds {
            names: crate::scene::Look::TAUGHT
                .iter()
                .map(|l| l.name().to_string())
                .collect(),
            min_agree: 0.66,
            ..PartKinds::default()
        };
        for layout in [0, 1] {
            let scene = Scene::kinds(layout);
            let frame = scene.render(None);
            for f in detect::find(&frame, &job, None) {
                if f.unclear.is_some() {
                    continue;
                }
                let Some(item) = scene.items.iter().min_by(|a, b| {
                    let d = |i: &crate::scene::SceneItem| {
                        let [x, y] = scene.to_pixel(i.x, i.y);
                        (x - f.u).hypot(y - f.v)
                    };
                    d(a).total_cmp(&d(b))
                }) else {
                    continue;
                };
                let (centre, radius) = kind_circle(&f);
                kinds
                    .samples
                    .push(crate::kinds::example(item.kind, &frame, centre, radius));
            }
        }
        kinds.trained = Some(crate::kinds::train(&kinds, now_ms()).map_err(Error::invalid)?);
        job.parts[0].kinds = Some(kinds);
        let mut calibration = first.calibration();
        calibration.updated_ms = Some(now_ms());
        self.set_calibration(SIM_KINDS_CAMERA, calibration)?;
        // New pictures: a layout the examples were not taken from.
        {
            let mut now = self.kinds_layout.lock();
            if now.0 < 2 {
                *now = (2, Arc::new(Scene::kinds(2)));
            }
        }
        self.save_job(job)
    }

    /// The practice of a wide table: one job for the camera on the arm (calibrated with the
    /// robot at [`PRACTICE_ARM_AT`]: its parts follow the robot wherever it takes the
    /// picture from), one for two cameras side by side (each calibrated, a part both see
    /// listed once). Answers the job of the camera on the arm.
    pub fn practice_wide(&self) -> Result<VisionJob> {
        let arm = self.wide_job(
            ARM_PRACTICE_JOB,
            SIM_ARM_CAMERA,
            [
                PRACTICE_ARM_AT[0] + ARM_MOUNT[0],
                PRACTICE_ARM_AT[1] + ARM_MOUNT[1],
            ],
            0.0,
            "ArmParts",
        )?;
        let mut calibration = self.wide_calibration(SIM_ARM_CAMERA)?;
        calibration.on_arm = Some(PRACTICE_ARM_AT);
        self.set_calibration(SIM_ARM_CAMERA, calibration)?;
        let arm = self.save_job(arm)?;
        let (centre, turn) = LEFT_VIEW;
        let mut wide = self.wide_job(
            WIDE_PRACTICE_JOB,
            SIM_LEFT_CAMERA,
            centre,
            turn,
            "WideParts",
        )?;
        wide.more_cameras = vec![SIM_RIGHT_CAMERA.to_string()];
        for camera in [SIM_LEFT_CAMERA, SIM_RIGHT_CAMERA] {
            let calibration = self.wide_calibration(camera)?;
            self.set_calibration(camera, calibration)?;
        }
        self.save_job(wide)?;
        Ok(arm)
    }

    /// The calibration of a camera over the wide table, its marks round the middle of its
    /// picture (the camera on the arm: with the robot at [`PRACTICE_ARM_AT`]).
    fn wide_calibration(&self, camera: &str) -> Result<Calibration> {
        let (centre, turn) = match camera {
            SIM_LEFT_CAMERA => LEFT_VIEW,
            SIM_RIGHT_CAMERA => RIGHT_VIEW,
            _ => (
                [
                    PRACTICE_ARM_AT[0] + ARM_MOUNT[0],
                    PRACTICE_ARM_AT[1] + ARM_MOUNT[1],
                ],
                0.0,
            ),
        };
        let mut calibration = self.wide.seen_from(centre, turn).calibration_around(centre);
        calibration.updated_ms = Some(now_ms());
        Ok(calibration)
    }

    /// A job over the wide table with its three kinds taught on the picture from `centre`.
    fn wide_job(
        &self,
        name: &str,
        camera: &str,
        centre: [f64; 2],
        turn: f64,
        list: &str,
    ) -> Result<VisionJob> {
        let scene = self.wide.seen_from(centre, turn);
        let frame = scene.render(None);
        let mut job = VisionJob {
            id: self.job(name).map(|j| j.id).unwrap_or_default(),
            name: name.to_string(),
            camera: Some(camera.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: list.to_string(),
                ..JobOutput::default()
            },
            ..VisionJob::default()
        };
        let mut kinds: Vec<&str> = Vec::new();
        for item in scene.items.iter().filter(|i| scene.shows(i, 8.0)) {
            if kinds.contains(&item.kind) {
                continue;
            }
            kinds.push(item.kind);
            let reach = item.shape.reach() / scene.mm_per_px + 6.0;
            let [u, v] = scene.to_pixel(item.x, item.y);
            let sample = TeachBox {
                x: u - reach,
                y: v - reach,
                width: 2.0 * reach,
                height: 2.0 * reach,
                ..Default::default()
            };
            let mut part = teach::propose(&frame, &job, sample)?.part;
            part.name = item.kind.to_string();
            job.parts.push(part);
        }
        Ok(job)
    }

    /// The bin practice: the practice bin filled again, its boxes found on top of the pile
    /// by the size of their top, the depth camera calibrated on four points of the bin's rim.
    pub fn practice_bin(&self) -> Result<VisionJob> {
        let pile = bin::Pile::practice();
        let mut pick = pile.bin.clone();
        pick.points = pile.touch_points();
        let [l, w, _] = bin::PILE_PART;
        let job = VisionJob {
            id: self.job(BIN_PRACTICE_JOB).map(|j| j.id).unwrap_or_default(),
            name: BIN_PRACTICE_JOB.to_string(),
            camera: Some(SIM_BIN_CAMERA.to_string()),
            image_size: Some([pile.width, pile.height]),
            output: JobOutput {
                list: "Bin".to_string(),
                order: PickOrder::Highest,
                max_parts: None,
                keep_failed: false,
            },
            parts: vec![VisionPart {
                id: 1,
                name: "Box".to_string(),
                color: "#f59e0b".to_string(),
                finder: Finder::Top,
                width: w,
                length: l,
                tolerance: 0.2,
                size_mm: Some([w, l]),
                enabled: true,
                ..VisionPart::default()
            }],
            bin: Some(pick),
            ..VisionJob::default()
        };
        *self.pile.lock() = pile;
        self.save_job(job)
    }

    /// The practice bin as it is now (tests compare what is found with it).
    pub fn practice_pile(&self) -> bin::Pile {
        self.pile.lock().clone()
    }

    /// Take the highest box of the practice bin under robot (x, y), as a tool picks it.
    pub fn practice_bin_take(&self, x: f64, y: f64) -> Option<bin::PileBox> {
        self.pile.lock().take(x, y)
    }

    /// Where the job's depth camera sees pixel `pixel` of its last picture, camera mm: a
    /// point to touch with the tool to calibrate it.
    pub fn depth_point(&self, job: &str, pixel: [f64; 2]) -> Result<[f64; 3]> {
        let job = self.job(job)?;
        let camera = job.camera.clone().unwrap_or_default();
        let last = self.last.lock().get(&camera).cloned();
        let shot = match last {
            Some(shot) if shot.depth.is_some() => shot,
            _ => self.shoot(&job.name, None)?.2,
        };
        let depth = shot.depth.as_ref().ok_or_else(|| {
            Error::invalid(format!("Vision job \"{}\" has no depth camera.", job.name))
        })?;
        depth.point(pixel[0], pixel[1]).ok_or_else(|| {
            Error::invalid("The depth camera measured nothing there: choose a point it sees (not black on the picture).")
        })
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
        if self.practice_only() && !self.is_simulated_camera(&camera) {
            return Err(Error::unsupported(format!(
                "A dry run takes no pictures with a real camera: vision job \"{}\" uses {camera}. Try it with a practice camera or a picture file.",
                job.name
            )));
        }
        // A camera that waits for its input line shows the newest picture the line fired:
        // asking for one now would set it running free under the program that follows it.
        #[cfg(feature = "industrial")]
        if let (
            true,
            Some(PictureTrigger::Line {
                line,
                falling,
                strobe,
            }),
        ) = (
            is_industrial(&camera),
            job.belt.as_ref().map(|b| b.pictures),
        ) {
            let trigger = crate::industrial::LineTrigger {
                line,
                falling,
                strobe,
            };
            let taken =
                self.industrial
                    .triggered(&camera, self.settings_of(&camera), trigger, None)?;
            let Some(taken) = taken.into_iter().next() else {
                return Err(Error::timeout(format!(
                    "No picture yet: the camera takes one when its input line Line{line} fires."
                )));
            };
            let shot = self.shot_of(taken);
            self.last.lock().insert(camera.clone(), shot.clone());
            return Ok((job, camera, shot));
        }
        let shot = self.shot_from(&camera, &job, tool)?;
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

    /// A new picture of `camera` for `job`, kept as the camera's last.
    fn shot_from(
        &self,
        camera: &str,
        job: &VisionJob,
        tool: Option<[f64; 2]>,
    ) -> Result<Arc<Shot>> {
        // The practice belt is drawn as it is at one moment; a camera's picture is stamped
        // when it arrives (the newest frame it has).
        let before = tokio::time::Instant::now();
        let (frame, depth) = if is_depth_camera(camera) {
            let depth = self.depth_picture(camera, job)?;
            (depth.picture(), Some(Arc::new(depth)))
        } else {
            (self.capture(camera, tool, before)?, None)
        };
        let at = if camera == SIM_BELT_CAMERA || self.virtual_camera(camera).is_some() {
            before
        } else {
            tokio::time::Instant::now()
        };
        let shot = Arc::new(Shot {
            frame_id: self.frames.fetch_add(1, Ordering::Relaxed) + 1,
            captured_ms: now_ms(),
            at,
            frame,
            depth,
        });
        self.last.lock().insert(camera.to_string(), shot.clone());
        Ok(shot)
    }

    /// A depth camera's picture: the practice bin, a depth picture file (with the job's
    /// lens), or a 3D camera's program asked over HTTP (`GET <address>/depth`).
    fn depth_picture(&self, camera: &str, job: &VisionJob) -> Result<bin::DepthMap> {
        if camera == SIM_BIN_CAMERA {
            return Ok(self.pile.lock().render());
        }
        if let Some(path) = camera.strip_prefix("depth:") {
            let lens = job.bin.as_ref().and_then(|b| b.lens.clone()).ok_or_else(|| {
                Error::invalid(format!(
                    "Vision job \"{}\" reads a depth picture file: give the depth camera's lens (fx, fy, cx, cy) in step Parts, under Bin.",
                    job.name
                ))
            })?;
            let bytes = std::fs::read(path)
                .map_err(|e| Error::not_found(format!("depth picture {path}: {e}")))?;
            return bin::DepthMap::decode_png(&bytes, lens);
        }
        if let Some(address) = camera.strip_prefix("3d:") {
            let url = crate::http::Url::parse(address.trim())
                .map_err(|why| Error::invalid(format!("The 3D camera's address {why}.")))?;
            let answer = crate::http::request(
                &url,
                "GET",
                "/depth",
                None,
                std::time::Duration::from_secs(5),
            )
            .and_then(|answer| {
                if answer.status == 200 {
                    Ok(answer)
                } else {
                    Err(crate::http::Failure::Connect(format!("it answered HTTP {}", answer.status)))
                }
            })
            .map_err(|failure| {
                Error::new(
                    ErrorCode::NotConnected,
                    format!(
                        "The 3D camera's program at {url} does not answer: {failure}. Start it (it answers GET /depth, the Delta X 3D API)."
                    ),
                )
            })?;
            let value: serde_json::Value = serde_json::from_slice(&answer.body).map_err(|_| {
                Error::invalid("The 3D camera's program did not answer with JSON (Delta X 3D API).")
            })?;
            return bin::DepthMap::from_api(&value);
        }
        Err(Error::invalid(format!("{camera} is not a depth camera")))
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
        if camera == SIM_CAMERA || camera == SIM_BELT_CAMERA {
            if let Some(frame) = self.world_picture(camera, at) {
                return Ok(frame);
            }
        }
        if camera == SIM_CAMERA {
            if let Some(items) = self.table_parts.lock().clone() {
                return Ok(self.scene.render_items(&items, tool));
            }
            return Ok(self.scene.render(tool));
        }
        if camera == SIM_SHAPES_CAMERA {
            return Ok(self.shapes.render(tool));
        }
        if camera == SIM_CHECKS_CAMERA {
            let lamp = *self.checks_lamp.lock();
            if lamp == crate::scene::Lamp::SAME {
                return Ok(self.checks.render(tool));
            }
            return Ok(self.checks.render_lit(tool, lamp));
        }
        if camera == SIM_CODES_CAMERA {
            return Ok(self.codes.render(tool));
        }
        if camera == SIM_TEXT_CAMERA {
            return Ok(self.texts.render(tool));
        }
        if camera == SIM_KINDS_CAMERA {
            return Ok(self.kinds_scene().render(tool));
        }
        if let Some(scene) = self.wide_view(camera, tool) {
            // The camera on the arm does not see the tool it rides with.
            let tool = if camera == SIM_ARM_CAMERA { None } else { tool };
            return Ok(scene.render(tool));
        }
        if camera == SIM_SHINY_CAMERA || camera == SIM_CLEAR_CAMERA {
            let scene = if camera == SIM_SHINY_CAMERA {
                &self.glossy
            } else {
                &self.clear
            };
            if self.settings_of(camera).is_some_and(|s| s.hdr) {
                let frames: Vec<Frame> = light::HDR_EXPOSURES
                    .iter()
                    .map(|&k| scene.render_exposed(tool, k))
                    .collect();
                return light::fuse(&frames);
            }
            return Ok(scene.render(tool));
        }
        if camera == SIM_BELT_CAMERA {
            let recipe = self.belt_recipe_now();
            return self.practice_hdr(
                camera,
                belt::render(&self.scene, &recipe, self.belt_run(at), tool),
            );
        }
        if let Some(path) = camera.strip_prefix("file:") {
            return self.picture_file(path);
        }
        if let Some(dir) = camera.strip_prefix("folder:") {
            let Some(path) = self.folder_place(dir)?.1 else {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("The folder {dir} holds no pictures (png, jpg, jpeg, bmp)."),
                ));
            };
            return self.picture_file(&path.to_string_lossy());
        }
        if let Some(source) = self.virtual_camera(camera) {
            return Ok(source(at));
        }
        if is_industrial(camera) {
            #[cfg(feature = "industrial")]
            return self.grab_industrial(camera);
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

    /// A picture of an industrial camera; with HDR, merged from three exposures around the
    /// one set (each kept inside what the camera takes).
    #[cfg(feature = "industrial")]
    fn grab_industrial(&self, camera: &str) -> Result<Frame> {
        let settings = self.settings_of(camera);
        let hdr = settings
            .as_ref()
            .filter(|s| s.hdr)
            .and_then(|s| s.exposure_us.map(|us| (s.clone(), us)));
        let Some((settings, us)) = hdr else {
            return self.industrial.grab(camera, settings);
        };
        let range = self.industrial.limits(camera).exposure;
        let mut frames = Vec::with_capacity(light::HDR_EXPOSURES.len());
        for k in light::HDR_EXPOSURES {
            let mut exposure = us * k;
            if let Some([min, max]) = range {
                exposure = exposure.clamp(min, max);
            }
            let one = CameraSettings {
                exposure_us: Some(exposure),
                ..settings.clone()
            };
            frames.push(self.industrial.grab(camera, Some(one))?);
        }
        // Put the camera back on the exposure set.
        let _ = self.industrial.grab(camera, Some(settings));
        light::fuse(&frames)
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

    /// Pixels of `frame` → robot mm now, when the camera is calibrated: for a camera on the
    /// arm, moved by as much as the robot moved since the calibration. An error when the
    /// robot's place is not known or it is at another height.
    fn fit_now(&self, camera: &str, frame: &Frame) -> Result<Option<calib::Mapping>> {
        let Some(fit) = self.fit_for(camera, frame) else {
            return Ok(None);
        };
        let Some((on_arm, robot)) = self
            .calibration(camera)
            .and_then(|c| c.on_arm.map(|at| (at, c.robot)))
        else {
            return Ok(Some(fit));
        };
        let now = match self.robot_now(robot.as_deref()) {
            Ok(now) => now,
            // Practice without a robot: it stands where it was calibrated.
            Err(e) if camera == SIM_ARM_CAMERA && e.code == ErrorCode::NotFound => PRACTICE_ARM_AT,
            Err(e) => {
                return Err(Error::new(
                    e.code,
                    format!(
                        "The camera rides on the robot, so its parts need where the robot is: {}",
                        e.message
                    ),
                ))
            }
        };
        if (now[2] - on_arm[2]).abs() > ARM_Z_TOLERANCE {
            return Err(Error::invalid(format!(
                "The camera rides on the robot and was calibrated with the robot at Z {:.1} mm; the robot is at Z {:.1} mm. Take pictures at the calibration's height.",
                on_arm[2], now[2]
            )));
        }
        Ok(Some(fit.shifted([now[0] - on_arm[0], now[1] - on_arm[1]])))
    }

    /// Pixels of `frame` → robot mm, when the camera is calibrated (for a camera on the arm,
    /// with the robot where it stood for the calibration).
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

impl VisionService {
    /// The parts of `job` on the picture, with robot coordinates when there is a
    /// calibration: found by the app, or by the job's external detector (`for_program`: a
    /// program waits for them; otherwise the panel shows them). Second: the detector's
    /// objects no part takes.
    fn locate(
        &self,
        shot: &Shot,
        job: &VisionJob,
        fit: Option<&calib::Mapping>,
        for_program: bool,
    ) -> Result<(Vec<FoundPart>, Vec<IgnoredObject>)> {
        if let Some(pick) = &job.bin {
            let depth = shot.depth.as_ref().ok_or_else(|| {
                Error::invalid(format!(
                    "Vision job \"{}\" picks from a bin: choose a depth camera for it in step Image.",
                    job.name
                ))
            })?;
            let fit = pick.fit.as_ref().ok_or_else(|| {
                Error::invalid(format!(
                    "The depth camera of vision job \"{}\" is not calibrated: touch three points or more with the tool in step Calibration.",
                    job.name
                ))
            })?;
            return Ok((bin::find(depth, pick, fit, &job.parts), Vec::new()));
        }
        let (mut found, ignored) = match &job.detector {
            None => (detect::find(&shot.frame, job, fit), Vec::new()),
            Some(Detector::External(detector)) => {
                self.ask_detector(shot, job, detector, for_program)?
            }
        };
        sort_kinds(&shot.frame, job, &mut found);
        let mut found = in_robot_mm(found, fit);
        let mut ignored = ignored;
        if let Some(Detector::External(ExternalDetector {
            plugin: Some(_), ..
        })) = &job.detector
        {
            let reach = self.plugin_reach.lock().clone().and_then(|reach| reach());
            if let Some(reach) = reach {
                out_of_reach(job, &mut found, &mut ignored, reach);
            }
        }
        Ok((found, ignored))
    }

    /// Send the picture of the job's region to its external detector and read its answer.
    fn ask_detector(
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
fn out_of_reach(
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
fn file_stem(name: &str) -> String {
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
const DETECTOR_HELPER: &str = include_str!("../../../examples/detectors/deltax_detector.py");
const DETECTOR_TEMPLATE: &str = include_str!("../../../examples/detectors/my_detector.py");
const DETECTOR_AGENTS: &str = include_str!("../../../examples/detectors/template/AGENTS.md");
const DETECTOR_CLAUDE: &str = include_str!("../../../examples/detectors/template/CLAUDE.md");

/// The corners of the area `job` looks at on `frame`, robot mm, in order around it.
fn view_of(frame: &Frame, job: &VisionJob, fit: &calib::Mapping) -> [[f64; 2]; 4] {
    let window = detect::Window::of(frame, job.region.as_ref(), detect::job_scale(frame, job));
    let corner = |u: u32, v: u32| fit.apply([u as f64, v as f64]);
    [
        corner(window.x0, window.y0),
        corner(window.x1, window.y0),
        corner(window.x1, window.y1),
        corner(window.x0, window.y1),
    ]
}

/// Two cameras saw the same part: the same kind, closer than half its short side (`loose`:
/// than the long side of `a`, for a part `b` cut by the edge of a picture).
fn same_part(a: &FoundPart, b: &FoundPart, loose: bool) -> bool {
    let (Some(ax), Some(ay), Some(bx), Some(by)) = (a.x, a.y, b.x, b.y) else {
        return false;
    };
    let near = if loose {
        // By the size of `a`, seen whole: `b` is cut by the edge of its picture.
        [a.width_mm, a.length_mm]
            .into_iter()
            .flatten()
            .fold(0.0, f64::max)
    } else {
        let sizes = [a.width_mm, a.length_mm, b.width_mm, b.length_mm];
        0.5 * sizes.into_iter().flatten().fold(f64::MAX, f64::min)
    };
    let near = if near > 0.0 && near < f64::MAX {
        near
    } else {
        5.0
    };
    a.part == b.part && (ax - bx).hypot(ay - by) < near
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

/// The middle of a part found and how far it reaches, frame pixels: what its kind is
/// read from.
fn kind_circle(f: &FoundPart) -> ([f64; 2], f64) {
    (
        f.box_centre.unwrap_or([f.u, f.v]),
        f.width.max(f.length) / 2.0,
    )
}

/// Sort the parts found into their kinds (parts with trained kinds only); a part whose kind
/// is not sure is unclear.
fn sort_kinds(frame: &Frame, job: &VisionJob, found: &mut [FoundPart]) {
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
            "A job on a belt follows the pictures of one camera: make one job for each camera.",
        ));
    }
    if job.bin.is_some() || job.more_cameras.iter().any(|c| is_depth_camera(c)) {
        return Err(Error::invalid(
            "Picking from a bin uses one depth camera: more cameras are for pictures.",
        ));
    }
    Ok(())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `found` with robot coordinates when there is a calibration.
/// The four inner corners of a bin, robot mm, in order around it.
fn bin_corners(pick: &BinPick) -> [[f64; 2]; 4] {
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

fn in_robot_mm(mut found: Vec<FoundPart>, fit: Option<&calib::Mapping>) -> Vec<FoundPart> {
    let Some(m) = fit else {
        return found;
    };
    for part in &mut found {
        let [x, y] = m.apply([part.u, part.v]);
        part.x = Some(x);
        part.y = Some(y);
        // The size and the direction are of the box, measured at its middle.
        let at = part.box_centre.unwrap_or([part.u, part.v]);
        part.box_centre_mm = part.box_centre.map(|c| m.apply(c));
        match part.angle {
            Some(angle) => {
                part.length_mm = Some(m.length_mm(at, angle, part.length));
                part.width_mm = Some(m.length_mm(at, angle + 90.0, part.width));
                part.angle_robot = Some(match part.angle_period {
                    Some(period) => crate::shape::fold(m.direction_robot(at, angle), period),
                    None => m.angle_robot(at, angle),
                });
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
    let mut stored = Stored {
        version: 1,
        ..inner.stored.clone()
    };
    // Worked out when the project opens.
    for part in &mut stored.practice_parts {
        part.problem = None;
    }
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

    #[test]
    fn a_plugins_finder_loses_the_parts_no_robot_reaches() {
        let job = VisionJob {
            parts: vec![VisionPart {
                id: 1,
                name: "Disc".into(),
                finder: Finder::External { class: 3 },
                ..VisionPart::default()
            }],
            ..VisionJob::default()
        };
        let part = |x: f64, y: f64| FoundPart {
            part: 1,
            name: "Disc".into(),
            x: Some(x),
            y: Some(y),
            ..FoundPart::default()
        };
        let mut found = vec![part(100.0, 50.0), part(300.0, 300.0), part(0.0, -199.0)];
        let mut ignored = Vec::new();
        out_of_reach(&job, &mut found, &mut ignored, 200.0);
        assert_eq!(found.len(), 2);
        assert_eq!(ignored.len(), 1);
        assert_eq!(ignored[0].why, IgnoredWhy::OutOfReach);
        assert_eq!(ignored[0].class, 3);
        // Not in robot mm (no calibration): kept, nothing to compare.
        let mut found = vec![FoundPart::default()];
        out_of_reach(&job, &mut found, &mut ignored, 200.0);
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn a_trigger_needs_a_camera_that_can_follow_it() {
        assert!(check_pictures(PictureTrigger::Travel { mm: 40.0 }, Some(SIM_CAMERA)).is_ok());
        assert!(check_pictures(PictureTrigger::Travel { mm: 0.0 }, None).is_err());
        let line = PictureTrigger::Line {
            line: 0,
            falling: false,
            strobe: Some(1),
        };
        assert!(check_pictures(line, Some(SIM_BELT_CAMERA)).is_ok());
        assert!(check_pictures(line, Some("gige:A1")).is_ok());
        assert!(check_pictures(line, Some(SIM_CAMERA)).is_err());
        let same = PictureTrigger::Line {
            line: 2,
            falling: false,
            strobe: Some(2),
        };
        assert!(check_pictures(same, None).is_err());
    }

    fn job(name: &str) -> VisionJob {
        VisionJob {
            name: name.to_string(),
            camera: Some(SIM_CAMERA.to_string()),
            ..VisionJob::default()
        }
    }

    #[test]
    fn sample_pictures_are_named_after_the_job() {
        assert_eq!(file_stem("  Phân loại / màu 2 "), "phân-loại-màu-2");
        assert_eq!(file_stem("YOLO Mac"), "yolo-mac");
        assert_eq!(file_stem("///"), "picture");
        let dir = tempfile::tempdir().unwrap();
        let vision = VisionService::new();
        vision.open(dir.path());
        let plain = vision.save_job(job("Plain")).unwrap();
        // A job that finds its parts itself has no detector to try.
        let refused = vision.save_detector_sample(&plain.id, None).unwrap_err();
        assert_eq!(refused.code, ErrorCode::InvalidArgument);
        assert!(!dir.path().join("detectors").exists());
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
            ..Default::default()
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
    fn a_folder_of_pictures_shows_them_one_after_the_other() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = dir.path().join("Shots");
        std::fs::create_dir(&pictures).unwrap();
        // Sorted by name, whatever the case; hidden files and other files are left out.
        for (name, width) in [("b.JPG", 300), ("a.jpg", 200), ("c.png", 400)] {
            let frame = Frame::filled(width, 100, [90, 90, 90]);
            std::fs::write(pictures.join(name), frame.to_jpeg(90).unwrap()).unwrap();
        }
        std::fs::write(pictures.join("._a.jpg"), b"not a picture").unwrap();
        std::fs::write(pictures.join("notes.txt"), b"hello").unwrap();
        let vision = VisionService::new();
        vision.open(dir.path());
        let camera = format!("folder:{}", pictures.display());
        let mut from_folder = job("Folder");
        from_folder.camera = Some(camera.clone());
        let made = vision.save_job(from_folder).unwrap();
        assert!(vision.is_simulated_camera(&camera));
        let width = || {
            vision
                .frame(&made.id, FrameOptions::default(), None)
                .unwrap()
                .width
        };
        let listed = |state: VisionState| {
            state
                .cameras
                .into_iter()
                .find(|c| c.id == camera)
                .expect("the folder is listed")
        };
        let shown = listed(vision.state());
        assert_eq!(shown.kind, CameraKind::Folder);
        assert_eq!(shown.name, "Shots");
        assert_eq!(
            shown.folder,
            Some(FolderPlace {
                at: 0,
                count: 3,
                name: "a.jpg".into()
            })
        );
        assert_eq!(width(), 200);
        // A picture shown again is the same one until the folder is turned.
        assert_eq!(width(), 200);
        let on = listed(vision.step_folder(&camera, 1).unwrap());
        assert_eq!(on.folder.map(|p| p.name), Some("b.JPG".into()));
        assert_eq!(width(), 300);
        // Round from the first to the last and back.
        vision.turn_folder(&camera, -2).unwrap();
        assert_eq!(width(), 400);
        vision.turn_folder(&camera, 1).unwrap();
        assert_eq!(width(), 200);
        // A picture taken away: the place stays inside what is left.
        vision.turn_folder(&camera, 2).unwrap();
        std::fs::remove_file(pictures.join("c.png")).unwrap();
        assert_eq!(width(), 300);
        assert!(vision.turn_folder("file:/a.png", 1).is_err());
        // An empty folder, and one that is not there.
        let empty = dir.path().join("Empty");
        std::fs::create_dir(&empty).unwrap();
        let mut none = vision.job(&made.id).unwrap();
        none.camera = Some(format!("folder:{}", empty.display()));
        vision.save_job(none.clone()).unwrap();
        assert!(vision
            .frame(&made.id, FrameOptions::default(), None)
            .is_err());
        assert!(vision
            .turn_folder(none.camera.as_deref().unwrap(), 1)
            .is_err());
        none.camera = Some("folder:/nowhere/at/all".into());
        vision.save_job(none).unwrap();
        let gone = listed_by(vision.state(), "folder:/nowhere/at/all");
        assert!(gone.missing && gone.folder.is_none());
    }

    fn listed_by(state: VisionState, id: &str) -> CameraInfo {
        state.cameras.into_iter().find(|c| c.id == id).unwrap()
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
    fn the_checking_practice_passes_the_good_plates_and_fails_the_bad_ones() {
        let vision = VisionService::new();
        let made = vision.practice_checks().unwrap();
        assert_eq!(made.parts[0].checks.len(), 4);
        let detection = vision.detect(CHECKS_PRACTICE_JOB, None).unwrap();
        assert_eq!(detection.list, "Plates");
        let passed = detection
            .parts
            .iter()
            .filter(|p| p.pass == Some(true))
            .count();
        let failed = detection
            .parts
            .iter()
            .filter(|p| p.pass == Some(false))
            .count();
        assert_eq!((passed, failed), (4, 5), "{:#?}", detection.parts);
        let again = vision.practice_checks().unwrap();
        assert_eq!(again.id, made.id);
    }

    #[test]
    fn the_codes_practice_reads_every_label_where_it_lies() {
        let vision = VisionService::new();
        vision.practice_codes().unwrap();
        let detection = vision.detect(CODES_PRACTICE_JOB, None).unwrap();
        assert_eq!(detection.list, "Codes");
        assert_eq!(detection.parts.len(), 9, "{:#?}", detection.parts);
        for item in &vision.codes_scene().items {
            let found = detection
                .parts
                .iter()
                .find(|p| p.text.as_deref() == Some(item.kind))
                .unwrap_or_else(|| panic!("\"{}\" was not read", item.kind));
            let (x, y) = (found.x.unwrap(), found.y.unwrap());
            assert!(
                (x - item.x).hypot(y - item.y) < 0.5,
                "\"{}\" at {x:.2}, {y:.2}",
                item.kind
            );
            let square = matches!(found.code, Some(CodeKind::Qr | CodeKind::DataMatrix));
            assert_eq!(found.part, if square { 1 } else { 2 }, "{}", item.kind);
        }
        // A code part that reads nothing, or is checked, is refused.
        let mut job = vision.job(CODES_PRACTICE_JOB).unwrap();
        job.parts[0].finder = Finder::Code {
            kinds: CodeSet::default(),
        };
        assert!(vision.save_job(job).is_err());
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
