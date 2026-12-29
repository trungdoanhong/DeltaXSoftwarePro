//! The Elbot arm end to end, against its simulator on a loopback TCP port: connect, Home,
//! moves with the tool turned, STOP and Home again, a drive fault that faults the cell and
//! that only the operator clears, and motors off refused to a program. No hardware.

use deltax_core::dry_run::{DryRunRequest, DryRunVerdict};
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn home_review_follows_the_reported_pose_and_cannot_cross_interfaces() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 40.0).await;
    let review = || engine.review_elbot_home(&id, manual()).unwrap();
    let wrong_origin = engine
        .save_elbot_home(review(), CommandOrigin::Api)
        .await
        .unwrap_err();
    assert_eq!(wrong_origin.code, ErrorCode::ConfirmRequired);

    // A separate simulator client changes the pose. Only a read crosses the app's broker.
    let stale = review();
    let other = sim.connect();
    other.tx.send_line("G07 X5").await.unwrap();
    eventually("the simulated arm turns", 3, || {
        let sample = sim.snapshot();
        (sample["moving"] == false && sample["joints"][0] == 5.0).then_some(())
    })
    .await;
    engine
        .send_command_wait(&id, "Angle", manual(), None)
        .await
        .unwrap();
    assert_eq!(robot(&engine, &id).joints.unwrap()[0], 5.0);
    let error = engine.save_elbot_home(stale, manual()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ConfirmRequired);
    assert_eq!(sim.snapshot()["joints"][0], 5.0);

    let saved = engine.save_elbot_home(review(), manual()).await.unwrap();
    assert_eq!(saved.replies, ["OK"]);
    assert_eq!(
        sim.snapshot()["joints"],
        serde_json::json!([0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
    );
    assert_eq!(sim.snapshot()["moving"], false);
    let after = robot(&engine, &id);
    assert!(!after.position_trusted);
    assert_eq!(after.joints, None);
    assert_eq!(after.position, None);
    other.tx.close().await;
    engine.shutdown().await;
    sim.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn elbot_controller_and_flange_io_stay_independent() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 1.0).await;
    let act = |action| engine.device_action(&id, action, manual());
    for i in 0..10 {
        sim.set_input(&format!("I{i}"), f64::from(i % 2)).unwrap();
    }
    for i in 0..4 {
        sim.set_input(&format!("A{i}"), f64::from(900 + i)).unwrap();
    }
    sim.set_input("T0", 1.0).unwrap();
    act(DeviceAction::ReadInputs).await.unwrap();
    let state = robot(&engine, &id);
    for (i, input) in state.inputs[..10].iter().enumerate() {
        assert_eq!(input.value, Some((i % 2) as f64));
    }
    for (i, input) in state.inputs[10..14].iter().enumerate() {
        assert_eq!(input.value, Some((900 + i) as f64));
    }
    assert_eq!(state.flange_inputs[0].value, Some(1.0));
    assert_eq!(state.flange_inputs[1].value, Some(0.0));
    for index in 0..2 {
        act(DeviceAction::SetFlangeOutput { index, on: true })
            .await
            .unwrap();
        assert_eq!(
            robot(&engine, &id).flange_outputs[index as usize].value,
            Some(1.0)
        );
        assert_eq!(sim.snapshot()["outputs"]["flange"][index as usize], true);
        assert_eq!(sim.snapshot()["outputs"]["digital"][index as usize], false);
        act(DeviceAction::SetFlangeOutput { index, on: false })
            .await
            .unwrap();
    }
    assert!(!robot(&engine, &id).end_effector.on);
    for index in 0..8 {
        for value in [1.0, 0.0] {
            act(DeviceAction::SetOutput {
                index,
                analog: false,
                value,
            })
            .await
            .unwrap();
            assert_eq!(
                sim.snapshot()["outputs"]["digital"][index as usize],
                value == 1.0
            );
            assert_eq!(
                robot(&engine, &id).outputs[index as usize].value,
                Some(value)
            );
        }
    }
    for index in 0..2 {
        act(DeviceAction::SetOutput {
            index,
            analog: true,
            value: 255.0,
        })
        .await
        .unwrap();
        assert_eq!(sim.snapshot()["outputs"]["dac"][index as usize], 4080);
        act(DeviceAction::SetOutput16 {
            index,
            value: 65535,
        })
        .await
        .unwrap();
        assert_eq!(sim.snapshot()["outputs"]["dac"][index as usize], 4095);
        assert_eq!(
            robot(&engine, &id).outputs[8 + index as usize].word16,
            Some(65535)
        );
        act(DeviceAction::SetOutput {
            index,
            analog: true,
            value: 0.0,
        })
        .await
        .unwrap();
        assert_eq!(sim.snapshot()["outputs"]["dac"][index as usize], 0);
    }
    assert!(act(DeviceAction::SetFlangeOutput { index: 2, on: true })
        .await
        .is_err());
    assert!(act(DeviceAction::SetOutput16 { index: 2, value: 7 })
        .await
        .is_err());
    engine.stop_device(&id, manual()).await.unwrap();
    eventually("stop latch", 5, || {
        robot(&engine, &id).stopped.then_some(())
    })
    .await;
    for action in [
        DeviceAction::SetOutput16 {
            index: 0,
            value: 100,
        },
        DeviceAction::SetFlangeOutput { index: 0, on: true },
    ] {
        assert!(act(action).await.is_err());
    }
    assert_eq!(sim.snapshot()["outputs"]["dac"][0], 0);
    assert_eq!(sim.snapshot()["outputs"]["flange"][0], false);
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
    // Fault diagnostics complete on data (no trailing Ok). Reads must not
    // clear the stop, release the cell or permit an adjacent settings write.
    let before = sim.snapshot();
    for (line, last) in [
        ("M463", "MotorState:"),
        ("M211", "T1:"),
        ("M212", "T1:"),
        ("M213", "T1:"),
        ("M214", "C1:"),
        ("M216", "HomeMotion:"),
        ("M431", "Map:"),
        ("M433", "KinematicFrames:END"),
        ("M437", "JointDynamics:"),
        ("M462", "PlannerTiming:"),
    ] {
        let record = engine
            .send_command_wait(&id, line, manual(), None)
            .await
            .unwrap();
        assert!(record.error.is_none(), "{line}: {record:?}");
        assert!(
            record.replies.last().is_some_and(|s| s.starts_with(last)),
            "{line}: {record:?}"
        );
    }
    for line in ["Position", "Angle"] {
        let record = engine
            .send_command_wait(&id, line, manual(), None)
            .await
            .unwrap();
        assert!(record.error.is_none(), "{line}: {record:?}");
        assert_eq!(record.replies[0].split(',').count(), 6);
    }
    for line in [
        "G28",
        "M03 D1",
        "M85",
        "M208",
        "M209",
        "M216 F8",
        "M430 S1",
        "M500",
        "Emergency:Resume",
    ] {
        let err = engine.send_command(&id, line, manual()).unwrap_err();
        assert!(
            matches!(
                err.code,
                ErrorCode::Stopped | ErrorCode::CellFaulted | ErrorCode::ConfirmRequired
            ),
            "{line}: {err:?}"
        );
    }
    assert_eq!(engine.cell_state().mode, CellMode::Faulted);
    assert_eq!(before["position"], sim.snapshot()["position"]);
    assert!(robot(&engine, &id).stopped);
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

    // An explicit settings write after recovery must still wait for an ack.
    let position = sim.snapshot()["position"].clone();
    let write = engine
        .send_command_wait(&id, "M216 F6", manual(), None)
        .await
        .unwrap();
    assert!(write.error.is_none(), "{write:?}");
    let read = engine
        .send_command_wait(&id, "M216", manual(), None)
        .await
        .unwrap();
    assert!(read.replies[0].starts_with("HomeMotion:F6 "), "{read:?}");
    assert_eq!(position, sim.snapshot()["position"]);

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
    // The step says so with the same code as the hold below, not "rejected".
    let step = engine
        .device_action(&id, jog(Axis::X, 5.0), manual())
        .await
        .unwrap_err();
    assert_eq!(step.code, ErrorCode::OutOfWorkspace, "{step:?}");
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
async fn workbench_jogs_a_named_frame_and_previews_without_moving_the_connected_arm() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 20.0).await;
    assert!(robot(&engine, &id)
        .drives
        .unwrap()
        .status_words
        .iter()
        .all(Option::is_some));
    let mut config = engine.get_device(&id).unwrap().config;
    config
        .options
        .io_names
        .insert("D0 T1".into(), "Grip".into());
    config.options.frames = vec![WorkFrame {
        name: "Plate".into(),
        origin: [0.0; 3],
        x_point: [0.0, 100.0, 0.0],
        plane_point: [-100.0, 0.0, 0.0],
    }];
    engine.update_device(config, manual()).unwrap();
    assert_eq!(
        engine.get_device(&id).unwrap().config.options.io_names["D0 T1"],
        "Grip"
    );
    let act = |a| engine.device_action(&id, a, manual());
    act(DeviceAction::Home).await.unwrap();
    engine
        .send_command_wait(&id, "G07 X0 Y0 Z0 W0 U-90 R0", manual(), None)
        .await
        .unwrap();
    eventually("work pose", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.z - 760.0).abs() < 0.01).then_some(())
    })
    .await;
    act(DeviceAction::FrameJog {
        frame: "Plate".into(),
        axis: Axis::X,
        distance: 5.0,
        feed: Some(30.0),
    })
    .await
    .unwrap();
    let at = flange(&sim);
    assert!(near(at, [0.0, 745.0, 760.0]), "{at:?}");
    let report = engine
        .dry_run(DryRunRequest {
            source: Some(
                "G90
useFrame()
G01 X15 Y700 Z600 W180 U0 V0 F50
G01 X30 Y700 Z600 W180 U0 V5 F50
"
                .into(),
            ),
            device: Some(id.clone()),
            path: true,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let path = &report.devices[0].robot.as_ref().unwrap().path;
    assert!(path.len() > 1);
    assert!(path.iter().any(|p| p.joints.is_some()));
    assert_eq!(flange(&sim), at);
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

/// How far `p` lies from the segment `a`–`b` (mm).
fn off_line(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len2 = d.iter().map(|v| v * v).sum::<f64>();
    let t = if len2 > 0.0 {
        ((0..3).map(|i| (p[i] - a[i]) * d[i]).sum::<f64>() / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (0..3)
        .map(|i| (p[i] - (a[i] + d[i] * t)).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// The tip of `tool` (in the flange's frame) where the simulator's flange is, and whether
/// digital output `out` is on.
fn tip_and_output(sim: &Simulator, tool: [f64; 3], out: usize) -> ([f64; 3], bool) {
    let snap = sim.snapshot();
    let p = &snap["position"];
    let at = ["x", "y", "z"].map(|k| p[k].as_f64().unwrap());
    let turn = ["w", "u", "v"].map(|k| p[k].as_f64().unwrap());
    let r = deltax_protocol::arm::rotation(turn);
    let tip = [0, 1, 2].map(|i| at[i] + r[i][0] * tool[0] + r[i][1] * tool[1] + r[i][2] * tool[2]);
    let on = snap["outputs"]["digital"][out]
        .as_bool()
        .or_else(|| snap["outputs"]["digital"][out].as_f64().map(|v| v > 0.0))
        .unwrap_or(false);
    (tip, on)
}

/// Run `line` on the simulated arm while watching the tip of `tool` every few ms: every tip
/// seen, with the time and whether output `out` was on.
async fn watch(
    engine: &Engine,
    sim: &Simulator,
    id: &str,
    line: &str,
    tool: [f64; 3],
    out: usize,
) -> Vec<(Duration, [f64; 3], bool)> {
    let started = tokio::time::Instant::now();
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watcher = {
        let (sim, done) = (sim.clone(), done.clone());
        tokio::spawn(async move {
            let mut seen = Vec::new();
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                let (tip, on) = tip_and_output(&sim, tool, out);
                seen.push((started.elapsed(), tip, on));
                tokio::time::sleep(Duration::from_millis(4)).await;
            }
            seen
        })
    };
    let result = engine.send_command_wait(id, line, manual(), None).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    let seen = watcher.await.unwrap();
    let record = result.unwrap_or_else(|e| panic!("{line}: {e:?}"));
    assert_eq!(record.state, CommandState::Done, "{line}: {record:?}");
    seen
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turning_tools_tip_goes_straight_and_an_output_follows_its_path() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 1.0).await;
    // A gun 150 mm long, 40 mm off the flange's axis.
    let tool = [40.0, 0.0, 150.0];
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
    let start = eventually("the tip read after G07", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.z - 610.0).abs() < 0.01).then_some([p.x, p.y, p.z])
    })
    .await;
    let (tip, _) = tip_and_output(&sim, tool, 2);
    assert!(off_line(tip, start, start) < 0.01, "{tip:?} {start:?}");

    // Down and along while the tool turns a quarter turn about Z: the tip keeps to the line.
    let end = [100.0, 600.0, 350.0];
    let seen = watch(
        &engine,
        &sim,
        &id,
        "G01 X100 Y600 Z350 W180 U0 V90 F100",
        tool,
        2,
    )
    .await;
    let worst = seen
        .iter()
        .map(|(_, p, _)| off_line(*p, start, end))
        .fold(0.0, f64::max);
    assert!(worst < 0.5, "the tip went {worst:.3} mm off the line");
    assert!(off_line(seen.last().unwrap().1, end, end) < 0.05);
    let p = robot(&engine, &id).position.unwrap();
    assert_eq!((p.x, p.y, p.z, p.v), (100.0, 600.0, 350.0, Some(90.0)));
    assert!(robot(&engine, &id).position_trusted);

    // A pass with output 2 on 300 ms before the arm starts and off 300 ms after it stops.
    let (from, to) = (end, [100.0, 700.0, 350.0]);
    let seen = watch(
        &engine,
        &sim,
        &id,
        "G01 Y700 F100 OUT D2 S300 E300",
        tool,
        2,
    )
    .await;
    let moved = |p: &[f64; 3], q: [f64; 3]| off_line(*p, q, q) > 0.05;
    let on = seen.iter().find(|s| s.2).expect("the output came on").0;
    let off = seen
        .iter()
        .rev()
        .find(|s| s.2)
        .map(|s| s.0)
        .expect("the output came on");
    let started = seen.iter().find(|s| moved(&s.1, from)).unwrap().0;
    let stopped = seen.iter().find(|s| !moved(&s.1, to)).unwrap().0;
    let ms = |d: Duration| d.as_millis() as i64;
    assert!(
        (250..=450).contains(&(ms(started) - ms(on))),
        "on {on:?}, moving from {started:?}"
    );
    assert!(
        (250..=450).contains(&(ms(off) - ms(stopped))),
        "at the end {stopped:?}, off after {off:?}"
    );
    assert!(!seen.last().unwrap().2, "the output is off at the end");
    let worst = seen
        .iter()
        .map(|(_, p, _)| off_line(*p, from, to))
        .fold(0.0, f64::max);
    assert!(worst < 0.5, "the tip went {worst:.3} mm off the pass");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dry_run_draws_the_tip_straight_while_the_tool_turns() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (_sim, id) = elbot(&engine, 40.0).await;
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
    eventually("the tip read after G07", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.z - 610.0).abs() < 0.01).then_some(())
    })
    .await;
    let report = engine
        .dry_run(DryRunRequest {
            source: Some("G01 X100 Y600 Z350 W180 U0 V90 F100\nG01 Y700 OUT D0 S100 E100\n".into()),
            device: Some(id.clone()),
            path: true,
            path_points: Some(3000),
            ..DryRunRequest::default()
        })
        .await
        .expect("dry run");
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let arm = report.devices[0].robot.as_ref().expect("the arm's travel");
    let (a, b, c) = (
        [40.0, 740.0, 610.0],
        [100.0, 600.0, 350.0],
        [100.0, 700.0, 350.0],
    );
    assert!(arm.path.len() > 50, "{} points", arm.path.len());
    for point in &arm.path {
        let p = [point.x, point.y, point.z];
        let off = off_line(p, a, b).min(off_line(p, b, c));
        assert!(off < 0.5, "{point:?} is {off:.3} mm off the lines");
    }
    // The pass with output 0 (the tool) on is drawn with the tool on.
    assert!(arm.path.iter().any(|p| p.tool == Some(true)));
    assert_eq!(arm.outputs_on, Some(1), "{arm:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_glue_path_goes_round_a_part_as_one_move_with_the_gun_on() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (_sim, id) = elbot(&engine, 40.0).await;
    let mut config = engine.get_device(&id).unwrap().config;
    config.options.tool_length = Some(150.0);
    engine.update_device(config, manual()).unwrap();
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home");
    engine
        .send_command_wait(&id, "G07 X0 Y0 Z0 W0 U-90 R0", manual(), None)
        .await
        .expect("ready pose");
    eventually("the tip read after G07", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.z - 610.0).abs() < 0.01).then_some(())
    })
    .await;
    // Over the part, then round it with the glue on, a move a line, the speed and the
    // output on PATH BEGIN; the corners from a loop.
    let source = "\
G01 X0 Y600 Z400 W180 U0 V0 F100
PATH BEGIN F40 OUT D0 S100 E100
G01 X80
G01 Y650
G03 X60 Y670 I-20 J0
FOR #i = 1 TO 2
  IF #i == 1 THEN
    G01 X0
  ELSE
    G01 Y600
  ENDIF
ENDFOR
PATH END
G01 Z450
";
    let report = engine
        .dry_run(DryRunRequest {
            source: Some(source.into()),
            device: Some(id.clone()),
            path: true,
            path_points: Some(3000),
            ..DryRunRequest::default()
        })
        .await
        .expect("dry run");
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    let arm = report.devices[0].robot.as_ref().expect("the arm's travel");
    assert_eq!(arm.outputs_on, Some(1), "{arm:?}");
    let glued: Vec<[f64; 3]> = arm
        .path
        .iter()
        .filter(|p| p.tool == Some(true))
        .map(|p| [p.x, p.y, p.z])
        .collect();
    assert!(glued.len() > 50, "{} points with the gun on", glued.len());
    let corners = [
        [0.0, 600.0, 400.0],
        [80.0, 600.0, 400.0],
        [80.0, 650.0, 400.0],
    ];
    let back = [
        [60.0, 670.0, 400.0],
        [0.0, 670.0, 400.0],
        [0.0, 600.0, 400.0],
    ];
    for p in &glued {
        let side = off_line(*p, corners[0], corners[1])
            .min(off_line(*p, corners[1], corners[2]))
            .min(off_line(*p, back[0], back[1]))
            .min(off_line(*p, back[1], back[2]));
        let arc = if p[0] >= 60.0 && p[1] >= 650.0 {
            ((p[0] - 60.0).hypot(p[1] - 650.0) - 20.0)
                .abs()
                .max((p[2] - 400.0).abs())
        } else {
            f64::INFINITY
        };
        assert!(side.min(arc) < 0.5, "{p:?} is off the outline");
    }
    // Round the part, about 291 mm at 40 mm/s; the gun does not wait at the corners.
    let on: Vec<u64> = arm
        .path
        .iter()
        .filter(|p| p.tool == Some(true))
        .filter_map(|p| p.t_ms)
        .collect();
    let seconds = (on[on.len() - 1] - on[0]) as f64 / 1000.0;
    assert!((7.2..9.5).contains(&seconds), "the gun was on {seconds} s");

    // A path left open is an error on its line, and nothing of it was sent.
    let report = engine
        .dry_run(DryRunRequest {
            source: Some("PATH BEGIN F40\nG01 X10 Y600 Z400\n".into()),
            device: Some(id.clone()),
            ..DryRunRequest::default()
        })
        .await
        .expect("dry run");
    assert_eq!(report.verdict, DryRunVerdict::Failed, "{report:?}");
    assert_eq!(report.line, Some(1), "{report:?}");
    // Only moves go inside.
    let report = engine
        .dry_run(DryRunRequest {
            source: Some("PATH BEGIN F40\nG04 P10\nPATH END\n".into()),
            device: Some(id.clone()),
            ..DryRunRequest::default()
        })
        .await
        .expect("dry run");
    assert_eq!(report.verdict, DryRunVerdict::Failed, "{report:?}");
    assert_eq!(report.line, Some(2), "{report:?}");
}

/// Stage 39 (e): the tip follows a target the caller keeps moving (a phone, as the workspace
/// view's mouse), keeping the tool's direction, and stops on it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_tip_follows_a_moving_target_and_keeps_the_tools_direction() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (_sim, id) = elbot(&engine, 1.0).await;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home");
    engine
        .send_command_wait(&id, "G01 X0 Y600 Z300 W180 U0 V0 F200", manual(), None)
        .await
        .expect("move");
    let start = eventually("the start read", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.z - 300.0).abs() < 0.01).then_some(p)
    })
    .await;
    let lease = engine
        .follow_start(
            FollowRequest {
                device: id.clone(),
                feed: Some(100.0),
            },
            manual(),
        )
        .await
        .expect("follow starts");
    // 100 mm along X in 2 s, 50 targets a second, then the same target for a second.
    for tick in 0..150 {
        let x = (f64::from(tick) * 1.0).min(100.0);
        engine
            .follow_target(
                lease.id,
                FollowTarget {
                    x,
                    y: 600.0,
                    z: 300.0,
                    turn: None,
                },
            )
            .expect("target taken");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    engine.follow_stop(lease.id).await.unwrap();
    let end = eventually("the tip on the target", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.x - 100.0).abs() < 0.5).then_some(p)
    })
    .await;
    assert!(
        (end.y - 600.0).abs() < 0.5 && (end.z - 300.0).abs() < 0.5,
        "{end:?}"
    );
    for (a, b) in [(start.w, end.w), (start.u, end.u), (start.v, end.v)] {
        assert!(
            (a.unwrap_or(0.0) - b.unwrap_or(0.0)).abs() < 0.1,
            "{start:?} → {end:?}"
        );
    }
    engine.shutdown().await;
}

/// Stage 39: the tool turns with the target too. From tool-down (W 180, where the arm reports
/// W ±180), the target turns W past half a turn and V a third of the way to a right angle
/// while the tip moves: the tool turns the short way and ends on both.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_tool_turns_with_a_follow_target_the_short_way() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (_sim, id) = elbot(&engine, 1.0).await;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .expect("Home");
    engine
        .send_command_wait(&id, "G01 X0 Y600 Z300 W180 U0 V0 F200", manual(), None)
        .await
        .expect("move");
    eventually("the start read", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.z - 300.0).abs() < 0.01).then_some(p)
    })
    .await;
    let lease = engine
        .follow_start(
            FollowRequest {
                device: id.clone(),
                feed: Some(100.0),
            },
            manual(),
        )
        .await
        .expect("follow starts");
    // 40 mm along X, W 180 → 190 and V 0 → 30 in about 1.5 s, then held for a second.
    for tick in 0..125 {
        let k = (f64::from(tick) / 75.0).min(1.0);
        let w = 180.0 + 10.0 * k;
        engine
            .follow_target(
                lease.id,
                FollowTarget {
                    x: 40.0 * k,
                    y: 600.0,
                    z: 300.0,
                    // As a caller would send it: within ±180.
                    turn: Some([if w > 180.0 { w - 360.0 } else { w }, 0.0, 30.0 * k]),
                },
            )
            .expect("target taken");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    engine.follow_stop(lease.id).await.unwrap();
    let end = eventually("the tool on the target", 5, || {
        let p = robot(&engine, &id).position?;
        ((p.x - 40.0).abs() < 0.5 && (p.v? - 30.0).abs() < 0.5).then_some(p)
    })
    .await;
    // W 190 is reported as −170.
    let w = end.w.unwrap();
    assert!((w.rem_euclid(360.0) - 190.0).abs() < 0.5, "{end:?}");
    assert!(end.u.unwrap().abs() < 0.5, "{end:?}");
    let log = engine.log_query(LogQuery {
        device: Some(id.clone()),
        limit: 5000,
        ..LogQuery::default()
    });
    let text: Vec<_> = log.lines.iter().map(|e| e.text.as_str()).collect();
    assert!(
        text.iter().any(|t| t.contains("the tool turns up to")),
        "{text:?}"
    );
    // Never the long way round: every W sent is near 180, none near −180 + a turn.
    for line in text
        .iter()
        .filter(|t| t.starts_with("G01") && t.contains(" W"))
    {
        let w: f64 = line
            .split(' ')
            .find_map(|word| word.strip_prefix('W'))
            .and_then(|v| v.parse().ok())
            .unwrap();
        assert!((170.0..=200.0).contains(&w), "{line}");
    }
    assert!(
        !text.iter().any(|t| t.contains("did not complete")),
        "{text:?}"
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn finish_program_keeps_elbot_homed_and_waits_for_the_current_move() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    std::fs::write(
        dir.path().join("data/settings.json"),
        r#"{"safety":{"autoProbePorts":false}}"#,
    )
    .unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 5.0).await;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .unwrap();
    let program = engine
        .create_program(
            "Finish",
            Some("G07 X10 Y0 Z0 W0 U-30 R0 F10\nG07 X20 Y0 Z0 W0 U-40 R0 F10".into()),
            manual(),
        )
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
    let sent = || {
        engine
            .log_query(LogQuery {
                device: Some(id.clone()),
                limit: 1000,
                ..Default::default()
            })
            .lines
            .into_iter()
            .filter(|l| l.dir == LogDir::Tx)
            .map(|l| l.text)
            .collect::<Vec<_>>()
    };
    eventually("joint move", 5, || {
        sent()
            .iter()
            .any(|s| s.starts_with("G07 X10"))
            .then_some(())
    })
    .await;
    engine.finish_program(&program.id).unwrap();
    let end = eventually("finished", 8, || {
        engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && !w.state.is_active())
    })
    .await;
    assert_eq!(end.state, WorkerState::Idle, "{end:?}");
    let state = robot(&engine, &id);
    assert!(!state.stopped);
    assert_eq!(state.homed, HomeState::Homed);
    assert_eq!(state.motors_enabled, Some(true));
    assert!(!sent().iter().any(|s| s.starts_with("Emergency:Stop")
        || s.starts_with("M84")
        || s.starts_with("G07 X20")));
    assert!((sim.snapshot()["joints"][0].as_f64().unwrap() - 10.).abs() < 0.1);
    engine.shutdown().await;
}

/// A program or the console left the arm in relative mode: a joint step still turns the joint
/// by that step, not by the angle it should end at.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_joint_step_after_g91_turns_the_joint_by_the_step() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 5.0).await;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .unwrap();
    let mut joints = [None; 6];
    joints[0] = Some(30.0);
    engine
        .device_action(
            &id,
            DeviceAction::MoveJoints { joints, feed: None },
            manual(),
        )
        .await
        .unwrap();
    engine
        .send_command_wait(&id, "G91", manual(), None)
        .await
        .unwrap();
    joints[0] = Some(31.0);
    engine
        .device_action(
            &id,
            DeviceAction::MoveJoints { joints, feed: None },
            manual(),
        )
        .await
        .unwrap();
    let turned = eventually("the joint turned", 5, || {
        let sample = sim.snapshot();
        (sample["moving"] == false).then(|| sample["joints"][0].as_f64().unwrap())
    })
    .await;
    assert!((turned - 31.0).abs() < 0.01, "{turned}");
    assert!(!robot(&engine, &id).absolute);
    engine.shutdown().await;
}

/// Nothing waits behind motors off: a line sent at that moment is refused, not kept for an arm
/// that is about to hang loose.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn nothing_queues_behind_motors_off() {
    use deltax_sim::Fault;

    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, id) = elbot(&engine, 5.0).await;
    engine
        .device_action(&id, DeviceAction::Home, manual())
        .await
        .unwrap();
    // Withhold M84's reply until the broker has refused the competing query.
    sim.inject(Fault::DropAcks { count: 1 });
    let off = engine.device_action(&id, DeviceAction::SetMotors { enabled: false }, manual());
    let during_off = async {
        eventually("M84 switched the drives off", 3, || {
            let state = sim.snapshot();
            (state["motorsEnabled"] == false && state["counters"]["repliesDropped"] == 1)
                .then_some(())
        })
        .await;
        let next = engine
            .send_command_wait(&id, "Position", manual(), None)
            .await;
        assert_eq!(next.unwrap_err().code, ErrorCode::Busy);
        sim.inject(Fault::SpuriousLine { text: "Ok".into() });
    };
    let (off, ()) = tokio::join!(off, during_off);
    off.unwrap();
    engine
        .send_command_wait(&id, "Position", manual(), None)
        .await
        .unwrap();
    engine.shutdown().await;
}
