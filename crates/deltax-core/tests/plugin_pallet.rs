//! Delta X Pallet end to end: the trial programs the plugin writes, run on the simulated
//! Elbot as a program of the project.
//!
//! - `pallet-elbot.gscript`: three interlocked layers of 500 × 300 × 200 boxes on a EUR pallet
//!   in the work frame "Pallet", picked at the taught point `PalletPick` with the named tool
//!   "Gripper". Every box is let go at its place, at its layer's height.
//! - `pallet-resume-elbot.gscript`: the same pallet's own program (not the try), told to end
//!   when the pallet is full: from a count of 15 kept in the project it puts down boxes 16 to
//!   18 at their places and ends.
//! - `pallet-tending-elbot.gscript`: three raw parts from a tray into a machine's chuck and
//!   back, on the arm's outputs.
//!
//! The plugin's tests keep them equal to what it writes (`plugins/pallet/src/pallet.test.ts`).

use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/../../fixtures/plugins/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).expect("fixture")
}

const TOOL: f64 = 120.0;

/// A simulated Elbot on a loopback port, connected, with the tool "Gripper" and the pallet's
/// work frame (the plugin's test robot).
async fn elbot(dir: &tempfile::TempDir) -> (Arc<Engine>, Simulator, String) {
    let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts");
    let sim = Simulator::spawn(
        "elbot",
        SimOptions {
            time_scale: 40.0,
            start_homed: false,
        },
    )
    .expect("simulator starts");
    let addr = sim.serve_tcp("127.0.0.1:0").await.expect("tcp served");
    let info = engine
        .quick_connect(
            LinkConfig::Tcp {
                host: addr.ip().to_string(),
                port: addr.port(),
            },
            Some("elbot".to_string()),
            manual(),
        )
        .await
        .expect("Elbot connects");
    let id = info.config.id.clone();
    assert_eq!(id, "robot0", "the fixtures are written for robot0");
    let mut config = info.config;
    config.options.tools = vec![NamedTool {
        name: "Gripper".into(),
        length: TOOL,
        offset: None,
        mass: None,
    }];
    config.options.tool_name = Some("Gripper".into());
    config.options.frames = vec![WorkFrame {
        name: "Pallet".into(),
        origin: [-600.0, 250.0, 0.0],
        x_point: [600.0, 250.0, 0.0],
        plane_point: [-600.0, 650.0, 0.0],
    }];
    engine.update_device(config, manual()).unwrap();
    (engine, sim, id)
}

fn point(engine: &Engine, name: &str, p: [f64; 3]) {
    engine
        .set_var(
            name,
            VarValue::Point3(Point3 {
                x: p[0],
                y: p[1],
                z: p[2],
                ..Default::default()
            }),
            true,
            manual(),
        )
        .unwrap();
}

/// The gripper's tip where the simulator's flange is, and whether output D0 is on.
fn tip(sim: &Simulator) -> ([f64; 3], bool) {
    let snap = sim.snapshot();
    let p = &snap["position"];
    let at = ["x", "y", "z"].map(|k| p[k].as_f64().unwrap());
    let r = deltax_protocol::arm::rotation(["w", "u", "v"].map(|k| p[k].as_f64().unwrap()));
    let tip = [0, 1, 2].map(|i| at[i] + r[i][2] * TOOL);
    let d0 = &snap["outputs"]["digital"][0];
    let on = d0
        .as_bool()
        .or_else(|| d0.as_f64().map(|v| v > 0.0))
        .unwrap_or(false);
    (tip, on)
}

/// Runs the fixture as a program and gives the tip each time the gripper let go.
async fn run(engine: &Engine, sim: &Simulator, id: &str, name: &str) -> Vec<[f64; 3]> {
    // The engineer has read it and checked it: the robot is on TCP, not the app's own
    // simulator, so the program's #Checked guard holds until this line is changed.
    let source = fixture(name).replacen("\n#Checked = 0\n", "\n#Checked = 1\n", 1);
    let checked = engine.gscript_validate(&source);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let program = engine
        .create_program(name, Some(source), manual())
        .expect("program saved");
    let done = Arc::new(AtomicBool::new(false));
    let watcher = {
        let (sim, done) = (sim.clone(), done.clone());
        tokio::spawn(async move {
            let mut released = Vec::new();
            let mut was = false;
            while !done.load(Ordering::SeqCst) {
                let (at, on) = tip(&sim);
                if was && !on {
                    released.push(at);
                }
                was = on;
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            released
        })
    };
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: Some(id.to_string()),
                from_line: None,
            },
            manual(),
        )
        .expect("program starts");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(240);
    let ended =
        loop {
            if let Some(w) = engine.list_workers().into_iter().find(|w| {
                w.program == program.id && !w.state.is_active() && w.finished_at.is_some()
            }) {
                break w;
            }
            assert!(tokio::time::Instant::now() < deadline, "{name} did not end");
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
    done.store(true, Ordering::SeqCst);
    let released = watcher.await.unwrap();
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    released
}

fn number(engine: &Engine, name: &str) -> f64 {
    engine.get_var(name).unwrap().value.as_number().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pallet_in_a_work_frame_is_filled_box_by_box() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, sim, id) = elbot(&dir).await;
    point(&engine, "PalletPick", [800.0, -200.0, 400.0]);
    let released = run(&engine, &sim, &id, "pallet-elbot.gscript").await;

    // 3 layers of 6 boxes, counted.
    assert_eq!(number(&engine, "PalletA_Try"), 18.0);
    assert_eq!(released.len(), 18, "{released:?}");
    // The first box of the first layer: from the corner X max, Y max of the pallet, a turned
    // box at (1050, 550) on the pallet, its top 200 above the boards: the robot's (450, 800, 200).
    let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.5);
    assert!(
        near(released[0], [450.0, 800.0, 200.0]),
        "{:?}",
        released[0]
    );
    for (n, at) in released.iter().enumerate() {
        let top = 200.0 * (n / 6 + 1) as f64;
        assert!((at[2] - top).abs() < 0.5, "box {n} let go at {at:?}");
        // On the pallet: X −600 to 600, Y 250 to 1050.
        assert!(
            at[0] > -600.0 && at[0] < 600.0 && at[1] > 250.0 && at[1] < 1050.0,
            "box {n} at {at:?}"
        );
    }
    // The second layer is the first turned half a turn: its lengthwise boxes now lie along
    // the far side, and the first of them from the corner is at (950, 650) on the pallet, the
    // robot's (350, 900).
    assert!(
        near(released[6], [350.0, 900.0, 400.0]),
        "{:?}",
        released[6]
    );
    // No two boxes of a layer at one place.
    for layer in released.chunks(6) {
        for (i, a) in layer.iter().enumerate() {
            for b in &layer[i + 1..] {
                assert!((a[0] - b[0]).hypot(a[1] - b[1]) > 200.0, "{a:?} {b:?}");
            }
        }
    }
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_machine_is_fed_from_a_tray_and_the_parts_go_back() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, sim, id) = elbot(&dir).await;
    point(&engine, "PalletRaw", [-300.0, 600.0, 200.0]);
    point(&engine, "PalletChuck", [300.0, 700.0, 400.0]);
    let released = run(&engine, &sim, &id, "pallet-tending-elbot.gscript").await;

    assert_eq!(number(&engine, "TendA_TrySlot"), 3.0);
    assert_eq!(number(&engine, "TendA_TryIn"), 0.0);
    // Let go in the chuck, then (after the next part) back in the slot: chuck, chuck, slot 0,
    // chuck, slot 1, slot 2.
    let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.5);
    let chuck = [300.0, 700.0, 400.0];
    let slot = |n: f64| [-300.0 + 60.0 * n, 600.0, 200.0];
    let expected = [chuck, slot(0.0), chuck, slot(1.0), chuck, slot(2.0)];
    assert_eq!(released.len(), expected.len(), "{released:?}");
    for (at, want) in released.iter().zip(expected) {
        assert!(near(*at, want), "{at:?} instead of {want:?}");
    }
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_program_goes_on_from_the_count_kept_in_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, sim, id) = elbot(&dir).await;
    point(&engine, "PalletPick", [800.0, -200.0, 400.0]);
    // 15 boxes were put down before a stop and a restart.
    engine
        .set_var("PalletA_Done", VarValue::Number(15.0), true, manual())
        .unwrap();
    let released = run(&engine, &sim, &id, "pallet-resume-elbot.gscript").await;
    assert_eq!(number(&engine, "PalletA_Done"), 18.0);
    assert_eq!(number(&engine, "PalletA_Full"), 1.0);
    // Boxes 16 to 18: the last three of the third layer (laid like the first), at its top.
    assert_eq!(released.len(), 3, "{released:?}");
    for at in &released {
        assert!((at[2] - 600.0).abs() < 0.5, "{at:?}");
    }
    // The last box of a first-kind layer: (250, 150) on the pallet, the robot's (−350, 400).
    let last = released[2];
    assert!(
        (last[0] + 350.0).abs() < 0.5 && (last[1] - 400.0).abs() < 0.5,
        "{last:?}"
    );
    engine.shutdown().await;
}
