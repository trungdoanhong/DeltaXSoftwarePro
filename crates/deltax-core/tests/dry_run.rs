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
        let LinkConfig::Simulated { model } = config else {
            return Err(Error::unsupported("only simulators here"));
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

    // The example as it is: its first check stops it, on its line.
    let report = engine.dry_run(text(&pick_example())).await.unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Failed, "{report:?}");
    let error = report.error.as_ref().unwrap();
    assert!(error.message.contains("Check the positions"), "{error:?}");
    assert_eq!(error.line, Some(14));
    assert_eq!(robot(&report).travel_mm, 0.0);

    // Checked: it picks and places. The source has no G28 of its own any more, so it starts
    // where the robot stands.
    let checked = pick_example()
        .replace("#Checked = 0", "#Checked = 1")
        .replace("G28                          ; home first\n", "");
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
        .find(|v| v.name == "Place.X")
        .expect("a variable the run made");
    assert_eq!(place.before, None);
    assert_eq!(place.after, VarValue::Number(60.0));

    // The app is as it was: no variable, no program, no line sent, the robot where it stood.
    assert!(engine.get_var("Place.X").is_err());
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
    let program = std::fs::read_to_string(path)
        .unwrap()
        .replace("#Checked = 0", "#Checked = 1");
    let mut job = engine.vision_practice(false, manual()).unwrap();

    // The practice camera draws the table under the twin's robot: every part is moved.
    let report = engine.dry_run(text(&program)).await.unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let count = report
        .variables
        .iter()
        .find(|v| v.name == "Count")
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
    assert!(engine.get_var("Count").is_err());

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
    engine.shutdown().await;
}
