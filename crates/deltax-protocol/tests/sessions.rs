//! Whole sessions per family, driven only through the `Protocol` and `ProfileSource` traits
//! the way the device runtime drives them: probe → identify → connect → home → move →
//! query → error → stop. The other side is a small stand-in for the firmware that answers
//! with the texts of `docs/reference/devices/*.md`.

mod common;

use common::{jog, motion, move_to, move_with, registry, End, Rig};
use deltax_contract::{
    Axis, Completion, ConveyorMode, DeviceAction, DeviceIdentity, DeviceKind, EndEffectorKind,
    ErrorCode, HomeState, LineClass, MotionParams, Outgoing, Position, ProfileSource,
};
use Axis::{U, X, Y, Z};

type Firmware = Box<dyn FnMut(&str) -> Vec<String>>;

fn say(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

/// The number after `letter` in a command line (`X10.5`).
fn word(line: &str, letter: char) -> Option<f64> {
    line.split_whitespace()
        .skip(1)
        .find_map(|token| token.strip_prefix(letter))
        .and_then(|value| value.parse().ok())
}

/// The first bare number of a command line (`M312 123`).
fn number(line: &str) -> Option<f64> {
    line.split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
}

/// What the runtime does when a port opens: ask each handshake question until one is
/// answered, run the identity queries of that profile, and look for the matching profile.
fn recognise(
    device: &mut Firmware,
    log: &mut Vec<String>,
) -> (DeviceKind, DeviceIdentity, Option<String>) {
    let registry = registry();
    let mut found = None;
    for step in registry.probe_steps() {
        log.push(format!("> {}", step.send));
        let replies = device(&step.send);
        log.extend(replies.iter().map(|reply| format!("< {reply}")));
        if let Some(reply) = replies.iter().find(|reply| reply.trim() == step.expect) {
            found = Some((step, reply.clone()));
            break;
        }
    }
    let (step, handshake) = found.expect("the device answers one of the handshakes");
    let mut identity = DeviceIdentity {
        handshake,
        ..DeviceIdentity::default()
    };
    let mut rig = Rig::new(&step.profile);
    for query in rig.protocol.identify() {
        log.push(format!("> {}", query.line));
        let replies = device(&query.line);
        log.extend(replies.iter().map(|reply| format!("< {reply}")));
        let texts: Vec<&str> = replies.iter().map(String::as_str).collect();
        // A query that stays unanswered times out; that is not an error of the session.
        rig.exchange(&query, &texts);
        rig.protocol
            .on_identity(&mut identity, &query.line, &replies);
    }
    let profile = registry.match_profile(step.kind, &identity);
    (step.kind, identity, profile)
}

struct Session {
    rig: Rig,
    device: Firmware,
    /// The conversation as a console would show it: `> sent`, `< received`.
    log: Vec<String>,
}

impl Session {
    fn open(profile: &str, device: Firmware) -> Self {
        let mut session = Self {
            rig: Rig::new(profile),
            device,
            log: Vec::new(),
        };
        let connect = session
            .rig
            .protocol
            .on_connect(&session.rig.safety, &session.rig.options);
        for out in connect {
            assert_eq!(session.exchange(&out), End::Ok, "{}", out.line);
        }
        session
    }

    fn exchange(&mut self, out: &Outgoing) -> End {
        self.log.push(format!("> {}", out.line));
        let replies = (self.device)(&out.line);
        self.log
            .extend(replies.iter().map(|reply| format!("< {reply}")));
        let texts: Vec<&str> = replies.iter().map(String::as_str).collect();
        self.rig.exchange(out, &texts).1
    }

    /// Run a typed action the way the broker does: line by line, stopping at the first
    /// line that does not complete.
    fn act(&mut self, action: &DeviceAction) -> End {
        let lines = match self.rig.encode(action) {
            Ok(lines) => lines,
            Err(error) => panic!("{action:?} was refused: {error:?}"),
        };
        for out in &lines {
            let end = self.exchange(out);
            if end != End::Ok {
                return end;
            }
        }
        End::Ok
    }

    fn raw(&mut self, line: &str) -> End {
        let out = match self.rig.raw(line) {
            Ok(out) => out,
            Err(error) => panic!("{line:?} was refused: {error:?}"),
        };
        self.exchange(&out)
    }

    /// A line the device sends on its own.
    fn hear(&mut self, line: &str) -> LineClass {
        self.log.push(format!("< {line}"));
        self.rig.hear(line)
    }

    /// The conversation since the last call.
    fn said(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
}

fn at(x: f64, y: f64, z: f64) -> Position {
    Position {
        x,
        y,
        z,
        ..Position::default()
    }
}

// ───────────────────────────── Delta X 3 ─────────────────────────────

/// A G or M code (`G01`, `M3`), as opposed to a text command.
fn is_code(head: &str) -> bool {
    let mut chars = head.chars();
    matches!(chars.next(), Some('G' | 'M')) && chars.next().is_some_and(|c| c.is_ascii_digit())
}

/// A Delta X 3 as the documents describe it. Where they are silent (what a refused move
/// says) the stand-in uses the profile's assumptions. In its software stop it answers the
/// text commands and keeps every G and M code waiting without a word.
fn delta_x3_firmware() -> Firmware {
    let mut homed = false;
    let mut stopped = false;
    let mut relative = false;
    let mut lowest_z = f64::NEG_INFINITY;
    let mut position = [0.0_f64; 3];
    Box::new(move |line: &str| {
        let head = line.split_whitespace().next().unwrap_or("");
        match head {
            "IsDelta" => say(&["YesDelta"]),
            "Infor" => say(&[
                "@Delta X Robotics",
                "Main_board_version: V1.02",
                "Firmware_version: 1.08",
                "Model: DELTA_X_3",
            ]),
            "Emergency:Stop" => {
                stopped = true;
                say(&["Delta:Stop"])
            }
            "Emergency:Resume" => {
                stopped = false;
                say(&["Ok"])
            }
            "DeltaState" => say(&[if stopped { "Stop" } else { "Free" }]),
            "Disconnect" => Vec::new(),
            code if stopped && is_code(code) => Vec::new(),
            "G28" => {
                homed = true;
                position = [0.0, 0.0, -304.09];
                say(&["Ok"])
            }
            "G90" => {
                relative = false;
                say(&["Ok"])
            }
            "G91" => {
                relative = true;
                say(&["Ok"])
            }
            "Position" | "G93" if !homed => say(&["Error:XYZ position is unknown; home with G28"]),
            "Position" | "G93" => vec![format!(
                "{:.2},{:.2},{:.2}",
                position[0], position[1], position[2]
            )],
            // A move slow enough to still be under way when the test stops it.
            "G01" if word(line, 'F') == Some(1.0) => Vec::new(),
            "G01" => {
                let mut target = position;
                for (slot, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                    if let Some(value) = word(line, letter) {
                        target[slot] = if relative {
                            position[slot] + value
                        } else {
                            value
                        };
                    }
                }
                if target[2] < lowest_z {
                    // The wording of this refusal is not documented.
                    return say(&["Error:Z is below the M207 limit"]);
                }
                position = target;
                say(&["Ok"])
            }
            "M207" => {
                lowest_z = word(line, 'Z').unwrap_or(lowest_z);
                say(&["Ok"])
            }
            "M220" => say(&["F:1500 A:15000 J:550000 S:50 E:50"]),
            "M07" => line
                .split_whitespace()
                .skip(1)
                .map(|pin| match pin.strip_prefix('I') {
                    Some(index) => {
                        let on = index.parse::<u8>().unwrap_or(0) % 2 == 0;
                        format!("{pin} V{}", u8::from(on))
                    }
                    None => format!("{pin} V512"),
                })
                .collect(),
            _ => say(&["Ok"]),
        }
    })
}

#[test]
fn delta_x3_session() {
    let mut device = delta_x3_firmware();
    let mut log = Vec::new();

    // ── Probe and identify ──
    let (kind, identity, profile) = recognise(&mut device, &mut log);
    assert_eq!(kind, DeviceKind::Robot);
    assert_eq!(identity.handshake, "YesDelta");
    assert_eq!(identity.model.as_deref(), Some("DELTA_X_3"));
    assert_eq!(identity.firmware.as_deref(), Some("1.08"));
    assert_eq!(identity.extra["Vendor"], "Delta X Robotics");
    assert_eq!(identity.extra["MainboardVersion"], "V1.02");
    assert_eq!(profile.as_deref(), Some("delta-x-3"));
    assert_eq!(
        log,
        [
            "> IsDelta",
            "< YesDelta",
            "> Infor",
            "< @Delta X Robotics",
            "< Main_board_version: V1.02",
            "< Firmware_version: 1.08",
            "< Model: DELTA_X_3",
        ]
    );

    // ── Connect: one question, nothing a stopped robot would keep waiting or run later ──
    let mut s = Session::open("delta-x-3", device);
    assert_eq!(s.said(), ["> DeltaState", "< Free"]);
    let robot = s.rig.robot();
    assert_eq!(robot.homed, HomeState::Unknown);
    assert!(!robot.stopped && !robot.position_trusted && !robot.moving);
    // The motion values are set by Home; until then the app does not know them.
    assert_eq!(robot.motion, MotionParams::default());

    // ── Before homing: no motion leaves the app; the robot refuses the position query ──
    let first_move = move_with(
        &[(X, 0.0), (Y, 0.0), (Z, -360.0)],
        motion(
            Some(100.0),
            Some(1000.0),
            Some(10000.0),
            Some(0.0),
            Some(0.0),
        ),
    );
    assert_eq!(s.rig.refusal(&first_move), ErrorCode::NotHomed);
    assert_eq!(s.rig.refusal(&jog(X, 1.0)), ErrorCode::NotHomed);
    assert!(s.said().is_empty(), "a refused action writes nothing");
    assert_eq!(
        s.act(&DeviceAction::QueryPosition),
        End::Failed("Error:XYZ position is unknown; home with G28".into())
    );
    assert_eq!(s.rig.robot().position, None);
    s.said();

    // ── Home: absolute coordinates and the cautious motion of the first-move test ──
    assert_eq!(s.act(&DeviceAction::Home), End::Ok);
    assert_eq!(
        s.said(),
        [
            "> Emergency:Resume",
            "< Ok",
            "> G28",
            "< Ok",
            "> G90",
            "< Ok",
            "> M210 F100 A1000 J10000 S0 E0",
            "< Ok",
            "> Position",
            "< 0.00,0.00,-304.09",
        ]
    );
    let robot = s.rig.robot();
    assert_eq!(robot.homed, HomeState::Homed);
    assert_eq!(robot.position, Some(at(0.0, 0.0, -304.09)));
    assert!(robot.absolute && robot.position_trusted && !robot.moving);
    assert_eq!(
        robot.motion,
        MotionParams {
            feed: Some(100.0),
            accel: Some(1000.0),
            jerk: Some(10000.0),
            start_speed: Some(0.0),
            end_speed: Some(0.0),
        }
    );

    // ── Move: the minimal session of the maker's guide ──
    assert_eq!(s.act(&first_move), End::Ok);
    assert_eq!(s.act(&move_to(&[(X, 10.0)])), End::Ok);
    assert_eq!(s.act(&move_to(&[(X, 0.0)])), End::Ok);
    assert_eq!(
        s.said(),
        [
            "> G01 X0 Y0 Z-360 F100 A1000 J10000 S0 E0",
            "< Ok",
            "> G01 X10",
            "< Ok",
            "> G01 X0",
            "< Ok",
        ]
    );
    assert_eq!(s.rig.robot().position, Some(at(0.0, 0.0, -360.0)));
    assert_eq!(s.act(&jog(Z, -5.0)), End::Ok);
    assert_eq!(
        s.said(),
        ["> G91", "< Ok", "> G01 Z-5", "< Ok", "> G90", "< Ok"]
    );
    assert!(s.rig.robot().absolute);
    assert_eq!(s.rig.robot().position, Some(at(0.0, 0.0, -365.0)));

    // ── Query: the robot agrees with what the app tracked ──
    assert_eq!(s.act(&DeviceAction::QueryPosition), End::Ok);
    assert_eq!(s.said(), ["> Position", "< 0.00,0.00,-365.00"]);
    assert_eq!(s.rig.robot().position, Some(at(0.0, 0.0, -365.0)));
    assert!(s.rig.robot().position_trusted);

    // ── Tool and inputs ──
    assert_eq!(
        s.act(&DeviceAction::SetEndEffector {
            on: true,
            value: None
        }),
        End::Ok
    );
    assert_eq!(s.act(&DeviceAction::ReadInputs), End::Ok);
    assert_eq!(
        s.said(),
        [
            "> M360 E0",
            "< Ok",
            "> M03 D4",
            "< Ok",
            "> M07 I0 I1 I2 I3",
            "< I0 V1",
            "< I1 V0",
            "< I2 V1",
            "< I3 V0",
            "> M07 A0 A1",
            "< A0 V512",
            "< A1 V512",
        ]
    );
    let robot = s.rig.robot();
    assert_eq!(robot.end_effector.kind, EndEffectorKind::Vacuum);
    assert!(robot.end_effector.on);
    let values: Vec<Option<f64>> = robot.inputs.iter().map(|p| p.value).collect();
    assert_eq!(
        values,
        [
            Some(1.0),
            Some(0.0),
            Some(1.0),
            Some(0.0),
            Some(512.0),
            Some(512.0)
        ]
    );

    // ── Errors: one refused by the app, one by the robot ──
    assert_eq!(
        s.rig.refusal(&move_to(&[(X, 500.0)])),
        ErrorCode::OutOfWorkspace
    );
    // A Z limit set on the robot itself is not known to the app.
    assert_eq!(s.raw("M207 Z-420"), End::Ok);
    assert_eq!(
        s.act(&move_to(&[(Z, -450.0)])),
        End::Failed("Error:Z is below the M207 limit".into())
    );
    assert_eq!(
        s.said(),
        [
            "> M207 Z-420",
            "< Ok",
            "> G01 Z-450",
            "< Error:Z is below the M207 limit",
        ]
    );
    let robot = s.rig.robot();
    assert!(!robot.moving);
    assert_eq!(robot.homed, HomeState::Homed);
    assert_eq!(
        robot.position,
        Some(at(0.0, 0.0, -365.0)),
        "the robot did not move"
    );

    // ── Stop in the middle of a move ──
    let slow = move_with(&[(Z, -400.0)], motion(Some(1.0), None, None, None, None));
    assert_eq!(s.act(&slow), End::Pending);
    assert!(s.rig.robot().moving);
    let stop = s.rig.protocol.stop_lines();
    assert_eq!(stop.len(), 1);
    // Written at once, without waiting for the move's Ok. The stop is known from that
    // moment, whatever comes back.
    s.rig.protocol.on_sent(&mut s.rig.state, &stop[0].line);
    assert!(s.rig.robot().stopped && !s.rig.robot().moving);
    assert_eq!(s.rig.robot().homed, HomeState::Unknown);
    let replies = (s.device)(&stop[0].line);
    assert_eq!(replies, ["Delta:Stop"]);
    // The answer arrives while the move is still the command in flight: the move failed.
    let class = s
        .rig
        .protocol
        .on_line(&mut s.rig.state, Some("G01 Z-400 F1"), &replies[0]);
    assert_eq!(
        class,
        LineClass::Error {
            message: "Delta:Stop".into()
        }
    );
    s.rig
        .protocol
        .on_complete(&mut s.rig.state, "G01 Z-400 F1", false);
    s.rig.protocol.on_uncertain(&mut s.rig.state);
    let robot = s.rig.robot();
    assert_eq!(robot.homed, HomeState::Unknown);
    assert!(robot.stopped && !robot.moving && !robot.position_trusted);
    // The feed of the interrupted line never took effect in the app's view.
    assert_eq!(robot.motion.feed, Some(100.0));
    s.said();

    // ── After the stop: the robot is asked questions and nothing else ──
    assert_eq!(s.rig.refusal(&first_move), ErrorCode::Stopped);
    assert_eq!(s.rig.refusal(&jog(Z, 1.0)), ErrorCode::Stopped);
    // Homing by hand would wait in the robot's queue without an answer: it is not sent.
    assert_eq!(
        s.rig.raw("G28").map_err(|error| error.code),
        Err(ErrorCode::Stopped)
    );
    assert!(s.said().is_empty(), "a refused line writes nothing");
    assert_eq!(s.raw("DeltaState"), End::Ok);
    assert!(s.rig.robot().stopped);
    // The Home action is the operator's way out: it resumes, homes, sets the session up
    // again and reads the position.
    assert_eq!(s.act(&DeviceAction::Home), End::Ok);
    assert_eq!(
        s.said(),
        [
            "> DeltaState",
            "< Stop",
            "> Emergency:Resume",
            "< Ok",
            "> G28",
            "< Ok",
            "> G90",
            "< Ok",
            "> M210 F100 A1000 J10000 S0 E0",
            "< Ok",
            "> Position",
            "< 0.00,0.00,-304.09",
        ]
    );
    let robot = s.rig.robot();
    assert_eq!(robot.homed, HomeState::Homed);
    assert!(!robot.stopped && robot.position_trusted);
    assert_eq!(s.act(&first_move), End::Ok);

    // ── End of the session ──
    assert_eq!(s.raw("Disconnect"), End::Ok);
    assert_eq!(s.said().last().map(String::as_str), Some("> Disconnect"));
}

// ───────────────────────────── Delta X 2 ─────────────────────────────

/// A Delta X 2. The site documents no reply for this model: `Ok`, the `Delta:` answers and
/// the `Error:` prefix are the profile's assumptions, and `Infor` stays silent here. In its
/// software stop it answers the text commands, and every G and M code with `Delta:Stop`.
fn delta_x2_firmware() -> Firmware {
    let mut homed = false;
    let mut stopped = false;
    let mut relative = false;
    let mut highest_z = f64::INFINITY;
    let mut position = [0.0, 0.0, -250.5];
    Box::new(move |line: &str| {
        let head = line.split_whitespace().next().unwrap_or("");
        match head {
            "IsDelta" => say(&["YesDelta"]),
            "Infor" => Vec::new(),
            "Emergency:Stop" => {
                stopped = true;
                say(&["Delta:Stop"])
            }
            "Emergency:Resume" => {
                stopped = false;
                say(&["Delta:Resume"])
            }
            "DeltaState" => say(&[if stopped { "Stop" } else { "Free" }]),
            code if stopped && is_code(code) => say(&["Delta:Stop"]),
            "G28" => {
                homed = true;
                position = [0.0, 0.0, -237.99];
                say(&["Ok"])
            }
            "G90" => {
                relative = false;
                say(&["Ok"])
            }
            "G91" => {
                relative = true;
                say(&["Ok"])
            }
            // The shape of the site's example: `X30.4 Y90 Z-800 W50 U90`.
            "Position" => vec![format!(
                "X{} Y{} Z{}",
                position[0], position[1], position[2]
            )],
            "M105" => say(&["T:195"]),
            "G01" if word(line, 'F') == Some(1.0) => Vec::new(),
            "G01" => {
                let mut target = position;
                for (slot, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                    if let Some(value) = word(line, letter) {
                        target[slot] = if relative {
                            position[slot] + value
                        } else {
                            value
                        };
                    }
                }
                if !homed || target[2] > highest_z {
                    return say(&["Error:move refused"]);
                }
                position = target;
                say(&["Ok"])
            }
            "M402" => {
                highest_z = word(line, 'Z').unwrap_or(highest_z);
                say(&["Ok"])
            }
            _ => say(&["Ok"]),
        }
    })
}

#[test]
fn delta_x2_session() {
    let mut device = delta_x2_firmware();
    let mut log = Vec::new();

    // ── Probe and identify: a Delta robot that does not say which one ──
    let (kind, identity, profile) = recognise(&mut device, &mut log);
    assert_eq!(kind, DeviceKind::Robot);
    assert_eq!(identity.handshake, "YesDelta");
    assert_eq!(identity.model, None);
    assert_eq!(profile, None, "the user picks the model");
    assert_eq!(log, ["> IsDelta", "< YesDelta", "> Infor"]);

    // ── Connect with the profile the user chose: questions only ──
    let mut s = Session::open("delta-x-2", device);
    assert_eq!(
        s.said(),
        ["> DeltaState", "< Free", "> Position", "< X0 Y0 Z-250.5",]
    );
    let robot = s.rig.robot();
    assert_eq!(robot.homed, HomeState::Unknown);
    // Shown to the user, not used for any check.
    assert_eq!(robot.position, Some(at(0.0, 0.0, -250.5)));
    assert!(!robot.stopped && !robot.position_trusted);
    assert_eq!(robot.motion, MotionParams::default());
    assert_eq!(s.rig.refusal(&move_to(&[(Z, -300.0)])), ErrorCode::NotHomed);

    // ── Home: home, absolute coordinates, where it is. The robot is not stopped, so
    // there is nothing to resume; the cautious motion values go with the first move. ──
    assert_eq!(s.act(&DeviceAction::Home), End::Ok);
    assert_eq!(
        s.said(),
        [
            "> G28",
            "< Ok",
            "> G90",
            "< Ok",
            "> Position",
            "< X0 Y0 Z-237.99",
        ]
    );
    let robot = s.rig.robot();
    assert_eq!(robot.homed, HomeState::Homed);
    assert_eq!(robot.position, Some(at(0.0, 0.0, -237.99)));
    assert!(robot.position_trusted);
    assert_eq!(robot.motion, MotionParams::default());

    // ── Move: the pick cycle of the G-code page ──
    let steps = [
        DeviceAction::SetMotion {
            motion: motion(Some(500.0), Some(5000.0), None, Some(40.0), Some(40.0)),
        },
        DeviceAction::SelectEndEffector {
            kind: EndEffectorKind::Vacuum,
        },
        move_to(&[(X, 0.0), (Y, 0.0), (Z, -300.0)]),
        DeviceAction::SetEndEffector {
            on: true,
            value: None,
        },
        move_to(&[(X, 50.0), (Y, 0.0), (Z, -350.0)]),
        DeviceAction::SetEndEffector {
            on: false,
            value: None,
        },
        move_to(&[(X, 0.0), (Y, 0.0), (Z, -300.0)]),
    ];
    for step in &steps {
        assert_eq!(s.act(step), End::Ok, "{step:?}");
    }
    let sent: Vec<String> = s
        .said()
        .into_iter()
        .filter_map(|line| line.strip_prefix("> ").map(String::from))
        .collect();
    assert_eq!(
        sent,
        [
            "G01 F500",
            "M204 A5000",
            "M205 S40",
            "M360 E0",
            "G01 X0 Y0 Z-300 F500",
            "M03",
            "G01 X50 Y0 Z-350 F500",
            "M05",
            "G01 X0 Y0 Z-300 F500",
        ]
    );
    let robot = s.rig.robot();
    assert_eq!(robot.position, Some(at(0.0, 0.0, -300.0)));
    assert_eq!(robot.end_effector.kind, EndEffectorKind::Vacuum);
    assert!(!robot.end_effector.on);
    assert_eq!(robot.motion.feed, Some(500.0));

    // ── Query ──
    assert_eq!(s.raw("M105"), End::Ok);
    assert_eq!(s.act(&DeviceAction::QueryPosition), End::Ok);
    assert_eq!(
        s.said(),
        ["> M105", "< T:195", "> Position", "< X0 Y0 Z-300"]
    );
    assert!(s.rig.robot().position_trusted);

    // ── Errors ──
    assert_eq!(
        s.rig.refusal(&move_to(&[(U, 45.0)])),
        ErrorCode::Unsupported
    );
    assert_eq!(
        s.rig.refusal(&move_to(&[(Z, -500.0)])),
        ErrorCode::OutOfWorkspace
    );
    assert!(s.said().is_empty());
    // A Z ceiling set on the robot itself: the robot refuses what the app let through.
    assert_eq!(s.raw("M402 Z-245"), End::Ok);
    assert_eq!(
        s.act(&move_to(&[(Z, -240.0)])),
        End::Failed("Error:move refused".into())
    );
    assert_eq!(s.rig.robot().position, Some(at(0.0, 0.0, -300.0)));
    assert_eq!(s.rig.robot().homed, HomeState::Homed);
    s.said();

    // ── Stop in the middle of a move ──
    let slow = move_with(&[(Z, -400.0)], motion(Some(1.0), None, None, None, None));
    assert_eq!(s.act(&slow), End::Pending);
    assert_eq!(s.said(), ["> G01 Z-400 F1"]);
    // Here the runtime gives up on the move first and then runs the stop line as a
    // command of its own.
    s.rig
        .protocol
        .on_complete(&mut s.rig.state, "G01 Z-400 F1", false);
    s.rig.protocol.on_uncertain(&mut s.rig.state);
    let stop = s.rig.protocol.stop_lines();
    assert_eq!(s.exchange(&stop[0]), End::Ok);
    assert_eq!(s.said(), ["> Emergency:Stop", "< Delta:Stop"]);
    let robot = s.rig.robot();
    assert_eq!(robot.homed, HomeState::Unknown);
    assert!(robot.stopped && !robot.moving && !robot.position_trusted);
    assert_eq!(s.rig.refusal(&move_to(&[(Z, -300.0)])), ErrorCode::Stopped);
    // Questions are still answered.
    assert_eq!(s.act(&DeviceAction::QueryPosition), End::Ok);
    assert!(s.rig.robot().stopped && !s.rig.robot().position_trusted);

    // ── Home again ──
    assert_eq!(s.act(&DeviceAction::Home), End::Ok);
    let robot = s.rig.robot();
    assert_eq!(robot.homed, HomeState::Homed);
    assert!(!robot.stopped);
    assert_eq!(robot.position, Some(at(0.0, 0.0, -237.99)));
    // After Home the cautious motion is back: the feed chosen before the stop is gone, and
    // the first move carries the cautious values again.
    assert_eq!(
        s.rig.lines(&move_to(&[(Z, -300.0)])),
        ["M204 A1000", "M205 S20", "G01 Z-300 F100"]
    );
}

// ───────────────────────────── The stop latch ─────────────────────────────

/// A stop outlives the session that sent it: the next session learns it from the robot,
/// sends nothing but questions, and Home is what makes the robot move again.
/// A transcript: `> sent`, `< received`.
type Transcript = &'static [&'static str];

#[test]
fn a_stopped_robot_stays_stopped_until_it_is_homed() {
    // (profile, firmware, where homing ends, the connect conversation of a stopped robot,
    // the move after Home)
    let table: [(&str, Firmware, Position, Transcript, Transcript); 2] = [
        (
            "delta-x-3",
            delta_x3_firmware(),
            at(0.0, 0.0, -304.09),
            &["> DeltaState", "< Stop"],
            &["> G01 Z-320", "< Ok"],
        ),
        (
            "delta-x-2",
            delta_x2_firmware(),
            at(0.0, 0.0, -237.99),
            &["> DeltaState", "< Stop", "> Position", "< X0 Y0 Z-237.99"],
            // Its Home leaves the cautious motion to the first move.
            &[
                "> M204 A1000",
                "< Ok",
                "> M205 S20",
                "< Ok",
                "> G01 Z-320 F100",
                "< Ok",
            ],
        ),
    ];
    for (profile, device, home, connect, moved) in table {
        // ── A first session homes the robot and stops it ──
        let mut s = Session::open(profile, device);
        assert_eq!(s.act(&DeviceAction::Home), End::Ok, "{profile}");
        let stop = s.rig.protocol.stop_lines();
        assert_eq!(s.exchange(&stop[0]), End::Ok, "{profile}");
        assert!(s.rig.robot().stopped, "{profile}");

        // ── The app goes away; the robot keeps its stop ──
        let Session { device, .. } = s;
        let mut s = Session::open(profile, device);
        assert_eq!(s.said(), connect, "{profile}");
        let robot = s.rig.robot();
        assert!(robot.stopped, "{profile}: the new session learns the stop");
        assert_eq!(robot.homed, HomeState::Unknown, "{profile}");
        assert!(!robot.position_trusted, "{profile}");

        // ── Nothing but questions leaves the app ──
        for line in ["G90", "G28", "G01 X5", "M03", "M84", "Disconnect"] {
            assert_eq!(
                s.rig.raw(line).map_err(|error| error.code),
                Err(ErrorCode::Stopped),
                "{profile}: {line}"
            );
        }
        for action in [jog(X, 1.0), move_to(&[(Z, -320.0)])] {
            assert_eq!(s.rig.refusal(&action), ErrorCode::Stopped, "{profile}");
        }
        assert!(
            s.said().is_empty(),
            "{profile}: a refused line writes nothing"
        );
        assert_eq!(s.raw("DeltaState"), End::Ok, "{profile}");
        assert!(s.rig.robot().stopped, "{profile}: asking does not resume");
        s.said();

        // ── Home resumes the firmware first, then homes and sets the session up ──
        assert_eq!(s.act(&DeviceAction::Home), End::Ok, "{profile}");
        let said = s.said();
        assert_eq!(said[0], "> Emergency:Resume", "{profile}");
        assert_eq!(said[2], "> G28", "{profile}");
        assert_eq!(said[4], "> G90", "{profile}");
        let robot = s.rig.robot();
        assert!(!robot.stopped, "{profile}");
        assert_eq!(robot.homed, HomeState::Homed, "{profile}");
        assert_eq!(robot.position, Some(home), "{profile}");
        assert!(robot.position_trusted && robot.absolute, "{profile}");
        // The Delta X 3 sets the cautious motion at Home; the Delta X 2 with the first move.
        let feed = (profile == "delta-x-3").then_some(100.0);
        assert_eq!(robot.motion.feed, feed, "{profile}");

        // ── And then it moves ──
        assert_eq!(s.act(&move_to(&[(Z, -320.0)])), End::Ok, "{profile}");
        assert_eq!(s.said(), moved, "{profile}");
        assert_eq!(
            s.rig.robot().position,
            Some(Position { z: -320.0, ..home }),
            "{profile}"
        );
    }
}

// ───────────────────────────── X Conveyor and Desktop Conveyor ─────────────────────────────

/// The XConveyor / XEncoder board as `conveyor-encoder-x.md` describes it. `version` picks
/// the firmware variant: 2.1.1 (X Conveyor) or 1.1.3 (Desktop Conveyor).
fn conveyor_firmware(version: &'static str) -> Firmware {
    let old = version.starts_with('1');
    let mut mode = if old { 3 } else { 2 };
    let mut period = 0;
    // 1.1.3: after M315 P the next M312 is ignored until the mode really changed.
    let mut blocked = false;
    Box::new(move |line: &str| {
        let mut words = line.split_whitespace();
        let head = words.next().unwrap_or("");
        let rest: Vec<&str> = words.collect();
        match (head, rest.as_slice()) {
            ("IsXConveyor", _) => say(&["YesXConveyor"]),
            ("IsXEncoder", _) => say(&["YesXEncoder"]),
            ("FirmwareVersion", _) => vec![format!("FirmwareVersion:{version}")],
            ("MainboardVersion", _) if !old => say(&["MainboardVersion:2.1"]),
            // The 1.1.3 firmware has no such query.
            ("MainboardVersion", _) => Vec::new(),
            ("M310", [value]) => {
                let wanted = value.parse().unwrap_or(mode);
                if wanted != mode {
                    mode = wanted;
                    blocked = false;
                }
                say(&["Ok"])
            }
            // "M312 in the wrong mode, or while a position move is running: no reply at all".
            ("M312", _) if mode != 1 || blocked => Vec::new(),
            // A move long enough to still be under way when the test stops it.
            ("M312", _) if number(line).is_some_and(|target| target >= 1000.0) => Vec::new(),
            ("M315", []) => vec![format!(
                "M:{mode} S:{} R:0",
                if old { "5.12" } else { "31.83" }
            )],
            ("M315", ["P"]) => {
                blocked = old;
                say(&["Ok"])
            }
            ("M317", []) => say(&["P0:5.32"]),
            ("M317", [option]) if option.starts_with('T') => {
                period = option[1..].parse().unwrap_or(0);
                say(&["Ok"])
            }
            ("M318", []) => vec![format!("M:1 C:2 S:10.24 R:1 T:{period}")],
            ("M330", _) if !old => say(&["Unknown:Output has function!"]),
            ("M331", ["V0"]) if !old => say(&["I0 V1"]),
            ("M777", _) if !old => say(&["Unknown:Gcode!"]),
            // "Reset: no Ok"; the notice is printed on the serial port.
            ("Reset", _) => Vec::new(),
            (code, _) if code.starts_with('M') => say(&["Ok"]),
            // Nothing is documented for text the board does not know.
            _ => Vec::new(),
        }
    })
}

fn belt_to(position: f64, speed: Option<f64>) -> DeviceAction {
    DeviceAction::ConveyorMoveTo { position, speed }
}

#[test]
fn x_conveyor_session() {
    let mut device = conveyor_firmware("2.1.1");
    let mut log = Vec::new();

    // ── Probe and identify ──
    let (kind, identity, profile) = recognise(&mut device, &mut log);
    assert_eq!(kind, DeviceKind::Conveyor);
    assert_eq!(identity.handshake, "YesXConveyor");
    assert_eq!(identity.firmware.as_deref(), Some("2.1.1"));
    assert_eq!(identity.extra["MainboardVersion"], "2.1");
    assert_eq!(profile.as_deref(), Some("x-conveyor"));
    assert_eq!(
        log,
        [
            "> IsDelta",
            "> IsXConveyor",
            "< YesXConveyor",
            "> FirmwareVersion",
            "< FirmwareVersion:2.1.1",
            "> MainboardVersion",
            "< MainboardVersion:2.1",
        ]
    );

    // ── Connect: read the mode ──
    let mut s = Session::open("x-conveyor", device);
    assert_eq!(s.said(), ["> M315", "< M:2 S:31.83 R:0"]);
    assert_eq!(s.rig.conveyor().mode, ConveyorMode::Velocity);
    assert!(!s.rig.conveyor().running);

    // ── Run ──
    assert_eq!(s.act(&DeviceAction::ConveyorRun { speed: 200.0 }), End::Ok);
    assert_eq!(s.said(), ["> M311 200", "< Ok"]);
    let belt = s.rig.conveyor();
    assert_eq!((belt.speed, belt.running), (Some(200.0), true));

    // ── Query: encoder input and a dedicated input ──
    assert_eq!(s.act(&DeviceAction::EncoderRead), End::Ok);
    assert_eq!(s.raw("M331 V0"), End::Ok);
    assert_eq!(
        s.act(&DeviceAction::EncoderAutoReport { interval_ms: 500 }),
        End::Ok
    );
    assert_eq!(s.hear("P0:6.10"), LineClass::Unsolicited);
    assert_eq!(s.hear("P0:6.90"), LineClass::Unsolicited);
    assert_eq!(
        s.said(),
        [
            "> M317",
            "< P0:5.32",
            "> M331 V0",
            "< I0 V1",
            "> M317 T500",
            "< Ok",
            "< P0:6.10",
            "< P0:6.90",
        ]
    );

    // ── Move: the position-mode example of the reference ──
    assert_eq!(s.act(&belt_to(123.0, Some(300.0))), End::Ok);
    assert_eq!(
        s.said(),
        [
            "> M310 1",
            "< Ok",
            "> M313 300",
            "< Ok",
            "> M312 123",
            "< Ok",
        ]
    );
    let belt = s.rig.conveyor();
    assert_eq!(belt.mode, ConveyorMode::Position);
    assert_eq!(
        (belt.position, belt.speed, belt.running),
        (Some(123.0), Some(300.0), false)
    );

    // ── Errors ──
    assert_eq!(
        s.raw("M330 P0 V1"),
        End::Failed("Unknown:Output has function!".into())
    );
    assert_eq!(s.raw("M777"), End::Failed("Unknown:Gcode!".into()));
    // Back in velocity mode a position move would be ignored without a word: the app says
    // so instead of sending it.
    assert_eq!(s.act(&DeviceAction::ConveyorRun { speed: 100.0 }), End::Ok);
    assert_eq!(
        s.rig.raw("M312 5").unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        s.said(),
        [
            "> M330 P0 V1",
            "< Unknown:Output has function!",
            "> M777",
            "< Unknown:Gcode!",
            "> M310 2",
            "< Ok",
            "> M311 100",
            "< Ok",
        ]
    );
    assert_eq!(s.rig.conveyor().position, None);

    // ── Stop: one line per mode, both always ──
    for stop in s.rig.protocol.stop_lines() {
        assert_eq!(s.exchange(&stop), End::Ok);
    }
    assert_eq!(s.said(), ["> M311 0", "< Ok", "> M315 P", "< Ok"]);
    let belt = s.rig.conveyor();
    assert_eq!(
        (belt.running, belt.speed, belt.position),
        (false, Some(0.0), None)
    );
    assert_eq!(belt.mode, ConveyorMode::Velocity);

    // ── Stop in the middle of a position move ──
    assert_eq!(s.act(&belt_to(1000.0, None)), End::Pending);
    assert!(s.rig.conveyor().running);
    s.rig
        .protocol
        .on_complete(&mut s.rig.state, "M312 1000", false);
    s.rig.protocol.on_uncertain(&mut s.rig.state);
    for stop in s.rig.protocol.stop_lines() {
        assert_eq!(s.exchange(&stop), End::Ok);
    }
    let belt = s.rig.conveyor();
    assert_eq!((belt.running, belt.position), (false, None));
    assert_eq!(belt.mode, ConveyorMode::Position);
    s.said();
    // On this firmware the next position move follows directly.
    assert_eq!(s.act(&belt_to(50.0, None)), End::Ok);
    assert_eq!(s.said(), ["> M312 50", "< Ok"]);

    // ── Restart ──
    assert_eq!(s.raw("Reset"), End::Ok);
    assert_eq!(s.rig.state, s.rig.protocol.initial_state());
    assert_eq!(s.hear("XConveyor Reset"), LineClass::Unsolicited);
    assert_eq!(s.rig.conveyor().mode, ConveyorMode::Unknown);
}

#[test]
fn desktop_conveyor_session() {
    let mut device = conveyor_firmware("1.1.3");
    let mut log = Vec::new();

    // ── Probe and identify: the same handshake, told apart by the firmware version ──
    let (kind, identity, profile) = recognise(&mut device, &mut log);
    assert_eq!(kind, DeviceKind::Conveyor);
    assert_eq!(identity.firmware.as_deref(), Some("1.1.3"));
    assert_eq!(profile.as_deref(), Some("desktop-conveyor"));
    assert_eq!(
        log,
        [
            "> IsDelta",
            "> IsXConveyor",
            "< YesXConveyor",
            "> FirmwareVersion",
            "< FirmwareVersion:1.1.3",
            // Asked because the probe cannot know the variant yet; this board stays silent.
            "> MainboardVersion",
        ]
    );

    // ── Connect: the belt is on its speed knob ──
    let mut s = Session::open("desktop-conveyor", device);
    assert_eq!(s.said(), ["> M315", "< M:3 S:5.12 R:0"]);
    assert_eq!(s.rig.conveyor().mode, ConveyorMode::Manual);

    // ── Run and move ──
    assert_eq!(s.act(&DeviceAction::ConveyorRun { speed: -40.0 }), End::Ok);
    assert_eq!(s.act(&belt_to(100.0, Some(20.0))), End::Ok);
    assert_eq!(
        s.said(),
        [
            "> M310 2",
            "< Ok",
            "> M311 -40",
            "< Ok",
            "> M310 1",
            "< Ok",
            "> M313 20",
            "< Ok",
            "> M312 100",
            "< Ok",
        ]
    );
    assert_eq!(s.rig.conveyor().position, Some(100.0));

    // ── Stop in the middle of a position move ──
    assert_eq!(s.act(&belt_to(1000.0, None)), End::Pending);
    s.rig
        .protocol
        .on_complete(&mut s.rig.state, "M312 1000", false);
    s.rig.protocol.on_uncertain(&mut s.rig.state);
    for stop in s.rig.protocol.stop_lines() {
        assert_eq!(s.exchange(&stop), End::Ok);
    }
    let belt = s.rig.conveyor();
    assert_eq!((belt.running, belt.position), (false, None));
    // This firmware takes the next position move only after a real mode change, so the
    // app no longer claims to know the mode...
    assert_eq!(belt.mode, ConveyorMode::Unknown);
    s.said();
    // ...and the next position move cycles it.
    assert_eq!(s.act(&belt_to(50.0, None)), End::Ok);
    assert_eq!(
        s.said(),
        ["> M310 2", "< Ok", "> M310 1", "< Ok", "> M312 50", "< Ok",]
    );
    assert_eq!(s.rig.conveyor().position, Some(50.0));

    // ── Errors: what this firmware does not have is refused before it is sent ──
    assert_eq!(
        s.rig.refusal(&DeviceAction::ConveyorSetMode {
            mode: ConveyorMode::Input
        }),
        ErrorCode::Unsupported
    );
}

// ───────────────────────────── X Encoder ─────────────────────────────

#[test]
fn x_encoder_session() {
    // The same board in its encoder role: the user added it as an encoder, so the runtime
    // asks the encoder question.
    let mut device = conveyor_firmware("2.1.1");
    let registry = registry();
    let step = registry
        .probe_steps()
        .into_iter()
        .find(|step| step.kind == DeviceKind::Encoder)
        .expect("an encoder handshake");
    assert_eq!(device(&step.send), std::slice::from_ref(&step.expect));
    assert_eq!(step.profile, "x-encoder");
    let mut identity = DeviceIdentity {
        handshake: step.expect.clone(),
        ..DeviceIdentity::default()
    };
    let protocol = registry.get(&step.profile).unwrap();
    for query in protocol.identify() {
        let replies = device(&query.line);
        protocol.on_identity(&mut identity, &query.line, &replies);
    }
    assert_eq!(identity.firmware.as_deref(), Some("2.1.1"));
    assert_eq!(
        registry
            .match_profile(DeviceKind::Encoder, &identity)
            .as_deref(),
        Some("x-encoder")
    );

    // ── Connect: read the report period and the position ──
    let mut s = Session::open("x-encoder", device);
    assert_eq!(
        s.said(),
        ["> M318", "< M:1 C:2 S:10.24 R:1 T:0", "> M317", "< P0:5.32"]
    );
    let encoder = s.rig.encoder();
    assert_eq!(
        (encoder.position, encoder.auto_report_ms),
        (Some(5.32), Some(0))
    );

    // ── Reports on a timer ──
    assert_eq!(
        s.act(&DeviceAction::EncoderAutoReport { interval_ms: 100 }),
        End::Ok
    );
    for (line, position) in [("P0:5.40", 5.4), ("P0:5.48", 5.48), ("P0:5.56", 5.56)] {
        assert_eq!(s.hear(line), LineClass::Unsolicited);
        assert_eq!(s.rig.encoder().position, Some(position));
    }
    assert_eq!(s.rig.encoder().auto_report_ms, Some(100));

    // ── Query and reset ──
    assert_eq!(s.act(&DeviceAction::EncoderRead), End::Ok);
    assert_eq!(s.rig.encoder().position, Some(5.32));
    assert_eq!(s.act(&DeviceAction::EncoderReset), End::Ok);
    assert_eq!(s.rig.encoder().position, Some(0.0));
    assert_eq!(
        s.said(),
        [
            "> M317 T100",
            "< Ok",
            "< P0:5.40",
            "< P0:5.48",
            "< P0:5.56",
            "> M317",
            "< P0:5.32",
            "> M317 R",
            "< Ok",
        ]
    );

    // ── Errors ──
    assert_eq!(s.raw("M777"), End::Failed("Unknown:Gcode!".into()));
    assert_eq!(
        s.rig.refusal(&DeviceAction::ConveyorRun { speed: 10.0 }),
        ErrorCode::Unsupported
    );
    assert_eq!(
        s.rig
            .refusal(&DeviceAction::EncoderAutoReport { interval_ms: 5 }),
        ErrorCode::InvalidArgument
    );

    // ── Stop: an encoder has nothing to stop, and a stop elsewhere costs it nothing ──
    assert!(s.rig.protocol.stop_lines().is_empty());
    s.rig.protocol.on_uncertain(&mut s.rig.state);
    assert_eq!(s.rig.encoder().position, Some(0.0));
    assert_eq!(
        s.act(&DeviceAction::EncoderAutoReport { interval_ms: 0 }),
        End::Ok
    );
    assert_eq!(s.rig.encoder().auto_report_ms, Some(0));
}

// ───────────────────────────── Slider X ─────────────────────────────

#[test]
fn slider_session() {
    // No reply text is documented for the slider; this stand-in acknowledges every command
    // with `Ok` when it is done (the profile's assumption) and never answers a query.
    let mut stalled = false;
    let device: Firmware = Box::new(move |line: &str| match line {
        "M322 299" => {
            stalled = true;
            Vec::new()
        }
        "M322 300" => say(&["Error:limit switch"]),
        _ if stalled && line.starts_with("M322") => Vec::new(),
        "M320" => {
            stalled = false;
            say(&["Ok"])
        }
        _ => say(&["Ok"]),
    });

    // ── Probe and identify: there is nothing to ask ──
    let registry = registry();
    assert!(registry
        .probe_steps()
        .iter()
        .all(|step| step.kind != DeviceKind::Slider));
    let protocol = registry.get("slider-x").unwrap();
    assert!(
        protocol.handshake().send.is_empty(),
        "the runtime skips an empty handshake"
    );
    assert!(protocol.identify().is_empty());
    assert_eq!(
        registry
            .match_profile(DeviceKind::Slider, &DeviceIdentity::default())
            .as_deref(),
        Some("slider-x")
    );

    // ── Connect: nothing to read either ──
    let mut s = Session::open("slider-x", device);
    assert!(s.said().is_empty());
    assert_eq!(s.rig.slider().homed, HomeState::Unknown);
    let go = |position: f64, speed: Option<f64>, accel: Option<f64>| DeviceAction::SliderMoveTo {
        position,
        speed,
        accel,
    };
    assert_eq!(s.rig.refusal(&go(150.0, None, None)), ErrorCode::NotHomed);

    // ── Home and move: the five example lines of the maker's page ──
    assert_eq!(s.act(&DeviceAction::SliderHome), End::Ok);
    assert_eq!(s.rig.slider().position, Some(0.0));
    assert_eq!(s.act(&go(150.0, Some(60.0), Some(500.0))), End::Ok);
    assert_eq!(
        s.said(),
        [
            "> M320",
            "< Ok",
            "> M321 60",
            "< Ok",
            "> M324 500",
            "< Ok",
            "> M322 150",
            "< Ok",
        ]
    );
    let slider = s.rig.slider();
    assert_eq!(slider.homed, HomeState::Homed);
    assert_eq!(
        (slider.position, slider.speed, slider.accel, slider.moving),
        (Some(150.0), Some(60.0), Some(500.0), false)
    );
    // The time limit now follows distance and speed: 150 mm at 60 mm/s with 500 mm/s² is
    // about 2.62 s, doubled, plus three seconds.
    assert_eq!(s.rig.raw("M322 0").unwrap().timeout_ms, 8240);

    // ── Query: the slider has none; the app's own view is all there is ──
    assert!(protocol
        .reference()
        .iter()
        .all(|item| !item.summary.contains("Report")));

    // ── Errors ──
    assert_eq!(
        s.rig.refusal(&go(301.0, None, None)),
        ErrorCode::OutOfWorkspace
    );
    assert_eq!(
        s.rig.refusal(&go(10.0, Some(200.0), None)),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        s.act(&go(300.0, None, None)),
        End::Failed("Error:limit switch".into())
    );
    assert_eq!(s.rig.slider().position, Some(150.0));
    s.said();

    // ── Stop: no stop command exists, so a move that never ends leaves nothing trusted ──
    assert!(s.rig.protocol.stop_lines().is_empty());
    assert_eq!(s.act(&go(299.0, None, None)), End::Pending);
    assert!(s.rig.slider().moving);
    s.rig
        .protocol
        .on_complete(&mut s.rig.state, "M322 299", false);
    s.rig.protocol.on_uncertain(&mut s.rig.state);
    let slider = s.rig.slider();
    assert_eq!(
        (slider.homed, slider.position, slider.moving),
        (HomeState::Unknown, None, false)
    );
    assert_eq!(s.rig.refusal(&go(10.0, None, None)), ErrorCode::NotHomed);

    // ── Home again, then release the motor ──
    assert_eq!(s.act(&DeviceAction::SliderHome), End::Ok);
    assert_eq!(s.act(&go(10.0, None, None)), End::Ok);
    assert_eq!(s.act(&DeviceAction::SliderRelease), End::Ok);
    assert_eq!(s.rig.slider().homed, HomeState::Unknown);
    assert_eq!(
        s.said(),
        [
            "> M322 299",
            "> M320",
            "< Ok",
            "> M322 10",
            "< Ok",
            "> M323",
            "< Ok",
        ]
    );
}

// ───────────────────────────── Generic ─────────────────────────────

#[test]
fn generic_session() {
    let device: Firmware = Box::new(|line: &str| match line {
        "VER" => say(&["v1.4"]),
        "BAD" => say(&["Error: no such command"]),
        "MUTE" => Vec::new(),
        _ => say(&["Ok"]),
    });

    // Never probed, never identified: the user adds it by choosing its port.
    let registry = registry();
    let protocol = registry.get("generic").unwrap();
    assert!(protocol.handshake().send.is_empty());
    assert!(protocol.identify().is_empty());
    assert!(registry
        .probe_steps()
        .iter()
        .all(|step| step.kind != DeviceKind::Generic));

    let mut s = Session::open("generic", device);
    assert!(s.said().is_empty());
    let before = s.rig.state.clone();

    // The first line that comes back ends a command, whatever it says.
    assert_eq!(s.raw("VER"), End::Ok);
    assert_eq!(s.raw("LED 1"), End::Ok);
    assert_eq!(s.raw("G28"), End::Ok);
    assert_eq!(s.raw("BAD"), End::Failed("Error: no such command".into()));
    assert_eq!(s.raw("MUTE"), End::Pending);
    assert_eq!(
        s.said(),
        [
            "> VER",
            "< v1.4",
            "> LED 1",
            "< Ok",
            "> G28",
            "< Ok",
            "> BAD",
            "< Error: no such command",
            "> MUTE",
        ]
    );
    for out in ["VER", "G28", "MUTE"] {
        let out = s.rig.raw(out).unwrap();
        assert_eq!(out.completion, Completion::Reply);
        assert_eq!(out.timeout_ms, 5000);
    }
    // Answers to commands are not what the device says by itself.
    assert_eq!(s.rig.state, before);
    assert_eq!(s.hear("boot complete"), LineClass::Unsolicited);
    assert_eq!(s.hear(" 8934567890123 "), LineClass::Unsolicited);

    // No typed action, nothing to stop, no state but the last line the device sent by
    // itself (a barcode, a weight) and how many came.
    assert_eq!(s.rig.refusal(&DeviceAction::Home), ErrorCode::Unsupported);
    assert!(s.rig.protocol.stop_lines().is_empty());
    s.rig.protocol.on_uncertain(&mut s.rig.state);
    let said = s
        .rig
        .state
        .text
        .clone()
        .expect("a generic device has a text state");
    assert_eq!(said.line.as_deref(), Some("8934567890123"));
    assert_eq!(said.count, 2);
    assert!(said.at.is_some());
    assert_eq!(before.text, Some(deltax_contract::TextState::default()));
    assert!(protocol.reference().is_empty());
}
