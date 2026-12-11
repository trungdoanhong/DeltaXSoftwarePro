//! The practice world: a simulated robot's vacuum takes a practice part only when the tool
//! is really on it, the part is then gone from the practice camera's pictures, and a robot
//! that truly stands elsewhere than its calibration says misses.

use deltax_core::*;
use std::sync::Arc;
use std::time::Duration;

async fn open_engine(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts")
}

async fn finished(engine: &Engine, program: &str) -> WorkerInfo {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    loop {
        let done = engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program && !w.state.is_active() && w.finished_at.is_some());
        if let Some(worker) = done {
            return worker;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "program never ended"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn run(engine: &Engine, robot: &str, name: &str, source: &str) -> WorkerInfo {
    let program = engine
        .create_program(name, Some(source.to_string()), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: Some(robot.to_string()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("program starts");
    finished(engine, &program.id).await
}

/// Takes the first part the camera sees and puts it down beside the table's parts.
const PICK_ONE: &str = r#"
G28
detect("Practice", "Parts")
readDetection("Parts", 0, "P")
G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y] Z-340 F2000
G01 Z-380
M03 D4
G04 P100
G01 Z-340
G01 X0 Y-110
G01 Z-380
M05
G04 P100
G01 Z-340
"#;

async fn parts_seen(engine: &Engine) -> usize {
    engine
        .vision_detect("Practice")
        .await
        .expect("a detection")
        .parts
        .len()
}

#[tokio::test(start_paused = true)]
async fn a_part_taken_is_gone_and_a_robot_standing_elsewhere_misses() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    engine
        .vision_practice(false, CommandOrigin::Manual)
        .expect("practice job");
    let robot = engine
        .start_demo(Some("delta-x-3".into()), CommandOrigin::Manual)
        .await
        .expect("simulated robot");
    let id = robot.config.id.clone();
    let before = parts_seen(&engine).await;
    assert_eq!(before, 11);

    // Calibrated and standing where the calibration says: the part is taken, and the
    // camera sees one part less (the one put down lies outside its picture).
    let ended = run(&engine, &id, "pick one", PICK_ONE).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let world = engine.practice_world();
    assert_eq!(
        (world.taken, world.missed, world.put_down),
        (1, 0, 1),
        "{world:?}"
    );
    assert_eq!(world.robots, vec![id.clone()]);
    let taken = &world.events[0];
    assert_eq!(taken.kind, PracticeEventKind::Taken);
    assert!(taken.off_mm.is_some_and(|off| off < 2.0), "{taken:?}");
    assert_eq!(parts_seen(&engine).await, before - 1);
    let count = engine.get_var("Practice.Taken").expect("counted").value;
    assert_eq!(count, VarValue::Number(1.0));

    // The robot truly stands 25 mm further along X than its calibration believes: the
    // program goes where the calibration says and the tool comes down beside the part.
    let mut config = engine.get_device(&id).expect("device").config;
    config.options.sim_place = Some(SimPlace {
        x: 25.0,
        y: 0.0,
        turn: 0.0,
    });
    engine
        .update_device(config, CommandOrigin::Manual)
        .expect("placed");
    let ended = run(&engine, &id, "pick again", PICK_ONE).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let world = engine.practice_world();
    assert_eq!((world.taken, world.missed), (1, 1), "{world:?}");
    let missed = world.events.last().expect("an event");
    assert_eq!(missed.kind, PracticeEventKind::Missed);
    // Reported where the robot believed its tool was, in its own coordinates.
    assert!(missed.y.abs() < 200.0, "{missed:?}");
    assert_eq!(parts_seen(&engine).await, before - 1);

    // Laid out again: every part back, the counts at zero.
    let reset = engine
        .practice_world_reset(CommandOrigin::Manual)
        .expect("reset");
    assert_eq!((reset.taken, reset.missed, reset.put_down), (0, 0, 0));
    assert_eq!(parts_seen(&engine).await, before);

    // The table hangs where the robot truly stands too: robot and camera moved together, the
    // calibration holds again and the part is taken.
    engine
        .vision_set_camera_settings(
            CameraSettings {
                camera: "sim".into(),
                exposure_us: None,
                gain: None,
                hdr: false,
                sim_place: Some(SimPlace {
                    x: 25.0,
                    y: 0.0,
                    turn: 0.0,
                }),
                sim_parts: None,
            },
            CommandOrigin::Manual,
        )
        .expect("the table is placed");
    let ended = run(&engine, &id, "pick moved", PICK_ONE).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let world = engine.practice_world();
    assert_eq!((world.taken, world.missed), (1, 0), "{world:?}");
    engine.shutdown().await;
}
