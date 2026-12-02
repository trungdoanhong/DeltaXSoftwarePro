//! Safety rules 2, 3 and 6: timeouts, lost links, quarantine, the faulted cell, recovery.

use super::rig::*;
use deltax_contract::*;

/// A robot on port `a` and a belt on port `b`, both connected. `MOVE` on the robot hangs.
async fn robot_and_belt() -> (Rig, String, String) {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    let belt = rig.connected(BELT, "b").await;
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    (rig, robot, belt)
}

#[tokio::test(start_paused = true)]
async fn a_timeout_quarantines_the_device_and_faults_the_cell() {
    let (mut rig, robot, belt) = robot_and_belt().await;
    rig.drain();
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    let behind = [
        rig.mgr
            .submit(request(&robot, "POS", CommandOrigin::Manual))
            .unwrap(),
        rig.mgr
            .submit(request(&robot, "TOOL 1", CommandOrigin::Mcp))
            .unwrap(),
    ];
    let on_belt = rig
        .mgr
        .submit(request(&belt, "RUN 50", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(on_belt, CommandState::Done).await;

    rig.command_is(moving, CommandState::TimedOut).await;

    // The command: outcome unknown.
    let record = rig.record(moving);
    let error = record.error.unwrap();
    assert_eq!(error.code, ErrorCode::Timeout);
    assert!(error.message.contains("400 ms"), "{}", error.message);
    assert!(record.replies.is_empty());
    // The queue behind it is cancelled, not run.
    for command in behind {
        let record = rig.record(command);
        assert_eq!(record.state, CommandState::Cancelled);
        assert_eq!(record.sent_at, None);
        assert_eq!(record.error.unwrap().code, ErrorCode::Cancelled);
    }
    // The device is isolated…
    let info = rig.info(&robot);
    assert_eq!(info.connection, ConnectionState::Connected);
    assert!(info.queue.quarantined);
    assert!(info.queue.quarantine_reason.unwrap().contains("MOVE 1 0 0"));
    assert_eq!((info.queue.pending, info.queue.in_flight), (0, None));
    let robot_state = info.state.robot.unwrap();
    assert!(!robot_state.position_trusted && !robot_state.moving);
    // …and the cell is faulted, naming it.
    let cell = rig.mgr.cell_state();
    assert_eq!(cell.mode, CellMode::Faulted);
    assert_eq!(cell.quarantined, [robot.as_str()]);
    let fault = cell.fault.unwrap();
    assert_eq!(fault.code, ErrorCode::Timeout);
    assert_eq!(fault.device.as_deref(), Some(robot.as_str()));
    assert_eq!(fault.program, None);
    assert_eq!(rig.cell_modes().last(), Some(&CellMode::Faulted));

    // Every device was told to stop, the faulty one included. Nothing was sent twice.
    until("the stop lines", || {
        rig.links.device("a").count("STOP") == 1 && rig.links.device("b").count("STOP") == 1
    })
    .await;
    assert_eq!(rig.links.device("a").count("MOVE"), 1);
    assert_eq!(rig.links.device("a").count("POS"), 1); // the connect line only
    assert_eq!(rig.links.device("a").count("TOOL"), 0);

    // Every command to the quarantined device is refused, queries too, for everyone.
    for origin in [
        CommandOrigin::Manual,
        CommandOrigin::Mcp,
        CommandOrigin::System,
    ] {
        assert_eq!(
            code(rig.mgr.submit(request(&robot, "POS", origin.clone()))),
            ErrorCode::Quarantined
        );
        assert_eq!(
            code(rig.mgr.execute(request(&robot, "MOVE 2 0 0", origin)).await),
            ErrorCode::Quarantined
        );
    }
    // The rest of the cell only answers questions.
    sleep_ms(1_500).await;
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&belt, "RUN 50", CommandOrigin::Manual))
        ),
        ErrorCode::CellFaulted
    );
    assert_eq!(
        code(
            rig.mgr
                .execute(request(&belt, "RUN 50", CommandOrigin::Mcp))
                .await
        ),
        ErrorCode::CellFaulted
    );
    rig.mgr
        .execute(request(&belt, "POS", CommandOrigin::Manual))
        .await
        .unwrap();
    assert_eq!(code(rig.cell.begin_auto("pick")), ErrorCode::CellFaulted);

    let log = rig.log(Some(&robot));
    assert!(log
        .iter()
        .any(|l| l.dir == LogDir::Error && l.text.contains("quarantined")));
}

#[tokio::test(start_paused = true)]
async fn a_late_reply_after_a_timeout_is_credited_to_nobody() {
    let (rig, robot, _belt) = robot_and_belt().await;
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", script("ghost")))
        .unwrap_err();
    // (A program that does not hold the cell cannot send at all.)
    assert_eq!(moving.code, ErrorCode::Cancelled);

    rig.cell.begin_auto("pick").unwrap();
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", script("pick")))
        .unwrap();
    rig.command_is(moving, CommandState::TimedOut).await;
    assert_eq!(
        rig.mgr.cell_state().fault.unwrap().program.as_deref(),
        Some("pick")
    );

    // The robot finishes its move after all and says so.
    let device = rig.links.device("a");
    device.say("Ok").await;
    device.say("POS:1,0,0").await;
    until("the late lines", || {
        rig.log(Some(&robot)).iter().any(|l| l.text == "POS:1,0,0")
    })
    .await;

    let record = rig.record(moving);
    assert_eq!(record.state, CommandState::TimedOut);
    assert!(record.replies.is_empty());
    let late = rig
        .log(Some(&robot))
        .into_iter()
        .rfind(|l| l.dir == LogDir::Rx)
        .unwrap();
    assert_eq!((late.command, late.origin), (None, None));
    // Still isolated: there is no later command the `Ok` could be mistaken for.
    assert!(rig.info(&robot).queue.quarantined);
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&robot, "TOOL 1", CommandOrigin::System))
        ),
        ErrorCode::Quarantined
    );
    assert_eq!(rig.info(&robot).queue.in_flight, None);
}

#[tokio::test(start_paused = true)]
async fn recovering_reconnects_and_only_the_operator_resets_the_fault() {
    let (mut rig, robot, belt) = robot_and_belt().await;
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::TimedOut).await;
    assert_eq!(rig.mode(), CellMode::Faulted);

    // Rule 6: no reset without the confirmation, none while a device is quarantined.
    assert_eq!(code(rig.mgr.reset_fault(false)), ErrorCode::ConfirmRequired);
    let refused = rig.mgr.reset_fault(true).unwrap_err();
    assert_eq!(refused.code, ErrorCode::Quarantined);
    assert!(refused.message.contains(&robot), "{}", refused.message);
    assert_eq!(rig.mode(), CellMode::Faulted);

    // A reconnect that fails changes nothing: still quarantined, still faulted.
    rig.links.script("a", |s| s.hello = None);
    rig.drain();
    assert_eq!(
        code(rig.mgr.recover(&robot).await),
        ErrorCode::NotRecognized
    );
    let info = rig.info(&robot);
    assert_eq!(info.connection, ConnectionState::Disconnected);
    assert!(info.queue.quarantined);
    assert_eq!(info.last_error.unwrap().code, ErrorCode::NotRecognized);
    let cell = rig.mgr.cell_state();
    assert_eq!(cell.mode, CellMode::Faulted);
    assert_eq!(cell.quarantined, [robot.as_str()]);
    assert_eq!(rig.cell_modes(), [CellMode::Recovering, CellMode::Faulted]);
    assert_eq!(code(rig.mgr.reset_fault(true)), ErrorCode::Quarantined);

    // A reconnect that works: the app's own lines pass although the cell is faulted.
    rig.links.script("a", |s| s.hello = Some("World".into()));
    let sessions = rig.links.sessions("a");
    let info = rig.mgr.recover(&robot).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    assert!(!info.queue.quarantined);
    assert_eq!(info.queue.quarantine_reason, None);
    assert_eq!(rig.links.sessions("a"), sessions + 1);
    assert_eq!(rig.links.device("a").received(), ["Hello", "INFO", "POS"]);
    let cell = rig.mgr.cell_state();
    assert_eq!(cell.mode, CellMode::Faulted);
    assert!(cell.quarantined.is_empty());
    assert!(cell.fault.is_some());
    let modes = rig.cell_modes();
    assert_eq!(modes.first(), Some(&CellMode::Recovering));
    assert_eq!(modes.last(), Some(&CellMode::Faulted));
    // Reconnected, but the cell still only answers questions.
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&robot, "TOOL 1", CommandOrigin::Manual))
        ),
        ErrorCode::CellFaulted
    );
    rig.mgr
        .execute(request(&robot, "POS", CommandOrigin::Manual))
        .await
        .unwrap();

    assert_eq!(code(rig.mgr.reset_fault(false)), ErrorCode::ConfirmRequired);
    let cell = rig.mgr.reset_fault(true).unwrap();
    assert_eq!(cell.mode, CellMode::Ready);
    assert_eq!(cell.fault, None);
    assert_eq!(rig.cell_modes(), [CellMode::Ready]);
    // Resetting again is a no-op.
    assert_eq!(rig.mgr.reset_fault(true).unwrap().mode, CellMode::Ready);

    rig.links.script("a", |s| s.hold.clear());
    rig.mgr
        .execute(request(&robot, "MOVE 3 0 0", CommandOrigin::Manual))
        .await
        .unwrap();
    rig.mgr
        .execute(request(&belt, "RUN 50", CommandOrigin::Manual))
        .await
        .unwrap();
    assert_eq!(code(rig.mgr.recover("robot9").await), ErrorCode::NotFound);
}

#[tokio::test(start_paused = true)]
async fn a_plain_reconnect_also_clears_the_quarantine() {
    let (rig, robot, _belt) = robot_and_belt().await;
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::TimedOut).await;

    // Disconnecting does not lift the isolation…
    let info = rig.mgr.disconnect(&robot).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Disconnected);
    assert!(info.queue.quarantined);
    assert_eq!(code(rig.mgr.reset_fault(true)), ErrorCode::Quarantined);
    // …a new session does.
    let info = rig.mgr.connect(&robot).await.unwrap();
    assert!(!info.queue.quarantined);
    assert_eq!(rig.mode(), CellMode::Faulted);
    assert_eq!(rig.mgr.reset_fault(true).unwrap().mode, CellMode::Ready);
}

#[tokio::test(start_paused = true)]
async fn recover_of_a_healthy_device_is_just_a_reconnect() {
    let mut rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    rig.drain();
    let info = rig.mgr.recover(&robot).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(rig.links.sessions("a"), 2);
    // The cell was never anything but Ready.
    assert!(rig.cell_modes().is_empty());
    assert_eq!(rig.mode(), CellMode::Ready);
    rig.mgr
        .execute(request(&robot, "MOVE 1 0 0", CommandOrigin::Manual))
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_link_lost_while_idle_isolates_the_device_without_a_fault() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    rig.links.device("a").unplug().await;
    until("the loss", || {
        rig.info(&robot).connection == ConnectionState::Lost
    })
    .await;

    let info = rig.info(&robot);
    assert!(info.queue.quarantined);
    assert_eq!(info.last_error.unwrap().code, ErrorCode::Disconnected);
    let cell = rig.mgr.cell_state();
    assert_eq!(cell.mode, CellMode::Ready);
    assert_eq!(cell.fault, None);
    assert_eq!(cell.quarantined, [robot.as_str()]);
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&robot, "POS", CommandOrigin::Manual))
        ),
        ErrorCode::NotConnected
    );
    // Stopping a device that is gone is not an error.
    rig.mgr
        .stop_device(&robot, CommandOrigin::Manual)
        .await
        .unwrap();

    // Acknowledging the loss keeps the device isolated until it is connected again.
    let info = rig.mgr.disconnect(&robot).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Disconnected);
    assert!(info.queue.quarantined);

    let info = rig.mgr.connect(&robot).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    assert!(!info.queue.quarantined);
    assert_eq!(info.last_error, None);
    assert!(rig.mgr.cell_state().quarantined.is_empty());
    rig.mgr
        .execute(request(&robot, "POS", CommandOrigin::Manual))
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_link_lost_during_a_command_faults_the_cell() {
    let (rig, robot, belt) = robot_and_belt().await;
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    let behind = rig
        .mgr
        .submit(request(&robot, "POS", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;

    rig.links.device("a").unplug().await;
    rig.command_is(moving, CommandState::Failed).await;

    assert_eq!(
        rig.record(moving).error.unwrap().code,
        ErrorCode::Disconnected
    );
    assert_eq!(rig.record(behind).state, CommandState::Cancelled);
    let info = rig.info(&robot);
    assert_eq!(info.connection, ConnectionState::Lost);
    assert!(info.queue.quarantined);
    assert!(info.queue.quarantine_reason.unwrap().contains("MOVE 1 0 0"));
    let cell = rig.mgr.cell_state();
    assert_eq!(cell.mode, CellMode::Faulted);
    let fault = cell.fault.unwrap();
    assert_eq!(fault.code, ErrorCode::Disconnected);
    assert_eq!(fault.device.as_deref(), Some(robot.as_str()));
    // The other device was stopped.
    until("the belt's stop line", || {
        rig.links.device("b").count("STOP") == 1
    })
    .await;
    assert_eq!(code(rig.mgr.reset_fault(true)), ErrorCode::Quarantined);

    let info = rig.mgr.recover(&robot).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(rig.mgr.reset_fault(true).unwrap().mode, CellMode::Ready);
    sleep_ms(1_500).await; // the belt's settle window after the fault's stop
    rig.mgr
        .execute(request(&belt, "RUN 50", CommandOrigin::Manual))
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_link_lost_while_a_program_runs_faults_the_cell_even_when_idle() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    let belt = rig.connected(BELT, "b").await;
    rig.cell.begin_auto("pick").unwrap();
    assert_eq!(rig.mode(), CellMode::AutoRunning);

    rig.links.device("b").unplug().await;
    until("the fault", || rig.mode() == CellMode::Faulted).await;

    let cell = rig.mgr.cell_state();
    assert_eq!(cell.fault.unwrap().device.as_deref(), Some(belt.as_str()));
    assert_eq!(cell.quarantined, [belt.as_str()]);
    // The program is still listed until its worker reports that it ended.
    assert_eq!(cell.running, ["pick"]);
    until("the robot's stop line", || {
        rig.links.device("a").count("STOP") == 1
    })
    .await;
    assert_eq!(rig.info(&robot).connection, ConnectionState::Connected);
}

#[tokio::test(start_paused = true)]
async fn a_fault_raised_by_a_program_stops_everything_at_once() {
    let (mut rig, robot, belt) = robot_and_belt().await;
    rig.cell.begin_auto("pick").unwrap();
    rig.cell.begin_auto("place").unwrap();
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", script("pick")))
        .unwrap();
    let behind = rig
        .mgr
        .submit(request(&robot, "TOOL 1", script("place")))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;
    rig.drain();

    rig.cell.raise_fault(CellFault {
        code: ErrorCode::ScriptFault,
        message: "GSR1004: the vacuum sensor never closed".into(),
        device: None,
        program: Some("pick".into()),
        at: now_ms(),
    });

    // No awaiting in between: the event is out and the queues are empty when it returns.
    let events = rig.drain();
    let cells: Vec<&CellState> = events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::Cell { cell } => Some(cell),
            _ => None,
        })
        .collect();
    assert_eq!(cells.len(), 1);
    assert_eq!(cells[0].mode, CellMode::Faulted);
    assert_eq!(
        cells[0].fault.as_ref().unwrap().code,
        ErrorCode::ScriptFault
    );
    assert_eq!(cells[0].running, ["pick", "place"]);
    for command in [moving, behind] {
        let record = rig.record(command);
        assert_eq!(record.state, CommandState::Cancelled);
        assert_eq!(record.error.unwrap().code, ErrorCode::Cancelled);
    }
    // A fault that is not a device fault quarantines nothing.
    assert!(rig.mgr.cell_state().quarantined.is_empty());
    assert!(!rig.info(&robot).queue.quarantined);
    until("the stop lines", || {
        rig.links.device("a").count("STOP") == 1 && rig.links.device("b").count("STOP") == 1
    })
    .await;

    // The first fault is the cause; a second one does not replace it, but is announced.
    rig.cell.raise_fault(CellFault {
        code: ErrorCode::ScriptFault,
        message: "another".into(),
        device: None,
        program: Some("place".into()),
        at: now_ms(),
    });
    assert_eq!(rig.cell_modes(), [CellMode::Faulted]);
    assert_eq!(
        rig.mgr.cell_state().fault.unwrap().program.as_deref(),
        Some("pick")
    );

    // Programs end one by one; the cell stays faulted until the operator resets it.
    rig.cell.end_auto("pick");
    assert_eq!(rig.mode(), CellMode::Faulted);
    assert_eq!(rig.mgr.cell_state().running, ["place"]);
    rig.cell.end_auto("place");
    assert_eq!(rig.mode(), CellMode::Faulted);
    assert!(rig.mgr.cell_state().running.is_empty());
    sleep_ms(1_500).await;
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&belt, "RUN 5", CommandOrigin::Manual))
        ),
        ErrorCode::CellFaulted
    );
    assert_eq!(rig.mgr.reset_fault(true).unwrap().mode, CellMode::Ready);
    rig.mgr
        .execute(request(&belt, "RUN 5", CommandOrigin::Manual))
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn resetting_a_fault_takes_the_cell_from_programs_that_never_ended() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    rig.cell.begin_auto("stuck").unwrap();
    rig.cell.raise_fault(CellFault {
        code: ErrorCode::ScriptFault,
        message: "boom".into(),
        device: None,
        program: Some("stuck".into()),
        at: now_ms(),
    });
    let cell = rig.mgr.reset_fault(true).unwrap();
    assert_eq!(cell.mode, CellMode::Ready);
    assert!(cell.running.is_empty());
    sleep_ms(1_500).await;
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&robot, "MOVE 1 0 0", script("stuck")))
        ),
        ErrorCode::Cancelled
    );
}
