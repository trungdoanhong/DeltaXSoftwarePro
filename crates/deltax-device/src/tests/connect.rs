//! Connect, disconnect and probe.

use super::rig::*;
use deltax_contract::*;
use tokio::time::Instant;

fn connections(events: &[CoreEvent], id: &str) -> Vec<ConnectionState> {
    let mut states: Vec<ConnectionState> = events
        .iter()
        .filter_map(|event| match event {
            CoreEvent::Device { device } if device.config.id == id => Some(device.connection),
            _ => None,
        })
        .collect();
    states.dedup();
    states
}

#[tokio::test(start_paused = true)]
async fn connect_runs_handshake_identity_and_connect_lines() {
    let mut rig = Rig::new();
    let id = rig.add(ROBOT, "a");
    rig.drain();

    let info = rig.mgr.connect(&id).await.unwrap();

    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(info.last_error, None);
    assert!(!info.queue.quarantined);
    let identity = info.identity.expect("identity");
    assert_eq!(identity.handshake, "World");
    assert_eq!(identity.model.as_deref(), Some("T1"));
    assert_eq!(identity.firmware.as_deref(), Some("1.0"));
    // Only the data lines of an identity query are folded, not its `Ok`.
    assert_eq!(
        identity.extra.get("INFO.lines").map(String::as_str),
        Some("2")
    );
    // The connect line `POS` was read into the state.
    let robot = info.state.robot.expect("robot state");
    assert_eq!(
        robot.position.map(|p| (p.x, p.y, p.z)),
        Some((1.0, 2.0, 3.0))
    );
    assert_eq!(rig.links.device("a").received(), ["Hello", "INFO", "POS"]);

    let events = rig.drain();
    assert_eq!(
        connections(&events, &id),
        [
            ConnectionState::Connecting,
            ConnectionState::Identifying,
            ConnectionState::Connected
        ]
    );
    // The app's own lines are commands of origin `system`, visible in the log.
    let system: Vec<&CommandRecord> = events
        .iter()
        .filter_map(|event| match event {
            CoreEvent::Command { command } if command.state == CommandState::Done => Some(command),
            _ => None,
        })
        .collect();
    assert_eq!(
        system.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
        ["INFO", "POS"]
    );
    assert!(system.iter().all(|c| c.origin == CommandOrigin::System));
    let log = rig.log(Some(&id));
    let tx: Vec<&str> = log
        .iter()
        .filter(|l| l.dir == LogDir::Tx)
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(tx, ["Hello", "INFO", "POS"]);
    assert!(log
        .iter()
        .filter(|l| l.dir == LogDir::Tx)
        .all(|l| l.origin == Some(CommandOrigin::System)));
    assert!(log.iter().any(|l| l.dir == LogDir::Rx && l.text == "World"));
    assert!(log
        .iter()
        .any(|l| l.dir == LogDir::Info && l.text.starts_with("connected: fake a")));
    assert_eq!(rig.mode(), CellMode::Ready);

    assert_eq!(
        code(rig.mgr.connect(&id).await),
        ErrorCode::AlreadyConnected
    );
    assert_eq!(code(rig.mgr.connect("robot9").await), ErrorCode::NotFound);
}

#[tokio::test(start_paused = true)]
async fn cautious_motion_is_applied_by_the_profile_on_connect() {
    let rig = Rig::new();
    rig.mgr.set_safety(SafetySettings {
        cautious_motion: true,
        ..test_safety()
    });
    let id = rig.connected(ROBOT, "a").await;
    assert_eq!(
        rig.links.device("a").received(),
        ["Hello", "INFO", "POS", "SPEED 10"]
    );
    let feed = rig.info(&id).state.robot.unwrap().motion.feed;
    assert_eq!(feed, Some(10.0));
}

#[tokio::test(start_paused = true)]
async fn handshake_is_retried_while_a_board_boots() {
    let rig = Rig::new();
    rig.links.script("a", |s| {
        s.banner = vec!["Booting...".into(), "EVT:ready".into()];
        s.skip_hello = 2;
    });
    let id = rig.add(ROBOT, "a");
    let started = Instant::now();
    let info = rig.mgr.connect(&id).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(rig.links.device("a").count("Hello"), 3);
    // About one attempt per second.
    let elapsed = started.elapsed().as_millis();
    assert!((2_000..3_000).contains(&elapsed), "took {elapsed} ms");
    // The banner is in the log, owned by nobody.
    let log = rig.log(Some(&id));
    assert!(log
        .iter()
        .any(|l| l.text == "Booting..." && l.dir == LogDir::Rx && l.command.is_none()));
}

#[tokio::test(start_paused = true)]
async fn serial_board_ready_only_for_the_fourth_handshake_gets_one_setup() {
    let rig = Rig::new();
    rig.links.script("a", |s| s.skip_hello = 3);
    let id = rig.add(ROBOT, "a");
    let started = Instant::now();
    let info = rig.mgr.connect(&id).await.unwrap();
    let elapsed = started.elapsed().as_millis();
    assert!((3_000..4_000).contains(&elapsed), "took {elapsed} ms");
    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(rig.links.sessions("a"), 1);
    assert_eq!(
        rig.links.device("a").received(),
        ["Hello", "Hello", "Hello", "Hello", "INFO", "POS"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_profile_without_handshake_skips_it() {
    let rig = Rig::new();
    let id = rig.add(RAW, "a");
    let info = rig.mgr.connect(&id).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(info.identity.unwrap().handshake, "");
    assert!(rig.links.device("a").received().is_empty());
    assert_eq!(info.config.id, "device0");
}

#[tokio::test(start_paused = true)]
async fn a_changed_serial_profile_is_refused_before_setup_and_can_be_reconnected() {
    let rig = Rig::new();
    rig.mgr.set_safety(SafetySettings {
        cautious_motion: true,
        ..test_safety()
    });
    let scan = rig.mgr.probe(&serial("a")).await.unwrap();
    assert_eq!(scan.profile.as_deref(), Some(ROBOT));
    let id = rig.add(ROBOT, "a");

    // Same handshake, different controller by the time the user presses Connect.
    rig.links.script("a", |s| s.info = vec!["Model: T2".into()]);
    let error = rig.mgr.connect(&id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotRecognized);
    assert!(error.message.contains("second-robot") && error.message.contains(ROBOT));
    assert_failed(&rig, &id, "a", ErrorCode::NotRecognized);
    assert_eq!(rig.links.device("a").received(), ["Hello", "INFO"]);
    assert_eq!(rig.info(&id).config.profile, ROBOT);

    rig.links.script("a", |s| s.info = vec!["Model: T1".into()]);
    let info = rig.mgr.connect(&id).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(info.last_error, None);
    assert_eq!(
        rig.links.device("a").received(),
        ["Hello", "INFO", "POS", "SPEED 10"]
    );
}

#[tokio::test(start_paused = true)]
async fn non_serial_profile_mismatches_remain_informational() {
    for link in [
        LinkConfig::Tcp {
            host: "a".into(),
            port: 1234,
        },
        LinkConfig::Simulated { model: "a".into() },
    ] {
        let rig = Rig::new();
        rig.links.script("a", |s| s.info = vec!["Model: T2".into()]);
        let id = rig
            .mgr
            .add(NewDevice {
                name: None,
                kind: DeviceKind::Robot,
                profile: ROBOT.into(),
                link,
            })
            .unwrap()
            .config
            .id;
        let info = rig.mgr.connect(&id).await.unwrap();
        assert_eq!(info.connection, ConnectionState::Connected);
        assert!(rig
            .log(Some(&id))
            .iter()
            .any(|line| line.dir == LogDir::Info && line.text.contains("second-robot")));
    }
}

#[tokio::test(start_paused = true)]
async fn a_silent_identity_query_does_not_refuse_the_device() {
    let rig = Rig::new();
    rig.links.script("a", |s| {
        s.hold.insert("INFO".into());
    });
    let id = rig.add(ROBOT, "a");
    let info = rig.mgr.connect(&id).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    let identity = info.identity.unwrap();
    assert_eq!(identity.handshake, "World");
    assert_eq!(identity.model, None);
    assert!(!info.queue.quarantined);
    assert_eq!(rig.mode(), CellMode::Ready);
}

/// After a failed connect: Disconnected, the reason kept, the link closed, nothing faulted.
fn assert_failed(rig: &Rig, id: &str, port: &str, expected: ErrorCode) {
    let info = rig.info(id);
    assert_eq!(info.connection, ConnectionState::Disconnected);
    assert_eq!(info.last_error.map(|e| e.code), Some(expected));
    assert!(!info.queue.quarantined);
    assert_eq!(info.queue.in_flight, None);
    if rig.links.has_device(port) {
        assert!(
            rig.links.device(port).is_closed(),
            "the link must be closed"
        );
    }
    let cell = rig.mgr.cell_state();
    assert_eq!(cell.mode, CellMode::Ready);
    assert!(cell.quarantined.is_empty());
}

#[tokio::test(start_paused = true)]
async fn connect_fails_when_nothing_answers_the_handshake() {
    let rig = Rig::new();
    rig.links.script("a", |s| s.hello = None);
    let id = rig.add(ROBOT, "a");
    let started = Instant::now();
    assert_eq!(code(rig.mgr.connect(&id).await), ErrorCode::NotRecognized);
    let elapsed = started.elapsed().as_millis();
    assert!((4_000..4_010).contains(&elapsed), "took {elapsed} ms");
    // Only the handshake was ever sent.
    assert_eq!(
        rig.links.device("a").received(),
        ["Hello", "Hello", "Hello", "Hello"]
    );
    assert_eq!(rig.links.sessions("a"), 1);
    assert_failed(&rig, &id, "a", ErrorCode::NotRecognized);
}

#[tokio::test(start_paused = true)]
async fn serial_reply_after_the_deadline_cannot_start_setup() {
    let rig = Rig::new();
    rig.links.script("a", |s| {
        s.skip_hello = 3;
        s.hello_delay_ms = 1_000;
    });
    let id = rig.add(ROBOT, "a");
    assert_eq!(code(rig.mgr.connect(&id).await), ErrorCode::NotRecognized);
    sleep_ms(100).await;
    assert_failed(&rig, &id, "a", ErrorCode::NotRecognized);
    assert_eq!(
        rig.links.device("a").received(),
        ["Hello", "Hello", "Hello", "Hello"]
    );
}

#[tokio::test(start_paused = true)]
async fn tcp_and_simulated_connections_keep_the_original_handshake_budget() {
    for link in [
        LinkConfig::Tcp {
            host: "a".into(),
            port: 1234,
        },
        LinkConfig::Simulated { model: "a".into() },
    ] {
        let rig = Rig::new();
        rig.links.script("a", |s| s.skip_hello = 3);
        let id = rig
            .mgr
            .add(NewDevice {
                name: None,
                kind: DeviceKind::Robot,
                profile: ROBOT.into(),
                link,
            })
            .unwrap()
            .config
            .id;
        let started = Instant::now();
        assert_eq!(code(rig.mgr.connect(&id).await), ErrorCode::NotRecognized);
        let elapsed = started.elapsed().as_millis();
        assert!((3_000..3_010).contains(&elapsed), "took {elapsed} ms");
        assert_eq!(
            rig.links.device("a").received(),
            ["Hello", "Hello", "Hello"]
        );
        assert_failed(&rig, &id, "a", ErrorCode::NotRecognized);
    }
}

#[tokio::test(start_paused = true)]
async fn connect_fails_on_a_wrong_handshake_reply() {
    let rig = Rig::new();
    rig.links
        .script("a", |s| s.hello = Some("YesSomethingElse".into()));
    let id = rig.add(ROBOT, "a");
    let error = rig.mgr.connect(&id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotRecognized);
    assert!(
        error.message.contains("YesSomethingElse"),
        "{}",
        error.message
    );
    assert_eq!(
        rig.links.device("a").received(),
        ["Hello", "Hello", "Hello", "Hello"]
    );
    assert_failed(&rig, &id, "a", ErrorCode::NotRecognized);
}

#[tokio::test(start_paused = true)]
async fn connect_reports_why_the_link_did_not_open() {
    let rig = Rig::new();
    let id = rig.add(ROBOT, "a");
    *rig.links.open_error.lock() = Some(Error::new(ErrorCode::PortBusy, "COM5 is in use"));
    assert_eq!(code(rig.mgr.connect(&id).await), ErrorCode::PortBusy);
    assert_failed(&rig, &id, "a", ErrorCode::PortBusy);
    // The next attempt starts clean.
    *rig.links.open_error.lock() = None;
    let info = rig.mgr.connect(&id).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(info.last_error, None);
}

#[tokio::test(start_paused = true)]
async fn connect_fails_when_the_link_drops_during_the_handshake() {
    let rig = Rig::new();
    rig.links.script("a", |s| s.hello = None);
    let id = rig.add(ROBOT, "a");
    let connecting = tokio::spawn({
        let mgr = rig.mgr.clone();
        let id = id.clone();
        async move { mgr.connect(&id).await }
    });
    until("the handshake", || {
        rig.links.has_device("a") && rig.links.device("a").count("Hello") == 1
    })
    .await;
    assert_eq!(rig.info(&id).connection, ConnectionState::Identifying);
    rig.links.device("a").unplug().await;
    assert_eq!(code(connecting.await.unwrap()), ErrorCode::Disconnected);
    assert_failed(&rig, &id, "a", ErrorCode::Disconnected);
}

#[tokio::test(start_paused = true)]
async fn connect_fails_when_a_connect_line_times_out_or_is_rejected() {
    let rig = Rig::new();
    rig.links.script("a", |s| {
        s.hold.insert("POS".into());
    });
    let id = rig.add(ROBOT, "a");
    assert_eq!(code(rig.mgr.connect(&id).await), ErrorCode::Timeout);
    // A timeout while connecting only fails the connect: no quarantine, no cell fault.
    assert_failed(&rig, &id, "a", ErrorCode::Timeout);

    rig.links.script("a", |s| {
        s.hold.clear();
        s.reject.insert("POS".into());
    });
    assert_eq!(code(rig.mgr.connect(&id).await), ErrorCode::DeviceRejected);
    assert_failed(&rig, &id, "a", ErrorCode::DeviceRejected);

    rig.links.script("a", |s| s.reject.clear());
    assert_eq!(
        rig.mgr.connect(&id).await.unwrap().connection,
        ConnectionState::Connected
    );
    assert_eq!(rig.links.sessions("a"), 3);
}

#[tokio::test(start_paused = true)]
async fn connect_fails_for_an_unknown_profile() {
    let rig = Rig::new();
    assert_eq!(
        code(rig.mgr.add(NewDevice {
            name: None,
            kind: DeviceKind::Robot,
            profile: "delta-x-99".into(),
            link: serial("a"),
        })),
        ErrorCode::NotFound
    );
    // A project file may still name a profile this build does not have.
    rig.mgr
        .replace_all(vec![DeviceConfig {
            id: "robot0".into(),
            name: "Old robot".into(),
            kind: DeviceKind::Robot,
            profile: "delta-x-99".into(),
            link: serial("a"),
            auto_connect: false,
            options: DeviceOptions::default(),
            usb: None,
        }])
        .await;
    assert_eq!(code(rig.mgr.connect("robot0").await), ErrorCode::NotFound);
    let info = rig.info("robot0");
    assert_eq!(info.connection, ConnectionState::Disconnected);
    assert_eq!(info.last_error.map(|e| e.code), Some(ErrorCode::NotFound));
    assert!(!rig.links.has_device("a"));
}

#[tokio::test(start_paused = true)]
async fn disconnect_calls_off_a_connect_in_progress() {
    let rig = Rig::new();
    rig.links.script("a", |s| s.hello = None);
    let id = rig.add(ROBOT, "a");
    let connecting = tokio::spawn({
        let mgr = rig.mgr.clone();
        let id = id.clone();
        async move { mgr.connect(&id).await }
    });
    until("the handshake", || rig.links.has_device("a")).await;
    // A second connect while the first is running is refused.
    assert_eq!(code(rig.mgr.connect(&id).await), ErrorCode::Busy);

    let info = rig.mgr.disconnect(&id).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Disconnected);
    assert_eq!(info.last_error, None);
    assert_eq!(code(connecting.await.unwrap()), ErrorCode::Cancelled);
    assert!(rig.links.device("a").is_closed());
}

#[tokio::test(start_paused = true)]
async fn final_serial_attempt_allows_stop_elsewhere_and_disconnect_without_setup() {
    let rig = Rig::new();
    rig.connected(BELT, "b").await;
    rig.links.script("a", |s| s.hello = None);
    let id = rig.add(ROBOT, "a");
    let connecting = tokio::spawn({
        let mgr = rig.mgr.clone();
        let id = id.clone();
        async move { mgr.connect(&id).await }
    });
    until("fourth handshake", || {
        rig.links.has_device("a") && rig.links.device("a").count("Hello") == 4
    })
    .await;
    assert_eq!(rig.info(&id).connection, ConnectionState::Identifying);
    rig.mgr.stop_all(CommandOrigin::Manual).await;
    assert_eq!(rig.links.device("b").count("STOP"), 1);
    let info = rig.mgr.disconnect(&id).await.unwrap();
    assert_eq!(code(connecting.await.unwrap()), ErrorCode::Cancelled);
    assert_eq!(info.connection, ConnectionState::Disconnected);
    assert_eq!(info.last_error, None);
    let device = rig.links.device("a");
    assert!(device.is_closed());
    assert_eq!(device.received(), ["Hello", "Hello", "Hello", "Hello"]);

    rig.links.script("a", |s| s.hello = Some("World".into()));
    let info = rig.mgr.connect(&id).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Connected);
    assert_eq!(rig.links.device("a").received(), ["Hello", "INFO", "POS"]);
}

#[tokio::test(start_paused = true)]
async fn connect_waits_for_a_session_that_is_still_closing_its_link() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    // The driver needs a while to let go of the port.
    rig.links
        .stuck_close
        .store(true, std::sync::atomic::Ordering::SeqCst);
    rig.links.device("a").unplug().await;
    until("the loss", || {
        rig.info(&id).connection == ConnectionState::Lost
    })
    .await;

    // The device already shows `lost`, its old link is not closed yet. Reconnecting right
    // now is not refused as "busy": it waits for the old link, then opens the new one.
    let started = Instant::now();
    let info = rig.mgr.connect(&id).await.unwrap();
    let waited = started.elapsed().as_millis();
    assert!((300..=500).contains(&waited), "waited {waited} ms");
    assert_eq!(info.connection, ConnectionState::Connected);
    assert!(!info.queue.quarantined);
    assert_eq!(rig.links.sessions("a"), 2);
    rig.mgr
        .execute(request(&id, "POS", CommandOrigin::Manual))
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn disconnect_cancels_commands_and_closes_the_link() {
    let rig = Rig::new();
    let id = rig.connected(ROBOT, "a").await;
    rig.links.script("a", |s| {
        s.hold.insert("MOVE".into());
    });
    let moving = rig
        .mgr
        .submit(request(&id, "MOVE 1 0 0", CommandOrigin::Manual))
        .unwrap();
    let queued = rig
        .mgr
        .submit(request(&id, "POS", CommandOrigin::Manual))
        .unwrap();
    rig.command_is(moving, CommandState::Sent).await;

    let info = rig.mgr.disconnect(&id).await.unwrap();
    assert_eq!(info.connection, ConnectionState::Disconnected);
    assert_eq!(info.queue, QueueInfo::default());
    assert!(rig.links.device("a").is_closed());
    for command in [moving, queued] {
        let record = rig.record(command);
        assert_eq!(record.state, CommandState::Cancelled);
        assert_eq!(record.error.map(|e| e.code), Some(ErrorCode::Cancelled));
    }
    // A requested disconnect is not a fault.
    assert_eq!(rig.mode(), CellMode::Ready);
    assert_eq!(
        code(rig.mgr.submit(request(&id, "POS", CommandOrigin::Manual))),
        ErrorCode::NotConnected
    );
    // Disconnecting again is harmless.
    assert_eq!(
        rig.mgr.disconnect(&id).await.unwrap().connection,
        ConnectionState::Disconnected
    );
    assert_eq!(
        code(rig.mgr.disconnect("robot9").await),
        ErrorCode::NotFound
    );
}

// ───────────────────────────── probe ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn probe_recognises_a_device_and_sends_nothing_else() {
    let rig = Rig::new();
    let found = rig.mgr.probe(&serial("a")).await.unwrap();
    assert_eq!(found.link, serial("a"));
    assert_eq!(found.kind, DeviceKind::Robot);
    assert_eq!(found.profile.as_deref(), Some(ROBOT));
    assert_eq!(found.identity.handshake, "World");
    assert_eq!(found.identity.model.as_deref(), Some("T1"));
    let device = rig.links.device("a");
    // The handshake and the identity query: no connect lines, no settings.
    assert_eq!(device.received(), ["Hello", "INFO"]);
    assert!(device.is_closed());
    // Probing leaves no device behind, but its traffic is in the log.
    assert!(rig.mgr.configs().is_empty());
    let log = rig.log(None);
    assert!(log
        .iter()
        .any(|l| l.dir == LogDir::Tx && l.text == "Hello" && l.device.is_none()));
    assert!(log
        .iter()
        .any(|l| l.dir == LogDir::Info && l.text.starts_with("probing fake a")));
}

#[tokio::test(start_paused = true)]
async fn probe_tries_the_handshakes_in_order() {
    let rig = Rig::new();
    rig.links.script("b", |s| {
        s.hello = None;
        s.belt = true;
    });
    let found = rig.mgr.probe(&serial("b")).await.unwrap();
    assert_eq!(found.kind, DeviceKind::Conveyor);
    assert_eq!(found.profile.as_deref(), Some(BELT));
    assert_eq!(found.identity.handshake, "YesBelt");
    let device = rig.links.device("b");
    assert_eq!(device.received(), ["Hello", "IsBelt"]);
    assert!(device.is_closed());
}

#[tokio::test(start_paused = true)]
async fn probe_accepts_a_reply_that_arrives_during_a_later_handshake() {
    let rig = Rig::new();
    // `World` comes 150 ms after `Hello`; the probe has moved on to `IsBelt` by then.
    rig.links.script("a", |s| s.hello_delay_ms = 150);
    let found = rig.mgr.probe(&serial("a")).await.unwrap();
    assert_eq!(found.kind, DeviceKind::Robot);
    assert_eq!(found.identity.handshake, "World");
}

#[tokio::test(start_paused = true)]
async fn probe_reports_an_unknown_device() {
    let rig = Rig::new();
    rig.links.script("a", |s| s.hello = Some("Whatever".into()));
    let started = Instant::now();
    assert_eq!(
        code(rig.mgr.probe(&serial("a")).await),
        ErrorCode::NotRecognized
    );
    assert!(started.elapsed().as_millis() < 4_000);
    let device = rig.links.device("a");
    assert!(device.is_closed());
    assert!(device
        .received()
        .iter()
        .all(|line| line == "Hello" || line == "IsBelt"));
    assert_eq!(device.count("Hello"), 3);

    *rig.links.open_error.lock() = Some(Error::new(ErrorCode::PortBusy, "in use"));
    assert_eq!(code(rig.mgr.probe(&serial("c")).await), ErrorCode::PortBusy);
}
