//! Safety rule 5 through the manager: who may send what, in which cell mode.

use super::rig::*;
use deltax_contract::*;

const QUERY: &str = "POS";
const CHANGE: &str = "TOOL 1";
const MOTION: &str = "MOVE 1 0 0";

const OUTSIDERS: [CommandOrigin; 3] = [
    CommandOrigin::Manual,
    CommandOrigin::Mcp,
    CommandOrigin::Api,
];

/// Queue `text` and say why it was refused, if it was.
fn refused(rig: &Rig, device: &str, text: &str, origin: CommandOrigin) -> Option<ErrorCode> {
    rig.mgr
        .submit(request(device, text, origin))
        .err()
        .map(|e| e.code)
}

async fn idle(rig: &Rig, device: &str) {
    until("the queue to empty", || {
        let queue = rig.info(device).queue;
        queue.pending == 0 && queue.in_flight.is_none()
    })
    .await;
}

fn fault(message: &str) -> CellFault {
    CellFault {
        code: ErrorCode::ScriptFault,
        message: message.into(),
        device: None,
        program: Some("pick".into()),
        at: now_ms(),
    }
}

#[tokio::test(start_paused = true)]
async fn while_a_program_runs_everyone_else_may_only_ask() {
    let mut rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    rig.drain();

    // Ready: operators and remote clients are free; a program must hold the cell first.
    for text in [QUERY, CHANGE, MOTION] {
        for origin in OUTSIDERS {
            assert_eq!(refused(&rig, &robot, text, origin), None);
        }
        assert_eq!(refused(&rig, &robot, text, CommandOrigin::System), None);
        assert_eq!(
            refused(&rig, &robot, text, script("pick")),
            Some(ErrorCode::Cancelled)
        );
    }
    idle(&rig, &robot).await;
    assert!(rig.cell_modes().is_empty());

    rig.cell.begin_auto("pick").unwrap();
    let cell = rig.mgr.cell_state();
    assert_eq!(cell.mode, CellMode::AutoRunning);
    assert_eq!(cell.running, ["pick"]);
    assert_eq!(rig.cell_modes(), [CellMode::AutoRunning]);

    // Auto: the others may ask, not act.
    for origin in OUTSIDERS {
        assert_eq!(refused(&rig, &robot, QUERY, origin.clone()), None);
        assert_eq!(
            refused(&rig, &robot, CHANGE, origin.clone()),
            Some(ErrorCode::CellAuto)
        );
        assert_eq!(
            refused(&rig, &robot, MOTION, origin),
            Some(ErrorCode::CellAuto)
        );
    }
    // The program that holds the cell may do anything; another program nothing.
    for text in [QUERY, CHANGE, MOTION] {
        assert_eq!(refused(&rig, &robot, text, script("pick")), None);
        assert_eq!(
            refused(&rig, &robot, text, script("place")),
            Some(ErrorCode::Cancelled)
        );
        assert_eq!(refused(&rig, &robot, text, CommandOrigin::System), None);
    }
    idle(&rig, &robot).await;

    // Typed actions and hold-to-jog are judged like raw lines.
    let home = rig
        .mgr
        .act(&robot, DeviceAction::Home, CommandOrigin::Manual)
        .await;
    assert_eq!(code(home), ErrorCode::CellAuto);
    let tool = DeviceAction::SetEndEffector {
        on: true,
        value: None,
    };
    assert_eq!(
        code(rig.mgr.act(&robot, tool.clone(), CommandOrigin::Mcp).await),
        ErrorCode::CellAuto
    );
    rig.mgr
        .act(&robot, DeviceAction::QueryPosition, CommandOrigin::Mcp)
        .await
        .unwrap();
    rig.mgr.act(&robot, tool, script("pick")).await.unwrap();
    let jog = JogHoldRequest {
        device: robot.clone(),
        axis: Axis::X,
        direction: 1,
        feed: None,
        joint: None,
        tool_frame: false,
    };
    assert_eq!(
        code(rig.mgr.jog_start(jog, CommandOrigin::Manual).await),
        ErrorCode::CellAuto
    );
    // A refusal never reaches the wire.
    assert_eq!(rig.links.device("a").count("HOME"), 0);
    assert_eq!(rig.links.device("a").count("JOG"), 0);

    // The program ends: the cell is free again.
    rig.cell.end_auto("pick");
    assert_eq!(rig.mode(), CellMode::Ready);
    assert_eq!(refused(&rig, &robot, MOTION, CommandOrigin::Manual), None);
    assert_eq!(
        refused(&rig, &robot, QUERY, script("pick")),
        Some(ErrorCode::Cancelled)
    );
}

#[tokio::test(start_paused = true)]
async fn the_cell_is_held_until_the_last_program_ends() {
    let mut rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    rig.drain();

    rig.cell.begin_auto("pick").unwrap();
    rig.cell.begin_auto("pick").unwrap(); // starting twice is one start
    rig.cell.begin_auto("place").unwrap();
    assert_eq!(rig.mgr.cell_state().running, ["pick", "place"]);
    // Both hold the cell.
    assert_eq!(refused(&rig, &robot, MOTION, script("pick")), None);
    assert_eq!(refused(&rig, &robot, MOTION, script("place")), None);

    rig.cell.end_auto("pick");
    rig.cell.end_auto("nobody"); // ending what never started changes nothing
    assert_eq!(rig.mode(), CellMode::AutoRunning);
    assert_eq!(
        refused(&rig, &robot, MOTION, script("pick")),
        Some(ErrorCode::Cancelled)
    );
    assert_eq!(
        refused(&rig, &robot, MOTION, CommandOrigin::Manual),
        Some(ErrorCode::CellAuto)
    );

    rig.cell.end_auto("place");
    let cell = rig.mgr.cell_state();
    assert_eq!(cell.mode, CellMode::Ready);
    assert!(cell.running.is_empty());

    // One event per change, none for the calls that changed nothing.
    let events: Vec<(CellMode, Vec<String>)> = rig
        .drain()
        .into_iter()
        .filter_map(|event| match event {
            CoreEvent::Cell { cell } => Some((cell.mode, cell.running)),
            _ => None,
        })
        .collect();
    assert_eq!(
        events,
        [
            (CellMode::AutoRunning, vec!["pick".to_string()]),
            (
                CellMode::AutoRunning,
                vec!["pick".to_string(), "place".to_string()]
            ),
            (CellMode::AutoRunning, vec!["place".to_string()]),
            (CellMode::Ready, vec![]),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_faulted_cell_only_answers_questions() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    rig.cell.begin_auto("pick").unwrap();
    rig.cell.raise_fault(fault("the gripper lost the part"));
    assert_eq!(rig.mode(), CellMode::Faulted);
    // The fault stopped the robot; let its line settle so that only the cell rule answers.
    sleep_ms(1_100).await;

    for origin in OUTSIDERS.into_iter().chain([script("pick")]) {
        assert_eq!(refused(&rig, &robot, QUERY, origin.clone()), None);
        assert_eq!(
            refused(&rig, &robot, CHANGE, origin.clone()),
            Some(ErrorCode::CellFaulted)
        );
        assert_eq!(
            refused(&rig, &robot, MOTION, origin),
            Some(ErrorCode::CellFaulted)
        );
    }
    // The app's own lines (a reconnect) pass.
    for text in [QUERY, CHANGE, MOTION] {
        assert_eq!(refused(&rig, &robot, text, CommandOrigin::System), None);
    }
    // A program that does not hold the cell may not even ask; the fault is named first.
    assert_eq!(
        refused(&rig, &robot, QUERY, script("place")),
        Some(ErrorCode::Cancelled)
    );
    assert_eq!(
        refused(&rig, &robot, MOTION, script("place")),
        Some(ErrorCode::CellFaulted)
    );
    let home = rig
        .mgr
        .act(&robot, DeviceAction::Home, CommandOrigin::Manual)
        .await;
    assert_eq!(code(home), ErrorCode::CellFaulted);
    let jog = JogHoldRequest {
        device: robot.clone(),
        axis: Axis::Z,
        direction: -1,
        feed: None,
        joint: None,
        tool_frame: false,
    };
    assert_eq!(
        code(rig.mgr.jog_start(jog, CommandOrigin::Manual).await),
        ErrorCode::CellFaulted
    );

    // No program starts in a faulted cell, and a program that ends leaves it faulted.
    assert_eq!(code(rig.cell.begin_auto("place")), ErrorCode::CellFaulted);
    rig.cell.end_auto("pick");
    let cell = rig.mgr.cell_state();
    assert_eq!(cell.mode, CellMode::Faulted);
    assert!(cell.running.is_empty());
    assert_eq!(
        refused(&rig, &robot, QUERY, script("pick")),
        Some(ErrorCode::Cancelled)
    );

    // Only the operator's confirmed reset frees it.
    assert_eq!(code(rig.mgr.reset_fault(false)), ErrorCode::ConfirmRequired);
    assert_eq!(rig.mode(), CellMode::Faulted);
    assert_eq!(rig.mgr.reset_fault(true).unwrap().mode, CellMode::Ready);
    assert_eq!(refused(&rig, &robot, MOTION, CommandOrigin::Manual), None);
    rig.cell.begin_auto("place").unwrap();
    // Resetting a cell that is not faulted is not an error.
    assert_eq!(
        rig.mgr.reset_fault(true).unwrap().mode,
        CellMode::AutoRunning
    );
}

#[tokio::test(start_paused = true)]
async fn while_a_device_is_recovered_the_cell_is_busy() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    let belt = rig.connected(BELT, "b").await;
    rig.cell.raise_fault(fault("boom"));
    sleep_ms(1_100).await;

    // The robot takes half a second to answer the handshake of its new session.
    rig.links.script("a", |s| s.hello_delay_ms = 500);
    let recovering = tokio::spawn({
        let mgr = rig.mgr.clone();
        let robot = robot.clone();
        async move { mgr.recover(&robot).await }
    });
    until("Recovering", || rig.mode() == CellMode::Recovering).await;

    for origin in OUTSIDERS {
        assert_eq!(refused(&rig, &belt, "POS", origin.clone()), None);
        assert_eq!(
            refused(&rig, &belt, "RUN 50", origin),
            Some(ErrorCode::Busy)
        );
    }
    assert_eq!(code(rig.cell.begin_auto("pick")), ErrorCode::Busy);
    assert_eq!(code(rig.mgr.reset_fault(true)), ErrorCode::Busy);

    let info = recovering.await.unwrap().unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(rig.mode(), CellMode::Faulted);
    assert_eq!(
        refused(&rig, &belt, "RUN 50", CommandOrigin::Manual),
        Some(ErrorCode::CellFaulted)
    );
}

#[tokio::test(start_paused = true)]
async fn the_cell_rule_is_reported_before_the_homing_rule() {
    let rig = Rig::new();
    rig.mgr.set_safety(SafetySettings {
        require_home: true,
        ..test_safety()
    });
    let robot = rig.connected(ROBOT, "a").await;

    // Ready: the operator is told to home first.
    assert_eq!(
        refused(&rig, &robot, MOTION, CommandOrigin::Manual),
        Some(ErrorCode::NotHomed)
    );
    rig.cell.begin_auto("pick").unwrap();
    // Auto: homing would not help — the cell is not theirs. The program gets the real reason.
    assert_eq!(
        refused(&rig, &robot, MOTION, CommandOrigin::Manual),
        Some(ErrorCode::CellAuto)
    );
    let jog = DeviceAction::Jog {
        axis: Axis::X,
        distance: 1.0,
        feed: None,
    };
    assert_eq!(
        code(rig.mgr.act(&robot, jog, CommandOrigin::Mcp).await),
        ErrorCode::CellAuto
    );
    assert_eq!(
        refused(&rig, &robot, MOTION, script("pick")),
        Some(ErrorCode::NotHomed)
    );
    rig.mgr
        .execute(request(&robot, "HOME", script("pick")))
        .await
        .unwrap();
    assert_eq!(refused(&rig, &robot, MOTION, script("pick")), None);
}
