//! The Elbot arm end to end, against its simulator on a loopback TCP port: connect, Home,
//! moves with the tool turned, STOP and Home again, a drive fault that faults the cell and
//! that only the operator clears, and motors off refused to a program. No hardware.

use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::Arc;
use std::time::Duration;

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

async fn open_engine(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts")
}

async fn eventually<T>(what: &str, secs: u64, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for: {what}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A simulated Elbot, connected. `time_scale` 1 for a jog: its heartbeat is real time.
async fn elbot(engine: &Engine, time_scale: f64) -> (Simulator, DeviceId) {
    let sim = Simulator::spawn(
        "elbot",
        SimOptions {
            time_scale,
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
    assert_eq!(info.config.profile, "elbot");
    (sim, info.config.id)
}

fn robot(engine: &Engine, id: &str) -> RobotState {
    engine
        .get_device(id)
        .unwrap()
        .state
        .robot
        .expect("robot state")
}

fn move_to(x: f64, y: f64, z: f64, v: f64) -> DeviceAction {
    DeviceAction::MoveTo {
        target: PositionTarget {
            x: Some(x),
            y: Some(y),
            z: Some(z),
            v: Some(v),
            ..PositionTarget::default()
        },
        relative: false,
        motion: Some(MotionParams {
            feed: Some(300.0),
            accel: Some(3000.0),
            ..MotionParams::default()
        }),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn connect_home_move_stop_and_a_drive_fault() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 40.0).await;
    let state = robot(&engine, &id);
    assert_eq!(state.motors_enabled, Some(true));
    assert!(state.drives.is_some_and(|d| d.fault.is_none()));

    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home");
    let state = robot(&engine, &id);
    assert_eq!(state.homed, HomeState::Homed);
    let p = state.position.expect("position");
    assert!(
        (p.y - 855.0).abs() < 0.01 && (p.z - 875.0).abs() < 0.01,
        "{p:?}"
    );

    // A move with the tool turned about Z.
    engine
        .device_action(&id, move_to(100.0, 700.0, 600.0, 30.0), manual())
        .await
        .expect("move");
    let snap = sim.snapshot();
    assert!((snap["position"]["v"].as_f64().unwrap() - 30.0).abs() < 0.01);
    assert!((snap["position"]["z"].as_f64().unwrap() - 600.0).abs() < 0.01);

    // STOP, then Home again resumes the arm.
    engine.stop_device(&id, manual()).await.expect("stop");
    eventually("the stop latch", 5, || {
        robot(&engine, &id).stopped.then_some(())
    })
    .await;
    let refused = engine
        .device_action(&id, move_to(0.0, 700.0, 600.0, 0.0), manual())
        .await
        .unwrap_err();
    assert!(
        matches!(refused.code, ErrorCode::Stopped | ErrorCode::NotHomed),
        "{refused:?}"
    );
    let home = engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home after STOP");
    assert_eq!(home.commands[0].text, "Emergency:Resume");
    assert!(!robot(&engine, &id).stopped);

    // A drive faults: the cell faults, Home is refused until the operator clears it.
    sim.set_input("fault", 2.0).unwrap();
    let fault = eventually("the cell fault", 5, || engine.cell_state().fault).await;
    assert_eq!(fault.code, ErrorCode::DriveFault);
    assert_eq!(fault.device.as_deref(), Some(id.as_str()));
    // The fault stops the cell: the robot is latched as after STOP.
    eventually("the cell's STOP", 5, || {
        robot(&engine, &id).stopped.then_some(())
    })
    .await;
    // Once the stop has settled, Home is refused.
    let refused = loop {
        let err = engine
            .device_action(&id, DeviceAction::Home, manual())
            .await
            .unwrap_err();
        if err.code != ErrorCode::Busy {
            break err;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(
        matches!(refused.code, ErrorCode::DriveFault | ErrorCode::CellFaulted),
        "{refused:?}"
    );
    // The operator checks the arm and resets the cell; Home still waits for the drives.
    engine
        .cell_reset_fault(true, manual())
        .expect("the operator resets the cell");
    let refused = engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::DriveFault);
    // Clearing the drive fault is the operator's, from the console.
    let program = CommandOrigin::Script {
        program: ProgramId::from("p1"),
    };
    let refused = engine
        .send_command_wait(&id, "M208", program.clone(), None)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ConfirmRequired);
    engine
        .send_command_wait(&id, "M208", manual(), None)
        .await
        .expect("M208");
    assert!(robot(&engine, &id)
        .drives
        .is_some_and(|d| d.fault.is_none()));
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home after the fault");
    assert_eq!(robot(&engine, &id).homed, HomeState::Homed);

    // Motors off is the operator's: a program is refused it.
    let refused = engine
        .device_action(&id, DeviceAction::SetMotors { enabled: false }, program)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ConfirmRequired);
    engine.shutdown().await;
}

/// Hold-to-jog on the Elbot is the firmware's jog: one start, heartbeats while the button is
/// held, a stop and a position question when it is let go; the arm moves only meanwhile.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hold_to_jog_drives_the_firmware_jog() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 1.0).await;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home");
    // Away from the straight wrist of the home pose.
    engine
        .device_action(&id, move_to(0.0, 700.0, 600.0, 0.0), manual())
        .await
        .expect("move");

    let lease = engine
        .jog_start(
            JogHoldRequest {
                device: id.clone(),
                axis: Axis::X,
                direction: 1,
                feed: Some(40.0),
                joint: None,
                tool_frame: false,
            },
            manual(),
        )
        .await
        .expect("jog starts");
    assert_eq!(sim.snapshot()["jogging"], true);
    for _ in 0..6 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        engine.jog_pulse(lease.id).unwrap();
    }
    // The app follows the arm while the button is held, not only once it is let go.
    let moving = robot(&engine, &id).position.unwrap().x;
    assert!(moving > 5.0, "{moving}");
    assert!(sim.snapshot()["jogging"] == true);
    engine.jog_stop(lease.id).await.unwrap();
    eventually("the jog to stop", 5, || {
        (sim.snapshot()["jogging"] == false).then_some(())
    })
    .await;
    let x = sim.snapshot()["position"]["x"].as_f64().unwrap();
    // About 0.6 s at 40 mm/s, until the stop.
    assert!((15.0..40.0).contains(&x), "{x}");
    // The app read where the arm stopped.
    eventually("the position read after the jog", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.x - x).abs() < 0.01).then_some(())
    })
    .await;
    assert!(!robot(&engine, &id).moving);

    // Without pulses the hold ends by itself and the arm stops.
    let lease = engine
        .jog_start(
            JogHoldRequest {
                device: id.clone(),
                axis: Axis::Z,
                direction: -1,
                feed: Some(20.0),
                joint: None,
                tool_frame: false,
            },
            manual(),
        )
        .await
        .expect("jog starts");
    eventually("the jog to stop without pulses", 5, || {
        (sim.snapshot()["jogging"] == false).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(engine.jog_pulse(lease.id).is_err());
    let z = sim.snapshot()["position"]["z"].as_f64().unwrap();
    assert!((590.0..600.0).contains(&z), "{z}");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_held_joint_turns_alone_and_the_app_reads_its_angles() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 1.0).await;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home");
    let before = robot(&engine, &id).joints.expect("joints read at Home");
    let lease = engine
        .jog_start(
            JogHoldRequest {
                device: id.clone(),
                axis: Axis::X,
                direction: -1,
                feed: Some(20.0),
                joint: Some(1),
                tool_frame: false,
            },
            manual(),
        )
        .await
        .expect("joint jog starts");
    assert_eq!(sim.snapshot()["jogging"], true);
    for _ in 0..5 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        engine.jog_pulse(lease.id).unwrap();
    }
    engine.jog_stop(lease.id).await.unwrap();
    eventually("the jog to stop", 5, || {
        (sim.snapshot()["jogging"] == false).then_some(())
    })
    .await;
    let turned = sim.snapshot()["joints"][0].as_f64().unwrap();
    // About half a second at 20 degrees/s, the other way.
    assert!((-15.0..-5.0).contains(&turned), "{turned}");
    // The app read the angles back: only joint 1 moved.
    let after = eventually("the angles read after the jog", 5, || {
        let q = robot(&engine, &id).joints?;
        ((q[0] - turned).abs() < 0.01).then_some(q)
    })
    .await;
    for k in 1..6 {
        assert!((after[k] - before[k]).abs() < 0.01, "{after:?} {before:?}");
    }
    // An arm has joints 1 to 6.
    let refused = engine
        .jog_start(
            JogHoldRequest {
                device: id.clone(),
                axis: Axis::X,
                direction: 1,
                feed: Some(500.0),
                joint: Some(9),
                tool_frame: false,
            },
            manual(),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidArgument, "{refused:?}");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_picks_and_places_with_the_tool_turned() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 20.0).await;
    // Home, tool straight down over the pick, suction on, up, turned a quarter about Z over
    // the place, down, off; then back by joint angles to a pose of its own.
    let source = "\
G28
G01 X0 Y700 Z400 W180 U0 V0 F200
G01 Z300
M03 D0 W1
G01 Z400
G01 X300 Y600 V90
G01 Z300
M05 D0
G01 Z400
G07 X30 Y10 Z-10 W0 U-60 R0
#Done = 1
";
    let program = engine
        .create_program("Elbot pick", Some(source.to_string()), manual())
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: Some(id.clone()),
                from_line: None,
            },
            manual(),
        )
        .expect("program starts");
    let ended = eventually("the program to finish", 30, || {
        engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && !w.state.is_active() && w.finished_at.is_some())
    })
    .await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    // The suction cup went on and off once.
    assert_eq!(sim.snapshot()["robot"]["outputsSwitchedOn"], 1);
    // The arm ended at the joint angles asked for, and the app knows them and the pose.
    let joints: Vec<f64> = sim.snapshot()["joints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let want = [30.0, 10.0, -10.0, 0.0, -60.0, 0.0];
    for (got, want) in joints.iter().zip(want) {
        assert!((got - want).abs() < 0.01, "{joints:?}");
    }
    let state = eventually("the angles read after G07", 5, || {
        let r = robot(&engine, &id);
        let q = r.joints?;
        ((q[0] - 30.0).abs() < 0.01).then_some(r)
    })
    .await;
    let at = state.position.expect("position read after G07");
    let sim_at = &sim.snapshot()["position"];
    assert!(
        (at.x - sim_at["x"].as_f64().unwrap()).abs() < 0.01
            && (at.z - sim_at["z"].as_f64().unwrap()).abs() < 0.01,
        "{at:?} {sim_at}"
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn from_the_ready_pose_every_axis_jogs_and_the_tool_turns_past_half_a_turn() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 20.0).await;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home");
    // From Home's straight wrist a step along X is refused by the arm.
    let jog = |axis, distance| DeviceAction::Jog {
        axis,
        distance,
        feed: None,
    };
    assert!(engine
        .device_action(&id, jog(Axis::X, 5.0), manual())
        .await
        .is_err());
    // Held, X+ is ended by the arm at once; the next pulse says why instead of nothing.
    let lease = engine
        .jog_start(
            JogHoldRequest {
                device: id.clone(),
                axis: Axis::X,
                direction: 1,
                feed: None,
                joint: None,
                tool_frame: false,
            },
            manual(),
        )
        .await
        .expect("jog starts");
    let why = eventually("the hold to end with a reason", 5, || {
        engine.jog_pulse(lease.id).err()
    })
    .await;
    assert_eq!(why.code, ErrorCode::OutOfWorkspace, "{why:?}");
    assert!(why.message.contains("IK"), "{why:?}");
    engine.jog_stop(lease.id).await.unwrap();
    assert!(robot(&engine, &id).position.unwrap().x.abs() < 0.01);
    // The Control panel's Ready pose: joint 5 at -90, the tool straight down.
    let record = engine
        .send_command_wait(&id, "G07 X0 Y0 Z0 W0 U-90 R0", manual(), None)
        .await
        .expect("ready pose");
    assert_eq!(record.state, CommandState::Done, "{record:?}");
    let at = eventually("the pose read after G07", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.y - 740.0).abs() < 0.01).then_some(p)
    })
    .await;
    assert!((at.z - 760.0).abs() < 0.01 && at.w == Some(180.0), "{at:?}");
    // Every axis steps from here, and W+ goes on past 180.
    for (axis, distance) in [
        (Axis::X, 5.0),
        (Axis::Y, -5.0),
        (Axis::Z, -5.0),
        (Axis::U, 5.0),
        (Axis::V, 5.0),
        (Axis::W, 5.0),
    ] {
        engine
            .device_action(&id, jog(axis, distance), manual())
            .await
            .unwrap_or_else(|e| panic!("{axis:?} {distance}: {e:?}"));
    }
    let w = robot(&engine, &id).position.and_then(|p| p.w).unwrap();
    assert!((w + 175.0).abs() < 0.01, "{w}");
    let sim_w = sim.snapshot()["position"]["w"].as_f64().unwrap();
    assert!((sim_w + 175.0).abs() < 0.01, "{sim_w}");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_app_moves_reads_and_turns_the_tip_of_a_tool() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 1.0).await;
    // A suction cup 150 mm long, 40 mm off the flange's axis.
    let mut config = engine.get_device(&id).unwrap().config;
    config.options.tool_length = Some(150.0);
    config.options.tool_offset = Some([40.0, 0.0]);
    engine.update_device(config, manual()).unwrap();
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home");
    engine
        .send_command_wait(&id, "G07 X0 Y0 Z0 W0 U-90 R0", manual(), None)
        .await
        .expect("ready pose");
    // The flange is at X0 Y740 Z760 with the tool straight down: the tip is 150 below and
    // 40 along the flange's X.
    let tip = eventually("the tip read after G07", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.z - 610.0).abs() < 0.01).then_some(p)
    })
    .await;
    assert!(
        (tip.x - 40.0).abs() < 0.01 && (tip.y - 740.0).abs() < 0.01,
        "{tip:?}"
    );

    // A move of the tip: the arm's flange ends 150 above it.
    engine
        .send_command_wait(&id, "G01 X40 Y600 Z300 W180 U0 V0 F200", manual(), None)
        .await
        .expect("move");
    let flange = sim.snapshot()["position"].clone();
    assert!(
        (flange["z"].as_f64().unwrap() - 450.0).abs() < 0.01,
        "{flange}"
    );
    assert!((flange["x"].as_f64().unwrap()).abs() < 0.01, "{flange}");

    // Held, a turn about Z turns about the tip: it stays where it is.
    let lease = engine
        .jog_start(
            JogHoldRequest {
                device: id.clone(),
                axis: Axis::V,
                direction: 1,
                feed: None,
                joint: None,
                tool_frame: false,
            },
            manual(),
        )
        .await
        .expect("jog starts");
    for _ in 0..8 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        engine.jog_pulse(lease.id).unwrap();
    }
    engine.jog_stop(lease.id).await.unwrap();
    let after = eventually("the position read after the jog", 5, || {
        let p = robot(&engine, &id).position?;
        (p.v.unwrap_or(0.0) > 5.0).then_some(p)
    })
    .await;
    assert!(
        (after.x - 40.0).abs() < 0.5
            && (after.y - 600.0).abs() < 0.5
            && (after.z - 300.0).abs() < 0.5,
        "{after:?}"
    );
    // The flange swung round the tip, still 40 mm from it across.
    let swung = sim.snapshot()["position"].clone();
    let (fx, fy) = (swung["x"].as_f64().unwrap(), swung["y"].as_f64().unwrap());
    assert!((fy - 600.0).abs() > 5.0, "{swung}");
    assert!(
        ((fx - after.x).hypot(fy - after.y) - 40.0).abs() < 0.5,
        "{swung}"
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_held_jog_in_the_tools_frame_moves_along_the_tool() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (_sim, id) = elbot(&engine, 1.0).await;
    let mut config = engine.get_device(&id).unwrap().config;
    config.options.tool_length = Some(100.0);
    engine.update_device(config, manual()).unwrap();
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home");
    engine
        .send_command_wait(&id, "G07 X0 Y0 Z0 W0 U-90 R0", manual(), None)
        .await
        .expect("ready pose");
    let before = eventually("the tip read after G07", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.z - 660.0).abs() < 0.01).then_some(p)
    })
    .await;
    // The tool points down: along its +Z the tip goes down, and stays over the same spot.
    let lease = engine
        .jog_start(
            JogHoldRequest {
                device: id.clone(),
                axis: Axis::Z,
                direction: 1,
                feed: Some(20.0),
                joint: None,
                tool_frame: true,
            },
            manual(),
        )
        .await
        .expect("jog starts");
    for _ in 0..6 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        engine.jog_pulse(lease.id).unwrap();
    }
    engine.jog_stop(lease.id).await.unwrap();
    let after = eventually("the position read after the jog", 5, || {
        let p = robot(&engine, &id).position?;
        (p.z < before.z - 5.0 && !robot(&engine, &id).moving).then_some(p)
    })
    .await;
    assert!(
        (after.x - before.x).abs() < 0.5 && (after.y - before.y).abs() < 0.5,
        "{before:?} {after:?}"
    );
    engine.shutdown().await;
}

/// Run `source` as a program on `id` and wait for its end.
async fn run_to_end(engine: &Engine, id: &str, name: &str, source: &str) -> WorkerInfo {
    let program = engine
        .create_program(name, Some(source.to_string()), manual())
        .expect("program saved");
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
    eventually("the program to finish", 30, || {
        engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && !w.state.is_active() && w.finished_at.is_some())
    })
    .await
}

fn flange(sim: &Simulator) -> [f64; 3] {
    let at = &sim.snapshot()["position"];
    ["x", "y", "z"].map(|k| at[k].as_f64().unwrap())
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_picks_its_tool_and_writes_its_moves_on_a_jig() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 20.0).await;
    let mut config = engine.get_device(&id).unwrap().config;
    config.options.tools = vec![
        NamedTool {
            name: "Gripper".into(),
            length: 50.0,
            offset: None,
            mass: Some(0.8),
        },
        NamedTool {
            name: "Gun".into(),
            length: 150.0,
            offset: Some([20.0, 0.0]),
            mass: Some(1.5),
        },
    ];
    config.options.tool_name = Some("gripper".into());
    // A jig turned a quarter about Z: its X runs along the robot's Y.
    config.options.frames = vec![WorkFrame {
        name: "Jig".into(),
        origin: [100.0, 600.0, 300.0],
        x_point: [100.0, 700.0, 300.0],
        plane_point: [0.0, 600.0, 300.0],
    }];
    let saved = engine.update_device(config, manual()).unwrap().config;
    // The named tool in use is the tip everything reads.
    assert_eq!(saved.options.tool_name.as_deref(), Some("Gripper"));
    assert_eq!(saved.options.tool_length, Some(50.0));
    assert_eq!(saved.options.tool_offset, None);

    let source = "\
G28
G01 X0 Y700 Z400 W180 U0 V0 F200
useTool(\"Gun\")
useFrame(\"Jig\")
G01 X10 Y20 Z5 W180 U0 V0
useFrame()
G01 Z400
";
    let ended = run_to_end(&engine, &id, "On the jig", source).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    let options = engine.get_device(&id).unwrap().config.options;
    assert_eq!(options.tool_name.as_deref(), Some("Gun"));
    assert_eq!(
        (options.tool_length, options.tool_offset),
        (Some(150.0), Some([20.0, 0.0]))
    );
    assert_eq!(options.frame_name, None);
    // The gun's tip went to the jig's (10, 20, 5), the robot's (80, 610, 305), turned a
    // quarter with the jig: the flange stands 150 above it and 20 back along the robot's Y.
    let state = robot(&engine, &id);
    let p = state.position.unwrap();
    assert!(near([p.x, p.y, p.z], [80.0, 610.0, 400.0]), "{p:?}");
    assert!(
        near(flange(&sim), [80.0, 590.0, 550.0]),
        "{:?}",
        flange(&sim)
    );

    // The jig moved 50 mm along the robot's X: its three points taught again, the same
    // program reaches the same spot on it.
    let mut config = engine.get_device(&id).unwrap().config;
    config.options.frames[0] = WorkFrame {
        name: "Jig".into(),
        origin: [150.0, 600.0, 300.0],
        x_point: [150.0, 700.0, 300.0],
        plane_point: [50.0, 600.0, 300.0],
    };
    engine.update_device(config, manual()).unwrap();
    let source = "\
useFrame(\"Jig\")
G01 X10 Y20 Z5 W180 U0 V0
useFrame()
";
    let ended = run_to_end(&engine, &id, "On the moved jig", source).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    assert!(
        near(flange(&sim), [130.0, 590.0, 455.0]),
        "{:?}",
        flange(&sim)
    );

    // A tool the robot does not have stops the program there.
    let ended = run_to_end(&engine, &id, "Wrong tool", "useTool(\"Torch\")\nG01 Z500\n").await;
    assert_eq!(ended.state, WorkerState::Failed);
    let error = format!("{:?}", ended.error);
    assert!(error.contains("Torch"), "{error}");
    assert!(
        near(flange(&sim), [130.0, 590.0, 455.0]),
        "{:?}",
        flange(&sim)
    );
    engine.shutdown().await;
}
