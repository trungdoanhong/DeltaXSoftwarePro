//! End to end: the Delta X S profiles drive the Delta X S simulator. The simulator is written
//! from the device document, not from this crate, so a misunderstanding on either side shows
//! up here. Runs under paused time; nothing real is connected.

use deltax_contract::{
    Axis, CommandOrigin, Completion, DeviceAction, DeviceIdentity, DeviceKind, DeviceOptions,
    DeviceState, EncodeCtx, ErrorCode, HomeState, LineClass, LinkEvent, OpenLink, Outgoing,
    PositionTarget, ProfileSource, Protocol, SafetySettings,
};
use deltax_protocol::ProfileRegistry;
use deltax_sim::{SimOptions, Simulator};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, PartialEq)]
enum End {
    Ok,
    Failed(String),
    TimedOut,
}

/// The device runtime in miniature: one line in flight, completed the way the protocol says.
struct Session {
    protocol: Arc<dyn Protocol>,
    state: DeviceState,
    safety: SafetySettings,
    options: DeviceOptions,
    link: OpenLink,
}

impl Session {
    fn new(profile: &str, link: OpenLink) -> Session {
        let protocol = ProfileRegistry::builtin().get(profile).expect(profile);
        Session {
            state: protocol.initial_state(),
            protocol,
            safety: SafetySettings::default(),
            options: DeviceOptions::default(),
            link,
        }
    }

    async fn line_within(&mut self, within: Duration) -> Option<String> {
        match tokio::time::timeout(within, self.link.rx.recv()).await {
            Ok(Some(LinkEvent::Line { text, .. })) => Some(text),
            Ok(other) => panic!("link ended: {other:?}"),
            Err(_) => None,
        }
    }

    /// Write a line without waiting for it (a script streaming, or the stop path).
    async fn write(&mut self, line: &str) {
        self.protocol.on_sent(&mut self.state, line);
        self.link.tx.send_line(line).await.expect("send");
    }

    async fn run(&mut self, out: &Outgoing) -> End {
        self.write(&out.line).await;
        if out.completion == Completion::Immediate {
            self.protocol.on_complete(&mut self.state, &out.line, true);
            return End::Ok;
        }
        let limit = Duration::from_millis(out.timeout_ms);
        loop {
            let Some(text) = self.line_within(limit).await else {
                if out.completion == Completion::Optional {
                    self.protocol.on_unanswered(&mut self.state, &out.line);
                    return End::Ok;
                }
                self.protocol.on_uncertain(&mut self.state);
                return End::TimedOut;
            };
            match self
                .protocol
                .on_line(&mut self.state, Some(&out.line), &text)
            {
                LineClass::Ack | LineClass::Data { done: true } => {
                    self.protocol.on_complete(&mut self.state, &out.line, true);
                    return End::Ok;
                }
                LineClass::Error { message } => {
                    self.protocol.on_complete(&mut self.state, &out.line, false);
                    return End::Failed(message);
                }
                LineClass::Data { done: false } | LineClass::Unsolicited => {}
            }
        }
    }

    fn encode(&self, action: &DeviceAction) -> deltax_contract::Result<Vec<Outgoing>> {
        self.protocol.encode(
            action,
            &EncodeCtx {
                state: &self.state,
                safety: &self.safety,
                options: &self.options,
                origin: &CommandOrigin::Manual,
                now_s: 0.0,
                baud: None,
            },
        )
    }

    /// Run a typed action; every line must succeed. Returns the lines written.
    async fn act(&mut self, action: &DeviceAction) -> Vec<String> {
        let lines = self
            .encode(action)
            .unwrap_or_else(|e| panic!("{action:?}: {e:?}"));
        for out in &lines {
            assert_eq!(self.run(out).await, End::Ok, "{}", out.line);
        }
        lines.into_iter().map(|o| o.line).collect()
    }

    async fn raw(&mut self, line: &str) -> End {
        let out = self
            .protocol
            .prepare_raw(
                line,
                &EncodeCtx {
                    state: &self.state,
                    safety: &self.safety,
                    options: &self.options,
                    origin: &CommandOrigin::Manual,
                    now_s: 0.0,
                    baud: None,
                },
            )
            .unwrap_or_else(|e| panic!("{line}: {e:?}"));
        self.run(&out).await
    }

    fn position(&self) -> [f64; 3] {
        let p = self
            .state
            .robot
            .as_ref()
            .unwrap()
            .position
            .expect("position");
        [p.x, p.y, p.z]
    }
}

fn spawn(model: &str, homed: bool) -> Simulator {
    Simulator::spawn(
        model,
        SimOptions {
            time_scale: 1.0,
            start_homed: homed,
        },
    )
    .expect(model)
}

fn sim_position(simulator: &Simulator) -> [f64; 3] {
    let s = simulator.snapshot();
    let n = |k: &str| s["position"][k].as_f64().unwrap();
    [n("x"), n("y"), n("z")]
}

fn move_to(axes: &[(Axis, f64)]) -> DeviceAction {
    let mut target = PositionTarget::default();
    for (axis, value) in axes {
        match axis {
            Axis::X => target.x = Some(*value),
            Axis::Y => target.y = Some(*value),
            Axis::Z => target.z = Some(*value),
            _ => unreachable!(),
        }
    }
    DeviceAction::MoveTo {
        target,
        relative: false,
        motion: None,
    }
}

/// Scan a link the way the app does: handshake, identity questions, then pick a profile.
async fn identify(model: &str) -> Option<String> {
    let registry = ProfileRegistry::builtin();
    let simulator = spawn(model, false);
    let step = registry
        .probe_steps()
        .into_iter()
        .find(|s| s.send == "IsDelta")
        .expect("the Delta X handshake is probed");
    let mut session = Session::new(&step.profile, simulator.connect());
    session.link.tx.send_line(&step.send).await.unwrap();
    let reply = session
        .line_within(Duration::from_millis(step.timeout_ms))
        .await;
    assert_eq!(reply.as_deref(), Some(step.expect.as_str()), "{model}");
    let mut identity = DeviceIdentity::default();
    for out in session.protocol.identify() {
        session.link.tx.send_line(&out.line).await.unwrap();
        let mut replies = Vec::new();
        while let Some(line) = session
            .line_within(Duration::from_millis(out.timeout_ms))
            .await
        {
            replies.push(line);
        }
        session
            .protocol
            .on_identity(&mut identity, &out.line, &replies);
    }
    registry.match_profile(step.kind, &identity)
}

#[tokio::test(start_paused = true)]
async fn a_scan_tells_each_size_from_the_other_robots() {
    for id in ["delta-x-s-d400", "delta-x-s-d600", "delta-x-s-d800"] {
        assert_eq!(identify(id).await.as_deref(), Some(id));
    }
    assert_eq!(identify("delta-x-3").await.as_deref(), Some("delta-x-3"));
    assert_eq!(
        identify("delta-x-2?infor=reply").await.as_deref(),
        Some("delta-x-2")
    );
    let registry = ProfileRegistry::builtin();
    assert_eq!(
        registry.get("delta-x-s-d800").unwrap().info().kind,
        DeviceKind::Robot
    );
}

#[tokio::test(start_paused = true)]
async fn home_move_io_and_position_against_the_simulator() {
    // The id of the profile is the id of the simulator model (what the app's demo uses).
    let simulator = spawn("delta-x-s-d800", false);
    let mut s = Session::new("delta-x-s-d800", simulator.connect());
    assert!(s.protocol.on_connect(&s.safety, &s.options).is_empty());

    // Nothing moves before Home, on either side.
    assert_eq!(
        s.encode(&move_to(&[(Axis::Z, -800.0)])).unwrap_err().code,
        ErrorCode::NotHomed
    );
    s.act(&DeviceAction::Home).await;
    assert_eq!(simulator.snapshot()["homed"], true);
    let robot = s.state.robot.as_ref().unwrap();
    assert_eq!(robot.homed, HomeState::Homed);
    assert_eq!(s.position(), sim_position(&simulator));
    assert_eq!(simulator.snapshot()["motion"]["f"], 100.0);

    s.act(&move_to(&[(Axis::X, 50.0), (Axis::Z, -800.0)])).await;
    assert_eq!(sim_position(&simulator), [50.0, 0.0, -800.0]);
    assert_eq!(s.position(), [50.0, 0.0, -800.0]);
    s.act(&DeviceAction::Jog {
        axis: Axis::Y,
        distance: 10.0,
        feed: None,
    })
    .await;
    assert_eq!(sim_position(&simulator), [50.0, 10.0, -800.0]);
    assert_eq!(simulator.snapshot()["absolute"], true);

    // A typed arc does not exist; a raw one turns clockwise with G02 on V5.
    assert_eq!(s.raw("G01 X50 Y0").await, End::Ok);
    assert_eq!(s.raw("G02 X0 Y-50 I-50 J0 F200").await, End::Ok);
    let [x, y, _] = sim_position(&simulator);
    assert!(x.abs() < 1e-9 && (y + 50.0).abs() < 1e-9, "{x} {y}");
    s.act(&DeviceAction::QueryPosition).await;
    assert_eq!(s.position(), [0.0, -50.0, -800.0]);

    // Outside the working volume the app refuses before anything is written.
    assert_eq!(
        s.encode(&move_to(&[(Axis::Z, -1000.0)])).unwrap_err().code,
        ErrorCode::OutOfWorkspace
    );

    // Outputs and the vacuum on output 0.
    s.act(&DeviceAction::SetOutput {
        index: 5,
        analog: false,
        value: 1.0,
    })
    .await;
    s.act(&DeviceAction::SetEndEffector {
        on: true,
        value: None,
    })
    .await;
    let outputs = simulator.snapshot()["outputs"]["digital"].clone();
    assert_eq!(outputs[0], true);
    assert_eq!(outputs[5], true);
    s.act(&DeviceAction::SetEndEffector {
        on: false,
        value: None,
    })
    .await;
    s.act(&DeviceAction::SetOutput {
        index: 3,
        analog: true,
        value: 128.0,
    })
    .await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["outputs"]["digital"][0], false);
    assert_eq!(snapshot["outputs"]["duty"][3], 128.0 / 255.0);
    assert!(!s.state.robot.as_ref().unwrap().end_effector.on);

    // Inputs.
    simulator.set_input("I2", 1.0).unwrap();
    simulator.set_input("A0", 1000.0).unwrap();
    s.act(&DeviceAction::ReadInputs).await;
    let inputs = &s.state.robot.as_ref().unwrap().inputs;
    let value = |index: u8, analog: bool| {
        inputs
            .iter()
            .find(|p| p.index == index && p.analog == analog)
            .and_then(|p| p.value)
    };
    assert_eq!(value(2, false), Some(1.0));
    assert_eq!(value(1, false), Some(0.0));
    assert_eq!(value(0, true), Some(1000.0));
}

#[tokio::test(start_paused = true)]
async fn stop_and_recover_with_the_queue_cleared() {
    let simulator = spawn("delta-x-s-d600", true);
    let mut s = Session::new("delta-x-s-d600", simulator.connect());
    s.act(&DeviceAction::Home).await;

    // A long move, and a line a script streamed behind it.
    let down = s.encode(&move_to(&[(Axis::Z, -820.0)])).unwrap();
    assert_eq!(down.len(), 1);
    s.write(&down[0].line).await;
    s.link.tx.send_line("G01 X100").await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;

    // STOP: the stop lines go out of band while the move is in flight.
    for out in s.protocol.stop_lines() {
        s.write(&out.line).await;
    }
    let reply = s.line_within(Duration::from_secs(1)).await.unwrap();
    assert_eq!(reply, "Delta:Stop");
    let class = s
        .protocol
        .on_line(&mut s.state, Some(&down[0].line), &reply);
    assert!(matches!(class, LineClass::Error { .. }), "{class:?}");
    s.protocol.on_complete(&mut s.state, &down[0].line, false);
    assert!(s.state.robot.as_ref().unwrap().stopped);
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["state"], "Stop");
    assert_eq!(snapshot["queueLength"], 1);
    // Latched: nothing moves until Home.
    assert!(s.encode(&move_to(&[(Axis::Z, -700.0)])).is_err());

    // Home clears the queue before it resumes, so the streamed line never runs.
    let lines = s.act(&DeviceAction::Home).await;
    assert_eq!(lines[0], "Robot:QueueClear");
    assert!(!s.state.robot.as_ref().unwrap().stopped);
    assert_eq!(s.line_within(Duration::from_secs(5)).await, None);
    assert_eq!(sim_position(&simulator), [0.0, 0.0, -608.0]);
    assert_eq!(s.position(), [0.0, 0.0, -608.0]);
    assert_eq!(simulator.snapshot()["robot"]["queueCleared"], 1);
    s.act(&move_to(&[(Axis::Z, -700.0)])).await;
    assert_eq!(sim_position(&simulator), [0.0, 0.0, -700.0]);
}
