//! Elbot (`elbot`): what the actions become on the wire, how the drives' reports change the
//! state, and the safety gates. The lines follow `docs/reference/devices/robot-elbot.md`.

mod common;

use common::{jog, move_to, End, Rig, HEALTHY_DRIVES};
use deltax_contract::{
    Axis, CommandOrigin, DeviceAction, ErrorCode, FirmwareJog, HomeState, KeepOut, LineClass,
    ProgramId, WorkFrame,
};
use Axis::{V, W, X, Y, Z};

const HOME_POSE: &str = "+000.000,+855.000,+875.000,-090.000,+000.000,+000.000";

fn homed() -> Rig {
    Rig::homed_robot("elbot", HOME_POSE)
}

fn program() -> CommandOrigin {
    CommandOrigin::Script {
        program: ProgramId::from("p1"),
    }
}

#[test]
fn connect_only_asks_and_reads_the_drives() {
    let mut rig = Rig::new("elbot");
    assert_eq!(rig.connect(HOME_POSE), ["M463", "Position", "Angle"]);
    let robot = rig.robot();
    assert_eq!(robot.motors_enabled, Some(true));
    assert!(!robot.stopped);
    let drives = robot.drives.as_ref().expect("Elbot reports its drives");
    assert_eq!(drives.fault, None);
    assert!(!drives.estop_pressed);
    // The six axes come from the position line.
    let position = robot.position.expect("position");
    assert_eq!(
        (position.y, position.z, position.w),
        (855.0, 875.0, Some(-90.0))
    );
}

#[test]
fn home_resumes_only_a_latched_robot_and_switches_the_drives_on() {
    let mut rig = Rig::connected_robot("elbot", HOME_POSE);
    assert_eq!(
        rig.home(HOME_POSE),
        [
            "M85",
            "G28",
            "G90",
            "M210 F50 A800 J255000 S0 E0",
            "Position",
            "Angle"
        ]
    );
    assert_eq!(rig.robot().homed, HomeState::Homed);
    assert!(rig.robot().position_trusted);

    // After STOP the emergency stop is latched: Home leaves it first.
    rig.hear("Delta:Stop");
    assert!(rig.robot().stopped);
    assert_eq!(
        rig.home(HOME_POSE),
        [
            "Emergency:Resume",
            "M85",
            "G28",
            "G90",
            "M210 F50 A800 J255000 S0 E0",
            "Position",
            "Angle"
        ]
    );
    assert!(!rig.robot().stopped);
}

#[test]
fn a_latch_found_at_connect_is_resumed_by_home() {
    let mut rig = Rig::new("elbot");
    let lines = rig.protocol.on_connect(&rig.safety, &rig.options);
    let latched = HEALTHY_DRIVES.replace("estop_latched=0", "estop_latched=1");
    let (_, end) = rig.exchange(&lines[0], &[&latched]);
    assert_eq!(end, End::Ok);
    assert!(rig.robot().stopped);
    // A bare read can complete on data alone. No arguments may turn it into a write.
    assert_eq!(rig.send("M214", &["CommandOrigin:UNCALIBRATED"]).1, End::Ok);
    for line in [
        "M216 F8", "M216F8", "M216 G28", "M430 S1", "M431 S1", "M462 S1",
    ] {
        assert!(rig.raw(line).is_err(), "{line}");
    }
    assert!(rig.raw("M463").is_ok());
    assert!(rig.raw("Position").is_ok());
    assert_eq!(rig.raw("M03 D1 W1").unwrap_err().code, ErrorCode::Stopped);
    let home = rig.lines(&DeviceAction::Home);
    assert_eq!(home[0], "Emergency:Resume");
}

#[test]
fn moves_carry_the_six_axes_and_their_motion() {
    let rig = homed();
    assert_eq!(
        rig.lines(&move_to(&[(X, 400.0), (Z, 300.0), (W, 180.0), (V, 45.0)])),
        ["G01 X400 Z300 W180 V45"]
    );
    // A turn is written as the pose it ends at, about the robot's axes (see below).
    assert_eq!(rig.lines(&jog(V, 5.0)), ["G01 X0 Y855 Z875 W-90 U0 V5"]);
    // Below the firmware's smallest move.
    assert_eq!(rig.refusal(&jog(X, 0.1)), ErrorCode::InvalidArgument);
    // The tilt U stays within ±90.
    assert_eq!(
        rig.refusal(&move_to(&[(Axis::U, 120.0)])),
        ErrorCode::OutOfWorkspace
    );
    assert_eq!(
        rig.refusal(&move_to(&[(X, 1200.0), (Axis::Y, 0.0)])),
        ErrorCode::OutOfWorkspace
    );
}

#[test]
fn only_a_pose_the_arm_cannot_get_to_is_out_of_reach() {
    let rig = homed();
    for (reply, code) in [
        (
            "Unknown:DesiredPoint is outside the moving area!",
            ErrorCode::OutOfWorkspace,
        ),
        (
            "Unknown:Linear move is unreachable or discontinuous!",
            ErrorCode::OutOfWorkspace,
        ),
        ("Unknown:Motors disabled", ErrorCode::DeviceRejected),
        ("Unknown:Gcode!", ErrorCode::DeviceRejected),
    ] {
        assert_eq!(rig.protocol.refusal(reply), code, "{reply}");
    }
}

#[test]
fn motors_off_and_the_stored_settings_are_the_operators() {
    let rig = homed();
    let off = DeviceAction::SetMotors { enabled: false };
    // The operator may (the panel asks first); a program or an AI client may not.
    assert_eq!(rig.lines(&off), ["M84"]);
    let refused = rig
        .protocol
        .encode(
            &off,
            &deltax_contract::EncodeCtx {
                state: &rig.state,
                safety: &rig.safety,
                options: &rig.options,
                origin: &program(),
                now_s: 0.0,
                baud: None,
            },
        )
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ConfirmRequired);
    for line in [
        "M84",
        "M86",
        "M208",
        "M209",
        "M500",
        "M502",
        "M461",
        "Emergency:Reset",
    ] {
        assert_eq!(
            rig.raw_from(line, &program()).unwrap_err().code,
            ErrorCode::ConfirmRequired,
            "{line}"
        );
        assert!(rig.raw(line).is_ok(), "{line} from the console");
    }
    // Switching the drives on is not.
    assert!(rig.raw_from("M85", &program()).is_ok());
}

#[test]
fn a_drive_fault_halts_the_robot_until_the_operator_clears_it() {
    let mut rig = homed();
    let out = rig.raw("G01 X100").unwrap();
    let (classes, end) = rig.exchange(&out, &["DriveFault:CODE=0x2310 NODE=3 SW=0x1608"]);
    assert!(matches!(classes[0], LineClass::Error { .. }), "{classes:?}");
    assert!(matches!(end, End::Failed(_)));
    let robot = rig.robot();
    assert_eq!(robot.homed, HomeState::Unknown);
    assert_eq!(
        robot.drives.as_ref().and_then(|d| d.fault.as_deref()),
        Some("DriveFault:CODE=0x2310 NODE=3 SW=0x1608")
    );
    // Home is refused while the fault stands.
    assert_eq!(rig.refusal(&DeviceAction::Home), ErrorCode::DriveFault);
    // M208 that cannot clear it fails; one that can clears it.
    let (_, end) = rig.send("M208", &["DriveFault:ResetFail"]);
    assert!(matches!(end, End::Failed(_)));
    assert!(rig.robot().drives.as_ref().unwrap().fault.is_some());
    let (_, end) = rig.send("M208", &["DriveFault:ResetOK"]);
    assert_eq!(end, End::Ok);
    assert_eq!(rig.robot().drives.as_ref().unwrap().fault, None);
    assert!(rig.encode(&DeviceAction::Home).is_ok());
}

#[test]
fn a_fault_reported_by_the_drive_state_also_counts() {
    let mut rig = homed();
    let (_, end) = rig.send(
        "M463",
        &[
            "MotorDiag:axis=J3 node=3 result=TIMEOUT index=0x6041 sub=0x00 elapsed_ms=50 timeout_ms=50",
            &HEALTHY_DRIVES.replace("fault=0", "fault=1"),
        ],
    );
    assert_eq!(end, End::Ok);
    assert!(rig.robot().drives.as_ref().unwrap().fault.is_some());
}

#[test]
fn motors_off_is_seen_in_the_drive_state() {
    let mut rig = homed();
    let report = HEALTHY_DRIVES
        .replace("maintenance_disabled=0", "maintenance_disabled=1")
        .replace("0x1637", "0x1640");
    rig.send("M463", &[&report]);
    assert_eq!(rig.robot().motors_enabled, Some(false));
    assert_eq!(
        rig.robot().drives.as_ref().unwrap().status_words,
        [Some(0x1640); 6]
    );
    let partial = HEALTHY_DRIVES.replace("valid=[1,1,1,1,1,1]", "valid=[1,0,1,1,1,1]");
    rig.send("M463", &[&partial]);
    let words = rig.robot().drives.as_ref().unwrap().status_words;
    assert_eq!(words[0], Some(0x1637));
    assert_eq!(words[1], None);
    assert_eq!(rig.robot().motors_enabled, Some(false));
    // A busy robot's samples say nothing.
    let busy = HEALTHY_DRIVES
        .replace("busy=0", "busy=1")
        .replace("valid=[1,1,1,1,1,1]", "valid=[0,0,0,0,0,0]");
    rig.send("M463", &[&busy]);
    assert_eq!(rig.robot().drives.as_ref().unwrap().status_words, [None; 6]);
    assert_eq!(rig.robot().motors_enabled, Some(false));
}

#[test]
fn refusals_without_a_prefix_fail_the_line() {
    let mut rig = homed();
    for reply in [
        "Delta:Robot is stopped or paused!",
        "DriveEnable:UNCALIBRATED RUN=M209",
        "EmergencyResumeFail:NODE=0 STEP=SYNC_PRE_ENABLE_POSE",
    ] {
        let out = rig.raw("G01 X10").unwrap();
        let (_, end) = rig.exchange(&out, &[reply]);
        assert!(matches!(end, End::Failed(_)), "{reply}");
    }
    // The emergency-stop button latches the stop.
    rig.hear("Delta:EStop Pressing!");
    assert!(rig.robot().stopped);
}

#[test]
fn tool_flange_outputs_are_not_the_arms() {
    let mut rig = homed();
    rig.run("M03 D0 W1 T1");
    assert_eq!(rig.robot().outputs[0].value, None);
    assert!(!rig.robot().end_effector.on);
    rig.run("M03 D0 W1");
    assert_eq!(rig.robot().outputs[0].value, Some(1.0));
    assert!(rig.robot().end_effector.on);
}

#[test]
fn io_reports_do_not_complete_a_read_from_the_other_bank() {
    let mut rig = homed();
    let (classes, end) = rig.send("M07 I1 I0 T1", &["I1 V0", "TI0 V0", "TI1 V1"]);
    assert_eq!(end, End::Ok);
    assert_eq!(classes[0], LineClass::Unsolicited);
    assert_eq!(classes[1], LineClass::Data { done: false });
    assert_eq!(rig.robot().inputs[1].value, Some(0.0));
    assert_eq!(rig.robot().flange_inputs[1].value, Some(1.0));
    let (_, end) = rig.send("M07 I0", &["TI0 V1"]);
    assert_eq!(end, End::Pending);
    assert_eq!(rig.robot().inputs[0].value, None);
}

#[test]
fn output_ranges_and_rejections_are_checked_before_changing_state() {
    let mut rig = homed();
    for line in [
        "M03 P2 W5",
        "M03 P0 W1.5",
        "M04 P1",
        "M04 P1 W65536",
        "M03 D2 W1 T1",
        "M05 P0 T1",
        "M07 A0 T1",
        "M07 I10",
        "M03 D1 T0 T1",
    ] {
        assert!(rig.raw(line).is_err(), "{line}");
    }
    rig.run("M04 P0 W65535");
    assert_eq!(rig.robot().outputs[8].word16, Some(65535));
    rig.send(
        "M03 P0 W9",
        &["Unknown:Arc-managed output requires ARC:RUN"],
    );
    assert_eq!(rig.robot().outputs[8].word16, Some(65535));
    assert_eq!(
        rig.run_action(&DeviceAction::SetOutput16 { index: 0, value: 0 }),
        ["M05 P0"]
    );
    assert_eq!(rig.robot().outputs[8].word16, None);
    assert_eq!(rig.robot().outputs[8].value, Some(0.0));
}

fn texts(out: Vec<deltax_contract::Outgoing>) -> Vec<String> {
    out.into_iter().map(|o| o.line).collect()
}

#[test]
fn hold_to_jog_uses_the_firmware_jog() {
    let mut rig = homed();
    assert_eq!(rig.protocol.firmware_jog_heartbeat_ms(), Some(100));
    let start = |rig: &Rig, axis, speed| {
        rig.firmware_jog(&FirmwareJog::Start { axis, speed })
            .map(texts)
    };
    assert_eq!(start(&rig, X, 20.0).unwrap(), ["Jog:START T1 F0 X20"]);
    assert_eq!(start(&rig, Z, -12.5).unwrap(), ["Jog:START T1 F0 Z-12.5"]);
    // W U V turn about the base axes: A B C on the wire, in degrees/s, at most 120.
    assert_eq!(start(&rig, W, 500.0).unwrap(), ["Jog:START T1 F0 A120"]);
    assert_eq!(start(&rig, V, -5.0).unwrap(), ["Jog:START T1 F0 C-5"]);
    // Along X Y Z at most 300 mm/s, and never above the speed cap.
    assert_eq!(start(&rig, X, 900.0).unwrap(), ["Jog:START T1 F0 X300"]);
    rig.safety.limit_speed = true;
    rig.safety.speed_limit = 50.0;
    assert_eq!(start(&rig, Z, -900.0).unwrap(), ["Jog:START T1 F0 Z-50"]);
    assert_eq!(start(&rig, W, 90.0).unwrap(), ["Jog:START T1 F0 A90"]);
    // The same limits for a raw line.
    assert_eq!(
        rig.raw("Jog:START T1 F0 X80").unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    rig.safety.limit_speed = false;
    assert_eq!(
        texts(rig.firmware_jog(&FirmwareJog::Beat).unwrap()),
        ["Jog:HEARTBEAT"]
    );
    assert_eq!(
        texts(rig.firmware_jog(&FirmwareJog::End).unwrap()),
        ["Jog:STOP", "Position", "Angle"]
    );
    // While it jogs, the app asks where it is.
    assert_eq!(
        texts(rig.firmware_jog(&FirmwareJog::Look).unwrap()),
        ["Position", "Angle"]
    );

    // On the wire: started, moving, stopped and read again.
    let (_, end) = rig.send("Jog:START T1 F0 X20", &["Jog:Started"]);
    assert_eq!(end, End::Ok);
    assert!(rig.robot().moving);
    rig.send("Jog:HEARTBEAT", &[]);
    let (_, end) = rig.send("Jog:STOP", &["Jog:Stopping", "Jog:Stopped USER"]);
    assert_eq!(end, End::Ok);
    assert!(!rig.robot().moving);

    // A refused jog fails its start line.
    let (_, end) = rig.send("Jog:START T1 F0 X20", &["Jog:Rejected BUSY"]);
    assert!(matches!(end, End::Failed(_)), "{end:?}");
    assert!(!rig.robot().moving);
}

#[test]
fn a_jog_waits_for_home_and_ends_with_a_question_after_stop() {
    let rig = Rig::connected_robot("elbot", HOME_POSE);
    let refused = rig
        .firmware_jog(&FirmwareJog::Start {
            axis: X,
            speed: 10.0,
        })
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotHomed);
    let mut rig = homed();
    rig.hear("Delta:Stop");
    assert_eq!(
        rig.firmware_jog(&FirmwareJog::Start {
            axis: X,
            speed: 10.0
        })
        .unwrap_err()
        .code,
        ErrorCode::Stopped
    );
    assert_eq!(
        texts(rig.firmware_jog(&FirmwareJog::End).unwrap()),
        ["Position", "Angle"]
    );
}

#[test]
fn the_arm_reaches_only_what_its_joints_allow() {
    let mut rig = homed();
    // At home every joint is at 0°, as the arm says.
    let joints = rig.robot().joints.expect("joint angles of the home pose");
    assert!(joints.iter().all(|q| q.abs() < 0.001), "{joints:?}");
    // The arm's own angles say which of its poses for one tool position it is in: with the
    // wrist straight, joints 4 and 6 turn about one axis and only the arm knows how they share
    // the turn.
    rig.send(
        "Angle",
        &["+000.000,+000.000,+000.000,+090.000,+000.000,-090.000"],
    );
    let joints = rig.robot().joints.expect("joint angles");
    assert!((joints[3] - 90.0).abs() < 0.001, "{joints:?}");
    // In the workspace's cylinder, but further than the arm stretches.
    assert_eq!(
        rig.refusal(&move_to(&[(X, 0.0), (Axis::Y, 1000.0), (Z, 1300.0)])),
        ErrorCode::OutOfWorkspace
    );
    // Within reach with the tool pointing down.
    let down = move_to(&[(Axis::Y, 700.0), (Z, 400.0), (W, 180.0)]);
    assert_eq!(rig.lines(&down), ["G01 Y700 Z400 W180"]);
    rig.run("G01 Y700 Z400 W180");
    rig.send(
        "Position",
        &["+000.000,+700.000,+400.000,+180.000,+000.000,+000.000"],
    );
    let joints = rig.robot().joints.expect("joint angles");
    assert!(joints[0].abs() < 0.001 && joints[4] < -10.0, "{joints:?}");
    // Joint moves stay within the joint limits.
    assert!(rig.raw("G07 X30 U-60").is_ok());
    let error = rig.raw("G07 Y140").expect_err("joint 2 stops at 135°");
    assert_eq!(error.code, ErrorCode::OutOfWorkspace);
    assert!(error.message.contains("joint 2"), "{}", error.message);
    // A straight line through the base column leaves the reach on the way.
    rig.run("G01 X-500 Y300 Z400 W180");
    rig.send(
        "Position",
        &["-500.000,+300.000,+400.000,+180.000,+000.000,+000.000"],
    );
    let error = rig
        .raw("G01 X500 Y-300")
        .expect_err("the line passes the base axis");
    assert_eq!(error.code, ErrorCode::OutOfWorkspace);
    assert!(error.message.contains("straight line"), "{}", error.message);
}

#[test]
fn a_joint_is_jogged_and_a_joint_move_is_read_back() {
    let mut rig = homed();
    let joint = |rig: &Rig, joint, speed| {
        rig.firmware_jog(&FirmwareJog::Joint { joint, speed })
            .map(texts)
    };
    // Joints counted from 0 on the wire, in degrees/s, at most 120.
    assert_eq!(joint(&rig, 1, 10.0).unwrap(), ["Jog:START T0 N0 Q10"]);
    assert_eq!(joint(&rig, 6, -500.0).unwrap(), ["Jog:START T0 N5 Q-120"]);
    assert_eq!(
        joint(&rig, 7, 10.0).unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        rig.raw("Jog:START T0 N2 Q150").unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    // At a limit, only the way back: joint 6 a whole turn round puts the tool where it was.
    rig.send(
        "Angle",
        &["+000.000,+000.000,+000.000,+000.000,+000.000,+360.000"],
    );
    assert_eq!(rig.robot().joints.map(|q| q[5]), Some(360.0));
    assert_eq!(
        joint(&rig, 6, 5.0).unwrap_err().code,
        ErrorCode::OutOfWorkspace
    );
    assert!(joint(&rig, 6, -5.0).is_ok());

    // After a move by joint angles the app reads the tool's pose and the angles back.
    let mut rig = homed();
    let out = rig.raw("G07 X30").expect("a joint move");
    let (_, end) = rig.exchange(&out, &["Ok"]);
    assert_eq!(end, End::Ok);
    let asked: Vec<String> = rig
        .protocol
        .follow_up(&rig.state, "G07 X30", &rig.safety)
        .into_iter()
        .map(|o| o.line)
        .collect();
    assert_eq!(asked, ["Position", "Angle"]);
}

#[test]
fn the_tool_turns_on_past_half_a_turn() {
    // Tool straight down: W is at 180, the edge of its range.
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    // W+ goes on to −175 instead of being refused at 185; V the same the other way.
    rig.act(&jog(W, 5.0), &[&["Ok"]]);
    assert_eq!(rig.robot().position.and_then(|p| p.w), Some(-175.0));
    rig.act(&jog(W, -10.0), &[&["Ok"]]);
    assert_eq!(rig.robot().position.and_then(|p| p.w), Some(175.0));
    rig.act(&jog(V, -185.0), &[&["Ok"]]);
    assert_eq!(rig.robot().position.and_then(|p| p.v), Some(175.0));
    // U is not wrapped: past ±90 the arm is turned another way, and that is refused.
    assert_eq!(
        rig.refusal(&move_to(&[(Axis::U, 95.0)])),
        ErrorCode::OutOfWorkspace
    );
}

/// The direction the tool points (its Z) for the pose's W U V.
fn pointing(rig: &Rig) -> [f64; 3] {
    let p = rig.robot().position.unwrap();
    let r = deltax_protocol::arm::rotation([p.w.unwrap(), p.u.unwrap(), p.v.unwrap()]);
    [r[0][2], r[1][2], r[2][2]]
}

#[test]
fn a_click_in_the_robots_frame_turns_about_the_robots_axes_through_the_tip() {
    // A tool off the flange's axis, tilted and turned: the angles W U V no longer line up
    // with the robot's axes, so adding a step to one would turn about another axis.
    let mut rig = Rig::homed_robot(
        "elbot",
        "+000.000,+700.000,+500.000,+160.000,+020.000,+030.000",
    );
    rig.options.tool_length = Some(120.0);
    rig.options.tool_offset = Some([30.0, 0.0]);
    rig.run("G04 P1");
    let tip = |rig: &Rig| {
        let p = rig.robot().position.unwrap();
        [p.x, p.y, p.z]
    };
    let close =
        |a: [f64; 3], b: [f64; 3], tolerance: f64| (0..3).all(|i| (a[i] - b[i]).abs() < tolerance);
    let angle = |a: [f64; 3], b: [f64; 3]| {
        let dot: f64 = (0..3).map(|i| a[i] * b[i]).sum();
        dot.clamp(-1.0, 1.0).acos().to_degrees()
    };
    let start = tip(&rig);
    // About the robot's Z (V), X (W) and Y (U): the pointing keeps its part along that axis
    // and turns by the step; the tip stays where it is.
    for (axis, index) in [(V, 2), (W, 0), (Axis::U, 1)] {
        let before = pointing(&rig);
        rig.run_action(&jog(axis, 10.0));
        let after = pointing(&rig);
        assert!(close(tip(&rig), start, 0.01), "{axis:?}: {:?}", tip(&rig));
        assert!(
            (after[index] - before[index]).abs() < 1e-3,
            "{axis:?}: {before:?} -> {after:?}"
        );
        // The pointing's turn about that axis: its part across the axis turned 10°.
        let across = |d: [f64; 3]| {
            let mut d = d;
            d[index] = 0.0;
            let n = (0..3).map(|i| d[i] * d[i]).sum::<f64>().sqrt();
            d.map(|c| c / n)
        };
        let turned = angle(across(before), across(after));
        assert!((turned - 10.0).abs() < 0.05, "{axis:?} turned {turned}");
    }
}

#[test]
fn a_tool_is_moved_read_and_jogged_at_its_tip() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    rig.options.tool_length = Some(100.0);
    // The next line written takes the tool: the position is of its tip, 100 mm below.
    rig.run("G04 P1");
    let at = |rig: &Rig| {
        let p = rig.robot().position.unwrap();
        (p.x, p.y, p.z, p.v)
    };
    assert_eq!(at(&rig), (0.0, 740.0, 660.0, Some(0.0)));
    // A move of the tip goes on the wire as the flange's, with all six axes.
    assert_eq!(
        rig.run("G01 X100 Y600 Z300 W180 U0 V0 F100"),
        ["G01 X100 Y600 Z400 W180 U0 V0 F100"]
    );
    assert_eq!(at(&rig), (100.0, 600.0, 300.0, Some(0.0)));
    assert_eq!(rig.run("G01 Z320"), ["G01 X100 Y600 Z420 W180 U0 V0"]);

    // A tool off the flange's axis: turning about Z keeps the tip, the flange swings.
    rig.options.tool_offset = Some([50.0, 0.0]);
    rig.run("G04 P1");
    assert_eq!(at(&rig), (150.0, 600.0, 320.0, Some(0.0)));
    // A turn keeps the tip where it is all the way: played from the joint buffer.
    assert_eq!(
        play(&mut rig, "G01 V90").last().unwrap(),
        "G120 P0 H100.000"
    );
    assert_eq!(at(&rig), (150.0, 600.0, 320.0, Some(90.0)));
    // What the robot reports is its flange: read as the tip.
    rig.send(
        "Position",
        &["+150.000,+550.000,+420.000,+180.000,+000.000,+090.000"],
    );
    assert_eq!(at(&rig), (150.0, 600.0, 320.0, Some(90.0)));

    // Relative moves along X Y Z move both alike; a relative turn would swing the tip.
    rig.run("G91");
    assert_eq!(rig.run("G01 X5"), ["G01 X5"]);
    assert_eq!(
        rig.admit("G01 V10").unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    rig.run("G90");
    assert_eq!(at(&rig), (155.0, 600.0, 320.0, Some(90.0)));

    // A click on V turns about the tip too: written as the pose it ends at.
    let lines = rig.run_action(&jog(V, 10.0));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("G01 X"), "{lines:?}");
    assert!(lines[0].contains(" V100"), "{lines:?}");
    let p = rig.robot().position.unwrap();
    assert_eq!((p.x, p.y, p.z), (155.0, 600.0, 320.0));
    play(&mut rig, "G01 V90");

    // A held jog turns about the tip.
    assert_eq!(
        texts(
            rig.firmware_jog(&FirmwareJog::Start {
                axis: V,
                speed: 10.0
            })
            .unwrap()
        ),
        ["Jog:START T1 F0 C10 I50 J0 K100"]
    );

    // Without a tool the flange is the tip again.
    rig.options.tool_length = None;
    rig.options.tool_offset = None;
    rig.run("G04 P1");
    assert_eq!(at(&rig), (155.0, 550.0, 420.0, Some(90.0)));
}

#[test]
fn a_jog_in_the_tools_frame_goes_along_and_about_the_tool() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    rig.options.tool_length = Some(100.0);
    rig.run("G04 P1");
    let tool_jog = |axis, distance| DeviceAction::ToolJog {
        axis,
        distance,
        feed: None,
    };
    let at = |rig: &Rig| {
        let p = rig.robot().position.unwrap();
        (p.x, p.y, p.z, p.w, p.v)
    };
    // The tool points down: along its Z is down, and the tip goes there.
    let lines = rig.run_action(&tool_jog(Z, 10.0));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(at(&rig), (0.0, 740.0, 650.0, Some(180.0), Some(0.0)));
    // Turned over, the tool's Y runs against the robot's.
    rig.run_action(&tool_jog(Y, 5.0));
    assert_eq!(at(&rig), (0.0, 735.0, 650.0, Some(180.0), Some(0.0)));
    // About the tool's own axis, at its tip: the tip stays.
    rig.run_action(&tool_jog(V, 10.0));
    assert_eq!(at(&rig), (0.0, 735.0, 650.0, Some(180.0), Some(-10.0)));

    // Held: the firmware's tool frame, turning about the tip.
    let start = rig
        .firmware_jog(&FirmwareJog::Tool {
            axis: Z,
            speed: 20.0,
        })
        .unwrap();
    assert_eq!(texts(start), ["Jog:START T1 F1 Z20 I0 J0 K100"]);
    // The robot's axes stay F0.
    let start = rig
        .firmware_jog(&FirmwareJog::Start {
            axis: Z,
            speed: 20.0,
        })
        .unwrap();
    assert_eq!(texts(start), ["Jog:START T1 F0 Z20 I0 J0 K100"]);
}

#[test]
fn a_delta_does_not_jog_in_a_tools_frame() {
    let rig = Rig::homed_robot("delta-x-3", "0.00,0.00,-291.28");
    let refused = rig.encode(&DeviceAction::ToolJog {
        axis: Z,
        distance: 5.0,
        feed: None,
    });
    assert_eq!(refused.unwrap_err().code, ErrorCode::Unsupported);
}

fn frame(name: &str, origin: [f64; 3], x_point: [f64; 3], plane_point: [f64; 3]) -> WorkFrame {
    WorkFrame {
        name: name.into(),
        origin,
        x_point,
        plane_point,
    }
}

#[test]
fn frame_jog_turns_at_the_tip_without_changing_the_program_frame() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    let action = |axis| DeviceAction::FrameJog {
        axis,
        distance: 5.0,
        feed: None,
        frame: "Jig".into(),
    };
    assert!(rig.encode(&action(X)).is_err());
    rig.options.frames = vec![frame(
        "Jig",
        [10.0, 0.0, 0.0],
        [10.0, 100.0, 0.0],
        [-90.0, 0.0, 0.0],
    )];
    rig.options.frame_name = Some("Jig".into());
    rig.run("G91");
    let lines = rig.run_action(&action(X));
    assert_eq!(lines.first().unwrap(), "G90");
    assert!(lines.iter().any(|line| line == "G91"));
    assert!(!rig.robot().absolute);
    assert_eq!(rig.robot().position.unwrap().y, 745.0);
    rig.run_action(&action(W));
    let p = rig.robot().position.unwrap();
    assert_eq!((p.x, p.y, p.z, p.u), (0.0, 745.0, 760.0, Some(5.0)));
    assert_eq!(rig.options.frame_name.as_deref(), Some("Jig"));
    rig.hear("Delta:EStop Pressing!");
    assert_eq!(rig.refusal(&action(X)), ErrorCode::Stopped);
}

#[test]
fn a_joint_move_is_absolute_whatever_the_mode() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    let turn = |joint: usize, to| {
        let mut joints = [None; 6];
        joints[joint] = Some(to);
        DeviceAction::MoveJoints { joints, feed: None }
    };
    assert_eq!(
        rig.run_action(&turn(0, 35.0)),
        ["G07 X35", "Position", "Angle"]
    );
    rig.run("G91");
    assert_eq!(
        rig.run_action(&turn(0, 36.0)),
        ["G90", "G07 X36", "G91", "Position", "Angle"]
    );
    assert!(!rig.robot().absolute);
    // A line that turns by an amount is held to the limits from where the joint is.
    let robot = rig.state.robot.as_mut().unwrap();
    robot.joints = Some([36.0, 0.0, 0.0, 0.0, -90.0, 0.0]);
    robot.position_trusted = true;
    let limit = rig.robot().joints.unwrap()[0] + 1000.0;
    assert_eq!(
        rig.raw(&format!("G07 X{limit}")).unwrap_err().code,
        ErrorCode::OutOfWorkspace
    );
    assert!(rig.raw("G07 X-60").is_ok());
    // Beyond its limits, no joint at all, not a number.
    for joints in [
        [Some(500.0), None, None, None, None, None],
        [None; 6],
        [Some(f64::NAN), None, None, None, None, None],
    ] {
        assert!(rig
            .encode(&DeviceAction::MoveJoints { joints, feed: None })
            .is_err());
    }
}

#[test]
fn a_program_writes_its_moves_in_a_work_frame() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    // A jig turned a quarter about Z: its X runs along the robot's Y.
    rig.options.frames = vec![frame(
        "Jig",
        [100.0, 600.0, 300.0],
        [100.0, 700.0, 300.0],
        [0.0, 600.0, 300.0],
    )];
    rig.options.frame_name = Some("Jig".into());
    assert_eq!(
        rig.run("G01 X10 Y20 Z5 W180 U0 V0 F100"),
        ["G01 X80 Y610 Z305 W180 U0 V90 F100"]
    );
    // Words left out keep where the tool is in the frame.
    assert_eq!(rig.run("G01 Z50"), ["G01 X80 Y610 Z350 W180 U0 V90"]);
    // A level frame turns an arc's end and centre with it.
    assert_eq!(rig.run("G01 X0 Y0 Z5"), ["G01 X100 Y600 Z305 W180 U0 V90"]);
    assert_eq!(rig.run("G02 X20 Y0 I10 J0"), ["G02 X100 Y620 I0 J10"]);
    // A relative step goes along the frame's axes.
    rig.run("G91");
    assert_eq!(rig.run("G01 X10"), ["G01 X0 Y10"]);
    assert_eq!(
        rig.admit("G01 V10").unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    rig.run("G90");
    // Questions, other lines and joint moves are not in the frame.
    assert_eq!(rig.run("G04 P1"), ["G04 P1"]);
    // Typed actions (Go to, a jog) stay in the robot's own coordinates.
    assert_eq!(
        rig.run_action(&move_to(&[(X, 0.0), (Y, 700.0), (Z, 400.0)])),
        rig.lines(&move_to(&[(X, 0.0), (Y, 700.0), (Z, 400.0)]))
    );
    let p = rig.robot().position.unwrap();
    assert_eq!((p.x, p.y, p.z), (0.0, 700.0, 400.0));
    // A conveyor is followed in the robot's own coordinates.
    assert_eq!(
        rig.admit("SYNC (10, 0, 0)").unwrap_err().code,
        ErrorCode::InvalidArgument
    );

    // A tool and a frame: the line is of the tip in the frame, the wire of the flange.
    rig.options.tool_length = Some(100.0);
    rig.run("G04 P1");
    assert_eq!(
        rig.run("G01 X10 Y20 Z5 W180 U0 V0"),
        ["G01 X80 Y610 Z405 W180 U0 V90"]
    );

    // A tilted frame: the turn goes with it; an arc, which runs in the robot's XY plane, is
    // refused.
    rig.options.tool_length = None;
    rig.options.frames = vec![frame(
        "Ramp",
        [0.0, 600.0, 300.0],
        [100.0, 600.0, 300.0],
        [0.0, 700.0, 400.0],
    )];
    rig.options.frame_name = Some("Ramp".into());
    rig.run("G04 P1");
    let written = rig.run("G01 X0 Y100 Z0 W180 U0 V0");
    assert_eq!(written, ["G01 X0 Y670.711 Z370.711 W-135 U0 V0"]);
    assert_eq!(
        rig.admit("G02 X20 Y0 I10 J0").unwrap_err().code,
        ErrorCode::InvalidArgument
    );

    // Back in the robot's own coordinates.
    rig.options.frame_name = None;
    assert_eq!(rig.run("G01 X0 Y700 Z400"), ["G01 X0 Y700 Z400"]);
}

#[test]
fn a_delta_has_no_work_frames_but_still_answers() {
    let mut rig = Rig::homed_robot("delta-x-3", "0,0,-750,0");
    rig.options.frames = vec![frame(
        "Jig",
        [0.0, 0.0, -800.0],
        [100.0, 0.0, -800.0],
        [0.0, 100.0, -800.0],
    )];
    rig.options.frame_name = Some("Jig".into());
    assert_eq!(
        rig.admit("G01 X10").unwrap_err().code,
        ErrorCode::Unsupported
    );
    assert!(rig.admit("Position").is_ok());
}

fn keep_out(name: &str, x: [f64; 2], y: [f64; 2], top_z: f64) -> KeepOut {
    KeepOut {
        name: name.into(),
        x_min: x[0],
        x_max: x[1],
        y_min: y[0],
        y_max: y[1],
        top_z,
    }
}

#[test]
fn a_move_into_the_table_or_a_keep_out_box_is_refused_before_it_is_sent() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    rig.options.table_z = Some(300.0);
    rig.options.keep_out = vec![keep_out("Feeder", [-50.0, 50.0], [600.0, 700.0], 400.0)];
    let refused = |rig: &mut Rig, line: &str| {
        let sent = rig.sent.len();
        let error = rig.admit(line).unwrap_err();
        assert_eq!(error.code, ErrorCode::OutOfWorkspace, "{line}: {error:?}");
        assert_eq!(rig.sent.len(), sent, "{line} was sent");
        error.message
    };
    // Down to the table, and a pen's millimetre into it, but not further.
    assert_eq!(rig.run("G01 Z299.5"), ["G01 Z299.5"]);
    assert!(refused(&mut rig, "G01 Z298").contains("below the table"));
    // Across into a box below its top; over it is fine, down into it is not.
    rig.run("G01 Z350");
    assert!(refused(&mut rig, "G01 Y650").contains("\"Feeder\""));
    rig.run("G01 Z450");
    rig.run("G01 Y650");
    rig.run("G01 Z410");
    refused(&mut rig, "G01 Z390");
    // A box drawn where the tool already is: it may leave, or rise, but not go deeper.
    // Straight from above it down past its corner would cut it.
    refused(&mut rig, "G01 Y740 Z350");
    rig.run("G01 Y740");
    rig.run("G01 Z350");
    rig.options.keep_out = vec![keep_out("Fence", [-50.0, 50.0], [700.0, 800.0], 400.0)];
    assert_eq!(rig.run("G01 Z360"), ["G01 Z360"]);
    refused(&mut rig, "G01 Z340");
    rig.run("G01 Y850");
    // An arc is checked along its way, not only at its ends: a full circle round (50, 850)
    // passes (100, 850).
    rig.options.keep_out = vec![keep_out("Post", [95.0, 105.0], [840.0, 860.0], 400.0)];
    rig.run("G01 X0 Y850 Z360");
    assert!(refused(&mut rig, "G02 X0 Y850 I50 J0").contains("\"Post\""));
    // A relative step is checked where it ends up.
    rig.options.keep_out.clear();
    rig.run("G91");
    refused(&mut rig, "G01 Z-70");
    rig.run("G90");
    // With a tool, the tip is what must keep out: the flange stays 100 mm above it.
    rig.options.tool_length = Some(100.0);
    rig.run("G04 P1");
    let tip = rig.robot().position.unwrap();
    assert_eq!(tip.z, 260.0);
    // The tip starts below the table now, so it may only come up.
    refused(&mut rig, "G01 Z250");
    assert_eq!(rig.run("G01 Z310"), ["G01 X0 Y850 Z410 W180 U0 V0"]);
    refused(&mut rig, "G01 Z298");
    // Without a table and boxes nothing is refused.
    rig.options.table_z = None;
    assert_eq!(rig.run("G01 Z200"), ["G01 X0 Y850 Z300 W180 U0 V0"]);
}

#[test]
fn the_speed_cap_holds_at_a_turning_tools_tip() {
    use deltax_protocol::arm::rotation;
    // From the Ready pose: at Home the wrist is straight and cannot turn about Z on the way.
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    rig.options.tool_offset = Some([50.0, 0.0]);
    rig.run("G04 P1");
    rig.safety.limit_speed = true;
    rig.safety.speed_limit = 50.0;
    let tip = rig.robot().position.unwrap();
    let turn0 = [tip.w.unwrap(), tip.u.unwrap(), tip.v.unwrap()];
    let turn1 = [turn0[0], turn0[1], turn0[2] + 90.0];
    let tool = [50.0, 0.0, 0.0];
    let reach = |turn: [f64; 3]| {
        let r = rotation(turn);
        [0, 1, 2].map(|i| r[i][0] * tool[0] + r[i][1] * tool[1] + r[i][2] * tool[2])
    };
    let (r0, r1) = (reach(turn0), reach(turn1));
    // The flange goes 10 mm along X while the tool swings its tip a quarter turn round it.
    let flange0 = [tip.x - r0[0], tip.y - r0[1], tip.z - r0[2]];
    let tip1 = [0, 1, 2].map(|i| flange0[i] + if i == 0 { 10.0 } else { 0.0 } + r1[i]);
    let line = format!(
        "G01 X{:.3} Y{:.3} Z{:.3} W{} U{} V{} F50",
        tip1[0], tip1[1], tip1[2], turn1[0], turn1[1], turn1[2]
    );
    // The tip goes straight, 10 mm, while the tool turns a quarter turn: the turn (at most
    // 90 °/s) and the cap time it, and the speed kept for later moves is the cap.
    let sent = play(&mut rig, &line);
    assert_eq!(sent[0], "G01 F50");
    let samples = begin_count(&sent);
    assert!(samples >= 100, "{sent:?}");
    // Moving without a turn, tip and flange go alike and the cap stays.
    let line = format!("G01 X{:.3} F50", tip1[0] + 10.0);
    assert!(rig.run(&line)[0].ends_with("F50"), "{line}");
}

#[test]
fn a_delta_keeps_out_of_its_table_and_boxes_too() {
    let mut rig = Rig::homed_robot("delta-x-3", "0,0,-750,0");
    rig.run("G01 Z-350");
    rig.options.table_z = Some(-420.0);
    rig.options.keep_out = vec![keep_out("Camera", [40.0, 80.0], [-20.0, 20.0], -360.0)];
    assert_eq!(rig.run("G01 Z-420.5"), ["G01 Z-420.5"]);
    assert_eq!(
        rig.admit("G01 Z-422").unwrap_err().code,
        ErrorCode::OutOfWorkspace
    );
    rig.run("G01 Z-370");
    assert_eq!(
        rig.admit("G01 X100").unwrap_err().code,
        ErrorCode::OutOfWorkspace
    );
    rig.run("G01 Z-350");
    assert_eq!(rig.run("G01 X100"), ["G01 X100"]);
}

#[test]
fn a_line_queued_behind_a_move_is_checked_from_where_that_move_ends() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    rig.options.keep_out = vec![keep_out("Feeder", [-50.0, 50.0], [600.0, 700.0], 400.0)];
    // Over the feeder; not run yet.
    let first = rig.admit("G01 Y650 Z450").unwrap();
    // Straight down from where the robot is now would miss the feeder; from where the
    // queued move leaves it, it goes in.
    let error = rig.admit("G01 Z390").unwrap_err();
    assert_eq!(error.code, ErrorCode::OutOfWorkspace, "{error:?}");
    assert!(error.message.contains("\"Feeder\""), "{error:?}");
    // Away from it first, then down, is fine.
    let away = rig.admit("G01 Y850").unwrap();
    let down = rig.admit("G01 Z390").unwrap();
    // As the moves end, the last one queued is still waiting; after it, nothing is.
    rig.exchange(&first[0], &["Ok"]);
    assert!(rig.robot().queued_end.is_some());
    rig.exchange(&away[0], &["Ok"]);
    rig.exchange(&down[0], &["Ok"]);
    assert_eq!(rig.robot().queued_end, None);
    let at = rig.robot().position.unwrap();
    assert_eq!((at.y, at.z), (850.0, 390.0));
}

/// What the Elbot firmware answers each line of a move played from its joint buffer (and
/// `Ok` to the others), as the device page and the simulator do.
fn firmware_answer(line: &str) -> Vec<String> {
    let word = |letter: char| {
        line.split_whitespace()
            .skip(1)
            .find_map(|w| w.strip_prefix(letter))
            .unwrap_or("0")
            .to_string()
    };
    let head = line.split_whitespace().next().unwrap_or_default();
    match head {
        "EBUF:BEGIN" => vec![format!(
            "EBUF:READY P0 N{} H100.000 MAX6000 J{} K0 C0",
            word('N'),
            word('J')
        )],
        "EBUF:BLOCK" => vec![format!(
            "EBUF:BLOCKOK P0 I{} N{} REC{}",
            word('I'),
            word('N'),
            word('N')
        )],
        "EBUF:END" => vec!["EBUF:DONE P0 N1".into()],
        "G120" => vec![
            "EBUF:STARTED P0".into(),
            "EBUF:PATHDONE P0".into(),
            "EBUF:FINISHED P0".into(),
        ],
        "ARC:ARM" => vec![format!("ARC:ARMED J{}", word('J'))],
        "ARC:CLEAR" => vec!["ARC:CLEARED J0".into()],
        "ARC:RUN" => {
            let j = word('J');
            vec![
                format!("ARC:IGNITING J{j}"),
                format!("ARC:ARCOK J{j}"),
                format!("ARC:ACTIVE J{j}"),
                "EBUF:STARTED P0".into(),
                "EBUF:PATHDONE P0".into(),
                format!("ARC:ENDING J{j}"),
                "EBUF:FINISHED P0".into(),
                format!("ARC:DONE J{j}"),
            ]
        }
        _ => vec!["Ok".into()],
    }
}

/// Admit `line`, answer what it became as the firmware does, and check the uploaded blocks.
fn play(rig: &mut Rig, line: &str) -> Vec<String> {
    let outs = rig
        .admit(line)
        .unwrap_or_else(|error| panic!("{line:?} was refused: {error:?}"));
    for out in &outs {
        if out.line.starts_with("EBUF:BLOCK") {
            check_block(&out.line, out.payload.as_deref());
        } else {
            assert_eq!(out.payload, None, "{}", out.line);
        }
        let replies = firmware_answer(&out.line);
        let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
        let (classes, end) = rig.exchange(out, &replies);
        assert_eq!(end, End::Ok, "{} answered {classes:?}", out.line);
    }
    outs.into_iter().map(|out| out.line).collect()
}

fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for byte in data {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn check_block(line: &str, payload: Option<&[u8]>) {
    let payload = payload.unwrap_or_else(|| panic!("{line} carries no bytes"));
    let n: usize = line
        .split_whitespace()
        .find_map(|w| w.strip_prefix('N'))
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=128).contains(&n), "{line}");
    assert_eq!(payload.len(), n * 32, "{line}");
    assert!(
        line.ends_with(&format!(" C{:04X}", crc16(payload))),
        "{line}"
    );
}

/// The joint angles (degrees) of every sample uploaded by `lines`' blocks.
fn uploaded(outs: &[deltax_contract::Outgoing]) -> Vec<[f64; 6]> {
    outs.iter()
        .filter_map(|out| out.payload.as_deref())
        .flat_map(|bytes| bytes.chunks(32))
        .map(|sample| {
            let f = |i: usize| f32::from_le_bytes(sample[i * 4..i * 4 + 4].try_into().unwrap());
            assert!(f(6) >= 0.0);
            assert_eq!(&sample[28..32], &[0, 0, 0, 0]);
            [0, 1, 2, 3, 4, 5].map(|i| f64::from(f(i)).to_degrees())
        })
        .collect()
}

fn begin_count(lines: &[String]) -> usize {
    lines
        .iter()
        .find(|l| l.starts_with("EBUF:BEGIN"))
        .and_then(|l| l.split_whitespace().find_map(|w| w.strip_prefix('N')))
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn a_turning_tools_tip_is_played_from_the_joint_buffer() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    rig.options.tool_length = Some(150.0);
    rig.options.tool_offset = Some([40.0, 0.0]);
    rig.run("G04 P1");
    let start = rig.robot().joints.unwrap();
    // Down and along while the tool turns a quarter turn about Z.
    let outs = rig.admit("G01 X100 Y600 Z350 W180 U0 V90 F100").unwrap();
    let lines: Vec<&str> = outs.iter().map(|o| o.line.as_str()).collect();
    assert_eq!(lines[0], "G01 F100");
    assert!(lines[1].starts_with("EBUF:BEGIN P0 N"), "{lines:?}");
    assert!(lines[1].ends_with(" H100.000 S1 T1 J1 K0 C0") || lines[1].contains(" S1 T1 J"));
    assert_eq!(lines[lines.len() - 2], "EBUF:END P0");
    assert_eq!(lines[lines.len() - 1], "G120 P0 H100.000");
    let samples = uploaded(&outs);
    assert_eq!(
        samples.len(),
        begin_count(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>())
    );
    // It starts where the arm is (the firmware refuses more than 0.5° off) and at rest.
    for j in 0..6 {
        assert!(
            (samples[0][j] - start[j]).abs() < 0.01,
            "{:?} {start:?}",
            samples[0]
        );
        assert!((samples[1][j] - samples[0][j]).abs() < 0.01);
    }
    // Every line but the run is answered at once; the run takes the move's time.
    let run = outs.last().unwrap();
    assert!(run.timeout_ms > outs[1].timeout_ms);
    // Played: the tip is where the line said, the joints are the last sample's.
    for out in &outs {
        let replies = firmware_answer(&out.line);
        let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
        assert_eq!(rig.exchange(out, &replies).1, End::Ok, "{}", out.line);
    }
    let p = rig.robot().position.unwrap();
    assert_eq!((p.x, p.y, p.z, p.v), (100.0, 600.0, 350.0, Some(90.0)));
    assert!(rig.robot().position_trusted);
    let end = rig.robot().joints.unwrap();
    let last = samples.last().unwrap();
    assert!(
        (0..6).all(|j| (end[j] - last[j]).abs() < 0.01),
        "{end:?} {last:?}"
    );
    assert_eq!(rig.robot().motion.feed, Some(100.0));

    // A move that does not turn the tool runs the flange straight, as before.
    assert_eq!(rig.run("G01 Z360"), ["G01 X100 Y560 Z510 W180 U0 V90"]);
    // Without a tool a turn is the firmware's own move too.
    rig.options.tool_length = None;
    rig.options.tool_offset = None;
    rig.run("G04 P1");
    let lines = rig.run("G01 V0");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("G01 "), "{lines:?}");

    // The buffer's lines are the app's own: typed, the upload and the run are refused.
    for line in [
        "G120 P0 H100",
        "EBUF:BEGIN P0 N10 H100 S1 T1 J1 K0 C0",
        "EBUF:END P0",
        "ARC:ARM T0 U0 V1 Q0 R0 D2 I0 A1000 B0 L1000 S0 E0 J1",
        "ARC:RUN J1 P0 H100",
    ] {
        assert_eq!(
            rig.admit(line).unwrap_err().code,
            ErrorCode::InvalidArgument,
            "{line}"
        );
    }
    assert!(rig.admit("EBUF:STATUS").is_ok());
    assert!(rig.admit("ARC:STATE").is_ok());
}

#[test]
fn a_move_played_from_the_buffer_is_checked_like_any_other() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    rig.options.tool_offset = Some([50.0, 0.0]);
    rig.run("G04 P1");
    // Its own path into a box, the table under it, a pose the arm cannot reach.
    rig.options.keep_out = vec![keep_out("Feeder", [-50.0, 50.0], [600.0, 700.0], 400.0)];
    let error = rig.admit("G01 X0 Y650 Z350 W180 U0 V90").unwrap_err();
    assert_eq!(error.code, ErrorCode::OutOfWorkspace);
    assert!(error.message.contains("\"Feeder\""), "{error:?}");
    rig.options.keep_out.clear();
    rig.options.table_z = Some(400.0);
    let error = rig.admit("G01 Z390 V45").unwrap_err();
    assert!(error.message.contains("below the table"), "{error:?}");
    rig.options.table_z = None;
    let error = rig.admit("G01 X0 Y1600 Z300 V90").unwrap_err();
    assert_eq!(error.code, ErrorCode::OutOfWorkspace, "{error:?}");
    // Relative, it is refused; stopped, too.
    rig.run("G91");
    assert_eq!(
        rig.admit("G01 X5 OUT D2").unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    rig.run("G90");
    // A move queued behind it starts where it ends.
    let first = rig.admit("G01 X50 Y700 Z600 V90").unwrap();
    assert!(first.last().unwrap().line.starts_with("G120"));
    let second = rig.admit("G01 X0 V0").unwrap();
    assert!(second.last().unwrap().line.starts_with("G120"));
    let joints_second = uploaded(&second)[0];
    let joints_first_end = *uploaded(&first).last().unwrap();
    assert!((0..6).all(|j| (joints_second[j] - joints_first_end[j]).abs() < 0.05));
}

#[test]
fn an_output_on_a_path_is_switched_by_the_firmwares_watch() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    rig.options.tool_length = Some(100.0);
    rig.run("G04 P1");
    // A straight pass with the gun on: the tool does not turn, the path is still the app's.
    let outs = rig
        .admit("G01 X100 Y740 Z600 F80 OUT D2 S200 E100")
        .unwrap();
    let lines: Vec<&str> = outs.iter().map(|o| o.line.as_str()).collect();
    let n = lines.len();
    let job = lines[n - 1]
        .split_whitespace()
        .find_map(|w| w.strip_prefix('J'))
        .unwrap()
        .to_string();
    assert_eq!(
        lines[n - 2],
        format!("ARC:ARM T0 U0 V1 Q0 R0 D2 I0 A1000 B0 L1000 S200 E100 J{job}")
    );
    assert_eq!(lines[n - 1], format!("ARC:RUN J{job} P0 H100.000"));
    assert!(lines.iter().any(|l| l.starts_with("EBUF:BEGIN")));
    // While the watch is armed and while the path plays, the app keeps up its beat.
    for line in &lines[n - 2..] {
        assert_eq!(
            rig.protocol.keep_alive(line),
            Some((format!("ARC:HB J{job}"), 250)),
            "{line}"
        );
    }
    assert_eq!(rig.protocol.keep_alive(lines[0]), None);
    // The run's time limit counts the delays.
    for out in &outs {
        let replies = firmware_answer(&out.line);
        let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
        assert_eq!(rig.exchange(out, &replies).1, End::Ok, "{}", out.line);
    }
    let p = rig.robot().position.unwrap();
    assert_eq!((p.x, p.y, p.z), (100.0, 740.0, 600.0));

    // An arc with the output on the tool flange.
    let lines = play(&mut rig, "G02 X0 Y740 I-50 J0 OUT D1 T1");
    assert!(
        lines[lines.len() - 2].starts_with("ARC:ARM T1 U0 V1 Q0 R0 D1 "),
        "{lines:?}"
    );
    let p = rig.robot().position.unwrap();
    assert_eq!((p.x, p.y, p.z), (0.0, 740.0, 600.0));

    // An arc's J is its centre, not the jerk the speed line keeps for later moves.
    let lines = play(&mut rig, "G03 X50 Y690 I0 J-50 F80 OUT D1");
    assert_eq!(lines[0], "G01 F80", "{lines:?}");
    let p = rig.robot().position.unwrap();
    assert_eq!((p.x, p.y, p.z), (50.0, 690.0, 600.0));

    // The watch faults part way (a missed beat): the move fails, where the arm is must be
    // read, and the next path clears the watch first.
    let outs = rig.admit("G01 X100 OUT D2").unwrap();
    let (run, upload) = outs.split_last().unwrap();
    for out in upload {
        let replies = firmware_answer(&out.line);
        let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
        rig.exchange(out, &replies);
    }
    let (_, end) = rig.exchange(
        run,
        &[
            "ARC:IGNITING J9",
            "ARC:ACTIVE J9",
            "ARC:FAULT J9 RHEARTBEAT_TIMEOUT",
        ],
    );
    assert!(matches!(end, End::Failed(_)), "{end:?}");
    assert!(!rig.robot().position_trusted);
    assert!(rig.robot().path_output_fault);
    rig.send(
        "Position",
        &["+050.000,+740.000,+700.000,+180.000,+000.000,+000.000"],
    );
    let lines = play(&mut rig, "G01 X0 OUT D2");
    assert!(lines.contains(&"ARC:CLEAR".to_string()), "{lines:?}");
    assert!(!rig.robot().path_output_fault);

    // What OUT takes.
    for line in [
        "G28 OUT D2",
        "G01 X10 OUT",
        "G01 X10 OUT D2 S-1",
        "G01 X10 OUT D2 W1",
    ] {
        assert_eq!(
            rig.admit(line).unwrap_err().code,
            ErrorCode::InvalidArgument,
            "{line}"
        );
    }
}

/// The Elbot's geometry, as `profiles/elbot.toml` gives it.
fn elbot_arm() -> deltax_protocol::arm::ArmGeometry {
    deltax_protocol::arm::ArmGeometry {
        a: [140.0, 460.0, 100.0, 0.0, 0.0, 0.0],
        d: [315.0, 0.0, 0.0, 600.0, 0.0, -115.0],
        alpha: [90.0, 0.0, 90.0, -90.0, -90.0, 0.0],
        offset: [0.0, 90.0, 0.0, 0.0, 0.0, 0.0],
        direction: [1.0, 1.0, 1.0, 1.0, 1.0, -1.0],
        base_turn: 90.0,
        tool: [[0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
        min: [-170.0, -85.0, -80.0, -160.0, -125.0, -360.0],
        max: [170.0, 135.0, 90.0, 160.0, 125.0, 360.0],
    }
}

/// How far `p` (x y) is from the segment a–b.
fn off_side(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t)
}

#[test]
fn a_path_through_several_points_is_one_move_with_its_output_on() {
    let mut rig = Rig::homed_robot("elbot", common::ELBOT_READY);
    rig.options.tool_length = Some(100.0);
    // A jig turned a quarter about Z: its X runs along the robot's Y, its Y along −X.
    let origin = [0.0, 600.0, 500.0];
    rig.options.frames = vec![frame(
        "Jig",
        origin,
        [0.0, 700.0, 500.0],
        [-100.0, 600.0, 500.0],
    )];
    rig.options.frame_name = Some("Jig".into());
    rig.run("G04 P1");
    rig.run("G01 X0 Y0 Z0 W180 U0 V0 F100");
    let p = rig.robot().position.unwrap();
    assert_eq!((p.x, p.y, p.z), (0.0, 600.0, 500.0));

    // Round a part with a rounded corner, the glue on all the way.
    let outs = rig
        .admit("PATH F40 OUT D2 S200 E100 | G01 X80 Y0 Z0 | G01 Y50 | G03 X60 Y70 I-20 J0 | G01 X0 | G01 Y0")
        .unwrap();
    let lines: Vec<String> = outs.iter().map(|o| o.line.clone()).collect();
    assert!(lines[0].starts_with("EBUF:BEGIN P0 N"), "{lines:?}");
    let n = lines.len();
    assert!(
        lines[n - 2].starts_with("ARC:ARM T0 U0 V1 Q0 R0 D2 ")
            && lines[n - 2].contains(" S200 E100 "),
        "{lines:?}"
    );
    assert!(lines[n - 1].starts_with("ARC:RUN J"), "{lines:?}");
    // Every sample puts the tip on the outline, at the jig's height, and it never stops on
    // the way (the gun would leave a blob).
    let arm = elbot_arm();
    let samples = uploaded(&outs);
    assert_eq!(samples.len(), begin_count(&lines));
    let in_jig = |q: &[f64; 6]| {
        let (at, r) = arm.forward_rotation(q);
        let tip = [0, 1, 2].map(|i| at[i] + r[i][2] * 100.0);
        // The jig's X is the robot's Y, its Y the robot's −X.
        [tip[1] - origin[1], origin[0] - tip[0], tip[2] - origin[2]]
    };
    let sides = [
        ([0.0, 0.0], [80.0, 0.0]),
        ([80.0, 0.0], [80.0, 50.0]),
        ([60.0, 70.0], [0.0, 70.0]),
        ([0.0, 70.0], [0.0, 0.0]),
    ];
    let tips: Vec<[f64; 3]> = samples.iter().map(in_jig).collect();
    for t in &tips {
        assert!(t[2].abs() < 0.3, "{t:?}");
        let on_side = sides
            .iter()
            .map(|(a, b)| off_side([t[0], t[1]], *a, *b))
            .fold(f64::INFINITY, f64::min);
        let on_arc = if t[0] >= 60.0 && t[1] >= 50.0 {
            ((t[0] - 60.0).hypot(t[1] - 50.0) - 20.0).abs()
        } else {
            f64::INFINITY
        };
        assert!(on_side.min(on_arc) < 0.3, "{t:?} is off the outline");
    }
    let still = tips[1..tips.len() - 1]
        .windows(2)
        .filter(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) < 1e-3)
        .count();
    assert_eq!(still, 0, "the tip stops on the way");
    let fastest = tips
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) * 100.0)
        .fold(0.0, f64::max);
    assert!(fastest > 35.0 && fastest < 40.5, "{fastest} mm/s");

    // Played: the robot is back at the start, the speed of later moves is still its own.
    for out in &outs {
        let replies = firmware_answer(&out.line);
        let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
        assert_eq!(rig.exchange(out, &replies).1, End::Ok, "{}", out.line);
    }
    let p = rig.robot().position.unwrap();
    assert_eq!((p.x, p.y, p.z), (0.0, 600.0, 500.0));
    assert_eq!(rig.robot().motion.feed, Some(100.0));

    // What a path takes.
    for line in [
        "PATH BEGIN",
        "PATH F40",
        "PATH F40 |",
        "PATH F40 Q3 | G01 X10",
        "PATH F40 | G01 X10 F20",
        "PATH F40 | G01 X10 OUT D2",
        "PATH F40 | G04 P10",
        "PATH F40 | G01 X10 | G02 X20 Y0 R5",
    ] {
        assert_eq!(
            rig.admit(line).unwrap_err().code,
            ErrorCode::InvalidArgument,
            "{line}"
        );
    }
    let error = rig.admit("PATH F40 | G01 X10 | G01 X3000").unwrap_err();
    assert_eq!(error.code, ErrorCode::OutOfWorkspace, "{error:?}");
    assert!(error.message.starts_with("move 2 of the path"), "{error:?}");

    // A delta has no joint buffer.
    let mut delta = Rig::homed_robot("delta-x-3", "0.00,0.00,-350.00,0.00,0.00,0.00");
    assert_eq!(
        delta.admit("PATH F40 | G01 X10").unwrap_err().code,
        ErrorCode::Unsupported
    );
}
