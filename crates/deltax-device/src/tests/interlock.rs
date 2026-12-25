//! While the emergency stop is pressed, or nobody can tell, no door gets a line through that
//! moves or switches something.

use super::rig::*;
use deltax_contract::*;

fn lock(reason: InterlockReason) -> Option<CellInterlock> {
    Some(CellInterlock {
        reason,
        message: "The emergency stop is pressed (io0.EStop).".into(),
        device: None,
    })
}

#[tokio::test(start_paused = true)]
async fn no_door_passes_a_locked_cell() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "A").await;
    let before = rig.links.device("A").received().len();
    assert!(!rig
        .mgr
        .set_interlock(lock(InterlockReason::EstopUnreadable)));
    assert_eq!(rig.mode(), CellMode::Ready, "idle: locked, not faulted");

    for origin in [
        CommandOrigin::Manual,
        CommandOrigin::Mcp,
        CommandOrigin::Api,
        CommandOrigin::Plugin { plugin: "p".into() },
    ] {
        for line in ["HOME", "MOVE 1 2 3", "SET 1", "NOT LISTED"] {
            let refused = rig.mgr.submit(request(&robot, line, origin.clone()));
            assert_eq!(code(refused), ErrorCode::EmergencyStop, "{line}");
        }
        assert_eq!(
            code(
                rig.mgr
                    .act(&robot, DeviceAction::Home, origin.clone())
                    .await
            ),
            ErrorCode::EmergencyStop
        );
        let jog = JogHoldRequest {
            device: robot.clone(),
            axis: Axis::X,
            direction: 1,
            feed: Some(50.0),
            joint: None,
            tool_frame: false,
        };
        assert_eq!(
            code(rig.mgr.jog_start(jog, origin).await),
            ErrorCode::EmergencyStop
        );
    }
    assert_eq!(code(rig.cell.begin_auto("pick")), ErrorCode::EmergencyStop);
    assert_eq!(
        rig.links.device("A").received().len(),
        before,
        "nothing on the wire"
    );

    // Questions, STOP, a new connection: always.
    rig.mgr
        .execute(request(&robot, "POS", CommandOrigin::Manual))
        .await
        .expect("a question");
    rig.mgr
        .stop_device(&robot, CommandOrigin::Manual)
        .await
        .expect("STOP");
    rig.mgr.recover(&robot).await.expect("recover");

    rig.mgr.set_interlock(None);
    rig.mgr
        .execute(request(&robot, "HOME", CommandOrigin::Manual))
        .await
        .expect("unlocked");
}

#[tokio::test(start_paused = true)]
async fn pressed_faults_also_at_the_first_reading_and_after_unreadable() {
    let rig = Rig::new();
    assert!(rig.mgr.set_interlock(lock(InterlockReason::EstopPressed)));
    assert_eq!(rig.mode(), CellMode::Faulted);
    // Told once.
    assert!(!rig.mgr.set_interlock(lock(InterlockReason::EstopPressed)));
    assert_eq!(code(rig.mgr.reset_fault(true)), ErrorCode::EmergencyStop);
    rig.mgr.set_interlock(None);
    assert_eq!(rig.mode(), CellMode::Faulted, "a release is not a reset");
    rig.mgr.reset_fault(true).expect("reset");

    assert!(!rig
        .mgr
        .set_interlock(lock(InterlockReason::EstopUnreadable)));
    assert!(rig.mgr.set_interlock(lock(InterlockReason::EstopPressed)));
    assert_eq!(rig.mode(), CellMode::Faulted);
}

#[tokio::test(start_paused = true)]
async fn losing_the_signal_while_something_moves_stops_it() {
    // A program.
    let rig = Rig::new();
    rig.cell.begin_auto("pick").expect("ready");
    assert!(rig
        .mgr
        .set_interlock(lock(InterlockReason::EstopUnreadable)));
    assert_eq!(rig.mode(), CellMode::Faulted);

    // A line sent by hand that still waits.
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "A").await;
    rig.links.script("A", |s| {
        s.hold.insert("MOVE".into());
    });
    rig.mgr
        .submit(request(&robot, "MOVE 1 2 3", CommandOrigin::Manual))
        .expect("queued");
    assert!(rig
        .mgr
        .set_interlock(lock(InterlockReason::EstopUnreadable)));
    assert_eq!(rig.mode(), CellMode::Faulted);

    // Opening a project locks and never faults.
    let rig = Rig::new();
    rig.cell.begin_auto("pick").expect("ready");
    assert!(!rig.mgr.set_interlock(lock(InterlockReason::ProjectOpening)));
}
