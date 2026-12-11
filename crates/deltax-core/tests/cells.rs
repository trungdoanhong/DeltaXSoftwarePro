//! Whole cells, simulated: robots, a conveyor, an encoder and a camera placed where a real
//! cell would have them, set up and run the way a user does it in the app.
//!
//! * Sorting: a Delta X 2 and a camera over its table, parts of three colours, one place
//!   for each colour.
//! * A belt that only runs or stops, carrying parts past a tilted camera beside it and then
//!   to a Delta X 2 that stands at a slant to it (the camera cannot see the robot's area).
//! * A belt that runs steadily at a known speed (a hand switch, no encoder), a camera
//!   upstream that hands its pictures over late, calibrated with a chessboard and a straight
//!   tool with 4 marks laid along the belt.
//! * Two Delta X S over one X Conveyor with an X Encoder, the camera ahead of both.
//! * Parts the colour of the table, found by their outline and put down all facing one
//!   way by a Delta X S that turns its tool (W): from a table, and from a belt.
//! * A packing cell: two Delta X S between two belts. A detector (a stand-in for a trained
//!   model, through the Delta X Detector API) tells good parts from rejects on the first
//!   belt; cartons come on the second belt, each seen by a proximity sensor wired to a PLC,
//!   and the robots put the good parts into the cartons' places while both belts run.
//!
//! The camera is a virtual one: it draws the parts in perspective where they really are.
//! Calibration is done as a user does it: marks lie on the table or ride on the belt, the
//! user clicks them on the picture and jogs the robot onto them. A small "world" task plays
//! physics: when a robot's vacuum comes on over a part it holds it, when it goes off the
//! part lies where the tool is. The tests then check where every part ended up and how far
//! from the part each tool was when it took it.
//!
//! Time is tokio's paused clock, which the simulators, the belt and the pictures all use.

use async_trait::async_trait;
use deltax_core::vision::cell::{Patch, Pinhole, View};
use deltax_core::vision::scene::Shape;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

// ───────────────────────────── the app, with simulators ─────────────────────────────

struct KeepSims(Mutex<Vec<(String, Simulator)>>);

#[async_trait]
impl LinkOpener for KeepSims {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        let LinkConfig::Simulated { model } = config else {
            // A PLC: a Modbus server the test runs on this computer.
            return deltax_link::SystemLinks::new().open(config).await;
        };
        let sim = Simulator::spawn(model, SimOptions::default())?;
        let link = sim.connect();
        self.0.lock().unwrap().push((model.clone(), sim));
        Ok(link)
    }
}

impl KeepSims {
    /// The simulator behind the `n`-th device opened.
    fn nth(&self, n: usize) -> Simulator {
        self.0.lock().unwrap()[n].1.clone()
    }
}

async fn engine_with_sims() -> (tempfile::TempDir, Arc<KeepSims>, Arc<Engine>) {
    let dir = tempfile::tempdir().expect("temp dir");
    let sims = Arc::new(KeepSims(Mutex::new(Vec::new())));
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        sims.clone(),
    )
    .await
    .expect("engine starts");
    (dir, sims, engine)
}

fn start(engine: &Engine, name: &str, source: &str, device: Option<&str>) -> String {
    let checked = engine.gscript_validate(source);
    let problems: Vec<_> = checked
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(problems.is_empty(), "{name}: {problems:?}");
    let program = engine
        .create_program(name, Some(source.to_string()), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: device.map(str::to_string),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .unwrap_or_else(|e| panic!("{name} starts: {e:?}"));
    program.id
}

/// Wait until the programs have ended (paused time only moves while everything waits).
async fn ended(engine: &Engine, programs: &[&str], within_s: u64) -> Vec<WorkerInfo> {
    let deadline = Instant::now() + Duration::from_secs(within_s);
    // Only against a hang: the packing cell runs in about a minute here and three times as
    // long on CI's macOS runners.
    let real_deadline = std::time::Instant::now() + Duration::from_secs(480);
    loop {
        let workers = engine.list_workers();
        let done: Vec<WorkerInfo> = programs
            .iter()
            .filter_map(|id| {
                workers
                    .iter()
                    .find(|w| w.program == *id && !w.state.is_active() && w.finished_at.is_some())
                    .cloned()
            })
            .collect();
        if done.len() == programs.len() {
            return done;
        }
        assert!(Instant::now() < deadline, "the programs never ended");
        assert!(
            std::time::Instant::now() < real_deadline,
            "the programs never ended (real time)"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn send(engine: &Engine, device: &str, line: &str) {
    engine
        .send_command_wait(device, line, CommandOrigin::Manual, None)
        .await
        .unwrap_or_else(|e| panic!("{device} `{line}`: {e:?}"));
}

/// Where the app says a robot is (what the Calibration step reads).
fn robot_xy(engine: &Engine, device: &str) -> [f64; 2] {
    let info = engine
        .list_devices()
        .into_iter()
        .find(|d| d.config.id == device)
        .expect("the robot");
    let p = info.state.robot.and_then(|r| r.position).expect("position");
    [p.x, p.y]
}

/// A user's click: a little off, the same way every run.
fn click(pixel: [f64; 2], n: usize) -> [f64; 2] {
    let wobble = |k: usize| (((n * 7 + k * 13) % 11) as f64 - 5.0) / 10.0;
    [pixel[0] + wobble(0), pixel[1] + wobble(1)]
}

// ───────────────────────────── the world ─────────────────────────────

/// One thing to pick.
#[derive(Clone, Debug)]
struct Part {
    kind: usize,
    shape: Shape,
    color: [u8; 3],
    angle: f64,
    /// Where it lay (world X, Y) when the belt had run `travel` mm.
    at: [f64; 2],
    travel: f64,
    on_belt: bool,
    held_by: Option<usize>,
    /// Where it was put down, world X, Y.
    placed: Option<[f64; 2]>,
}

/// A robot standing in the world: its origin and how far its frame is turned.
#[derive(Clone)]
struct Stand {
    sim: Simulator,
    origin: [f64; 2],
    turn: f64,
    /// Whether its vacuum is on, read from its simulator's state.
    vacuum: fn(&serde_json::Value) -> bool,
}

impl Stand {
    fn to_world(&self, p: [f64; 2]) -> [f64; 2] {
        let (c, s) = (self.turn.to_radians().cos(), self.turn.to_radians().sin());
        [
            self.origin[0] + c * p[0] - s * p[1],
            self.origin[1] + s * p[0] + c * p[1],
        ]
    }

    fn to_robot(&self, p: [f64; 2]) -> [f64; 2] {
        let (c, s) = (self.turn.to_radians().cos(), self.turn.to_radians().sin());
        let (dx, dy) = (p[0] - self.origin[0], p[1] - self.origin[1]);
        [c * dx + s * dy, -s * dx + c * dy]
    }

    /// How far the tool is turned (its W axis), degrees.
    fn turn_w(&self) -> f64 {
        self.sim.snapshot()["position"]["w"].as_f64().unwrap_or(0.0)
    }

    /// Tool position: world X, Y and Z.
    fn tool(&self) -> ([f64; 3], bool) {
        let snap = self.sim.snapshot();
        let p = &snap["position"];
        let at = |k: &str| p[k].as_f64().unwrap_or(f64::NAN);
        let [x, y] = self.to_world([at("x"), at("y")]);
        ([x, y, at("z")], (self.vacuum)(&snap))
    }
}

/// A part taken: by which robot, how far the tool was from where it is to be taken (its
/// centre, or the grip point of its kind), and whether the tool was on it.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // printed
struct Grab {
    robot: usize,
    part: usize,
    off_mm: f64,
    on_part: bool,
}

struct World {
    /// Height of the table or belt surface, world mm.
    surface: f64,
    /// Height of the parts.
    part_height: f64,
    /// The belt's direction, world (zero without a belt).
    belt: [f64; 2],
    /// How far the belt has run now, mm (the truth, not what the app thinks).
    travel: Box<dyn Fn() -> f64 + Send + Sync>,
    parts: Mutex<Vec<Part>>,
    grabs: Mutex<Vec<Grab>>,
    /// Vacuum switched on with no part under the tool: (robot, world X, Y).
    misses: Mutex<Vec<(usize, [f64; 2])>>,
    /// Marks lying on the surface, drawn as small dark dots (world X, Y when the belt had run
    /// the given travel).
    marks: Mutex<Vec<([f64; 2], f64)>>,
    /// Flat things lying still under everything else (a chessboard).
    sheet: Mutex<Vec<Patch>>,
    /// Where parts of a kind are to be taken, mm along and across them from their centre;
    /// a kind not listed, at its centre.
    grips: Mutex<Vec<(usize, [f64; 2])>>,
}

impl World {
    fn new(
        surface: f64,
        part_height: f64,
        belt: [f64; 2],
        travel: Box<dyn Fn() -> f64 + Send + Sync>,
    ) -> Arc<Self> {
        Arc::new(Self {
            surface,
            part_height,
            belt,
            travel,
            parts: Mutex::new(Vec::new()),
            grabs: Mutex::new(Vec::new()),
            misses: Mutex::new(Vec::new()),
            marks: Mutex::new(Vec::new()),
            sheet: Mutex::new(Vec::new()),
            grips: Mutex::new(Vec::new()),
        })
    }

    /// Parts of `kind` are to be taken at `at` (mm along and across them from their centre).
    fn grip(&self, kind: usize, at: [f64; 2]) {
        self.grips.lock().unwrap().push((kind, at));
    }

    /// Where `part` is to be taken now, world X, Y.
    fn grip_point(&self, part: &Part, now: f64) -> [f64; 2] {
        let centre = self.position(part, now);
        let grips = self.grips.lock().unwrap();
        let Some(&(_, [a, b])) = grips.iter().find(|(k, _)| *k == part.kind) else {
            return centre;
        };
        let (s, c) = part.angle.to_radians().sin_cos();
        [centre[0] + a * c - b * s, centre[1] + a * s + b * c]
    }

    fn top(&self) -> f64 {
        self.surface + self.part_height
    }

    /// Where something that lay at `at` when the belt had run `then` is now.
    fn carried(&self, at: [f64; 2], then: f64, now: f64) -> [f64; 2] {
        [
            at[0] + self.belt[0] * (now - then),
            at[1] + self.belt[1] * (now - then),
        ]
    }

    fn position(&self, part: &Part, now: f64) -> [f64; 2] {
        match part.placed {
            Some(p) => p,
            None if part.on_belt => self.carried(part.at, part.travel, now),
            None => part.at,
        }
    }

    fn add(
        &self,
        kind: usize,
        shape: Shape,
        color: [u8; 3],
        at: [f64; 2],
        angle: f64,
        on_belt: bool,
    ) {
        let travel = (self.travel)();
        self.parts.lock().unwrap().push(Part {
            kind,
            shape,
            color,
            angle,
            at,
            travel,
            on_belt,
            held_by: None,
            placed: None,
        });
    }

    /// What the camera sees now: the marks, then the parts not in a hand.
    fn patches(&self) -> Vec<Patch> {
        self.patches_at((self.travel)())
    }

    /// What the camera sees when the belt has run `now`: the sheet, the marks, then the parts
    /// not in a hand.
    fn patches_at(&self, now: f64) -> Vec<Patch> {
        let mut patches: Vec<Patch> = self.sheet.lock().unwrap().clone();
        patches.extend(self.marks.lock().unwrap().iter().map(|&(at, then)| Patch {
            shape: Shape::Disc(6.0),
            centre: self.carried(at, then, now),
            z: self.top(),
            angle: 0.0,
            color: [20, 20, 24],
        }));
        for part in self.parts.lock().unwrap().iter() {
            if part.held_by.is_some() {
                continue;
            }
            patches.push(Patch {
                shape: part.shape,
                centre: self.position(part, now),
                z: self.top(),
                angle: part.angle,
                color: part.color,
            });
        }
        patches
    }

    /// Play physics every millisecond until `done`: vacuum on over a part takes it, vacuum
    /// off puts it down where the tool is.
    fn run(
        self: &Arc<Self>,
        stands: Vec<Stand>,
        done: Arc<AtomicBool>,
    ) -> tokio::task::JoinHandle<()> {
        let world = self.clone();
        tokio::spawn(async move {
            let mut was = vec![false; stands.len()];
            // The tool's W when it took what it holds: turning W turns the part with it
            // (counter-clockwise seen from above for a larger W).
            let mut took_at_w = vec![0.0; stands.len()];
            while !done.load(Ordering::Relaxed) {
                for (r, stand) in stands.iter().enumerate() {
                    let (tool, on) = stand.tool();
                    if on && !was[r] {
                        took_at_w[r] = stand.turn_w();
                        world.grab(r, tool);
                    } else if !on && was[r] {
                        world.release(r, [tool[0], tool[1]], stand.turn_w() - took_at_w[r]);
                    }
                    was[r] = on;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    }

    fn grab(&self, robot: usize, tool: [f64; 3]) {
        let now = (self.travel)();
        let mut parts = self.parts.lock().unwrap();
        let reach = (tool[2] - self.top()).abs() < 1.5;
        let nearest = parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.held_by.is_none())
            .map(|(i, p)| {
                let at = self.grip_point(p, now);
                (i, (at[0] - tool[0]).hypot(at[1] - tool[1]))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match nearest {
            Some((i, off)) if reach && off < 6.0 => {
                let part = &parts[i];
                let [cx, cy] = self.position(part, now);
                let (dx, dy) = (tool[0] - cx, tool[1] - cy);
                let (s, c) = part.angle.to_radians().sin_cos();
                let on_part = part
                    .shape
                    .depth(dx * c + dy * s, -dx * s + dy * c)
                    .is_some();
                parts[i].held_by = Some(robot);
                self.grabs.lock().unwrap().push(Grab {
                    robot,
                    part: i,
                    off_mm: off,
                    on_part,
                });
            }
            _ => self
                .misses
                .lock()
                .unwrap()
                .push((robot, [tool[0], tool[1]])),
        }
    }

    /// Put down what `robot` holds at `at`, turned `turned` degrees since it was taken.
    fn release(&self, robot: usize, at: [f64; 2], turned: f64) {
        let mut parts = self.parts.lock().unwrap();
        for part in parts.iter_mut().filter(|p| p.held_by == Some(robot)) {
            part.held_by = None;
            part.placed = Some(at);
            part.on_belt = false;
            part.angle += turned;
        }
    }

    fn grabs(&self) -> Vec<Grab> {
        self.grabs.lock().unwrap().clone()
    }
}

/// The camera of a cell, added to the app's Vision.
fn add_camera(
    engine: &Engine,
    id: &str,
    name: &str,
    world: &Arc<World>,
    camera: Pinhole,
    background: impl Fn([f64; 2]) -> [u8; 3],
) -> Arc<View> {
    let view = Arc::new(View::new(camera, world.surface, background));
    let (seen, world) = (view.clone(), world.clone());
    engine.add_virtual_camera(id, name, Arc::new(move |_| seen.render(&world.patches())));
    view
}

const RED: [u8; 3] = [208, 52, 44];
const GREEN: [u8; 3] = [52, 168, 84];
const BLUE: [u8; 3] = [44, 96, 206];
const TABLE: [u8; 3] = [58, 60, 64];

/// Teach the job one part per kind, as a user does: a box drawn around one of them on the
/// picture. `kinds`: name, a world position where one lies now, and its size (mm).
async fn teach(
    engine: &Engine,
    job: &mut VisionJob,
    view: &View,
    top: f64,
    kinds: &[(&str, [f64; 2], f64)],
) {
    for (name, at, size) in kinds {
        engine
            .vision_frame(&job.id, FrameOptions::default())
            .await
            .expect("a picture");
        let centre = view.camera.project([at[0], at[1], top]).expect("in view");
        let side = view
            .camera
            .project([at[0] + 10.0, at[1], top])
            .expect("in view");
        let px_per_mm = (side[0] - centre[0]).hypot(side[1] - centre[1]) / 10.0;
        let reach = size / 2.0 * px_per_mm + 8.0;
        let sample = TeachBox {
            x: centre[0] - reach,
            y: centre[1] - reach,
            width: 2.0 * reach,
            height: 2.0 * reach,
            ..Default::default()
        };
        let proposal = engine.vision_teach(&job.id, sample).await.expect("taught");
        let mut part = proposal.part;
        part.name = name.to_string();
        job.parts.push(part);
        *job = engine
            .vision_save_job(job.clone(), CommandOrigin::Manual)
            .expect("job saved");
    }
}

// ───────────────────────────── 1. sorting by colour ─────────────────────────────

/// A Delta X 2 sorts parts of three colours lying on its table into one place per colour.
/// The camera hangs in front of the robot and looks at the table at a slant.
#[tokio::test(start_paused = true)]
async fn a_delta_x_2_sorts_parts_by_colour() {
    let (_dir, sims, engine) = engine_with_sims().await;
    let robot = engine
        .start_demo(Some("delta-x-2".into()), CommandOrigin::Manual)
        .await
        .expect("robot connects");
    let robot_id = robot.config.id.clone();
    send(&engine, &robot_id, "G28").await;

    // The table is at Z −360; the parts are 3 mm thick discs and bars.
    let world = World::new(-360.0, 3.0, [0.0, 0.0], Box::new(|| 0.0));
    let parts: [(usize, [f64; 2], f64); 9] = [
        (0, [-60.0, 45.0], 0.0),
        (0, [25.0, 70.0], 0.0),
        (0, [70.0, -15.0], 0.0),
        (1, [-25.0, -25.0], 0.0),
        (1, [45.0, 25.0], 0.0),
        (1, [-75.0, -45.0], 0.0),
        (2, [5.0, 15.0], 30.0),
        (2, [-20.0, 70.0], -50.0),
        (2, [30.0, -55.0], 80.0),
    ];
    let kinds = [
        ("Red", Shape::Disc(20.0), RED),
        ("Green", Shape::Disc(14.0), GREEN),
        ("Blue", Shape::Bar(30.0, 12.0), BLUE),
    ];
    for (kind, at, angle) in parts {
        world.add(kind, kinds[kind].1, kinds[kind].2, at, angle, false);
    }
    // In front of the robot, 520 mm above the table, looking at it at a slant.
    let camera = Pinhole::looking_at(
        [800, 600],
        Pinhole::focal_for([800, 600], 300.0, 584.0),
        [-80.0, -260.0, 160.0],
        [0.0, 0.0, world.top()],
        [0.0, 1.0, 0.0],
    );
    println!("camera tilt {:.1}°", camera.tilt());
    let view = add_camera(
        &engine,
        "cell:sort",
        "Sorting camera",
        &world,
        camera,
        |_| TABLE,
    );

    // Vision: the job on this camera.
    let mut job = engine
        .vision_save_job(
            VisionJob {
                name: "Sort".into(),
                camera: Some("cell:sort".into()),
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("job made");

    // Parts (the step before Calibration in the panel): one box per colour.
    teach(
        &engine,
        &mut job,
        &view,
        world.top(),
        &[
            ("Red", [-60.0, 45.0], 20.0),
            ("Green", [-25.0, -25.0], 14.0),
            ("Blue", [5.0, 15.0], 32.0),
        ],
    )
    .await;
    // Calibration: six marks on a sheet as thick as the parts; the robot is jogged onto
    // each, the user clicks each on the picture. The last one only checks.
    let marks = [
        [-90.0, -70.0],
        [90.0, -70.0],
        [90.0, 80.0],
        [-90.0, 80.0],
        [0.0, 5.0],
        [50.0, -30.0],
    ];
    let mut points = Vec::new();
    for (n, mark) in marks.iter().enumerate() {
        send(
            &engine,
            &robot_id,
            &format!("G01 X{} Y{} Z{} F200", mark[0], mark[1], world.top()),
        )
        .await;
        let pixel = view
            .camera
            .project([mark[0], mark[1], world.top()])
            .unwrap();
        points.push(CalibrationPoint {
            image: click(pixel, n),
            robot: robot_xy(&engine, &robot_id),
            check: n == marks.len() - 1,
            ..Default::default()
        });
    }
    send(&engine, &robot_id, "G01 Z-320").await;
    let calibration = engine
        .vision_set_calibration(
            "cell:sort",
            Calibration {
                points,
                robot: Some(robot_id.clone()),
                image_size: Some([800, 600]),
                ..Calibration::default()
            },
            CommandOrigin::Manual,
        )
        .expect("calibrated");
    let fit = calibration.fit.expect("a fit");
    println!(
        "calibration {:?}: rms {:.3} mm, check {:?} mm",
        fit.kind, fit.rms_mm, fit.check_max_mm
    );
    assert_eq!(fit.kind, FitKind::Homography);
    assert!(fit.check_max_mm.unwrap() < 0.5, "{fit:?}");

    let ids: Vec<u32> = job.parts.iter().map(|p| p.id).collect();

    // One place per colour, outside the area the job looks at: the user draws that area
    // around the table's middle.
    let bins = [[-140.0, 40.0], [-140.0, -40.0], [-110.0, -95.0]];
    let corners = [[-95.0, -80.0], [95.0, -80.0], [95.0, 95.0], [-95.0, 95.0]]
        .map(|[x, y]| view.camera.project([x, y, world.top()]).unwrap());
    let (u0, u1) = (
        corners.iter().map(|c| c[0]).fold(f64::MAX, f64::min),
        corners.iter().map(|c| c[0]).fold(f64::MIN, f64::max),
    );
    let (v0, v1) = (
        corners.iter().map(|c| c[1]).fold(f64::MAX, f64::min),
        corners.iter().map(|c| c[1]).fold(f64::MIN, f64::max),
    );
    job.region = Some(VisionRegion {
        x: u0.max(0.0),
        y: v0.max(0.0),
        width: u1.min(800.0) - u0.max(0.0),
        height: v1.min(600.0) - v0.max(0.0),
    });
    job = engine
        .vision_save_job(job, CommandOrigin::Manual)
        .expect("region saved");
    let region = job.region.unwrap();
    for bin in bins {
        let [u, v] = view.camera.project([bin[0], bin[1], world.top()]).unwrap();
        let inside = |p: f64, from: f64, size: f64| p > from - 20.0 && p < from + size + 20.0;
        assert!(
            !(inside(u, region.x, region.width) && inside(v, region.y, region.height)),
            "a bin is in the area looked at ({u:.0}, {v:.0})"
        );
    }
    let found = engine.vision_detect(&job.id).await.expect("a detection");
    assert_eq!(found.parts.len(), 9, "{:?}", found.parts);
    let mut placing = String::new();
    for (k, id) in ids.iter().enumerate() {
        placing.push_str(&format!(
            "        IF #VisionItems.P.Type == {id}\n            G01 X{} Y{} Z[#SafeZ]\n        ENDIF\n",
            bins[k][0], bins[k][1]
        ));
    }
    let program = format!(
        r#"; sort the parts by colour
#SafeZ = -320
#PickZ = {pick}
G01 Z[#SafeZ] F400
#More = 1
#Sorted = 0
WHILE #More == 1
    detect("Sort", "Parts")
    IF #VisionLists.Parts.Count == 0
        #More = 0
    ELSE
        readDetection("Parts", 0, "P")
        G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y] Z[#SafeZ]
        G01 Z[#PickZ]
        M03
        G04 P100
        G01 Z[#SafeZ]
{placing}        M05
        G04 P50
        #Sorted = #Sorted + 1
    ENDIF
ENDWHILE
"#,
        pick = world.top() - 0.5,
    );
    let done = Arc::new(AtomicBool::new(false));
    let physics = world.run(
        vec![Stand {
            sim: sims.nth(0),
            origin: [0.0, 0.0],
            turn: 0.0,
            vacuum: |s| s["outputs"]["tool"].as_bool().unwrap_or(false),
        }],
        done.clone(),
    );
    let id = start(&engine, "Sort", &program, Some(&robot_id));
    let worker = ended(&engine, &[&id], 120).await.remove(0);
    done.store(true, Ordering::Relaxed);
    physics.await.unwrap();
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);

    let grabs = world.grabs();
    println!("grabs {grabs:.3?}");
    assert!(
        world.misses.lock().unwrap().is_empty(),
        "{:?}",
        world.misses.lock().unwrap()
    );
    assert_eq!(grabs.len(), 9);
    let worst = grabs.iter().map(|g| g.off_mm).fold(0.0, f64::max);
    println!("worst pick {worst:.3} mm");
    assert!(worst < 1.0, "a part was taken {worst:.2} mm off its centre");
    // Every part lies in the place of its colour.
    for part in world.parts.lock().unwrap().iter() {
        let at = part.placed.expect("every part was moved");
        let bin = bins[part.kind];
        assert!((at[0] - bin[0]).hypot(at[1] - bin[1]) < 0.5, "{part:?}");
    }
    engine.shutdown().await;
}

// ───────────────────────────── 2. a belt that runs or stops ─────────────────────────────

const BELT: [u8; 3] = [72, 76, 74];

/// Wait (paused time) until `done` says so, checking every 10 ms.
async fn until(what: &str, within_s: f64, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs_f64(within_s);
    while !done() {
        assert!(Instant::now() < deadline, "{what} never happened");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A Delta X 2 picks parts off a belt that can only run (towards the robot) or stop. The
/// belt is a plain X Conveyor run at a speed, with no encoder: the app follows it from the
/// speeds it gives. A tilted camera hangs beside the belt 480 mm upstream, where the robot
/// cannot reach; the robot stands at a slant to the belt. The belt carries 2 % less than
/// the conveyor is told (a worn roller): the calibration measures that.
#[tokio::test(start_paused = true)]
async fn a_delta_x_2_picks_from_a_belt_that_runs_and_stops() {
    let (_dir, sims, engine) = engine_with_sims().await;
    let robot = engine
        .start_demo(Some("delta-x-2".into()), CommandOrigin::Manual)
        .await
        .expect("robot connects");
    let conveyor = engine
        .start_demo(Some("x-conveyor".into()), CommandOrigin::Manual)
        .await
        .expect("conveyor connects");
    let (robot_id, conveyor_id) = (robot.config.id.clone(), conveyor.config.id.clone());
    send(&engine, &robot_id, "G28").await;
    for line in ["M310 2", "M315 A500", "M311 0"] {
        send(&engine, &conveyor_id, line).await;
    }

    // The world: the belt runs along world +X, its middle at world Y 20, 120 mm wide, its
    // top at Z −360; the parts are 3 mm thick. The robot stands at the world origin, turned
    // 25° to the belt.
    let belt_sim = sims.nth(1);
    let real = 0.98;
    let world = World::new(
        -360.0,
        3.0,
        [1.0, 0.0],
        Box::new(move || {
            real * belt_sim.snapshot()["belt"]["travel"]
                .as_f64()
                .unwrap_or(0.0)
        }),
    );
    let stand = Stand {
        sim: sims.nth(0),
        origin: [0.0, 0.0],
        turn: 25.0,
        vacuum: |s| s["outputs"]["tool"].as_bool().unwrap_or(false),
    };
    // Beside the belt, 480 mm upstream, looking across it at a slant.
    let watched = [-480.0, 20.0];
    let camera = Pinhole::looking_at(
        [800, 600],
        Pinhole::focal_for([800, 600], 260.0, 385.0),
        [watched[0], -200.0, -40.0],
        [watched[0], watched[1], world.top()],
        [0.0, 1.0, 0.0],
    );
    println!("camera tilt {:.1}°", camera.tilt());
    let on_belt = |p: [f64; 2]| (p[1] - 20.0).abs() <= 60.0;
    let view = add_camera(
        &engine,
        "cell:belt",
        "Belt camera",
        &world,
        camera,
        move |p| {
            if on_belt(p) {
                BELT
            } else {
                TABLE
            }
        },
    );

    // Vision: the job on this camera, on a belt run by the conveyor. The direction typed in
    // is only a guess (the belt is at a slant): the calibration measures it.
    let mut job = engine
        .vision_save_job(
            VisionJob {
                name: "Belt".into(),
                camera: Some("cell:belt".into()),
                belt: Some(Belt {
                    velocity: [60.0, 0.0],
                    encoder: None,
                    encoder_scale: 1.0,
                    conveyor: Some(conveyor_id.clone()),
                    picture_delay_ms: 0.0,
                    pictures: Default::default(),
                    width: None,
                    sensor: None,
                }),
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("job made");

    // Parts: one of each kind laid under the camera while the belt stands, taught, taken off.
    let kinds = [
        ("Red", Shape::Disc(20.0), RED),
        ("Blue", Shape::Bar(30.0, 12.0), BLUE),
    ];
    let samples = [[watched[0] - 50.0, 10.0], [watched[0] + 40.0, 35.0]];
    for (k, at) in samples.iter().enumerate() {
        world.add(k, kinds[k].1, kinds[k].2, *at, 20.0, true);
    }
    teach(
        &engine,
        &mut job,
        &view,
        world.top(),
        &[("Red", samples[0], 20.0), ("Blue", samples[1], 32.0)],
    )
    .await;
    world.parts.lock().unwrap().clear();

    // Calibration with marks that ride the belt: five marks (as thick as the parts) under the
    // camera, clicked on a picture…
    let offsets = [
        [-90.0, -30.0],
        [80.0, -35.0],
        [85.0, 45.0],
        [-80.0, 50.0],
        [10.0, 5.0],
    ];
    let travel0 = (world.travel)();
    for o in offsets {
        world
            .marks
            .lock()
            .unwrap()
            .push(([watched[0] + o[0], watched[1] + o[1]], travel0));
    }
    let picture = engine
        .vision_frame(&job.id, FrameOptions::default())
        .await
        .expect("a picture");
    let belt_image = picture.belt.expect("the picture knows where the belt was");
    let mut points: Vec<CalibrationPoint> = offsets
        .iter()
        .enumerate()
        .map(|(n, o)| {
            let pixel = view
                .camera
                .project([watched[0] + o[0], watched[1] + o[1], world.top()])
                .unwrap();
            CalibrationPoint {
                image: click(pixel, n),
                belt_image: Some(belt_image),
                check: n == offsets.len() - 1,
                ..Default::default()
            }
        })
        .collect();
    // …then carried to the robot (run, stop), and the robot jogged onto each.
    let run_belt = |mm: f64| {
        let (engine, conveyor_id, world) = (engine.clone(), conveyor_id.clone(), world.clone());
        async move {
            let from = (world.travel)();
            send(&engine, &conveyor_id, "M311 60").await;
            until("the belt ran", 30.0, || (world.travel)() - from >= mm).await;
            send(&engine, &conveyor_id, "M311 0").await;
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    };
    let mark_now = |n: usize| {
        let marks = world.marks.lock().unwrap();
        let (at, then) = marks[n];
        world.carried(at, then, (world.travel)())
    };
    let touch = |n: usize| {
        let (engine, robot_id, stand, top) =
            (engine.clone(), robot_id.clone(), stand.clone(), world.top());
        let target = stand.to_robot(mark_now(n));
        async move {
            send(
                &engine,
                &robot_id,
                &format!("G01 X{:.3} Y{:.3} Z-320 F300", target[0], target[1]),
            )
            .await;
            send(&engine, &robot_id, &format!("G01 Z{top}")).await;
            let at = robot_xy(&engine, &robot_id);
            send(&engine, &robot_id, "G01 Z-320").await;
            at
        }
    };
    run_belt(470.0).await;
    for (n, point) in points.iter_mut().enumerate() {
        point.robot = touch(n).await;
        point.belt_robot = Some(
            engine
                .vision_belt_position(&job.id)
                .await
                .expect("job")
                .expect("the belt position is known"),
        );
    }
    // The first mark, touched again further along.
    run_belt(80.0).await;
    let again = TouchAgain {
        point: 0,
        robot: touch(0).await,
        belt: engine.vision_belt_position(&job.id).await.unwrap().unwrap(),
    };
    world.marks.lock().unwrap().clear();
    let calibration = engine
        .vision_set_calibration(
            "cell:belt",
            Calibration {
                points,
                robot: Some(robot_id.clone()),
                image_size: Some([800, 600]),
                again: Some(again),
                ..Calibration::default()
            },
            CommandOrigin::Manual,
        )
        .expect("calibrated");
    let fit = calibration.fit.expect("a fit");
    let way = fit.belt.expect("the belt's way");
    println!(
        "calibration {:?}: rms {:.3} mm, check {:?} mm, belt {way:.4?}",
        fit.kind, fit.rms_mm, fit.check_max_mm
    );
    assert_eq!(fit.kind, FitKind::Homography);
    assert!(fit.check_max_mm.unwrap() < 1.0, "{fit:?}");
    // World +X seen from the robot turned 25°, 0.98 mm per mm the conveyor is told.
    let truth = [
        real * (-25f64).to_radians().cos(),
        real * (-25f64).to_radians().sin(),
    ];
    assert!(
        (way[0] - truth[0]).hypot(way[1] - truth[1]) < 0.005,
        "{way:?} vs {truth:?}"
    );

    // The programs: one takes the pictures, the robot takes what comes into its area and
    // puts it beside the belt, one place per kind.
    let ids: Vec<u32> = job.parts.iter().map(|p| p.id).collect();
    let bins = [[-60.0, -110.0], [40.0, -110.0]].map(|w| stand.to_robot(w));
    let look = "LABEL LOOK\ncaptureAndDetect(\"Belt\")\ndelay(100)\nJUMP LOOK\n";
    let count = 10;
    let program = format!(
        r#"; pick the parts coming on the belt
#SafeZ = -320
#PickZ = {pick}
G01 Z[#SafeZ] F600
#Picked = 0
WHILE #Picked < {count}
    claimObject("Belt", #P, "robot", -105, 25, -15, 95)
    IF #P.Found == 1
        SYNC #P.Belt AT #P.Time
        G01 X[#P.X] Y[#P.Y] Z[#SafeZ]
        G01 Z[#PickZ]
        M03
        G04 P80
        G01 Z[#SafeZ]
        SYNC OFF
        completeObject("Belt", #P.UID, "robot")
        IF #P.Type == {red}
            G01 X{b0x:.3} Y{b0y:.3}
        ELSE
            G01 X{b1x:.3} Y{b1y:.3}
        ENDIF
        M05
        G04 P50
        #Picked = #Picked + 1
    ELSE
        delay(20)
    ENDIF
ENDWHILE
"#,
        pick = world.top() - 0.5,
        red = ids[0],
        b0x = bins[0][0],
        b0y = bins[0][1],
        b1x = bins[1][0],
        b1y = bins[1][1],
    );

    let done = Arc::new(AtomicBool::new(false));
    let physics = world.run(vec![stand.clone()], done.clone());
    // The line: parts put on the belt upstream of the camera every 2 s; a program runs the
    // belt at 60 mm/s and stops it for 2.5 s once while parts ride on it (with a program
    // running, the app takes no commands by hand).
    let belt_program = format!(
        "{c} M311 60\ndelay(10700)\n{c} M311 0\ndelay(2500)\n{c} M311 60\n",
        c = conveyor_id
    );
    let line = {
        let world = world.clone();
        tokio::spawn(async move {
            for n in 0..count {
                let kind = [0, 1, 1, 0, 1, 0, 0, 1, 0, 1][n];
                let across = [-15.0, 30.0, 5.0, 45.0, -5.0, 20.0, 40.0, -10.0, 25.0, 0.0][n];
                world.add(
                    kind,
                    kinds[kind].1,
                    kinds[kind].2,
                    [-660.0, 20.0 + across],
                    37.0 * n as f64,
                    true,
                );
                let wait = if n == 5 { 4500 } else { 2000 };
                tokio::time::sleep(Duration::from_millis(wait)).await;
            }
        })
    };
    let belt_program = start(&engine, "Belt", &belt_program, None);
    let look = start(&engine, "Look", look, None);
    let id = start(&engine, "Pick", &program, Some(&robot_id));
    let worker = ended(&engine, &[&id], 120).await.remove(0);
    engine.stop_program(&look).await.expect("the pictures stop");
    ended(&engine, &[&belt_program], 5).await;
    line.await.unwrap();
    done.store(true, Ordering::Relaxed);
    physics.await.unwrap();
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);

    let grabs = world.grabs();
    println!("grabs {grabs:.3?}");
    assert!(
        world.misses.lock().unwrap().is_empty(),
        "{:?}",
        world.misses.lock().unwrap()
    );
    assert_eq!(grabs.len(), count);
    let worst = grabs.iter().map(|g| g.off_mm).fold(0.0, f64::max);
    println!("worst pick {worst:.3} mm");
    assert!(worst < 2.0, "a part was taken {worst:.2} mm off its centre");
    let world_bins = [[-60.0, -110.0], [40.0, -110.0]];
    for part in world.parts.lock().unwrap().iter() {
        let at = part.placed.expect("every part was picked");
        let bin = world_bins[part.kind];
        assert!((at[0] - bin[0]).hypot(at[1] - bin[1]) < 0.5, "{part:?}");
    }
    engine.shutdown().await;
}

/// A belt that runs steadily at a speed the user knows (switched by hand, no encoder, no
/// conveyor the app runs), a camera over it upstream of a Delta X 2 that cannot see the
/// robot's area, a camera that hands over its pictures 80 ms late. Set up as a user does it:
/// a 4 × 4 chessboard (20 mm squares) under the camera, then a straight tool laid along the
/// belt with 4 marks 50, 100 and 50 mm apart: P1 and P2 clicked on the picture, P3 and P4
/// touched with the robot, three times across the belt and once more to check. Then the
/// belt is switched on and the robot picks every part as it rides past.
#[tokio::test(start_paused = true)]
async fn a_delta_x_2_picks_from_a_steady_belt_calibrated_with_a_tool() {
    const SPEED: f64 = 60.0;
    const LAG_S: f64 = 0.08;
    let (_dir, sims, engine) = engine_with_sims().await;
    let robot = engine
        .start_demo(Some("delta-x-2".into()), CommandOrigin::Manual)
        .await
        .expect("robot connects");
    let robot_id = robot.config.id.clone();
    send(&engine, &robot_id, "G28").await;

    // The belt runs along world +X from the moment it is switched on; its middle at world
    // Y 20, its top at Z −360, parts 3 mm thick. The robot stands at the world origin,
    // turned 25° to the belt.
    let switched_on: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
    let run_since = switched_on.clone();
    let belt_run = move || {
        run_since
            .lock()
            .unwrap()
            .map_or(0.0, |t| SPEED * t.elapsed().as_secs_f64())
    };
    let world = World::new(-360.0, 3.0, [1.0, 0.0], Box::new(belt_run.clone()));
    let stand = Stand {
        sim: sims.nth(0),
        origin: [0.0, 0.0],
        turn: 25.0,
        vacuum: |s| s["outputs"]["tool"].as_bool().unwrap_or(false),
    };
    // Over the belt 185 mm upstream of the robot, tilted a little; it sees about 170 mm
    // along the belt, not the robot's area.
    let watched = [-185.0, 20.0];
    let camera = Pinhole::looking_at(
        [640, 480],
        Pinhole::focal_for([640, 480], 170.0, 360.0),
        [watched[0] + 15.0, watched[1] - 60.0, world.top() + 350.0],
        [watched[0], watched[1], world.top()],
        [1.0, 0.0, 0.0],
    );
    let on_belt = |p: [f64; 2]| (p[1] - 20.0).abs() <= 60.0;
    let view = Arc::new(View::new(camera, world.surface, move |p| {
        if on_belt(p) {
            BELT
        } else {
            TABLE
        }
    }));
    {
        // Each picture shows the belt as it was 80 ms before the app gets it.
        let (seen, world, switched_on) = (view.clone(), world.clone(), switched_on.clone());
        engine.add_virtual_camera(
            "cell:tool",
            "Belt camera",
            Arc::new(move |_| {
                let lagged = switched_on.lock().unwrap().map_or(0.0, |t| {
                    SPEED * (t.elapsed().as_secs_f64() - LAG_S).max(0.0)
                });
                seen.render(&world.patches_at(lagged))
            }),
        );
    }

    // The job: the speed is known, its direction is only a guess (the calibration finds it),
    // and the camera's delay is typed in.
    let mut job = engine
        .vision_save_job(
            VisionJob {
                name: "Belt".into(),
                camera: Some("cell:tool".into()),
                belt: Some(Belt {
                    velocity: [SPEED, 0.0],
                    encoder: None,
                    encoder_scale: 1.0,
                    conveyor: None,
                    picture_delay_ms: LAG_S * 1000.0,
                    pictures: Default::default(),
                    width: None,
                    sensor: None,
                }),
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("job made");
    let kinds = [
        ("Red", Shape::Disc(20.0), RED),
        ("Blue", Shape::Bar(30.0, 12.0), BLUE),
    ];
    let samples = [[watched[0] - 40.0, 5.0], [watched[0] + 40.0, 35.0]];
    for (k, at) in samples.iter().enumerate() {
        world.add(k, kinds[k].1, kinds[k].2, *at, 20.0, true);
    }
    teach(
        &engine,
        &mut job,
        &view,
        world.top(),
        &[("Red", samples[0], 20.0), ("Blue", samples[1], 32.0)],
    )
    .await;
    world.parts.lock().unwrap().clear();

    // 1. The chessboard on the belt under the camera: 4 × 4 squares of 20 mm (3 × 3 inner
    //    corners) on white, turned a little.
    let board_turn = 8f64;
    let (c, s) = (board_turn.to_radians().cos(), board_turn.to_radians().sin());
    let mut sheet = vec![Patch {
        shape: Shape::Bar(110.0, 110.0),
        centre: watched,
        z: world.surface,
        angle: board_turn,
        color: [236, 236, 232],
    }];
    for i in 0..4 {
        for j in 0..4 {
            if (i + j) % 2 == 1 {
                continue;
            }
            let (bx, by) = (-30.0 + 20.0 * i as f64, -30.0 + 20.0 * j as f64);
            sheet.push(Patch {
                shape: Shape::Bar(20.0, 20.0),
                centre: [watched[0] + c * bx - s * by, watched[1] + s * bx + c * by],
                z: world.surface,
                angle: board_turn,
                color: [22, 22, 26],
            });
        }
    }
    *world.sheet.lock().unwrap() = sheet;
    engine
        .vision_frame(&job.id, FrameOptions::default())
        .await
        .expect("a picture");
    let board = engine
        .vision_find_board(
            "cell:tool",
            BoardSpec {
                cols: 3,
                rows: 3,
                square_mm: 20.0,
            },
        )
        .await
        .expect("the board is found");
    println!(
        "board: rms {:.3} mm, {:.3} mm/px",
        board.rms_mm, board.mm_per_px
    );
    // The same board without its corner count: the app counts the corners in the picture
    // (the belt and its edges are in it too) and comes to the same board.
    let counted = engine
        .vision_find_board(
            "cell:tool",
            BoardSpec {
                cols: 0,
                rows: 0,
                square_mm: 20.0,
            },
        )
        .await
        .expect("the board is counted");
    assert_eq!(counted.spec, board.spec);
    assert!((counted.rms_mm - board.rms_mm).abs() < 0.05);
    assert!((counted.mm_per_px - board.mm_per_px).abs() < 0.001);
    world.sheet.lock().unwrap().clear();

    // 2. The tool along the belt (3 mm thick, as the parts): P1 and P2 under the camera,
    //    P3 and P4 where the robot reaches. Clicked P1, P2 on a picture; the robot jogged
    //    onto P3 and P4 (to within a few tenths).
    let gaps = [50.0, 100.0, 50.0];
    let mut placements = Vec::new();
    for (n, across) in [-25.0, 0.0, 25.0, 10.0].into_iter().enumerate() {
        let y = watched[1] + across;
        let marks = [-210.0, -160.0, -60.0, -10.0].map(|x| [x, y]);
        {
            let mut drawn = world.marks.lock().unwrap();
            drawn.clear();
            drawn.push((marks[0], 0.0));
            drawn.push((marks[1], 0.0));
        }
        engine
            .vision_frame(&job.id, FrameOptions::default())
            .await
            .expect("a picture");
        let image: Vec<[f64; 2]> = (0..2)
            .map(|k| {
                let pixel = view
                    .camera
                    .project([marks[k][0], marks[k][1], world.top()])
                    .expect("in view");
                click(pixel, 2 * n + k)
            })
            .collect();
        let mut touched = Vec::new();
        for (k, off) in [[0.15, -0.1], [-0.1, 0.2]].into_iter().enumerate() {
            let target = stand.to_robot(marks[2 + k]);
            send(
                &engine,
                &robot_id,
                &format!(
                    "G01 X{:.1} Y{:.1} Z-320 F300",
                    target[0] + off[0],
                    target[1] + off[1]
                ),
            )
            .await;
            send(&engine, &robot_id, &format!("G01 Z{}", world.top())).await;
            touched.push(robot_xy(&engine, &robot_id));
            send(&engine, &robot_id, "G01 Z-320").await;
        }
        placements.push(ToolPlacement {
            image,
            robot: touched,
            check: n == 3,
        });
    }
    world.marks.lock().unwrap().clear();
    let calibration = engine
        .vision_set_calibration(
            "cell:tool",
            Calibration {
                robot: Some(robot_id.clone()),
                image_size: Some([640, 480]),
                board: Some(board),
                tool: Some(ToolCalibration {
                    gaps_mm: gaps,
                    placements,
                }),
                ..Calibration::default()
            },
            CommandOrigin::Manual,
        )
        .expect("calibrated");
    let fit = calibration.fit.expect("a fit");
    let tool = fit.tool.clone().expect("the tool's measures");
    let way = fit.belt.expect("the belt's direction");
    println!(
        "calibration {:?}: rms {:.3} mm, check {:?} mm, board scale {:?}, belt {way:.4?}, placements {:.3?}",
        fit.kind, fit.rms_mm, fit.check_max_mm, fit.board_scale, tool.placements
    );
    assert_eq!(fit.kind, FitKind::Board);
    assert!(fit.check_max_mm.unwrap() < 1.0, "{fit:?}");
    // World +X seen from the robot turned 25°.
    let truth = [(-25f64).to_radians().cos(), (-25f64).to_radians().sin()];
    let off_deg = (truth[0] * way[1] - truth[1] * way[0]).asin().to_degrees();
    assert!(off_deg.abs() < 0.3, "belt direction off by {off_deg:.3}°");
    for p in &tool.placements {
        assert!((p.touched_mm.unwrap() - 50.0).abs() < 0.5, "{p:?}");
        assert!((p.seen_mm.unwrap() - 50.0).abs() < 1.0, "{p:?}");
    }

    // 3. The line runs: parts put on the belt upstream of the camera; one program takes
    //    pictures, the robot takes what comes into its area and puts it beside the belt.
    let ids: Vec<u32> = job.parts.iter().map(|p| p.id).collect();
    let bins = [[-60.0, -110.0], [40.0, -110.0]].map(|w| stand.to_robot(w));
    // Its area: the belt from world X −110 to 20, in robot coordinates.
    let area: Vec<[f64; 2]> = [[-110.0, -40.0], [20.0, -40.0], [20.0, 80.0], [-110.0, 80.0]]
        .iter()
        .map(|w| stand.to_robot(*w))
        .collect();
    let (min_x, max_x) = area
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
    let (min_y, max_y) = area
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let look = "LABEL LOOK\ncaptureAndDetect(\"Belt\")\ndelay(100)\nJUMP LOOK\n";
    let count = 8;
    let program = format!(
        r#"; pick the parts coming on the belt
#SafeZ = -320
#PickZ = {pick}
G01 Z[#SafeZ] F600
#Picked = 0
WHILE #Picked < {count}
    claimObject("Belt", #P, "robot", {min_x:.1}, {max_x:.1}, {min_y:.1}, {max_y:.1})
    IF #P.Found == 1
        SYNC #P.Belt AT #P.Time
        G01 X[#P.X] Y[#P.Y] Z[#SafeZ]
        G01 Z[#PickZ]
        M03
        G04 P80
        G01 Z[#SafeZ]
        SYNC OFF
        completeObject("Belt", #P.UID, "robot")
        IF #P.Type == {red}
            G01 X{b0x:.3} Y{b0y:.3}
        ELSE
            G01 X{b1x:.3} Y{b1y:.3}
        ENDIF
        M05
        G04 P50
        #Picked = #Picked + 1
    ELSE
        delay(20)
    ENDIF
ENDWHILE
"#,
        pick = world.top() - 0.5,
        red = ids[0],
        b0x = bins[0][0],
        b0y = bins[0][1],
        b1x = bins[1][0],
        b1y = bins[1][1],
    );

    *switched_on.lock().unwrap() = Some(Instant::now());
    let done = Arc::new(AtomicBool::new(false));
    let physics = world.run(vec![stand.clone()], done.clone());
    let line = {
        let world = world.clone();
        tokio::spawn(async move {
            for n in 0..count {
                let kind = [0, 1, 1, 0, 1, 0, 0, 1][n];
                let across = [-15.0, 30.0, 5.0, 40.0, -5.0, 20.0, -30.0, 0.0][n];
                world.add(
                    kind,
                    kinds[kind].1,
                    kinds[kind].2,
                    [-340.0, 20.0 + across],
                    37.0 * n as f64,
                    true,
                );
                tokio::time::sleep(Duration::from_millis(2000)).await;
            }
        })
    };
    let look = start(&engine, "Look", look, None);
    let id = start(&engine, "Pick", &program, Some(&robot_id));
    let worker = ended(&engine, &[&id], 120).await.remove(0);
    engine.stop_program(&look).await.expect("the pictures stop");
    line.await.unwrap();
    done.store(true, Ordering::Relaxed);
    physics.await.unwrap();
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);

    let grabs = world.grabs();
    println!("grabs {grabs:.3?}");
    assert!(
        world.misses.lock().unwrap().is_empty(),
        "{:?}",
        world.misses.lock().unwrap()
    );
    assert_eq!(grabs.len(), count);
    let worst = grabs.iter().map(|g| g.off_mm).fold(0.0, f64::max);
    println!("worst pick {worst:.3} mm");
    assert!(worst < 2.0, "a part was taken {worst:.2} mm off its centre");
    let world_bins = [[-60.0, -110.0], [40.0, -110.0]];
    for part in world.parts.lock().unwrap().iter() {
        let at = part.placed.expect("every part was picked");
        let bin = world_bins[part.kind];
        assert!((at[0] - bin[0]).hypot(at[1] - bin[1]) < 0.5, "{part:?}");
    }
    engine.shutdown().await;
}

/// The user's cell, as far as it is known: a Delta X 2 beside a belt that runs along its +Y
/// at 100 mm/s (no encoder), the belt's middle at robot X 94, a camera upstream around robot
/// Y −200, calibrated with a chessboard and the tool. White, red and beige squares of 25 mm;
/// white is taught by brightness, so it also sees the other two. The two programs given to
/// the user run as they are, with only their settings filled in: one takes pictures, one
/// claims the parts coming into reach and sorts them.
#[tokio::test(start_paused = true)]
async fn the_belt_sort_programs_sort_three_squares_coming_at_100_mm_s() {
    const SPEED: f64 = 100.0;
    let (_dir, sims, engine) = engine_with_sims().await;
    let robot = engine
        .start_demo(Some("delta-x-2".into()), CommandOrigin::Manual)
        .await
        .expect("robot connects");
    let robot_id = robot.config.id.clone();
    send(&engine, &robot_id, "G28").await;

    // The belt runs along world +X, its middle at world Y 20, its top at Z −293, parts 3 mm
    // thick: the program travels at −275.5, near the user's −275. Higher, at −270, a Delta X 2
    // cannot reach X 90…140, Y 40…100 (arm 2 at its limit). Robot +Y is world +X; robot X 94
    // is the belt's middle.
    let switched_on: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
    let run_since = switched_on.clone();
    let belt_run = move || {
        run_since
            .lock()
            .unwrap()
            .map_or(0.0, |t| SPEED * t.elapsed().as_secs_f64())
    };
    let world = World::new(-293.0, 3.0, [1.0, 0.0], Box::new(belt_run));
    let stand = Stand {
        sim: sims.nth(0),
        origin: [0.0, 114.0],
        turn: -90.0,
        vacuum: |s| s["outputs"]["tool"].as_bool().unwrap_or(false),
    };
    assert!((stand.to_robot([0.0, 20.0])[0] - 94.0).abs() < 1e-9);
    // Over the belt around robot Y −200, looking down at a slant.
    let watched = [-200.0, 20.0];
    let camera = Pinhole::looking_at(
        [640, 480],
        Pinhole::focal_for([640, 480], 170.0, 360.0),
        [watched[0] + 15.0, watched[1] - 60.0, world.top() + 350.0],
        [watched[0], watched[1], world.top()],
        [1.0, 0.0, 0.0],
    );
    let on_belt = |p: [f64; 2]| (p[1] - 20.0).abs() <= 75.0;
    let view = Arc::new(View::new(camera, world.surface, move |p| {
        if on_belt(p) {
            BELT
        } else {
            TABLE
        }
    }));
    {
        let (seen, world) = (view.clone(), world.clone());
        engine.add_virtual_camera(
            "cell:user",
            "Belt camera",
            Arc::new(move |_| seen.render(&world.patches())),
        );
    }

    // "Job 1", as the user made it: the belt's speed typed, its direction from the tool.
    let mut job = engine
        .vision_save_job(
            VisionJob {
                name: "Job 1".into(),
                camera: Some("cell:user".into()),
                belt: Some(Belt {
                    velocity: [0.0, SPEED],
                    encoder: None,
                    encoder_scale: 1.0,
                    conveyor: None,
                    picture_delay_ms: 0.0,
                    pictures: Default::default(),
                    width: None,
                    sensor: None,
                }),
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("job made");
    const WHITE: [u8; 3] = [190, 190, 178];
    const BEIGE: [u8; 3] = [196, 160, 140];
    let kinds = [("White", WHITE), ("Red", RED), ("Beige", BEIGE)];
    let samples = [
        [watched[0] - 45.0, 0.0],
        [watched[0], 45.0],
        [watched[0] + 45.0, 10.0],
    ];
    for (k, at) in samples.iter().enumerate() {
        world.add(k, Shape::Bar(25.0, 25.0), kinds[k].1, *at, 10.0, true);
    }
    teach(
        &engine,
        &mut job,
        &view,
        world.top(),
        &[
            ("White", samples[0], 25.0),
            ("Red", samples[1], 25.0),
            ("Beige", samples[2], 25.0),
        ],
    )
    .await;
    let finders: Vec<_> = job.parts.iter().map(|p| p.finder.clone()).collect();
    println!("taught {finders:?}");
    assert!(
        matches!(finders[0], Finder::Brightness { .. }),
        "{finders:?}"
    );
    let found = engine
        .vision_frame(&job.id, FrameOptions::default())
        .await
        .expect("a picture")
        .found;
    let ids: Vec<u32> = job.parts.iter().map(|p| p.id).collect();
    let mut seen: Vec<u32> = found.iter().map(|f| f.part).collect();
    seen.sort();
    assert_eq!(seen, ids, "each square as its own kind: {found:?}");
    world.parts.lock().unwrap().clear();

    // The chessboard under the camera, then the tool: P1, P2 under the camera, P3, P4
    // touched by the robot at robot Y −90 and −40.
    let mut sheet = vec![Patch {
        shape: Shape::Bar(110.0, 110.0),
        centre: watched,
        z: world.surface,
        angle: 0.0,
        color: [236, 236, 232],
    }];
    for i in 0..4 {
        for j in 0..4 {
            if (i + j) % 2 == 0 {
                sheet.push(Patch {
                    shape: Shape::Bar(20.0, 20.0),
                    centre: [
                        watched[0] - 30.0 + 20.0 * i as f64,
                        watched[1] - 30.0 + 20.0 * j as f64,
                    ],
                    z: world.surface,
                    angle: 0.0,
                    color: [22, 22, 26],
                });
            }
        }
    }
    *world.sheet.lock().unwrap() = sheet;
    engine
        .vision_frame(&job.id, FrameOptions::default())
        .await
        .expect("a picture");
    let board = engine
        .vision_find_board(
            "cell:user",
            BoardSpec {
                cols: 3,
                rows: 3,
                square_mm: 20.0,
            },
        )
        .await
        .expect("the board is found");
    world.sheet.lock().unwrap().clear();
    let mut placements = Vec::new();
    for (n, across) in [-20.0, 0.0, 20.0, 8.0].into_iter().enumerate() {
        let y = watched[1] + across;
        let marks = [-240.0, -190.0, -90.0, -40.0].map(|x| [x, y]);
        {
            let mut drawn = world.marks.lock().unwrap();
            drawn.clear();
            drawn.push((marks[0], 0.0));
            drawn.push((marks[1], 0.0));
        }
        engine
            .vision_frame(&job.id, FrameOptions::default())
            .await
            .expect("a picture");
        let image: Vec<[f64; 2]> = (0..2)
            .map(|k| {
                let pixel = view
                    .camera
                    .project([marks[k][0], marks[k][1], world.top()])
                    .expect("in view");
                click(pixel, 2 * n + k)
            })
            .collect();
        let mut touched = Vec::new();
        for (k, off) in [[0.15, -0.1], [-0.1, 0.2]].into_iter().enumerate() {
            let target = stand.to_robot(marks[2 + k]);
            send(
                &engine,
                &robot_id,
                &format!(
                    "G01 X{:.1} Y{:.1} Z-285 F300",
                    target[0] + off[0],
                    target[1] + off[1]
                ),
            )
            .await;
            send(&engine, &robot_id, &format!("G01 Z{}", world.top())).await;
            touched.push(robot_xy(&engine, &robot_id));
            send(&engine, &robot_id, "G01 Z-285").await;
        }
        placements.push(ToolPlacement {
            image,
            robot: touched,
            check: n == 3,
        });
    }
    world.marks.lock().unwrap().clear();
    let calibration = engine
        .vision_set_calibration(
            "cell:user",
            Calibration {
                robot: Some(robot_id.clone()),
                image_size: Some([640, 480]),
                board: Some(board),
                tool: Some(ToolCalibration {
                    gaps_mm: [50.0, 100.0, 50.0],
                    placements,
                }),
                ..Calibration::default()
            },
            CommandOrigin::Manual,
        )
        .expect("calibrated");
    let fit = calibration.fit.expect("a fit");
    let way = fit.belt.expect("the belt's direction");
    println!(
        "calibration: check {:?} mm, belt {way:.4?}",
        fit.check_max_mm
    );
    assert!(fit.check_max_mm.unwrap() < 1.0, "{fit:?}");
    // As the Output step does: the speed along the calibrated way.
    if let Some(belt) = job.belt.as_mut() {
        belt.velocity = [SPEED * way[0], SPEED * way[1]];
    }
    engine
        .vision_save_job(job, CommandOrigin::Manual)
        .expect("job saved");

    // The calibration check, as given, on the belt standing still. This camera's picture
    // ends where the robot's reach begins: one square where both meet, near robot X 22,
    // Y −152, and two in the picture but out of reach, which the check leaves.
    let reachable = stand.to_world([22.0, -152.0]);
    let checked: Vec<[f64; 2]> = [[22.0, -152.0], [60.0, -158.0], [100.0, -160.0]]
        .into_iter()
        .map(|r| stand.to_world(r))
        .collect();
    for (k, at) in checked.iter().enumerate() {
        for corner in [[-12.5, -12.5], [12.5, 12.5], [-12.5, 12.5], [12.5, -12.5]] {
            let pixel = view
                .camera
                .project([at[0] + corner[0], at[1] + corner[1], world.top()])
                .expect("in front of the camera");
            assert!(
                (0.0..640.0).contains(&pixel[0]) && (0.0..480.0).contains(&pixel[1]),
                "square {k} at {at:?} is not all in the picture: {pixel:?}"
            );
        }
        world.add(k, Shape::Bar(25.0, 25.0), kinds[k].1, *at, 0.0, true);
    }
    let mut check = include_str!("programs/belt-calibration-check.gscript").to_string();
    for (from, to) in [
        ("#Checked = 0".to_string(), "#Checked = 1".to_string()),
        (
            "#PartZ = -280 ".to_string(),
            format!("#PartZ = {} ", world.top() - 0.5),
        ),
        ("#HoldMs = 4000 ".to_string(), "#HoldMs = 400 ".to_string()),
    ] {
        assert!(check.contains(&from), "the check has `{from}`");
        check = check.replacen(&from, &to, 1);
    }
    let low = world.top() - 0.5 + 3.0;
    let checking = Arc::new(AtomicBool::new(true));
    let sampler = {
        let (stand, checking) = (stand.clone(), checking.clone());
        tokio::spawn(async move {
            let mut stops: Vec<[f64; 2]> = Vec::new();
            let mut low_for = 0;
            while checking.load(Ordering::Relaxed) {
                let (tool, _) = stand.tool();
                if (tool[2] - low).abs() < 0.05 {
                    low_for += 1;
                    if low_for == 20 {
                        stops.push([tool[0], tool[1]]);
                    }
                } else {
                    low_for = 0;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            stops
        })
    };
    let id = start(&engine, "Check", &check, Some(&robot_id));
    let worker = ended(&engine, &[&id], 60).await.remove(0);
    checking.store(false, Ordering::Relaxed);
    let stops = sampler.await.unwrap();
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    println!("check stopped at {stops:.2?}, the square in reach at {reachable:.2?}");
    assert_eq!(stops.len(), 1, "only the square in reach: {stops:?}");
    let off = (stops[0][0] - reachable[0]).hypot(stops[0][1] - reachable[1]);
    assert!(off < 1.5, "the check stopped {off:.2} mm off the square");
    world.parts.lock().unwrap().clear();

    // The programs as given, with their settings filled in for this cell.
    let look = include_str!("programs/belt-sort-look.gscript");
    let count = 9;
    let mut pick = include_str!("programs/belt-sort-pick.gscript").to_string();
    for (from, to) in [
        ("#Checked = 0".to_string(), "#Checked = 1".to_string()),
        ("#Vacuum = 0 ".to_string(), "#Vacuum = 1 ".to_string()),
        (
            "#PartZ = -290 ".to_string(),
            format!("#PartZ = {} ", world.top() - 0.5),
        ),
        ("#Count = 0 ".to_string(), format!("#Count = {count} ")),
        // A longer ride along, to see the tool follow each part.
        ("#FollowMm = 10".to_string(), "#FollowMm = 40".to_string()),
        // This cell's belt: its middle at robot X 94.
        (
            "#Area.MinX = -45".to_string(),
            "#Area.MinX = 20".to_string(),
        ),
        (
            "#Area.MaxX = 100".to_string(),
            "#Area.MaxX = 160".to_string(),
        ),
        (
            "#Area.MinY = -120".to_string(),
            "#Area.MinY = -130".to_string(),
        ),
        (
            "#Area.MaxY = -20".to_string(),
            "#Area.MaxY = -50".to_string(),
        ),
        (
            "#White.Type = 2".to_string(),
            format!("#White.Type = {}", ids[0]),
        ),
        (
            "#Red.Type = 3".to_string(),
            format!("#Red.Type = {}", ids[1]),
        ),
        (
            "#Beige.Type = 4".to_string(),
            format!("#Beige.Type = {}", ids[2]),
        ),
    ] {
        assert!(pick.contains(&from), "the program has `{from}`");
        pick = pick.replacen(&from, &to, 1);
    }

    *switched_on.lock().unwrap() = Some(Instant::now());
    let done = Arc::new(AtomicBool::new(false));
    let physics = world.run(vec![stand.clone()], done.clone());
    // Where the tool is, every 10 ms: to see it ride along above each part.
    let path = {
        let (stand, done) = (stand.clone(), done.clone());
        tokio::spawn(async move {
            let mut path = Vec::new();
            while !done.load(Ordering::Relaxed) {
                path.push(stand.tool().0);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            path
        })
    };
    let line = {
        let world = world.clone();
        tokio::spawn(async move {
            for n in 0..count {
                let kind = [0, 1, 2, 2, 0, 1, 1, 2, 0][n];
                let across = [-20.0, 25.0, 0.0, 35.0, 10.0, -30.0, 5.0, -15.0, 30.0][n];
                world.add(
                    kind,
                    Shape::Bar(25.0, 25.0),
                    kinds[kind].1,
                    [-340.0, 20.0 + across],
                    23.0 * n as f64,
                    true,
                );
                // A part every 220 mm: with the 40 mm ride along, a pick and a drop take
                // about 1.9 s, and a part that passes while the robot is busy is left.
                tokio::time::sleep(Duration::from_millis(2200)).await;
            }
        })
    };
    let look = start(&engine, "Look", look, None);
    let id = start(&engine, "Pick", &pick, Some(&robot_id));
    let worker = ended(&engine, &[&id], 120).await.remove(0);
    engine.stop_program(&look).await.expect("the pictures stop");
    line.await.unwrap();
    done.store(true, Ordering::Relaxed);
    physics.await.unwrap();
    let path = path.await.unwrap();
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);

    // Each part: a stretch at the travel height going along with the belt (100 mm/s ± 5)
    // before the tool goes down, about #FollowMm = 40 mm long.
    let safe = world.top() - 0.5 + 15.0;
    let mut rides = Vec::new();
    let mut ride = 0.0;
    for w in path.windows(2) {
        let step = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let with_belt = (step[0] / 0.01 - SPEED).abs() < 5.0 && step[1].abs() < 0.05;
        let up = (w[0][2] - safe).abs() < 0.2 && (w[1][2] - safe).abs() < 0.2;
        if up && with_belt {
            ride += step[0];
        } else {
            if ride > 10.0 {
                rides.push(ride);
            }
            ride = 0.0;
        }
    }
    println!("rode along {rides:.1?} mm");
    assert_eq!(rides.len(), count, "{rides:?}");
    assert!(rides.iter().all(|r| (r - 40.0).abs() < 6.0), "{rides:?}");

    let grabs = world.grabs();
    println!("grabs {grabs:.3?}");
    assert!(
        world.misses.lock().unwrap().is_empty(),
        "{:?}",
        world.misses.lock().unwrap()
    );
    assert_eq!(grabs.len(), count);
    let worst = grabs.iter().map(|g| g.off_mm).fold(0.0, f64::max);
    println!("worst pick {worst:.3} mm");
    assert!(worst < 2.0, "a part was taken {worst:.2} mm off its centre");
    let bins = [[-70.0, -50.0], [-70.0, 0.0], [-70.0, 50.0]].map(|r| stand.to_world(r));
    for part in world.parts.lock().unwrap().iter() {
        let at = part.placed.expect("every part was picked");
        let bin = bins[part.kind];
        assert!((at[0] - bin[0]).hypot(at[1] - bin[1]) < 0.5, "{part:?}");
    }
    engine.shutdown().await;
}

// ───────────────────────────── 3. two robots, one belt, an encoder ─────────────────────────────

/// The robot model of the third cell, and where its belt lies in its Z: (belt top, safe Z).
/// The D600 reaches from Z-618 down to Z-829.
const LINE_ROBOT: &str = "delta-x-s-d600";
const LINE_HEIGHTS: (f64, f64) = (-780.0, -730.0);
/// Its vacuum on and off (output 0).
const LINE_GRIP: (&str, &str) = ("M03 D0 W1", "M05 D0");

/// Calibrate `camera` with each robot as a user does on a belt: six marks under the camera,
/// one picture; the conveyor (in position mode) carries them to each robot in turn
/// (`carries`, mm of belt), the robot touches each, and the first one again 80 mm further.
/// Leaves the conveyor in position mode and the marks off the belt.
#[allow(clippy::too_many_arguments)]
async fn calibrate_along_belt(
    engine: &Arc<Engine>,
    job: &VisionJob,
    camera: &str,
    view: &View,
    world: &Arc<World>,
    conveyor: &str,
    watched: [f64; 2],
    robots: &[String],
    stands: &[Stand],
    carries: &[f64],
    safe_z: f64,
) -> Vec<CalibrationFit> {
    for line in ["M310 1", "M315 A500"] {
        send(engine, conveyor, line).await;
    }
    let offsets = [
        [-100.0, -50.0],
        [100.0, -55.0],
        [105.0, 55.0],
        [-95.0, 50.0],
        [40.0, -10.0],
        [0.0, 20.0],
    ];
    let travel0 = (world.travel)();
    for o in offsets {
        world
            .marks
            .lock()
            .unwrap()
            .push(([watched[0] + o[0], watched[1] + o[1]], travel0));
    }
    let picture = engine
        .vision_frame(&job.id, FrameOptions::default())
        .await
        .expect("a picture");
    let belt_image = picture.belt.expect("the picture knows where the belt was");
    let pictured: Vec<CalibrationPoint> = offsets
        .iter()
        .enumerate()
        .map(|(n, o)| CalibrationPoint {
            image: click(
                view.camera
                    .project([watched[0] + o[0], watched[1] + o[1], world.top()])
                    .unwrap(),
                n,
            ),
            belt_image: Some(belt_image),
            check: n == offsets.len() - 1,
            ..Default::default()
        })
        .collect();
    let mark_now = |n: usize| {
        let marks = world.marks.lock().unwrap();
        let (at, then) = marks[n];
        world.carried(at, then, (world.travel)())
    };
    let touch = |r: usize, n: usize| {
        let (engine, robot, top) = (engine.clone(), robots[r].clone(), world.top());
        let target = stands[r].to_robot(mark_now(n));
        async move {
            send(
                &engine,
                &robot,
                &format!("G01 X{:.3} Y{:.3} Z{safe_z} F300", target[0], target[1]),
            )
            .await;
            send(&engine, &robot, &format!("G01 Z{top}")).await;
            let at = robot_xy(&engine, &robot);
            send(&engine, &robot, &format!("G01 Z{safe_z}")).await;
            at
        }
    };
    let belt_now = || async {
        engine
            .vision_belt_position(&job.id)
            .await
            .unwrap()
            .expect("the encoder reports")
    };
    let mut fits = Vec::new();
    for (r, carry) in carries.iter().copied().enumerate() {
        // "Use the marks of robot 0": the same picture, touched by this robot.
        send(engine, conveyor, &format!("M312 {carry}")).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let mut points = pictured.clone();
        for (n, point) in points.iter_mut().enumerate() {
            point.robot = touch(r, n).await;
            point.belt_robot = Some(belt_now().await);
        }
        send(engine, conveyor, &format!("M312 {}", carry + 80.0)).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let again = TouchAgain {
            point: 0,
            robot: touch(r, 0).await,
            belt: belt_now().await,
        };
        let calibration = engine
            .vision_set_calibration(
                camera,
                Calibration {
                    points,
                    robot: Some(robots[r].clone()),
                    image_size: Some([800, 600]),
                    again: Some(again),
                    ..Calibration::default()
                },
                CommandOrigin::Manual,
            )
            .expect("calibrated");
        let fit = calibration.fit.expect("a fit");
        println!(
            "robot {r}: {:?} rms {:.3} mm, check {:?} mm, belt {:.4?}",
            fit.kind, fit.rms_mm, fit.check_max_mm, fit.belt
        );
        assert!(fit.check_max_mm.unwrap() < 1.0, "{fit:?}");
        fits.push(fit);
    }
    world.marks.lock().unwrap().clear();
    fits
}

/// Two robots over one X Conveyor that can also move to a position, an X Encoder on the
/// belt, and a camera looking straight down at the belt ahead of both robots. Each robot is
/// calibrated with the same marks carried on to it, so each gets the parts in its own
/// coordinates: the second robot stands facing the first, its frame turned 180°.
#[tokio::test(start_paused = true)]
async fn two_robots_pick_from_one_belt_with_an_encoder() {
    let (_dir, sims, engine) = engine_with_sims().await;
    let mut robots = Vec::new();
    for _ in 0..2 {
        let robot = engine
            .start_demo(Some(LINE_ROBOT.into()), CommandOrigin::Manual)
            .await
            .expect("robot connects");
        send(&engine, &robot.config.id, "G28").await;
        robots.push(robot.config.id.clone());
    }
    let conveyor = engine
        .start_demo(Some("x-conveyor".into()), CommandOrigin::Manual)
        .await
        .expect("conveyor connects")
        .config
        .id;
    let encoder = engine
        .start_demo(Some("x-encoder".into()), CommandOrigin::Manual)
        .await
        .expect("encoder connects")
        .config
        .id;
    let (conveyor_sim, encoder_sim) = (sims.nth(2), sims.nth(3));
    // The encoder's wheel rides on the belt the conveyor drives.
    let coupled = Arc::new(AtomicBool::new(true));
    let coupling = {
        let (coupled, conveyor_sim, encoder_sim) =
            (coupled.clone(), conveyor_sim.clone(), encoder_sim.clone());
        tokio::spawn(async move {
            while coupled.load(Ordering::Relaxed) {
                let speed = conveyor_sim.snapshot()["velocity"].as_f64().unwrap_or(0.0);
                encoder_sim.set_input("belt", speed).expect("belt speed");
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    };
    let (surface, safe_z) = LINE_HEIGHTS;
    let truth = encoder_sim.clone();
    let world = World::new(
        surface - 3.0,
        3.0,
        [1.0, 0.0],
        Box::new(move || truth.snapshot()["belt"]["travel"].as_f64().unwrap_or(0.0)),
    );
    // The vacuum sits on digital output 0.
    let vacuum: fn(&serde_json::Value) -> bool =
        |s| s["outputs"]["digital"][0].as_bool().unwrap_or(false);
    // Robot 0 at the world origin; robot 1 420 mm further along, facing it.
    let stands = [
        Stand {
            sim: sims.nth(0),
            origin: [0.0, 0.0],
            turn: 0.0,
            vacuum,
        },
        Stand {
            sim: sims.nth(1),
            origin: [420.0, 0.0],
            turn: 180.0,
            vacuum,
        },
    ];
    // The camera looks straight down at the belt 450 mm before robot 0.
    let watched = [-450.0, 0.0];
    let camera = Pinhole::looking_at(
        [800, 600],
        Pinhole::focal_for([800, 600], 300.0, 400.0),
        [watched[0], watched[1], world.top() + 400.0],
        [watched[0], watched[1], world.top()],
        [0.0, 1.0, 0.0],
    );
    let view = add_camera(&engine, "cell:line", "Line camera", &world, camera, |p| {
        if p[1].abs() <= 80.0 {
            BELT
        } else {
            TABLE
        }
    });
    let mut job = engine
        .vision_save_job(
            VisionJob {
                name: "Line".into(),
                camera: Some("cell:line".into()),
                belt: Some(Belt {
                    velocity: [80.0, 0.0],
                    encoder: Some(encoder.clone()),
                    encoder_scale: 1.0,
                    conveyor: None,
                    picture_delay_ms: 0.0,
                    pictures: Default::default(),
                    width: None,
                    sensor: None,
                }),
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("job made");
    let kinds = [
        ("Red", Shape::Disc(24.0), RED),
        ("Blue", Shape::Bar(36.0, 14.0), BLUE),
    ];
    let samples = [[watched[0] - 60.0, -20.0], [watched[0] + 50.0, 30.0]];
    for (k, at) in samples.iter().enumerate() {
        world.add(k, kinds[k].1, kinds[k].2, *at, 15.0, true);
    }
    teach(
        &engine,
        &mut job,
        &view,
        world.top(),
        &[("Red", samples[0], 24.0), ("Blue", samples[1], 38.0)],
    )
    .await;
    world.parts.lock().unwrap().clear();

    // Calibration: marks under the camera, one picture; the conveyor carries them to each
    // robot in turn (position moves), each robot touches them, and one again further on.
    let fits = calibrate_along_belt(
        &engine,
        &job,
        "cell:line",
        &view,
        &world,
        &conveyor,
        watched,
        &robots,
        &stands,
        &[450.0, 870.0],
        safe_z,
    )
    .await;
    // Each robot sees the belt run its own way: +X for robot 0, −X for robot 1.
    let (way0, way1) = (fits[0].belt.unwrap(), fits[1].belt.unwrap());
    assert!(
        (way0[0] - 1.0).abs() < 0.005 && way0[1].abs() < 0.005,
        "{way0:?}"
    );
    assert!(
        (way1[0] + 1.0).abs() < 0.005 && way1[1].abs() < 0.005,
        "{way1:?}"
    );
    assert_eq!(engine.vision_state().setups.len(), 2);

    // Production: the belt runs at 80 mm/s; robot 0 takes the red parts, robot 1 the blue.
    let ids: Vec<u32> = job.parts.iter().map(|p| p.id).collect();
    let bins = [
        stands[0].to_robot([-60.0, -130.0]),
        stands[1].to_robot([480.0, 130.0]),
    ];
    let each = 4;
    let pick = |r: usize, kind: u32, area: [f64; 4]| {
        format!(
            r#"; robot {r}: the parts of kind {kind}, in its own coordinates (variables are shared
; by all programs: each robot has its own)
G01 Z{safe_z} F600
#Picked{r} = 0
WHILE #Picked{r} < {each}
    claimObject("Line", #P{r}, "robot{r}", {a0}, {a1}, {a2}, {a3}, {kind})
    IF #P{r}.Found == 1
        SYNC #P{r}.Belt AT #P{r}.Time
        G01 X[#P{r}.X] Y[#P{r}.Y] Z{safe_z}
        G01 Z{pick_z}
        {grip_on}
        G04 P80
        G01 Z{safe_z}
        SYNC OFF
        completeObject("Line", #P{r}.UID, "robot{r}")
        G01 X{bx:.3} Y{by:.3}
        {grip_off}
        G04 P50
        #Picked{r} = #Picked{r} + 1
    ELSE
        delay(20)
    ENDIF
ENDWHILE
"#,
            a0 = area[0],
            a1 = area[1],
            a2 = area[2],
            a3 = area[3],
            pick_z = world.top() - 0.5,
            bx = bins[r][0],
            by = bins[r][1],
            grip_on = LINE_GRIP.0,
            grip_off = LINE_GRIP.1,
        )
    };
    let done = Arc::new(AtomicBool::new(false));
    let physics = world.run(stands.to_vec(), done.clone());
    for line in ["M310 2", "M311 80"] {
        send(&engine, &conveyor, line).await;
    }
    let line = {
        let world = world.clone();
        tokio::spawn(async move {
            for n in 0..2 * each {
                let kind = n % 2;
                let across = [-40.0, 25.0, 0.0, 45.0, -20.0, 10.0, 35.0, -45.0][n];
                world.add(
                    kind,
                    kinds[kind].1,
                    kinds[kind].2,
                    [-720.0, across],
                    23.0 * n as f64,
                    true,
                );
                tokio::time::sleep(Duration::from_millis(1500)).await;
            }
        })
    };
    let look = start(
        &engine,
        "Look",
        "LABEL LOOK\ncaptureAndDetect(\"Line\")\ndelay(100)\nJUMP LOOK\n",
        None,
    );
    let programs = [
        start(
            &engine,
            "Robot 0",
            &pick(0, ids[0], [-130.0, 60.0, -80.0, 80.0]),
            Some(&robots[0]),
        ),
        start(
            &engine,
            "Robot 1",
            &pick(1, ids[1], [-60.0, 130.0, -80.0, 80.0]),
            Some(&robots[1]),
        ),
    ];
    let workers = ended(&engine, &[&programs[0], &programs[1]], 120).await;
    engine.stop_program(&look).await.expect("the pictures stop");
    line.await.unwrap();
    done.store(true, Ordering::Relaxed);
    coupled.store(false, Ordering::Relaxed);
    physics.await.unwrap();
    coupling.await.unwrap();
    for worker in &workers {
        assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    }
    let grabs = world.grabs();
    println!("grabs {grabs:.3?}");
    assert!(
        world.misses.lock().unwrap().is_empty(),
        "{:?}",
        world.misses.lock().unwrap()
    );
    assert_eq!(grabs.len(), 2 * each);
    let worst = grabs.iter().map(|g| g.off_mm).fold(0.0, f64::max);
    println!("worst pick {worst:.3} mm");
    assert!(worst < 2.0, "a part was taken {worst:.2} mm off its centre");
    let world_bins = [[-60.0, -130.0], [480.0, 130.0]];
    for part in world.parts.lock().unwrap().iter() {
        let at = part.placed.expect("every part was picked");
        let bin = world_bins[part.kind];
        assert!((at[0] - bin[0]).hypot(at[1] - bin[1]) < 0.5, "{part:?}");
    }
    for grab in &grabs {
        let kind = world.parts.lock().unwrap()[grab.part].kind;
        assert_eq!(grab.robot, kind, "each robot takes its own kind");
    }
    engine.shutdown().await;
}

// ───────────────────────────── 5. parts found by their shape ─────────────────────────────

/// A light table and parts of nearly its colour: only their outline shows.
const LIGHT_TABLE: [u8; 3] = [150, 152, 155];
const SHEET: [u8; 3] = [156, 158, 161];
const BRACKET: Shape = Shape::Bracket(32.0, 20.0, 8.0);
const TAB: Shape = Shape::Tab(30.0, 14.0, 6.0);

/// A Delta X S with its W axis on, a camera looking straight down at its area, and a
/// Vision job on it that finds brackets and tabs by their shape, taught and calibrated as a
/// user does it. `belt`: the parts ride on a belt the X Conveyor runs along robot +X.
struct ShapeCell {
    engine: Arc<Engine>,
    robot: String,
    conveyor: Option<String>,
    world: Arc<World>,
    stand: Stand,
    view: Arc<View>,
    job: VisionJob,
    _dir: tempfile::TempDir,
}

async fn shape_cell(belt: bool) -> ShapeCell {
    let (dir, sims, engine) = engine_with_sims().await;
    let robot = engine
        .start_demo(Some(LINE_ROBOT.into()), CommandOrigin::Manual)
        .await
        .expect("robot connects")
        .config
        .id;
    send(&engine, &robot, "G28").await;
    send(&engine, &robot, "M60 D1").await;
    let conveyor = if belt {
        let id = engine
            .start_demo(Some("x-conveyor".into()), CommandOrigin::Manual)
            .await
            .expect("conveyor connects")
            .config
            .id;
        for line in ["M310 2", "M315 A500", "M311 0"] {
            send(&engine, &id, line).await;
        }
        Some(id)
    } else {
        None
    };
    let (surface, _) = LINE_HEIGHTS;
    let world = match belt {
        true => {
            let belt_sim = sims.nth(1);
            World::new(
                surface - 3.0,
                3.0,
                [1.0, 0.0],
                Box::new(move || {
                    belt_sim.snapshot()["belt"]["travel"]
                        .as_f64()
                        .unwrap_or(0.0)
                }),
            )
        }
        false => World::new(surface - 3.0, 3.0, [0.0, 0.0], Box::new(|| 0.0)),
    };
    let stand = Stand {
        sim: sims.nth(0),
        origin: [0.0, 0.0],
        turn: 0.0,
        vacuum: |s| s["outputs"]["digital"][0].as_bool().unwrap_or(false),
    };
    let camera = Pinhole::looking_at(
        [800, 600],
        Pinhole::focal_for([800, 600], 280.0, 420.0),
        [0.0, 0.0, world.top() + 420.0],
        [0.0, 0.0, world.top()],
        [0.0, 1.0, 0.0],
    );
    let view = add_camera(
        &engine,
        "cell:shapes",
        "Shapes camera",
        &world,
        camera,
        |_| LIGHT_TABLE,
    );
    let mut job = engine
        .vision_save_job(
            VisionJob {
                name: "Shapes".into(),
                camera: Some("cell:shapes".into()),
                belt: belt.then(|| Belt {
                    velocity: [40.0, 0.0],
                    encoder: None,
                    encoder_scale: 1.0,
                    conveyor: conveyor.clone(),
                    picture_delay_ms: 0.0,
                    pictures: Default::default(),
                    width: None,
                    sensor: None,
                }),
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("job made");
    // One of each lying still under the camera, taught by a box drawn around it.
    let samples = [[-60.0, 40.0], [50.0, -30.0]];
    world.add(0, BRACKET, SHEET, samples[0], 20.0, false);
    world.add(1, TAB, SHEET, samples[1], -35.0, false);
    teach(
        &engine,
        &mut job,
        &view,
        world.top(),
        &[("Bracket", samples[0], 32.0), ("Tab", samples[1], 30.0)],
    )
    .await;
    world.parts.lock().unwrap().clear();
    for part in &job.parts {
        assert!(
            matches!(part.finder, Finder::Shape { .. }),
            "{} is found by its outline: {:?}",
            part.name,
            part.finder
        );
    }
    // Calibration: marks lying under the camera, touched by the robot and clicked.
    let marks = [
        [-110.0, -85.0],
        [110.0, -85.0],
        [110.0, 85.0],
        [-110.0, 85.0],
        [0.0, 5.0],
        [45.0, -40.0],
    ];
    let mut points = Vec::new();
    for (n, mark) in marks.iter().enumerate() {
        send(
            &engine,
            &robot,
            &format!("G01 X{} Y{} Z{} F300", mark[0], mark[1], world.top()),
        )
        .await;
        let pixel = view
            .camera
            .project([mark[0], mark[1], world.top()])
            .unwrap();
        points.push(CalibrationPoint {
            image: click(pixel, n),
            robot: robot_xy(&engine, &robot),
            check: n == marks.len() - 1,
            ..Default::default()
        });
    }
    send(&engine, &robot, &format!("G01 Z{}", LINE_HEIGHTS.1)).await;
    let fit = engine
        .vision_set_calibration(
            "cell:shapes",
            Calibration {
                points,
                robot: Some(robot.clone()),
                image_size: Some([800, 600]),
                ..Calibration::default()
            },
            CommandOrigin::Manual,
        )
        .expect("calibrated")
        .fit
        .expect("a fit");
    assert!(fit.check_max_mm.unwrap() < 0.5, "{fit:?}");
    ShapeCell {
        engine,
        robot,
        conveyor,
        world,
        stand,
        view,
        job,
        _dir: dir,
    }
}

/// Every part of each kind put down facing the same way: the spread of their directions
/// (degrees) and the worst pick (mm from the middle of the part's box).
fn facing(world: &World, count: usize) -> (f64, f64) {
    let grabs = world.grabs();
    assert!(
        world.misses.lock().unwrap().is_empty(),
        "{:?}",
        world.misses.lock().unwrap()
    );
    assert_eq!(grabs.len(), count, "{grabs:?}");
    let parts = world.parts.lock().unwrap();
    let mut spread = 0.0f64;
    for kind in 0..2 {
        let angles: Vec<f64> = parts
            .iter()
            .filter(|p| p.kind == kind)
            .map(|p| {
                assert!(p.placed.is_some(), "{p:?}");
                p.angle
            })
            .collect();
        for a in &angles {
            let d = (a - angles[0]).rem_euclid(360.0);
            spread = spread.max(d.min(360.0 - d));
        }
    }
    let worst = grabs.iter().map(|g| g.off_mm).fold(0.0, f64::max);
    (spread, worst)
}

/// One picture, then each part taken with the tool turned to it and put down in a row with
/// the tool turned back.
fn put_down_program(world: &World) -> String {
    format!(
        r#"; put every part down facing one way
#SafeZ = {safe}
#PickZ = {pick}
G01 Z[#SafeZ] F400
detect("Shapes", "Parts")
#Count = #VisionLists.Parts.Count
FOR #I = 0 TO (#Count - 1)
    readDetection("Parts", #I, "P")
    G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y] W[#VisionItems.P.A]
    G01 Z[#PickZ]
    {grip}
    G04 P100
    G01 Z[#SafeZ]
    G01 X[-105 + #I * 30] Y-150 W0
    G01 Z[#PickZ]
    {drop}
    G04 P50
    G01 Z[#SafeZ]
ENDFOR
"#,
        safe = LINE_HEIGHTS.1,
        pick = world.top() - 0.5,
        grip = LINE_GRIP.0,
        drop = LINE_GRIP.1,
    )
}

/// Brackets and tabs the colour of the table, lying every way: one picture, then each is
/// taken with the tool turned to it and put down in a row with the tool turned back, so
/// that every part of a kind faces the same way.
#[tokio::test(start_paused = true)]
async fn parts_found_by_their_shape_are_put_down_facing_one_way() {
    let cell = shape_cell(false).await;
    let (engine, world) = (&cell.engine, &cell.world);
    let parts: [(usize, [f64; 2], f64); 8] = [
        (0, [-80.0, 50.0], 0.0),
        (0, [-20.0, 60.0], 135.0),
        (0, [50.0, 45.0], -100.0),
        (0, [-40.0, -10.0], 200.0),
        (1, [30.0, -5.0], 75.0),
        (1, [90.0, 0.0], -170.0),
        (1, [-70.0, -60.0], 20.0),
        (1, [20.0, -65.0], -45.0),
    ];
    for (kind, at, angle) in parts {
        world.add(kind, [BRACKET, TAB][kind], SHEET, at, angle, false);
    }
    let program = put_down_program(world);
    let done = Arc::new(AtomicBool::new(false));
    let physics = world.run(vec![cell.stand.clone()], done.clone());
    let id = start(engine, "Place", &program, Some(&cell.robot));
    let worker = ended(engine, &[&id], 120).await.remove(0);
    done.store(true, Ordering::Relaxed);
    physics.await.unwrap();
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    let (spread, worst) = facing(world, parts.len());
    println!("table: facing within {spread:.2}°, worst pick {worst:.3} mm");
    assert!(spread < 1.0, "parts of a kind face {spread:.2}° apart");
    assert!(worst < 1.0, "a part was taken {worst:.2} mm off");
    engine.shutdown().await;
}

/// The middle of a bracket's box is not on the L: taught to be taken where its arms meet,
/// each bracket, lying any way, is taken there, and still put down facing the way of the
/// others.
#[tokio::test(start_paused = true)]
async fn a_bracket_is_taken_at_the_pick_point_taught_on_it() {
    let cell = shape_cell(false).await;
    let (engine, world) = (&cell.engine, &cell.world);
    // Where the arms meet, mm along and across the bracket from the middle of its box.
    let corner = [-12.0, -6.0];
    world.grip(0, corner);
    // The point a user clicks on the sample: the bracket taught lay at (-60, 40), turned 20°.
    let (s, c) = 20f64.to_radians().sin_cos();
    let clicked = [
        -60.0 + corner[0] * c - corner[1] * s,
        40.0 + corner[0] * s + corner[1] * c,
        world.top(),
    ];
    let pixel = cell.view.camera.project(clicked).expect("in view");
    let mut job = cell.job.clone();
    let bracket = job.parts.iter_mut().find(|p| p.name == "Bracket").unwrap();
    let at = bracket.taught_at.expect("taught at");
    let model = bracket.model.as_mut().expect("an outline");
    model.pick = Some([
        model.centre[0] + (pixel[0] - at.u) / model.pixel,
        model.centre[1] + (pixel[1] - at.v) / model.pixel,
    ]);
    engine
        .vision_save_job(job, CommandOrigin::Manual)
        .expect("job saved");
    let parts: [(usize, [f64; 2], f64); 8] = [
        (0, [-80.0, 50.0], 0.0),
        (0, [-20.0, 60.0], 135.0),
        (0, [50.0, 45.0], -100.0),
        (0, [-40.0, -10.0], 200.0),
        (1, [30.0, -5.0], 75.0),
        (1, [90.0, 0.0], -170.0),
        (1, [-70.0, -60.0], 20.0),
        (1, [20.0, -65.0], -45.0),
    ];
    for (kind, at, angle) in parts {
        world.add(kind, [BRACKET, TAB][kind], SHEET, at, angle, false);
    }
    let program = put_down_program(world);
    let done = Arc::new(AtomicBool::new(false));
    let physics = world.run(vec![cell.stand.clone()], done.clone());
    let id = start(engine, "Place", &program, Some(&cell.robot));
    let worker = ended(engine, &[&id], 120).await.remove(0);
    done.store(true, Ordering::Relaxed);
    physics.await.unwrap();
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    let grabs = world.grabs();
    assert!(grabs.iter().all(|g| g.on_part), "{grabs:?}");
    let (spread, worst) = facing(world, parts.len());
    println!("pick point: facing within {spread:.2}°, worst pick {worst:.3} mm");
    assert!(spread < 1.0, "parts of a kind face {spread:.2}° apart");
    assert!(worst < 1.0, "a part was taken {worst:.2} mm off");
    engine.shutdown().await;
}

/// The same parts riding on a belt at 40 mm/s: a program takes pictures, the robot follows
/// each part it claims, turns its tool to it, takes it and puts it down beside the belt
/// facing the same way as the others of its kind.
#[tokio::test(start_paused = true)]
async fn parts_found_by_their_shape_on_a_belt_are_put_down_facing_one_way() {
    let cell = shape_cell(true).await;
    let (engine, world) = (&cell.engine, &cell.world);
    let conveyor = cell.conveyor.clone().unwrap();
    let count = 8;
    let program = format!(
        r#"; take the parts off the belt, all facing one way
#SafeZ = {safe}
#PickZ = {pick}
G01 Z[#SafeZ] F600
#Picked = 0
WHILE #Picked < {count}
    claimObject("Shapes", #P, "robot", -40, 110, -90, 90)
    IF #P.Found == 1
        ; turn the tool first: while it follows the part it only moves
        G01 W[#P.A]
        SYNC #P.Belt AT #P.Time
        G01 X[#P.X] Y[#P.Y]
        G01 Z[#PickZ]
        {grip}
        G04 P80
        G01 Z[#SafeZ]
        SYNC OFF
        completeObject("Shapes", #P.UID, "robot")
        G01 X[-105 + #Picked * 30] Y-150 W0
        G01 Z[#PickZ]
        {drop}
        G04 P50
        G01 Z[#SafeZ]
        #Picked = #Picked + 1
    ELSE
        delay(20)
    ENDIF
ENDWHILE
"#,
        safe = LINE_HEIGHTS.1,
        pick = world.top() - 0.5,
        grip = LINE_GRIP.0,
        drop = LINE_GRIP.1,
    );
    let look = "LABEL LOOK\ncaptureAndDetect(\"Shapes\")\ndelay(100)\nJUMP LOOK\n";
    let done = Arc::new(AtomicBool::new(false));
    let physics = world.run(vec![cell.stand.clone()], done.clone());
    let line = {
        let world = world.clone();
        tokio::spawn(async move {
            for n in 0..count {
                let kind = n % 2;
                let across = [-40.0, 30.0, 5.0, -20.0, 45.0, -50.0, 15.0, -5.0][n];
                world.add(
                    kind,
                    [BRACKET, TAB][kind],
                    SHEET,
                    [-200.0, across],
                    -150.0 + 47.0 * n as f64,
                    true,
                );
                tokio::time::sleep(Duration::from_millis(2500)).await;
            }
        })
    };
    let belt_program = format!("{conveyor} M311 40\n");
    let belt_program = start(engine, "Belt", &belt_program, None);
    ended(engine, &[&belt_program], 5).await;
    let look = start(engine, "Look", look, None);
    let id = start(engine, "Pick", &program, Some(&cell.robot));
    let worker = ended(engine, &[&id], 120).await.remove(0);
    engine.stop_program(&look).await.expect("the pictures stop");
    line.await.unwrap();
    done.store(true, Ordering::Relaxed);
    physics.await.unwrap();
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    let (spread, worst) = facing(world, count);
    println!("belt: facing within {spread:.2}°, worst pick {worst:.3} mm");
    assert!(spread < 1.5, "parts of a kind face {spread:.2}° apart");
    assert!(worst < 2.0, "a part was taken {worst:.2} mm off");
    engine.shutdown().await;
}

// ───────────────────────────── 6. a packing cell ─────────────────────────────

/// A stand-in for a trained detector (a YOLO model behind the Delta X Detector API): a small
/// web server on this computer that answers `GET /info` with its classes and `POST /detect`
/// with boxes in pixels of the picture it was sent. It looks at the picture itself: red
/// blobs are class 0 ("good"), blue ones class 1 ("reject"). A trained model would answer in
/// the same form; this one needs no Python, so the test runs anywhere.
fn start_stand_in_detector() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("detector listens");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = answer_detector(stream);
            });
        }
    });
    port
}

/// One request, one answer, then the connection closes (as the app asks).
fn answer_detector(mut stream: std::net::TcpStream) -> std::io::Result<()> {
    use std::io::{Read, Write};
    let mut bytes = Vec::new();
    let mut buf = [0u8; 65536];
    let head_end = loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        bytes.extend_from_slice(&buf[..n]);
        if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&bytes[..head_end]).to_string();
    let length: usize = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())?
        })
        .unwrap_or(0);
    while bytes.len() < head_end + length {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..n]);
    }
    let body = &bytes[head_end..];
    let json = if head.starts_with("GET /info") {
        serde_json::json!({ "name": "Stand-in", "classes": { "0": "good", "1": "reject" } })
    } else {
        let objects = match deltax_core::vision::Frame::decode(body) {
            Ok(frame) => blobs(&frame),
            Err(_) => Vec::new(),
        };
        serde_json::json!({ "objects": objects })
    };
    let text = json.to_string();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )?;
    stream.flush()
}

/// The red and blue blobs of a picture, as detector objects.
fn blobs(frame: &deltax_core::vision::Frame) -> Vec<serde_json::Value> {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let class_of = |x: usize, y: usize| -> Option<i32> {
        let [r, g, b] = frame.pixel(x as u32, y as u32).map(i32::from);
        if r > 140 && r > g + 70 && r > b + 70 {
            Some(0)
        } else if b > 140 && b > r + 70 && b > g + 40 {
            Some(1)
        } else {
            None
        }
    };
    let mut seen = vec![false; w * h];
    let mut objects = Vec::new();
    for y0 in 0..h {
        for x0 in 0..w {
            if seen[y0 * w + x0] {
                continue;
            }
            let Some(class) = class_of(x0, y0) else {
                continue;
            };
            let (mut x1, mut y1, mut x2, mut y2, mut count) = (x0, y0, x0, y0, 0usize);
            let mut todo = vec![(x0, y0)];
            seen[y0 * w + x0] = true;
            while let Some((x, y)) = todo.pop() {
                count += 1;
                (x1, y1, x2, y2) = (x1.min(x), y1.min(y), x2.max(x), y2.max(y));
                let near = [
                    (x.wrapping_sub(1), y),
                    (x + 1, y),
                    (x, y.wrapping_sub(1)),
                    (x, y + 1),
                ];
                for (nx, ny) in near {
                    if nx < w && ny < h && !seen[ny * w + nx] && class_of(nx, ny) == Some(class) {
                        seen[ny * w + nx] = true;
                        todo.push((nx, ny));
                    }
                }
            }
            if count >= 20 {
                objects.push(serde_json::json!({
                    "class": class,
                    "box": [x1, y1, x2 + 1, y2 + 1],
                    "confidence": 0.93,
                }));
            }
        }
    }
    objects
}

/// Belt speeds, mm/s: the parts' belt and the cartons' belt.
const PARTS_SPEED: f64 = 60.0;
const CARTONS_SPEED: f64 = 120.0;
/// The parts' belt runs along world Y = +90, the cartons' along Y = −90; the robots stand
/// between them.
const PARTS_Y: f64 = 90.0;
const CARTONS_Y: f64 = -90.0;
/// A carton: its length along the belt, the gap to the next, and its two places (mm along
/// the belt from its middle).
const CARTON_LENGTH: f64 = 160.0;
const CARTON_GAP: f64 = 40.0;
const CARTON_PLACES: [f64; 2] = [-40.0, 40.0];
/// The proximity sensor sees a carton's front at this world X.
const SENSOR_X: f64 = -200.0;
/// Where the first carton's front is when the cartons' belt starts.
const FIRST_CARTON: f64 = -400.0;
/// How many cartons come.
const CARTONS: usize = 24;

/// A robot let go of what it held: which robot, where (world X, Y), and how far the
/// cartons' belt had run.
type LetGo = (usize, [f64; 2], f64);

/// The middle of carton `k` (world X) when the cartons' belt has run `travel`.
fn carton_middle(k: usize, travel: f64) -> f64 {
    FIRST_CARTON - k as f64 * (CARTON_LENGTH + CARTON_GAP) + travel - CARTON_LENGTH / 2.0
}

/// Two Delta X S D600 stand side by side between two belts, 300 mm apart. On the first belt
/// (an X Conveyor with an X Encoder) good parts and rejects come past a camera upstream; a
/// detector (the stand-in above, as a trained model would be) tells them apart. On the second
/// belt (another X Conveyor with its own X Encoder) cartons come with two places each; a
/// proximity sensor wired to the line's PLC sees each carton pass, and a program then puts
/// the carton's places on the cartons' list, where the encoder carries them. Each robot
/// claims a good part, takes it off the running belt, claims a free place and puts the part
/// in it while the carton runs; it tells the PLC how many it packed. No part is taken twice,
/// no place gets two parts, rejects stay on the belt.
#[tokio::test(start_paused = true)]
async fn a_packing_cell_puts_good_parts_into_cartons_on_a_second_belt() {
    let (_dir, sims, engine) = engine_with_sims().await;
    let mut robots = Vec::new();
    for _ in 0..2 {
        let robot = engine
            .start_demo(Some(LINE_ROBOT.into()), CommandOrigin::Manual)
            .await
            .expect("robot connects");
        send(&engine, &robot.config.id, "G28").await;
        robots.push(robot.config.id.clone());
    }
    let mut belts = Vec::new();
    for model in ["x-conveyor", "x-encoder", "x-conveyor", "x-encoder"] {
        belts.push(
            engine
                .start_demo(Some(model.into()), CommandOrigin::Manual)
                .await
                .unwrap_or_else(|e| panic!("{model} connects: {e:?}"))
                .config
                .id,
        );
    }
    let (parts_conveyor, parts_encoder, cartons_conveyor, cartons_encoder) = (
        belts[0].clone(),
        belts[1].clone(),
        belts[2].clone(),
        belts[3].clone(),
    );
    // Each encoder's wheel rides on the belt its conveyor drives.
    let coupled = Arc::new(AtomicBool::new(true));
    let couple = |conveyor: Simulator, encoder: Simulator| {
        let coupled = coupled.clone();
        tokio::spawn(async move {
            while coupled.load(Ordering::Relaxed) {
                let speed = conveyor.snapshot()["velocity"].as_f64().unwrap_or(0.0);
                encoder.set_input("belt", speed).expect("belt speed");
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    };
    let couplings = [
        couple(sims.nth(2), sims.nth(3)),
        couple(sims.nth(4), sims.nth(5)),
    ];
    let travel_of =
        |sim: Simulator| move || sim.snapshot()["belt"]["travel"].as_f64().unwrap_or(0.0);
    let cartons_travel = travel_of(sims.nth(5));

    // The line's PLC: the proximity sensor on input 0, what the cell reports in registers.
    let bank = Arc::new(deltax_link::modbus::sim::MemoryBank::new(64));
    let server = deltax_link::modbus::server::ModbusServer::bind(
        0,
        bank.clone(),
        deltax_link::modbus::server::ServerOptions::default(),
    )
    .await
    .expect("PLC listens");
    let plc = engine
        .add_device(
            NewDevice {
                name: Some("Line PLC".into()),
                kind: DeviceKind::Io,
                profile: "modbus-io".into(),
                link: LinkConfig::ModbusTcp {
                    host: "127.0.0.1".into(),
                    port: server.port(),
                    unit: 1,
                },
            },
            CommandOrigin::Manual,
        )
        .expect("PLC added")
        .config
        .id;
    let signal = |name: &str, area: SignalArea, address: u16| SignalDef {
        name: name.into(),
        area,
        address,
        data: SignalData::U16,
        scale: None,
    };
    engine
        .set_device_signals(
            &plc,
            SignalTable {
                poll_ms: 20,
                low_word_first: false,
                signals: vec![
                    signal("Box", SignalArea::DiscreteInput, 0),
                    signal("Packed0", SignalArea::HoldingRegister, 0),
                    signal("Packed1", SignalArea::HoldingRegister, 1),
                    signal("Cartons", SignalArea::HoldingRegister, 2),
                ],
            },
            CommandOrigin::Manual,
        )
        .await
        .expect("signal table saved");
    let info = engine
        .connect_device(&plc, CommandOrigin::Manual)
        .await
        .expect("PLC connects");
    assert_eq!(info.connection, ConnectionState::Connected);

    let (surface, safe_z) = LINE_HEIGHTS;
    let world = World::new(
        surface - 3.0,
        3.0,
        [1.0, 0.0],
        Box::new(travel_of(sims.nth(3))),
    );
    let vacuum: fn(&serde_json::Value) -> bool =
        |s| s["outputs"]["digital"][0].as_bool().unwrap_or(false);
    let stands = [
        Stand {
            sim: sims.nth(0),
            origin: [0.0, 0.0],
            turn: 0.0,
            vacuum,
        },
        Stand {
            sim: sims.nth(1),
            origin: [300.0, 0.0],
            turn: 0.0,
            vacuum,
        },
    ];
    // The camera looks straight down at the parts' belt 450 mm before robot 0.
    let watched = [-450.0, PARTS_Y];
    let camera = Pinhole::looking_at(
        [800, 600],
        Pinhole::focal_for([800, 600], 300.0, 400.0),
        [watched[0], watched[1], world.top() + 400.0],
        [watched[0], watched[1], world.top()],
        [0.0, 1.0, 0.0],
    );
    let view = add_camera(&engine, "cell:line", "Line camera", &world, camera, |p| {
        if (p[1] - PARTS_Y).abs() <= 80.0 {
            BELT
        } else {
            TABLE
        }
    });
    let detector = start_stand_in_detector();
    let part = |id: u32, name: &str, class: i32| VisionPart {
        id,
        name: name.into(),
        finder: Finder::External { class },
        enabled: true,
        ..VisionPart::default()
    };
    let job = engine
        .vision_save_job(
            VisionJob {
                name: "Items".into(),
                camera: Some("cell:line".into()),
                belt: Some(Belt {
                    velocity: [PARTS_SPEED, 0.0],
                    encoder: Some(parts_encoder.clone()),
                    encoder_scale: 1.0,
                    ..Belt::default()
                }),
                detector: Some(Detector::External(ExternalDetector {
                    url: Some(format!("http://127.0.0.1:{detector}")),
                    timeout_ms: 2000,
                    ..ExternalDetector::default()
                })),
                parts: vec![part(1, "Good", 0), part(2, "Reject", 1)],
                output: JobOutput {
                    list: "Items".into(),
                    ..JobOutput::default()
                },
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("parts job made");
    // The cartons' places: no camera, only the belt, its encoder and the sensor the PLC
    // reads; a program puts each carton's places on the list.
    engine
        .vision_save_job(
            VisionJob {
                name: "Cartons".into(),
                belt: Some(Belt {
                    velocity: [CARTONS_SPEED, 0.0],
                    encoder: Some(cartons_encoder.clone()),
                    encoder_scale: 1.0,
                    sensor: Some(BeltSensor {
                        signal: format!("{plc}.Box"),
                        falling: false,
                        practice: None,
                    }),
                    ..Belt::default()
                }),
                output: JobOutput {
                    list: "Cartons".into(),
                    ..JobOutput::default()
                },
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("cartons job made");

    let fits = calibrate_along_belt(
        &engine,
        &job,
        "cell:line",
        &view,
        &world,
        &parts_conveyor,
        watched,
        &robots,
        &stands,
        &[450.0, 750.0],
        safe_z,
    )
    .await;
    assert_eq!(fits.len(), 2);

    // The detector sees what lies under the camera: one good part, one reject.
    world.add(
        0,
        Shape::Disc(24.0),
        RED,
        [watched[0] - 50.0, PARTS_Y - 20.0],
        0.0,
        true,
    );
    world.add(
        1,
        Shape::Bar(36.0, 14.0),
        BLUE,
        [watched[0] + 50.0, PARTS_Y + 25.0],
        30.0,
        true,
    );
    let frame = engine
        .vision_frame(
            &job.id,
            FrameOptions {
                detect: true,
                image: false,
                max_width: None,
            },
        )
        .await
        .expect("a picture");
    println!(
        "detector found {:?}, problem {:?}",
        frame
            .found
            .iter()
            .map(|f| (&f.name, f.x, f.y))
            .collect::<Vec<_>>(),
        frame.problem
    );
    assert_eq!(
        frame.found.len(),
        2,
        "{:?} {:?}",
        frame.found,
        frame.problem
    );
    world.parts.lock().unwrap().clear();

    // Production. The parts' belt runs at PARTS_SPEED, the cartons' at CARTONS_SPEED.
    let pick_z = world.top() - 0.5;
    let place_z = world.top() + 10.0;
    let goods = 12;
    let (grip_on, grip_off) = LINE_GRIP;
    // The cartons' places are claimed anywhere on the cartons' side: the app leaves out a
    // place the robot would not get to before it leaves its reach.
    let pack = |r: usize| {
        format!(
            r#"; robot {r}: good parts into cartons. Parts and the cartons' places are in its own
; coordinates: the camera is calibrated with it, and the cartons' list (in robot 0's
; coordinates) reaches it through the camera both robots are calibrated with.
G01 Z{safe_z} F600
WHILE #Packed0 + #Packed1 < {goods}
    claimObject("Items", #P{r}, "robot{r}", -130, 60, 30, 150, 1)
    IF #P{r}.Found == 1
        SYNC #P{r}.Belt AT #P{r}.Time
        G01 X[#P{r}.X] Y[#P{r}.Y] Z{safe_z}
        G01 Z{pick_z}
        {grip_on}
        G04 P80
        G01 Z{safe_z}
        SYNC OFF
        completeObject("Items", #P{r}.UID, "robot{r}")
        #Free{r} = 0
        WHILE #Free{r} == 0
            claimObject("Cartons", #S{r}, "robot{r}", -400, 400, -150, -30)
            IF #S{r}.Found == 1
                #Free{r} = 1
            ELSE
                delay(20)
            ENDIF
        ENDWHILE
        SYNC #S{r}.Belt AT #S{r}.Time
        G01 X[#S{r}.X] Y[#S{r}.Y] Z{safe_z}
        G01 Z{place_z}
        {grip_off}
        G04 P60
        G01 Z{safe_z}
        SYNC OFF
        completeObject("Cartons", #S{r}.UID, "robot{r}")
        #Packed{r} = #Packed{r} + 1
        {plc} Packed{r}=[#Packed{r}]
    ELSE
        delay(20)
    ENDIF
ENDWHILE
"#,
        )
    };
    // A carton's places as a tray taught with a carton whose front stands at the sensor.
    let tray = CARTON_PLACES
        .iter()
        .map(|along| {
            VarValue::Point3(Point3 {
                x: SENSOR_X - CARTON_LENGTH / 2.0 + along,
                y: CARTONS_Y,
                z: place_z,
                w: None,
                u: None,
                v: None,
            })
        })
        .collect();
    engine
        .set_var("#Box", VarValue::List(tray), false, CommandOrigin::Manual)
        .expect("the tray is kept");
    let places = format!(
        r#"; the app keeps each moment the sensor saw a carton: its places go on the list
updateTracking("Cartons")
#Boxes = 0
WHILE #Boxes < {CARTONS}
    waitSensor("Cartons", #Seen, 60000)
    IF #Seen.Found == 1
        addCarton("Cartons", #Seen, #Box)
        #Boxes = #Boxes + 1
        {plc} Cartons=[#Boxes]
    ENDIF
ENDWHILE
"#,
    );

    let done = Arc::new(AtomicBool::new(false));
    let physics = world.run(stands.to_vec(), done.clone());
    // The PLC's link reads it every 20 ms of real time, on a thread of its own, while
    // everything else here runs on tokio's paused clock, which jumps ahead whenever nothing
    // is busy. Left alone, 20 ms of real time could be 100 ms on that clock, and the program
    // would learn of a carton that much later on a fast computer than on a busy one. Each
    // millisecond of the paused clock is held here for a real one, so the clock never runs
    // ahead of the PLC: the cell sees it as it would at a real line.
    let pacer = {
        let done = done.clone();
        tokio::spawn(async move {
            while !done.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(1)).await;
                std::thread::sleep(Duration::from_millis(1));
            }
        })
    };
    // The sensor, and where each robot let go of what it held (world X, Y, cartons' travel).
    let lets_go = Arc::new(Mutex::new(Vec::<LetGo>::new()));
    let line_side = {
        let (done, bank, stands, lets_go) =
            (done.clone(), bank.clone(), stands.to_vec(), lets_go.clone());
        let travel = cartons_travel.clone();
        tokio::spawn(async move {
            let mut held = vec![false; stands.len()];
            while !done.load(Ordering::Relaxed) {
                let t = travel();
                let seen = (0..CARTONS).any(|k| {
                    let front = carton_middle(k, t) + CARTON_LENGTH / 2.0;
                    (front - CARTON_LENGTH..=front).contains(&SENSOR_X)
                });
                bank.set_discrete(0, seen);
                for (r, stand) in stands.iter().enumerate() {
                    let (tool, on) = stand.tool();
                    if held[r] && !on {
                        lets_go.lock().unwrap().push((r, [tool[0], tool[1]], t));
                    }
                    held[r] = on;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    };
    for line in ["M310 2", &format!("M311 {PARTS_SPEED}")] {
        send(&engine, &parts_conveyor, line).await;
    }
    for line in ["M310 2", &format!("M311 {CARTONS_SPEED}")] {
        send(&engine, &cartons_conveyor, line).await;
    }
    // Good parts and rejects come every 0.7 s: 12 good and 4 rejects, more than one robot
    // can take.
    let pattern = [0usize, 0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0];
    // With CELL_TRACE=<file>, the run is written down every 50 ms (for a replay to watch).
    let trace = std::env::var("CELL_TRACE").ok().map(|path| {
        let (world, stands, bank, done) =
            (world.clone(), stands.to_vec(), bank.clone(), done.clone());
        let travel = cartons_travel.clone();
        tokio::spawn(async move {
            let start = Instant::now();
            let mut frames = Vec::new();
            // For a part put down: how far the cartons' belt had run when it was.
            let mut put_at: Vec<Option<f64>> = Vec::new();
            while !done.load(Ordering::Relaxed) {
                let (t1, t2) = ((world.travel)(), travel());
                let parts: Vec<serde_json::Value> = world
                    .parts
                    .lock()
                    .unwrap()
                    .iter()
                    .enumerate()
                    .map(|(n, part)| {
                        if put_at.len() <= n {
                            put_at.push(None);
                        }
                        if part.placed.is_some() && put_at[n].is_none() {
                            put_at[n] = Some(t2);
                        }
                        let at = match (part.placed, put_at[n]) {
                            (Some(p), Some(then)) => [p[0] + t2 - then, p[1]],
                            _ => world.position(part, t1),
                        };
                        serde_json::json!({
                            "k": part.kind, "x": at[0], "y": at[1], "a": part.angle,
                            "held": part.held_by, "in": part.placed.is_some(),
                        })
                    })
                    .collect();
                let robots: Vec<serde_json::Value> = stands
                    .iter()
                    .map(|stand| {
                        let (tool, on) = stand.tool();
                        serde_json::json!([tool[0], tool[1], tool[2], on])
                    })
                    .collect();
                frames.push(serde_json::json!({
                    "t": (Instant::now() - start).as_secs_f64(), "belt1": t1, "belt2": t2,
                    "robots": robots, "parts": parts, "sensor": (0..CARTONS).any(|k| {
                        let front = carton_middle(k, t2) + CARTON_LENGTH / 2.0;
                        (front - CARTON_LENGTH..=front).contains(&SENSOR_X)
                    }),
                    "packed": [bank.holding(0), bank.holding(1)], "cartons": bank.holding(2),
                }));
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let trace = serde_json::json!({
                "partsY": PARTS_Y, "cartonsY": CARTONS_Y, "partsSpeed": PARTS_SPEED,
                "cartonsSpeed": CARTONS_SPEED, "cartonLength": CARTON_LENGTH,
                "cartonGap": CARTON_GAP, "places": CARTON_PLACES, "sensorX": SENSOR_X,
                "firstCarton": FIRST_CARTON, "cartonCount": CARTONS,
                "robots": stands.iter().map(|s| s.origin).collect::<Vec<_>>(), "reach": 220.0,
                "camera": { "x": -450.0, "y": PARTS_Y, "w": 300.0, "h": 225.0 },
                "frames": frames,
            });
            std::fs::write(&path, trace.to_string()).expect("trace written");
        })
    });
    let feeder = {
        let world = world.clone();
        tokio::spawn(async move {
            for (n, kind) in pattern.iter().copied().enumerate() {
                let across = 35.0 * ((n as f64) * 2.39).sin();
                let (shape, colour) = if kind == 0 {
                    (Shape::Disc(24.0), RED)
                } else {
                    (Shape::Bar(36.0, 14.0), BLUE)
                };
                world.add(
                    kind,
                    shape,
                    colour,
                    [-720.0, PARTS_Y + across],
                    17.0 * n as f64,
                    true,
                );
                tokio::time::sleep(Duration::from_millis(700)).await;
            }
        })
    };
    let look = start(
        &engine,
        "Look",
        "LABEL LOOK\ncaptureAndDetect(\"Items\")\ndelay(100)\nJUMP LOOK\n",
        None,
    );
    // Both counts start at 0 before either robot reads them (variables are the cell's).
    let setup = start(&engine, "Setup", "#Packed0 = 0\n#Packed1 = 0\n", None);
    ended(&engine, &[&setup], 5).await;
    let sensor = start(&engine, "Cartons", &places, None);
    let programs = [
        start(&engine, "Robot 0", &pack(0), Some(&robots[0])),
        start(&engine, "Robot 1", &pack(1), Some(&robots[1])),
    ];
    let workers = ended(&engine, &[&programs[0], &programs[1]], 180).await;
    engine.stop_program(&look).await.expect("the pictures stop");
    engine
        .stop_program(&sensor)
        .await
        .expect("the sensor program stops");
    feeder.await.unwrap();
    done.store(true, Ordering::Relaxed);
    coupled.store(false, Ordering::Relaxed);
    physics.await.unwrap();
    line_side.await.unwrap();
    pacer.await.unwrap();
    if let Some(trace) = trace {
        trace.await.unwrap();
    }
    for c in couplings {
        c.await.unwrap();
    }
    for worker in &workers {
        assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    }

    // Every good part was taken once, near its centre; no reject was touched.
    let grabs = world.grabs();
    println!("grabs {grabs:.3?}");
    assert!(
        world.misses.lock().unwrap().is_empty(),
        "{:?}",
        world.misses.lock().unwrap()
    );
    assert_eq!(grabs.len(), goods);
    let worst_pick = grabs.iter().map(|g| g.off_mm).fold(0.0, f64::max);
    for part in world.parts.lock().unwrap().iter() {
        if part.kind == 1 {
            assert!(
                part.placed.is_none() && part.held_by.is_none(),
                "a reject was taken: {part:?}"
            );
        }
    }
    // Every part went into a place of a carton, each place got one part.
    let lets_go = lets_go.lock().unwrap().clone();
    assert_eq!(lets_go.len(), goods, "{lets_go:?}");
    let mut filled = Vec::new();
    let mut worst_place: f64 = 0.0;
    for (r, at, travel) in &lets_go {
        let k = (0..CARTONS)
            .min_by(|a, b| {
                (carton_middle(*a, *travel) - at[0])
                    .abs()
                    .total_cmp(&(carton_middle(*b, *travel) - at[0]).abs())
            })
            .unwrap();
        let along = at[0] - carton_middle(k, *travel);
        let (j, place) = CARTON_PLACES
            .iter()
            .enumerate()
            .min_by(|a, b| (along - a.1).abs().total_cmp(&(along - b.1).abs()))
            .unwrap();
        let off = (along - place).hypot(at[1] - CARTONS_Y);
        println!("robot {r} put a part in carton {k} place {j}, {off:.2} mm off");
        worst_place = worst_place.max(off);
        filled.push((k, j));
    }
    let all = filled.len();
    filled.sort_unstable();
    filled.dedup();
    assert_eq!(filled.len(), all, "a place got two parts");
    println!("worst pick {worst_pick:.3} mm, worst place {worst_place:.3} mm");
    assert!(
        worst_pick < 2.0,
        "a part was taken {worst_pick:.2} mm off its centre"
    );
    // The app reads the PLC every 20 ms and keeps the middle of that time as the moment
    // the sensor switched: at most 10 ms, 1.2 mm of belt, either way.
    assert!(
        worst_place < 1.5,
        "a part was put {worst_place:.2} mm off its place"
    );
    // The list counted the cartons: those filled, and none gone with a place empty while
    // parts were still to come.
    let cartons = match engine.get_var("Cartons").expect("the cartons' list").value {
        VarValue::Map(list) => list.get("Cartons").cloned(),
        _ => None,
    };
    println!("cartons {cartons:?}");
    let Some(VarValue::Map(cartons)) = cartons else {
        panic!("the list counts its cartons");
    };
    let n = |k: &str| cartons.get(k).and_then(VarValue::as_number).unwrap_or(-1.0);
    assert!(n("Seen") >= (goods / 2) as f64);
    assert_eq!(n("Seen"), n("Full") + n("Short") + n("Open"));
    // Parts come slower than places: a carton the robots filled is counted full, and the
    // others that left told as short.
    let both = (0..CARTONS)
        .filter(|k| filled.iter().filter(|(c, _)| c == k).count() == CARTON_PLACES.len())
        .count();
    assert_eq!(
        n("Full"),
        both as f64,
        "the cartons filled are counted full"
    );
    assert!(
        n("Short") > 0.0,
        "cartons that left with an empty place are told"
    );
    // The PLC was told: what each robot packed, and how many cartons came.
    let packed = [bank.holding(0), bank.holding(1)];
    println!("PLC: packed {packed:?}, cartons {}", bank.holding(2));
    assert_eq!(packed[0] + packed[1], goods as u16);
    assert!(
        packed[0] > 0 && packed[1] > 0,
        "both robots packed: {packed:?}"
    );
    assert!(bank.holding(2) >= (goods / 2) as u16);

    // What the 3D view draws: the cartons ride on with their filled places, and each robot
    // sees them in its own coordinates (robot 1 stands 300 mm further along X).
    let seen = |robot: &str| {
        engine
            .tracked_objects(Some(robot))
            .into_iter()
            .find(|l| l.list == "Cartons")
            .expect("the cartons' list")
    };
    let (first, second) = (seen(&robots[0]), seen(&robots[1]));
    assert!(!first.camera && second.camera == first.camera);
    assert!((first.direction[0] - 1.0).abs() < 1e-3 && first.direction[1].abs() < 1e-3);
    assert_eq!(first.objects.len(), second.objects.len());
    let filled = first.objects.iter().filter(|o| o.state == "PICKED").count();
    assert!(filled >= goods, "{filled} places filled");
    for (a, b) in first.objects.iter().zip(&second.objects) {
        assert_eq!(a.uid, b.uid);
        assert!(
            (a.x - 300.0 - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0,
            "{a:?} {b:?}"
        );
    }
    let parts = engine
        .tracked_objects(Some(&robots[0]))
        .into_iter()
        .find(|l| l.job.as_deref() == Some(job.name.as_str()))
        .expect("the parts' list");
    assert!(parts.camera);
    drop(server);
    engine.shutdown().await;
}
