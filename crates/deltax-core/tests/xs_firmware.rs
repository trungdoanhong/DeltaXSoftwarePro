//! The desktop Home path, on in-memory Delta X S links only.
use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{Fault, SimOptions, Simulator};
use std::sync::{Arc, Mutex};

const MANUAL: CommandOrigin = CommandOrigin::Manual;

// Inject a fault exactly when the chosen line reaches the simulated controller.
struct Wire {
    tx: Arc<dyn LineSink>,
    sim: Simulator,
    fail: Option<(&'static str, Fault)>,
    sent: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl LineSink for Wire {
    async fn send_line(&self, line: &str) -> Result<()> {
        self.sent.lock().unwrap().push(line.into());
        if let Some((target, fault)) = &self.fail {
            if *target == line {
                self.sim.inject(fault.clone());
            }
        }
        self.tx.send_line(line).await
    }
    async fn close(&self) {
        self.tx.close().await;
    }
}

#[derive(Default)]
struct Links {
    fail: Option<(&'static str, Fault)>,
    sent: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl LinkOpener for Links {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        let LinkConfig::Simulated { model } = config else {
            panic!("expected a simulator");
        };
        let sim = Simulator::spawn(
            model,
            SimOptions {
                time_scale: 40.,
                start_homed: false,
            },
        )?;
        let mut link = sim.connect();
        link.tx = Arc::new(Wire {
            tx: link.tx,
            sim,
            fail: self.fail.clone(),
            sent: self.sent.clone(),
        });
        Ok(link)
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    engine: Arc<Engine>,
    links: Arc<Links>,
    id: String,
}

impl Rig {
    async fn new(model: &str, fail: Option<(&'static str, Fault)>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let links = Arc::new(Links {
            fail,
            ..Default::default()
        });
        let engine = Engine::with_links(
            dir.path().join("data"),
            dir.path().join("projects"),
            links.clone(),
        )
        .await
        .unwrap();
        let mut settings = engine.get_settings();
        settings.safety.command_timeout_ms = 500;
        settings.safety.auto_probe_ports = false;
        engine.set_settings(settings, MANUAL).unwrap();
        let id = engine
            .start_demo(Some(model.into()), MANUAL)
            .await
            .unwrap()
            .config
            .id;
        Self {
            _dir: dir,
            engine,
            links,
            id,
        }
    }
    async fn act(&self, action: DeviceAction) -> Result<ActionOutcome> {
        self.engine.device_action(&self.id, action, MANUAL).await
    }
    fn sent(&self) -> Vec<String> {
        self.links.sent.lock().unwrap().clone()
    }
    fn info(&self) -> DeviceInfo {
        self.engine.get_device(&self.id).unwrap()
    }
}

#[tokio::test]
async fn home_jog_and_query_on_both_sides_of_the_port_fix() {
    for size in ["400", "600", "800"] {
        for firmware in ["legacy", "modern", "legacy-no-ethernet"] {
            let old_queue = firmware == "legacy-no-ethernet";
            let model = format!("delta-x-s-d{size}?axes=4&firmware={firmware}");
            let rig = Rig::new(&model, None).await;
            let identity = rig.info().identity.unwrap();
            let label = match (size, firmware) {
                ("800", "legacy-no-ethernet") => "DELTA_XS_V4_D800".into(),
                ("800", "legacy") => "DELTA_XS_V6_D800".into(),
                _ => format!("DELTA_XS_V5_D{size}"),
            };
            assert_eq!(identity.model.unwrap(), label);
            assert_eq!(identity.extra["MainboardVersion"], "V2.0");
            assert_eq!(rig.info().config.profile, format!("delta-x-s-d{size}"));
            assert_eq!(
                identity.firmware.unwrap(),
                if old_queue { "V0.97" } else { "V0.99" }
            );
            assert_eq!(rig.sent(), ["IsDelta", "Infor"]);
            let home = rig.act(DeviceAction::Home).await.unwrap();
            let robot = home.device.state.robot.unwrap();
            assert_eq!(robot.homed, HomeState::Homed);
            assert!(robot.position_trusted);
            assert_eq!(robot.position.unwrap().w, Some(0.0));
            let mut expected = vec!["IsDelta", "Infor", "Robot:QueueClear"];
            if old_queue {
                expected.push("Queue:Clear");
            }
            expected.extend([
                "Emergency:Resume",
                "G28",
                "G90",
                "M210 F100 A1000 J10000 S0 E0",
                "Position",
            ]);
            assert_eq!(rig.sent(), expected);
            rig.act(DeviceAction::Jog {
                axis: Axis::Z,
                distance: -30.,
                feed: None,
            })
            .await
            .unwrap();
            rig.act(DeviceAction::Jog {
                axis: Axis::W,
                distance: 5.,
                feed: None,
            })
            .await
            .unwrap();
            let read = rig.act(DeviceAction::QueryPosition).await.unwrap();
            let pos = read.device.state.robot.unwrap().position.unwrap();
            assert_eq!(pos.w, Some(5.0));
            assert_eq!(pos.z, robot.position.unwrap().z - 30.);
            rig.engine.stop_device(&rig.id, MANUAL).await.unwrap();
            rig.act(DeviceAction::Home).await.unwrap();
            assert!(!rig.sent().iter().any(|line| line == "G93"));
        }
    }
}

#[tokio::test]
async fn no_resume_on_ambiguous_or_failed_queue_clear() {
    for (line, fault) in [
        ("Robot:QueueClear", Fault::DropAcks { count: 1 }),
        (
            "Robot:QueueClear",
            Fault::RejectNext {
                line: "Unknown:LostGcode!".into(),
            },
        ),
        ("Queue:Clear", Fault::DropAcks { count: 1 }),
        (
            "Queue:Clear",
            Fault::RejectNext {
                line: "Unknown:Gcode!".into(),
            },
        ),
    ] {
        let rig = Rig::new(
            "delta-x-s-d800?firmware=legacy-no-ethernet",
            Some((line, fault)),
        )
        .await;
        let err = rig.act(DeviceAction::Home).await.unwrap_err();
        if matches!(rig.links.fail, Some((_, Fault::DropAcks { .. }))) {
            assert_eq!(err.code, ErrorCode::Timeout);
            assert!(rig.info().queue.quarantined);
        } else {
            assert_eq!(err.code, ErrorCode::DeviceRejected);
        }
        let mut expected = vec!["IsDelta", "Infor", "Robot:QueueClear"];
        if line == "Queue:Clear" {
            expected.push(line);
        }
        let sent = rig.sent();
        assert_eq!(
            sent.iter()
                .filter(|s| *s != "Emergency:Stop")
                .collect::<Vec<_>>(),
            expected
        );
        assert!(!rig.info().state.robot.unwrap().position_trusted);
    }
}

#[tokio::test]
async fn stop_cancels_home_while_the_alternative_is_waiting() {
    let rig = Rig::new(
        "delta-x-s-d800?firmware=legacy-no-ethernet",
        Some(("Queue:Clear", Fault::DropAcks { count: 1 })),
    )
    .await;
    let stop = async {
        loop {
            if rig.sent().iter().any(|line| line == "Queue:Clear") {
                rig.engine.stop_device(&rig.id, MANUAL).await.unwrap();
                break;
            }
            tokio::task::yield_now().await;
        }
    };
    let (home, stopped) = tokio::join!(
        rig.act(DeviceAction::Home),
        tokio::time::timeout(std::time::Duration::from_secs(2), stop)
    );
    stopped.unwrap();
    assert_eq!(home.unwrap_err().code, ErrorCode::Cancelled);
    assert_eq!(
        rig.sent(),
        [
            "IsDelta",
            "Infor",
            "Robot:QueueClear",
            "Queue:Clear",
            "Emergency:Stop"
        ]
    );
    assert!(rig.info().state.robot.unwrap().stopped);
}

#[tokio::test]
async fn raw_home_reads_the_position_before_the_next_line() {
    let rig = Rig::new(
        "delta-x-s-d800?axes=4&firmware=legacy&position=lettered",
        None,
    )
    .await;
    for line in ["G28", "G90"] {
        rig.engine
            .send_command_wait(&rig.id, line, MANUAL, None)
            .await
            .unwrap();
    }
    assert_eq!(rig.sent(), ["IsDelta", "Infor", "G28", "Position", "G90"]);
    assert!(rig.info().state.robot.unwrap().position_trusted);
}

#[tokio::test]
async fn raw_rejection_is_not_an_invitation_to_send_another_command() {
    let rig = Rig::new("delta-x-s-d800?firmware=legacy-no-ethernet", None).await;
    let err = rig
        .engine
        .send_command_wait(&rig.id, "Robot:QueueClear", MANUAL, None)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::DeviceRejected);
    assert_eq!(rig.sent(), ["IsDelta", "Infor", "Robot:QueueClear"]);
}

#[tokio::test]
async fn a_failed_home_and_a_lost_readback_have_different_outcomes() {
    let rig = Rig::new(
        "delta-x-s-d600",
        Some((
            "G28",
            Fault::RejectNext {
                line: "Error:Home".into(),
            },
        )),
    )
    .await;
    assert_eq!(
        rig.act(DeviceAction::Home).await.unwrap_err().code,
        ErrorCode::DeviceRejected
    );
    assert!(!rig.sent().iter().any(|s| s == "Position"));
    let rig = Rig::new(
        "delta-x-s-d600",
        Some(("Position", Fault::DropAcks { count: 1 })),
    )
    .await;
    let err = rig.act(DeviceAction::Home).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::HomeReadbackFailed);
    assert!(err.message.contains("Position"));
    assert!(rig.info().queue.quarantined);
    assert!(!rig.info().state.robot.unwrap().position_trusted);
    assert_eq!(rig.sent().iter().filter(|s| *s == "G28").count(), 1);
}
