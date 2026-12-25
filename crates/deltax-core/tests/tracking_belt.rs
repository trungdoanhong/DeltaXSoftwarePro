//! Tracking commands, measured on simulators: one program takes the pictures, the others
//! (one per robot) claim parts from the same table and pick them off the practice belt.
//! Every millisecond each simulated robot's tool is compared with where the parts really
//! are; at the bottom of a pick it must be over one, and no part is picked twice.
//!
//! The programs of Delta X Software 2 (`fixtures/gscript/legacy-examples`) run as they were
//! written, with only the values a user sets for their own cell (heights, speeds, areas,
//! kinds) put in.
//!
//! The engine, the vision job, the robot protocol and the simulators are the real ones;
//! time is tokio's paused clock, which the simulators and the belt both run on.

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

/// Largest distance (mm) between the tool and the part it picks, while it follows it.
const TOLERANCE_MM: f64 = 0.3;
/// Travel height and height of the parts for the simulated Delta X 3, mm.
const SAFE_Z: f64 = -344.0;
const PART_Z: f64 = -387.0;

struct KeepSims(Mutex<Vec<Simulator>>);

#[async_trait]
impl LinkOpener for KeepSims {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        let LinkConfig::Simulated { model } = config else {
            return Err(Error::unsupported("only simulators here"));
        };
        let sim = Simulator::spawn(model, SimOptions::default())?;
        let link = sim.connect();
        self.0.lock().unwrap().push(sim);
        Ok(link)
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

fn legacy(path: &str) -> String {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/gscript/legacy-examples/"
    );
    std::fs::read_to_string(format!("{dir}{path}"))
        .unwrap_or_else(|e| panic!("legacy example {path}: {e}"))
}

/// `source` with each `from` (it must be there, once) changed to `to`: the values a user
/// sets for their own cell.
fn with_values(source: &str, values: &[(&str, &str)]) -> String {
    let mut text = source.to_string();
    for (from, to) in values {
        assert_eq!(
            text.matches(from).count(),
            1,
            "`{from}` once in the program"
        );
        text = text.replace(from, to);
    }
    text
}

/// A variable as a program reads it: `P.Found` is the field `Found` of the result `P`.
fn value(engine: &Engine, name: &str) -> VarValue {
    let words: Vec<&str> = name.split('.').collect();
    for stored in (1..=words.len()).rev() {
        let Ok(entry) = engine.get_var(&words[..stored].join(".")) else {
            continue;
        };
        let mut value = entry.value;
        for field in &words[stored..] {
            value = match value {
                VarValue::Map(mut map) => map
                    .remove(*field)
                    .unwrap_or_else(|| panic!("variable {name}: no field {field}")),
                other => panic!("variable {name}: {other:?} has no field {field}"),
            };
        }
        return value;
    }
    panic!("variable {name} exists")
}

fn number(engine: &Engine, name: &str) -> f64 {
    value(engine, name)
        .as_number()
        .unwrap_or_else(|| panic!("variable {name} is a number"))
}

fn text(engine: &Engine, name: &str) -> String {
    match value(engine, name) {
        VarValue::Text(text) => text,
        other => panic!("variable {name} is text, not {other:?}"),
    }
}

fn start(engine: &Engine, name: &str, source: String, device: Option<&DeviceInfo>) -> String {
    let program = engine
        .create_program(name, Some(source), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: device.map(|d| d.config.id.clone()),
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
    let real_deadline = std::time::Instant::now() + Duration::from_secs(90);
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

async fn run_to_end(engine: &Engine, name: &str, source: &str) -> WorkerInfo {
    let id = start(engine, name, source.to_string(), None);
    ended(engine, &[&id], 60).await.remove(0)
}

/// One stay of a tool at the height of the parts.
#[derive(Clone, Copy, Debug)]
struct Pick {
    /// The part under the tool (its number on the practice belt).
    part: u64,
    /// How far the tool was from it when it got there, mm.
    arrival: f64,
    /// The furthest it was from it while it stayed down, mm.
    worst: f64,
}

/// What a watcher noted each millisecond: the tool's height, the part nearest to it and how
/// far that is.
type Samples = Arc<Mutex<Vec<(f64, u64, f64)>>>;

/// Watches simulated robots: where each tool is against the parts on the belt.
struct Watch {
    done: Arc<AtomicBool>,
    samples: Vec<Samples>,
    task: tokio::task::JoinHandle<()>,
}

impl Watch {
    /// `robots`: each simulator, and where its origin lies in the belt's coordinates.
    fn start(engine: &Arc<Engine>, robots: Vec<(Simulator, [f64; 2])>) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let samples: Vec<_> = robots
            .iter()
            .map(|_| Arc::new(Mutex::new(Vec::new())))
            .collect();
        let task = {
            let (done, samples, engine) = (done.clone(), samples.clone(), engine.clone());
            tokio::spawn(async move {
                while !done.load(Ordering::Relaxed) {
                    let parts = engine.practice_belt_parts(Instant::now());
                    for ((sim, origin), samples) in robots.iter().zip(&samples) {
                        let snap = sim.snapshot();
                        let p = &snap["position"];
                        let at = |k: &str| p[k].as_f64().unwrap_or(f64::NAN);
                        let (x, y, z) = (at("x") + origin[0], at("y") + origin[1], at("z"));
                        let nearest = parts
                            .iter()
                            .map(|part| (part.index, (part.item.x - x).hypot(part.item.y - y)))
                            .min_by(|a, b| a.1.total_cmp(&b.1));
                        if let Some((index, distance)) = nearest {
                            samples.lock().unwrap().push((z, index, distance));
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
        };
        Self {
            done,
            samples,
            task,
        }
    }

    /// The picks of each robot, in order.
    async fn picks(self, part_z: f64) -> Vec<Vec<Pick>> {
        self.done.store(true, Ordering::Relaxed);
        self.task.await.expect("watcher");
        self.samples
            .iter()
            .map(|samples| {
                let mut picks: Vec<Pick> = Vec::new();
                let mut low = false;
                for &(z, part, distance) in samples.lock().unwrap().iter() {
                    let bottom = z <= part_z + 0.05;
                    if bottom && !low {
                        picks.push(Pick {
                            part,
                            arrival: distance,
                            worst: distance,
                        });
                    } else if bottom {
                        let last = picks.last_mut().expect("a pick is open");
                        last.worst = last.worst.max(distance);
                    }
                    low = bottom;
                }
                picks
            })
            .collect()
    }
}

fn no_part_twice(picks: &[Vec<Pick>]) {
    let mut parts: Vec<u64> = picks.iter().flatten().map(|p| p.part).collect();
    let all = parts.len();
    parts.sort_unstable();
    parts.dedup();
    assert_eq!(parts.len(), all, "a part was picked twice: {picks:?}");
}

/// The loop of the one program that takes the pictures.
const LOOK: &str = "LABEL LOOK\ncaptureAndDetect(\"Belt practice\")\ndelay(80)\nJUMP LOOK\n";

/// A robot's program: claim a part, follow it down from where it is now, say it was picked.
/// `shift` is where the robot's origin lies along the belt, in the belt's coordinates.
fn claim_and_pick(n: usize, shift: f64, parts: usize) -> String {
    format!(
        r#"; robot {n}: its origin is {shift} mm along the belt
G28
G01 Z{SAFE_Z} F200
#Picked{n} = 0
#Asked{n} = 0
WHILE #Picked{n} < {parts}
    claimObject("Belt practice", #P{n}, "robot{n}", -50, 40, -70, 70)
    #Asked{n} = #Asked{n} + 1
    IF #P{n}.Found == 1
        SYNC #P{n}.Belt AT #P{n}.Time
        G01 X[#P{n}.X - {shift}] Y[#P{n}.Y] Z{SAFE_Z} F200
        G01 Z{PART_Z}
        M03 D4
        G04 P100
        G01 Z{SAFE_Z}
        SYNC OFF
        completeObject("Belt practice", #P{n}.UID, "robot{n}")
        G01 X0 Y-100 F200
        M05
        G04 P1500
        #Picked{n} = #Picked{n} + 1
    ELSE
        delay(20)
    ENDIF
ENDWHILE
"#
    )
}

/// Two robots over one belt, both asking for whatever part is in the same area: each part
/// goes to one of them only, and each tool is over its part at the bottom.
#[tokio::test(start_paused = true)]
async fn two_robots_share_the_parts_of_one_belt() {
    let (_dir, sims, engine) = engine_with_sims().await;
    let job = engine
        .vision_practice(true, CommandOrigin::Manual)
        .expect("belt practice job");
    assert!(job.belt.is_some());
    let mut robots = Vec::new();
    for _ in 0..2 {
        robots.push(
            engine
                .start_demo(Some("delta-x-3".into()), CommandOrigin::Manual)
                .await
                .expect("robot connects"),
        );
    }
    // The second robot stands 30 mm further along the belt.
    let shifts = [0.0, 30.0];
    let watched = {
        let sims = sims.0.lock().unwrap();
        vec![
            (sims[0].clone(), [shifts[0], 0.0]),
            (sims[1].clone(), [shifts[1], 0.0]),
        ]
    };
    for (n, shift) in shifts.iter().enumerate() {
        let checked = engine.gscript_validate(&claim_and_pick(n, *shift, 3));
        assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    }
    let checked = engine.gscript_validate(LOOK);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);

    let watch = Watch::start(&engine, watched);
    let look = start(&engine, "Look", LOOK.to_string(), None);
    let programs: Vec<String> = shifts
        .iter()
        .enumerate()
        .map(|(n, shift)| {
            start(
                &engine,
                &format!("Robot {n}"),
                claim_and_pick(n, *shift, 3),
                Some(&robots[n]),
            )
        })
        .collect();
    let ids: Vec<&str> = programs.iter().map(String::as_str).collect();
    for worker in ended(&engine, &ids, 120).await {
        assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    }

    // The table as programs read it, while the pictures still come.
    assert_eq!(text(&engine, "Tracking.0.State"), "READY");
    assert_eq!(text(&engine, "Tracking.0.Job"), "Belt practice");
    assert!(number(&engine, "Tracking.0.LastCommittedFrameId") > 10.0);
    assert!(number(&engine, "BeltParts.Count") >= 1.0);
    engine.stop_program(&look).await.expect("the pictures stop");

    let picks = watch.picks(PART_Z).await;
    println!("picks {picks:.3?}");
    assert_eq!(picks[0].len(), 3, "{picks:?}");
    assert_eq!(picks[1].len(), 3, "{picks:?}");
    no_part_twice(&picks);
    let worst = picks.iter().flatten().map(|p| p.worst).fold(0.0, f64::max);
    assert!(
        worst < TOLERANCE_MM,
        "a tool was {worst:.3} mm from its part at the bottom"
    );
    // Both asked while the other held the part: someone was told there is nothing.
    assert!(number(&engine, "Asked0") + number(&engine, "Asked1") > 6.0);
    engine.shutdown().await;
}

/// The practice belt with a second job on it, and parts that all fail a check when asked.
async fn two_jobs(engine: &Engine, failing: bool) {
    // A fast belt: more parts in fewer pictures.
    let fast = CameraSettings {
        camera: vision::SIM_BELT_CAMERA.into(),
        sim_speed: Some(120.0),
        ..CameraSettings::default()
    };
    engine
        .vision_set_camera_settings(fast, CommandOrigin::Manual)
        .unwrap();
    let mut job = engine
        .vision_practice(true, CommandOrigin::Manual)
        .expect("belt practice job");
    if failing {
        for part in &mut job.parts {
            part.checks = vec![PartCheck {
                id: 1,
                name: "Long".into(),
                kind: CheckKind::Length,
                min: Some(900.0),
                max: None,
                enabled: true,
            }];
        }
        job = engine.vision_save_job(job, CommandOrigin::Manual).unwrap();
    }
    job.id = String::new();
    job.name = "Second".into();
    job.output.list = "SecondParts".into();
    engine.vision_save_job(job, CommandOrigin::Manual).unwrap();
}

/// A part that fails its check is not handed to a robot, unless the program asks for the
/// failed ones; and what a claim gives says everything `detect` says.
#[tokio::test(start_paused = true)]
async fn a_part_that_fails_its_check_rides_past_unless_asked_for() {
    let (_dir, _sims, engine) = engine_with_sims().await;
    two_jobs(&engine, true).await;
    let source = "#n = 0
WHILE #n < 15
    captureAndDetect(\"Belt practice\")
    claimObject(\"Belt practice\", #P, \"robot0\", -300, 300, -300, 300)
    IF #P.Found == 1 THEN #Handed = 1
    delay(50)
    #n = #n + 1
ENDWHILE
objectsInArea(\"Belt practice\", #Good, -300, 300, -300, 300)
objectsInArea(\"Belt practice\", #Failed, -300, 300, -300, 300, -1, \"failed\")
claimObject(\"Belt practice\", #P, \"robot0\", -300, 300, -300, 300, -1, 30000, \"failed\")
detect(\"Second\", \"Seen\")
";
    let checked = engine.gscript_validate(source);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    run_to_end(&engine, "Look and claim", source).await;
    assert!(engine.get_var("Handed").is_err(), "a failed part was given");
    assert_eq!(number(&engine, "Good.Count"), 0.0);
    assert!(number(&engine, "Failed.Count") >= 1.0);
    assert_eq!(number(&engine, "P.Found"), 1.0);
    assert_eq!(number(&engine, "P.Pass"), 0.0);
    assert_eq!(text(&engine, "P.Failed"), "Long");
    let (VarValue::Map(claimed), VarValue::Map(seen)) =
        (value(&engine, "P"), value(&engine, "VisionLists.Seen.0"))
    else {
        panic!("both are maps")
    };
    for field in seen.keys() {
        assert!(claimed.contains_key(field), "a claim does not say .{field}");
    }
    // Confidence means one thing: how sure the finder is.
    for part in [&seen, &claimed] {
        let sure = part["Confidence"].as_number().unwrap();
        assert!(sure > 0.5 && sure < 1.0, "{sure}");
    }

    // Another word is refused, saying which there are.
    let wrong = "claimObject(\"Belt practice\", #P, \"b\", 0, 1, 0, 1, -1, 30000, \"bad\")\n";
    let program = start(&engine, "Wrong", wrong.into(), None);
    let info = ended(&engine, &[&program], 10).await.remove(0);
    assert!(info
        .error
        .unwrap()
        .message
        .contains("\"failed\" or \"any\""));
    engine.shutdown().await;
}

/// Two jobs that watch one belt know its parts under two numbers: each part is still handed
/// out once, while a robot holds it and after it was picked.
#[tokio::test(start_paused = true)]
async fn two_jobs_on_one_belt_give_a_part_once() {
    let (_dir, _sims, engine) = engine_with_sims().await;
    two_jobs(&engine, false).await;
    // Robot 0 claims through one job, robot 1 through the other. `Travel` taken off X gives
    // a number that stays with the part.
    let mut events = engine.subscribe();
    run_to_end(
        &engine,
        "Two jobs",
        "#n = 0
WHILE #n < 50
    captureAndDetect(\"Belt practice\")
    captureAndDetect(\"Second\")
    claimObject(\"Belt practice\", #P, \"robot0\", -300, 300, -300, 300)
    claimObject(\"Second\", #Q, \"robot1\", -300, 300, -300, 300)
    IF #P.Found == 1
        logMessage(#P.X - #P.Travel)
        completeObject(\"Belt practice\", #P.UID, \"robot0\")
    ENDIF
    IF #Q.Found == 1
        logMessage(#Q.X - #Q.Travel)
        completeObject(\"Second\", #Q.UID, \"robot1\")
    ENDIF
    delay(50)
    #n = #n + 1
ENDWHILE
",
    )
    .await;
    let mut parts: Vec<f64> = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let CoreEvent::WorkerOutput { output } = event {
            parts.extend(output.text.trim().parse::<f64>().ok());
        }
    }
    assert!(parts.len() >= 4, "{parts:?}");
    for (i, a) in parts.iter().enumerate() {
        for b in &parts[i + 1..] {
            assert!((a - b).abs() > 5.0, "one part twice: {parts:?}");
        }
    }
    engine.shutdown().await;
}

/// Two robots on one camera, the second turned half round and 400 mm away: `readDetection`
/// gives the coordinates of the camera's first robot, as it always did, and with "own" those
/// of the robot the program moves; `waitForPart` then follows the part in them.
#[tokio::test(start_paused = true)]
async fn a_part_is_read_in_the_coordinates_of_the_robot_that_takes_it() {
    let (_dir, _sims, engine) = engine_with_sims().await;
    let job = engine
        .vision_practice(true, CommandOrigin::Manual)
        .expect("belt practice job");
    let camera = job.camera.clone().unwrap();
    let mut robots = Vec::new();
    for _ in 0..3 {
        let robot = engine
            .start_demo(Some("delta-x-3".into()), CommandOrigin::Manual)
            .await
            .expect("robot connects");
        robots.push(robot.config.id);
    }
    let setups = engine.vision_state().setups;
    let first = setups
        .iter()
        .find(|s| s.camera == camera)
        .map(|s| s.calibration.clone())
        .expect("the practice belt is calibrated");
    for (n, robot) in robots.iter().take(2).enumerate() {
        let mut calibration = Calibration {
            points: first.points.clone(),
            robot: Some(robot.clone()),
            image_size: first.image_size,
            // The first robot takes over the calibration that named none.
            revision: if n == 0 { first.revision } else { 0 },
            ..Calibration::default()
        };
        if n == 1 {
            for point in &mut calibration.points {
                point.robot = [400.0 - point.robot[0], -point.robot[1]];
            }
        }
        engine
            .vision_set_calibration(&camera, calibration, CommandOrigin::Manual)
            .expect("calibrated");
    }
    let source = "detect(\"Belt practice\", \"Seen\")
WHILE #VisionLists.Seen.Count == 0
    delay(100)
    detect(\"Belt practice\", \"Seen\")
ENDWHILE
readDetection(\"Seen\", 0, \"First\")
readDetection(\"Seen\", 0, \"Own\", \"own\")
#Seen0 = #VisionItems.Own.X
#From = #Seen0 - 20
waitForPart(\"Own\", \"X\", #From)
";
    let mine = |robot: usize| RunOptions {
        default_device: Some(robots[robot].clone()),
        from_line: None,
    };
    let run = |name: &str, robot: usize| {
        let program = engine
            .create_program(name, Some(source.into()), CommandOrigin::Manual)
            .unwrap();
        engine
            .run_program(&program.id, mine(robot), CommandOrigin::Manual)
            .unwrap();
        program.id
    };
    let second = run("Second", 1);
    let info = ended(&engine, &[&second], 60).await.remove(0);
    assert_eq!(info.state, WorkerState::Completed, "{:?}", info.error);
    let near = |a: f64, b: f64| assert!((a - b).abs() < 0.1, "{a} is not {b}");
    near(
        number(&engine, "Seen0"),
        400.0 - number(&engine, "VisionItems.First.X"),
    );
    // The belt runs along +X for the first robot, so along -X for the second.
    near(
        number(&engine, "VisionItems.Own.X"),
        number(&engine, "From"),
    );
    near(
        number(&engine, "VisionItems.Own.Y"),
        -number(&engine, "VisionItems.First.Y"),
    );
    let VarValue::Point3(belt) = value(&engine, "VisionItems.Own.Belt") else {
        panic!("a velocity")
    };
    assert!(belt.x < -1.0, "{belt:?}");
    assert_eq!(text(&engine, "VisionItems.Own.Robot"), robots[1]);
    assert_eq!(text(&engine, "VisionItems.First.Robot"), robots[0]);

    // The third robot was never calibrated: no wrong place, but the reason.
    let third = run("Third", 2);
    let info = ended(&engine, &[&third], 60).await.remove(0);
    let why = info.error.expect("stops").message;
    assert!(why.contains("is not calibrated with"), "{why}");
    engine.shutdown().await;
}

/// `multi-robot-sorting` of Delta X Software 2 on two Delta X 2: one program takes the
/// pictures, robot0 takes one kind and robot1 another, each through its own frame. Their
/// moves ending in `SYNC` are ordinary moves that meet the part.
#[tokio::test(start_paused = true)]
async fn the_old_sorting_programs_run_two_robots_on_one_belt() {
    let (_dir, sims, engine) = engine_with_sims().await;
    let job = engine
        .vision_practice(true, CommandOrigin::Manual)
        .expect("belt practice job");
    let kind = |name: &str| {
        job.parts
            .iter()
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("the job knows {name}"))
            .id
            .to_string()
    };
    let (red, blue) = (kind("Red disc"), kind("Blue bar"));
    let mut robots = Vec::new();
    for n in 0..2 {
        let robot = engine
            .start_demo(Some("delta-x-2".into()), CommandOrigin::Manual)
            .await
            .expect("robot connects");
        // The programs call them by these names.
        assert_eq!(robot.config.id, format!("robot{n}"));
        // They start "already homed", as their notes say.
        engine
            .device_action(&robot.config.id, DeviceAction::Home, CommandOrigin::Manual)
            .await
            .expect("homed");
        robots.push(robot);
    }
    // Robot 1 stands 30 mm further along the belt: its frame, from calibration.
    for (name, frame) in [
        ("0.ConveyorToRobot0", "1,0,0,1,0,0"),
        ("0.ConveyorToRobot1", "1,0,0,1,-30,0"),
    ] {
        engine
            .set_var(
                name,
                VarValue::Text(frame.into()),
                true,
                CommandOrigin::Manual,
            )
            .expect("frame saved");
    }
    let zone0 = format!("-50,40,-70,70,{red},30000");
    let zone1 = format!("-50,40,-70,70,{blue},30000");
    let robot0 = with_values(
        &legacy("multi-robot-sorting/10-robot0-type0.gcode"),
        &[
            ("#R0SafeZ = -260", "#R0SafeZ = -290"),
            ("#R0PickZ = -335", "#R0PickZ = -330"),
            ("#R0PlaceX = -180", "#R0PlaceX = -60"),
            ("#R0PlaceY = 40", "#R0PlaceY = -100"),
            ("#R0PlaceZ = -330", "#R0PlaceZ = -320"),
            ("#R0BeltVector = (0,200,0)", "#R0BeltVector = (30,0,0)"),
            ("-180,180,300,450,0,30000", &zone0),
        ],
    );
    let robot1 = with_values(
        &legacy("multi-robot-sorting/11-robot1-type1.gcode"),
        &[
            ("#R1SafeZ = -260", "#R1SafeZ = -290"),
            ("#R1PickZ = -335", "#R1PickZ = -330"),
            ("#R1PlaceX = 180", "#R1PlaceX = 60"),
            ("#R1PlaceY = 40", "#R1PlaceY = -100"),
            ("#R1PlaceZ = -330", "#R1PlaceZ = -320"),
            ("#R1BeltVector = (0,200,0)", "#R1BeltVector = (30,0,0)"),
            ("-180,180,600,750,1,30000", &zone1),
        ],
    );
    // A Delta X 2 does 800 mm/s at most.
    let (robot0, robot1) = (
        robot0.replace("F1200", "F600"),
        robot1.replace("F1200", "F600"),
    );
    // A picture every 100 ms instead of every 20: the test takes a fifth of the time.
    let look = with_values(
        &legacy("multi-robot-sorting/00-vision-tracking.gcode"),
        &[("M98 Pdelay(20)", "M98 Pdelay(100)")],
    );

    let watched = {
        let sims = sims.0.lock().unwrap();
        vec![
            (sims[0].clone(), [0.0, 0.0]),
            (sims[1].clone(), [30.0, 0.0]),
        ]
    };
    let watch = Watch::start(&engine, watched);
    let ids = [
        start(&engine, "00-vision-tracking", look, None),
        start(&engine, "10-robot0-type0", robot0, None),
        start(&engine, "11-robot1-type1", robot1, None),
    ];
    // The programs loop for ever: let the belt bring two parts of each kind past the
    // robots, then stop them.
    tokio::time::sleep(Duration::from_secs(20)).await;
    for worker in engine.list_workers() {
        assert!(
            worker.state.is_active(),
            "{} stopped by itself: {:?}",
            worker.program,
            worker.error
        );
    }
    engine.stop_all_programs().await;
    ended(
        &engine,
        &ids.iter().map(String::as_str).collect::<Vec<_>>(),
        10,
    )
    .await;

    let picks = watch.picks(-330.0).await;
    println!("picks {picks:.3?}");
    // The belt brings Red disc, Blue bar, Green disc, White block, again and again.
    assert!(picks[0].len() >= 2 && picks[1].len() >= 2, "{picks:?}");
    assert!(picks[0].iter().all(|p| p.part % 4 == 0), "{picks:?}");
    assert!(picks[1].iter().all(|p| p.part % 4 == 1), "{picks:?}");
    no_part_twice(&picks);
    // These programs stop over the part to grip it (the belt runs on under the tool):
    // what counts is where the tool is when it gets down.
    let worst = picks
        .iter()
        .flatten()
        .map(|p| p.arrival)
        .fold(0.0, f64::max);
    assert!(
        worst < TOLERANCE_MM,
        "a tool came down {worst:.3} mm from its part"
    );
    engine.shutdown().await;
}

/// `delta-x2-moving-pick` of Delta X Software 2 in its planning mode: it takes pictures
/// itself and reads the tracking list and its state variables.
#[tokio::test(start_paused = true)]
async fn the_old_moving_pick_program_reads_the_tracking_list() {
    let (_dir, _sims, engine) = engine_with_sims().await;
    let mut job = engine
        .vision_practice(true, CommandOrigin::Manual)
        .expect("belt practice job");
    // "Configure tracking0 and MovingParts first."
    job.output.list = "MovingParts".to_string();
    engine
        .vision_save_job(job, CommandOrigin::Manual)
        .expect("job saved");
    // The program wants one part alone on the belt: the first one, in the picture by now.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let source = legacy("vision-moving-pick/delta-x2-moving-pick.gcode");
    let worker = run_to_end(&engine, "moving-pick", &source).await;
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    assert_eq!(text(&engine, "MP.Result"), "PLAN_ONLY");
    assert_eq!(text(&engine, "MP.SampleStatus"), "FRESH");
    assert_eq!(number(&engine, "MP.Acquired"), 1.0);
    assert!(number(&engine, "MP.SeenUID") >= 1.0);
    // Where it saw the part is where the part was.
    let parts = engine.practice_belt_parts(Instant::now());
    let seen = [number(&engine, "MP.SeenX"), number(&engine, "MP.SeenY")];
    let off = (parts[0].item.x - seen[0]).hypot(parts[0].item.y - seen[1]);
    assert!(
        off < 1.0,
        "seen {seen:?}, the part is at {:?}",
        parts[0].item
    );
    engine.shutdown().await;
}

/// `track-list-pick-test` of Delta X Software 2: parts put into the list by hand are
/// claimed and completed one by one, without a camera.
#[tokio::test(start_paused = true)]
async fn the_old_list_test_takes_parts_added_by_hand() {
    let (_dir, _sims, engine) = engine_with_sims().await;
    let mut job = engine
        .vision_practice(false, CommandOrigin::Manual)
        .expect("practice job");
    // "Add 1 to 8 objects to tracking0 / PickTestParts".
    job.output.list = "PickTestParts".to_string();
    engine
        .vision_save_job(job, CommandOrigin::Manual)
        .expect("job saved");
    let added = "clearObjects(\"PickTestParts\")\n\
                 addObject(\"PickTestParts\", 0, 10, 20, -380, 20, 20, 0)\n\
                 addObject(\"PickTestParts\", 1, -30, 5, -380, 12, 32, 90)\n\
                 addObject(\"PickTestParts\", 0, 60, -40, -380, 20, 20, 0)\n";
    let worker = run_to_end(&engine, "add", added).await;
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    assert_eq!(number(&engine, "PickTestParts.Count"), 3.0);
    assert_eq!(text(&engine, "PickTestParts.0.State"), "CONFIRMED");

    let source = legacy("vision-moving-pick/track-list-pick-test.gcode");
    let worker = run_to_end(&engine, "list-pick", &source).await;
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    assert_eq!(number(&engine, "ListPick.Completed"), 3.0);
    assert_eq!(text(&engine, "ListPick.Target.Status"), "READY");
    // Parts that lie still leave the list once they are picked.
    assert_eq!(number(&engine, "PickTestParts.Count"), 0.0);
    engine.shutdown().await;
}

/// A list a program fills by hand, with no vision job behind it: two owners, the area
/// query, giving back, and what a program is told when it does something it may not.
#[tokio::test(start_paused = true)]
async fn a_list_made_by_hand_is_shared_like_a_belt() {
    let (_dir, _sims, engine) = engine_with_sims().await;
    let source = r#"clearObjects("Bin")
addObject("Bin", 0, 10, 20, -380, 20, 20, 0)
addObject("Bin", 1, -30, 5, -380, 12, 32, 90)
claimObject("Bin", #A, "left", -100, 100, -100, 100)
claimObject("Bin", #B, "right", -100, 100, -100, 100)
claimObject("Bin", #C, "third", -100, 100, -100, 100)
objectsInArea("Bin", #Free, -100, 100, -100, 100)
#Again = 0
claimObject("Bin", #A2, "left", -100, 100, -100, 100)
IF #A2.UID == #A.UID
    #Again = 1
ENDIF
setObjectOffset("Bin", #A.UID, "left", 1, 2, 3)
claimObject("Bin", #A3, "left", -100, 100, -100, 100)
releaseObject("Bin", #B.UID, "right")
objectsInArea("Bin", #Back, -100, 100, -100, 100)
completeObject("Bin", #A.UID, "left")
claimObject("Bin", #Kind1, "third", -100, 100, -100, 100, 1)
claimObject("Bin", #Kind0, "fourth", -100, 100, -100, 100, 0)
"#;
    let checked = engine.gscript_validate(source);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let worker = run_to_end(&engine, "bin", source).await;
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    let flag = |name: &str| value(&engine, name) == VarValue::Bool(true);
    // Two owners, two parts; the third owner gets nothing, and nothing is free.
    assert!(flag("A.Found") && flag("B.Found") && !flag("C.Found"));
    assert_ne!(number(&engine, "A.UID"), number(&engine, "B.UID"));
    assert_eq!(number(&engine, "C.UID"), -1.0);
    assert_eq!(text(&engine, "C.Status"), "READY");
    assert_eq!(number(&engine, "Free.Count"), 0.0);
    // Asking again gives the owner the part it holds; its offset moves the pick point.
    assert_eq!(number(&engine, "Again"), 1.0);
    let moved = [
        number(&engine, "A3.X") - number(&engine, "A.X"),
        number(&engine, "A3.Y") - number(&engine, "A.Y"),
        number(&engine, "A3.Z") - number(&engine, "A.Z"),
    ];
    assert_eq!(moved, [1.0, 2.0, 3.0]);
    assert_eq!(number(&engine, "A.Z"), -380.0);
    // The part given back is free again, and goes to whoever asks for its kind.
    assert_eq!(number(&engine, "Back.Count"), 1.0);
    assert_eq!(number(&engine, "Back.0.UID"), number(&engine, "B.UID"));
    assert!(flag("Kind1.Found") && !flag("Kind0.Found"));
    assert_eq!(number(&engine, "Kind1.Type"), 1.0);
    assert_eq!(number(&engine, "Kind1.A"), 90.0);
    // The picked part is out; the list shows the one that is left, held by "third".
    assert_eq!(number(&engine, "Bin.Count"), 1.0);
    assert_eq!(text(&engine, "Bin.0.State"), "CLAIMED");
    assert_eq!(text(&engine, "Bin.0.ClaimOwner"), "third");

    // Saying a part was picked that one does not hold stops the program, in plain words.
    let worker = run_to_end(
        &engine,
        "not mine",
        "completeObject(\"Bin\", 99, \"left\")\n",
    )
    .await;
    assert_eq!(worker.state, WorkerState::Failed, "{worker:?}");
    let message = worker.error.expect("why").message;
    assert!(message.contains("not held by \"left\""), "{message}");
    // So does a tracking that is not there.
    let worker = run_to_end(&engine, "no job", "captureAndDetect(3)\n").await;
    assert_eq!(worker.state, WorkerState::Failed, "{worker:?}");
    let message = worker.error.expect("why").message;
    assert!(message.contains("no vision job yet"), "{message}");
    engine.shutdown().await;
}

/// Parts are only handed out while the pictures come: a camera that stopped stops the
/// picking, and the program is told why.
#[tokio::test(start_paused = true)]
async fn nothing_is_claimed_from_pictures_that_stopped() {
    let (_dir, _sims, engine) = engine_with_sims().await;
    engine
        .vision_practice(true, CommandOrigin::Manual)
        .expect("belt practice job");
    tokio::time::sleep(Duration::from_secs(4)).await;
    let source = r#"claimObject(0, #Before, "robot0", -200, 200, -100, 100)
captureAndDetect(0)
delay(50)
captureAndDetect(0)
claimObject(0, #Fresh, "robot0", -200, 200, -100, 100)
releaseObject(0, #Fresh.UID, "robot0")
#SeenState = #BeltParts.0.State
delay(3000)
claimObject(0, #Late, "robot0", -200, 200, -100, 100)
#LateState = #Tracking.0.State
"#;
    let worker = run_to_end(&engine, "stale", source).await;
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    let flag = |name: &str| value(&engine, name) == VarValue::Bool(true);
    assert!(!flag("Before.Found"));
    assert_eq!(text(&engine, "Before.Status"), "VISION_NOT_READY");
    assert!(flag("Fresh.Found"));
    assert_eq!(text(&engine, "Fresh.Status"), "READY");
    assert_eq!(text(&engine, "SeenState"), "CONFIRMED");
    assert!(!flag("Late.Found"));
    assert_eq!(text(&engine, "Late.Status"), "VISION_STALE");
    assert_eq!(text(&engine, "LateState"), "VISION_STALE");
    engine.shutdown().await;
}

/// The programs the user guide shows for several robots and for the older form: the editor
/// must have nothing to say about them.
#[tokio::test(start_paused = true)]
async fn the_programs_in_the_guide_have_no_problems() {
    let (_dir, _sims, engine) = engine_with_sims().await;
    let guide = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/user-guide.md"
    ))
    .expect("the user guide");
    let from = guide
        .find("### Several robots on one belt")
        .expect("the section on several robots");
    let section = &guide[from..];
    let section = &section[..section.find("\n---\n").expect("the section's end")];
    // Every second piece between the fences is a block; those without a language are
    // programs (the external detector's sample is Python).
    let programs: Vec<&str> = section
        .split("```")
        .skip(1)
        .step_by(2)
        .filter(|block| block.starts_with('\n'))
        .collect();
    assert_eq!(
        programs.len(),
        4,
        "look, pick, the older form, and picking from a bin"
    );
    for program in programs {
        let found = engine.gscript_validate(program);
        let problems: Vec<_> = found
            .diagnostics
            .iter()
            .filter(|d| d.severity != Severity::Info)
            .collect();
        assert!(problems.is_empty(), "{program}\n{problems:?}");
    }
}
