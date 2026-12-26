//! A dry run: a saved program, or a text, run on a twin of the cell instead of the cell.
//!
//! The twin is a second [`Engine`] on a thread of its own, with a copy of the open project
//! (programs, variables, vision jobs, devices) in a scratch folder and every device the
//! simulators can play replaced by its simulator, homed and standing where the real one
//! stands when the real one is homed. Its clock is tokio's paused clock: a minute of the
//! program takes a fraction of a second, and the time it reports is the cycle time the
//! simulators give.
//!
//! The twin opens no port and takes no picture with a real camera, asks no external
//! detector and has no PLC door or emergency-stop signal. Nothing of it reaches the app: the
//! project copy is thrown away. So a dry run is a read for the app's rules: an AI assistant
//! may use it without "Allow AI control".
//!
//! What it reports: how the run ended (and on which line, with which error), the simulated
//! time, every robot's travel (where it started and ended, the box its tool stayed in, how far
//! it went, how often the tool came on, how long it moved), the lines each device was sent,
//! the errors the devices answered, what the program printed and the variables it changed.

use crate::*;
use deltax_sim::{SimOptions, Simulator};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

/// Simulated time a run may take when the request names none.
pub const DEFAULT_MAX_SECONDS: f64 = 300.0;
/// The most simulated time a run may take.
pub const MAX_SECONDS: f64 = 3600.0;
/// The most real time a dry run may take: a program that computes without end is stopped.
pub const REAL_LIMIT: Duration = Duration::from_secs(60);
/// How often the robots' positions are read (simulated time).
const SAMPLE: Duration = Duration::from_millis(10);
/// The most path points given per robot when the request names no number.
const MAX_PATH_POINTS: usize = 300;
/// The most path points a request may ask for (the app's 3D view plays the path back).
pub const MAX_PATH_POINTS_ASKED: usize = 3000;
/// A path point is kept when the tool moved this far from the last one kept (mm), or one of
/// an arm's joints turned this far (degrees).
const PATH_STEP_MM: f64 = 1.0;
const PATH_STEP_DEG: f64 = 1.0;
const MAX_OUTPUT: usize = 200;
const MAX_VARIABLES: usize = 100;
const MAX_PROBLEMS: usize = 20;
const MAX_DIAGNOSTICS: usize = 30;

/// What to run, and how.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DryRunRequest {
    /// The id of a saved program. Either this or `source`.
    pub program: Option<String>,
    /// A GScript text, not saved. Either this or `program`.
    pub source: Option<String>,
    /// The device for lines without a device prefix (else the program's, else the first
    /// robot), as for a real run.
    pub device: Option<DeviceId>,
    /// Stop the run after this much simulated time (seconds, default 300, at most 3600).
    pub max_seconds: Option<f64>,
    /// `None`: each robot and slider starts homed if the real one is homed now, where it
    /// stands; `Some(true)`: all start homed (at home); `Some(false)`: none is homed.
    pub homed: Option<bool>,
    /// Also give each robot's path (at most 300 points).
    pub path: bool,
    /// With `path`: give at most this many points per robot (default 300, at most 3000).
    pub path_points: Option<usize>,
    /// Temporary axial tip on a simulated Elbot starting at home. Only the twin changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_tool_length: Option<f64>,
}

/// How a dry run ended.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DryRunVerdict {
    /// The program ran to its end.
    Completed,
    /// A script error or a device's refusal ended it.
    Failed,
    /// A device fault (timeout, lost link) faulted the twin's cell.
    Faulted,
    /// The text has errors: it did not run.
    Invalid,
    /// Still running after the simulated time allowed: stopped (a program that waits for
    /// something that never comes ends here too).
    TimeLimit,
    /// Still running after a minute of real time: stopped.
    TooSlow,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DryRunError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// A point of a robot's tool (mm), or of its path with the time since the start (ms) and
/// whether the tool was on.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DryRunPoint {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t_ms: Option<u64>,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<bool>,
    /// A path point: the program line running then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// A path point of a six-joint arm: its joint angles J1 to J6 (degrees), which the 3D
    /// view poses the arm with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joints: Option<[f64; 6]>,
    /// A path point of a robot with a turning axis W and no arm joints (a Delta X robot):
    /// how far W is turned (degrees), which the 3D view turns what the tool carries with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
}

/// A robot's travel during the run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DryRunRobot {
    pub start: DryRunPoint,
    pub end: DryRunPoint,
    /// The lowest corner of the box the tool stayed in.
    pub min: DryRunPoint,
    /// The highest corner.
    pub max: DryRunPoint,
    /// How far the tool went (mm).
    pub travel_mm: f64,
    /// How often the tool (vacuum, gripper, pen…) was switched on. Delta X 2 and 3 only: a
    /// Delta X S has outputs, not one tool.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_on: Option<u32>,
    /// A Delta X S: how often a command switched one of its outputs on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outputs_on: Option<u32>,
    /// How long it moved (ms).
    pub moving_ms: u64,
    pub homed_at_start: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<DryRunPoint>,
}

/// What the tool ran into.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DryRunObstacle {
    /// Below the robot's table height.
    Table,
    /// Into one of the robot's keep-out boxes.
    KeepOut,
    /// Into the wall of a vision job's bin (the tool's radius counted).
    BinWall,
    /// Below the floor of a vision job's bin.
    BinFloor,
}

/// A robot's tool going where the cell has something.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DryRunCollision {
    pub device: DeviceId,
    pub with: DryRunObstacle,
    /// The keep-out box, or the vision job of the bin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The program's line when it first went in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// Where and when (ms from the start) it first went in.
    pub at: DryRunPoint,
    /// How far in it went at the deepest (mm).
    pub depth_mm: f64,
    /// How many times it went in.
    pub times: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DryRunDevice {
    pub id: DeviceId,
    pub name: String,
    pub profile: String,
    /// Played by a simulator in the twin.
    pub simulated: bool,
    /// Lines sent to it during the run.
    pub lines_sent: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub robot: Option<DryRunRobot>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DryRunOutput {
    pub level: OutputLevel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DryRunVariable {
    pub name: String,
    /// `None`: the run made it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<VarValue>,
    pub after: VarValue,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DryRunReport {
    pub verdict: DryRunVerdict,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<DryRunError>,
    /// The line the program was on when it ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// Simulated time from the start to the end of the run: the cycle time.
    pub simulated_ms: u64,
    /// Real time the dry run took, the twin's setup included.
    pub real_ms: u64,
    pub devices: Vec<DryRunDevice>,
    /// Where a tool went into the table, a keep-out box or a bin, as far as the project
    /// says where they are (each robot's table height and keep-out boxes, the vision jobs'
    /// bins). Nothing else in the cell is known.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collisions: Vec<DryRunCollision>,
    /// What the program printed, newest last.
    pub output: Vec<DryRunOutput>,
    #[serde(skip_serializing_if = "is_zero")]
    pub output_omitted: usize,
    /// Variables the run changed or made (device fields left out).
    pub variables: Vec<DryRunVariable>,
    #[serde(skip_serializing_if = "is_zero")]
    pub variables_omitted: usize,
    /// Errors the devices answered, and the app's notes about them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
    /// The check of the text: its errors and warnings.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
    /// What the twin does not play like the cell.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Engine {
    /// Run a saved program, or a text, on a twin of the cell (see [`crate::dry_run`]). It
    /// changes nothing in the app and talks to no device, so every caller may: there is no
    /// origin. One at a time (`busy`).
    pub async fn dry_run(&self, request: DryRunRequest) -> Result<DryRunReport> {
        match (&request.program, &request.source) {
            (Some(id), None) => {
                self.project.program(id.trim())?;
            }
            (None, Some(_)) => {}
            _ => {
                return Err(Error::invalid(
                    "Give either program (the id of a saved program) or source (a GScript text).",
                ))
            }
        }
        if let Some(length) = request.preview_tool_length {
            let device = request
                .device
                .as_ref()
                .ok_or_else(|| Error::invalid("A preview tool needs a robot."))?;
            let config = self.get_device(device)?.config;
            if !(length > 0.0 && length <= 1000.0)
                || request.homed != Some(true)
                || config.profile != "elbot"
                || !matches!(config.link, LinkConfig::Simulated { .. })
            {
                return Err(Error::invalid("A preview tool requires a simulated Elbot starting at home and a length in (0, 1000] mm."));
            }
        } else if let Some(device) = &request.device {
            self.get_device(device)?;
        }
        let max = request.max_seconds.unwrap_or(DEFAULT_MAX_SECONDS);
        if !(max.is_finite() && max > 0.0 && max <= MAX_SECONDS) {
            return Err(Error::invalid(format!(
                "max_seconds is the simulated time a run may take: more than 0, at most {MAX_SECONDS}."
            )));
        }
        if self.dry_running.swap(true, Ordering::SeqCst) {
            return Err(Error::new(
                ErrorCode::Busy,
                "A dry run is going: wait for it to end.",
            ));
        }
        struct Done<'a>(&'a AtomicBool);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _done = Done(&self.dry_running);

        // The twin reads the project from disk: what is still to be saved goes there first.
        self.project.flush()?;
        let plan = Plan {
            project: PathBuf::from(self.project.info().path),
            devices: self.list_devices(),
            request,
            max: Duration::from_secs_f64(max),
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::Builder::new()
            .name("dry-run".into())
            .spawn(move || {
                let _ = tx.send(run(plan));
            })
            .map_err(|e| Error::internal(format!("cannot start the dry run: {e}")))?;
        rx.await
            .map_err(|_| Error::internal("the dry run ended without a report"))?
    }
}

/// What the twin is made from.
struct Plan {
    project: PathBuf,
    /// The devices of the app as they are now (connected, homed, where).
    devices: Vec<DeviceInfo>,
    request: DryRunRequest,
    max: Duration,
}

/// A scratch folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "deltax-dry-run-{}-{}-{n}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(plan: Plan) -> Result<DryRunReport> {
    let real = std::time::Instant::now();
    let scratch = Scratch::new()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .map_err(|e| Error::internal(format!("cannot start the dry run's clock: {e}")))?;
    let report = runtime.block_on(twin(plan, &scratch.0, real));
    // Anything the twin left running ends with its runtime, before its folder goes.
    drop(runtime);
    drop(scratch);
    report
}

/// Opens only simulators, and remembers which device each one plays.
struct TwinLinks {
    /// The device the next simulator is for.
    next: Mutex<Option<DeviceId>>,
    sims: Mutex<Vec<(DeviceId, Simulator)>>,
}

#[async_trait::async_trait]
impl LinkOpener for TwinLinks {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        match config {
            LinkConfig::Simulated { model }
                if model == deltax_contract::signal_lines::WELDER_SIM =>
            {
                Ok(deltax_link::modbus::sim::open_welder())
            }
            LinkConfig::Simulated { model } if model == deltax_link::modbus::SIMULATED_MODEL => {
                Ok(deltax_link::modbus::open_simulated())
            }
            LinkConfig::Simulated { model } => {
                let sim = Simulator::spawn_for_dry_run(
                    model,
                    SimOptions {
                        time_scale: 1.0,
                        start_homed: false,
                    },
                )?;
                let link = sim.connect();
                if let Some(id) = self.next.lock().take() {
                    self.sims.lock().push((id, sim));
                }
                Ok(link)
            }
            _ => Err(Error::unsupported("A dry run opens no real port.")),
        }
    }
}

impl TwinLinks {
    fn sim(&self, device: &str) -> Option<Simulator> {
        self.sims
            .lock()
            .iter()
            .find(|(id, _)| id == device)
            .map(|(_, sim)| sim.clone())
    }
}

/// The simulator model that plays a device of this profile.
fn sim_model(profile: &str) -> Option<String> {
    (profile == deltax_link::modbus::SIMULATED_MODEL
        || profile == deltax_contract::signal_lines::WELDER_SIM
        || Simulator::models().contains(&profile))
    .then(|| profile.to_string())
}

/// Copy a project folder without its hidden files and folders (the production journal, the
/// pictures of failed parts, the trash).
fn copy_project(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_project(&entry.path(), &to.join(&name))?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}

/// A robot's state read from its simulator.
struct Pose {
    at: [f64; 3],
    tool: bool,
    /// Times a command switched the tool on, since the simulator started (a robot with one
    /// tool).
    switched_on: Option<u64>,
    /// Times a command switched an output on (a Delta X S).
    outputs_on: Option<u64>,
    moving: bool,
    /// The joint angles of a six-joint arm.
    joints: Option<[f64; 6]>,
    /// The W axis of a robot without arm joints (degrees).
    w: Option<f64>,
}

/// The simulated robot's pose. `tip`: an arm's tool tip in the flange's frame: the arm
/// reports its flange, the path and the collisions are of the tip.
fn pose(sim: &Simulator, tip: Option<[f64; 3]>) -> Option<Pose> {
    let snap = sim.snapshot();
    if snap["kind"] != "robot" {
        return None;
    }
    let p = &snap["position"];
    let mut at = [p["x"].as_f64()?, p["y"].as_f64()?, p["z"].as_f64()?];
    if let (Some(tip), Some(w), Some(u), Some(v)) = (
        tip.filter(|_| snap["joints"].is_array()),
        p["w"].as_f64(),
        p["u"].as_f64(),
        p["v"].as_f64(),
    ) {
        let r = deltax_protocol::arm::rotation([w, u, v]);
        for (i, row) in r.iter().enumerate() {
            at[i] += row[0] * tip[0] + row[1] * tip[1] + row[2] * tip[2];
        }
    }
    Some(Pose {
        at,
        tool: crate::practice_world::vacuum_on(&snap),
        switched_on: snap["robot"]["toolSwitchedOn"].as_u64(),
        outputs_on: snap["robot"]["outputsSwitchedOn"].as_u64(),
        moving: snap["moving"].as_bool().unwrap_or(false),
        joints: snap["joints"].as_array().and_then(|q| {
            let q: Vec<f64> = q.iter().filter_map(|v| v.as_f64()).collect();
            <[f64; 6]>::try_from(q).ok()
        }),
        w: if snap["joints"].is_array() {
            None
        } else {
            p["w"].as_f64()
        },
    })
}

/// How far below a surface the tool may go before it counts (a pen, a spring tip), mm.
const SURFACE_TOLERANCE_MM: f64 = deltax_contract::TABLE_TOLERANCE_MM;
/// How thick a bin's wall is taken to be, mm (the project gives only its inside).
const BIN_WALL_MM: f64 = 5.0;
/// A segment between two samples is checked at least every this many mm.
const CHECK_STEP_MM: f64 = 1.0;

/// Something in the cell, robot mm.
#[derive(Clone, Debug)]
enum Obstacle {
    Table {
        z: f64,
    },
    Box {
        name: String,
        x: [f64; 2],
        y: [f64; 2],
        top: f64,
    },
    Bin {
        job: String,
        centre: [f64; 2],
        /// Half its length (along `angle`) and half its width.
        half: [f64; 2],
        /// cos and sin of its angle.
        turn: [f64; 2],
        floor: f64,
        top: f64,
        radius: f64,
    },
}

impl Obstacle {
    /// What the tool at `at` runs into here, and how deep (mm).
    fn hit(&self, at: [f64; 3]) -> Option<(DryRunObstacle, f64)> {
        let [x, y, z] = at;
        match self {
            Obstacle::Table { z: table } => {
                let depth = table - z;
                (depth > SURFACE_TOLERANCE_MM).then_some((DryRunObstacle::Table, depth))
            }
            Obstacle::Box {
                x: bx, y: by, top, ..
            } => {
                let inside = (bx[0]..=bx[1]).contains(&x) && (by[0]..=by[1]).contains(&y);
                (inside && z < *top).then(|| (DryRunObstacle::KeepOut, top - z))
            }
            Obstacle::Bin {
                centre,
                half,
                turn,
                floor,
                top,
                radius,
                ..
            } => {
                if z >= *top {
                    return None;
                }
                let (dx, dy) = (x - centre[0], y - centre[1]);
                // Along the bin's length and across it.
                let u = (dx * turn[0] + dy * turn[1]).abs();
                let v = (-dx * turn[1] + dy * turn[0]).abs();
                let inside = u <= half[0] && v <= half[1];
                if inside {
                    let to_wall = (half[0] - u).min(half[1] - v);
                    if to_wall < *radius {
                        return Some((DryRunObstacle::BinWall, radius - to_wall));
                    }
                    let depth = floor - z;
                    return (depth > SURFACE_TOLERANCE_MM)
                        .then_some((DryRunObstacle::BinFloor, depth));
                }
                let out = ((u - half[0]).max(0.0)).hypot((v - half[1]).max(0.0));
                (out < radius + BIN_WALL_MM).then(|| (DryRunObstacle::BinWall, top - z))
            }
        }
    }

    fn name(&self) -> Option<String> {
        match self {
            Obstacle::Table { .. } => None,
            Obstacle::Box { name, .. } => Some(name.clone()),
            Obstacle::Bin { job, .. } => Some(job.clone()),
        }
    }
}

/// What the project says is around each robot: its table height and keep-out boxes, and the
/// bins of the vision jobs whose camera is calibrated for it (or of every job, with one robot).
fn obstacles(engine: &Engine, robots: &[DeviceConfig]) -> HashMap<DeviceId, Vec<Obstacle>> {
    let mut out: HashMap<DeviceId, Vec<Obstacle>> = HashMap::new();
    for robot in robots {
        let list = out.entry(robot.id.clone()).or_default();
        if let Some(z) = robot.options.table_z {
            list.push(Obstacle::Table { z });
        }
        for b in &robot.options.keep_out {
            list.push(Obstacle::Box {
                name: b.name.clone(),
                x: [b.x_min, b.x_max],
                y: [b.y_min, b.y_max],
                top: b.top_z,
            });
        }
    }
    for job in engine.vision.jobs() {
        let Some(bin) = &job.bin else { continue };
        let calibrated = job
            .camera
            .as_deref()
            .and_then(|c| engine.vision.calibration(c))
            .and_then(|c| c.robot);
        let owner = match calibrated {
            Some(robot) => Some(robot),
            None if robots.len() == 1 => Some(robots[0].id.clone()),
            None => None,
        };
        let Some(list) = owner.and_then(|id| out.get_mut(&id)) else {
            continue;
        };
        let angle = bin.angle.to_radians();
        list.push(Obstacle::Bin {
            job: job.name.clone(),
            centre: [bin.x, bin.y],
            half: [bin.length / 2.0, bin.width / 2.0],
            turn: [angle.cos(), angle.sin()],
            floor: bin.floor_z,
            top: bin.top_z,
            radius: bin.tool_radius.max(0.0),
        });
    }
    out
}

/// A robot's collisions as they are found: one per obstacle and kind (a bin's wall and its
/// floor are two).
struct Hits {
    obstacles: Vec<Obstacle>,
    /// In the order they were first found.
    found: Vec<((usize, DryRunObstacle), DryRunCollision)>,
    /// What the tool is in now.
    inside: Vec<(usize, DryRunObstacle)>,
}

impl Hits {
    fn new(obstacles: Vec<Obstacle>) -> Self {
        Self {
            obstacles,
            found: Vec::new(),
            inside: Vec::new(),
        }
    }

    /// Check the way from `from` to `to` (one sample to the next).
    fn check(
        &mut self,
        device: &str,
        from: [f64; 3],
        to: [f64; 3],
        t: Duration,
        line: Option<u32>,
    ) {
        if self.obstacles.is_empty() {
            return;
        }
        let steps = (distance(from, to) / CHECK_STEP_MM).ceil().max(1.0) as usize;
        for step in 1..=steps {
            let k = step as f64 / steps as f64;
            let at = [
                from[0] + (to[0] - from[0]) * k,
                from[1] + (to[1] - from[1]) * k,
                from[2] + (to[2] - from[2]) * k,
            ];
            let mut now = Vec::new();
            for (i, obstacle) in self.obstacles.iter().enumerate() {
                let Some((with, depth)) = obstacle.hit(at) else {
                    continue;
                };
                let key = (i, with);
                let depth = round(depth, 2);
                let entered = !self.inside.contains(&key);
                now.push(key);
                match self.found.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, found)) => {
                        found.depth_mm = found.depth_mm.max(depth);
                        if entered {
                            found.times += 1;
                        }
                    }
                    None => self.found.push((
                        key,
                        DryRunCollision {
                            device: device.to_string(),
                            with,
                            name: obstacle.name(),
                            line,
                            at: point(at, Some(t), None),
                            depth_mm: depth,
                            times: 1,
                        },
                    )),
                }
            }
            self.inside = now;
        }
    }
}

/// A robot's travel as it is sampled.
struct Track {
    device: DeviceId,
    hits: Hits,
    start: [f64; 3],
    last: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    travel: f64,
    tool: bool,
    /// The simulator's count of tool switches when the run started, and now.
    tool_on_before: Option<u64>,
    tool_on: Option<u64>,
    outputs_on_before: Option<u64>,
    outputs_on: Option<u64>,
    moving: Duration,
    homed: bool,
    /// The path, each point with whether it must survive thinning (the tool stopped, started
    /// or switched there), so that a path played back waits where the robot waited.
    path: Vec<(DryRunPoint, bool)>,
    /// The last point kept: where, the tool, and whether the robot was moving.
    kept: Option<([f64; 3], bool, bool)>,
    /// A six-joint arm's joint angles now, and at the last point kept.
    joints: Option<[f64; 6]>,
    kept_joints: Option<[f64; 6]>,
    /// The W axis now, and at the last point kept (a robot without arm joints).
    w: Option<f64>,
    kept_w: Option<f64>,
}

impl Track {
    fn new(device: &str, first: &Pose, homed: bool, obstacles: Vec<Obstacle>) -> Self {
        Self {
            device: device.to_string(),
            hits: Hits::new(obstacles),
            start: first.at,
            last: first.at,
            min: first.at,
            max: first.at,
            travel: 0.0,
            tool: first.tool,
            tool_on_before: first.switched_on,
            tool_on: first.switched_on,
            outputs_on_before: first.outputs_on,
            outputs_on: first.outputs_on,
            moving: Duration::ZERO,
            homed,
            path: Vec::new(),
            kept: None,
            joints: first.joints,
            kept_joints: None,
            w: first.w,
            kept_w: None,
        }
    }

    fn add(&mut self, pose: &Pose, t: Duration, keep_path: bool, line: Option<u32>) {
        self.hits.check(&self.device, self.last, pose.at, t, line);
        let d = distance(self.last, pose.at);
        self.travel += d;
        for i in 0..3 {
            self.min[i] = self.min[i].min(pose.at[i]);
            self.max[i] = self.max[i].max(pose.at[i]);
        }
        self.tool = pose.tool;
        self.tool_on = pose.switched_on;
        self.outputs_on = pose.outputs_on;
        if pose.moving {
            self.moving += SAMPLE;
        }
        self.last = pose.at;
        self.joints = pose.joints;
        self.w = pose.w;
        if keep_path {
            // An arm may turn its tool where it stands: its joints count as moving too.
            let turned = match (self.kept_joints, pose.joints) {
                (Some(a), Some(b)) => (0..6).any(|i| (a[i] - b[i]).abs() >= PATH_STEP_DEG),
                _ => false,
            } || matches!((self.kept_w, pose.w), (Some(a), Some(b)) if (a - b).abs() >= PATH_STEP_DEG);
            let (keep, anchor) = match self.kept {
                None => (true, true),
                Some((at, tool, moving)) => {
                    let turn = tool != pose.tool || moving != pose.moving;
                    (
                        turn || turned || distance(at, pose.at) >= PATH_STEP_MM,
                        turn,
                    )
                }
            };
            if keep {
                self.kept = Some((pose.at, pose.tool, pose.moving));
                self.kept_joints = pose.joints;
                self.kept_w = pose.w;
                let mut p = point(pose.at, Some(t), Some(pose.tool));
                p.line = line;
                p.joints = pose.joints.map(|q| q.map(|v| round(v, 2)));
                p.w = pose.w.map(|v| round(v, 2));
                self.path.push((p, anchor));
            }
        }
    }

    fn collisions(&mut self) -> Vec<DryRunCollision> {
        std::mem::take(&mut self.hits.found)
            .into_iter()
            .map(|(_, found)| found)
            .collect()
    }

    fn report(mut self, keep_path: bool, max_points: usize, end: Duration) -> DryRunRobot {
        let mut kept = std::mem::take(&mut self.path);
        let mut path = Vec::new();
        if keep_path {
            let mut last = point(self.last, Some(end), Some(self.tool));
            last.joints = self.joints.map(|q| q.map(|v| round(v, 2)));
            last.w = self.w.map(|v| round(v, 2));
            if kept.last().map(|(p, _)| (p.x, p.y, p.z, p.tool))
                != Some((last.x, last.y, last.z, last.tool))
            {
                let line = kept.last().and_then(|(p, _)| p.line);
                kept.push((DryRunPoint { line, ..last }, true));
            }
            path = thin_kept(kept, max_points);
        }
        DryRunRobot {
            start: point(self.start, None, None),
            end: point(self.last, None, None),
            min: point(self.min, None, None),
            max: point(self.max, None, None),
            travel_mm: round(self.travel, 1),
            tool_on: self
                .tool_on
                .zip(self.tool_on_before)
                .map(|(now, before)| now.saturating_sub(before) as u32),
            outputs_on: self
                .outputs_on
                .zip(self.outputs_on_before)
                .map(|(now, before)| now.saturating_sub(before) as u32),
            moving_ms: self.moving.as_millis() as u64,
            homed_at_start: self.homed,
            path,
        }
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn round(v: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (v * k).round() / k
}

fn point(at: [f64; 3], t: Option<Duration>, tool: Option<bool>) -> DryRunPoint {
    DryRunPoint {
        t_ms: t.map(|t| t.as_millis() as u64),
        x: round(at[0], 2),
        y: round(at[1], 2),
        z: round(at[2], 2),
        tool,
        line: None,
        joints: None,
        w: None,
    }
}

/// At most `max` points: every anchor (and the ends) first, the others evenly picked
/// between them. With more anchors than room, the anchors are thinned evenly.
fn thin_kept(points: Vec<(DryRunPoint, bool)>, max: usize) -> Vec<DryRunPoint> {
    if points.len() <= max || max < 2 {
        return points.into_iter().map(|(p, _)| p).collect();
    }
    let last = points.len() - 1;
    let anchor = |i: usize| i == 0 || i == last || points[i].1;
    let anchors = (0..points.len()).filter(|&i| anchor(i)).count();
    if anchors >= max {
        let only: Vec<DryRunPoint> = (0..points.len())
            .filter(|&i| anchor(i))
            .map(|i| points[i].0)
            .collect();
        return thin(only, max);
    }
    let others: Vec<usize> = (0..points.len()).filter(|&i| !anchor(i)).collect();
    let room = max - anchors;
    let mut chosen: Vec<bool> = (0..points.len()).map(anchor).collect();
    for k in 0..room {
        // Evenly through the others, both ends included when there is room for two.
        let at = if room == 1 {
            others.len() / 2
        } else {
            (k * (others.len() - 1) + (room - 1) / 2) / (room - 1)
        };
        chosen[others[at]] = true;
    }
    points
        .into_iter()
        .zip(chosen)
        .filter(|(_, c)| *c)
        .map(|((p, _), _)| p)
        .collect()
}

/// At most `max` points, evenly picked, the first and the last kept.
fn thin(points: Vec<DryRunPoint>, max: usize) -> Vec<DryRunPoint> {
    if points.len() <= max || max < 2 {
        return points;
    }
    let last = points.len() - 1;
    (0..max)
        .map(|i| points[(i * last + (max - 1) / 2) / (max - 1)])
        .collect()
}

/// Build the twin, run the program on it and say what happened.
async fn twin(plan: Plan, scratch: &Path, real: std::time::Instant) -> Result<DryRunReport> {
    let manual = || CommandOrigin::Manual;
    let folder = plan
        .project
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "project".into());
    let copy = scratch.join("twin").join(folder);
    copy_project(&plan.project, &copy).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot copy the project for the dry run: {e}"),
        )
    })?;
    let links = Arc::new(TwinLinks {
        next: Mutex::new(None),
        sims: Mutex::new(Vec::new()),
    });
    let engine = Engine::build(
        scratch.join("data"),
        scratch.join("projects"),
        links.clone(),
        false,
    )
    .await?;
    engine.vision.keep_to_practice();
    engine
        .open_project(&copy.to_string_lossy(), manual())
        .await?;
    let report = play(&engine, &links, &plan, real).await;
    engine.stop_all_programs().await;
    engine.shutdown().await;
    report
}

async fn play(
    engine: &Engine,
    links: &TwinLinks,
    plan: &Plan,
    real: std::time::Instant,
) -> Result<DryRunReport> {
    let manual = || CommandOrigin::Manual;
    let mut notes = Vec::new();

    // No PLC door in the twin, and no emergency-stop signal to read.
    if engine.line_setup().estop.is_some() {
        notes.push("The emergency-stop signal is not watched in a dry run.".to_string());
    }
    if engine.line_status().setup_problem.is_some() {
        notes.push(
            "The line setup of this project cannot be read: the real cell does not move until it is saved again."
                .to_string(),
        );
    }
    engine.set_line_setup(LineSetup::default(), manual())?;
    for job in engine.vision.jobs() {
        if let Some(camera) = job.camera.as_deref().filter(|c| !c.is_empty()) {
            if !engine.vision.is_simulated_camera(camera) {
                notes.push(format!(
                    "Vision job \"{}\" uses a real camera ({camera}): it takes no picture in a dry run.",
                    job.name
                ));
            }
        }
        if job.detector.is_some() {
            notes.push(format!(
                "Vision job \"{}\" asks an external detector: not in a dry run.",
                job.name
            ));
        }
    }

    // Every device the simulators can play, played by one.
    let mut devices = Vec::new();
    for info in engine.list_devices() {
        let config = info.config.clone();
        let real_device = plan.devices.iter().find(|d| d.config.id == config.id);
        let Some(model) = sim_model(&config.profile) else {
            notes.push(format!(
                "{} ({}) has no simulator: lines for it fail in a dry run.",
                config.id, config.profile
            ));
            devices.push((config, false, false));
            continue;
        };
        // A simulated device can have fitted axes in its model options.
        // Preserve those only when the underlying model matches this profile.
        let model = match &config.link {
            LinkConfig::Simulated { model: spec }
                if spec.split('?').next() == Some(model.as_str()) =>
            {
                spec.clone()
            }
            _ => model,
        };
        let mut twin_config = config.clone();
        twin_config.link = LinkConfig::Simulated { model };
        twin_config.auto_connect = false;
        twin_config.usb = None;
        if plan.request.device.as_ref() == Some(&config.id) {
            if let Some(length) = plan.request.preview_tool_length {
                twin_config.options.tool_name = None;
                twin_config.options.tool_offset = None;
                twin_config.options.tool_length = Some(length);
            }
        }
        let connected = async {
            engine.update_device(twin_config, manual())?;
            *links.next.lock() = Some(config.id.clone());
            engine.connect_device(&config.id, manual()).await
        }
        .await;
        if let Err(e) = connected {
            notes.push(format!(
                "{} could not be simulated: {}",
                config.id, e.message
            ));
            devices.push((config, false, false));
            continue;
        }
        let real_state = real_device.map(|d| &d.state);
        let live = real_device.is_some_and(|d| {
            !matches!(
                d.connection,
                ConnectionState::Disconnected | ConnectionState::Lost
            )
        });
        let real_homed = live
            && real_state.is_some_and(|s| {
                s.robot
                    .as_ref()
                    .is_some_and(|r| r.homed == HomeState::Homed && !r.stopped)
                    || s.slider
                        .as_ref()
                        .is_some_and(|s| s.homed == HomeState::Homed)
            });
        let homes = matches!(config.kind, DeviceKind::Robot | DeviceKind::Slider);
        let home = homes && plan.request.homed.unwrap_or(real_homed);
        let mut homed = false;
        if home {
            match engine
                .device_action(&config.id, DeviceAction::Home, manual())
                .await
            {
                Ok(_) => homed = true,
                Err(e) => notes.push(format!(
                    "{} could not be homed in the twin: {}",
                    config.id, e.message
                )),
            }
        }
        // Where the real robot stands, when it is sure of it. Above the area moves may go to
        // it can only stand at home, and each robot's home is a little different: the twin
        // stays at its own.
        let z_top = engine
            .list_profiles()
            .into_iter()
            .find(|p| p.id == config.profile)
            .and_then(|p| p.workspace)
            .map(|w| w.z_max);
        let stands = real_state
            .and_then(|s| s.robot.as_ref())
            .filter(|r| r.position_trusted)
            .and_then(|r| r.position)
            .filter(|p| !z_top.is_some_and(|top| p.z > top + 0.05));
        // Asked to start at home: it stays there. A real robot standing at home is where the
        // twin already is: home can be above the area moves may go to, so it is not sent there.
        let at_real = homed && real_homed && plan.request.homed != Some(true);
        let twin_at = engine
            .get_device(&config.id)
            .ok()
            .and_then(|d| d.state.robot)
            .and_then(|r| r.position);
        let already = |p: &Position| {
            twin_at.is_some_and(|t| {
                (t.x - p.x).abs() < 0.05 && (t.y - p.y).abs() < 0.05 && (t.z - p.z).abs() < 0.05
            })
        };
        // An arm goes to the real one's joint angles: the same place can be reached in other
        // poses, and a move that one pose makes may pass a pose another cannot hold.
        let joints = real_state
            .and_then(|s| s.robot.as_ref())
            .filter(|r| r.position_trusted)
            .and_then(|r| r.joints);
        if let (true, Some(q), Some(_)) = (at_real, joints, stands) {
            let action = DeviceAction::MoveJoints {
                joints: q.map(Some),
                feed: None,
            };
            match engine.device_action(&config.id, action, manual()).await {
                // The app reads the pose back after a move by joint angles.
                Ok(_) => {
                    for _ in 0..500 {
                        let known = engine
                            .get_device(&config.id)
                            .ok()
                            .and_then(|d| d.state.robot)
                            .is_some_and(|r| r.position_trusted);
                        if known {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                }
                Err(e) => notes.push(format!(
                    "{} starts at home: it could not take the real one's pose ({}).",
                    config.name, e.message
                )),
            }
        } else if let (true, Some(p)) = (at_real, stands.filter(|p| !already(p))) {
            let target = PositionTarget {
                x: Some(p.x),
                y: Some(p.y),
                z: Some(p.z),
                w: None,
                u: None,
                v: None,
            };
            let moved = engine
                .device_action(
                    &config.id,
                    DeviceAction::MoveTo {
                        target,
                        relative: false,
                        motion: None,
                    },
                    manual(),
                )
                .await;
            if let Err(e) = moved {
                notes.push(format!(
                    "{} starts at home: it could not go where the real one stands ({}).",
                    config.name, e.message
                ));
            }
        }
        if homes && !homed {
            notes.push(format!(
                "{} starts not homed, {}.",
                config.name,
                if plan.request.homed == Some(false) {
                    "as asked"
                } else {
                    "like the real one"
                }
            ));
        }
        devices.push((config, true, homed));
    }

    // The program.
    let id = match (&plan.request.program, &plan.request.source) {
        (Some(id), _) => id.trim().to_string(),
        (None, Some(source)) => {
            engine
                .create_program("Dry run", Some(source.clone()), manual())?
                .id
        }
        (None, None) => return Err(Error::invalid("nothing to run")),
    };
    let doc = engine.get_program(&id)?;
    let checked = engine.gscript_validate(&doc.source);
    let diagnostics: Vec<Diagnostic> = checked
        .diagnostics
        .iter()
        .take(MAX_DIAGNOSTICS)
        .cloned()
        .collect();
    let invalid = checked
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Error);

    let vars_before: HashMap<String, VarValue> = engine
        .list_vars(None)
        .into_iter()
        .map(|v| (v.name, v.value))
        .collect();
    let mut events = engine.subscribe();
    let robots: Vec<DeviceConfig> = devices
        .iter()
        .filter(|(c, _, _)| c.kind == DeviceKind::Robot)
        .map(|(c, _, _)| c.clone())
        .collect();
    let mut around = obstacles(engine, &robots);
    let mut tracks: HashMap<DeviceId, Track> = HashMap::new();
    // The tool in use now: a program may pick another with useTool, and the path, the trail
    // and the collisions are of its tip from then on.
    let tip = |device: &DeviceId| {
        engine
            .get_device(device)
            .ok()
            .and_then(|d| d.config.options.tool_tip())
    };
    for (config, simulated, homed) in &devices {
        if let (true, Some(sim)) = (*simulated, links.sim(&config.id)) {
            if let Some(first) = pose(&sim, tip(&config.id)) {
                let things = around.remove(&config.id).unwrap_or_default();
                tracks.insert(
                    config.id.clone(),
                    Track::new(&config.id, &first, *homed, things),
                );
            }
        }
    }
    let start = tokio::time::Instant::now();
    let mut verdict = None;
    let mut error = None;
    let mut ended_line = None;

    if invalid {
        verdict = Some(DryRunVerdict::Invalid);
        if let Some(first) = checked
            .diagnostics
            .iter()
            .find(|d| d.severity == Severity::Error)
        {
            error = Some(DryRunError {
                code: first.code.clone(),
                message: first.message.clone(),
                line: Some(first.line),
            });
        }
    } else if let Err(e) = engine.run_program(
        &id,
        RunOptions {
            default_device: plan.request.device.clone(),
            from_line: None,
        },
        manual(),
    ) {
        verdict = Some(DryRunVerdict::Failed);
        error = Some(DryRunError {
            code: code_of(e.code),
            message: e.message,
            line: None,
        });
    }

    let mut output: VecDeque<DryRunOutput> = VecDeque::new();
    let mut output_omitted = 0;
    let mut sent: HashMap<DeviceId, u32> = HashMap::new();
    let mut problems: Vec<String> = Vec::new();
    let mut drain = |events: &mut broadcast::Receiver<CoreEvent>| loop {
        match events.try_recv() {
            Ok(CoreEvent::WorkerOutput { output: out }) => {
                if output.len() == MAX_OUTPUT {
                    output.pop_front();
                    output_omitted += 1;
                }
                output.push_back(DryRunOutput {
                    level: out.level,
                    line: out.line,
                    text: out.text,
                });
            }
            Ok(CoreEvent::Log { line }) => {
                let Some(device) = line.device.clone() else {
                    continue;
                };
                match line.dir {
                    LogDir::Tx => *sent.entry(device).or_default() += 1,
                    LogDir::Error if problems.len() < MAX_PROBLEMS => {
                        problems.push(format!("{device}: {}", line.text))
                    }
                    _ => {}
                }
            }
            Ok(_) => {}
            Err(broadcast::error::TryRecvError::Lagged(_)) => {}
            Err(_) => break,
        }
    };

    let keep_path = plan.request.path;
    let max_points = plan
        .request
        .path_points
        .unwrap_or(MAX_PATH_POINTS)
        .clamp(2, MAX_PATH_POINTS_ASKED);
    while verdict.is_none() {
        let t = start.elapsed();
        let worker = engine.list_workers().into_iter().find(|w| w.program == id);
        let line_now = worker.as_ref().and_then(|w| w.line).or(ended_line);
        for (device, track) in tracks.iter_mut() {
            if let Some(pose) = links.sim(device).and_then(|sim| pose(&sim, tip(device))) {
                track.add(&pose, t, keep_path, line_now);
            }
        }
        drain(&mut events);
        if let Some(worker) = worker {
            if !worker.state.is_active() && worker.finished_at.is_some() {
                ended_line = worker.line;
                verdict = Some(match worker.state {
                    WorkerState::Completed => DryRunVerdict::Completed,
                    WorkerState::Faulted => DryRunVerdict::Faulted,
                    _ => DryRunVerdict::Failed,
                });
                error = worker.error.map(|d| DryRunError {
                    code: d.code,
                    message: d.message,
                    line: Some(d.line),
                });
                break;
            }
            ended_line = worker.line;
        }
        if t >= plan.max {
            verdict = Some(DryRunVerdict::TimeLimit);
        } else if real.elapsed() >= REAL_LIMIT {
            verdict = Some(DryRunVerdict::TooSlow);
        } else {
            tokio::time::sleep(SAMPLE).await;
        }
    }
    let elapsed = start.elapsed();
    // Where the run left each robot.
    for (device, track) in tracks.iter_mut() {
        if let Some(pose) = links.sim(device).and_then(|sim| pose(&sim, tip(device))) {
            track.add(&pose, elapsed, keep_path, ended_line);
        }
    }
    if matches!(
        verdict,
        Some(DryRunVerdict::TimeLimit | DryRunVerdict::TooSlow)
    ) {
        engine.stop_all_programs().await;
    }
    drain(&mut events);
    let verdict = verdict.unwrap_or(DryRunVerdict::Failed);

    // What the run changed.
    let device_ids: Vec<&str> = devices.iter().map(|(c, _, _)| c.id.as_str()).collect();
    let mut variables: Vec<DryRunVariable> = engine
        .list_vars(None)
        .into_iter()
        .filter(|v| {
            let head = v.name.split('.').next().unwrap_or_default();
            !device_ids.contains(&head)
        })
        .filter(|v| vars_before.get(&v.name) != Some(&v.value))
        .map(|v| DryRunVariable {
            before: vars_before.get(&v.name).cloned(),
            name: v.name,
            after: v.value,
        })
        .collect();
    variables.sort_by(|a, b| a.name.cmp(&b.name));
    let variables_omitted = variables.len().saturating_sub(MAX_VARIABLES);
    variables.truncate(MAX_VARIABLES);

    let mut collisions: Vec<DryRunCollision> = tracks
        .values_mut()
        .flat_map(|track| track.collisions())
        .collect();
    collisions.sort_by_key(|c| c.at.t_ms);
    let devices = devices
        .into_iter()
        .map(|(config, simulated, _)| DryRunDevice {
            lines_sent: sent.get(&config.id).copied().unwrap_or(0),
            robot: tracks
                .remove(&config.id)
                .map(|track| track.report(keep_path, max_points, elapsed)),
            id: config.id,
            name: config.name,
            profile: config.profile,
            simulated,
        })
        .collect();

    Ok(DryRunReport {
        verdict,
        error,
        line: ended_line,
        simulated_ms: elapsed.as_millis() as u64,
        real_ms: real.elapsed().as_millis() as u64,
        devices,
        collisions,
        output: output.into(),
        output_omitted,
        variables,
        variables_omitted,
        problems,
        diagnostics,
        notes,
    })
}

/// The camelCase name of an error code, as the contract writes it.
fn code_of(code: ErrorCode) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| format!("{code:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinning_keeps_the_ends_and_the_count() {
        let points: Vec<DryRunPoint> = (0..1000)
            .map(|i| point([i as f64, 0.0, 0.0], None, None))
            .collect();
        let thinned = thin(points, 300);
        assert_eq!(thinned.len(), 300);
        assert_eq!(thinned[0].x, 0.0);
        assert_eq!(thinned[299].x, 999.0);
        assert!(thinned.windows(2).all(|w| w[0].x < w[1].x));
        let few: Vec<DryRunPoint> = (0..5)
            .map(|i| point([i as f64, 0.0, 0.0], None, None))
            .collect();
        assert_eq!(thin(few, 300).len(), 5);
    }

    #[test]
    fn thinning_keeps_where_the_robot_stopped() {
        // 1000 points; the robot stops at 400 and starts again at 700.
        let points: Vec<(DryRunPoint, bool)> = (0..1000)
            .map(|i| {
                (
                    point([i as f64, 0.0, 0.0], None, None),
                    i == 400 || i == 700,
                )
            })
            .collect();
        let thinned = thin_kept(points, 50);
        assert_eq!(thinned.len(), 50);
        assert_eq!(thinned[0].x, 0.0);
        assert_eq!(thinned[49].x, 999.0);
        assert!(thinned.iter().any(|p| p.x == 400.0) && thinned.iter().any(|p| p.x == 700.0));
        assert!(thinned.windows(2).all(|w| w[0].x < w[1].x));
        // More anchors than room: thinned evenly among themselves.
        let busy: Vec<(DryRunPoint, bool)> = (0..100)
            .map(|i| (point([i as f64, 0.0, 0.0], None, None), true))
            .collect();
        assert_eq!(thin_kept(busy, 10).len(), 10);
    }

    #[test]
    fn only_the_simulated_models_are_played() {
        assert_eq!(sim_model("delta-x-3").as_deref(), Some("delta-x-3"));
        assert_eq!(
            sim_model("delta-x-s-d800").as_deref(),
            Some("delta-x-s-d800")
        );
        assert_eq!(sim_model("modbus-io").as_deref(), Some("modbus-io"));
        assert_eq!(sim_model("generic"), None);
        assert_eq!(sim_model("desktop-conveyor"), None);
    }

    #[test]
    fn a_turned_bin_has_its_walls_where_it_is_turned() {
        // 200 long along Y (turned 90°), 100 wide along X, tool radius 5.
        let angle = 90f64.to_radians();
        let bin = Obstacle::Bin {
            job: "Bin".into(),
            centre: [10.0, 20.0],
            half: [100.0, 50.0],
            turn: [angle.cos(), angle.sin()],
            floor: -400.0,
            top: -340.0,
            radius: 5.0,
        };
        let kind = |at: [f64; 3]| bin.hit(at).map(|(k, _)| k);
        // Inside, away from the walls, above the floor: free.
        assert_eq!(kind([10.0, 110.0, -390.0]), None);
        assert_eq!(kind([50.0, 20.0, -390.0]), None);
        // Near the long side's wall (X 60), near the short side's (Y 120).
        assert_eq!(kind([57.0, 20.0, -390.0]), Some(DryRunObstacle::BinWall));
        assert_eq!(kind([10.0, 117.0, -390.0]), Some(DryRunObstacle::BinWall));
        // On the wall from outside, and far outside.
        assert_eq!(kind([63.0, 20.0, -390.0]), Some(DryRunObstacle::BinWall));
        assert_eq!(kind([90.0, 20.0, -390.0]), None);
        // Above the walls: free anywhere; below the floor: the floor.
        assert_eq!(kind([60.0, 20.0, -339.0]), None);
        assert_eq!(kind([10.0, 20.0, -400.5]), None);
        assert_eq!(kind([10.0, 20.0, -402.0]), Some(DryRunObstacle::BinFloor));
    }

    #[test]
    fn a_copy_leaves_the_hidden_files_behind() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("p");
        std::fs::create_dir_all(from.join("programs")).unwrap();
        std::fs::create_dir_all(from.join(".failed-parts/run-1")).unwrap();
        std::fs::write(from.join("project.json"), "{}").unwrap();
        std::fs::write(from.join("programs/a.gscript"), "G28").unwrap();
        std::fs::write(from.join(".production.jsonl"), "x").unwrap();
        std::fs::write(from.join(".failed-parts/run-1/a.jpg"), "x").unwrap();
        let to = dir.path().join("q");
        copy_project(&from, &to).unwrap();
        assert!(to.join("project.json").is_file());
        assert!(to.join("programs/a.gscript").is_file());
        assert!(!to.join(".production.jsonl").exists());
        assert!(!to.join(".failed-parts").exists());
    }
}
