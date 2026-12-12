//! The broker: FIFO with an owner, one command in flight, completions, device errors,
//! typed actions, history and events.

use super::rig::*;
use deltax_contract::*;
use std::time::Duration;

#[tokio::test(start_paused = true)]
async fn commands_run_one_at_a_time_in_order_and_replies_go_to_their_owner() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    let device = rig.links.device("a");
    let connect_lines = device.received().len();
    rig.links.script("a", |s| {
        for word in ["MOVE", "POS", "TOOL"] {
            s.hold.insert(word.into());
        }
    });
    rig.cell.begin_auto("pick").unwrap();

    // Two owners interleave: a program and an AI client (queries are allowed in Auto).
    let a1 = rig
        .mgr
        .submit(request(&id, "MOVE 1 0 0", script("pick")))
        .unwrap();
    let b1 = rig
        .mgr
        .submit(request(&id, "POS", CommandOrigin::Mcp))
        .unwrap();
    let a2 = rig
        .mgr
        .submit(request(&id, "TOOL 1", script("pick")))
        .unwrap();
    let b2 = rig
        .mgr
        .submit(request(&id, "POS", CommandOrigin::Mcp))
        .unwrap();
    assert!(a1 < b1 && b1 < a2 && a2 < b2);

    rig.command_is(a1, CommandState::Sent).await;
    // Exactly one line is on the wire; the rest wait.
    assert_eq!(device.received()[connect_lines..], ["MOVE 1 0 0"]);
    for waiting in [b1, a2, b2] {
        assert_eq!(rig.record(waiting).state, CommandState::Queued);
    }
    let queue = rig.info(&id).queue;
    assert_eq!((queue.pending, queue.in_flight), (3, Some(a1)));

    device.say("Ok").await;
    rig.command_is(b1, CommandState::Sent).await;
    assert_eq!(rig.record(a1).state, CommandState::Done);
    assert_eq!(rig.record(a1).replies, ["Ok"]);
    assert_eq!(device.received()[connect_lines..], ["MOVE 1 0 0", "POS"]);

    device.say("POS:7,8,9").await;
    rig.command_is(a2, CommandState::Sent).await;
    assert_eq!(rig.record(b1).replies, ["POS:7,8,9"]);

    device.say("Ok").await;
    rig.command_is(b2, CommandState::Sent).await;
    assert_eq!(rig.record(a2).replies, ["Ok"]);

    device.say("POS:4,5,6").await;
    rig.command_is(b2, CommandState::Done).await;
    assert_eq!(rig.record(b2).replies, ["POS:4,5,6"]);
    assert_eq!(
        device.received()[connect_lines..],
        ["MOVE 1 0 0", "POS", "TOOL 1", "POS"]
    );

    // Each record kept its owner, and every received line is logged with it.
    assert_eq!(rig.record(a1).origin, script("pick"));
    assert_eq!(rig.record(b1).origin, CommandOrigin::Mcp);
    let log = rig.log(Some(&id));
    let owner_of = |text: &str| {
        log.iter()
            .find(|l| l.dir == LogDir::Rx && l.text == text)
            .map(|l| (l.command, l.origin.clone()))
            .unwrap()
    };
    assert_eq!(owner_of("POS:7,8,9"), (Some(b1), Some(CommandOrigin::Mcp)));
    assert_eq!(owner_of("POS:4,5,6"), (Some(b2), Some(CommandOrigin::Mcp)));
    let queue = rig.info(&id).queue;
    assert_eq!((queue.pending, queue.in_flight), (0, None));
    let position = rig.info(&id).state.robot.unwrap().position.unwrap();
    assert_eq!((position.x, position.y, position.z), (4.0, 5.0, 6.0));
}

#[tokio::test(start_paused = true)]
async fn completions_data_then_ack_data_only_and_immediate() {
    let mut rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    rig.drain();

    // Data lines, then the acknowledgement.
    let info = rig
        .mgr
        .execute(request(&id, "INFO", CommandOrigin::Manual))
        .await
        .unwrap();
    assert_eq!(info.state, CommandState::Done);
    assert_eq!(info.replies, ["Model: T1", "FW: 1.0", "Ok"]);
    assert_eq!(info.error, None);
    assert!(info.sent_at.is_some() && info.finished_at.is_some());

    // A data line that is the whole answer.
    rig.links.script("a", |s| s.pos = "POS:10,20,30".into());
    let pos = rig
        .mgr
        .execute(request(&id, "  POS  ", CommandOrigin::Manual))
        .await
        .unwrap();
    assert_eq!(pos.text, "POS");
    assert_eq!(pos.replies, ["POS:10,20,30"]);

    // Nothing comes back: complete on write.
    let nop = rig
        .mgr
        .execute(request(&id, "NOP", CommandOrigin::Manual))
        .await
        .unwrap();
    assert_eq!(nop.state, CommandState::Done);
    assert!(nop.replies.is_empty());

    // Every state change was announced, in order.
    let states: Vec<CommandState> = rig
        .drain()
        .into_iter()
        .filter_map(|event| match event {
            CoreEvent::Command { command } if command.id == info.id => Some(command.state),
            _ => None,
        })
        .collect();
    assert_eq!(
        states,
        [CommandState::Queued, CommandState::Sent, CommandState::Done]
    );
    assert_eq!(rig.mgr.command(nop.id), Some(nop));
    assert_eq!(rig.mgr.command(999_999), None);
}

#[tokio::test(start_paused = true)]
async fn unsolicited_lines_update_state_but_belong_to_no_command() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    let device = rig.links.device("a");

    // Idle: a report nobody asked for.
    device.say("POS:9,9,9").await;
    until("the report", || {
        rig.info(&id).state.robot.unwrap().position.map(|p| p.x) == Some(9.0)
    })
    .await;

    // During a command: an event line is not a reply.
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    let moving = rig
        .mgr
        .submit(request(&id, "MOVE 1 1 1", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;
    device.say("EVT:door open").await;
    device.say("POS:5,5,5").await;
    device.say("Ok").await;
    rig.command_is(moving, CommandState::Done).await;
    assert_eq!(rig.record(moving).replies, ["Ok"]);
    assert_eq!(
        rig.info(&id).state.robot.unwrap().position.map(|p| p.x),
        Some(5.0)
    );
    let log = rig.log(Some(&id));
    let event = log.iter().find(|l| l.text == "EVT:door open").unwrap();
    assert_eq!(
        (event.dir, event.command, event.origin.clone()),
        (LogDir::Rx, None, None)
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_error_fails_the_command_without_quarantine() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    rig.links.script("a", |s| {
        s.reject.insert("MOVE".into());
    });
    let queued_behind = tokio::spawn({
        let mgr = rig.mgr.clone();
        let id = id.clone();
        async move {
            let first = mgr.execute(request(&id, "MOVE 1 0 0", CommandOrigin::Manual));
            let second = mgr.execute(request(&id, "POS", CommandOrigin::Manual));
            tokio::join!(first, second)
        }
    });
    let (first, second) = queued_behind.await.unwrap();
    let error = first.unwrap_err();
    assert_eq!(error.code, ErrorCode::DeviceRejected);
    assert!(error.message.contains("MOVE refused"), "{}", error.message);
    // An independent command behind it still runs.
    assert_eq!(second.unwrap().state, CommandState::Done);

    let info = rig.info(&id);
    assert!(!info.queue.quarantined);
    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(rig.mode(), CellMode::Ready);
    let failed = rig.command_with("MOVE 1 0 0");
    assert_eq!(failed.state, CommandState::Failed);
    assert_eq!(failed.replies, ["ERR: MOVE refused"]);
}

#[tokio::test(start_paused = true)]
async fn requests_are_checked_before_they_are_queued() {
    let rig = Rig::new();
    let id = rig.add(ROBOT, "a");
    let manual = |text: &str| request(&id, text, CommandOrigin::Manual);

    assert_eq!(
        code(
            rig.mgr
                .submit(request("robot7", "POS", CommandOrigin::Manual))
        ),
        ErrorCode::NotFound
    );
    assert_eq!(code(rig.mgr.submit(manual("POS"))), ErrorCode::NotConnected);
    assert_eq!(
        code(rig.mgr.execute(manual("POS")).await),
        ErrorCode::NotConnected
    );
    assert_eq!(
        code(
            rig.mgr
                .act(&id, DeviceAction::Home, CommandOrigin::Manual)
                .await
        ),
        ErrorCode::NotConnected
    );

    rig.mgr.connect(&id).await.unwrap();
    assert_eq!(
        code(rig.mgr.submit(manual("   "))),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(rig.mgr.submit(manual("POS\nMOVE 1 1 1"))),
        ErrorCode::InvalidArgument
    );
    // The protocol's own checks.
    let long = format!("MOVE {}", "1".repeat(60));
    assert_eq!(
        code(rig.mgr.submit(manual(&long))),
        ErrorCode::InvalidArgument
    );
    rig.mgr.set_safety(SafetySettings {
        require_home: true,
        ..test_safety()
    });
    assert_eq!(
        code(rig.mgr.submit(manual("MOVE 1 1 1"))),
        ErrorCode::NotHomed
    );
    assert_eq!(
        code(
            rig.mgr
                .act(
                    &id,
                    DeviceAction::Jog {
                        axis: Axis::X,
                        distance: 1.0,
                        feed: None
                    },
                    CommandOrigin::Manual
                )
                .await
        ),
        ErrorCode::NotHomed
    );
    // Nothing of that reached the device.
    assert_eq!(rig.links.device("a").received(), ["Hello", "INFO", "POS"]);

    // Homing lifts the gate.
    rig.mgr.execute(manual("HOME")).await.unwrap();
    assert_eq!(rig.info(&id).state.robot.unwrap().homed, HomeState::Homed);
    rig.mgr.execute(manual("MOVE 1 1 1")).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_request_can_override_the_time_limit() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    rig.links.script("a", |s| s.move_ms = 300);
    // 300 ms is fine within the 400 ms motion limit…
    rig.mgr
        .execute(request(&id, "MOVE 1 0 0", CommandOrigin::Manual))
        .await
        .unwrap();
    // …but not within 50 ms.
    let error = rig
        .mgr
        .execute(CommandRequest {
            timeout_ms: Some(50),
            ..request(&id, "MOVE 2 0 0", CommandOrigin::Manual)
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
    assert!(error.message.contains("50 ms"), "{}", error.message);
}

#[tokio::test(start_paused = true)]
async fn a_typed_action_runs_all_its_lines() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    let motion = MotionParams {
        feed: Some(80.0),
        accel: Some(1200.0),
        ..MotionParams::default()
    };
    let outcome = rig
        .mgr
        .act(
            &id,
            DeviceAction::SetMotion { motion },
            CommandOrigin::Manual,
        )
        .await
        .unwrap();
    assert_eq!(
        outcome
            .commands
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>(),
        ["SPEED 80", "ACCEL 1200"]
    );
    assert!(outcome
        .commands
        .iter()
        .all(|c| c.state == CommandState::Done));
    assert_eq!(outcome.device.state.robot.unwrap().motion.feed, Some(80.0));
    assert_eq!(outcome.device.queue.in_flight, None);

    let position = rig
        .mgr
        .act(&id, DeviceAction::QueryPosition, CommandOrigin::Mcp)
        .await
        .unwrap();
    assert_eq!(position.commands[0].replies, ["POS:1,2,3"]);

    assert_eq!(
        code(
            rig.mgr
                .act(&id, DeviceAction::EncoderReset, CommandOrigin::Manual)
                .await
        ),
        ErrorCode::Unsupported
    );
    assert_eq!(
        code(
            rig.mgr
                .act("robot7", DeviceAction::Home, CommandOrigin::Manual)
                .await
        ),
        ErrorCode::NotFound
    );
}

#[tokio::test(start_paused = true)]
async fn a_failed_line_cancels_the_rest_of_its_action_only() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    let device = rig.links.device("a");
    rig.links.script("a", |s| {
        s.reject.insert("SPEED".into());
    });
    let motion = MotionParams {
        feed: Some(80.0),
        accel: Some(1200.0),
        ..MotionParams::default()
    };
    let (acted, other) = tokio::join!(
        rig.mgr.act(
            &id,
            DeviceAction::SetMotion { motion },
            CommandOrigin::Manual
        ),
        rig.mgr
            .execute(request(&id, "TOOL 1", CommandOrigin::Manual)),
    );
    assert_eq!(code(acted), ErrorCode::DeviceRejected);
    // `ACCEL` was never written; the unrelated command behind the action ran.
    assert_eq!(device.count("SPEED"), 1);
    assert_eq!(device.count("ACCEL"), 0);
    assert_eq!(other.unwrap().state, CommandState::Done);
    let cancelled = rig.command_with("ACCEL 1200");
    assert_eq!(cancelled.state, CommandState::Cancelled);
    assert_eq!(cancelled.sent_at, None);
    assert!(!rig.info(&id).queue.quarantined);
}

#[tokio::test(start_paused = true)]
async fn a_caller_that_stops_waiting_takes_its_queued_command_back() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    let device = rig.links.device("a");
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    let moving = rig
        .mgr
        .submit(request(&id, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;

    // The caller gives up after 10 ms while its command is still waiting behind `MOVE`.
    let gave_up = tokio::time::timeout(
        Duration::from_millis(10),
        rig.mgr
            .execute(request(&id, "TOOL 1", CommandOrigin::Manual)),
    )
    .await;
    assert!(gave_up.is_err());
    let abandoned = rig.command_with("TOOL 1").id;
    assert_eq!(rig.record(abandoned).state, CommandState::Cancelled);
    assert_eq!(rig.info(&id).queue.pending, 0);

    device.say("Ok").await;
    rig.command_is(moving, CommandState::Done).await;
    sleep_ms(20).await;
    assert_eq!(device.count("TOOL"), 0);
}

#[tokio::test(start_paused = true)]
async fn the_queue_is_bounded() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    let moving = rig
        .mgr
        .submit(request(&id, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;
    for _ in 0..1_000 {
        rig.mgr
            .submit(request(&id, "POS", CommandOrigin::Manual))
            .unwrap();
    }
    assert_eq!(
        code(rig.mgr.submit(request(&id, "POS", CommandOrigin::Manual))),
        ErrorCode::Busy
    );
    assert_eq!(rig.info(&id).queue.pending, 1_000);
}

#[tokio::test(start_paused = true)]
async fn device_events_are_coalesced_and_end_with_the_final_state() {
    let mut rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    sleep_ms(200).await;
    rig.drain();

    for _ in 0..200 {
        rig.mgr
            .submit(request(&id, "NOP", CommandOrigin::Manual))
            .unwrap();
    }
    sleep_ms(500).await;
    let events = rig.drain();
    let commands = events
        .iter()
        .filter(|e| matches!(e, CoreEvent::Command { .. }))
        .count();
    // queued + sent + done for each of the 200 commands…
    assert_eq!(commands, 600);
    // …but only a handful of device snapshots, the last one being the truth.
    let snapshots: Vec<&DeviceInfo> = events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::Device { device } => Some(device),
            _ => None,
        })
        .collect();
    assert!(
        !snapshots.is_empty() && snapshots.len() <= 12,
        "{} events",
        snapshots.len()
    );
    assert_eq!(**snapshots.last().unwrap(), rig.info(&id));
    assert_eq!(rig.info(&id).queue.pending, 0);
}

#[tokio::test(start_paused = true)]
async fn a_raw_line_is_followed_by_the_apps_own_lines_ahead_of_the_queue() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    let device = rig.links.device("a");
    let connect_lines = device.received().len();
    rig.links.script("a", |s| {
        for word in ["LEARN", "SPEED", "POS", "TOOL"] {
            s.hold.insert(word.into());
        }
    });

    // The next line is already waiting when `LEARN` completes.
    let learn = rig
        .mgr
        .submit(request(&id, "LEARN", CommandOrigin::Manual))
        .unwrap();
    let next = rig
        .mgr
        .submit(request(&id, "TOOL 1", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(learn, CommandState::Sent).await;
    device.say("Ok").await;

    // The follow-ups go out first, in order, as the app's own commands; the waiting line
    // comes after them. The motion the dialect asked for is never sent.
    until("the mode line to be on the wire", || {
        device.received()[connect_lines..] == ["LEARN", "SPEED 10"]
    })
    .await;
    let mode = rig.command_with("SPEED 10");
    assert_eq!(mode.origin, CommandOrigin::System);
    device.say("Ok").await;
    until("the follow-up query to be on the wire", || {
        device.received()[connect_lines..] == ["LEARN", "SPEED 10", "POS"]
    })
    .await;
    let follow_up = rig.command_with("POS");
    assert_eq!(follow_up.origin, CommandOrigin::System);
    assert_eq!(follow_up.state, CommandState::Sent);
    assert_eq!(rig.record(next).state, CommandState::Queued);

    device.say("POS:4,5,6").await;
    rig.command_is(next, CommandState::Sent).await;
    assert_eq!(rig.record(mode.id).state, CommandState::Done);
    assert_eq!(rig.record(follow_up.id).state, CommandState::Done);
    let position = rig.info(&id).state.robot.unwrap().position.unwrap();
    assert_eq!((position.x, position.y, position.z), (4.0, 5.0, 6.0));
    device.say("Ok").await;
    rig.command_is(next, CommandState::Done).await;
    assert_eq!(device.count("MOVE 1"), 0);

    // The app's own lines are not followed up (no loops), and neither is a line that failed.
    assert_eq!(
        device.received()[connect_lines..],
        ["LEARN", "SPEED 10", "POS", "TOOL 1"]
    );
    let failed = rig
        .mgr
        .submit(request(&id, "LEARN", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(failed, CommandState::Sent).await;
    device.say("ERR: no").await;
    rig.command_is(failed, CommandState::Failed).await;
    sleep_ms(50).await;
    assert_eq!(
        device.count("POS"),
        1 + device.received()[..connect_lines]
            .iter()
            .filter(|l| *l == "POS")
            .count()
    );
}

#[tokio::test(start_paused = true)]
async fn a_command_that_needs_a_beat_gets_it_while_it_runs_and_only_then() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    let device = rig.links.device("a");
    rig.links.script("a", |s| s.move_ms = 300);

    let plain = rig
        .mgr
        .execute(request(&id, "MOVE 1 0 0", CommandOrigin::Manual))
        .await
        .unwrap();
    assert_eq!(plain.state, CommandState::Done);
    assert_eq!(device.count("BEAT"), 0);

    let watched = rig
        .mgr
        .execute(request(&id, "MOVE 2 0 0 KEEP", CommandOrigin::Manual))
        .await
        .unwrap();
    assert_eq!(watched.state, CommandState::Done);
    let beats = device.count("BEAT");
    assert!((13..=16).contains(&beats), "{beats} beats in 300 ms");
    // The beats are no commands: nothing in the history, nothing answered.
    assert!(watched.replies == ["Ok"], "{:?}", watched.replies);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(
        device.count("BEAT"),
        beats,
        "no beat after the command ended"
    );
}
