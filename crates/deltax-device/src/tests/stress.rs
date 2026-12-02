//! The same machinery on a multi-threaded runtime, in real time: no deadlock, no command
//! lost or left behind, never two commands in flight on one device — whatever the callers do.

use super::rig::*;
use deltax_contract::*;
use std::collections::HashMap;
use std::time::Duration;

/// Limits long enough that a busy test machine cannot cause a timeout by itself.
fn patient() -> SafetySettings {
    SafetySettings {
        command_timeout_ms: 10_000,
        motion_timeout_ms: 10_000,
        ..test_safety()
    }
}

async fn three_robots() -> (Rig, Vec<String>) {
    let rig = Rig::new();
    rig.mgr.set_safety(patient());
    let mut robots = Vec::new();
    for port in ["a", "b", "c"] {
        robots.push(rig.connected(ROBOT, port).await);
    }
    (rig, robots)
}

/// Safety rule 1, read from the `command` events: per device, a command is `sent` only
/// after the one before it is final. Returns how many commands were sent.
fn assert_one_in_flight(events: &[CoreEvent]) -> usize {
    let mut in_flight: HashMap<String, CommandId> = HashMap::new();
    let mut sent = 0;
    for event in events {
        let CoreEvent::Command { command } = event else {
            continue;
        };
        match command.state {
            CommandState::Queued => {}
            CommandState::Sent => {
                sent += 1;
                let before = in_flight.insert(command.device.clone(), command.id);
                assert_eq!(
                    before, None,
                    "{} sent #{} while another command was in flight",
                    command.device, command.id
                );
            }
            _ => {
                if in_flight.get(&command.device) == Some(&command.id) {
                    in_flight.remove(&command.device);
                }
            }
        }
    }
    sent
}

async fn all_final(rig: &Rig, ids: &[CommandId]) {
    until("every accepted command to be final", || {
        ids.iter()
            .all(|id| rig.mgr.command(*id).is_some_and(|r| r.state.is_final()))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_callers_on_many_threads_keep_their_order() {
    let (mut rig, robots) = three_robots().await;
    rig.drain();
    let origins = [
        CommandOrigin::Manual,
        CommandOrigin::Mcp,
        CommandOrigin::Api,
        CommandOrigin::System,
    ];
    const PER_CALLER: usize = 150;

    // Every caller floods all three queues at once.
    let mut callers = Vec::new();
    for (caller, origin) in origins.iter().cloned().enumerate() {
        let mgr = rig.mgr.clone();
        let robots = robots.clone();
        callers.push(tokio::spawn(async move {
            let mut ids = Vec::new();
            for n in 0..PER_CALLER {
                let robot = &robots[(n + caller) % robots.len()];
                let text = format!("SET {caller} {n}");
                ids.push(mgr.submit(request(robot, &text, origin.clone())).unwrap());
                if n % 16 == 0 {
                    tokio::task::yield_now().await;
                }
            }
            ids
        }));
    }
    let mut ids = Vec::new();
    for caller in callers {
        let joined = tokio::time::timeout(Duration::from_secs(20), caller).await;
        ids.extend(joined.expect("no deadlock").unwrap());
    }
    all_final(&rig, &ids).await;

    // Every command completed with its own acknowledgement and kept its owner.
    for id in &ids {
        let record = rig.record(*id);
        assert_eq!(record.state, CommandState::Done, "{record:?}");
        assert_eq!(record.replies, ["Ok"]);
        let caller: usize = record.text.split(' ').nth(1).unwrap().parse().unwrap();
        assert_eq!(record.origin, origins[caller]);
    }
    // On each wire: every line once, and each caller's lines in the order it queued them.
    let mut total = 0;
    for port in ["a", "b", "c"] {
        let lines: Vec<String> = rig
            .links
            .device(port)
            .received()
            .into_iter()
            .filter(|line| line.starts_with("SET"))
            .collect();
        total += lines.len();
        for caller in 0..origins.len() {
            let prefix = format!("SET {caller} ");
            let numbers: Vec<usize> = lines
                .iter()
                .filter_map(|line| line.strip_prefix(&prefix))
                .map(|n| n.parse().unwrap())
                .collect();
            assert!(numbers.windows(2).all(|pair| pair[0] < pair[1]));
        }
    }
    assert_eq!(total, origins.len() * PER_CALLER);
    assert_eq!(assert_one_in_flight(&rig.drain()), total);
    assert_eq!(rig.mode(), CellMode::Ready);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stops_and_a_fault_in_the_middle_of_heavy_traffic() {
    let (mut rig, robots) = three_robots().await;
    for port in ["a", "b", "c"] {
        rig.links.script(port, |s| s.move_ms = 2); // the queues stay full
    }
    rig.drain();
    rig.cell.begin_auto("pick").unwrap();

    // Two workers of the program move the robots, an AI client keeps asking for positions.
    let mut callers = Vec::new();
    for (caller, origin) in [script("pick"), script("pick"), CommandOrigin::Mcp]
        .into_iter()
        .enumerate()
    {
        let mgr = rig.mgr.clone();
        let robots = robots.clone();
        callers.push(tokio::spawn(async move {
            let text = if origin == CommandOrigin::Mcp {
                "POS"
            } else {
                "MOVE 1 0 0"
            };
            let mut ids = Vec::new();
            for n in 0..400 {
                let robot = &robots[(n + caller) % robots.len()];
                match mgr.submit(request(robot, text, origin.clone())) {
                    Ok(id) => ids.push(id),
                    // Refused while a stop settles, and for good once the cell is faulted.
                    Err(e) => assert!(
                        matches!(
                            e.code,
                            ErrorCode::Cancelled | ErrorCode::Busy | ErrorCode::CellFaulted
                        ),
                        "{e:?}"
                    ),
                }
                if n % 4 == 0 {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            }
            ids
        }));
    }

    // Meanwhile: one robot is stopped, then everything, then the program raises a fault.
    let mut stops = Vec::new();
    tokio::time::sleep(Duration::from_millis(20)).await;
    stops.push(tokio::spawn({
        let mgr = rig.mgr.clone();
        let robot = robots[0].clone();
        async move {
            mgr.stop_device(&robot, CommandOrigin::Manual)
                .await
                .unwrap()
        }
    }));
    tokio::time::sleep(Duration::from_millis(30)).await;
    stops.push(tokio::spawn({
        let mgr = rig.mgr.clone();
        async move { mgr.stop_all(CommandOrigin::Api).await }
    }));
    tokio::time::sleep(Duration::from_millis(40)).await;
    rig.cell.raise_fault(CellFault {
        code: ErrorCode::ScriptFault,
        message: "the vacuum sensor says the part is gone".into(),
        device: None,
        program: Some("pick".into()),
        at: now_ms(),
    });

    let mut ids = Vec::new();
    for caller in callers {
        let joined = tokio::time::timeout(Duration::from_secs(20), caller).await;
        ids.extend(joined.expect("no deadlock").unwrap());
    }
    for stop in stops {
        tokio::time::timeout(Duration::from_secs(20), stop)
            .await
            .expect("a stop always returns")
            .unwrap();
    }

    // Nothing that was accepted is left behind, and nothing is waiting any more.
    all_final(&rig, &ids).await;
    until("the queues to be empty", || {
        robots.iter().all(|robot| {
            let queue = rig.info(robot).queue;
            queue.pending == 0 && queue.in_flight.is_none()
        })
    })
    .await;
    let outcomes: Vec<CommandState> = ids.iter().map(|id| rig.record(*id).state).collect();
    assert!(outcomes
        .iter()
        .all(|state| matches!(state, CommandState::Done | CommandState::Cancelled)));
    assert!(outcomes.contains(&CommandState::Done));
    assert!(outcomes.contains(&CommandState::Cancelled));

    // The stops were stops and the fault was a fault: nobody is quarantined, the program
    // still has to say it ended, every robot got its stop lines.
    let cell = rig.mgr.cell_state();
    assert_eq!(cell.mode, CellMode::Faulted);
    assert_eq!(cell.fault.unwrap().program.as_deref(), Some("pick"));
    assert_eq!(cell.running, ["pick"]);
    assert!(cell.quarantined.is_empty());
    for port in ["a", "b", "c"] {
        assert!(rig.links.device(port).count("STOP") >= 1, "port {port}");
    }
    assert_one_in_flight(&rig.drain());

    // The operator resets the cell; the robots take commands again.
    rig.cell.end_auto("pick");
    assert_eq!(rig.mgr.reset_fault(true).unwrap().mode, CellMode::Ready);
    for robot in &robots {
        // (the settle window of the last stop may still be open for a moment)
        let mut accepted = None;
        until("the robot to accept commands again", || {
            accepted = rig
                .mgr
                .submit(request(robot, "MOVE 2 0 0", CommandOrigin::Manual))
                .ok();
            accepted.is_some()
        })
        .await;
        all_final(&rig, &[accepted.unwrap()]).await;
        assert_eq!(rig.record(accepted.unwrap()).state, CommandState::Done);
    }
}
