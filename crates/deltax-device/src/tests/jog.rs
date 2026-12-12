//! Safety rule 10: hold-to-jog moves only while the heartbeat arrives, for 30 s at most.

use super::rig::*;
use deltax_contract::*;
use tokio::time::Instant;

fn hold(device: &str, direction: i8, feed: Option<f64>) -> JogHoldRequest {
    JogHoldRequest {
        device: device.to_string(),
        axis: Axis::X,
        direction,
        feed,
        joint: None,
        tool_frame: false,
    }
}

/// A connected robot on port `a` whose moves take 50 ms each.
async fn jog_rig() -> (Rig, String) {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    rig.links.script("a", |s| s.move_ms = 50);
    (rig, robot)
}

/// Commands of the device that are queued or on the wire.
fn outstanding(rig: &Rig, device: &str) -> u32 {
    let queue = rig.info(device).queue;
    queue.pending + u32::from(queue.in_flight.is_some())
}

fn ended_because(rig: &Rig, device: &str, reason: &str) -> bool {
    rig.log(Some(device))
        .iter()
        .any(|l| l.dir == LogDir::Info && l.text == format!("hold-to-jog ended: {reason}"))
}

#[tokio::test(start_paused = true)]
async fn the_robot_moves_only_while_the_heartbeat_arrives() {
    let (rig, robot) = jog_rig().await;
    let device = rig.links.device("a");
    let lease = rig
        .mgr
        .jog_start(hold(&robot, 1, Some(100.0)), CommandOrigin::Manual)
        .await
        .unwrap();
    assert_eq!(lease.device, robot);
    assert_eq!((lease.heartbeat_ms, lease.max_ms), (450, 30_000));

    // The button is held for two seconds: a pulse every 200 ms.
    for _ in 0..10 {
        sleep_ms(200).await;
        rig.mgr.jog_pulse(lease.id).unwrap();
        // Never more than two moves queued or on the wire.
        assert!(outstanding(&rig, &robot) <= 2);
    }
    let held = device.count("JOG");
    assert!((35..=41).contains(&held), "{held} moves in 2 s");
    // Every move is the same short relative step: 0.1 s at the jog feed.
    assert!(device
        .received()
        .iter()
        .filter(|line| line.starts_with("JOG"))
        .all(|line| line == "JOG X 10.000"));
    assert_eq!(
        rig.command_with("JOG X 10.000").origin,
        CommandOrigin::Manual
    );

    // The pulses stop (the window lost focus, the app froze, the cable of the pendant…).
    sleep_ms(600).await;
    let after = device.count("JOG");
    // Sending went on for the 450 ms of grace at most.
    assert!(
        after - held <= 10,
        "{} moves after the last pulse",
        after - held
    );
    sleep_ms(3_000).await;
    assert_eq!(device.count("JOG"), after, "the robot is at rest");
    assert_eq!(outstanding(&rig, &robot), 0);
    assert!(ended_because(&rig, &robot, "the heartbeat was late"));

    // A late pulse does not bring the hold back.
    assert_eq!(code(rig.mgr.jog_pulse(lease.id)), ErrorCode::NotFound);
    sleep_ms(500).await;
    assert_eq!(device.count("JOG"), after);
    // The last move ran to its end: nothing was cut, nothing is uncertain.
    assert_eq!(rig.command_with("JOG X 10.000").state, CommandState::Done);
    assert_eq!(rig.mode(), CellMode::Ready);
    assert!(!rig.info(&robot).queue.quarantined);
}

#[tokio::test(start_paused = true)]
async fn one_hold_lasts_thirty_seconds_at_most() {
    let (rig, robot) = jog_rig().await;
    let device = rig.links.device("a");
    let lease = rig
        .mgr
        .jog_start(hold(&robot, 1, Some(100.0)), CommandOrigin::Manual)
        .await
        .unwrap();
    let started = Instant::now();

    // A stuck key: the heartbeat never stops.
    let mut refused_after = None;
    for _ in 0..200 {
        sleep_ms(200).await;
        if rig.mgr.jog_pulse(lease.id).is_err() {
            refused_after = Some(started.elapsed().as_millis());
            break;
        }
    }
    let refused_after = refused_after.expect("the hold never ended");
    assert!(
        (30_000..=30_200).contains(&refused_after),
        "ended after {refused_after} ms"
    );
    let moves = device.count("JOG");
    assert!(moves <= 30_000 / 50 + 1, "{moves} moves");
    sleep_ms(2_000).await;
    assert_eq!(device.count("JOG"), moves);
    assert!(ended_because(
        &rig,
        &robot,
        "the 30 s limit of one hold was reached"
    ));
}

#[tokio::test(start_paused = true)]
async fn releasing_the_button_stops_sending_at_once() {
    let (rig, robot) = jog_rig().await;
    let device = rig.links.device("a");
    // No feed given: the profile's cautious feed (20 mm/s) → 2 mm steps, backwards.
    let lease = rig
        .mgr
        .jog_start(hold(&robot, -1, None), CommandOrigin::Mcp)
        .await
        .unwrap();
    sleep_ms(120).await; // moves at 0, 50 and 100 ms
    rig.mgr.jog_stop(lease.id).await.unwrap();
    assert_eq!(device.count("JOG"), 3);
    assert!(device.received().contains(&"JOG X -2.000".to_string()));

    sleep_ms(1_000).await;
    assert_eq!(device.count("JOG"), 3);
    assert_eq!(outstanding(&rig, &robot), 0);
    // The move that was on the wire finished normally.
    let last = rig.command_with("JOG X -2.000");
    assert_eq!(last.state, CommandState::Done);
    assert_eq!(last.origin, CommandOrigin::Mcp);
    assert!(ended_because(&rig, &robot, "released"));

    // Releasing twice, or a lease that never existed, is not an error; pulsing them is.
    rig.mgr.jog_stop(lease.id).await.unwrap();
    rig.mgr.jog_stop(4_711).await.unwrap();
    assert_eq!(code(rig.mgr.jog_pulse(lease.id)), ErrorCode::NotFound);
    assert_eq!(code(rig.mgr.jog_pulse(4_711)), ErrorCode::NotFound);
}

/// Start a hold, return its first move, release.
async fn first_move(rig: &Rig, robot: &str, direction: i8, feed: Option<f64>) -> String {
    let device = rig.links.device("a");
    let before = device.count("JOG");
    let lease = rig
        .mgr
        .jog_start(hold(robot, direction, feed), CommandOrigin::Manual)
        .await
        .unwrap();
    until("the first move", || device.count("JOG") > before).await;
    rig.mgr.jog_stop(lease.id).await.unwrap();
    until("the move to end", || outstanding(rig, robot) == 0).await;
    assert_eq!(device.count("JOG"), before + 1);
    device
        .received()
        .into_iter()
        .rev()
        .find(|line| line.starts_with("JOG"))
        .unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_step_is_a_fraction_of_a_second_at_the_jog_feed() {
    let (rig, robot) = jog_rig().await;
    assert_eq!(
        first_move(&rig, &robot, 1, Some(100.0)).await,
        "JOG X 10.000"
    );
    assert_eq!(
        first_move(&rig, &robot, -1, Some(100.0)).await,
        "JOG X -10.000"
    );
    // Never below the smallest move the firmware executes, never a long one.
    assert_eq!(first_move(&rig, &robot, 1, Some(1.0)).await, "JOG X 0.500");
    assert_eq!(
        first_move(&rig, &robot, 1, Some(5_000.0)).await,
        "JOG X 50.000"
    );
    // Without a feed: the profile's cautious feed, or the feed the robot is known to use.
    assert_eq!(first_move(&rig, &robot, 1, None).await, "JOG X 2.000");
    rig.mgr
        .execute(request(&robot, "SPEED 40", CommandOrigin::Manual))
        .await
        .unwrap();
    assert_eq!(first_move(&rig, &robot, 1, None).await, "JOG X 4.000");
}

#[tokio::test(start_paused = true)]
async fn a_hold_is_refused_like_any_manual_motion() {
    let (rig, robot) = jog_rig().await;
    let belt = rig.connected(BELT, "b").await;
    let spare = rig.add(ROBOT, "c");
    let start = |request: JogHoldRequest, origin: CommandOrigin| {
        let mgr = rig.mgr.clone();
        async move { mgr.jog_start(request, origin).await.map(|lease| lease.id) }
    };
    let manual = CommandOrigin::Manual;

    // Nonsense.
    for request in [
        hold(&robot, 0, None),
        hold(&robot, 2, None),
        hold(&robot, 1, Some(0.0)),
        hold(&robot, 1, Some(-5.0)),
        hold(&robot, 1, Some(f64::NAN)),
    ] {
        assert_eq!(
            code(start(request, manual.clone()).await),
            ErrorCode::InvalidArgument
        );
    }
    // Devices that cannot.
    assert_eq!(
        code(start(hold("robot9", 1, None), manual.clone()).await),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(start(hold(&spare, 1, None), manual.clone()).await),
        ErrorCode::NotConnected
    );
    assert_eq!(
        code(start(hold(&belt, 1, None), manual.clone()).await),
        ErrorCode::Unsupported
    );

    // Not homed.
    rig.mgr.set_safety(SafetySettings {
        require_home: true,
        ..test_safety()
    });
    assert_eq!(
        code(start(hold(&robot, 1, None), manual.clone()).await),
        ErrorCode::NotHomed
    );
    rig.mgr.set_safety(test_safety());

    // A program is running.
    rig.cell.begin_auto("pick").unwrap();
    for origin in [
        CommandOrigin::Manual,
        CommandOrigin::Mcp,
        CommandOrigin::Api,
    ] {
        assert_eq!(
            code(start(hold(&robot, 1, None), origin).await),
            ErrorCode::CellAuto
        );
    }
    rig.cell.end_auto("pick");

    // Quarantined (and with it, a faulted cell).
    rig.links.script("a", |s| {
        s.hold.insert("TOOL".into());
    });
    let silent = rig
        .mgr
        .execute(request(&robot, "TOOL 1", CommandOrigin::Manual))
        .await;
    assert_eq!(code(silent), ErrorCode::Timeout);
    assert_eq!(
        code(start(hold(&robot, 1, None), manual.clone()).await),
        ErrorCode::Quarantined
    );

    // None of this moved anything.
    assert_eq!(rig.links.device("a").count("JOG"), 0);
    assert_eq!(rig.links.device("b").count("JOG"), 0);
}

#[tokio::test(start_paused = true)]
async fn a_hold_ends_when_anything_about_the_cell_changes() {
    let (rig, robot) = jog_rig().await;
    let device = rig.links.device("a");
    let keep_pulsing = |lease: u64| {
        let mgr = rig.mgr.clone();
        tokio::spawn(async move {
            loop {
                sleep_ms(100).await;
                if mgr.jog_pulse(lease).is_err() {
                    return;
                }
            }
        })
    };

    // A program starts.
    let lease = rig
        .mgr
        .jog_start(hold(&robot, 1, Some(100.0)), CommandOrigin::Manual)
        .await
        .unwrap();
    let pulses = keep_pulsing(lease.id);
    sleep_ms(520).await;
    rig.cell.begin_auto("pick").unwrap();
    let moved = device.count("JOG");
    sleep_ms(1_000).await;
    assert_eq!(device.count("JOG"), moved);
    pulses.await.unwrap(); // its pulses are refused by now
    assert!(ended_because(&rig, &robot, "the cell changed"));
    rig.cell.end_auto("pick");

    // The device is stopped: the move on the wire is cancelled like any other.
    let lease = rig
        .mgr
        .jog_start(hold(&robot, 1, Some(100.0)), CommandOrigin::Manual)
        .await
        .unwrap();
    let pulses = keep_pulsing(lease.id);
    sleep_ms(520).await;
    let moved = device.count("JOG");
    rig.mgr
        .stop_device(&robot, CommandOrigin::Manual)
        .await
        .unwrap();
    assert_eq!(device.count("JOG"), moved);
    assert_eq!(
        rig.command_with("JOG X 10.000").state,
        CommandState::Cancelled
    );
    assert_eq!(code(rig.mgr.jog_pulse(lease.id)), ErrorCode::NotFound);
    pulses.await.unwrap();

    // A fault anywhere.
    let lease = rig
        .mgr
        .jog_start(hold(&robot, 1, Some(100.0)), CommandOrigin::Manual)
        .await
        .unwrap();
    sleep_ms(120).await;
    rig.cell.raise_fault(CellFault {
        code: ErrorCode::ScriptFault,
        message: "boom".into(),
        device: None,
        program: None,
        at: now_ms(),
    });
    let moved = device.count("JOG");
    sleep_ms(2_000).await;
    assert_eq!(device.count("JOG"), moved);
    assert_eq!(code(rig.mgr.jog_pulse(lease.id)), ErrorCode::NotFound);
}

#[tokio::test(start_paused = true)]
async fn a_move_the_robot_refuses_ends_the_hold() {
    let (rig, robot) = jog_rig().await;
    let device = rig.links.device("a");
    rig.links.script("a", |s| {
        s.reject.insert("JOG".into());
    });
    // The request itself is fine; the robot says no (a limit, an alarm).
    let lease = rig
        .mgr
        .jog_start(hold(&robot, 1, Some(100.0)), CommandOrigin::Manual)
        .await
        .unwrap();
    until("the hold to end", || rig.mgr.jog_pulse(lease.id).is_err()).await;
    sleep_ms(1_000).await;
    assert_eq!(device.count("JOG"), 1);
    let refused = rig.command_with("JOG X 10.000");
    assert_eq!(refused.state, CommandState::Failed);
    assert_eq!(refused.error.unwrap().code, ErrorCode::DeviceRejected);
    assert!(ended_because(&rig, &robot, "a move did not complete"));
    // A refusal is an answer: no quarantine, no fault.
    assert!(!rig.info(&robot).queue.quarantined);
    assert_eq!(rig.mode(), CellMode::Ready);
}

#[tokio::test(start_paused = true)]
async fn a_new_hold_replaces_the_one_before() {
    let (rig, robot) = jog_rig().await;
    let device = rig.links.device("a");
    let forward = rig
        .mgr
        .jog_start(hold(&robot, 1, Some(100.0)), CommandOrigin::Manual)
        .await
        .unwrap();
    sleep_ms(120).await;
    let back = rig
        .mgr
        .jog_start(hold(&robot, -1, Some(100.0)), CommandOrigin::Manual)
        .await
        .unwrap();
    assert_ne!(forward.id, back.id);
    assert_eq!(code(rig.mgr.jog_pulse(forward.id)), ErrorCode::NotFound);
    let forward_moves = device.count("JOG");

    sleep_ms(300).await;
    rig.mgr.jog_pulse(back.id).unwrap();
    rig.mgr.jog_stop(back.id).await.unwrap();
    until("the last move to end", || outstanding(&rig, &robot) == 0).await;
    // Everything after the switch went backwards.
    let lines = device.received();
    let jogs: Vec<&String> = lines.iter().filter(|l| l.starts_with("JOG")).collect();
    assert!(jogs[..forward_moves].iter().all(|l| *l == "JOG X 10.000"));
    assert!(jogs.len() > forward_moves);
    assert!(jogs[forward_moves..].iter().all(|l| *l == "JOG X -10.000"));
}

#[tokio::test(start_paused = true)]
async fn a_robot_without_a_joint_jog_refuses_to_turn_a_joint() {
    let (rig, robot) = jog_rig().await;
    let request = JogHoldRequest {
        joint: Some(1),
        tool_frame: false,
        ..hold(&robot, 1, Some(10.0))
    };
    let refused = rig
        .mgr
        .jog_start(request, CommandOrigin::Manual)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Unsupported, "{refused:?}");
    assert_eq!(rig.links.device("a").count("JOG"), 0);
}
