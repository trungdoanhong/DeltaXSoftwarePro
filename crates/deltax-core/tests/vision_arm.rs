//! A camera on the robot's arm, through the engine: the robot (a simulator) takes the
//! camera over a table wider than one picture, and every picture gives the parts where they
//! really are. At another height, or before the robot is homed, the camera gives no
//! positions. No hardware.

use deltax_core::vision::scene::{Scene, SceneItem};
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::Arc;
use std::time::Duration;

const FAST: f64 = 40.0;

async fn open_engine(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts")
}

async fn fast_robot(engine: &Engine) -> (Simulator, String) {
    let sim = Simulator::spawn(
        "delta-x-3",
        SimOptions {
            time_scale: FAST,
            start_homed: false,
        },
    )
    .expect("simulator starts");
    let addr = sim.serve_tcp("127.0.0.1:0").await.expect("tcp served");
    let link = LinkConfig::Tcp {
        host: addr.ip().to_string(),
        port: addr.port(),
    };
    let info = engine
        .quick_connect(link, Some("delta-x-3".into()), CommandOrigin::Manual)
        .await
        .expect("robot connects");
    (sim, info.config.id)
}

/// Run `source` on the robot and wait for it to complete.
async fn run(engine: &Engine, robot: &str, name: &str, source: &str) {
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
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let done = engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && !w.state.is_active() && w.finished_at.is_some());
        if let Some(worker) = done {
            assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "{name} never ended");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The table items the parts are, each at most `within` mm off, none twice.
fn matched<'a>(items: &'a [SceneItem], parts: &[FoundPart], within: f64) -> Vec<&'a SceneItem> {
    let mut seen: Vec<&SceneItem> = Vec::new();
    for part in parts {
        let (x, y) = (part.x.unwrap(), part.y.unwrap());
        let (item, off) = items
            .iter()
            .filter(|i| i.kind == part.name)
            .map(|i| (i, (i.x - x).hypot(i.y - y)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("a part of the table");
        assert!(off <= within, "{} {off:.2} mm off", part.name);
        assert!(!seen.iter().any(|s| std::ptr::eq(*s, item)), "listed twice");
        seen.push(item);
    }
    seen
}

const LOOK_FROM: &str = r#"
G01 X[#AtX] Y[#AtY] Z-340 F400
detect("Arm practice", "Arm")
#Seen = #VisionLists.Arm.Count
readDetection("Arm", 0, "P")
#First.X = #VisionItems.P.X
#First.Y = #VisionItems.P.Y
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_camera_on_the_arm_finds_the_parts_wherever_the_robot_takes_it() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let job = engine
        .vision_practice_wide(CommandOrigin::Manual)
        .expect("practice jobs");
    assert_eq!(job.name, vision::ARM_PRACTICE_JOB);
    let (_sim, robot) = fast_robot(&engine).await;

    // Connected but not homed: the robot does not know where it is.
    let refused = engine
        .vision_detect(&job.name)
        .await
        .expect_err("not homed");
    assert_eq!(refused.code, ErrorCode::NotHomed, "{refused:?}");

    run(&engine, &robot, "Home", "G28\nG01 Z-340 F400\n").await;
    let table = Scene::wide();
    let mut everything: Vec<&SceneItem> = Vec::new();
    let places = [[-110.0, 5.0], [-40.0, -10.0], [40.0, 10.0], [100.0, 0.0]];
    for (n, at) in places.into_iter().enumerate() {
        engine
            .set_var("AtX", VarValue::Number(at[0]), false, CommandOrigin::Manual)
            .unwrap();
        engine
            .set_var("AtY", VarValue::Number(at[1]), false, CommandOrigin::Manual)
            .unwrap();
        run(&engine, &robot, &format!("Look {n}"), LOOK_FROM).await;
        // The program's picture: its first part is a real one, where it is.
        let first = [
            engine
                .get_var("First.X")
                .unwrap()
                .value
                .as_number()
                .unwrap(),
            engine
                .get_var("First.Y")
                .unwrap()
                .value
                .as_number()
                .unwrap(),
        ];
        assert!(
            table
                .items
                .iter()
                .any(|i| (i.x - first[0]).hypot(i.y - first[1]) < 0.5),
            "from {at:?} the first part is at {first:?}"
        );
        // Another picture from the same place, read whole.
        let seen = engine.vision_detect(&job.name).await.expect("a picture");
        assert_eq!(
            engine.get_var("Seen").unwrap().value.as_number(),
            Some(seen.parts.len() as f64)
        );
        let view = table.seen_from(
            [at[0] + vision::ARM_MOUNT[0], at[1] + vision::ARM_MOUNT[1]],
            0.0,
        );
        let shown = table.items.iter().filter(|i| view.shows(i, 2.0)).count();
        let found = matched(&table.items, &seen.parts, 0.5);
        assert_eq!(found.len(), shown, "from {at:?}");
        for item in found {
            if !everything.iter().any(|s| std::ptr::eq(*s, item)) {
                everything.push(item);
            }
        }
    }
    assert_eq!(everything.len(), table.items.len(), "the whole table");

    // Lower than at the calibration: refused, the program stops and says why.
    run(&engine, &robot, "Down", "G01 X0 Y0 Z-370 F400\n").await;
    let refused = engine.vision_detect(&job.name).await.expect_err("other Z");
    assert!(refused.message.contains("-370.0"), "{refused:?}");
    engine.shutdown().await;
}
