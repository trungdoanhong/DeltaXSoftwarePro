//! Safety rule 4: Stop has priority, cancels queued work, is allowed always and for
//! everyone, and is not a fault.

use super::rig::*;
use deltax_contract::*;
use tokio::time::Instant;

/// A connected robot whose `MOVE` never answers, with one `MOVE` on the wire.
async fn moving_robot() -> (Rig, String, CommandId) {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;
    (rig, robot, moving)
}

#[tokio::test(start_paused = true)]
async fn stop_cancels_everything_and_writes_the_stop_line_out_of_band() {
    let (rig, robot, moving) = moving_robot().await;
    let device = rig.links.device("a");
    let queued = [
        rig.mgr
            .submit(request(&robot, "POS", CommandOrigin::Mcp))
            .unwrap(),
        rig.mgr
            .submit(request(&robot, "TOOL 1", CommandOrigin::Manual))
            .unwrap(),
    ];
    let before = device.received().len();

    let started = Instant::now();
    rig.mgr
        .stop_device(&robot, CommandOrigin::Mcp)
        .await
        .unwrap();
    // It returns when the line has been quiet for the settle window.
    let elapsed = started.elapsed().as_millis();
    assert!((300..400).contains(&elapsed), "took {elapsed} ms");

    for command in [moving, queued[0], queued[1]] {
        let record = rig.record(command);
        assert_eq!(record.state, CommandState::Cancelled);
        assert_eq!(record.error.unwrap().code, ErrorCode::Cancelled);
    }
    // The stop line went out at once; the queued lines never did.
    assert_eq!(device.received()[before..], ["STOP"]);
    // Not a fault, not a quarantine; only the motion state is no longer trusted.
    let info = rig.info(&robot);
    assert_eq!(info.connection, ConnectionState::Connected);
    assert!(!info.queue.quarantined);
    assert_eq!((info.queue.pending, info.queue.in_flight), (0, None));
    assert!(!info.state.robot.unwrap().position_trusted);
    let cell = rig.mgr.cell_state();
    assert_eq!((cell.mode, cell.fault), (CellMode::Ready, None));

    let log = rig.log(Some(&robot));
    let stop = log
        .iter()
        .find(|l| l.dir == LogDir::Tx && l.text == "STOP")
        .unwrap();
    assert_eq!(stop.origin, Some(CommandOrigin::Mcp));
    assert!(log.iter().any(|l| l.dir == LogDir::Info
        && l.text
            .contains("stop requested by an AI client: 3 command(s) cancelled")));

    // The next command works right away.
    rig.mgr
        .execute(request(&robot, "TOOL 1", CommandOrigin::Manual))
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn replies_inside_the_settle_window_belong_to_nobody() {
    let (rig, robot, moving) = moving_robot().await;
    let device = rig.links.device("a");
    let stopping = tokio::spawn({
        let mgr = rig.mgr.clone();
        let robot = robot.clone();
        async move { mgr.stop_device(&robot, CommandOrigin::Manual).await }
    });
    until("the stop line", || device.count("STOP") == 1).await;

    // Inside the window nothing new is accepted, from anyone.
    for origin in [
        CommandOrigin::Manual,
        CommandOrigin::Mcp,
        CommandOrigin::System,
    ] {
        assert_eq!(
            code(rig.mgr.submit(request(&robot, "POS", origin))),
            ErrorCode::Busy
        );
    }
    // The stopped move's acknowledgement arrives now. It must not complete anything.
    device.say("Ok").await;
    stopping.await.unwrap().unwrap();

    let record = rig.record(moving);
    assert_eq!(record.state, CommandState::Cancelled);
    assert!(record.replies.is_empty());
    let late = rig
        .log(Some(&robot))
        .into_iter()
        .find(|l| l.dir == LogDir::Rx && l.text == "Ok" && l.command.is_none());
    assert!(late.is_some(), "the late Ok is logged without an owner");

    // The first command after the stop gets its own acknowledgement, not a stale one.
    rig.links.script("a", |s| {
        s.hold.insert("TOOL".into());
    });
    let next = rig
        .mgr
        .submit(request(&robot, "TOOL 1", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(next, CommandState::Sent).await;
    sleep_ms(50).await;
    assert_eq!(rig.record(next).state, CommandState::Sent);
    device.say("Ok").await;
    rig.command_is(next, CommandState::Done).await;
}

#[tokio::test(start_paused = true)]
async fn the_settle_window_is_bounded_on_a_chatty_device() {
    let (rig, robot, _moving) = moving_robot().await;
    let device = rig.links.device("a");
    // Automatic reports every 100 ms: the line is never quiet for 300 ms.
    let chatter = tokio::spawn({
        let device = device.clone();
        async move {
            loop {
                sleep_ms(100).await;
                device.say("EVT:tick").await;
            }
        }
    });
    let started = Instant::now();
    rig.mgr
        .stop_device(&robot, CommandOrigin::Manual)
        .await
        .unwrap();
    let elapsed = started.elapsed().as_millis();
    assert!((1_000..1_100).contains(&elapsed), "took {elapsed} ms");
    rig.mgr
        .execute(request(&robot, "TOOL 1", CommandOrigin::Manual))
        .await
        .unwrap();
    chatter.abort();
}

#[tokio::test(start_paused = true)]
async fn stop_is_allowed_always_and_for_everyone() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    let device = rig.links.device("a");

    // Idle: the stop line is still written (the firmware may be running buffered moves).
    rig.mgr
        .stop_device(&robot, CommandOrigin::Manual)
        .await
        .unwrap();
    assert_eq!(device.count("STOP"), 1);

    // While a program runs, from the program, an AI client and a remote client.
    rig.cell.begin_auto("pick").unwrap();
    for (n, origin) in [script("other"), CommandOrigin::Mcp, CommandOrigin::Api]
        .into_iter()
        .enumerate()
    {
        rig.mgr.stop_device(&robot, origin).await.unwrap();
        assert_eq!(device.count("STOP"), n + 2);
    }
    assert_eq!(rig.mode(), CellMode::AutoRunning);

    // While the cell is faulted.
    rig.cell.raise_fault(CellFault {
        code: ErrorCode::ScriptFault,
        message: "boom".into(),
        device: None,
        program: None,
        at: now_ms(),
    });
    rig.mgr
        .stop_device(&robot, CommandOrigin::Mcp)
        .await
        .unwrap();
    rig.mgr.stop_all(CommandOrigin::Api).await;
    assert_eq!(rig.mode(), CellMode::Faulted);
    assert!(device.count("STOP") >= 6);

    // A device without a session has nothing to stop; an unknown one is an error.
    let spare = rig.add(ROBOT, "spare");
    rig.mgr
        .stop_device(&spare, CommandOrigin::Manual)
        .await
        .unwrap();
    assert_eq!(
        code(rig.mgr.stop_device("robot9", CommandOrigin::Manual).await),
        ErrorCode::NotFound
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_without_stop_line_still_gets_its_queue_cancelled() {
    let rig = Rig::new();
    let raw = rig.connected(RAW, "a").await;
    let device = rig.links.device("a");

    // Nothing on the wire and no stop line: nothing to wait for.
    let started = Instant::now();
    rig.mgr
        .stop_device(&raw, CommandOrigin::Manual)
        .await
        .unwrap();
    assert_eq!(started.elapsed().as_millis(), 0);
    assert!(device.received().is_empty());

    // With a command on the wire its reply may still come: the window applies.
    rig.links.script("a", |s| {
        s.hold.insert("SPIN".into());
    });
    let spinning = rig
        .mgr
        .submit(request(&raw, "SPIN 1", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(spinning, CommandState::Sent).await;
    let started = Instant::now();
    rig.mgr
        .stop_device(&raw, CommandOrigin::Manual)
        .await
        .unwrap();
    assert!(started.elapsed().as_millis() >= 300);
    assert_eq!(rig.record(spinning).state, CommandState::Cancelled);
    assert_eq!(device.received(), ["SPIN 1"]);
}

#[tokio::test(start_paused = true)]
async fn stop_all_with_the_cell_ready_clears_on_its_own() {
    let mut rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    let belt = rig.connected(BELT, "b").await;
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;
    rig.drain();

    let started = Instant::now();
    rig.mgr.stop_all(CommandOrigin::Manual).await;
    assert!(started.elapsed().as_millis() < 1_500);

    assert_eq!(rig.cell_modes(), [CellMode::Stopping, CellMode::Ready]);
    let cell = rig.mgr.cell_state();
    assert_eq!((cell.mode, cell.fault), (CellMode::Ready, None));
    assert_eq!(rig.record(moving).state, CommandState::Cancelled);
    assert_eq!(rig.links.device("a").count("STOP"), 1);
    assert_eq!(rig.links.device("b").count("STOP"), 1);
    assert!(!rig.info(&robot).queue.quarantined);

    // The STOP button is always live, and the next manual command works right after it.
    rig.links.script("a", |s| s.hold.clear());
    rig.mgr
        .execute(request(&robot, "MOVE 2 0 0", CommandOrigin::Manual))
        .await
        .unwrap();
    rig.mgr
        .execute(request(&belt, "RUN 50", CommandOrigin::Manual))
        .await
        .unwrap();

    // With nothing connected at all it is a no-op that still ends.
    let empty = Rig::new();
    empty.mgr.stop_all(CommandOrigin::Manual).await;
    assert_eq!(empty.mode(), CellMode::Ready);
}

#[tokio::test(start_paused = true)]
async fn stop_all_while_a_program_runs_cancels_its_commands_without_a_fault() {
    let mut rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    rig.cell.begin_auto("pick").unwrap();
    // The program's worker is waiting for its move.
    let worker = tokio::spawn({
        let mgr = rig.mgr.clone();
        let robot = robot.clone();
        async move {
            mgr.execute(request(&robot, "MOVE 1 0 0", script("pick")))
                .await
        }
    });
    until("the move", || rig.links.device("a").count("MOVE") == 1).await;
    let queued = rig
        .mgr
        .submit(request(&robot, "TOOL 1", script("pick")))
        .unwrap();
    rig.drain();

    let stopping = tokio::spawn({
        let mgr = rig.mgr.clone();
        async move { mgr.stop_all(CommandOrigin::Manual).await }
    });
    until("Stopping", || rig.mode() == CellMode::Stopping).await;

    // The worker learns it was cancelled — not that something failed.
    assert_eq!(code(worker.await.unwrap()), ErrorCode::Cancelled);
    assert_eq!(rig.record(queued).state, CommandState::Cancelled);
    // While stopping: the program's next line is cancelled too, the operator is asked to
    // wait, no program can start, and questions are still answered.
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&robot, "MOVE 2 0 0", script("pick")))
        ),
        ErrorCode::Cancelled
    );
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&robot, "MOVE 2 0 0", CommandOrigin::Manual))
        ),
        ErrorCode::Busy
    );
    assert_eq!(code(rig.cell.begin_auto("place")), ErrorCode::Busy);
    stopping.await.unwrap();

    // The stop did not fault the cell and did not touch the list of programs: the cell is
    // back in Auto until the worker itself reports that it ended.
    let cell = rig.mgr.cell_state();
    assert_eq!(
        (cell.mode, cell.fault.clone()),
        (CellMode::AutoRunning, None)
    );
    assert_eq!(cell.running, ["pick"]);
    assert!(cell.quarantined.is_empty());
    assert_eq!(
        rig.cell_modes(),
        [CellMode::Stopping, CellMode::AutoRunning]
    );

    rig.cell.end_auto("pick");
    assert_eq!(rig.mode(), CellMode::Ready);
    rig.links.script("a", |s| s.hold.clear());
    rig.mgr
        .execute(request(&robot, "MOVE 3 0 0", CommandOrigin::Manual))
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn stopping_one_device_cancels_a_programs_command_and_keeps_the_cell_in_auto() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    let belt = rig.connected(BELT, "b").await;
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    rig.cell.begin_auto("pick").unwrap();
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", script("pick")))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;

    let stopping = tokio::spawn({
        let mgr = rig.mgr.clone();
        let robot = robot.clone();
        async move { mgr.stop_device(&robot, CommandOrigin::Manual).await }
    });
    until("the stop line", || rig.links.device("a").count("STOP") == 1).await;
    assert_eq!(rig.record(moving).error.unwrap().code, ErrorCode::Cancelled);
    // The program's next line to the stopped device is cancelled as well…
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&robot, "MOVE 2 0 0", script("pick")))
        ),
        ErrorCode::Cancelled
    );
    // …while the rest of the cell is untouched.
    rig.mgr
        .execute(request(&belt, "RUN 50", script("pick")))
        .await
        .unwrap();
    assert_eq!(rig.links.device("b").count("STOP"), 0);
    stopping.await.unwrap().unwrap();

    let cell = rig.mgr.cell_state();
    assert_eq!((cell.mode, cell.fault), (CellMode::AutoRunning, None));
    assert_eq!(cell.running, ["pick"]);
}
