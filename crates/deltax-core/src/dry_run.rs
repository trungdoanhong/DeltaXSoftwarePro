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
/// The most path points given per robot.
const MAX_PATH_POINTS: usize = 300;
/// A path point is kept when the tool moved this far from the last one kept (mm).
const PATH_STEP_MM: f64 = 1.0;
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
    /// How long it moved (ms).
    pub moving_ms: u64,
    pub homed_at_start: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<DryRunPoint>,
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
        if let Some(device) = &request.device {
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
            LinkConfig::Simulated { model } if model == deltax_link::modbus::SIMULATED_MODEL => {
                Ok(deltax_link::modbus::open_simulated())
            }
            LinkConfig::Simulated { model } => {
                let sim = Simulator::spawn(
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
    (profile == deltax_link::modbus::SIMULATED_MODEL || Simulator::models().contains(&profile))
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
    moving: bool,
}

fn pose(sim: &Simulator) -> Option<Pose> {
    let snap = sim.snapshot();
    if snap["kind"] != "robot" {
        return None;
    }
    let p = &snap["position"];
    Some(Pose {
        at: [p["x"].as_f64()?, p["y"].as_f64()?, p["z"].as_f64()?],
        tool: snap["outputs"]["tool"].as_bool().unwrap_or(false),
        switched_on: snap["robot"]["toolSwitchedOn"].as_u64(),
        moving: snap["moving"].as_bool().unwrap_or(false),
    })
}

/// A robot's travel as it is sampled.
struct Track {
    start: [f64; 3],
    last: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    travel: f64,
    tool: bool,
    /// The simulator's count of tool switches when the run started, and now.
    tool_on_before: Option<u64>,
    tool_on: Option<u64>,
    moving: Duration,
    homed: bool,
    path: Vec<DryRunPoint>,
    kept: Option<([f64; 3], bool)>,
}

impl Track {
    fn new(first: &Pose, homed: bool) -> Self {
        Self {
            start: first.at,
            last: first.at,
            min: first.at,
            max: first.at,
            travel: 0.0,
            tool: first.tool,
            tool_on_before: first.switched_on,
            tool_on: first.switched_on,
            moving: Duration::ZERO,
            homed,
            path: Vec::new(),
            kept: None,
        }
    }

    fn add(&mut self, pose: &Pose, t: Duration, keep_path: bool) {
        let d = distance(self.last, pose.at);
        self.travel += d;
        for i in 0..3 {
            self.min[i] = self.min[i].min(pose.at[i]);
            self.max[i] = self.max[i].max(pose.at[i]);
        }
        self.tool = pose.tool;
        self.tool_on = pose.switched_on;
        if pose.moving {
            self.moving += SAMPLE;
        }
        self.last = pose.at;
        if keep_path {
            let keep = match self.kept {
                None => true,
                Some((at, tool)) => tool != pose.tool || distance(at, pose.at) >= PATH_STEP_MM,
            };
            if keep {
                self.kept = Some((pose.at, pose.tool));
                self.path.push(point(pose.at, Some(t), Some(pose.tool)));
            }
        }
    }

    fn report(mut self, keep_path: bool, end: Duration) -> DryRunRobot {
        let mut path = std::mem::take(&mut self.path);
        if keep_path {
            let last = point(self.last, Some(end), Some(self.tool));
            if path.last().map(|p| (p.x, p.y, p.z, p.tool))
                != Some((last.x, last.y, last.z, last.tool))
            {
                path.push(last);
            }
            path = thin(path, MAX_PATH_POINTS);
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
    }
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
    let line = engine.line_setup();
    if line.estop.is_some() || line.start.is_some() || line.stop.is_some() {
        if line.estop.is_some() {
            notes.push("The emergency-stop signal is not watched in a dry run.".to_string());
        }
        engine.set_line_setup(LineSetup::default(), manual())?;
    }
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
        let mut twin_config = config.clone();
        twin_config.link = LinkConfig::Simulated { model };
        twin_config.auto_connect = false;
        twin_config.usb = None;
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
        // Where the real robot stands, when it is sure of it.
        let stands = real_state
            .and_then(|s| s.robot.as_ref())
            .filter(|r| r.position_trusted)
            .and_then(|r| r.position);
        // Asked to start at home: it stays there.
        let at_real = homed && real_homed && plan.request.homed != Some(true);
        if let (true, Some(p)) = (at_real, stands) {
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
                    config.id, e.message
                ));
            }
        }
        if homes && !homed {
            notes.push(format!(
                "{} starts not homed, {}.",
                config.id,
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
    let mut tracks: HashMap<DeviceId, Track> = HashMap::new();
    for (config, simulated, homed) in &devices {
        if let (true, Some(sim)) = (*simulated, links.sim(&config.id)) {
            if let Some(first) = pose(&sim) {
                tracks.insert(config.id.clone(), Track::new(&first, *homed));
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
    while verdict.is_none() {
        let t = start.elapsed();
        for (device, track) in tracks.iter_mut() {
            if let Some(pose) = links.sim(device).as_ref().and_then(pose) {
                track.add(&pose, t, keep_path);
            }
        }
        drain(&mut events);
        if let Some(worker) = engine.list_workers().into_iter().find(|w| w.program == id) {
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
        if let Some(pose) = links.sim(device).as_ref().and_then(pose) {
            track.add(&pose, elapsed, keep_path);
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

    let devices = devices
        .into_iter()
        .map(|(config, simulated, _)| DryRunDevice {
            lines_sent: sent.get(&config.id).copied().unwrap_or(0),
            robot: tracks
                .remove(&config.id)
                .map(|track| track.report(keep_path, elapsed)),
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
