//! What each typed action becomes on the wire, per protocol family, and how raw lines are
//! classified and gated. The expected lines are the examples of
//! `docs/reference/devices/*.md` wherever the documents give one.

mod common;

use common::{jog, motion, move_by, move_to, move_with, registry, End, Rig};
use deltax_contract::{
    Axis, CommandClass, Completion, ConveyorMode, DeviceAction, EndEffectorKind, ErrorCode,
    HomeState, MotionParams, PositionTarget, ProfileSource, SafetySettings, Workspace,
};
use Axis::{U, V, W, X, Y, Z};
use CommandClass::{Change, Motion, Query};
use Completion::{Ack, Immediate, Optional, Reply};
use ErrorCode::{InvalidArgument, NotHomed, OutOfWorkspace, Unsupported};

/// A Delta X 3 after connect and home, standing at the centre of its working height.
fn x3() -> Rig {
    Rig::homed_robot("delta-x-3", "0.00,0.00,-360.00")
}

/// A Delta X 2 after connect and home.
/// A homed Delta X 2 that has made its first move: the cautious acceleration and edge speed
/// (which its Home does not send) are known, so the lines below show only what each action
/// adds. `the_first_move_of_a_delta_x_2_carries_the_cautious_motion` covers that first move.
fn x2() -> Rig {
    let mut rig = Rig::homed_robot("delta-x-2", "X0 Y0 Z-300");
    assert_eq!(rig.send("M204 A1000", &["Ok"]).1, End::Ok);
    assert_eq!(rig.send("M205 S20", &["Ok"]).1, End::Ok);
    rig
}

#[test]
fn the_first_move_of_a_delta_x_2_carries_the_cautious_motion() {
    let mut rig = Rig::homed_robot("delta-x-2", "X0 Y0 Z-300");
    let first = move_to(&[(X, 0.0), (Y, 0.0), (Z, -350.0)]);
    let lines = rig.encode(&first).expect("first move");
    let text: Vec<&str> = lines.iter().map(|out| out.line.as_str()).collect();
    assert_eq!(text, ["M204 A1000", "M205 S20", "G01 X0 Y0 Z-350 F100"]);
    for out in &lines {
        assert_eq!(rig.exchange(out, &["Ok"]).1, End::Ok, "{}", out.line);
    }
    // Known from then on.
    assert_eq!(rig.lines(&first), ["G01 X0 Y0 Z-350 F100"]);
    // Without cautious motion nothing is added: the robot keeps its own values.
    let mut rig = Rig::homed_robot("delta-x-2", "X0 Y0 Z-300");
    rig.safety.cautious_motion = false;
    assert_eq!(rig.lines(&first), ["G01 X0 Y0 Z-350"]);
}

fn feed(value: f64) -> MotionParams {
    motion(Some(value), None, None, None, None)
}

fn tool(on: bool, value: Option<f64>) -> DeviceAction {
    DeviceAction::SetEndEffector { on, value }
}

fn select(kind: EndEffectorKind) -> DeviceAction {
    DeviceAction::SelectEndEffector { kind }
}

fn output(index: u8, analog: bool, value: f64) -> DeviceAction {
    DeviceAction::SetOutput {
        index,
        analog,
        value,
    }
}

fn set_motion(motion: MotionParams) -> DeviceAction {
    DeviceAction::SetMotion { motion }
}

fn run(speed: f64) -> DeviceAction {
    DeviceAction::ConveyorRun { speed }
}

fn belt_to(position: f64, speed: Option<f64>) -> DeviceAction {
    DeviceAction::ConveyorMoveTo { position, speed }
}

fn mode(mode: ConveyorMode) -> DeviceAction {
    DeviceAction::ConveyorSetMode { mode }
}

fn slide(position: f64, speed: Option<f64>, accel: Option<f64>) -> DeviceAction {
    DeviceAction::SliderMoveTo {
        position,
        speed,
        accel,
    }
}

fn check_lines(rig: &Rig, cases: &[(DeviceAction, &[&str])]) {
    for (action, expected) in cases {
        assert_eq!(rig.lines(action), *expected, "{action:?}");
    }
}

fn check_refusals(rig: &Rig, cases: &[(DeviceAction, ErrorCode)]) {
    for (action, code) in cases {
        assert_eq!(rig.refusal(action), *code, "{action:?}");
    }
}

/// Actions that belong to other kinds of device.
fn foreign(kind: &str) -> Vec<DeviceAction> {
    let robot = vec![
        DeviceAction::Home,
        jog(X, 1.0),
        move_to(&[(X, 0.0)]),
        set_motion(feed(100.0)),
        tool(true, None),
        select(EndEffectorKind::Vacuum),
        output(0, false, 1.0),
        DeviceAction::ReadInputs,
        DeviceAction::SetMotors { enabled: false },
        DeviceAction::QueryPosition,
    ];
    let conveyor = vec![mode(ConveyorMode::Velocity), run(10.0), belt_to(10.0, None)];
    let encoder = vec![
        DeviceAction::EncoderRead,
        DeviceAction::EncoderReset,
        DeviceAction::EncoderAutoReport { interval_ms: 100 },
    ];
    let slider = vec![
        DeviceAction::SliderHome,
        slide(10.0, None, None),
        DeviceAction::SliderRelease,
    ];
    let groups = match kind {
        "robot" => vec![conveyor, encoder, slider],
        // The conveyor board has an encoder input of its own.
        "conveyor" => vec![robot, slider],
        "encoder" => vec![robot, conveyor, slider],
        "slider" => vec![robot, conveyor, encoder],
        _ => vec![robot, conveyor, encoder, slider],
    };
    groups.into_iter().flatten().collect()
}

// ───────────────────────────── Delta X 3 ─────────────────────────────

#[test]
fn delta_x3_actions_become_the_documented_lines() {
    let rig = x3();
    let cases: Vec<(DeviceAction, &[&str])> = vec![
        // The recovery order of the maker's guide, with the motion setup of the session
        // before the position is read.
        (
            DeviceAction::Home,
            &[
                "Emergency:Resume",
                "G28",
                "G90",
                "M210 F100 A1000 J10000 S0 E0",
                "Position",
            ],
        ),
        (jog(X, 5.0), &["G91", "G01 X5", "G90"]),
        (
            DeviceAction::Jog {
                axis: Z,
                distance: -0.5,
                feed: Some(50.0),
            },
            // The working speed goes back after a jog at its own speed.
            &["G91", "G01 Z-0.5 F50", "G90", "M210 F100"],
        ),
        (jog(W, 10.0), &["G91", "G01 W10", "G90"]),
        (jog(U, -2.5), &["G91", "G01 U-2.5", "G90"]),
        // The first-move test of the guide, word for word.
        (
            move_with(
                &[(X, 0.0), (Y, 0.0), (Z, -360.0)],
                motion(
                    Some(100.0),
                    Some(1000.0),
                    Some(10000.0),
                    Some(0.0),
                    Some(0.0),
                ),
            ),
            &["G01 X0 Y0 Z-360 F100 A1000 J10000 S0 E0"],
        ),
        // Coordinates are rounded to 0.001 mm.
        (
            move_to(&[(X, 10.1234), (Y, -20.0), (Z, -350.5)]),
            &["G01 X10.123 Y-20 Z-350.5"],
        ),
        (move_to(&[(Z, -0.0004 - 360.0)]), &["G01 Z-360"]),
        (move_to(&[(W, 90.0), (U, 45.0)]), &["G01 W90 U45"]),
        (
            move_by(&[(X, 1.0), (Y, -1.0)]),
            &["G91", "G01 X1 Y-1", "G90"],
        ),
        (move_by(&[(W, 5.0)]), &["G91", "G01 W5", "G90"]),
        // Motion words are whole numbers on this firmware.
        (
            move_with(
                &[(Z, -350.0)],
                motion(Some(150.4), Some(1200.6), None, None, None),
            ),
            &["G01 Z-350 F150 A1201", "M210 F100 A1000"],
        ),
        // Start and end speed stay 2 mm/s below the feed of the line...
        (
            move_with(
                &[(Z, -350.0)],
                motion(Some(200.0), None, None, Some(500.0), Some(500.0)),
            ),
            &["G01 Z-350 F200 S198 E198", "M210 F100 S0 E0"],
        ),
        // ...or below the feed in effect (F100 after the cautious connect).
        (
            move_with(&[(Z, -350.0)], motion(None, None, None, Some(500.0), None)),
            &["G01 Z-350 S98", "M210 S0"],
        ),
        // A line that would pass 79 characters is sent as settings plus move.
        (
            move_with(
                &[
                    (X, -100.123),
                    (Y, -100.123),
                    (Z, -400.123),
                    (W, 359.999),
                    (U, 359.999),
                ],
                motion(
                    Some(20000.0),
                    Some(50000.0),
                    Some(10_000_000.0),
                    Some(20000.0),
                    Some(20000.0),
                ),
            ),
            &[
                "M210 F20000 A50000 J10000000 S19998 E19998",
                "G01 X-100.123 Y-100.123 Z-400.123 W359.999 U359.999",
                "M210 F100 A1000 J10000 S0 E0",
            ],
        ),
        // The M210 example of the G-code page.
        (
            set_motion(motion(
                Some(1500.0),
                Some(15000.0),
                Some(550_000.0),
                Some(50.0),
                Some(50.0),
            )),
            &["M210 F1500 A15000 J550000 S50 E50"],
        ),
        (set_motion(feed(1500.4)), &["M210 F1500"]),
        (
            set_motion(motion(None, Some(15000.0), None, None, None)),
            &["M210 A15000"],
        ),
        // The app does not know which tool the firmware has selected: it says so first.
        (tool(true, None), &["M360 E0", "M03 D4"]),
        (tool(false, None), &["M360 E0", "M05"]),
        (select(EndEffectorKind::Vacuum), &["M360 E0"]),
        (select(EndEffectorKind::Gripper), &["M360 E1"]),
        (select(EndEffectorKind::Pen), &["M360 E2"]),
        (output(0, false, 1.0), &["M03 D0"]),
        (output(2, false, 1.0), &["M03 D2"]),
        (output(2, false, 0.0), &["M05 D2"]),
        (output(1, true, 128.0), &["M03 P1 W128"]),
        (output(0, true, 0.0), &["M03 P0 W0"]),
        (output(0, true, 255.0), &["M03 P0 W255"]),
        (DeviceAction::ReadInputs, &["M07 I0 I1 I2 I3", "M07 A0 A1"]),
        (DeviceAction::SetMotors { enabled: true }, &["M85"]),
        (DeviceAction::SetMotors { enabled: false }, &["M84"]),
        (DeviceAction::QueryPosition, &["Position"]),
    ];
    check_lines(&rig, &cases);
}

#[test]
fn delta_x3_tool_lines_follow_the_selected_tool() {
    // The device option names the tool when the robot has not been told yet.
    let mut rig = x3();
    rig.options.end_effector = EndEffectorKind::Gripper;
    check_lines(
        &rig,
        &[
            (tool(true, None), &["M360 E1", "M03 S100"]),
            (tool(true, Some(40.0)), &["M360 E1", "M03 S40"]),
            (tool(false, None), &["M360 E1", "M05"]),
        ],
    );
    check_refusals(&rig, &[(tool(true, Some(150.0)), InvalidArgument)]);

    // Once selected, the select line is not repeated.
    rig.act(&select(EndEffectorKind::Gripper), &[&["Ok"]]);
    assert_eq!(rig.robot().end_effector.kind, EndEffectorKind::Gripper);
    check_lines(
        &rig,
        &[
            (tool(true, None), &["M03 S100"]),
            (tool(true, Some(0.0)), &["M03 S0"]),
            (tool(true, Some(25.6)), &["M03 S26"]),
            (tool(false, None), &["M05"]),
        ],
    );
    check_refusals(
        &rig,
        &[
            (tool(true, Some(-1.0)), InvalidArgument),
            (tool(true, Some(100.5)), InvalidArgument),
            (tool(true, Some(f64::NAN)), InvalidArgument),
        ],
    );

    // The selected tool wins over the option.
    rig.act(&select(EndEffectorKind::Vacuum), &[&["Ok"]]);
    check_lines(
        &rig,
        &[
            (tool(true, None), &["M03 D4"]),
            (tool(false, None), &["M05"]),
        ],
    );
    // A vacuum has no level.
    check_refusals(&rig, &[(tool(true, Some(50.0)), InvalidArgument)]);

    // Pen mode has nothing to switch.
    rig.act(&select(EndEffectorKind::Pen), &[&["Ok"]]);
    check_refusals(
        &rig,
        &[
            (tool(true, None), Unsupported),
            (tool(false, None), Unsupported),
        ],
    );
}

#[test]
fn delta_x3_refuses_what_the_model_cannot_do() {
    let rig = x3();
    let mut cases = vec![
        // Outside the cylinder of the profile.
        (move_to(&[(X, 200.0)]), OutOfWorkspace),
        (move_to(&[(X, 121.0), (Y, 121.0)]), OutOfWorkspace),
        (move_to(&[(Z, -200.0)]), OutOfWorkspace),
        (move_to(&[(Z, -600.0)]), OutOfWorkspace),
        (move_to(&[(W, 400.0)]), OutOfWorkspace),
        (move_to(&[(U, -1.0)]), OutOfWorkspace),
        (jog(X, 400.0), OutOfWorkspace),
        (move_by(&[(Z, -200.0)]), OutOfWorkspace),
        // Inside the cylinder, but the arms are too short to get there.
        (
            move_to(&[(X, 160.0), (Y, 0.0), (Z, -518.0)]),
            OutOfWorkspace,
        ),
        (move_to(&[(V, 10.0)]), Unsupported),
        (jog(V, 1.0), Unsupported),
        (
            DeviceAction::MoveTo {
                target: PositionTarget::default(),
                relative: false,
                motion: None,
            },
            InvalidArgument,
        ),
        (move_to(&[(X, f64::NAN)]), InvalidArgument),
        (move_to(&[(Z, f64::NEG_INFINITY)]), InvalidArgument),
        (jog(X, 0.0), InvalidArgument),
        (jog(X, 0.0004), InvalidArgument),
        (jog(X, f64::INFINITY), InvalidArgument),
        // Below the shortest move of the firmware (M361, 0.1 mm).
        (jog(X, 0.05), InvalidArgument),
        (move_by(&[(X, 0.05), (Y, 0.05)]), InvalidArgument),
        (move_by(&[(X, 0.0), (W, 0.0)]), InvalidArgument),
        (
            DeviceAction::Jog {
                axis: X,
                distance: 5.0,
                feed: Some(0.0),
            },
            InvalidArgument,
        ),
        (
            DeviceAction::Jog {
                axis: X,
                distance: 5.0,
                feed: Some(30000.0),
            },
            InvalidArgument,
        ),
        (
            DeviceAction::Jog {
                axis: X,
                distance: 5.0,
                feed: Some(f64::NAN),
            },
            InvalidArgument,
        ),
        (
            move_with(&[(Z, -350.0)], motion(None, Some(-1.0), None, None, None)),
            InvalidArgument,
        ),
        (
            move_with(&[(Z, -350.0)], motion(None, None, Some(2e7), None, None)),
            InvalidArgument,
        ),
        (
            move_with(&[(Z, -350.0)], motion(None, None, None, Some(-5.0), None)),
            InvalidArgument,
        ),
        (set_motion(MotionParams::default()), InvalidArgument),
        (set_motion(feed(20001.0)), InvalidArgument),
        (select(EndEffectorKind::Laser), Unsupported),
        (select(EndEffectorKind::Custom), Unsupported),
        (select(EndEffectorKind::None), InvalidArgument),
        (output(4, false, 1.0), InvalidArgument),
        (output(0, false, 0.5), InvalidArgument),
        (output(0, false, f64::NAN), InvalidArgument),
        (output(0, true, 300.0), InvalidArgument),
        (output(0, true, -1.0), InvalidArgument),
        (output(2, true, 10.0), InvalidArgument),
    ];
    cases.extend(
        foreign("robot")
            .into_iter()
            .map(|action| (action, Unsupported)),
    );
    check_refusals(&rig, &cases);
}

#[test]
fn delta_x3_needs_home_before_it_moves() {
    let mut rig = Rig::new("delta-x-3");
    let moves = [
        jog(X, 5.0),
        jog(W, 5.0),
        move_to(&[(X, 0.0), (Y, 0.0), (Z, -360.0)]),
        move_to(&[(W, 90.0)]),
        move_by(&[(Z, -1.0)]),
    ];
    for action in &moves {
        assert_eq!(rig.refusal(action), NotHomed, "{action:?}");
    }
    // Everything that does not move the arms is available at once; homing always is.
    check_lines(
        &rig,
        &[
            (
                DeviceAction::Home,
                &[
                    "Emergency:Resume",
                    "G28",
                    "G90",
                    "M210 F100 A1000 J10000 S0 E0",
                    "Position",
                ],
            ),
            (set_motion(feed(200.0)), &["M210 F200"]),
            (tool(true, None), &["M360 E0", "M03 D4"]),
            (select(EndEffectorKind::Gripper), &["M360 E1"]),
            (output(1, false, 1.0), &["M03 D1"]),
            (DeviceAction::ReadInputs, &["M07 I0 I1 I2 I3", "M07 A0 A1"]),
            (DeviceAction::SetMotors { enabled: true }, &["M85"]),
            (DeviceAction::QueryPosition, &["Position"]),
        ],
    );

    // The gate is the user's safety setting. Without it the workspace still applies to the
    // axes a line names, even though the position is unknown. Nothing was set up yet (Home
    // does that), so a move brings what it relies on: the coordinate mode and, with
    // cautious motion on, the motion values this session has not set.
    rig.safety.require_home = false;
    check_lines(
        &rig,
        &[
            (
                move_to(&[(X, 10.0)]),
                &["G90", "G01 X10 F100 A1000 J10000 S0 E0"],
            ),
            (
                jog(Z, -5.0),
                &["G91", "G01 Z-5 F100 A1000 J10000 S0 E0", "G90"],
            ),
            (
                DeviceAction::Jog {
                    axis: Z,
                    distance: -5.0,
                    feed: Some(300.0),
                },
                &["G91", "G01 Z-5 F300 A1000 J10000 S0 E0", "G90"],
            ),
            (
                move_with(
                    &[(X, 10.0)],
                    motion(Some(300.0), Some(5000.0), None, Some(20.0), None),
                ),
                &["G90", "G01 X10 F300 A5000 J10000 S20"],
            ),
        ],
    );
    // Once the session knows a value (set or read), it is not repeated.
    rig.send("M210 F200 A2000", &["Ok"]);
    check_lines(
        &rig,
        &[(move_to(&[(X, 10.0)]), &["G90", "G01 X10 J10000 S0 E0"])],
    );
    rig.send("M220 I0", &["F:1500 A:15000 J:550000 S:50 E:50"]);
    check_lines(&rig, &[(move_to(&[(X, 10.0)]), &["G90", "G01 X10"])]);
    // A finished G90 does not make the mode known for good: only Home does.
    rig.send("G90", &["Ok"]);
    check_lines(&rig, &[(move_to(&[(X, 10.0)]), &["G90", "G01 X10"])]);
    // With cautious motion off the robot runs at the values in its controller.
    let mut rig = Rig::new("delta-x-3");
    rig.safety.require_home = false;
    rig.safety.cautious_motion = false;
    check_lines(
        &rig,
        &[
            (move_to(&[(X, 10.0)]), &["G90", "G01 X10"]),
            (jog(Z, -5.0), &["G91", "G01 Z-5", "G90"]),
        ],
    );
    check_refusals(
        &rig,
        &[
            (move_to(&[(X, 200.0)]), OutOfWorkspace),
            (move_to(&[(Z, -100.0)]), OutOfWorkspace),
        ],
    );
}

#[test]
fn a_device_workspace_only_narrows_the_profile() {
    let narrow = Workspace {
        radius: 50.0,
        z_min: -400.0,
        z_max: -370.0,
        w: None,
        u: None,
        v: None,
    };
    // The tool stands at Z-360, 10 mm above the narrowed range.
    let mut rig = x3();
    rig.options.workspace = Some(narrow.clone());
    check_refusals(
        &rig,
        &[
            (move_to(&[(X, 60.0)]), OutOfWorkspace),
            (move_to(&[(X, 40.0), (Y, 40.0)]), OutOfWorkspace),
            (move_to(&[(Z, -355.0)]), OutOfWorkspace),
            (move_to(&[(Z, -360.0)]), OutOfWorkspace),
            (move_to(&[(Z, -410.0)]), OutOfWorkspace),
        ],
    );
    check_lines(
        &rig,
        &[
            (move_to(&[(X, 50.0)]), &["G01 X50"]),
            (move_to(&[(Z, -380.0)]), &["G01 Z-380"]),
            // A move back towards the allowed range is never refused, so the tool is not
            // trapped where homing left it.
            (move_to(&[(Z, -365.0)]), &["G01 Z-365"]),
            // The W and U ranges of the profile still apply.
            (move_to(&[(W, 360.0)]), &["G01 W360"]),
        ],
    );
    check_refusals(&rig, &[(move_to(&[(W, 361.0)]), OutOfWorkspace)]);

    // An option wider than the profile changes nothing.
    rig.options.workspace = Some(Workspace {
        radius: 500.0,
        z_min: -900.0,
        z_max: 0.0,
        ..narrow
    });
    check_refusals(
        &rig,
        &[
            (move_to(&[(X, 200.0)]), OutOfWorkspace),
            (move_to(&[(Z, -600.0)]), OutOfWorkspace),
            (move_to(&[(Z, -200.0)]), OutOfWorkspace),
        ],
    );
    check_lines(&rig, &[(move_to(&[(X, 150.0)]), &["G01 X150"])]);
}

#[test]
fn moves_adapt_to_the_coordinate_mode_of_the_robot() {
    let mut rig = x3();
    // A script left the robot in relative mode.
    assert_eq!(rig.send("G91", &["Ok"]).1, End::Ok);
    assert!(!rig.robot().absolute);
    check_lines(
        &rig,
        &[
            (move_to(&[(Z, -350.0)]), &["G90", "G01 Z-350"]),
            (jog(X, 5.0), &["G01 X5"]),
            (move_by(&[(Y, -2.0)]), &["G01 Y-2"]),
        ],
    );
    // An absolute move restores absolute mode for good.
    rig.act(&move_to(&[(Z, -350.0)]), &[&["Ok"], &["Ok"]]);
    assert!(rig.robot().absolute);
    check_lines(&rig, &[(move_to(&[(Z, -355.0)]), &["G01 Z-355"])]);
}

// ───────────────────────────── Delta X 2 ─────────────────────────────

#[test]
fn delta_x2_actions_become_the_documented_lines() {
    let rig = x2();
    let cases: Vec<(DeviceAction, &[&str])> = vec![
        // Short on this robot: the resume goes first only while it is stopped, and the
        // cautious motion values go with the first move that needs them.
        (DeviceAction::Home, &["G28", "G90", "Position"]),
        // Only F travels with a move; the feed in effect is repeated on every line.
        (
            move_to(&[(X, 0.0), (Y, 0.0), (Z, -350.0)]),
            &["G01 X0 Y0 Z-350 F100"],
        ),
        (
            move_with(&[(X, 0.0), (Y, 0.0), (Z, -350.0)], feed(200.0)),
            &["G01 X0 Y0 Z-350 F200"],
        ),
        (move_to(&[(X, 90.6), (Y, 13.8)]), &["G01 X90.6 Y13.8 F100"]),
        (move_to(&[(W, 90.0)]), &["G01 W90 F100"]),
        (
            move_to(&[(X, 100.0), (Y, 50.0), (Z, -400.0), (W, 90.0)]),
            &["G01 X100 Y50 Z-400 W90 F100"],
        ),
        // Acceleration and begin/end speed have their own commands on this firmware.
        (
            move_with(
                &[(X, 0.0), (Y, 0.0), (Z, -350.0)],
                motion(Some(200.0), Some(5000.0), None, Some(40.0), Some(40.0)),
            ),
            // The values the app knew go back after the move.
            &[
                "M204 A5000",
                "M205 S40",
                "G01 X0 Y0 Z-350 F200",
                "M204 A1000",
                "M205 S20",
            ],
        ),
        (
            move_with(&[(Z, -350.0)], motion(None, None, None, None, Some(30.0))),
            &["M205 S30", "G01 Z-350 F100", "M205 S20"],
        ),
        (jog(X, 5.0), &["G91", "G01 X5 F100", "G90"]),
        (
            DeviceAction::Jog {
                axis: Z,
                distance: -1.5,
                feed: Some(50.0),
            },
            &["G91", "G01 Z-1.5 F50", "G90"],
        ),
        // The settings block of the G-code page (M203 S500, M204 A5000, M205 S40), with the
        // speed set by F: the firmware ignores M203.
        (
            set_motion(motion(
                Some(500.0),
                Some(5000.0),
                None,
                Some(40.0),
                Some(40.0),
            )),
            &["G01 F500", "M204 A5000", "M205 S40"],
        ),
        (
            set_motion(motion(None, None, None, Some(40.0), None)),
            &["M205 S40"],
        ),
        (set_motion(feed(250.5)), &["G01 F250.5"]),
        (tool(true, None), &["M360 E0", "M03"]),
        (tool(false, None), &["M360 E0", "M05"]),
        (select(EndEffectorKind::Pen), &["M360 E2"]),
        (select(EndEffectorKind::Laser), &["M360 E3"]),
        (select(EndEffectorKind::Custom), &["M360 E5"]),
        (DeviceAction::SetMotors { enabled: false }, &["M84"]),
        (DeviceAction::QueryPosition, &["Position"]),
    ];
    check_lines(&rig, &cases);

    // Before anything set a feed, and with cautious motion off, a move carries none.
    let mut fresh = Rig::new("delta-x-2");
    fresh.safety.require_home = false;
    fresh.safety.cautious_motion = false;
    check_lines(
        &fresh,
        &[(
            move_to(&[(X, 0.0), (Y, 0.0), (Z, -350.0)]),
            &["G90", "G01 X0 Y0 Z-350"],
        )],
    );
}

#[test]
fn delta_x2_tool_lines_follow_the_selected_tool() {
    let mut rig = x2();
    rig.act(&select(EndEffectorKind::Gripper), &[&["Ok"]]);
    check_lines(
        &rig,
        &[
            (tool(true, None), &["M03"]),
            (tool(true, Some(50.0)), &["M03 S50"]),
            (tool(false, None), &["M05"]),
        ],
    );
    check_refusals(&rig, &[(tool(true, Some(101.0)), InvalidArgument)]);

    // A laser never fires without an explicit power.
    rig.act(&select(EndEffectorKind::Laser), &[&["Ok"]]);
    check_lines(
        &rig,
        &[
            (tool(true, Some(128.0)), &["M03 S128"]),
            (tool(true, Some(255.0)), &["M03 S255"]),
            (tool(false, None), &["M05"]),
        ],
    );
    check_refusals(
        &rig,
        &[
            (tool(true, None), InvalidArgument),
            (tool(true, Some(256.0)), InvalidArgument),
        ],
    );

    rig.act(&select(EndEffectorKind::Custom), &[&["Ok"]]);
    check_lines(
        &rig,
        &[
            (tool(true, None), &["M03"]),
            (tool(true, Some(255.0)), &["M03 S255"]),
        ],
    );

    rig.act(&select(EndEffectorKind::Pen), &[&["Ok"]]);
    check_refusals(&rig, &[(tool(true, None), Unsupported)]);

    // The device option is used while the robot has not been told.
    let mut rig = x2();
    rig.options.end_effector = EndEffectorKind::Laser;
    check_lines(&rig, &[(tool(true, Some(10.0)), &["M360 E3", "M03 S10"])]);
    check_refusals(&rig, &[(tool(true, None), InvalidArgument)]);
}

#[test]
fn delta_x2_refuses_what_the_model_cannot_do() {
    let rig = x2();
    let mut cases = vec![
        (move_to(&[(U, 45.0)]), Unsupported),
        (jog(U, 1.0), Unsupported),
        // No jerk setting, and one value for the begin and the end speed.
        (
            move_with(&[(Z, -350.0)], motion(None, None, Some(1000.0), None, None)),
            Unsupported,
        ),
        (
            set_motion(motion(None, None, Some(1000.0), None, None)),
            Unsupported,
        ),
        (
            set_motion(motion(None, None, None, Some(40.0), Some(20.0))),
            InvalidArgument,
        ),
        // The firmware divides by the begin speed.
        (
            set_motion(motion(None, None, None, Some(0.5), Some(0.5))),
            InvalidArgument,
        ),
        (
            set_motion(motion(None, None, None, Some(0.0), None)),
            InvalidArgument,
        ),
        // The firmware's feed cap, 900 mm/s; the specification's 20000 mm/s2.
        (move_with(&[(Z, -350.0)], feed(950.0)), InvalidArgument),
        (
            set_motion(motion(None, Some(30000.0), None, None, None)),
            InvalidArgument,
        ),
        (set_motion(MotionParams::default()), InvalidArgument),
        // No general inputs or outputs, no documented way to switch the motors on.
        (output(0, false, 1.0), Unsupported),
        (output(0, true, 10.0), Unsupported),
        (DeviceAction::ReadInputs, Unsupported),
        (DeviceAction::SetMotors { enabled: true }, Unsupported),
        (move_to(&[(X, 170.0)]), OutOfWorkspace),
        (move_to(&[(Z, -460.0)]), OutOfWorkspace),
        (move_to(&[(Z, -230.0)]), OutOfWorkspace),
        (jog(X, 0.1), InvalidArgument),
    ];
    cases.extend(
        foreign("robot")
            .into_iter()
            .map(|action| (action, Unsupported)),
    );
    check_refusals(&rig, &cases);

    let mut unhomed = Rig::new("delta-x-2");
    check_refusals(
        &unhomed,
        &[(move_to(&[(Z, -350.0)]), NotHomed), (jog(X, 5.0), NotHomed)],
    );
    // Without the gate a move brings what Home would have set up: the coordinate mode and
    // the cautious motion values.
    unhomed.safety.require_home = false;
    check_lines(
        &unhomed,
        &[
            (
                move_to(&[(Z, -350.0)]),
                &["G90", "M204 A1000", "M205 S20", "G01 Z-350 F100"],
            ),
            (
                jog(X, 5.0),
                &["G91", "M204 A1000", "M205 S20", "G01 X5 F100", "G90"],
            ),
            (
                move_with(
                    &[(Z, -350.0)],
                    motion(Some(300.0), None, None, Some(40.0), None),
                ),
                &["G90", "M204 A1000", "M205 S40", "G01 Z-350 F300"],
            ),
        ],
    );
    unhomed.safety.cautious_motion = false;
    check_lines(
        &unhomed,
        &[
            (move_to(&[(Z, -350.0)]), &["G90", "G01 Z-350"]),
            (jog(X, 5.0), &["G91", "G01 X5", "G90"]),
        ],
    );
}

// ───────────────────────────── Connect and stop ─────────────────────────────

#[test]
fn connect_lines_per_profile() {
    // (profile, cautious motion, lines). A robot is only asked: whether it is in its
    // software stop and, where the answer comes before homing, where it stands.
    let table: [(&str, bool, &[&str]); 9] = [
        ("delta-x-3", true, &["DeltaState"]),
        ("delta-x-3", false, &["DeltaState"]),
        ("delta-x-2", true, &["DeltaState", "Position"]),
        ("delta-x-2", false, &["DeltaState", "Position"]),
        ("x-conveyor", true, &["M315"]),
        ("desktop-conveyor", true, &["M315"]),
        ("x-encoder", true, &["M318", "M317"]),
        ("slider-x", true, &[]),
        ("generic", true, &[]),
    ];
    for (id, cautious, expected) in table {
        let mut rig = Rig::new(id);
        rig.safety.cautious_motion = cautious;
        let out = rig.protocol.on_connect(&rig.safety, &rig.options);
        let lines: Vec<&str> = out.iter().map(|o| o.line.as_str()).collect();
        assert_eq!(lines, expected, "{id} cautious={cautious}");
        for line in &out {
            // Nothing sent on connect moves anything.
            assert_ne!(line.class, Motion, "{id} {}", line.line);
            assert_eq!(line.timeout_ms, 5000, "{id} {}", line.line);
            assert_eq!(rig.raw(&line.line).as_ref(), Ok(line), "{id}");
        }
    }
}

#[test]
fn home_sets_the_session_up() {
    // (profile, cautious motion, lines). Home sets the session up, since connecting only asks:
    // absolute mode, then the cautious motion values or, without them, a look at the
    // values the robot uses (the Delta X 2 has no such query).
    let table: [(&str, bool, &[&str]); 4] = [
        (
            "delta-x-3",
            true,
            &[
                "Emergency:Resume",
                "G28",
                "G90",
                "M210 F100 A1000 J10000 S0 E0",
                "Position",
            ],
        ),
        (
            "delta-x-3",
            false,
            &["Emergency:Resume", "G28", "G90", "M220 I0", "Position"],
        ),
        // The Delta X 2 homes with G28, G90, Position whatever the setting: no resume unless
        // it is stopped, and the cautious values go with the first move.
        ("delta-x-2", true, &["G28", "G90", "Position"]),
        ("delta-x-2", false, &["G28", "G90", "Position"]),
    ];
    for (id, cautious, expected) in table {
        let mut rig = Rig::new(id);
        rig.safety.cautious_motion = cautious;
        assert_eq!(
            rig.lines(&DeviceAction::Home),
            expected,
            "{id} cautious={cautious}"
        );
        let position = if id == "delta-x-3" {
            "0.00,0.00,-304.09"
        } else {
            "X0 Y0 Z-237.99"
        };
        assert_eq!(rig.home(position), expected, "{id} cautious={cautious}");
        let robot = rig.robot();
        assert_eq!(robot.homed, HomeState::Homed, "{id}");
        assert!(robot.absolute && robot.position_trusted, "{id}");
        // Either way the app knows the feed afterwards, where the robot can tell it.
        let feed = match (id, cautious) {
            ("delta-x-3", true) => Some(100.0),
            ("delta-x-3", false) => Some(1500.0),
            _ => None,
        };
        assert_eq!(robot.motion.feed, feed, "{id} cautious={cautious}");
    }
}

// ───────────────────────────── Follow-up queries ─────────────────────────────

/// A `G28` from a script or the console homes the robot without telling the app where it
/// stands. The protocol asks for the position right after it, as the Home action does.
#[test]
fn a_raw_homing_command_is_followed_by_the_position_query() {
    // (profile, the robot's answer to the position query after homing, its Z)
    let table = [
        ("delta-x-3", "0.00,0.00,-304.09", -304.09),
        ("delta-x-2", "X0 Y0 Z-237.99", -237.99),
    ];
    for (profile, position, z) in table {
        let mut rig = Rig::connected_robot(profile, "X0 Y0 Z-250.5");
        let follow = |rig: &Rig, line: &str| {
            rig.protocol
                .follow_up(&rig.state, line, &SafetySettings::default())
        };

        // While the robot is still homing, or when homing failed, there is nothing to ask.
        assert_eq!(rig.send("G28", &[]).1, End::Pending, "{profile}");
        assert!(follow(&rig, "G28").is_empty(), "{profile}: still homing");
        let (_, end) = rig.send("G28", &["Error:homing failed"]);
        assert_eq!(end, End::Failed("Error:homing failed".into()), "{profile}");
        assert!(follow(&rig, "G28").is_empty(), "{profile}: homing failed");

        // Homed by a raw line: homed, but nobody said where.
        assert_eq!(rig.send("G28", &["Ok"]).1, End::Ok, "{profile}");
        let robot = rig.robot();
        assert_eq!(robot.homed, HomeState::Homed, "{profile}");
        assert!(
            robot.position.is_none() && !robot.position_trusted,
            "{profile}"
        );

        // The query the Home action ends with, exactly as the typed position query.
        let queries = follow(&rig, "G28");
        assert_eq!(
            Ok(&queries),
            rig.encode(&DeviceAction::QueryPosition).as_ref(),
            "{profile}"
        );
        assert_eq!(queries.len(), 1, "{profile}");
        let query = &queries[0];
        assert_eq!(
            (
                query.line.as_str(),
                query.class,
                query.completion,
                query.timeout_ms
            ),
            ("Position", Query, Reply, 5000),
            "{profile}"
        );
        // Other spellings of the same command are followed up the same way.
        for line in ["g28", "G028", "N10 G28", "G28 ; home"] {
            assert_eq!(follow(&rig, line), queries, "{profile}: `{line}`");
        }
        // Only the homing command is: not a move, a setting or a question.
        for line in [
            "G01 X5",
            "G90",
            "M03",
            "Position",
            "DeltaState",
            "Hello",
            "",
        ] {
            assert!(follow(&rig, line).is_empty(), "{profile}: `{line}`");
        }

        // After the answer the position is known and trusted, and nothing more is asked.
        assert_eq!(rig.exchange(query, &[position]).1, End::Ok, "{profile}");
        let robot = rig.robot();
        assert_eq!(robot.position.map(|p| (p.x, p.y, p.z)), Some((0.0, 0.0, z)));
        assert!(robot.position_trusted, "{profile}");
        assert!(
            follow(&rig, "G28").is_empty(),
            "{profile}: the position is known"
        );
        assert!(
            follow(&rig, "Position").is_empty(),
            "{profile}: a query has no follow-up"
        );

        // A move by hand tells the app where the robot goes; it needs no follow-up.
        assert_eq!(rig.send("G01 Z-350", &["Ok"]).1, End::Ok, "{profile}");
        assert!(follow(&rig, "G01 Z-350").is_empty(), "{profile}");

        // The typed Home is unchanged: it carries its own position query, and leaves
        // nothing to follow up.
        let mut rig = Rig::connected_robot(profile, "X0 Y0 Z-250.5");
        let written = rig.home(position);
        assert_eq!(
            written.last().map(String::as_str),
            Some("Position"),
            "{profile}"
        );
        assert_eq!(
            written.iter().filter(|line| *line == "Position").count(),
            1,
            "{profile}"
        );
        assert!(rig.robot().position_trusted, "{profile}");
        assert!(
            follow(&rig, "G28").is_empty(),
            "{profile}: after the Home action"
        );

        // The stop latch does not hold a question back: a stopped robot answers it.
        let mut rig = Rig::connected_robot(profile, "X0 Y0 Z-250.5");
        assert_eq!(rig.send("G28", &["Ok"]).1, End::Ok, "{profile}");
        rig.state.robot.as_mut().unwrap().stopped = true;
        assert_eq!(follow(&rig, "G28"), queries, "{profile}: stopped");
    }
}

/// A real Delta X 2 reports `0.00,0.00,-238.00` right after `G28` (conflict 10, 2026-12-03).
/// The first jog down from there is not refused; a point above the home pose is, as the
/// firmware itself refuses it.
#[test]
fn a_delta_x_2_jogs_from_its_home_pose_and_not_above_it() {
    for position in ["0.00,0.00,-238.00", "X0 Y0 Z-238.00 W0"] {
        let mut rig = Rig::connected_robot("delta-x-2", "0.00,0.00,-238.00");
        rig.home(position);
        let lines = rig.encode(&jog(Z, -5.0));
        assert!(lines.is_ok(), "{position}: {lines:?}");
    }
    let mut rig = Rig::connected_robot("delta-x-2", "0.00,0.00,-238.00");
    rig.home("0.00,0.00,-238.00");
    // The site's home pose needs arm angles of -38.5 degrees: below the firmware's limit.
    let high = rig.encode(&move_to(&[(X, 0.0), (Y, 0.0), (Z, -232.51)]));
    assert_eq!(high.map_err(|e| e.code), Err(OutOfWorkspace));
}

#[test]
fn other_devices_have_no_follow_up() {
    for (profile, lines) in [
        ("x-conveyor", ["M310 1", "M312 100", "G28"]),
        ("desktop-conveyor", ["M310 1", "M312 100", "G28"]),
        ("x-encoder", ["M317", "M316 0", "G28"]),
        ("slider-x", ["M320", "M321 100", "G28"]),
        ("generic", ["G28", "Position", "anything"]),
    ] {
        let rig = Rig::new(profile);
        for line in lines {
            assert!(
                rig.protocol
                    .follow_up(&rig.state, line, &SafetySettings::default())
                    .is_empty(),
                "{profile}: `{line}`"
            );
        }
    }
}

#[test]
fn stop_lines_per_profile() {
    // (profile, [(line, completion)])
    let table: [(&str, &[(&str, Completion)]); 7] = [
        ("delta-x-3", &[("Emergency:Stop", Reply)]),
        ("delta-x-2", &[("Emergency:Stop", Reply)]),
        // One line per mode: the trait gives no state to choose by.
        ("x-conveyor", &[("M311 0", Ack), ("M315 P", Ack)]),
        ("desktop-conveyor", &[("M311 0", Ack), ("M315 P", Ack)]),
        ("x-encoder", &[]),
        // No stop command is documented for the slider.
        ("slider-x", &[]),
        ("generic", &[]),
    ];
    let registry = registry();
    for (id, expected) in table {
        let stop = registry.get(id).unwrap().stop_lines();
        let seen: Vec<(&str, Completion)> = stop
            .iter()
            .map(|o| (o.line.as_str(), o.completion))
            .collect();
        assert_eq!(seen, expected, "{id}");
        for line in &stop {
            assert_eq!(line.timeout_ms, 1000, "{id} {}", line.line);
            assert_ne!(line.class, Motion, "{id} {}", line.line);
        }
    }
}

// ───────────────────────────── Conveyor and encoder ─────────────────────────────

#[test]
fn conveyor_actions_follow_the_mode_of_the_board() {
    use ConveyorMode::{Input, Manual, Output, Position, Unknown, Velocity};

    // Mode unknown (just connected, M315 not answered).
    let mut rig = Rig::new("x-conveyor");
    check_lines(
        &rig,
        &[
            (mode(Output), &["M310 0"]),
            (mode(Position), &["M310 1"]),
            (mode(Velocity), &["M310 2"]),
            (mode(Input), &["M310 3"]),
            (run(200.0), &["M310 2", "M311 200"]),
            (run(-50.5), &["M310 2", "M311 -50.5"]),
            // A stop has to work whatever the board is doing.
            (run(0.0), &["M311 0", "M315 P"]),
            // The position-mode example of the reference: M310 1, M313 300, M312 123.
            (
                belt_to(123.0, Some(300.0)),
                &["M310 1", "M313 300", "M312 123"],
            ),
            (belt_to(-20.5, None), &["M310 1", "M312 -20.5"]),
            (DeviceAction::EncoderRead, &["M317"]),
            (DeviceAction::EncoderReset, &["M317 R"]),
            (
                DeviceAction::EncoderAutoReport { interval_ms: 500 },
                &["M317 T500"],
            ),
            (
                DeviceAction::EncoderAutoReport { interval_ms: 0 },
                &["M317 T0"],
            ),
            (
                DeviceAction::EncoderAutoReport { interval_ms: 50 },
                &["M317 T50"],
            ),
            (
                DeviceAction::EncoderAutoReport { interval_ms: 65535 },
                &["M317 T65535"],
            ),
        ],
    );
    let mut refusals = vec![
        (mode(Manual), Unsupported),
        (mode(Unknown), InvalidArgument),
        (run(f64::NAN), InvalidArgument),
        (belt_to(f64::INFINITY, None), InvalidArgument),
        (belt_to(10.0, Some(0.0)), InvalidArgument),
        (belt_to(10.0, Some(-5.0)), InvalidArgument),
        (belt_to(10.0, Some(f64::NAN)), InvalidArgument),
        (
            DeviceAction::EncoderAutoReport { interval_ms: 49 },
            InvalidArgument,
        ),
        (
            DeviceAction::EncoderAutoReport { interval_ms: 65536 },
            InvalidArgument,
        ),
    ];
    refusals.extend(
        foreign("conveyor")
            .into_iter()
            .map(|action| (action, Unsupported)),
    );
    check_refusals(&rig, &refusals);

    // Velocity mode.
    rig.act(&mode(Velocity), &[&["Ok"]]);
    check_lines(
        &rig,
        &[
            (run(200.0), &["M311 200"]),
            (run(0.0), &["M311 0"]),
            (
                belt_to(123.0, Some(300.0)),
                &["M310 1", "M313 300", "M312 123"],
            ),
        ],
    );

    // Position mode.
    rig.act(&mode(Position), &[&["Ok"]]);
    check_lines(
        &rig,
        &[
            (belt_to(123.0, Some(300.0)), &["M313 300", "M312 123"]),
            (belt_to(50.0, None), &["M312 50"]),
            // A position move has its own stop command.
            (run(0.0), &["M315 P"]),
            (run(100.0), &["M310 2", "M311 100"]),
        ],
    );
}

#[test]
fn desktop_conveyor_differs_where_its_firmware_does() {
    use ConveyorMode::{Input, Manual, Position};
    let mut rig = Rig::new("desktop-conveyor");
    check_lines(
        &rig,
        &[
            // Mode 3 is the speed knob on this board.
            (mode(Manual), &["M310 3"]),
            (run(120.0), &["M310 2", "M311 120"]),
            // From an unknown mode the position mode is entered through a real change.
            (belt_to(100.0, None), &["M310 2", "M310 1", "M312 100"]),
            (DeviceAction::EncoderRead, &["M317"]),
        ],
    );
    check_refusals(&rig, &[(mode(Input), Unsupported)]);

    rig.act(&mode(Position), &[&["Ok"]]);
    check_lines(&rig, &[(belt_to(100.0, None), &["M312 100"])]);
    // After a stopped position move the next one needs the mode cycled again.
    rig.act(&run(0.0), &[&["Ok"]]);
    check_lines(
        &rig,
        &[(
            belt_to(100.0, Some(20.0)),
            &["M310 2", "M310 1", "M313 20", "M312 100"],
        )],
    );

    // The X Conveyor needs no such cycle.
    let mut newer = Rig::new("x-conveyor");
    newer.act(&mode(Position), &[&["Ok"]]);
    newer.act(&run(0.0), &[&["Ok"]]);
    check_lines(&newer, &[(belt_to(100.0, None), &["M312 100"])]);
}

#[test]
fn encoder_profile_reads_and_nothing_else() {
    let rig = Rig::new("x-encoder");
    check_lines(
        &rig,
        &[
            (DeviceAction::EncoderRead, &["M317"]),
            (DeviceAction::EncoderReset, &["M317 R"]),
            (
                DeviceAction::EncoderAutoReport { interval_ms: 100 },
                &["M317 T100"],
            ),
        ],
    );
    let mut refusals = vec![(
        DeviceAction::EncoderAutoReport { interval_ms: 10 },
        InvalidArgument,
    )];
    refusals.extend(
        foreign("encoder")
            .into_iter()
            .map(|action| (action, Unsupported)),
    );
    check_refusals(&rig, &refusals);
}

// ───────────────────────────── Slider and generic ─────────────────────────────

#[test]
fn slider_actions_and_limits() {
    let mut rig = Rig::new("slider-x");
    check_lines(
        &rig,
        &[
            (DeviceAction::SliderHome, &["M320"]),
            (DeviceAction::SliderRelease, &["M323"]),
        ],
    );
    // Positions are measured from the home point: no move before homing.
    check_refusals(&rig, &[(slide(150.0, None, None), NotHomed)]);

    rig.act(&DeviceAction::SliderHome, &[&["Ok"]]);
    check_lines(
        &rig,
        &[
            // The five example lines of the maker's page.
            (
                slide(150.0, Some(60.0), Some(500.0)),
                &["M321 60", "M324 500", "M322 150"],
            ),
            (slide(150.0, None, None), &["M322 150"]),
            (slide(0.0, None, None), &["M322 0"]),
            (
                slide(300.0, Some(80.0), Some(900.0)),
                &["M321 80", "M324 900", "M322 300"],
            ),
            (slide(12.3456, None, None), &["M322 12.346"]),
        ],
    );
    let mut refusals = vec![
        // The specification: 300 mm travel, 80 mm/s, 900 mm/s2.
        (slide(300.5, None, None), OutOfWorkspace),
        (slide(-1.0, None, None), OutOfWorkspace),
        (slide(150.0, Some(81.0), None), InvalidArgument),
        (slide(150.0, Some(0.0), None), InvalidArgument),
        (slide(150.0, None, Some(901.0)), InvalidArgument),
        (slide(150.0, None, Some(-1.0)), InvalidArgument),
        (slide(f64::NAN, None, None), InvalidArgument),
    ];
    refusals.extend(
        foreign("slider")
            .into_iter()
            .map(|action| (action, Unsupported)),
    );
    check_refusals(&rig, &refusals);

    // Without the home requirement the range still applies.
    let mut loose = Rig::new("slider-x");
    loose.safety.require_home = false;
    check_lines(&loose, &[(slide(10.0, None, None), &["M322 10"])]);
    check_refusals(&loose, &[(slide(301.0, None, None), OutOfWorkspace)]);
}

#[test]
fn generic_devices_have_no_typed_actions() {
    let rig = Rig::new("generic");
    for action in foreign("generic") {
        assert_eq!(rig.refusal(&action), Unsupported, "{action:?}");
    }
}

// ───────────────────────────── Raw lines ─────────────────────────────

#[test]
fn raw_lines_are_classified_from_the_command_table() {
    // (profile, line, sent as, class, completion, timeout)
    let table: [(&str, &str, &str, CommandClass, Completion, u64); 46] = [
        ("delta-x-3", "G28", "G28", Motion, Ack, 60000),
        ("delta-x-3", "  g28  ", "g28", Motion, Ack, 60000),
        ("delta-x-3", "G90", "G90", Change, Ack, 5000),
        // Motion words only: nothing moves.
        ("delta-x-3", "G01 F200", "G01 F200", Change, Ack, 5000),
        ("delta-x-3", "G04 P500", "G04 P500", Change, Ack, 5500),
        ("delta-x-3", "G04", "G04", Change, Ack, 5000),
        ("delta-x-3", "G93", "G93", Query, Reply, 5000),
        ("delta-x-3", "M03 D0", "M03 D0", Change, Ack, 5000),
        ("delta-x-3", "M3 D0", "M3 D0", Change, Ack, 5000),
        ("delta-x-3", "M07 I0 I3", "M07 I0 I3", Query, Reply, 5000),
        ("delta-x-3", "M210 F1500", "M210 F1500", Change, Ack, 5000),
        ("delta-x-3", "M220", "M220", Query, Reply, 5000),
        ("delta-x-3", "M220 I1", "M220 I1", Query, Reply, 5000),
        ("delta-x-3", "M57", "M57", Query, Reply, 5000),
        ("delta-x-3", "Position", "Position", Query, Reply, 5000),
        ("delta-x-3", "Infor", "Infor", Query, Reply, 5000),
        ("delta-x-3", "IsDelta", "IsDelta", Query, Reply, 5000),
        (
            "delta-x-3",
            "Emergency:Stop",
            "Emergency:Stop",
            Change,
            Reply,
            1000,
        ),
        (
            "delta-x-3",
            "Emergency:Resume",
            "Emergency:Resume",
            Change,
            Reply,
            5000,
        ),
        (
            "delta-x-3",
            "Disconnect",
            "Disconnect",
            Change,
            Immediate,
            5000,
        ),
        (
            "delta-x-3",
            "FEEDBACK:Done",
            "FEEDBACK:Done",
            Change,
            Reply,
            5000,
        ),
        // The comment of a G-code line is not sent.
        ("delta-x-3", "G28 ; home first", "G28", Motion, Ack, 60000),
        // Not in the table: a state change that ends on the acknowledgement.
        ("delta-x-3", "M609 P1", "M609 P1", Change, Ack, 5000),
        ("delta-x-3", "Hello", "Hello", Change, Ack, 5000),
        ("delta-x-2", "G28", "G28", Motion, Ack, 60000),
        ("delta-x-2", "G01 F200", "G01 F200", Change, Ack, 5000),
        ("delta-x-2", "M203 S500", "M203 S500", Change, Ack, 5000),
        ("delta-x-2", "M105", "M105", Query, Reply, 5000),
        ("delta-x-2", "M109 S200", "M109 S200", Change, Ack, 60000),
        ("delta-x-2", "Temp", "Temp", Query, Reply, 5000),
        (
            "delta-x-2",
            "Emergency:Resume",
            "Emergency:Resume",
            Change,
            Optional,
            500,
        ),
        (
            "delta-x-2",
            "PSWD:pa;ss word",
            "PSWD:pa;ss word",
            Change,
            Ack,
            5000,
        ),
        ("x-conveyor", "M310 1", "M310 1", Change, Ack, 5000),
        ("x-conveyor", "M311 200", "M311 200", Change, Ack, 5000),
        ("x-conveyor", "M312 123", "M312 123", Motion, Ack, 60000),
        ("x-conveyor", "M315", "M315", Query, Reply, 5000),
        ("x-conveyor", "M315 P", "M315 P", Change, Ack, 1000),
        (
            "x-conveyor",
            "M315 S31.83",
            "M315 S31.83",
            Change,
            Ack,
            5000,
        ),
        ("x-conveyor", "M317", "M317", Query, Reply, 5000),
        ("x-conveyor", "M317 T500", "M317 T500", Change, Ack, 5000),
        ("x-conveyor", "M332 I0", "M332 I0", Query, Reply, 5000),
        (
            "x-conveyor",
            "M332 I0 F1 V50",
            "M332 I0 F1 V50",
            Change,
            Ack,
            5000,
        ),
        ("x-conveyor", "Reset", "Reset", Change, Immediate, 5000),
        ("x-encoder", "M318", "M318", Query, Reply, 5000),
        ("slider-x", "M321 60", "M321 60", Change, Ack, 5000),
        (
            "generic",
            "anything at all",
            "anything at all",
            Change,
            Reply,
            5000,
        ),
    ];
    for (id, line, sent, class, completion, timeout) in table {
        let rig = Rig::new(id);
        let out = rig
            .raw(line)
            .unwrap_or_else(|error| panic!("{id} {line:?}: {error:?}"));
        assert_eq!(out.line, sent, "{id} {line:?}");
        assert_eq!(out.class, class, "{id} {line:?}");
        assert_eq!(out.completion, completion, "{id} {line:?}");
        assert_eq!(out.timeout_ms, timeout, "{id} {line:?}");
    }
}

#[test]
fn raw_motion_lines_pass_the_same_gates_as_actions() {
    // (line, refusal before homing, refusal after homing at 0,0,-360)
    let table: [(&str, Option<ErrorCode>, Option<ErrorCode>); 33] = [
        ("G01 X0 Y0 Z-360", Some(NotHomed), None),
        ("G00 X1", Some(NotHomed), None),
        ("G1 W90", Some(NotHomed), None),
        ("g01 x5 y5", Some(NotHomed), None),
        // Glued to its first word, the command is still a move.
        ("G01X5", Some(NotHomed), None),
        ("G02 X0 Y50 I-50 J0", Some(NotHomed), None),
        ("G03 I10 J0", Some(NotHomed), None),
        ("G06 X10 Y10 Z10", Some(NotHomed), None),
        ("G01 X100 Y-100", Some(NotHomed), None),
        ("G01 X171", Some(NotHomed), Some(OutOfWorkspace)),
        ("G01 Y-171", Some(NotHomed), Some(OutOfWorkspace)),
        ("G1 Z-299", Some(NotHomed), Some(OutOfWorkspace)),
        ("G01 Z-519", Some(NotHomed), Some(OutOfWorkspace)),
        ("G01 W361", Some(NotHomed), Some(OutOfWorkspace)),
        ("G01 X160 Y0 Z-518", Some(NotHomed), Some(OutOfWorkspace)),
        ("G02 X180 Y0 I90 J0", Some(NotHomed), Some(OutOfWorkspace)),
        // Joint angles outside the limits of the arms.
        ("G06 X-40", Some(NotHomed), Some(OutOfWorkspace)),
        ("G06 Z91", Some(NotHomed), Some(OutOfWorkspace)),
        // A word the firmware might read differently than the app is refused outright.
        ("G01 Xabc", Some(InvalidArgument), Some(InvalidArgument)),
        ("G01 X", Some(InvalidArgument), Some(InvalidArgument)),
        ("G01 X1e3", Some(InvalidArgument), Some(InvalidArgument)),
        ("G01 X10Y20", Some(InvalidArgument), Some(InvalidArgument)),
        ("G90 G01 X500", Some(InvalidArgument), Some(InvalidArgument)),
        ("G01 X5 M03", Some(InvalidArgument), Some(InvalidArgument)),
        ("", Some(InvalidArgument), Some(InvalidArgument)),
        ("; a comment", Some(InvalidArgument), Some(InvalidArgument)),
        ("G28\nG01 X0", Some(InvalidArgument), Some(InvalidArgument)),
        // Lines without an axis word and everything that is not a move stay available.
        ("G01 F200 A2000", None, None),
        ("G28", None, None),
        ("G91", None, None),
        ("M03 D4", None, None),
        ("M84", None, None),
        ("Position", None, None),
    ];
    let unhomed = Rig::new("delta-x-3");
    let homed = x3();
    for (line, before, after) in table {
        assert_eq!(
            unhomed.raw(line).err().map(|e| e.code),
            before,
            "unhomed {line:?}"
        );
        assert_eq!(
            homed.raw(line).err().map(|e| e.code),
            after,
            "homed {line:?}"
        );
        if after.is_none() && before == Some(NotHomed) {
            assert_eq!(homed.raw(line).unwrap().class, Motion, "{line:?}");
        }
    }

    // The limit is the model's: 79 characters on the robots.
    let long = format!("G01 X1 Y1 Z-360 F100 {}", "A1000 ".repeat(10));
    assert!(long.trim().len() > 79);
    assert_eq!(homed.raw(&long).unwrap_err().code, InvalidArgument);
    let fits = format!("M609 {}", "9".repeat(74));
    assert_eq!(fits.len(), 79);
    assert!(homed.raw(&fits).is_ok());
    assert_eq!(
        homed.raw(&format!("{fits}9")).unwrap_err().code,
        InvalidArgument
    );
}

#[test]
fn setup_commands_are_never_blocked() {
    // Dangerous or not, these are the user's to send: the raw console does not second-guess
    // them, homed or not.
    let table: [(&str, &[&str]); 5] = [
        (
            "delta-x-3",
            &[
                "M500",
                "M501",
                "M502",
                "M206 X20 Y-10 Z-360",
                "M207 Z-420",
                "M60 P180 Q0 H90 A500 B2500",
                "M62 P100 Q0 H50",
                "M52 A2 B23 C34 D45 E56 F67",
                "M43 A1 B115200",
                "M50 A0",
                "M361 P0.1",
                "M84",
                "FEEDBACK:Done",
                "Emergency:Reset",
                "Emergency:Pause",
                "M400",
                "M609 X1",
            ],
        ),
        (
            "delta-x-2",
            &[
                "M500",
                "M501",
                "M502",
                "M206 X0 Y0 Z-300",
                "M402 Z-245",
                "M361 P0.3",
                "M362 P1",
                "M331 R1",
                "M104 S200",
                "M84",
                "SSID:workshop",
                "Emergency:Reset",
            ],
        ),
        (
            "x-conveyor",
            &[
                "M310 0",
                "M314 P2 V1",
                "M315 S31.83",
                "M315 R1",
                "M316 2",
                "M318 S10.24",
                "M330 P0 V1",
                "M333 P1 F2 V50",
                "M391 192 168 0 2",
                "M395 18 52 86 120 171 5",
                "M396",
                "M399",
                "Address:7",
                "Reset",
            ],
        ),
        ("slider-x", &["M320", "M321 500", "M323", "M324 5000"]),
        ("generic", &["AT+RST", "$X", "M999"]),
    ];
    for (id, lines) in table {
        let rig = Rig::new(id);
        for line in lines {
            let out = rig
                .raw(line)
                .unwrap_or_else(|error| panic!("{id} {line:?}: {error:?}"));
            assert_eq!(out.line, *line, "{id}");
        }
    }
}

#[test]
fn motion_time_limits_follow_distance_and_speed() {
    // Delta X 3 at 0,0,-360 with F100 A1000 J10000 in effect (cautious connect).
    let mut rig = x3();
    let limit = |rig: &Rig, line: &str| rig.raw(line).unwrap().timeout_ms;
    // 50 mm: 0.7 s by estimate; never below the 5 s floor.
    assert_eq!(limit(&rig, "G01 X0 Y0 Z-410"), 5000);
    // 140 mm at 8 mm/s with A64 J512: 17.5 + 0.125 + 0.125 s, doubled, plus 3 s.
    assert_eq!(limit(&rig, "G01 Z-500 F8 A64 J512"), 38500);
    // Slower than the user's limit for one motion: the limit applies.
    assert_eq!(limit(&rig, "G01 Z-500 F1"), 60000);
    rig.safety.motion_timeout_ms = 20000;
    assert_eq!(limit(&rig, "G01 Z-500 F8 A64 J512"), 20000);
    assert_eq!(limit(&rig, "G28"), 20000);
    rig.safety.motion_timeout_ms = 60000;
    // The start of a W move is not known (Position reports no W): the limit applies.
    assert_eq!(limit(&rig, "G01 W90"), 60000);
    // Arcs and joint moves have no estimate.
    assert_eq!(limit(&rig, "G02 X0 Y50 I-50 J0"), 60000);
    assert_eq!(limit(&rig, "G06 X10 Y10 Z10"), 60000);
    // The command timeout is the user's too.
    rig.safety.command_timeout_ms = 1234;
    assert_eq!(limit(&rig, "G90"), 1234);
    assert_eq!(limit(&rig, "G04 P2000"), 3234);
    assert_eq!(limit(&rig, "M609"), 1234);

    // Unknown position: no estimate.
    let mut blind = Rig::new("delta-x-3");
    blind.safety.require_home = false;
    assert_eq!(limit(&blind, "G01 X0 Y0 Z-360 F1000"), 60000);

    // Delta X 2: 50 mm at 200 mm/s is far below the floor.
    let x2 = x2();
    assert_eq!(limit(&x2, "G01 X0 Y0 Z-350 F200"), 5000);
    assert_eq!(limit(&x2, "G01 Z-400 F2"), 60000);

    // Conveyor in position mode at 0 mm with a move speed of 1 mm/s: 20 s, doubled, plus 3.
    let mut belt = Rig::new("x-conveyor");
    assert_eq!(limit(&belt, "M312 20"), 60000);
    belt.act(&mode(ConveyorMode::Velocity), &[&["Ok"]]);
    belt.act(&mode(ConveyorMode::Position), &[&["Ok"]]);
    assert_eq!(belt.conveyor().position, Some(0.0));
    assert_eq!(belt.send("M313 1", &["Ok"]).1, End::Ok);
    assert_eq!(limit(&belt, "M312 20"), 43000);
    assert_eq!(limit(&belt, "M312 -20"), 43000);
    assert_eq!(limit(&belt, "M312 1"), 5000);

    // Slider: 150 mm at 8 mm/s with 64 mm/s2: 18.75 + 0.125 s, doubled, plus 3 s.
    let mut slider = Rig::new("slider-x");
    slider.act(&DeviceAction::SliderHome, &[&["Ok"]]);
    assert_eq!(limit(&slider, "M322 150"), 60000);
    assert_eq!(slider.send("M321 8", &["Ok"]).1, End::Ok);
    assert_eq!(slider.send("M324 64", &["Ok"]).1, End::Ok);
    assert_eq!(limit(&slider, "M322 150"), 40750);
    assert_eq!(limit(&slider, "M320"), 60000);
}

#[test]
fn a_position_move_needs_position_mode() {
    use ConveyorMode::{Output, Position, Velocity};
    let mut rig = Rig::new("x-conveyor");
    // Unknown mode: the line goes out and the board decides.
    assert!(rig.raw("M312 50").is_ok());
    assert_eq!(rig.raw("M312").unwrap_err().code, InvalidArgument);
    for wrong in [Velocity, Output] {
        rig.act(&mode(wrong), &[&["Ok"]]);
        // The board would ignore the line without a reply; it is refused with the reason.
        let error = rig.raw("M312 50").unwrap_err();
        assert_eq!(error.code, InvalidArgument);
        assert!(error.message.contains("M310 1"), "{}", error.message);
    }
    rig.act(&mode(Position), &[&["Ok"]]);
    assert_eq!(rig.raw("M312 50").unwrap().class, Motion);
}

#[test]
fn the_speed_cap_slows_every_move_and_nothing_else() {
    let mut rig = x3();
    rig.safety.limit_speed = true;
    rig.safety.speed_limit = 50.0;
    let line = |rig: &Rig, text: &str| rig.raw(text).unwrap().line;

    // A faster F word is lowered; the command keeps the name it was written with.
    assert_eq!(line(&rig, "G01 X10 F200"), "G01 X10 F50");
    assert_eq!(line(&rig, "g1 x10 f400 ; fast"), "g1 x10 F50");
    // A slower one is left alone (the wire never carries comments).
    assert_eq!(line(&rig, "G01 X10 F20 ; slow"), "G01 X10 F20");
    // Without an F word a move always gets one: the cap while the robot's own speed is
    // unknown or faster …
    rig.state.robot.as_mut().unwrap().motion.feed = None;
    assert_eq!(line(&rig, "G01 X10"), "G01 X10 F50");
    rig.state.robot.as_mut().unwrap().motion.feed = Some(300.0);
    assert_eq!(line(&rig, "G01 X10"), "G01 X10 F50");
    // … and the known speed when it is slower, so the limit never rests on what the app
    // believes the robot keeps.
    rig.state.robot.as_mut().unwrap().motion.feed = Some(40.0);
    assert_eq!(line(&rig, "G01 X10"), "G01 X10 F40");
    // Arcs are moves too.
    assert_eq!(line(&rig, "G02 X10 Y0 I5 J0 F500"), "G02 X10 Y0 I5 J0 F50");
    // Lines that move nothing are never touched.
    assert_eq!(line(&rig, "M210 F2000"), "M210 F2000");
    assert_eq!(line(&rig, "G01 F2000"), "G01 F2000");
    assert_eq!(line(&rig, "G28"), "G28");

    // Typed moves (jog, go to) obey it as well.
    rig.state.robot.as_mut().unwrap().motion.feed = Some(100.0);
    assert!(rig
        .lines(&move_to(&[(X, 10.0)]))
        .iter()
        .any(|l| l.starts_with("G01 X10") && l.ends_with("F50")));

    // A cap that is not a whole number never rounds up on a firmware that wants integers.
    let mut x2 = x2();
    x2.safety.limit_speed = true;
    x2.safety.speed_limit = 12.5;
    let out = x2.raw("G01 X10 F100").unwrap().line;
    assert!(out == "G01 X10 F12" || out == "G01 X10 F12.5", "{out}");

    // Off, nothing changes.
    rig.safety.limit_speed = false;
    assert_eq!(line(&rig, "G01 X10 F200"), "G01 X10 F200");
}

#[test]
fn delta_x2_ignores_m203_and_the_app_knows_it() {
    // The firmware answers M203 and does nothing with it, so it changes no speed the app
    // tracks, and a move after it is still held to the cap.
    let mut rig = x2();
    rig.safety.limit_speed = true;
    rig.safety.speed_limit = 50.0;
    let before = rig.state.robot.as_ref().unwrap().motion.feed;
    assert_eq!(rig.send("M203 S40", &["Ok"]).1, End::Ok);
    assert_eq!(rig.state.robot.as_ref().unwrap().motion.feed, before);
    assert_eq!(rig.raw("G01 X10").unwrap().line, "G01 X10 F50");

    // Setting the speed uses F, which the firmware keeps for the moves after it.
    assert_eq!(rig.lines(&set_motion(feed(40.0))), ["G01 F40"]);
    rig.act(&set_motion(feed(40.0)), &[&["Ok"]]);
    assert_eq!(rig.state.robot.as_ref().unwrap().motion.feed, Some(40.0));
    assert_eq!(rig.raw("G01 X10").unwrap().line, "G01 X10 F40");
}

#[test]
fn a_jog_puts_the_working_speed_back() {
    let mut rig = x2();
    rig.act(&set_motion(feed(200.0)), &[&["Ok"]]);
    let jog = DeviceAction::Jog {
        axis: X,
        distance: 5.0,
        feed: Some(20.0),
    };
    assert_eq!(rig.lines(&jog), ["G91", "G01 X5 F20", "G90", "G01 F200"]);
    // A jog at the working speed needs nothing back.
    let same = DeviceAction::Jog {
        axis: X,
        distance: 5.0,
        feed: Some(200.0),
    };
    assert_eq!(rig.lines(&same), ["G91", "G01 X5 F200", "G90"]);
}

/// A real Delta X 3 (firmware V1.02) reports `0.00,-0.00,-291.28` right after `G28`
/// (2026-12-08), where the geometry model puts the arms near −48°, past the −35.5° limit,
/// down to about Z −302.6. Moves that bring the arms closer to the limit are not refused, so
/// the tool can be jogged down from home in any step; moves away from it still are.
#[test]
fn a_delta_x_3_jogs_down_from_its_real_home() {
    let home = "0.00,-0.00,-291.28";
    for step in [-2.0, -10.0, -50.0] {
        let rig = Rig::homed_robot("delta-x-3", home);
        let lines = rig.encode(&jog(Z, step));
        assert!(lines.is_ok(), "Z{step}: {lines:?}");
    }
    // Just under the top of the workspace, still past the limit in the model: down goes.
    let rig = Rig::homed_robot("delta-x-3", "0.00,0.00,-299.28");
    assert!(rig.encode(&jog(Z, -2.0)).is_ok());
    assert!(rig.encode(&move_to(&[(Z, -301.28)])).is_ok());
    // Further from the limit than where it stands: refused.
    assert_eq!(rig.refusal(&jog(Z, 2.0)), OutOfWorkspace);
    let rig = Rig::homed_robot("delta-x-3", "0.00,0.00,-301.28");
    assert_eq!(rig.refusal(&jog(X, 20.0)), OutOfWorkspace);
    assert_eq!(rig.refusal(&jog(Z, 1.0)), OutOfWorkspace);
    // From inside the reach, a point past the limit is refused as before.
    let rig = x3();
    assert_eq!(
        rig.refusal(&move_to(&[(X, 0.0), (Y, 0.0), (Z, -301.0)])),
        OutOfWorkspace
    );
}
