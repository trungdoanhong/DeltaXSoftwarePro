//! Delta X S V5 (`delta-x-s-d400`, `-d600`, `-d800`): what the actions become on the wire,
//! how replies complete them, and the safety gates. The expected lines are the examples of
//! `docs/reference/devices/robot-xs-v5.md` wherever the page gives one.

mod common;

use common::{jog, motion, move_by, move_to, move_with, End, Rig};
use deltax_contract::{
    Axis, CommandClass, Completion, DeviceAction, EndEffectorKind, ErrorCode, HomeState, LineClass,
    MotionParams,
};
use Axis::{U, V, W, X, Y, Z};
use ErrorCode::{NotHomed, OutOfWorkspace};

const SIZES: [&str; 3] = ["delta-x-s-d400", "delta-x-s-d600", "delta-x-s-d800"];

/// A Delta X S D800 after home, standing at Z-750.
fn d800() -> Rig {
    Rig::homed_robot("delta-x-s-d800", "0.00,0.00,-750.00")
}

fn output(index: u8, analog: bool, value: f64) -> DeviceAction {
    DeviceAction::SetOutput {
        index,
        analog,
        value,
    }
}

fn tool(on: bool) -> DeviceAction {
    DeviceAction::SetEndEffector { on, value: None }
}

fn set_motion(motion: MotionParams) -> DeviceAction {
    DeviceAction::SetMotion { motion }
}

fn check_lines(rig: &Rig, cases: &[(DeviceAction, &[&str])]) {
    for (action, expected) in cases {
        assert_eq!(rig.lines(action), *expected, "{action:?}");
    }
}

#[test]
fn actions_become_the_documented_lines() {
    let rig = d800();
    let cases: Vec<(DeviceAction, &[&str])> = vec![
        // The V5 recovery order of the guide, with the session's motion setup before the
        // position is read.
        (
            DeviceAction::Home,
            &[
                "Robot:QueueClear",
                "Emergency:Resume",
                "G28",
                "G90",
                "M210 F100 A1000 J10000 S0 E0",
                "Position",
            ],
        ),
        (jog(X, 5.0), &["G91", "G01 X5", "G90"]),
        (jog(W, 10.0), &["G91", "G01 W10", "G90"]),
        (jog(V, -2.5), &["G91", "G01 V-2.5", "G90"]),
        // The first-move test of the guide, word for word.
        (
            move_with(
                &[(X, 0.0), (Y, 0.0), (Z, -750.0)],
                motion(
                    Some(100.0),
                    Some(1000.0),
                    Some(10000.0),
                    Some(0.0),
                    Some(0.0),
                ),
            ),
            &["G01 X0 Y0 Z-750 F100 A1000 J10000 S0 E0"],
        ),
        (
            move_to(&[(X, 10.1234), (Y, -20.0), (Z, -800.5)]),
            &["G01 X10.123 Y-20 Z-800.5"],
        ),
        (
            move_to(&[(W, 90.0), (U, 45.0), (V, 5.0)]),
            &["G01 W90 U45 V5"],
        ),
        (
            move_by(&[(X, 1.0), (Y, -1.0)]),
            &["G91", "G01 X1 Y-1", "G90"],
        ),
        // No margin under the feed for the begin and end speeds on this model. A move at its
        // own speed sets the working speed back right after it.
        (
            move_with(
                &[(Z, -800.0)],
                motion(Some(200.0), None, None, Some(50.0), Some(60.0)),
            ),
            &["G01 Z-800 F200 S50 E60", "M210 F100 S0 E0"],
        ),
        // A line that would pass 79 characters is sent as settings plus move.
        (
            move_with(
                &[
                    (X, -100.123),
                    (Y, -100.123),
                    (Z, -800.123),
                    (W, 359.999),
                    (U, 359.999),
                ],
                motion(
                    Some(3000.0),
                    Some(50000.0),
                    Some(1_200_000.0),
                    Some(40.0),
                    Some(40.0),
                ),
            ),
            &[
                "M210 F3000 A50000 J1200000 S40 E40",
                "G01 X-100.123 Y-100.123 Z-800.123 W359.999 U359.999",
                "M210 F100 A1000 J10000 S0 E0",
            ],
        ),
        // The M210 example of the G-code page.
        (
            set_motion(motion(
                Some(2000.0),
                Some(4000.0),
                Some(800_000.0),
                Some(30.0),
                Some(30.0),
            )),
            &["M210 F2000 A4000 J800000 S30 E30"],
        ),
        (
            set_motion(motion(None, None, Some(1_200_000.0), None, None)),
            &["M210 J1200000"],
        ),
        // Outputs: W is always written; off is M05.
        (output(0, false, 1.0), &["M03 D0 W1"]),
        (output(7, false, 1.0), &["M03 D7 W1"]),
        (output(2, false, 0.0), &["M05 D2"]),
        (output(3, true, 128.0), &["M03 P3 W128"]),
        (output(0, true, 0.0), &["M03 P0 W0"]),
        // The vacuum sits on output 0 [assumed].
        (tool(true), &["M03 D0 W1"]),
        (tool(false), &["M05 D0"]),
        (DeviceAction::ReadInputs, &["M07 I0 I1 I2 I3", "M07 A0 A1"]),
        (DeviceAction::SetMotors { enabled: false }, &["M84"]),
        (DeviceAction::QueryPosition, &["Position"]),
    ];
    check_lines(&rig, &cases);
}

#[test]
fn every_size_homes_the_same_way() {
    for id in SIZES {
        for (cautious, motion_line) in [(true, "M210 F100 A1000 J10000 S0 E0"), (false, "M220 I0")]
        {
            let mut rig = Rig::new(id);
            rig.safety.cautious_motion = cautious;
            // Connecting only asks, and there is nothing safe to ask.
            assert!(rig
                .protocol
                .on_connect(&rig.safety, &rig.options)
                .is_empty());
            let expected = [
                "Robot:QueueClear",
                "Emergency:Resume",
                "G28",
                "G90",
                motion_line,
                "Position",
            ];
            assert_eq!(rig.lines(&DeviceAction::Home), expected, "{id} {cautious}");
            let position = "0.00,0.00,-700.00";
            assert_eq!(rig.home(position), expected, "{id} {cautious}");
            let robot = rig.robot();
            assert_eq!(robot.homed, HomeState::Homed, "{id}");
            assert!(robot.absolute && robot.position_trusted, "{id}");
            assert_eq!(robot.position.map(|p| p.z), Some(-700.0), "{id}");
            let feed = if cautious { 100.0 } else { 1500.0 };
            assert_eq!(robot.motion.feed, Some(feed), "{id} {cautious}");
        }
    }
}

#[test]
fn clearing_the_queue_requires_an_ack_on_both_dialects() {
    for line in ["Robot:QueueClear", "Queue:Clear"] {
        let mut rig = Rig::new("delta-x-s-d400");
        let out = rig.raw(line).unwrap();
        assert_eq!(out.completion, Completion::Ack);
        assert_eq!(out.class, CommandClass::Change);
        assert_eq!(rig.exchange(&out, &[]).1, End::Pending);
        assert_eq!(rig.exchange(&out, &["Position:0,0,-750"]).1, End::Pending);
        assert_eq!(rig.exchange(&out, &["Ok"]).1, End::Ok);
    }
}

#[test]
fn a_stopped_robot_lets_only_the_recovery_through() {
    let mut rig = d800();
    let stop = rig.protocol.stop_lines();
    let lines: Vec<&str> = stop.iter().map(|o| o.line.as_str()).collect();
    assert_eq!(lines, ["Emergency:Stop"]);
    let (_, end) = rig.exchange(&stop[0], &["Delta:Stop"]);
    assert_eq!(end, End::Ok);
    // Stopped: moves, outputs and G-code queries wait for Home.
    assert!(rig.encode(&move_to(&[(Z, -800.0)])).is_err());
    assert!(rig.raw("G93").is_err());
    assert!(rig.raw("M03 D0 W1").is_err());
    // The queue clear and the emergency lines pass, so Home can run.
    assert!(rig.raw("Robot:QueueClear").is_ok());
    assert!(rig.raw("Emergency:Resume").is_ok());
    assert!(rig.raw("IsDelta").is_ok());
    rig.home("0.00,0.00,-718.00");
    assert_eq!(rig.robot().homed, HomeState::Homed);
    assert!(rig.encode(&move_to(&[(Z, -800.0)])).is_ok());
}

#[test]
fn moves_stay_inside_the_working_volume_of_each_size() {
    // (profile, a Z inside, a Z below, a Z above, radius)
    let table = [
        ("delta-x-s-d400", -700.0, -752.0, -567.0, 160.0),
        ("delta-x-s-d600", -800.0, -830.0, -617.0, 220.0),
        ("delta-x-s-d800", -900.0, -969.0, -727.0, 320.0),
    ];
    for (id, inside, below, above, radius) in table {
        let rig = Rig::homed_robot(id, &format!("0.00,0.00,{inside:.2}"));
        assert!(rig.encode(&move_to(&[(Z, inside)])).is_ok(), "{id}");
        assert_eq!(rig.refusal(&move_to(&[(Z, below)])), OutOfWorkspace, "{id}");
        assert_eq!(rig.refusal(&move_to(&[(Z, above)])), OutOfWorkspace, "{id}");
        assert!(
            rig.encode(&move_to(&[(X, radius - 1.0), (Z, inside)]))
                .is_ok(),
            "{id}"
        );
        assert_eq!(
            rig.refusal(&move_to(&[(X, radius + 1.0), (Z, inside)])),
            OutOfWorkspace,
            "{id}"
        );
        assert_eq!(
            rig.raw(&format!("G01 Z{below}")).unwrap_err().code,
            OutOfWorkspace,
            "{id}"
        );
    }
    // Before homing nothing moves.
    let rig = Rig::new("delta-x-s-d800");
    assert_eq!(rig.refusal(&move_to(&[(Z, -800.0)])), NotHomed);
    assert_eq!(rig.raw("G01 Z-800").unwrap_err().code, NotHomed);
}

#[test]
fn raw_lines_complete_as_the_page_describes() {
    let mut rig = d800();
    // Arcs: G2 clockwise, G3 counter-clockwise on V5; J is the centre offset, not jerk.
    for line in ["G02 X0 Y-50 I-50 J0 F200", "G03 X50 Y0 I0 J50 F200"] {
        let out = rig.raw(line).unwrap();
        assert_eq!(out.class, CommandClass::Motion, "{line}");
        assert_eq!(out.completion, Completion::Ack, "{line}");
    }
    // Jerk is set with M203 J.
    let (_, end) = rig.send("M203 J1200000", &["Ok"]);
    assert_eq!(end, End::Ok);
    assert_eq!(rig.robot().motion.jerk, Some(1_200_000.0));
    // Site: the required word missing.
    let (_, end) = rig.send("M203", &["Unknown:Gcode wrong!"]);
    assert_eq!(end, End::Failed("Unknown:Gcode wrong!".into()));

    // A modern Position reply includes signs, leading zeroes and the wrist.
    let (classes, end) = rig.send("Position", &["+000.00,+000.00,-750.00,+090.00"]);
    assert_eq!(end, End::Ok);
    assert_eq!(classes, [LineClass::Data { done: true }]);
    let position = rig.robot().position.unwrap();
    assert_eq!((position.z, position.w), (-750.0, Some(90.0)));
    // Raw G93 on older firmware can report uncorrected Z without the wrist.
    assert_eq!(rig.send("G93", &["0,0,-550"]).1, End::Ok);
    assert_eq!(rig.robot().position, Some(position));

    // M03 D W0 switches the output off; the vacuum follows output 0.
    rig.send("M03 D0 W1", &["Ok"]);
    assert!(rig.robot().end_effector.on);
    rig.send("M03 D0 W0", &["Ok"]);
    assert!(!rig.robot().end_effector.on);
    rig.send("M03 D1 W1", &["Ok"]);
    assert!(!rig.robot().end_effector.on);
    let output = |rig: &Rig, index: u8| {
        rig.robot()
            .outputs
            .iter()
            .find(|p| p.index == index && !p.analog)
            .and_then(|p| p.value)
    };
    assert_eq!(output(&rig, 0), Some(0.0));
    assert_eq!(output(&rig, 1), Some(1.0));
    // A bare M05 selects nothing on this robot, so it changes nothing the app tracks.
    rig.send("M03 D0 W1", &["Ok"]);
    let (_, end) = rig.send("M05", &["Unknown:Gcode wrong!"]);
    assert!(matches!(end, End::Failed(_)));
    assert!(rig.robot().end_effector.on);

    // M07 answers one line per input; the last one completes it.
    let (classes, end) = rig.send("M07 I0 I3 A1", &["I0 V1", "I3 V0", "A1 V2478"]);
    assert_eq!(end, End::Ok);
    assert_eq!(
        classes,
        [
            LineClass::Data { done: false },
            LineClass::Data { done: false },
            LineClass::Data { done: true }
        ]
    );

    // Emergency:Resume is answered Delta:Resume.
    let (_, end) = rig.send("Emergency:Resume", &["Delta:Resume"]);
    assert_eq!(end, End::Ok);
}

#[test]
fn the_vacuum_is_the_only_tool() {
    let rig = d800();
    assert_eq!(
        rig.encode(&DeviceAction::SelectEndEffector {
            kind: EndEffectorKind::Gripper
        })
        .unwrap_err()
        .code,
        ErrorCode::Unsupported
    );
    assert!(rig
        .encode(&DeviceAction::SetMotors { enabled: true })
        .is_err());
}
