//! Dry runs: programs played on a twin of the cell, the app left as it was.

use async_trait::async_trait;
use deltax_core::dry_run::*;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::{Arc, Mutex};

/// The app's own simulated robots, fast (homing one takes a moment).
struct FastSims(Mutex<Vec<Simulator>>);

#[async_trait]
impl LinkOpener for FastSims {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        let model = match config {
            LinkConfig::Simulated { model } => model.as_str(),
            // A "real" robot: its home is where the owner's Delta X 3 has it.
            LinkConfig::Tcp { .. } => "delta-x-3?home=-291.28",
            _ => return Err(Error::unsupported("only simulators here")),
        };
        let sim = Simulator::spawn(
            model,
            SimOptions {
                time_scale: 40.0,
                start_homed: false,
            },
        )?;
        let link = sim.connect();
        self.0.lock().unwrap().push(sim);
        Ok(link)
    }
}

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

async fn app() -> (tempfile::TempDir, Arc<Engine>, DeviceId) {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        Arc::new(FastSims(Mutex::new(Vec::new()))),
    )
    .await
    .unwrap();
    let robot = engine.start_demo(None, manual()).await.unwrap().config.id;
    (dir, engine, robot)
}

fn pick_example() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/gscript/app-examples/pick.en.gscript"
    );
    std::fs::read_to_string(path).unwrap()
}

fn text(source: &str) -> DryRunRequest {
    DryRunRequest {
        source: Some(source.to_string()),
        ..DryRunRequest::default()
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.05
}

fn robot(report: &DryRunReport) -> &DryRunRobot {
    report.devices[0]
        .robot
        .as_ref()
        .expect("the robot's travel")
}

fn robot_position(engine: &Engine, id: &str) -> Position {
    engine
        .get_device(id)
        .unwrap()
        .state
        .robot
        .unwrap()
        .position
        .unwrap()
}

fn newest_log_seq(engine: &Engine) -> u64 {
    engine
        .log_query(LogQuery {
            limit: 1,
            ..LogQuery::default()
        })
        .lines
        .last()
        .map_or(0, |l| l.seq)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_is_played_on_a_twin_from_where_the_robot_stands() {
    let (_dir, engine, id) = app().await;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .unwrap();
    engine
        .device_action(
            &id,
            DeviceAction::MoveTo {
                target: PositionTarget {
                    x: Some(20.0),
                    y: Some(10.0),
                    z: Some(-350.0),
                    w: None,
                    u: None,
                    v: None,
                },
                relative: false,
                motion: None,
            },
            manual(),
        )
        .await
        .unwrap();
    let programs = engine.list_programs().len();
    let seq = newest_log_seq(&engine);

    // A twin needs no check by a person: the example picks and places as it is. The source has
    // no G28 of its own any more, so it starts where the robot stands.
    let checked = pick_example().replace("G28                          ; home first\n", "");
    let report = engine
        .dry_run(DryRunRequest {
            path: true,
            ..text(&checked)
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let travel = robot(&report);
    assert!(travel.homed_at_start);
    assert!(
        near(travel.start.x, 20.0) && near(travel.start.y, 10.0) && near(travel.start.z, -350.0),
        "{:?}",
        travel.start
    );
    assert!(
        near(travel.end.x, 60.0) && near(travel.end.y, 0.0) && near(travel.end.z, -344.0),
        "{:?}",
        travel.end
    );
    assert!(near(travel.min.z, -387.0), "{:?}", travel.min);
    assert!(near(travel.min.x, -60.0) && near(travel.max.x, 60.0));
    assert_eq!(travel.tool_on, Some(1));
    // Up 6 mm, 81 mm across, then twice down and up 43 mm and 120 mm across.
    let path = 6.0 + (80.0f64.powi(2) + 10.0f64.powi(2)).sqrt() + 4.0 * 43.0 + 120.0;
    assert!(
        (travel.travel_mm - path).abs() < 2.0,
        "{}",
        travel.travel_mm
    );
    // At 100 mm/s it takes more than the distance over the speed, and the two waits.
    assert!(
        report.simulated_ms as f64 >= path * 10.0 + 600.0,
        "{report:?}"
    );
    assert!(report.simulated_ms < 20_000, "{report:?}");
    assert!(travel.moving_ms > 0 && travel.moving_ms <= report.simulated_ms);
    // Each point says the program line running then (but the first, read before the
    // program started).
    assert!(travel.path.iter().skip(1).all(|p| p.line.is_some()));
    assert!(!travel.path.is_empty() && travel.path.len() <= 300);
    assert!(travel.path.iter().any(|p| p.tool == Some(true)));
    assert!(report.devices[0].lines_sent >= 11, "{report:?}");
    assert!(report
        .output
        .iter()
        .any(|o| o.text.contains("Pick and place finished")));
    let place = report
        .variables
        .iter()
        .find(|v| v.name == "Example_Place.X")
        .expect("a variable the run made");
    assert_eq!(place.before, None);
    assert_eq!(place.after, VarValue::Number(60.0));

    // The app is as it was: no variable, no program, no line sent, the robot where it stood.
    assert!(engine.get_var("Example_Place.X").is_err());
    assert_eq!(engine.list_programs().len(), programs);
    assert_eq!(newest_log_seq(&engine), seq);
    let p = robot_position(&engine, &id);
    assert!(
        near(p.x, 20.0) && near(p.y, 10.0) && near(p.z, -350.0),
        "{p:?}"
    );
    assert_eq!(engine.cell_state().mode, CellMode::Ready);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_robot_not_homed_in_the_app_is_not_homed_in_the_twin() {
    let (_dir, engine, _id) = app().await;
    let program = "G01 X0 Y0 Z-380 F100\n";

    let report = engine.dry_run(text(program)).await.unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Failed, "{report:?}");
    let error = report.error.as_ref().unwrap();
    assert!(error.message.contains("must be homed"), "{report:?}");
    assert_eq!(error.line, Some(1));
    assert!(report.notes.iter().any(|n| n.contains("not homed")));

    // Asked to start homed, it runs from home.
    let report = engine
        .dry_run(DryRunRequest {
            homed: Some(true),
            ..text(program)
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let travel = robot(&report);
    assert!(travel.homed_at_start);
    assert!(travel.start.z > -380.0);
    assert!(near(travel.end.z, -380.0), "{:?}", travel.end);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_cannot_run_is_said_and_a_run_without_end_is_stopped() {
    let (_dir, engine, _id) = app().await;
    let homed = |source: &str| DryRunRequest {
        homed: Some(true),
        ..text(source)
    };

    // A text with an error does not run.
    let report = engine.dry_run(homed("G01 X[\n")).await.unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Invalid, "{report:?}");
    assert!(!report.diagnostics.is_empty());
    assert_eq!(report.simulated_ms, 0);

    // Out of the robot's reach.
    let report = engine
        .dry_run(homed("G01 X0 Y0 Z-380 F200\nG01 X600 Y0 Z-380\n"))
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Failed, "{report:?}");
    let error = report.error.as_ref().unwrap();
    assert_eq!(error.line, Some(2), "{report:?}");

    // A program that waits for what never comes ends at the time allowed, at once.
    let report = engine
        .dry_run(DryRunRequest {
            max_seconds: Some(5.0),
            ..homed("WHILE 1\n    G04 P100\nENDWHILE\n")
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::TimeLimit, "{report:?}");
    assert!((5_000..5_200).contains(&report.simulated_ms), "{report:?}");
    assert!(report.real_ms < 30_000, "{report:?}");

    // A saved program, by its id.
    let saved = engine
        .create_program(
            "Square",
            Some("G01 X0 Y0 Z-380 F200\nG01 X30\nG01 Y30\nG01 X0\nG01 Y0\n".into()),
            manual(),
        )
        .unwrap();
    let report = engine
        .dry_run(DryRunRequest {
            program: Some(saved.id.clone()),
            homed: Some(true),
            ..DryRunRequest::default()
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let travel = robot(&report);
    assert!(near(travel.max.x, 30.0) && near(travel.max.y, 30.0));

    // Neither or both, an unknown program, an unknown device, a time out of bounds.
    for request in [
        DryRunRequest::default(),
        DryRunRequest {
            program: Some(saved.id),
            ..text("G28")
        },
        DryRunRequest {
            program: Some("no-such-program".into()),
            ..DryRunRequest::default()
        },
        DryRunRequest {
            device: Some("robot9".into()),
            ..text("G28")
        },
        DryRunRequest {
            max_seconds: Some(0.0),
            ..text("G28")
        },
        DryRunRequest {
            max_seconds: Some(7200.0),
            ..text("G28")
        },
    ] {
        assert!(
            engine.dry_run(request.clone()).await.is_err(),
            "{request:?}"
        );
    }
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_twin_sees_with_practice_cameras_only() {
    let (_dir, engine, _id) = app().await;
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/gscript/app-examples/vision.en.gscript"
    );
    let program = std::fs::read_to_string(path).unwrap();
    let mut job = engine.vision_practice(false, manual()).unwrap();

    // The practice camera draws the table under the twin's robot: every part is moved.
    let report = engine.dry_run(text(&program)).await.unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let count = report
        .variables
        .iter()
        .find(|v| v.name == "Example_Count")
        .map(|v| v.after.clone())
        .and_then(|v| v.as_number())
        .expect("the parts counted");
    assert!(count >= 1.0, "{report:?}");
    assert_eq!(robot(&report).tool_on.map(f64::from), Some(count));
    assert!(
        !report.notes.iter().any(|n| n.contains("camera")),
        "{:?}",
        report.notes
    );
    // The app's own practice table still has every part.
    assert!(engine.get_var("Example_Count").is_err());

    // A real camera takes no picture in a dry run.
    job.camera = Some("usb:0".into());
    engine.vision_save_job(job, manual()).unwrap();
    let report = engine.dry_run(text(&program)).await.unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Failed, "{report:?}");
    assert!(
        report
            .error
            .as_ref()
            .unwrap()
            .message
            .contains("real camera"),
        "{report:?}"
    );
    assert!(report.notes.iter().any(|n| n.contains("usb:0")));
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_delta_x_s_is_played_too() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        Arc::new(FastSims(Mutex::new(Vec::new()))),
    )
    .await
    .unwrap();
    engine
        .start_demo(Some("delta-x-s-d800".into()), manual())
        .await
        .unwrap();
    let report = engine
        .dry_run(DryRunRequest {
            homed: Some(true),
            ..text("G01 X0 Y0 Z-800 F300\nG01 X100\n")
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let travel = robot(&report);
    assert!(
        near(travel.end.x, 100.0) && near(travel.end.z, -800.0),
        "{travel:?}"
    );
    // It has outputs, not one tool: how often "the tool" came on is not said.
    assert_eq!(travel.tool_on, None);
    assert_eq!(travel.outputs_on, Some(0));

    // Its outputs are counted, each time one is switched on, however briefly.
    let report = engine
        .dry_run(DryRunRequest {
            homed: Some(true),
            ..text("M03 D0 W1\nM05 D0\nM03 D0 D1 W1\nM05 D0 D1\n")
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    assert_eq!(robot(&report).outputs_on, Some(3), "{report:?}");

    // Its first output is the vacuum: the path says where it was on, so the 3D view shows
    // what the robot carries.
    let report = engine
        .dry_run(DryRunRequest {
            homed: Some(true),
            path: true,
            ..text("G01 X0 Y0 Z-800 F300\nM03 D0 W1\nG01 X100\nM05 D0\nG01 X0\n")
        })
        .await
        .unwrap();
    let path = &robot(&report).path;
    let switched: Vec<_> = path
        .windows(2)
        .filter(|p| p[0].tool != p[1].tool)
        .map(|p| (p[1].x.round(), p[1].tool))
        .collect();
    assert_eq!(
        switched,
        [(0.0, Some(true)), (100.0, Some(false))],
        "{path:?}"
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tool_going_into_the_table_a_keep_out_box_or_a_bin_is_reported() {
    let (_dir, engine, id) = app().await;
    let homed = |source: String| DryRunRequest {
        homed: Some(true),
        ..text(&source)
    };

    // Nothing known about the cell: nothing to run into.
    let low = "G01 X0 Y0 Z-370 F200\nG01 Z-395\nG01 Z-370\nG01 X100 Z-380\n".to_string();
    let report = engine.dry_run(homed(low.clone())).await.unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    assert!(report.collisions.is_empty(), "{report:?}");

    // A table at -390 and a feeder standing up to -360 between X 20 and 60.
    let mut config = engine.get_device(&id).unwrap().config;
    config.options.table_z = Some(-390.0);
    config.options.keep_out = vec![KeepOut {
        name: "Feeder".into(),
        x_min: 20.0,
        x_max: 60.0,
        y_min: -20.0,
        y_max: 20.0,
        top_z: -360.0,
    }];
    engine.update_device(config.clone(), manual()).unwrap();
    // A move into the table or a box is refused before it is sent, as on the real robot: the
    // run fails there, and nothing ran into anything.
    let report = engine.dry_run(homed(low)).await.unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Failed, "{report:?}");
    let error = report.error.as_ref().unwrap();
    assert!(error.message.contains("below the table"), "{error:?}");
    assert_eq!(report.line, Some(2), "{report:?}");
    assert!(report.collisions.is_empty(), "{report:?}");
    let report = engine
        .dry_run(homed("G01 X0 Y0 Z-370 F200\nG01 X100 Z-380\n".into()))
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Failed, "{report:?}");
    assert!(
        report
            .error
            .as_ref()
            .unwrap()
            .message
            .contains("\"Feeder\""),
        "{report:?}"
    );
    assert_eq!(report.line, Some(2), "{report:?}");

    // Over the feeder's top, and touching the table without pushing into it: nothing.
    let report = engine
        .dry_run(homed(
            "G01 X0 Y0 Z-355 F200\nG01 X100\nG01 Z-390.5\nG01 Z-355\n".into(),
        ))
        .await
        .unwrap();
    assert!(report.collisions.is_empty(), "{report:?}");

    // A box that cannot be is refused.
    config.options.keep_out[0].x_max = 10.0;
    assert!(engine.update_device(config.clone(), manual()).is_err());
    config.options.keep_out.clear();
    config.options.table_z = None;
    engine.update_device(config, manual()).unwrap();

    // The practice bin: down to its floor and through its wall.
    let job = engine.vision_practice_bin(manual()).unwrap();
    let bin = job.bin.unwrap();
    assert_eq!(bin.angle, 0.0, "the test walks along X");
    let over = bin.top_z + 10.0;
    let report = engine
        .dry_run(homed(format!(
            "G01 X{x} Y{y} Z{over} F200\nG01 Z{floor}\nG01 Z{under}\nG01 Z{over}\nG01 Z{inside}\nG01 X{out}\n",
            x = bin.x,
            y = bin.y,
            floor = bin.floor_z,
            under = bin.floor_z - 4.0,
            inside = bin.top_z - 10.0,
            out = bin.x + bin.length / 2.0 + 20.0,
        )))
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let kinds: Vec<(DryRunObstacle, Option<u32>)> =
        report.collisions.iter().map(|c| (c.with, c.line)).collect();
    assert_eq!(
        kinds,
        vec![
            (DryRunObstacle::BinFloor, Some(3)),
            (DryRunObstacle::BinWall, Some(6))
        ],
        "{report:?}"
    );
    assert!(near(report.collisions[0].depth_mm, 4.0), "{report:?}");
    assert_eq!(
        report.collisions[0].name.as_deref(),
        Some(job.name.as_str())
    );
    engine.shutdown().await;
}

// ───────────────────────────── the lessons of the GScript reference panel ─────────────────────────────

/// A lesson of the app's GScript reference panel, as `src/panels/reference/guides.ts` has it.
#[derive(serde::Deserialize)]
struct Lesson {
    id: String,
    related: Vec<String>,
    runs: bool,
}

fn lesson_file(name: &str) -> String {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/gscript/guides/"
    );
    std::fs::read_to_string(format!("{dir}{name}")).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_lessons_of_the_reference_panel_are_valid_and_run() {
    let (_dir, engine, id) = app().await;
    let lessons: Vec<Lesson> = serde_json::from_str(&lesson_file("guides.json")).unwrap();
    assert!(lessons.len() >= 9);
    let reference = engine.gscript_reference(Some("delta-x-3".into()));
    for lesson in &lessons {
        // What a lesson points to is in the reference (a Delta X 3's commands included).
        for name in &lesson.related {
            assert!(
                reference
                    .iter()
                    .any(|item| item.name.eq_ignore_ascii_case(name)),
                "lesson {}: no reference entry {name}",
                lesson.id
            );
        }
        for lang in ["en", "vi"] {
            let name = format!("{}.{lang}.gscript", lesson.id);
            let source = lesson_file(&name);
            let checked = engine.gscript_validate(&source);
            assert!(
                checked.diagnostics.is_empty(),
                "{name}: {:?}",
                checked.diagnostics
            );
            if !lesson.runs {
                continue;
            }
            let report = engine
                .dry_run(DryRunRequest {
                    homed: Some(true),
                    ..text(&source)
                })
                .await
                .unwrap();
            assert_eq!(
                report.verdict,
                DryRunVerdict::Completed,
                "{name}: {report:?}"
            );
            assert!(report.problems.is_empty(), "{name}: {:?}", report.problems);
            assert!(robot(&report).travel_mm > 0.0, "{name} moves the robot");
        }
    }
    // The app's robot did not move.
    assert_eq!(
        engine.get_device(&id).unwrap().state.robot.unwrap().homed,
        HomeState::Unknown
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_robot_standing_at_home_starts_there_in_the_twin() {
    // Home is above the area moves may go to: the twin, homed too, is not sent there.
    let (_dir, engine, id) = app().await;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .unwrap();
    let home = robot_position(&engine, &id);
    let report = engine.dry_run(text("G01 Z-350 F100\n")).await.unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    assert!(report.notes.is_empty(), "{:?}", report.notes);
    let travel = robot(&report);
    assert!(travel.homed_at_start);
    assert!(
        near(travel.start.x, home.x)
            && near(travel.start.y, home.y)
            && near(travel.start.z, home.z),
        "{:?} {home:?}",
        travel.start
    );
    assert!(near(travel.end.z, -350.0), "{:?}", travel.end);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_robot_whose_home_is_higher_than_the_twins_is_no_problem() {
    let (_dir, engine, other) = app().await;
    // The other robot of the project is homed too: the report would say that it is not.
    engine
        .device_action(&other, DeviceAction::Home, manual())
        .await
        .unwrap();
    let link = LinkConfig::Tcp {
        host: "192.0.2.1".into(),
        port: 23,
    };
    let info = engine
        .quick_connect(link, Some("delta-x-3".into()), manual())
        .await
        .unwrap();
    let id = info.config.id;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .unwrap();
    assert!(near(robot_position(&engine, &id).z, -291.28));
    let request = DryRunRequest {
        device: Some(id),
        ..text("G01 Z-350 F100\n")
    };
    let report = engine.dry_run(request).await.unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    assert!(report.notes.is_empty(), "{:?}", report.notes);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_elbot_is_played_with_its_joints_and_meets_a_box_in_the_way() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        Arc::new(FastSims(Mutex::new(Vec::new()))),
    )
    .await
    .unwrap();
    let id = engine
        .start_demo(Some("elbot".into()), manual())
        .await
        .unwrap()
        .config
        .id;
    // A box 300 mm high in front of the arm, between Y 600 and 800.
    let mut config = engine.get_device(&id).unwrap().config;
    config.options.keep_out = vec![KeepOut {
        name: "Crate".into(),
        x_min: -100.0,
        x_max: 100.0,
        y_min: 600.0,
        y_max: 800.0,
        top_z: 300.0,
    }];
    engine.update_device(config.clone(), manual()).unwrap();
    // Tool down, then through the crate, then turned where it stands.
    let program = "G01 X0 Y500 Z500 W180 U0 V0 F300\nG01 Y900 Z150\nG01 V90\n";
    let report = engine
        .dry_run(DryRunRequest {
            homed: Some(true),
            path: true,
            ..text(program)
        })
        .await
        .unwrap();
    // The crate refuses the move through it, as on the real arm.
    assert_eq!(report.verdict, DryRunVerdict::Failed, "{report:?}");
    assert!(
        report.error.as_ref().unwrap().message.contains("\"Crate\""),
        "{report:?}"
    );
    assert_eq!(report.line, Some(2), "{report:?}");
    config.options.keep_out.clear();
    engine.update_device(config, manual()).unwrap();
    let report = engine
        .dry_run(DryRunRequest {
            homed: Some(true),
            path: true,
            ..text(program)
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    // Every path point carries the arm's joints, and turning the tool on the spot is kept.
    let path = &robot(&report).path;
    assert!(path.iter().all(|p| p.joints.is_some()), "{path:?}");
    let last = path.last().unwrap().joints.unwrap();
    let before_turn = path
        .iter()
        .rev()
        .find(|p| p.line == Some(2))
        .and_then(|p| p.joints)
        .unwrap();
    assert!(
        (last[5] - before_turn[5]).abs() > 45.0,
        "{last:?} {before_turn:?}"
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_elbots_dry_run_follows_the_tip_of_its_tool() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        Arc::new(FastSims(Mutex::new(Vec::new()))),
    )
    .await
    .unwrap();
    let id = engine
        .start_demo(Some("elbot".into()), manual())
        .await
        .unwrap()
        .config
        .id;
    // A tool 150 mm long, 40 mm off the flange's axis, over a table at Z 320.
    let mut config = engine.get_device(&id).unwrap().config;
    config.options.tool_length = Some(150.0);
    config.options.tool_offset = Some([40.0, 0.0]);
    config.options.table_z = Some(320.0);
    engine.update_device(config.clone(), manual()).unwrap();
    // The tip down to Z 300 (the flange stays at 450, above the table), then turned about
    // its own axis where it stands.
    let program = "G01 X40 Y600 Z400 W180 U0 V0 F300\nG01 Z300\nG01 Z400\nG01 V90\n";
    let report = engine
        .dry_run(DryRunRequest {
            homed: Some(true),
            path: true,
            ..text(program)
        })
        .await
        .unwrap();
    // It is the tip that would go into the table: the move is refused.
    assert_eq!(report.verdict, DryRunVerdict::Failed, "{report:?}");
    assert!(
        report
            .error
            .as_ref()
            .unwrap()
            .message
            .contains("20 mm below the table"),
        "{report:?}"
    );
    assert_eq!(report.line, Some(2), "{report:?}");
    config.options.table_z = Some(280.0);
    engine.update_device(config, manual()).unwrap();
    let report = engine
        .dry_run(DryRunRequest {
            homed: Some(true),
            path: true,
            ..text(program)
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    assert!(report.collisions.is_empty(), "{report:?}");
    // The path is the tip's: it ends where the program put the tip.
    let path = &robot(&report).path;
    let last = path.last().unwrap();
    assert!(
        (last.x - 40.0).abs() < 0.5 && (last.y - 600.0).abs() < 0.5 && (last.z - 400.0).abs() < 0.5,
        "{last:?}"
    );
    // Turning, the arm plays the turn from its joint buffer: the tip stays where it is.
    let turning: Vec<_> = path.iter().filter(|p| p.line == Some(4)).collect();
    assert!(turning.len() > 10, "{path:?}");
    let away = turning
        .iter()
        .map(|p| (p.x - 40.0).hypot(p.y - 600.0).hypot(p.z - 400.0))
        .fold(0.0, f64::max);
    assert!(away < 0.5, "{path:?}");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_delta_robots_path_says_how_far_w_is_turned() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        Arc::new(FastSims(Mutex::new(Vec::new()))),
    )
    .await
    .unwrap();
    engine
        .start_demo(Some("delta-x-3".into()), manual())
        .await
        .unwrap();
    // Turned where it stands, then carried across: what the tool holds turns with W.
    let program = "G01 X0 Y0 Z-350 W0 F200\nG01 W90\nG01 X100 W90\n";
    let report = engine
        .dry_run(DryRunRequest {
            homed: Some(true),
            path: true,
            ..text(program)
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let path = &robot(&report).path;
    assert!(
        path.iter().all(|p| p.w.is_some() && p.joints.is_none()),
        "{path:?}"
    );
    // The simulator turns W at the start of a line. The turn on the spot is kept on the
    // path: W is 0 there before it, and 90 before the robot goes across.
    assert!(
        path.iter()
            .any(|p| p.line == Some(1) && near(p.w.unwrap(), 0.0)),
        "{path:?}"
    );
    assert!(
        path.iter()
            .any(|p| near(p.w.unwrap(), 90.0) && p.x < 5.0 && p.line >= Some(2)),
        "{path:?}"
    );
    assert!(near(path.last().unwrap().w.unwrap(), 90.0), "{path:?}");
    engine.shutdown().await;
}

// The same guarded programs that the Academy puts in the editor. Check every
// transition on the TCP path, then run the saved text on the simulated link.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn elbot_academy_transfers() {
    let examples: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/templates/elbot.json")).unwrap();
    for item in examples.as_array().unwrap() {
        let dir = tempfile::tempdir().unwrap();
        let sims = Arc::new(FastSims(Mutex::new(Vec::new())));
        let engine = Engine::with_links(
            dir.path().join("data"),
            dir.path().join("projects"),
            sims.clone(),
        )
        .await
        .unwrap();
        let mut config = engine
            .start_demo(Some("elbot".into()), manual())
            .await
            .unwrap()
            .config;
        config.options.tool_length = Some(60.0);
        config.options.end_effector = EndEffectorKind::Vacuum;
        let id = engine.update_device(config, manual()).unwrap().config.id;
        engine
            .device_action(&id, DeviceAction::Home, manual())
            .await
            .unwrap();
        let lesson = item["id"].as_u64().unwrap();
        for (key, value) in item["vars"].as_object().unwrap() {
            engine
                .set_var(
                    key,
                    serde_json::from_value(value.clone()).unwrap(),
                    true,
                    manual(),
                )
                .unwrap();
        }
        let source = item["source"].as_str().unwrap();
        if lesson == 10 {
            engine.stop_device(&id, manual()).await.unwrap();
            let state = engine
                .send_command_wait(&id, "M463", manual(), None)
                .await
                .unwrap();
            assert!(state.replies.iter().any(|s| s.contains("robot_stop=1")));
            engine
                .device_action(&id, DeviceAction::Home, manual())
                .await
                .unwrap();
            engine
                .set_var("ElbotCount", VarValue::Number(3.0), true, manual())
                .unwrap();
        }
        let report = engine
            .dry_run(DryRunRequest {
                path: true,
                path_points: Some(match lesson {
                    7 => 150,
                    8 => 420,
                    10 => 300,
                    _ => 800,
                }),
                ..text(source)
            })
            .await
            .unwrap();
        assert_eq!(
            report.verdict,
            DryRunVerdict::Completed,
            "lesson {lesson}: {:?} {:?}",
            report.error,
            report.problems
        );
        assert!(report.collisions.is_empty());
        let path = &robot(&report).path;
        let last = path.last().unwrap();
        assert!(near(last.z, 400.0));
        assert_eq!(last.tool, Some(false));
        let events: Vec<_> = path
            .windows(2)
            .filter(|p| p[1].tool != p[0].tool)
            .map(|p| &p[1])
            .collect();
        let expected = item["releases"].as_array().unwrap();
        assert_eq!(events.len(), 2 * expected.len());
        for (&[pick, place], slot) in events.as_chunks::<2>().0.iter().zip(expected) {
            assert_eq!(pick.tool, Some(true));
            assert_eq!(place.tool, Some(false));
            for (p, goal) in [(pick, &item["vars"]["Pick"]["value"]), (place, slot)] {
                assert!(
                    near(p.x, goal["x"].as_f64().unwrap())
                        && near(p.y, goal["y"].as_f64().unwrap())
                        && near(p.z, goal["z"].as_f64().unwrap()),
                    "lesson {lesson}: {p:?} vs {goal}"
                );
            }
        }
        match lesson {
            7 => {
                check_elbot_motion("transfer", path);
                let intro = engine.dry_run(DryRunRequest {
                    path: true, path_points: Some(150),
                    ..text("G90\nG07 X0 Y0 Z0 W0 U-90 R0 F30\nG04 P600\nG01 X5 F10\nG04 P400\nG01 X0\nG04 P500\nM03 D0 W1\nG04 P800\nM05 D0\nG04 P500\n")
                }).await.unwrap();
                assert_eq!(intro.verdict, DryRunVerdict::Completed);
                check_elbot_motion("intro", &robot(&intro).path);
            }
            8 => check_elbot_motion("tray", path),
            9 => check_elbot_motion("stack", path),
            10 => check_elbot_motion("recover", path),
            _ => {}
        }
        let program = engine
            .create_program("Academy", Some(source.to_string()), manual())
            .unwrap();
        engine
            .run_program(
                &program.id,
                RunOptions {
                    default_device: Some(id.clone()),
                    from_line: None,
                },
                manual(),
            )
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(40), async {
            loop {
                if let Some(run) = engine
                    .list_workers()
                    .into_iter()
                    .find(|w| w.program == program.id && w.finished_at.is_some())
                {
                    assert_eq!(run.state, WorkerState::Completed, "{:?}", run.error);
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        let snap = sims.0.lock().unwrap()[0].snapshot();
        assert_eq!(snap["robot"]["outputsSwitchedOn"], expected.len());
        let end = engine.get_device(&id).unwrap().state.robot.unwrap();
        assert!(!end.end_effector.on);
        assert_eq!(end.outputs[0].value, Some(0.0));
        assert_eq!(
            engine.get_var("ElbotCount").unwrap().value,
            VarValue::Number(if lesson == 10 {
                8.0
            } else {
                expected.len() as f64
            })
        );
        if lesson == 10 {
            let repeat = engine.dry_run(text(source)).await.unwrap();
            assert_eq!(repeat.verdict, DryRunVerdict::Failed);
            assert_eq!(robot(&repeat).travel_mm, 0.0);
        }
        engine.shutdown().await;
    }
}

// Compact samples from the simulator, in ms and hundredths of a mm or degree.
// The offline course replays them without opening a project or a connection.
/// The motions the Academy replays are recordings of the simulator: they must still be what it
/// does. Rounding and timing differ a little between computers, so they are compared, not read
/// byte for byte. `UPDATE_FIXTURES=1` records them again.
fn check_elbot_motion(name: &str, path: &[DryRunPoint]) {
    // Time in ms, X Y Z, the tool, then J1 to J6; positions and angles in hundredths.
    let samples: Vec<Vec<f64>> = path
        .iter()
        .map(|p| {
            let round = |v: f64| (v * 100.0).round();
            let mut sample = vec![
                p.t_ms.unwrap() as f64,
                round(p.x),
                round(p.y),
                round(p.z),
                f64::from(u8::from(p.tool.unwrap_or(false))),
            ];
            sample.extend(p.joints.unwrap().map(round));
            sample
        })
        .collect();
    let file = format!(
        "{}/../../fixtures/templates/elbot-{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        let rows: Vec<_> = samples
            .iter()
            .map(|sample| {
                let whole: Vec<i64> = sample.iter().map(|v| *v as i64).collect();
                serde_json::to_string(&whole).unwrap()
            })
            .collect();
        std::fs::write(&file, format!("[\n{}\n]\n", rows.join(",\n"))).unwrap();
        return;
    }
    let kept: Vec<Vec<f64>> =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    if let Err(why) = same_motion(&kept, &samples) {
        panic!(
            "elbot-{name}.json is out of date ({why}): run UPDATE_FIXTURES=1 cargo test \
             -p deltax-core --test dry_run elbot_academy_transfers"
        );
    }
}

/// Each kept sample against the new motion at the same part of its time.
fn same_motion(kept: &[Vec<f64>], new: &[Vec<f64>]) -> std::result::Result<(), String> {
    const TIME: f64 = 0.02;
    const MM: f64 = 5.0;
    const DEGREES: f64 = 2.0;
    let switches = |path: &[Vec<f64>]| path.windows(2).filter(|p| p[0][4] != p[1][4]).count();
    if switches(kept) != switches(new) {
        return Err(format!(
            "the tool switches {} times, not {}",
            switches(new),
            switches(kept)
        ));
    }
    let end = |path: &[Vec<f64>]| path.last().map_or(0.0, |p| p[0]);
    if (end(kept) - end(new)).abs() > TIME * end(kept) {
        return Err(format!("it takes {} ms, not {}", end(new), end(kept)));
    }
    for old in kept {
        let t = old[0] * end(new) / end(kept);
        let after = new.partition_point(|p| p[0] < t).clamp(1, new.len() - 1);
        let (a, b) = (&new[after - 1], &new[after]);
        let part = ((t - a[0]) / (b[0] - a[0]).max(1.0)).clamp(0.0, 1.0);
        let off = |i: usize| (a[i] + (b[i] - a[i]) * part - old[i]).abs() / 100.0;
        if (1..4).any(|i| off(i) > MM) || (5..11).any(|i| off(i) > DEGREES) {
            return Err(format!("it is elsewhere at {} ms", old[0]));
        }
    }
    Ok(())
}

#[test]
fn a_recording_that_moved_is_noticed() {
    let kept: Vec<Vec<f64>> = (0..50)
        .map(|i| {
            let i = f64::from(i);
            vec![
                i * 100.0,
                i * 50.0,
                0.0,
                40000.0,
                0.0,
                i * 10.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
            ]
        })
        .collect();
    assert_eq!(same_motion(&kept, &kept), Ok(()));
    let mut moved = kept.clone();
    moved[20][3] += 1000.0;
    assert!(same_motion(&moved, &kept)
        .unwrap_err()
        .contains("elsewhere at 2000"));
    let mut switched = kept.clone();
    switched[20][4] = 1.0;
    assert!(same_motion(&switched, &kept)
        .unwrap_err()
        .contains("switches"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn elbot_academy_controls() {
    let dir = tempfile::tempdir().unwrap();
    let sims = Arc::new(FastSims(Mutex::new(Vec::new())));
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        sims.clone(),
    )
    .await
    .unwrap();
    let mut config = engine
        .start_demo(Some("elbot".into()), manual())
        .await
        .unwrap()
        .config;
    let id = config.id.clone();
    config.options.end_effector = EndEffectorKind::Vacuum;
    engine.update_device(config.clone(), manual()).unwrap();
    let state = || engine.get_device(&id).unwrap().state.robot.unwrap();
    let act = |action| engine.device_action(&id, action, manual());
    for command in ["Angle", "M463"] {
        let read = engine
            .send_command_wait(&id, command, manual(), None)
            .await
            .unwrap();
        assert!(read.error.is_none(), "{read:?}");
    }
    assert_eq!(state().joints, Some([0.; 6]));
    assert!(state().drives.is_some());
    act(DeviceAction::Home).await.unwrap();
    let ready = "G07 X0 Y0 Z0 W0 U-90 R0 F30";
    for (tool, height) in [(None, 760.), (Some(60.), 700.)] {
        config.options.tool_length = tool;
        engine.update_device(config.clone(), manual()).unwrap();
        if state().homed != HomeState::Homed {
            act(DeviceAction::Home).await.unwrap();
        }
        for command in [ready, "Position", "Angle"] {
            let read = engine
                .send_command_wait(&id, command, manual(), None)
                .await
                .unwrap();
            assert!(read.error.is_none(), "{read:?}");
        }
        assert_eq!(state().joints, Some([0., 0., 0., 0., -90., 0.]));
        assert!(
            near(state().position.unwrap().z, height),
            "{:?}",
            state().position
        );
        for distance in [5., -5.] {
            act(DeviceAction::Jog {
                axis: Axis::X,
                distance,
                feed: Some(20.),
            })
            .await
            .unwrap();
            assert!(
                near(state().position.unwrap().x, distance.max(0.)),
                "{:?}",
                state().position
            );
        }
    }
    sims.0.lock().unwrap()[0].set_input("I0", 1.).unwrap();
    act(DeviceAction::ReadInputs).await.unwrap();
    assert_eq!(state().inputs[0].value, Some(1.));
    for value in [1., 0.] {
        act(DeviceAction::SetOutput {
            index: 0,
            analog: false,
            value,
        })
        .await
        .unwrap();
        assert_eq!(state().outputs[0].value, Some(value));
    }
    let examples: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/templates/elbot.json")).unwrap();
    for name in ["Pick", "Place"] {
        let value: VarValue = serde_json::from_value(examples[0]["vars"][name].clone()).unwrap();
        engine.set_var(name, value.clone(), true, manual()).unwrap();
        assert_eq!(engine.get_var(name).unwrap().value, value);
    }
    engine.shutdown().await;
}
