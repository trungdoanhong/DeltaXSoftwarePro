//! The device list (add / update / remove / replace), the log as the app sees it, shutdown.

use super::rig::*;
use deltax_contract::*;
use std::sync::atomic::Ordering;
use tokio::time::Instant;

fn config(id: &str, name: &str, profile: &str, port: &str) -> DeviceConfig {
    DeviceConfig {
        id: id.to_string(),
        name: name.to_string(),
        kind: match profile {
            ROBOT => DeviceKind::Robot,
            BELT => DeviceKind::Conveyor,
            _ => DeviceKind::Generic,
        },
        profile: profile.to_string(),
        link: serial(port),
        auto_connect: false,
        options: DeviceOptions::default(),
        usb: None,
    }
}

fn removed_ids(events: &[CoreEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            CoreEvent::DeviceRemoved { id } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn ids_and_names_are_assigned_when_a_device_is_added() {
    let mut rig = Rig::new();
    assert_eq!(rig.add(ROBOT, "a"), "robot0");
    assert_eq!(rig.add(ROBOT, "b"), "robot1");
    assert_eq!(rig.add(BELT, "c"), "conveyor0");
    assert_eq!(rig.add(RAW, "d"), "device0");

    let robot = rig.info("robot0");
    assert_eq!(robot.config.name, "Test Robot");
    assert_eq!(robot.config.kind, DeviceKind::Robot);
    assert_eq!(robot.config.link, serial("a"));
    assert_eq!(robot.connection, ConnectionState::Disconnected);
    assert_eq!(robot.queue, QueueInfo::default());
    assert_eq!((robot.identity, robot.last_error), (None, None));
    // The state has the shape of the profile from the start.
    assert!(robot.state.robot.is_some());
    assert!(rig.info("conveyor0").state.conveyor.is_some());

    // The profile decides the kind; a given name is kept (trimmed).
    let feeder = rig
        .mgr
        .add(NewDevice {
            name: Some("  Feeder ".into()),
            kind: DeviceKind::Robot,
            profile: BELT.into(),
            link: serial("e"),
        })
        .unwrap();
    assert_eq!(feeder.config.id, "conveyor1");
    assert_eq!(feeder.config.name, "Feeder");
    assert_eq!(feeder.config.kind, DeviceKind::Conveyor);

    let unknown = rig.mgr.add(NewDevice {
        name: None,
        kind: DeviceKind::Robot,
        profile: "no-such-profile".into(),
        link: serial("f"),
    });
    assert_eq!(code(unknown), ErrorCode::NotFound);

    // Every added device was announced, in order.
    let announced: Vec<String> = rig
        .drain()
        .into_iter()
        .filter_map(|event| match event {
            CoreEvent::Device { device } => Some(device.config.id),
            _ => None,
        })
        .collect();
    assert_eq!(
        announced,
        ["robot0", "robot1", "conveyor0", "device0", "conveyor1"]
    );

    // A removed device frees its id; the list keeps its order.
    rig.mgr.remove("robot0").await.unwrap();
    assert_eq!(removed_ids(&rig.drain()), ["robot0"]);
    assert_eq!(code(rig.mgr.device("robot0")), ErrorCode::NotFound);
    assert_eq!(code(rig.mgr.remove("robot0").await), ErrorCode::NotFound);
    assert_eq!(rig.add(ROBOT, "g"), "robot0");
    let ids: Vec<String> = rig.mgr.configs().into_iter().map(|c| c.id).collect();
    assert_eq!(
        ids,
        ["robot1", "conveyor0", "device0", "conveyor1", "robot0"]
    );
    let listed: Vec<String> = rig.mgr.devices().into_iter().map(|d| d.config.id).collect();
    assert_eq!(listed, ids);
}

#[tokio::test(start_paused = true)]
async fn update_changes_the_link_and_profile_only_while_disconnected() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;

    // Name, options and auto-connect can change at any time.
    let mut wanted = rig.info(&robot).config;
    wanted.name = "Picker".into();
    wanted.auto_connect = false;
    wanted.options.safe_z = Some(-250.0);
    let info = rig.mgr.update(wanted.clone()).unwrap();
    assert_eq!(info.config, wanted);
    assert_eq!(info.connection, ConnectionState::Connected);
    assert!(info.identity.is_some());
    assert_eq!(rig.mgr.configs(), [wanted.clone()]);

    // The link and the profile cannot change under a session.
    let mut rewired = wanted.clone();
    rewired.link = serial("z");
    assert_eq!(code(rig.mgr.update(rewired.clone())), ErrorCode::Busy);
    let mut retyped = wanted.clone();
    retyped.profile = BELT.into();
    assert_eq!(code(rig.mgr.update(retyped)), ErrorCode::Busy);
    assert_eq!(rig.info(&robot).config, wanted);

    rig.mgr.disconnect(&robot).await.unwrap();
    let info = rig.mgr.update(rewired.clone()).unwrap();
    assert_eq!(info.config.link, serial("z"));
    assert_eq!(info.identity, None);

    let mut broken = rewired.clone();
    broken.profile = "no-such-profile".into();
    assert_eq!(code(rig.mgr.update(broken)), ErrorCode::NotFound);
    let mut ghost = rewired.clone();
    ghost.id = "robot9".into();
    assert_eq!(code(rig.mgr.update(ghost)), ErrorCode::NotFound);

    // `robot0` cannot become a belt: programs know it by its id.
    let mut other = rewired.clone();
    other.profile = BELT.into();
    let refused = rig.mgr.update(other).unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidArgument);
    assert!(refused.message.contains("is a robot"), "{refused}");
    // A plain device can become anything.
    let mut raw = rewired.clone();
    raw.profile = RAW.into();
    assert_eq!(
        rig.mgr.update(raw).unwrap().config.kind,
        DeviceKind::Generic
    );

    // Another profile: the kind and the state follow it; a blank name keeps the old one;
    // the options set for the old model are dropped.
    let mut belt = rewired.clone();
    belt.profile = BELT.into();
    belt.name = "  ".into();
    let info = rig.mgr.update(belt).unwrap();
    assert_eq!(info.config.kind, DeviceKind::Conveyor);
    assert_eq!(info.config.name, "Picker");
    assert_eq!(info.config.options, DeviceOptions::default());
    assert!(info.state.robot.is_none() && info.state.conveyor.is_some());

    // A simulator keeps the model it plays: it changes model (a Delta X S changes size)
    // only as a simulator of the new one.
    let before = rig.info(&robot).config;
    let mut sim = before.clone();
    sim.link = LinkConfig::Simulated {
        model: ROBOT.into(),
    };
    assert_eq!(
        code(rig.mgr.update(sim.clone())),
        ErrorCode::InvalidArgument
    );
    sim.link = LinkConfig::Simulated { model: BELT.into() };
    assert_eq!(rig.mgr.update(sim).unwrap().config.profile, BELT);
    rig.mgr.update(before).unwrap();

    // The next session uses the new link and speaks the new profile.
    rig.links.script("z", |s| {
        s.belt = true;
        s.hello = None;
    });
    rig.mgr.connect(&robot).await.unwrap();
    assert_eq!(rig.links.sessions("a"), 1);
    assert_eq!(rig.links.device("z").received(), ["IsBelt"]);
}

#[tokio::test(start_paused = true)]
async fn removing_a_device_ends_its_session_and_its_quarantine() {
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
    let queued = rig
        .mgr
        .submit(request(&robot, "POS", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;
    rig.drain();

    rig.mgr.remove(&robot).await.unwrap();
    assert!(rig.links.device("a").is_closed());
    for command in [moving, queued] {
        assert_eq!(rig.record(command).state, CommandState::Cancelled);
    }
    assert_eq!(code(rig.mgr.device(&robot)), ErrorCode::NotFound);
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&robot, "POS", CommandOrigin::Manual))
        ),
        ErrorCode::NotFound
    );
    assert_eq!(code(rig.mgr.connect(&robot).await), ErrorCode::NotFound);
    // `deviceRemoved` is the last word about it.
    let events = rig.drain();
    assert_eq!(removed_ids(&events), [robot.as_str()]);
    let last_mention = events.iter().rposition(|event| match event {
        CoreEvent::Device { device } => device.config.id == robot,
        CoreEvent::DeviceRemoved { id } => *id == robot,
        _ => false,
    });
    assert!(matches!(
        last_mention.map(|at| &events[at]),
        Some(CoreEvent::DeviceRemoved { .. })
    ));
    // Removing one device is not a fault.
    assert_eq!(rig.mode(), CellMode::Ready);

    // A quarantined device that is removed no longer blocks the reset.
    rig.links.script("b", |s| {
        s.hold.insert("RUN".into());
    });
    let silent = rig
        .mgr
        .execute(request(&belt, "RUN 50", CommandOrigin::Manual))
        .await;
    assert_eq!(code(silent), ErrorCode::Timeout);
    assert_eq!(rig.mgr.cell_state().quarantined, [belt.as_str()]);
    assert_eq!(code(rig.mgr.reset_fault(true)), ErrorCode::Quarantined);
    rig.mgr.remove(&belt).await.unwrap();
    assert!(rig.mgr.cell_state().quarantined.is_empty());
    assert_eq!(rig.mgr.reset_fault(true).unwrap().mode, CellMode::Ready);
    assert!(rig.mgr.devices().is_empty());
}

#[tokio::test(start_paused = true)]
async fn replace_all_swaps_the_whole_device_list() {
    let mut rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    let _belt = rig.connected(BELT, "b").await;
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;
    rig.drain();

    // Another project is opened. It happens to use the id `robot0` too.
    let project = vec![
        config("robot0", "New robot", ROBOT, "x"),
        config("feeder", "Feeder", BELT, "y"),
        config("robot0", "A second robot0", ROBOT, "w"), // duplicate id: skipped
        config("  ", "No id", ROBOT, "v"),               // no id: skipped
        config("ghost", "Unknown model", "no-such-profile", "u"), // kept; cannot connect
    ];
    rig.mgr.replace_all(project.clone()).await;

    // The old devices are gone: sessions closed, work cancelled.
    assert!(rig.links.device("a").is_closed());
    assert!(rig.links.device("b").is_closed());
    assert_eq!(rig.record(moving).state, CommandState::Cancelled);

    // The new ones are there, in order, disconnected.
    let kept = [project[0].clone(), project[1].clone(), project[4].clone()];
    assert_eq!(rig.mgr.configs(), kept);
    for device in rig.mgr.devices() {
        assert_eq!(device.connection, ConnectionState::Disconnected);
        assert_eq!(device.queue, QueueInfo::default());
        assert_eq!(device.identity, None);
    }
    assert!(rig.info("robot0").state.robot.is_some());
    assert!(rig.info("feeder").state.conveyor.is_some());

    // Events: first the removals, then one snapshot per new device.
    let events = rig.drain();
    assert_eq!(removed_ids(&events), ["robot0", "conveyor0"]);
    let last_removal = events
        .iter()
        .rposition(|event| matches!(event, CoreEvent::DeviceRemoved { .. }))
        .unwrap();
    let announced: Vec<(String, String)> = events[last_removal..]
        .iter()
        .filter_map(|event| match event {
            CoreEvent::Device { device } => {
                Some((device.config.id.clone(), device.config.name.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        announced,
        [
            ("robot0".to_string(), "New robot".to_string()),
            ("feeder".to_string(), "Feeder".to_string()),
            ("ghost".to_string(), "Unknown model".to_string()),
        ]
    );

    // The new `robot0` is a new device on its own link.
    let info = rig.mgr.connect("robot0").await.unwrap();
    assert_eq!(info.config.name, "New robot");
    assert_eq!((rig.links.sessions("x"), rig.links.sessions("a")), (1, 1));
    assert_eq!(code(rig.mgr.connect("ghost").await), ErrorCode::NotFound);
    assert_eq!(
        rig.info("ghost").last_error.unwrap().code,
        ErrorCode::NotFound
    );

    // An empty project.
    rig.mgr.replace_all(Vec::new()).await;
    assert!(rig.mgr.devices().is_empty());
    assert!(rig.mgr.configs().is_empty());
    assert!(rig.links.device("x").is_closed());
    assert_eq!(removed_ids(&rig.drain()), ["robot0", "feeder", "ghost"]);
}

#[tokio::test(start_paused = true)]
async fn the_log_is_one_numbered_stream_that_can_be_paged_and_filtered() {
    let mut rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    let belt = rig.connected(BELT, "b").await;
    let tool = rig
        .mgr
        .execute(request(&robot, "TOOL 1", CommandOrigin::Mcp))
        .await
        .unwrap();
    rig.mgr
        .execute(request(&belt, "RUN 50", CommandOrigin::Manual))
        .await
        .unwrap();

    // One sequence across all devices, oldest first, and every line was also an event.
    let all = rig.log(None);
    assert!(all.windows(2).all(|pair| pair[0].seq < pair[1].seq));
    let events: Vec<LogLine> = rig
        .drain()
        .into_iter()
        .filter_map(|event| match event {
            CoreEvent::Log { line } => Some(line),
            _ => None,
        })
        .collect();
    assert_eq!(events, all);

    // By device. A command's lines carry its owner and its id.
    let of_robot = rig.log(Some(&robot));
    assert!(of_robot
        .iter()
        .all(|l| l.device.as_deref() == Some(robot.as_str())));
    let wire: Vec<(LogDir, &str)> = of_robot
        .iter()
        .filter(|l| l.dir != LogDir::Info)
        .map(|l| (l.dir, l.text.as_str()))
        .collect();
    assert_eq!(
        wire,
        [
            (LogDir::Tx, "Hello"),
            (LogDir::Rx, "World"),
            (LogDir::Tx, "INFO"),
            (LogDir::Rx, "Model: T1"),
            (LogDir::Rx, "FW: 1.0"),
            (LogDir::Rx, "Ok"),
            (LogDir::Tx, "POS"),
            (LogDir::Rx, "POS:1,2,3"),
            (LogDir::Tx, "TOOL 1"),
            (LogDir::Rx, "Ok"),
        ]
    );
    let of_tool: Vec<&LogLine> = of_robot
        .iter()
        .filter(|l| l.command == Some(tool.id))
        .collect();
    assert_eq!(of_tool.len(), 2);
    assert!(of_tool.iter().all(|l| l.origin == Some(CommandOrigin::Mcp)));
    assert_eq!(
        rig.log(Some(&belt))
            .iter()
            .filter(|l| l.dir == LogDir::Tx)
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>(),
        ["IsBelt", "RUN 50"]
    );

    // Forward paging, as a log panel that follows the stream does.
    let mut followed = Vec::new();
    let mut after = 0;
    loop {
        let page = rig.mgr.log_query(&LogQuery {
            after_seq: Some(after),
            limit: 4,
            ..LogQuery::default()
        });
        assert!(page.lines.len() <= 4);
        followed.extend(page.lines);
        after = followed.last().map_or(after, |l: &LogLine| l.seq);
        if !page.has_more {
            break;
        }
    }
    assert_eq!(followed, all);

    // Backward paging, as scrolling up does.
    let newest = rig.mgr.log_query(&LogQuery {
        limit: 3,
        ..LogQuery::default()
    });
    assert_eq!(newest.lines, all[all.len() - 3..]);
    assert!(newest.has_more);
    let older = rig.mgr.log_query(&LogQuery {
        before_seq: Some(newest.lines[0].seq),
        limit: 3,
        ..LogQuery::default()
    });
    assert_eq!(older.lines, all[all.len() - 6..all.len() - 3]);

    // Text search ignores case.
    let found = rig.mgr.log_query(&LogQuery {
        contains: Some("tool".into()),
        ..LogQuery::default()
    });
    assert_eq!(found.lines.len(), 1);
    assert_eq!(found.lines[0].text, "TOOL 1");
    assert!(!found.has_more);

    // Clearing one device keeps the others, and the numbering goes on.
    rig.mgr.log_clear(Some(&robot));
    assert!(rig.log(Some(&robot)).is_empty());
    assert!(!rig.log(Some(&belt)).is_empty());
    rig.mgr
        .execute(request(&robot, "POS", CommandOrigin::Manual))
        .await
        .unwrap();
    let fresh = rig.log(Some(&robot));
    assert_eq!(fresh.len(), 2);
    assert!(fresh[0].seq > all.last().unwrap().seq);
    rig.mgr.log_clear(None);
    assert!(rig.log(None).is_empty());
}

#[tokio::test(start_paused = true)]
async fn shutdown_stops_everything_and_closes_every_link() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    let belt = rig.connected(BELT, "b").await;
    let spare = rig.add(ROBOT, "c");
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    let queued = rig
        .mgr
        .submit(request(&robot, "POS", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;

    let started = Instant::now();
    rig.mgr.shutdown().await;
    assert!(started.elapsed().as_millis() <= 500);

    for command in [moving, queued] {
        assert_eq!(rig.record(command).state, CommandState::Cancelled);
    }
    // The machines were told to stop before the links were closed.
    assert_eq!(rig.links.device("a").received().last().unwrap(), "STOP");
    assert_eq!(rig.links.device("b").received().last().unwrap(), "STOP");
    assert!(rig.links.device("a").is_closed());
    assert!(rig.links.device("b").is_closed());
    for id in [&robot, &belt, &spare] {
        assert_eq!(rig.info(id).connection, ConnectionState::Disconnected);
    }
    assert_eq!(
        code(
            rig.mgr
                .submit(request(&robot, "POS", CommandOrigin::Manual))
        ),
        ErrorCode::NotConnected
    );
    // Closing the app is not a fault, and doing it twice is fine.
    assert_eq!(rig.mode(), CellMode::Ready);
    rig.mgr.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn shutdown_is_bounded_when_a_link_will_not_close() {
    let rig = Rig::new();
    let robot = rig.connected(ROBOT, "a").await;
    let _belt = rig.connected(BELT, "b").await;
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    let moving = rig
        .mgr
        .submit(request(&robot, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;
    // A hold-to-jog on the other robot would be in the way as well.
    let other = rig.connected(ROBOT, "c").await;
    rig.links.script("c", |s| s.move_ms = 50);
    let lease = rig
        .mgr
        .jog_start(
            JogHoldRequest {
                device: other.clone(),
                axis: Axis::Y,
                direction: 1,
                feed: None,
                joint: None,
                tool_frame: false,
            },
            CommandOrigin::Manual,
        )
        .await
        .unwrap();
    sleep_ms(20).await;

    // The driver hangs in `close` (a USB adapter that was pulled, a dead socket).
    rig.links.stuck_close.store(true, Ordering::SeqCst);
    let started = Instant::now();
    rig.mgr.shutdown().await;
    let elapsed = started.elapsed().as_millis();
    assert!(elapsed <= 2_000, "shutdown took {elapsed} ms");

    assert_eq!(rig.record(moving).state, CommandState::Cancelled);
    for port in ["a", "b", "c"] {
        assert_eq!(rig.links.device(port).count("STOP"), 1, "port {port}");
    }
    let jogs = rig.links.device("c").count("JOG");
    assert_eq!(code(rig.mgr.jog_pulse(lease.id)), ErrorCode::NotFound);
    sleep_ms(2_000).await;
    assert_eq!(rig.links.device("c").count("JOG"), jogs);
    for device in rig.mgr.devices() {
        assert_eq!(device.connection, ConnectionState::Disconnected);
        assert_eq!((device.queue.pending, device.queue.in_flight), (0, None));
    }
}
