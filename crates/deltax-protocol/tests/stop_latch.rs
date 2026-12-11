//! The stop latch of the robots (`RobotState.stopped`).
//!
//! After `Emergency:Stop` the firmware stays in its software stop: a Delta X 3 keeps every G
//! and M code waiting without an answer, a Delta X 2 answers them with `Delta:Stop`. The app
//! remembers that, sends such a robot only questions and `Emergency:` commands, and lets
//! Home (which resumes the firmware first) be the way out. Rules:
//! `docs/reference/devices/README.md`, "After a stop" and "Connecting".

mod common;

use common::{jog, motion, move_by, move_to, registry, End, Rig, LINE_LIMITS};
use deltax_contract::{
    Axis, CommandClass, CommandOrigin, Completion, DeviceAction, DeviceKind, DeviceOptions,
    EncodeCtx, EndEffectorKind, ErrorCode, HomeState, LineClass, ProfileSource, SafetySettings,
};
use Axis::{X, Z};

/// (profile, what the robot answers to its position query)
const ROBOTS: [(&str, &str); 2] = [
    ("delta-x-3", "0.00,0.00,-360.00"),
    ("delta-x-2", "X0 Y0 Z-300"),
];

fn homed(profile: &str, position: &str) -> Rig {
    let rig = Rig::homed_robot(profile, position);
    let robot = rig.robot();
    assert!(!robot.stopped, "{profile}");
    assert_eq!(robot.homed, HomeState::Homed, "{profile}");
    assert!(robot.position_trusted, "{profile}");
    rig
}

/// A robot that was homed and then stopped by the app, with the firmware's answer.
fn stopped(profile: &str, position: &str) -> Rig {
    let mut rig = homed(profile, position);
    let stop = rig.protocol.stop_lines();
    assert_eq!(stop.len(), 1, "{profile}");
    assert_eq!(rig.exchange(&stop[0], &["Delta:Stop"]).1, End::Ok);
    assert_latched(&rig, profile);
    rig.sent.clear();
    rig
}

/// Stopped, and with it everything a stop takes away.
fn assert_latched(rig: &Rig, context: &str) {
    let robot = rig.robot();
    assert!(robot.stopped, "{context}: the latch is not set");
    assert_eq!(robot.homed, HomeState::Unknown, "{context}");
    assert!(!robot.position_trusted && !robot.moving, "{context}");
}

fn refusal(rig: &Rig, line: &str) -> Option<ErrorCode> {
    rig.raw(line).err().map(|error| error.code)
}

// ───────────────────────────── Setting the latch ─────────────────────────────

#[test]
fn sending_a_stop_or_a_pause_sets_the_latch_at_once() {
    for (profile, position) in ROBOTS {
        for line in ["Emergency:Stop", "Emergency:Pause"] {
            let mut rig = homed(profile, position);
            // A move is under way.
            assert_eq!(rig.send("G01 X10", &[]).1, End::Pending);
            assert!(rig.robot().moving);
            // Written, not yet answered: the stop is known from this moment.
            let out = rig.raw(line).unwrap();
            assert_eq!(out.class, CommandClass::Change, "{profile} {line}");
            rig.protocol.on_sent(&mut rig.state, &out.line);
            assert_latched(&rig, &format!("{profile} {line}"));
        }
        // The Stop button uses the same line.
        let mut rig = homed(profile, position);
        let stop = rig.protocol.stop_lines();
        rig.protocol.on_sent(&mut rig.state, &stop[0].line);
        assert_latched(&rig, profile);
    }
}

#[test]
fn a_robot_that_says_it_stopped_sets_the_latch() {
    for (profile, position) in ROBOTS {
        for line in ["Delta:Stop", "Delta:Pause"] {
            // By itself, with nothing in flight.
            let mut rig = homed(profile, position);
            assert_eq!(rig.hear(line), LineClass::Unsolicited, "{profile} {line}");
            assert_latched(&rig, &format!("{profile} heard {line}"));

            // As the answer to a command it will not run: that command failed.
            let mut rig = homed(profile, position);
            let (_, end) = rig.send("G01 X10", &[line]);
            assert_eq!(end, End::Failed(line.into()), "{profile} {line}");
            assert_latched(&rig, &format!("{profile} G01 answered {line}"));
            assert_eq!(
                rig.robot().position.map(|p| p.x),
                Some(0.0),
                "{profile}: the refused move did not happen"
            );

            // While a question is in flight: the question is still open, the latch is set.
            let mut rig = homed(profile, position);
            let (classes, end) = rig.send("Position", &[line]);
            assert_eq!(classes, [LineClass::Unsolicited], "{profile} {line}");
            assert_eq!(end, End::Pending, "{profile} {line}");
            assert_latched(&rig, &format!("{profile} Position heard {line}"));
        }
    }
}

#[test]
fn the_state_query_sets_the_latch_and_never_clears_it() {
    // (profile, answers that mean the software stop is on, the other answers)
    let table: [(&str, &[&str], &[&str]); 2] = [
        (
            "delta-x-3",
            &["Stop"],
            &["Free", "Running", "Wait", "Executed", "Done", "SendConfirm"],
        ),
        (
            "delta-x-2",
            &["Stop", "Pause"],
            &[
                "Free",
                "Running",
                "Wait",
                "Almostdone",
                "AlmostDone",
                "Done",
            ],
        ),
    ];
    for (profile, stop_words, other_words) in table {
        let position = ROBOTS.iter().find(|(id, _)| *id == profile).unwrap().1;
        for word in stop_words {
            let mut rig = homed(profile, position);
            let (classes, end) = rig.send("DeltaState", &[word]);
            assert_eq!(
                classes,
                [LineClass::Data { done: true }],
                "{profile} {word}"
            );
            assert_eq!(end, End::Ok, "{profile} {word}");
            assert_latched(&rig, &format!("{profile} DeltaState {word}"));
        }
        for word in other_words {
            // A robot that is not stopped stays as it is, homed and trusted.
            let mut rig = homed(profile, position);
            assert_eq!(
                rig.send("DeltaState", &[word]).1,
                End::Ok,
                "{profile} {word}"
            );
            let robot = rig.robot();
            assert!(!robot.stopped, "{profile} {word}");
            assert_eq!(robot.homed, HomeState::Homed, "{profile} {word}");
            assert!(robot.position_trusted, "{profile} {word}");

            // A stopped one stays stopped: the word says nothing about the latch.
            let mut rig = stopped(profile, position);
            assert_eq!(
                rig.send("DeltaState", &[word]).1,
                End::Ok,
                "{profile} {word}"
            );
            assert_latched(&rig, &format!("{profile} DeltaState {word} while stopped"));
        }
        // The same word heard with nothing in flight is not an answer to anything.
        let mut rig = homed(profile, position);
        assert_eq!(rig.hear("Stop"), LineClass::Unsolicited, "{profile}");
        assert!(!rig.robot().stopped, "{profile}");
    }
}

#[test]
fn a_new_session_learns_the_stop_when_it_connects() {
    // (profile, the robot's answer to the state query, stopped?)
    let table = [
        ("delta-x-3", "Free", false),
        ("delta-x-3", "Running", false),
        ("delta-x-3", "Stop", true),
        ("delta-x-2", "Free", false),
        ("delta-x-2", "Stop", true),
        ("delta-x-2", "Pause", true),
    ];
    for (profile, word, expected) in table {
        let mut rig = Rig::new(profile);
        assert!(!rig.robot().stopped, "a session starts without the latch");
        for out in rig.protocol.on_connect(&rig.safety, &rig.options) {
            let reply = match out.line.as_str() {
                "DeltaState" => word,
                "Position" => "X0 Y0 Z-250.5",
                other => panic!("{profile} sends `{other}` on connect"),
            };
            assert_eq!(rig.exchange(&out, &[reply]).1, End::Ok, "{profile} {word}");
        }
        assert_eq!(rig.robot().stopped, expected, "{profile} {word}");
        assert_eq!(rig.robot().homed, HomeState::Unknown, "{profile} {word}");
        assert!(!rig.robot().position_trusted, "{profile} {word}");
    }
}

// ───────────────────────────── Clearing the latch ─────────────────────────────

#[test]
fn nothing_but_a_finished_resume_or_a_reset_clears_the_latch() {
    for (profile, position) in ROBOTS {
        let mut rig = stopped(profile, position);

        // A lost reply, a dropped link.
        rig.protocol.on_uncertain(&mut rig.state);
        assert_latched(&rig, &format!("{profile} after an unknown outcome"));

        // Questions and their answers.
        assert_eq!(rig.send("DeltaState", &["Free"]).1, End::Ok);
        assert_eq!(rig.send("Position", &[position]).1, End::Ok);
        assert_latched(&rig, &format!("{profile} after questions"));
        assert!(
            rig.robot().position.is_some(),
            "{profile}: shown, not trusted"
        );

        // What the robot says by itself.
        for line in ["Delta:Resume", "Delta:Reset", "Ok", "YesDelta"] {
            rig.hear(line);
            assert_latched(&rig, &format!("{profile} heard {line}"));
        }

        // A resume that was written but not answered, or refused.
        assert_eq!(rig.send("Emergency:Resume", &[]).1, End::Pending);
        assert_latched(&rig, &format!("{profile} resume unanswered"));
        let (_, end) = rig.send("Emergency:Resume", &["Error:not now"]);
        assert_eq!(end, End::Failed("Error:not now".into()), "{profile}");
        assert_latched(&rig, &format!("{profile} resume refused"));

        // Stopping again changes nothing.
        assert_eq!(rig.send("Emergency:Stop", &["Delta:Stop"]).1, End::Ok);
        assert_eq!(rig.send("Emergency:Pause", &["Delta:Pause"]).1, End::Ok);
        assert_latched(&rig, &format!("{profile} stopped twice"));
    }
}

#[test]
fn a_finished_resume_clears_the_latch_whichever_way_the_robot_answers() {
    for (profile, position) in ROBOTS {
        // `Ok` is the documented answer of the Delta X 3, `Delta:Resume` that of the other
        // robots; either one ends the command on both.
        for reply in ["Ok", "Delta:Resume"] {
            let mut rig = stopped(profile, position);
            assert_eq!(
                rig.send("Emergency:Resume", &[reply]).1,
                End::Ok,
                "{profile} {reply}"
            );
            let robot = rig.robot();
            assert!(!robot.stopped, "{profile} {reply}");
            // Resuming is not homing: the robot still has to be homed before it moves.
            assert_eq!(robot.homed, HomeState::Unknown, "{profile} {reply}");
            assert!(!robot.position_trusted, "{profile} {reply}");
            assert_eq!(
                refusal(&rig, "G01 X5"),
                Some(ErrorCode::NotHomed),
                "{profile} {reply}"
            );
            assert_eq!(refusal(&rig, "G28"), None, "{profile} {reply}");
        }
    }
}

#[test]
fn a_reset_sent_by_the_app_clears_the_latch() {
    for (profile, position) in ROBOTS {
        let mut rig = stopped(profile, position);
        let out = rig.raw("Emergency:Reset").unwrap();
        // From the moment it is written: the controller restarts, the link may drop.
        rig.protocol.on_sent(&mut rig.state, &out.line);
        assert_eq!(rig.state, rig.protocol.initial_state(), "{profile}");
        assert!(!rig.robot().stopped, "{profile}");
        // Its answer changes nothing more.
        rig.hear("Delta:Reset");
        assert_eq!(rig.state, rig.protocol.initial_state(), "{profile}");
    }
}

// ───────────────────────────── The gate ─────────────────────────────

#[test]
fn a_stopped_robot_is_sent_questions_and_emergency_commands_only() {
    use ErrorCode::{InvalidArgument, Stopped};
    // Lines for both robots: `None` = sent, `Some(code)` = refused.
    let common: &[(&str, Option<ErrorCode>)] = &[
        // Questions the firmware answers in every state.
        ("DeltaState", None),
        ("Position", None),
        ("PositionOffset", None),
        ("Angle", None),
        ("IsDelta", None),
        ("Infor", None),
        ("HTs", None),
        ("IMEI", None),
        // The commands that work on the stop itself.
        ("Emergency:Stop", None),
        ("Emergency:Pause", None),
        ("Emergency:Resume", None),
        ("Emergency:Reset", None),
        // Everything the firmware would keep waiting or refuse.
        ("G90", Some(Stopped)),
        ("G91", Some(Stopped)),
        ("M03", Some(Stopped)),
        ("M05", Some(Stopped)),
        ("M84", Some(Stopped)),
        ("M360 E0", Some(Stopped)),
        ("G04 P100", Some(Stopped)),
        ("G01 F200", Some(Stopped)),
        // Homing by hand: scripts get a clear failure, the operator homes from the app.
        ("G28", Some(Stopped)),
        ("g28", Some(Stopped)),
        ("N10 G28", Some(Stopped)),
        // Before the home gate and the workspace: the answer is "stopped", not "not homed"
        // or "out of reach".
        ("G01 X5", Some(Stopped)),
        ("G01 X5 Y5 Z-350", Some(Stopped)),
        ("G01 X5000", Some(Stopped)),
        ("G01X5", Some(Stopped)),
        // A question asked with a G or M code waits in the queue like any other code.
        ("G93", Some(Stopped)),
        // Text commands that are neither a question nor an emergency command.
        ("Disconnect", Some(Stopped)),
        ("FEEDBACK:Ok", Some(Stopped)),
        // Unknown to this model.
        ("M999", Some(Stopped)),
        ("Hello", Some(Stopped)),
        ("Emergency:Foo", Some(Stopped)),
        ("emergency:resume", Some(Stopped)),
        // What cannot be sent at all is still told apart.
        ("", Some(InvalidArgument)),
        ("G01 X5 G28", Some(InvalidArgument)),
        ("G1.0 X5", Some(InvalidArgument)),
    ];
    let x3: &[(&str, Option<ErrorCode>)] = &[
        ("ROBOTMODEL", None),
        ("FirmwareVersion", None),
        ("M220 I0", Some(Stopped)),
        ("M07 I0", Some(Stopped)),
        ("M210 F100 A1000 J10000 S0 E0", Some(Stopped)),
        ("M85", Some(Stopped)),
    ];
    let x2: &[(&str, Option<ErrorCode>)] = &[
        ("IP", None),
        ("M105", Some(Stopped)),
        ("M203 S100", Some(Stopped)),
        ("M204 A1000", Some(Stopped)),
    ];
    for (profile, position) in ROBOTS {
        let own = if profile == "delta-x-3" { x3 } else { x2 };
        let free = homed(profile, position);
        let rig = stopped(profile, position);
        for (line, expected) in common.iter().chain(own) {
            assert_eq!(refusal(&rig, line), *expected, "{profile}: `{line}`");
            if expected.is_none() {
                // The latch changes whether a line goes out, not how.
                assert_eq!(rig.raw(line), free.raw(line), "{profile}: `{line}`");
            }
        }
        // The refusal tells the operator what to do.
        let error = rig.raw("G01 X5").unwrap_err();
        assert!(
            error.message.contains("stopped") && error.message.contains("Home"),
            "{profile}: {}",
            error.message
        );
        // The gate is not a safety setting: it holds with every setting switched off.
        let mut loose = stopped(profile, position);
        loose.safety.require_home = false;
        loose.safety.cautious_motion = false;
        for line in ["G90", "M03", "G01 X5", "G28"] {
            assert_eq!(refusal(&loose, line), Some(Stopped), "{profile}: `{line}`");
        }
    }
}

#[test]
fn typed_actions_pass_the_same_gate() {
    for (profile, position) in ROBOTS {
        let rig = stopped(profile, position);
        let refused = [
            jog(X, 1.0),
            jog(Z, -5.0),
            move_to(&[(Z, -350.0)]),
            move_by(&[(Z, -1.0)]),
            DeviceAction::SetMotion {
                motion: motion(Some(200.0), None, None, None, None),
            },
            DeviceAction::SetEndEffector {
                on: true,
                value: None,
            },
            DeviceAction::SetEndEffector {
                on: false,
                value: None,
            },
            DeviceAction::SelectEndEffector {
                kind: EndEffectorKind::Gripper,
            },
            DeviceAction::SetMotors { enabled: false },
        ];
        for action in &refused {
            assert_eq!(
                rig.refusal(action),
                ErrorCode::Stopped,
                "{profile} {action:?}"
            );
        }
        if profile == "delta-x-3" {
            let io = [
                DeviceAction::ReadInputs,
                DeviceAction::SetOutput {
                    index: 0,
                    analog: false,
                    value: 1.0,
                },
            ];
            for action in &io {
                assert_eq!(
                    rig.refusal(action),
                    ErrorCode::Stopped,
                    "{profile} {action:?}"
                );
            }
        }
        // The position is still asked for.
        assert_eq!(
            rig.lines(&DeviceAction::QueryPosition),
            ["Position"],
            "{profile}"
        );
        assert!(rig.sent.is_empty(), "{profile}: nothing was written");
    }
}

#[test]
fn home_is_the_way_out_of_a_stop() {
    for (profile, position) in ROBOTS {
        let free = Rig::new(profile);
        let mut rig = stopped(profile, position);
        // Home is accepted as a whole: its first line resumes the firmware, so the rest
        // passes the gate. It is the Home of a robot that is not stopped, with the resume
        // in front where that one leaves it out (Delta X 2: a robot that is not stopped
        // has nothing to leave, and older firmware does not know the line).
        let lines = rig.encode(&DeviceAction::Home).expect("Home while stopped");
        let mut expected = free.encode(&DeviceAction::Home).expect("Home");
        if profile == "delta-x-2" {
            assert_ne!(expected[0].line, "Emergency:Resume");
            expected.insert(0, lines[0].clone());
        }
        assert_eq!(lines, expected, "{profile}");
        assert_eq!(lines[0].line, "Emergency:Resume", "{profile}");
        assert_eq!(lines[1].line, "G28", "{profile}");
        assert_eq!(lines[1].class, CommandClass::Motion, "{profile}");
        assert_eq!(lines[2].line, "G90", "{profile}");
        assert_eq!(lines.last().unwrap().line, "Position", "{profile}");
        // Until the resume is answered nothing else may go out: the same lines typed by
        // hand are still refused.
        assert_eq!(refusal(&rig, "G28"), Some(ErrorCode::Stopped), "{profile}");

        let written = rig.home(position);
        assert_eq!(written.len(), lines.len(), "{profile}");
        let robot = rig.robot();
        assert!(!robot.stopped, "{profile}");
        assert_eq!(robot.homed, HomeState::Homed, "{profile}");
        assert!(robot.absolute && robot.position_trusted, "{profile}");
        // The session is set up again: the cautious motion values are in effect (Delta X 3)
        // or go with the next move (Delta X 2, whose Home is short).
        if profile == "delta-x-3" {
            assert_eq!(robot.motion.feed, Some(100.0), "{profile}");
            assert_eq!(robot.motion.accel, Some(1000.0), "{profile}");
        } else {
            let next = rig.lines(&move_to(&[(Z, -350.0)]));
            assert_eq!(next[..2], ["M204 A1000", "M205 S20"], "{profile}");
        }

        // And the robot moves again.
        assert_eq!(refusal(&rig, "G01 Z-350"), None, "{profile}");
        // G91, the move, G90; the Delta X 2 also sends its cautious motion first.
        let count = if profile == "delta-x-3" { 3 } else { 5 };
        let oks: Vec<&[&str]> = vec![&["Ok"]; count];
        assert_eq!(rig.act(&jog(Z, -5.0), &oks).len(), count, "{profile}");
    }
}

#[test]
fn a_home_that_does_not_get_its_resume_leaves_the_robot_stopped() {
    for (profile, position) in ROBOTS {
        let mut rig = stopped(profile, position);
        let lines = rig.encode(&DeviceAction::Home).unwrap();
        // The runtime stops at the first line that does not complete.
        assert_eq!(rig.exchange(&lines[0], &[]).1, End::Pending, "{profile}");
        rig.protocol
            .on_complete(&mut rig.state, &lines[0].line, false);
        rig.protocol.on_uncertain(&mut rig.state);
        assert_latched(&rig, profile);
        assert_eq!(refusal(&rig, "G28"), Some(ErrorCode::Stopped), "{profile}");
    }
}

// ───────────────────────────── Connecting ─────────────────────────────

/// Connecting must work on a stopped robot and must never resume it, so every line of
/// `on_connect` is a question, and on a robot one the firmware answers in its software stop.
#[test]
fn connecting_only_asks() {
    let registry = registry();
    let narrow = DeviceOptions {
        end_effector: EndEffectorKind::Gripper,
        safe_z: Some(-320.0),
        ..DeviceOptions::default()
    };
    let mut robots = 0;
    for (profile, _) in LINE_LIMITS {
        let protocol = registry.get(profile).unwrap();
        let robot = protocol.info().kind == DeviceKind::Robot;
        robots += usize::from(robot);
        // A state with the latch set, to ask the gate about each line.
        let mut latched = protocol.initial_state();
        if let Some(state) = latched.robot.as_mut() {
            state.stopped = true;
        }
        for require_home in [true, false] {
            for cautious_motion in [true, false] {
                for options in [DeviceOptions::default(), narrow.clone()] {
                    let safety = SafetySettings {
                        require_home,
                        cautious_motion,
                        ..SafetySettings::default()
                    };
                    let lines = protocol.on_connect(&safety, &options);
                    let context = format!("{profile} cautious={cautious_motion}");
                    for out in &lines {
                        assert_eq!(out.class, CommandClass::Query, "{context}: `{}`", out.line);
                    }
                    if !robot {
                        continue;
                    }
                    // Delta X S has no state question (and no safe position question):
                    // connecting sends nothing at all.
                    // Elbot asks its drives' state (M463), which it answers at once, also
                    // while stopped.
                    let first = if profile.starts_with("delta-x-s-") {
                        None
                    } else if profile == "elbot" {
                        Some("M463")
                    } else {
                        Some("DeltaState")
                    };
                    assert_eq!(
                        lines.first().map(|out| out.line.as_str()),
                        first,
                        "{context}: the first question is whether the robot is stopped"
                    );
                    for out in &lines {
                        let context = format!("{context}: `{}`", out.line);
                        assert_ne!(out.completion, Completion::Immediate, "{context}");
                        let mut head = out.line.chars();
                        let code = matches!(head.next(), Some('G' | 'M'))
                            && head.next().is_some_and(|c| c.is_ascii_digit());
                        let answered_at_once = profile == "elbot" && out.line == "M463";
                        assert!(
                            !code || answered_at_once,
                            "{context}: a G or M code waits in the queue of a stopped robot"
                        );
                        assert!(!out.line.starts_with("Emergency:"), "{context}");
                        // A stopped robot is sent exactly the same line.
                        let ctx = EncodeCtx {
                            state: &latched,
                            safety: &safety,
                            options: &options,
                            origin: &CommandOrigin::System,
                            now_s: 0.0,
                            baud: None,
                        };
                        assert_eq!(
                            protocol.prepare_raw(&out.line, &ctx).as_ref(),
                            Ok(out),
                            "{context}"
                        );
                    }
                }
            }
        }
    }
    assert_eq!(robots, 6, "every robot profile is covered");
}

/// Delta X 2 firmware before February 2024 has no software stop and ignores every
/// `Emergency:` line (a real robot, 2026-12-03). Home still starts with `Emergency:Resume`,
/// so on a Delta X 2 that line may go unanswered: the runtime then calls `on_unanswered`.
#[test]
fn a_delta_x_2_that_ignores_resume_is_marked_and_unlatched() {
    let mut rig = stopped("delta-x-2", "X0 Y0 Z-300");
    let home = rig.encode(&DeviceAction::Home).expect("home");
    assert_eq!(home[0].line, "Emergency:Resume");
    assert_eq!(home[0].completion, Completion::Optional);
    assert_eq!(home[0].timeout_ms, 500);
    assert!(home[1..]
        .iter()
        .all(|out| out.completion != Completion::Optional));

    let (_, end) = rig.exchange(&home[0], &[]);
    assert_eq!(end, End::Pending);
    rig.protocol.on_unanswered(&mut rig.state, &home[0].line);
    assert!(rig.robot().stop_ignored);
    assert!(!rig.robot().stopped);

    // Updated firmware answers, and the mark goes away.
    let (classes, end) = rig.exchange(&home[0], &["Delta:Resume"]);
    assert_eq!(classes, [LineClass::Data { done: true }]);
    assert_eq!(end, End::Ok);
    assert!(!rig.robot().stop_ignored);

    // Silence means nothing for any other line, and the Delta X 3 always answers.
    rig.protocol.on_unanswered(&mut rig.state, "Position");
    assert!(!rig.robot().stop_ignored);
    let x3 = Rig::connected_robot("delta-x-3", "0.00,0.00,-360.00");
    let home = x3.encode(&DeviceAction::Home).expect("home");
    assert!(home
        .iter()
        .all(|out| out.completion != Completion::Optional));
}
