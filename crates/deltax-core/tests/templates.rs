//! App templates end to end: what "New project" makes for each template, put into a new
//! project the way the wizard does it (the same engine calls, in the same order) and run
//! from the operator screen on simulated robots with the practice camera.
//!
//! The files in `fixtures/templates/` are the wizard's own plans (taught points, program,
//! operator screen) for Delta X 3 and Delta X S D600 / D800 in English; the UI's tests keep them equal to
//! what it writes (`src/features/templates/plan.test.ts`).
//!
//! A sampler watches the simulated robot every millisecond: where the tool is when the
//! vacuum comes on (a pick) and when it goes off (a place). Time is tokio's paused clock,
//! which the simulator, the practice belt and the pictures all run on.

mod common;

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

#[derive(Default)]
struct KeepSims {
    motion: Mutex<Vec<Simulator>>,
    io: Mutex<Option<Arc<dyn SimulatedDevice>>>,
}

#[async_trait]
impl LinkOpener for KeepSims {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        let LinkConfig::Simulated { model } = config else {
            return Err(Error::unsupported("only simulators here"));
        };
        if model == deltax_link::modbus::SIMULATED_MODEL {
            let link = deltax_link::modbus::open_simulated();
            *self.io.lock().unwrap() = link.simulated.clone();
            return Ok(link);
        }
        let sim = Simulator::spawn(model, SimOptions::default())?;
        let link = sim.connect();
        self.motion.lock().unwrap().push(sim);
        Ok(link)
    }
}

/// The plan the wizard saved for a template.
fn saved(template: &str) -> Value {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/templates/");
    let text = std::fs::read_to_string(format!("{dir}{template}.json"))
        .unwrap_or_else(|e| panic!("template {template}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("template {template}: {e}"))
}

fn text<'a>(value: &'a Value, what: &str) -> &'a str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("{what} is a text: {value}"))
}

/// A taught point of a plan.
fn point(plan: &Value, name: &str) -> Point3 {
    let var = plan["vars"]
        .as_array()
        .expect("vars")
        .iter()
        .find(|v| v["name"] == name)
        .unwrap_or_else(|| panic!("the plan teaches {name}"));
    match serde_json::from_value(var["value"].clone()).expect("a value") {
        VarValue::Point3(p) => p,
        other => panic!("{name} is a point, not {other:?}"),
    }
}

/// One switch of the vacuum: on (a pick) or off (a place), and where the tool was.
#[derive(Clone, Copy, Debug)]
struct ToolEvent {
    on: bool,
    x: f64,
    y: f64,
    z: f64,
    w: f64,
    /// On the practice belt: how far the nearest part was, and which one.
    belt: Option<(u64, f64)>,
    direction: Option<f64>,
    seconds: f64,
    outfeed: Option<(f64, bool)>,
}

/// A cell made from a template, with a simulated robot.
struct Cell {
    engine: Arc<Engine>,
    robot: DeviceId,
    program: ProgramId,
    /// The programs that run beside it (the line of a packing cell).
    more: Vec<ProgramId>,
    plan: Value,
    drive: Option<Simulator>,
    sims: Arc<KeepSims>,
    events: Arc<Mutex<Vec<ToolEvent>>>,
    /// The lowest the tool was seen between the parts' belt and the cartons (robot Y).
    crossing: Arc<Mutex<f64>>,
    done: Arc<AtomicBool>,
    sampler: Option<tokio::task::JoinHandle<()>>,
    _dir: tempfile::TempDir,
}

impl Cell {
    /// What `fillProject` of the wizard does, call by call.
    async fn make(template: &str) -> Cell {
        Self::from_plan(saved(template), "plan").await
    }

    async fn from_plan(saved: Value, variant: &str) -> Cell {
        let template = text(&saved["model"], "model");
        let plan = saved[variant].clone();
        let dir = tempfile::tempdir().expect("temp dir");
        let sims = Arc::new(KeepSims::default());
        std::fs::create_dir(dir.path().join("data")).unwrap();
        std::fs::write(
            dir.path().join("data/settings.json"),
            r#"{"safety":{"autoProbePorts":false}}"#,
        )
        .unwrap();
        let epoch = Instant::now();
        let engine = Engine::with_links(
            dir.path().join("data"),
            dir.path().join("projects"),
            sims.clone(),
        )
        .await
        .expect("engine starts");
        engine
            .new_project("Cell", None, manual())
            .await
            .expect("project made");

        let model = template.to_string();
        let robot = if let Some(profile) = saved["profile"].as_str() {
            let mut config = engine
                .quick_connect(
                    LinkConfig::Simulated { model },
                    Some(profile.into()),
                    manual(),
                )
                .await
                .expect("connect simulator")
                .config;
            config.options.extra_axes = saved["options"]["extraAxes"].as_u64().map(|n| n as u8);
            config.options.table_z = saved["options"]["tableZ"].as_f64();
            engine.update_device(config, manual()).unwrap()
        } else {
            engine
                .start_demo(Some(model), manual())
                .await
                .expect("robot connects")
        };
        assert_eq!(
            robot.config.id,
            text(&saved["robot"], "robot"),
            "the programs name the robot the simulator adds"
        );

        let mut camera = None;
        if let Some(practice) = saved["practice"].as_str() {
            let job = engine
                .vision_practice(practice == "belt", manual())
                .expect("practice job");
            let job = if saved["camera"].is_object() {
                engine
                    .vision_set_camera_settings(
                        serde_json::from_value(saved["camera"].clone()).unwrap(),
                        manual(),
                    )
                    .unwrap();
                let mut job = job;
                if variant == "site" || variant == "direct" {
                    job.name = "Belt".into();
                }
                job.belt.as_mut().unwrap().velocity = [saved["infeed"].as_f64().unwrap(), 0.];
                job.parts.retain(|p| p.name == "Blue bar");
                let pouch = &mut job.parts[0];
                if saved["edges"] == true {
                    pouch.shape = PartShape::Any;
                    pouch.name = "Pouch".into();
                } else {
                    pouch.shape = PartShape::Marked;
                    pouch.name = "Marked pouch".into();
                }
                pouch.tolerance = 0.12;
                let l = saved["bag"].as_f64().unwrap();
                pouch.length = l * 4.;
                pouch.width = l * 2.;
                pouch.size_mm = Some([l / 2., l]);
                engine.vision_save_job(job, manual()).unwrap()
            } else {
                job
            };
            // The wizard reads the job's name, list and kinds from the job itself: the saved
            // plan must be written for the job the core really makes.
            let source = text(&plan["program"]["source"], "source");
            let tracked = format!("claimObject(\"{}\", ", job.name);
            assert!(
                source.contains(&format!(
                    "detect(\"{}\", \"{}\")",
                    job.name, job.output.list
                )) || source.contains(&tracked),
                "the program reads the job the core makes"
            );
            let kinds: Vec<(u64, String)> = saved["kinds"]
                .as_array()
                .expect("kinds")
                .iter()
                .map(|k| {
                    (
                        k["type"].as_u64().expect("type"),
                        text(&k["name"], "kind").to_string(),
                    )
                })
                .collect();
            if practice == "table" {
                let taught: Vec<(u64, String)> = job
                    .parts
                    .iter()
                    .map(|p| (u64::from(p.id), p.name.clone()))
                    .collect();
                assert_eq!(kinds, taught);
            }
            camera = Some(job.id);
        }

        // The cartons' belt of a packing cell: a simulated I/O module with the sensor, and
        // the job its places go on.
        if let Some(cartons) = plan["cartons"].as_object() {
            let io = engine
                .start_demo(Some("modbus-io".into()), manual())
                .await
                .expect("I/O module connects")
                .config
                .id;
            let conveyor = if plan["indexing"]["drive"] == "practice" {
                let id = engine
                    .start_demo(Some("x-conveyor".into()), manual())
                    .await
                    .unwrap()
                    .config
                    .id;
                assert_eq!(plan["indexing"]["conveyor"], id);
                assert_eq!(plan["indexing"]["io"], io);
                Some(id)
            } else {
                None
            };
            let signal = text(&cartons["signal"], "signal");
            engine
                .set_device_signals(
                    &io,
                    SignalTable {
                        poll_ms: 20,
                        low_word_first: false,
                        signals: vec![SignalDef {
                            name: signal.to_string(),
                            area: SignalArea::DiscreteInput,
                            address: cartons["input"].as_u64().expect("input") as u16,
                            data: SignalData::U16,
                            scale: None,
                        }],
                    },
                    manual(),
                )
                .await
                .expect("signals saved");
            let number = |k: &str| cartons[k].as_f64().unwrap_or_else(|| panic!("{k}"));
            engine
                .vision_save_job(
                    VisionJob {
                        name: text(&cartons["job"], "job").to_string(),
                        belt: Some(Belt {
                            velocity: [number("speed"), 0.0],
                            conveyor,
                            encoder_scale: 1.0,
                            sensor: Some(BeltSensor {
                                signal: format!("{io}.{signal}"),
                                falling: false,
                                practice: Some(SensorPractice {
                                    every_mm: number("every"),
                                    length_mm: number("length"),
                                }),
                            }),
                            ..Belt::default()
                        }),
                        output: JobOutput {
                            list: text(&cartons["list"], "list").to_string(),
                            order: PickOrder::FirstToLeave,
                            ..JobOutput::default()
                        },
                        ..VisionJob::default()
                    },
                    manual(),
                )
                .expect("cartons job made");
        }

        for var in plan["vars"].as_array().expect("vars") {
            let value: VarValue = serde_json::from_value(var["value"].clone()).expect("a value");
            engine
                .set_var(
                    text(&var["name"], "name"),
                    value,
                    var["persistent"].as_bool().expect("persistent"),
                    manual(),
                )
                .expect("variable saved");
        }

        let source = text(&plan["program"]["source"], "source");
        let checked = engine.gscript_validate(source);
        assert!(
            checked.diagnostics.is_empty(),
            "{template}: {:?}",
            checked.diagnostics
        );
        let program = engine
            .create_program(
                text(&plan["program"]["name"], "name"),
                Some(source.to_string()),
                manual(),
            )
            .expect("program saved");
        engine
            .set_program_device(&program.id, Some(robot.config.id.clone()), manual())
            .expect("device chosen");
        let mut more = Vec::new();
        for other in plan["more"].as_array().expect("more") {
            let source = text(&other["source"], "source");
            let checked = engine.gscript_validate(source);
            assert!(
                checked.diagnostics.is_empty(),
                "{template}: {:?}",
                checked.diagnostics
            );
            more.push(
                engine
                    .create_program(
                        text(&other["name"], "name"),
                        Some(source.to_string()),
                        manual(),
                    )
                    .expect("program saved")
                    .id,
            );
        }
        let programs: Vec<ProgramId> = std::iter::once(program.id.clone())
            .chain(more.iter().cloned())
            .collect();
        engine
            .set_project_start_list(programs.clone(), manual())
            .expect("start list");

        let mut setup = engine.operator_setup();
        setup.products = vec![OperatorProduct {
            id: String::new(),
            name: text(&plan["operator"]["product"], "product").to_string(),
            programs,
            ..OperatorProduct::default()
        }];
        setup.product = None;
        setup.values = serde_json::from_value(plan["operator"]["values"].clone()).expect("values");
        setup.inputs = serde_json::from_value(plan["operator"]["inputs"].clone()).expect("inputs");
        setup.camera = camera;
        let setup = engine
            .set_operator_setup(setup, manual())
            .expect("operator setup");
        let product = setup.products[0].id.clone();
        if setup.product.as_deref() != Some(&product) {
            engine
                .operator_select_product(&product, manual())
                .expect("product chosen");
        }
        let mut production = engine.production_setup();
        production.count_var = Some(text(&plan["countVar"], "countVar").to_string());
        engine
            .set_production_setup(production, manual())
            .expect("production setup");

        // Watch the tool.
        let sim = sims.motion.lock().unwrap()[0].clone();
        let drive = sims.motion.lock().unwrap().get(1).cloned();
        let events = Arc::new(Mutex::new(Vec::new()));
        let crossing = Arc::new(Mutex::new(f64::INFINITY));
        let done = Arc::new(AtomicBool::new(false));
        let on_belt = saved["practice"] == "belt";
        let sampler = {
            let drive = drive.clone();
            let crossing = crossing.clone();
            let (events, done, engine) = (events.clone(), done.clone(), engine.clone());
            tokio::spawn(async move {
                let mut was_on = false;
                while !done.load(Ordering::Relaxed) {
                    let snap = sim.snapshot();
                    let axis = |k: &str| snap["position"][k].as_f64();
                    if let (Some(y), Some(z)) = (axis("y"), axis("z")) {
                        if (-95.0..-75.0).contains(&y) {
                            let mut lowest = crossing.lock().unwrap();
                            *lowest = lowest.min(z);
                        }
                    }
                    let on = snap["outputs"]["tool"]
                        .as_bool()
                        .or_else(|| snap["outputs"]["digital"][0].as_bool())
                        .unwrap_or(false);
                    if on != was_on {
                        let at = |k: &str| snap["position"][k].as_f64().unwrap_or(f64::NAN);
                        let (x, y, z) = (at("x"), at("y"), at("z"));
                        let belt = on_belt
                            .then(|| {
                                engine
                                    .practice_belt_parts(Instant::now())
                                    .iter()
                                    .map(|p| {
                                        (p.index, (p.item.x - x).hypot(p.item.y - y), p.item.angle)
                                    })
                                    .min_by(|a, b| a.1.total_cmp(&b.1))
                            })
                            .flatten();
                        events.lock().unwrap().push(ToolEvent {
                            on,
                            x,
                            y,
                            z,
                            w: at("w"),
                            belt: belt.map(|b| (b.0, b.1)),
                            direction: belt.map(|b| b.2),
                            seconds: epoch.elapsed().as_secs_f64(),
                            outfeed: drive.as_ref().map(|d| {
                                let v = d.snapshot();
                                (
                                    v["position"].as_f64().unwrap(),
                                    v["moving"].as_bool().unwrap(),
                                )
                            }),
                        });
                        was_on = on;
                    }
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
        };

        Cell {
            engine,
            robot: robot.config.id,
            program: program.id,
            more,
            plan,
            drive,
            sims,
            events,
            crossing,
            done,
            sampler: Some(sampler),
            _dir: dir,
        }
    }

    fn number(&self, name: &str) -> f64 {
        self.engine
            .get_var(name)
            .ok()
            .and_then(|v| v.value.as_number())
            .unwrap_or(0.0)
    }

    /// What the operator does: Home, then Run.
    async fn home_and_run(&self) {
        self.engine
            .device_action(&self.robot, DeviceAction::Home, manual())
            .await
            .expect("homes");
        let started = self.engine.operator_run(manual()).await.expect("runs");
        assert_eq!(started.len(), 1 + self.more.len());
        assert_eq!(started[0].program, self.program);
    }

    /// Wait until `ready`, in simulated time; the program must still be running unless
    /// `ready` says otherwise.
    async fn wait(&self, what: &str, secs: u64, mut ready: impl FnMut(&Cell) -> bool) {
        let start = Instant::now();
        let deadline = start + Duration::from_secs(secs);
        // The PLC-paced clock can run much slower than wall time on a VM.
        // Bound each simulated second in real time, not the entire program.
        let mut progress = start;
        let mut last_progress = std::time::Instant::now();
        while !ready(self) {
            let failed = self.engine.list_workers().into_iter().find(|w| {
                (w.program == self.program || self.more.contains(&w.program)) && w.error.is_some()
            });
            assert!(failed.is_none(), "the program failed: {failed:?}");
            let now = Instant::now();
            assert!(now < deadline, "timed out waiting for {what}");
            assert!(
                last_progress.elapsed() < Duration::from_secs(90),
                "simulation stalled after {:?} waiting for {what}",
                now - start
            );
            if now - progress >= Duration::from_secs(1) {
                progress = now;
                last_progress = std::time::Instant::now();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Stop on the operator screen, then the events seen so far as (pick, place) pairs.
    async fn stop(&mut self) -> Vec<(ToolEvent, ToolEvent)> {
        if self.worker().is_some_and(|w| w.state.is_active()) {
            self.engine.operator_stop(manual()).await.expect("stops");
        }
        self.wait("the program to end", 30, |cell| {
            cell.worker()
                .is_some_and(|w| !w.state.is_active() && w.finished_at.is_some())
        })
        .await;
        self.done.store(true, Ordering::Relaxed);
        if let Some(sampler) = self.sampler.take() {
            sampler.await.expect("sampler");
        }
        let events = self.events.lock().unwrap().clone();
        let mut pairs = Vec::new();
        let mut picked: Option<ToolEvent> = None;
        for event in events {
            match (event.on, picked) {
                (true, None) => picked = Some(event),
                (false, Some(pick)) => {
                    pairs.push((pick, event));
                    picked = None;
                }
                // Stop switches the vacuum off wherever the tool is.
                _ => {}
            }
        }
        pairs
    }

    fn worker(&self) -> Option<WorkerInfo> {
        self.engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == self.program)
    }

    /// The one run in the journal, once it has its end.
    async fn journal(&self) -> ProductionRun {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let report = self.engine.production_report(0, u64::MAX);
            assert_eq!(report.runs.len(), 1, "{:?}", report.runs);
            if report.runs[0].end.is_some() {
                return report.runs[0].clone();
            }
            assert!(
                Instant::now() < deadline,
                "the run never ended in the journal"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

fn at(event: &ToolEvent, spot: &Point3, tolerance: f64) -> bool {
    (event.x - spot.x).hypot(event.y - spot.y) < tolerance && (event.z - spot.z).abs() < tolerance
}

#[tokio::test(start_paused = true)]
async fn pick_and_place_runs_from_the_operator_screen_until_stop() {
    let mut cell = Cell::make("pickPlace").await;
    cell.home_and_run().await;
    cell.wait("three parts", 120, |c| c.number("Made") >= 3.0)
        .await;
    let pairs = cell.stop().await;
    assert!(pairs.len() >= 3, "{pairs:?}");
    let (pick, place) = (point(&cell.plan, "Pick"), point(&cell.plan, "Place"));
    for (picked, placed) in &pairs {
        assert!(at(picked, &pick, 0.05), "{picked:?}");
        assert!(at(placed, &place, 0.05), "{placed:?}");
    }
    let run = cell.journal().await;
    assert_eq!(run.door, Door::Operator);
    assert_eq!(run.name, "Pick and place");
    assert_eq!(run.end, Some(RunEnd::Stopped));
    assert!(run.count.is_some_and(|n| n >= 3.0), "{run:?}");
    cell.engine.shutdown().await;
}

#[tokio::test]
async fn feeder_lesson_samples_use_the_taught_points_and_the_simulated_camera() {
    use deltax_core::dry_run::{DryRunRequest, DryRunVerdict};
    let mut cell = Cell::make("feeder").await;
    let samples = saved("academy");
    for (name, point) in samples["points"].as_object().unwrap() {
        let value: VarValue = serde_json::from_value(point.clone()).unwrap();
        cell.engine.set_var(name, value, true, manual()).unwrap();
    }
    for name in ["fixed", "feed"] {
        let report = cell
            .engine
            .dry_run(DryRunRequest {
                source: Some(text(&samples[name], name).to_string()),
                device: Some(cell.robot.clone()),
                homed: Some(true),
                path: true,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            report.verdict,
            DryRunVerdict::Completed,
            "{name}: {:?} {:?}",
            report.error,
            report.notes
        );
        assert!(report.collisions.is_empty());
    }
    assert_eq!(cell.engine.practice_world().taken, 0);
    cell.done.store(true, Ordering::Relaxed);
    cell.sampler.take().unwrap().await.unwrap();
    cell.engine.shutdown().await;
}

#[tokio::test]
async fn feeder_dry_run_keeps_the_fitted_wrist_and_does_not_touch_the_original_table() {
    use deltax_core::dry_run::{DryRunRequest, DryRunVerdict};
    let mut cell = Cell::make("feeder").await;
    let report = cell
        .engine
        .dry_run(DryRunRequest {
            source: Some(text(&cell.plan["program"]["source"], "source").to_string()),
            device: Some(cell.robot.clone()),
            homed: Some(true),
            path: true,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(
        report.verdict,
        DryRunVerdict::Completed,
        "{:?} {:?}",
        report.error,
        report.notes
    );
    assert!(report.collisions.is_empty());
    assert_eq!(cell.engine.practice_world().taken, 0);
    cell.done.store(true, Ordering::Relaxed);
    cell.sampler.take().unwrap().await.unwrap();
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn feeder_reopens_a_two_row_tray_and_refills_without_losing_the_first_row() {
    let mut cell = Cell::make("feeder").await;
    let engine = cell.engine.clone();
    let VarValue::List(mut tray) = engine.get_var("Tray").unwrap().value else {
        panic!()
    };
    let second: Vec<_> = tray
        .iter()
        .map(|v| {
            let VarValue::Point3(point) = v else { panic!() };
            VarValue::Point3(Point3 {
                y: point.y - 36.0,
                ..*point
            })
        })
        .collect();
    tray.extend(second);
    engine
        .set_var("Tray", VarValue::List(tray.clone()), true, manual())
        .unwrap();
    let path = engine.project_info().path;
    engine.new_project("Another", None, manual()).await.unwrap();
    engine.open_project(&path, manual()).await.unwrap();
    assert_eq!(engine.get_var("Tray").unwrap().value, VarValue::List(tray));
    engine.connect_device(&cell.robot, manual()).await.unwrap();
    cell.home_and_run().await;
    cell.wait("second row", 180, |c| {
        c.worker()
            .is_some_and(|w| w.state == WorkerState::Completed)
    })
    .await;
    assert_eq!(cell.number("Made"), 6.0);
    let world = engine.practice_world();
    assert_eq!((world.taken, world.missed, world.put_down), (6, 0, 6));
    assert_eq!(world.feeder.len(), 6);
    // Verify the actual final bars, independently of gripper counts and event order.
    for row in 0..2 {
        for column in 0..3 {
            let x = f64::from(column - 1) * 48.0;
            let y = -116.0 - f64::from(row) * 36.0;
            let aligned = world.feeder.iter().any(|[px, py, angle]| {
                (px - x).hypot(py - y) <= 1.0
                    && angle.to_radians().sin().abs() <= 2_f64.to_radians().sin()
            });
            assert!(aligned, "missing bar at ({x}, {y}): {:?}", world.feeder);
        }
    }
    let placed: Vec<_> = world
        .events
        .iter()
        .filter(|e| e.kind == PracticeEventKind::PutDown)
        .collect();
    assert_eq!(placed.len(), 6);
    for (i, event) in placed.iter().enumerate() {
        assert!((event.x - (i % 3) as f64 * 48.0 + 48.0).abs() < 0.1);
        assert!((event.y + 116.0 + (i / 3) as f64 * 36.0).abs() < 0.1);
    }
    let report = cell.journal().await.practice.unwrap();
    assert_eq!((report.taken, report.missed, report.put_down), (6, 0, 6));
    cell.stop().await;
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn feeder_picks_three_fresh_poses_and_places_them_aligned() {
    let mut cell = Cell::make("feeder").await;
    cell.home_and_run().await;
    cell.wait("all three components", 120, |c| {
        c.worker()
            .is_some_and(|w| !w.state.is_active() && w.finished_at.is_some())
    })
    .await;
    assert_eq!(cell.worker().unwrap().state, WorkerState::Completed);
    assert_eq!(cell.number("Made"), 3.0);
    let pairs = cell.stop().await;
    assert_eq!(pairs.len(), 3);
    let mut expected = vec![(-56.0, 20.0, 25.0), (0.0, -10.0, -40.0), (54.0, 14.0, 80.0)];
    for (i, (pick, place)) in pairs.iter().enumerate() {
        println!("pick {pick:?}, place {place:?}");
        let n = expected
            .iter()
            .position(|&(x, y, _)| (pick.x - x).hypot(pick.y - y) < 0.6)
            .unwrap();
        let (_, _, a) = expected.remove(n);
        assert!((pick.w - a).abs() < 2.0 && (pick.z + 702.0).abs() < 0.1);
        assert!((place.x - (-48.0 + 48.0 * i as f64)).abs() < 0.1 && (place.y + 116.0).abs() < 0.1);
        assert!(place.w.abs() < 0.1 && (place.z + 702.0).abs() < 0.1);
    }
    let world = cell.engine.practice_world();
    assert_eq!((world.taken, world.missed, world.put_down), (3, 0, 3));
    let report = cell.journal().await.practice.unwrap();
    assert_eq!((report.taken, report.missed, report.put_down), (3, 0, 3));
    // A second feed mirrors the settled layout. No re-home or stale target list.
    cell.engine.operator_run(manual()).await.unwrap();
    cell.wait("second batch", 120, |c| {
        c.worker()
            .is_some_and(|w| !w.state.is_active() && w.finished_at.is_some())
    })
    .await;
    assert_eq!(cell.worker().unwrap().state, WorkerState::Completed);
    let world = cell.engine.practice_world();
    assert_eq!((world.taken, world.missed, world.put_down), (6, 0, 6));
    assert!((cell.number("PickA") + 25.0).abs() < 2.0);
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn sorting_puts_every_kind_of_part_into_its_own_bin() {
    let mut cell = Cell::make("sort").await;
    cell.home_and_run().await;
    // One picture of the practice table shows 11 parts that can be picked.
    cell.wait("a whole table of parts", 300, |c| c.number("Made") >= 11.0)
        .await;
    let pairs = cell.stop().await;
    assert!(pairs.len() >= 11, "{}", pairs.len());

    let scene = vision::scene::Scene::new();
    let mut kinds: Vec<&str> = Vec::new();
    for item in scene.items.iter().filter(|i| !i.touching) {
        if !kinds.contains(&item.kind) {
            kinds.push(item.kind);
        }
    }
    let part_z = cell.number("PartZ");
    let mut taken: Vec<usize> = Vec::new();
    let mut worst: f64 = 0.0;
    for (picked, placed) in pairs.iter().take(11) {
        // The tool came down on a real part…
        let (index, item, distance) = scene
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| (i, item, (item.x - picked.x).hypot(item.y - picked.y)))
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .expect("the scene has parts");
        assert!(
            distance < 0.5,
            "picked {distance:.2} mm from a part: {picked:?}"
        );
        assert!(
            !item.touching,
            "a part that touches its neighbour was picked"
        );
        assert!((picked.z - part_z).abs() < 0.05, "{picked:?}");
        assert!(!taken.contains(&index), "a part was picked twice");
        taken.push(index);
        worst = worst.max(distance);
        // … and went to the bin of its kind.
        let kind = kinds
            .iter()
            .position(|k| *k == item.kind)
            .expect("a known kind");
        let bin = point(&cell.plan, &format!("Bin{}", kind + 1));
        assert!(
            at(placed, &bin, 0.05),
            "{} went to {placed:?}, not to its bin {bin:?}",
            item.kind
        );
    }
    println!("sorting: worst pick {worst:.3} mm from the part");
    let run = cell.journal().await;
    assert_eq!(run.name, "Sort parts");
    assert!(run.count.is_some_and(|n| n >= 11.0), "{run:?}");
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn picking_from_the_belt_follows_each_part_and_takes_it_off() {
    let mut cell = Cell::make("belt").await;
    cell.home_and_run().await;
    cell.wait("twenty parts off the belt", 600, |c| {
        c.number("Made") >= 20.0
    })
    .await;
    let missed = cell.number("Missed");
    let pairs = cell.stop().await;
    assert!(pairs.len() >= 20, "{}", pairs.len());
    let place = point(&cell.plan, "Place");
    let mut parts: Vec<u64> = Vec::new();
    let mut worst: f64 = 0.0;
    for (picked, placed) in pairs.iter().take(20) {
        let (index, distance) = picked.belt.expect("a part rides on the belt");
        assert!(
            distance < 0.5,
            "the vacuum came on {distance:.2} mm from the nearest part"
        );
        assert!(
            !parts.contains(&index),
            "a part was picked twice: {parts:?}"
        );
        parts.push(index);
        worst = worst.max(distance);
        assert!(at(placed, &place, 0.05), "{placed:?}");
    }
    println!("belt: parts {parts:?}, worst {worst:.3} mm, missed {missed}");
    // The belt runs before the robot is homed: the parts that were already past the window
    // by then are counted as missed. From its first pick on the robot keeps up.
    assert!(
        parts.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "a part rode past the robot: {parts:?}"
    );
    assert!(
        missed <= parts[0] as f64,
        "missed {missed}, first pick {parts:?}"
    );
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_tray_is_filled_place_by_place_and_the_run_ends() {
    let mut cell = Cell::make("tray").await;
    cell.home_and_run().await;
    cell.wait("the tray to be full", 600, |c| {
        c.worker()
            .is_some_and(|w| !w.state.is_active() && w.finished_at.is_some())
    })
    .await;
    assert_eq!(cell.worker().expect("worker").state, WorkerState::Completed);
    assert_eq!(cell.number("Made"), 12.0);
    let pairs = cell.stop().await;
    assert_eq!(pairs.len(), 12);

    let pick = point(&cell.plan, "Pick");
    let places = match cell.engine.get_var("Tray").expect("the tray list").value {
        VarValue::List(places) => places,
        other => panic!("#Tray is a list, not {other:?}"),
    };
    assert_eq!(places.len(), 12);
    for ((picked, placed), place) in pairs.iter().zip(&places) {
        let VarValue::Point3(place) = place else {
            panic!("a place is a point: {place:?}");
        };
        assert!(at(picked, &pick, 0.05), "{picked:?}");
        assert!(
            at(placed, place, 0.05),
            "{placed:?} is not the place {place:?}"
        );
    }
    // The corners the user teaches again are the corners of the list.
    let first = point(&cell.plan, "TrayFirst");
    assert!(at(&pairs[0].1, &first, 0.05));
    let run = cell.journal().await;
    assert_eq!(run.end, Some(RunEnd::Finished));
    assert_eq!(run.count, Some(12.0));
    cell.engine.shutdown().await;
}

/// Packing: parts off the practice belt into the cartons the practice light barrier sees on
/// a second belt. Keep the tool sampler on the same clock as the practice belt.
#[tokio::test(start_paused = true)]
async fn packing_puts_each_part_into_a_place_of_a_carton_the_sensor_saw() {
    let pacer = common::pace_plc();
    let mut cell = Cell::make("pack").await;
    cell.home_and_run().await;
    cell.wait("two full cartons", 120, |c| c.number("Full") >= 2.0)
        .await;
    let (full, short, made) = (
        cell.number("Full"),
        cell.number("Short"),
        cell.number("Made"),
    );
    let pairs = cell.stop().await;
    pacer.abort();
    let missed = cell.number("Practice.Missed");
    let box_y = point(&cell.plan, "BoxFirst").y;
    let part_z = point(&cell.plan, "Part").z;
    println!("packing: made {made}, cartons full {full}, short {short}, missed {missed}");
    assert!(pairs.len() >= 4, "{pairs:?}");
    let mut parts: Vec<u64> = Vec::new();
    for (picked, placed) in &pairs {
        // A real part was taken off the parts' belt…
        let (index, distance) = picked.belt.expect("a part rides on the belt");
        assert!(
            distance < 0.5,
            "the vacuum came on {distance:.2} mm from the nearest part"
        );
        assert!(!parts.contains(&index), "a part was picked twice");
        parts.push(index);
        // … and let go over the cartons' belt, at a place's height.
        assert!(
            (placed.y - box_y).abs() < 0.5,
            "let go at {placed:?}, not over the cartons (Y {box_y})"
        );
        assert!((placed.z - part_z).abs() < 0.05, "{placed:?}");
    }
    // Every carton the robot could fill left full: it keeps up with the cartons.
    assert_eq!(short, 0.0, "cartons left with an empty place");
    assert_eq!(missed, 0.0, "the vacuum came on over nothing");
    let run = cell.journal().await;
    assert_eq!(run.name, "Pack into cartons");
    // The journal's practice report says the same: every part taken, none missed, close to
    // its centre.
    let practice = run.practice.expect("a run on the simulators");
    println!("packing practice report: {practice:?}");
    assert_eq!(practice.missed, 0, "{practice:?}");
    assert!(practice.taken >= pairs.len() as u64, "{practice:?}");
    assert!(
        practice.offset_mm.is_some_and(|mm| mm < 1.5),
        "{practice:?}"
    );
    cell.engine.shutdown().await;
}

/// The same cell with a rim to clear. The robot crosses above it and waits low over the
/// belt, between the two taught corners of the pick area.
#[tokio::test(start_paused = true)]
async fn packing_over_a_rim_crosses_above_it_and_waits_low_over_the_belt() {
    const DEPTH: f64 = 15.;
    let mut plan = saved("pack");
    let vars = plan["plan"]["vars"].as_array_mut().unwrap();
    let depth = vars.iter_mut().find(|v| v["name"] == "CartonDepth");
    depth.unwrap()["value"]["value"] = DEPTH.into();
    let pacer = common::pace_plc();
    let mut cell = Cell::from_plan(plan, "plan").await;
    cell.home_and_run().await;
    cell.wait("four parts packed", 90, |c| c.number("Made") >= 4.0)
        .await;
    let pairs = cell.stop().await;
    pacer.abort();
    let first = point(&cell.plan, "BoxFirst");
    assert!(pairs.len() >= 4, "{pairs:?}");
    // The practice world's own report. The sampler may ask for the nearest part just after
    // the taken one has left the belt, and would measure to the next.
    let practice = cell.journal().await.practice.expect("a run on simulators");
    assert_eq!(practice.missed, 0, "{practice:?}");
    assert!(practice.taken >= pairs.len() as u64, "{practice:?}");
    assert!(
        practice.offset_mm.is_some_and(|mm| mm < 0.5),
        "{practice:?}"
    );
    for (_, placed) in &pairs {
        assert!((placed.y - first.y).abs() < 0.5, "{placed:?}");
        assert!((placed.z - first.z).abs() < 0.05, "{placed:?}");
    }
    let (rim, lowest) = (first.z + DEPTH, *cell.crossing.lock().unwrap());
    assert!(
        (rim + 29.5..rim + 50.).contains(&lowest),
        "crossed at {lowest}, the rim is at {rim}"
    );
    cell.engine.shutdown().await;
}

/// A robot that is not a simulator (here: a simulator behind a TCP port, which the app
/// cannot tell from a real one) does not move until the positions are checked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_real_robot_waits_until_someone_checked_the_program() {
    check_first_line("pickPlace", "has not been checked on").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn feeder_rejects_tcp_even_when_positions_were_checked() {
    check_first_line("feeder", "Simulator only").await;
}

async fn check_first_line(template: &str, expected: &str) {
    let saved = saved(template);
    let source = text(&saved["plan"]["program"]["source"], "source");
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts");
    let sim = Simulator::spawn(
        text(&saved["model"], "model"),
        SimOptions {
            time_scale: 40.0,
            start_homed: false,
        },
    )
    .expect("simulator starts");
    let addr = sim.serve_tcp("127.0.0.1:0").await.expect("tcp served");
    let robot = engine
        .quick_connect(
            LinkConfig::Tcp {
                host: addr.ip().to_string(),
                port: addr.port(),
            },
            saved["profile"].as_str().map(str::to_owned),
            manual(),
        )
        .await
        .expect("robot connects");
    assert_eq!(robot.config.id, "robot0");
    for var in saved["plan"]["vars"].as_array().expect("vars") {
        let value: VarValue = serde_json::from_value(var["value"].clone()).expect("a value");
        engine
            .set_var(text(&var["name"], "name"), value, true, manual())
            .expect("variable saved");
    }
    let program = engine
        .create_program("Pick and place", Some(source.to_string()), manual())
        .expect("program saved");
    let run = || {
        engine.run_program(
            &program.id,
            RunOptions {
                default_device: Some(robot.config.id.clone()),
                from_line: None,
            },
            manual(),
        )
    };
    if template != "feeder" {
        // It is not even started before someone has checked it on this robot.
        let refused = run().expect_err("not checked yet");
        assert_eq!(refused.code, ErrorCode::ConfirmRequired);
        assert!(refused.message.contains(expected), "{}", refused.message);
        assert_eq!(sim.snapshot()["homed"], false);
        engine.shutdown().await;
        return;
    }
    run().expect("program starts");
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let ended = loop {
        let done = engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && !w.state.is_active() && w.finished_at.is_some());
        if let Some(worker) = done {
            break worker;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the program never ended"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(ended.state, WorkerState::Failed, "{ended:?}");
    let message = ended.error.expect("an error").message;
    assert!(message.contains(expected), "{message}");
    // Nothing was sent: the robot is not even homed.
    assert_eq!(sim.snapshot()["homed"], false);
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn directed_pouches_follow_both_belts_and_keep_the_print_forward() {
    check_pouch_alignment("pouches", -702.).await;
}

#[tokio::test(start_paused = true)]
async fn d800_four_axis_aligns_the_print_in_two_moving_cartons() {
    check_pouch_alignment("pouchesD800", -822.).await;
}

async fn check_pouch_alignment(template: &str, height: f64) {
    let pacer = common::pace_plc();
    let mut cell = Cell::make(template).await;
    cell.home_and_run().await;
    cell.wait("two filled cartons", 95, |c| c.number("Full") >= 2.)
        .await;
    let pairs = cell.stop().await;
    pacer.abort();
    assert!(pairs.len() >= 4);
    assert_eq!(cell.number("Practice.Missed"), 0.);
    assert_eq!(cell.number("Short"), 0.);
    let mut seen = std::collections::HashSet::new();
    let mut pockets = std::collections::HashSet::new();
    for (pick, place) in pairs {
        let (id, d) = pick.belt.unwrap();
        assert!(seen.insert(id) && d < 1.5);
        assert!((pick.z - height).abs() < 1.);
        assert!(pick.w.abs() <= 180. && place.w.abs() < 0.1);
        let angle = pick.direction.unwrap() + place.w - pick.w;
        println!(
            "{template} part {id}: input {:?}, W {} -> {}, residual {angle}",
            pick.direction, pick.w, place.w
        );
        assert!(
            angle.to_radians().cos() > 3_f64.to_radians().cos(),
            "print at {angle}"
        );
        let travel = place.seconds * 28.;
        let dx = travel - 50. - place.x;
        let column = if (dx.rem_euclid(250.) - 28.).abs() < 2. {
            0
        } else {
            1
        };
        let edge = dx - 28. - 56. * f64::from(column);
        let carton = (edge / 250.).round();
        assert!((edge - carton * 250.).abs() < 2., "off-centre {edge}");
        assert!(pockets.insert((carton as i64, column)));
        assert!((place.y + 150.).abs() < 1. && (place.z - height).abs() < 1.);
    }
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn d800_site_program_wraps_the_pick_angle_for_a_reversed_logo() {
    let pacer = common::pace_plc();
    let mut cell = Cell::from_plan(saved("pouchesD800"), "site").await;
    cell.home_and_run().await;
    cell.wait("four placements", 70, |c| c.number("Made") >= 4.)
        .await;
    let pairs = cell.stop().await;
    pacer.abort();
    assert!(pairs.len() >= 4);
    let mut wrapped = false;
    for (pick, place) in pairs {
        let print = pick.direction.unwrap();
        let residual = print + place.w - pick.w - 180.;
        wrapped |= (print - 180. - pick.w).abs() > 350.;
        assert!(pick.w.abs() <= 180. && place.w.abs() < 0.1);
        assert!(
            residual.to_radians().cos() > 3_f64.to_radians().cos(),
            "direction {print}, pick {}, release {}",
            pick.w,
            place.w
        );
    }
    assert!(wrapped, "exercise a turn across the angle boundary");
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn d800_refuses_an_undirected_pouch_before_vacuum() {
    let pacer = common::pace_plc();
    let mut cell = Cell::from_plan(saved("pouchesD800"), "site").await;
    let mut job = cell
        .engine
        .vision_state()
        .jobs
        .into_iter()
        .find(|j| j.name == "Belt")
        .unwrap();
    // An ordinary rectangle has an axis but no measured head or tail.
    job.parts[0].shape = PartShape::Any;
    cell.engine.vision_save_job(job, manual()).unwrap();
    cell.home_and_run().await;
    cell.wait("direction guard", 20, |c| {
        c.worker().is_some_and(|w| w.error.is_some())
    })
    .await;
    let error = cell.worker().unwrap().error.unwrap();
    assert!(error.message.contains("No 360"), "{error:?}");
    cell.stop().await;
    pacer.abort();
    assert!(cell.events.lock().unwrap().is_empty());
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn d800_requires_a_reported_w_before_the_first_claim() {
    let mut setup = saved("pouchesD800");
    setup["model"] = "delta-x-s-d800?axes=3".into();
    setup["options"]["extraAxes"] = 0.into();
    let mut cell = Cell::from_plan(setup, "site").await;
    cell.home_and_run().await;
    cell.wait("missing W", 5, |c| {
        c.worker().is_some_and(|w| w.error.is_some())
    })
    .await;
    let error = cell.worker().unwrap().error.unwrap();
    assert!(error.message.contains("Check the W axis"), "{error:?}");
    assert!(cell.engine.get_var("PickA").is_err());
    cell.stop().await;
    assert!(cell.events.lock().unwrap().is_empty());
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn d800_indexing_fills_two_stopped_cartons_and_aligns_the_logo() {
    let pacer = common::pace_plc();
    let mut cell = Cell::make("indexedD800").await;
    cell.home_and_run().await;
    cell.wait("two indexed cartons", 90, |c| c.number("Full") >= 2.)
        .await;
    let pairs = cell.stop().await;
    pacer.abort();
    assert_eq!(pairs.len(), 4);
    assert_eq!(cell.number("Made"), 4.);
    assert_eq!(cell.number("Practice.Missed"), 0.);
    let mut seen = std::collections::HashSet::new();
    let mut last = 0.;
    for (n, (pick, place)) in pairs.into_iter().enumerate() {
        let (id, d) = pick.belt.unwrap();
        assert!(seen.insert(id) && d < 1.5);
        let residual = pick.direction.unwrap() + place.w - pick.w;
        assert!(residual.to_radians().cos() > 3_f64.to_radians().cos());
        assert!(place.w.abs() < 0.1);
        let (position, moving) = pick.outfeed.unwrap();
        println!(
            "indexed part {id}: W {} -> {}, belt 2 at {position} mm, slot ({}, {})",
            pick.w, place.w, place.x, place.y
        );
        assert!(!moving);
        assert_eq!(place.outfeed, pick.outfeed);
        let name = if n % 2 == 0 {
            assert!((position - last - 250.).abs() < 5.);
            "BoxFirst"
        } else {
            assert_eq!(position, last);
            "BoxRowEnd"
        };
        assert!(at(&place, &point(&cell.plan, name), 1.), "{place:?}");
        last = position;
    }
    cell.engine.shutdown().await;
}

/// Plain rectangles, no print to read: straight to within half a turn, two layers deep, and
/// always carried over the rim of a carton deeper than the usual lift.
#[tokio::test(start_paused = true)]
async fn d800_indexing_stacks_two_layers_of_straight_pouches_over_the_rim() {
    let pacer = common::pace_plc();
    let mut cell = Cell::make("layersD800").await;
    cell.home_and_run().await;
    cell.wait("one carton of two layers", 90, |c| c.number("Full") >= 1.)
        .await;
    let pairs = cell.stop().await;
    pacer.abort();
    assert_eq!(cell.number("Practice.Missed"), 0.);
    let names = ["BoxFirst", "BoxRowEnd", "BoxFirst", "BoxRowEnd"];
    assert!(pairs.len() >= names.len(), "{pairs:?}");
    let mut askew = false;
    for (n, ((pick, place), name)) in pairs.iter().zip(names).enumerate() {
        let taken = pick.direction.unwrap();
        // Either end may lead, so a half turn is as good as none.
        let residual = (taken + place.w - pick.w).to_radians().sin().abs();
        println!("layer {}: {taken} deg, W {}, {place:?}", n / 2, pick.w);
        assert!(residual < 3_f64.to_radians().sin(), "askew by {residual}");
        assert!(pick.w.abs() <= 90.1 && place.w.abs() < 0.1, "{pick:?}");
        askew |= taken.to_radians().sin().abs() > 0.2;
        let mut spot = point(&cell.plan, name);
        spot.z += 10. * (n / 2) as f64;
        assert!(at(place, &spot, 1.), "{place:?} is not {spot:?}");
    }
    assert!(askew, "the practice pouches came straight already");
    let rim = point(&cell.plan, "BoxFirst").z + 40.;
    let lowest = *cell.crossing.lock().unwrap();
    assert!(
        (rim + 29.5..rim + 60.).contains(&lowest),
        "crossed at {lowest}, the rim is at {rim}"
    );
    cell.engine.shutdown().await;
}

/// The practice belt runs as fast as the wizard was told, not at the one speed built in.
async fn plain_pouches_are_packed_at(speed: f64) {
    let pacer = common::pace_plc();
    let mut saved = saved("layersD800");
    saved["infeed"] = speed.into();
    saved["camera"]["simSpeed"] = speed.into();
    let mut cell = Cell::from_plan(saved, "plan").await;
    cell.home_and_run().await;
    cell.wait("one carton", 150, |c| c.number("Full") >= 1.)
        .await;
    cell.stop().await;
    pacer.abort();
    assert_eq!(cell.number("Practice.Missed"), 0., "at {speed} mm/s");
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn plain_pouches_are_packed_from_a_slow_belt() {
    plain_pouches_are_packed_at(20.).await;
}

#[tokio::test(start_paused = true)]
async fn plain_pouches_are_packed_from_a_fast_belt() {
    plain_pouches_are_packed_at(40.).await;
}

#[tokio::test(start_paused = true)]
async fn d800_indexing_missing_carton_times_out_and_stops_before_pickup() {
    let pacer = common::pace_plc();
    let mut fixture = saved("indexedD800");
    fixture["plan"]["cartons"]["every"] = Value::from(5000);
    let mut cell = Cell::from_plan(fixture, "plan").await;
    cell.home_and_run().await;
    cell.wait("carton timeout", 45, |c| {
        c.worker().is_some_and(|w| w.error.is_some())
    })
    .await;
    let error = cell.worker().unwrap().error.unwrap();
    assert!(error.message.contains("No new carton"), "{error:?}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let belt = cell.drive.as_ref().unwrap().snapshot();
    assert_eq!(belt["moving"], false, "{belt}");
    assert!(belt["position"].as_f64().unwrap() > 500.);
    cell.stop().await;
    pacer.abort();
    assert!(cell.events.lock().unwrap().is_empty());
    cell.engine.shutdown().await;
}

// Supply real signal names to the site script, using a simulated PLC. The test
// controls the two feedback bits independently of the advance request.
async fn site_station(variant: &str) -> (Cell, Arc<dyn SimulatedDevice>) {
    let cell = Cell::from_plan(saved("indexedD800"), variant).await;
    let io = cell
        .engine
        .start_demo(Some("modbus-io".into()), manual())
        .await
        .unwrap();
    let signal = |name: &str, area, address| SignalDef {
        name: name.into(),
        area,
        address,
        data: SignalData::U16,
        scale: None,
    };
    cell.engine
        .set_device_signals(
            &io.config.id,
            SignalTable {
                poll_ms: 20,
                low_word_first: false,
                signals: vec![
                    signal("Box", SignalArea::DiscreteInput, 8),
                    signal("Stopped", SignalArea::DiscreteInput, 9),
                    signal("Advance", SignalArea::Coil, 0),
                ],
            },
            manual(),
        )
        .await
        .unwrap();
    let plc = cell.sims.io.lock().unwrap().clone().unwrap();
    plc.set_input("DI9", 1.).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    (cell, plc)
}

async fn plc_station() -> (Cell, Arc<dyn SimulatedDevice>) {
    let (cell, plc) = site_station("site").await;
    cell.home_and_run().await;
    cell.wait("advance pulse", 8, |_| plc.snapshot()["coilsOn"][0] == 0)
        .await;
    plc.set_input("DI9", 0.).unwrap();
    cell.wait("pulse released", 1, |_| {
        plc.snapshot()["coilsOn"].as_array().unwrap().is_empty()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    plc.set_input("DI8", 1.).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(cell.events.lock().unwrap().is_empty());
    (cell, plc)
}

#[tokio::test(start_paused = true)]
async fn d800_indexing_plc_requires_stop_feedback_before_any_pick() {
    let pacer = common::pace_plc();
    let (mut cell, _plc) = plc_station().await;
    cell.wait("stop feedback timeout", 5, |c| {
        c.worker().is_some_and(|w| w.error.is_some())
    })
    .await;
    let error = cell.worker().unwrap().error.unwrap();
    assert!(error.message.contains("confirm a stop"), "{error:?}");
    cell.stop().await;
    pacer.abort();
    assert!(cell.events.lock().unwrap().is_empty());
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn d800_indexing_plc_requires_old_carton_to_clear_after_last_lift() {
    let pacer = common::pace_plc();
    let (mut cell, plc) = plc_station().await;
    plc.set_input("DI9", 1.).unwrap();
    cell.wait("second pulse", 25, |_| plc.snapshot()["coilsOn"][0] == 0)
        .await;
    assert_eq!(cell.number("Full"), 1.);
    assert_eq!(cell.number("Made"), 2.);
    plc.set_input("DI9", 0.).unwrap();
    cell.wait("stuck sensor", 5, |c| {
        c.worker().is_some_and(|w| w.error.is_some())
    })
    .await;
    let error = cell.worker().unwrap().error.unwrap();
    assert!(error.message.contains("did not clear"), "{error:?}");
    let pairs = cell.stop().await;
    pacer.abort();
    assert_eq!(pairs.len(), 2);
    for ((_, place), name) in pairs.iter().zip(["BoxFirst", "BoxRowEnd"]) {
        assert!(at(place, &point(&cell.plan, name), 1.));
    }
    cell.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn d800_indexing_direct_drive_stops_at_the_sensor_and_checks_for_a_lost_carton() {
    let pacer = common::pace_plc();
    let (mut cell, io) = site_station("direct").await;
    let conveyor = cell
        .engine
        .start_demo(Some("x-conveyor".into()), manual())
        .await
        .unwrap();
    cell.engine
        .send_command_wait(&conveyor.config.id, "M310 2", manual(), None)
        .await
        .unwrap();
    let drive = cell.sims.motion.lock().unwrap()[1].clone();
    cell.home_and_run().await;
    cell.wait("belt 2 moving", 8, |_| drive.snapshot()["moving"] == true)
        .await;
    io.set_input("DI9", 0.).unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    io.set_input("DI8", 1.).unwrap();
    cell.wait("belt 2 stopped", 2, |_| drive.snapshot()["moving"] == false)
        .await;
    assert!(cell.events.lock().unwrap().is_empty());
    io.set_input("DI9", 1.).unwrap();
    cell.wait("first placement", 20, |c| c.number("Made") == 1.)
        .await;
    io.set_input("DI8", 0.).unwrap();
    cell.wait("missing carton", 6, |c| {
        c.worker().is_some_and(|w| w.error.is_some())
    })
    .await;
    let error = cell.worker().unwrap().error.unwrap();
    assert!(error.message.contains("Carton missing"), "{error:?}");
    assert_eq!(drive.snapshot()["moving"], false);
    assert_eq!(cell.number("Full"), 0.);
    cell.stop().await;
    pacer.abort();
    cell.engine.shutdown().await;
}
