//! How received lines are read: the reply samples of `docs/reference/devices/*.md`, the
//! class each one gets for the command in flight, and what it does to the tracked state.

mod common;

use common::{registry, End, Rig};
use deltax_contract::{
    ConveyorMode, DeviceAction, EndEffectorKind, HomeState, LineClass, MotionParams, Position,
    ProfileSource,
};

/// The class of a received line, short enough for a table.
#[derive(Clone, Copy, Debug, PartialEq)]
enum C {
    /// Completes the command (acknowledgement).
    Ack,
    /// Belongs to the command, more lines follow.
    Part,
    /// The line that ends the command's answer.
    Done,
    /// Fails the command.
    Fail,
    /// Not related to the command in flight.
    Other,
}

fn short(class: &LineClass) -> C {
    match class {
        LineClass::Ack => C::Ack,
        LineClass::Data { done: false } => C::Part,
        LineClass::Data { done: true } => C::Done,
        LineClass::Error { .. } => C::Fail,
        LineClass::Unsolicited => C::Other,
    }
}

const X3: &str = "delta-x-3";
const X2: &str = "delta-x-2";
const XC: &str = "x-conveyor";
const DC: &str = "desktop-conveyor";
const XE: &str = "x-encoder";
const SL: &str = "slider-x";
const GE: &str = "generic";

const ETHERNET: &str = "Ethernet:On;Ip:192.168.1.100;Port:8844;Mac:2-23-34-45-56-67;\
Dns:192.168.1.1;Gateway:192.168.1.1;Subnet:255.255.255.0";

/// (profile, command in flight, received line, class)
const SAMPLES: &[(&str, Option<&str>, &str, C)] = &[
    // ── Delta X 3: docs/reference/devices/robot-x3.md, robot-useful-commands.md ──
    (X3, Some("G28"), "Ok", C::Ack),
    (X3, Some("G28"), "ok", C::Ack),
    (X3, Some("G28"), "  Ok\r", C::Ack),
    (X3, Some("G90"), "Ok", C::Ack),
    (X3, Some("IsDelta"), "YesDelta", C::Done),
    // "With local echo on, the echoed command alone is not a reply."
    (X3, Some("IsDelta"), "IsDelta", C::Part),
    (X3, Some("Position"), "31.00,43.00,-291.00", C::Done),
    (X3, Some("G93"), "0.00,0.00,-360.00", C::Done),
    (X3, Some("PositionOffset"), "0.00,0.00,0.00", C::Done),
    (X3, Some("Angle"), "2.46,2.46,2.46", C::Done),
    (
        X3,
        Some("Position"),
        "Error:XYZ position is unknown; home with G28",
        C::Fail,
    ),
    (
        X3,
        Some("Angle"),
        "Error:XYZ position is unknown; home with G28",
        C::Fail,
    ),
    // A trailing acknowledgement is not documented for queries; one would still end them.
    (X3, Some("Position"), "Ok", C::Ack),
    (X3, Some("Position"), "not a position", C::Part),
    (
        X3,
        Some("M220 I0"),
        "F:1500 A:15000 J:550000 S:50 E:50",
        C::Done,
    ),
    (
        X3,
        Some("M220"),
        "F:1500 A:15000 J:550000 S:50 E:50",
        C::Done,
    ),
    (
        X3,
        Some("M220 I1"),
        "WP:180.00 WQ:0.00 WH:90.00 WA:500 WB:2500",
        C::Done,
    ),
    (
        X3,
        Some("M220 I2"),
        "UP:180.00 UQ:0.00 UH:90.00 UA:500 UB:2500",
        C::Done,
    ),
    (X3, Some("M220 I3"), "GP:100.00 GQ:0.00 GH:50.00", C::Done),
    (X3, Some("M57"), "IP:192.168.1.100", C::Done),
    (X3, Some("M58"), ETHERNET, C::Done),
    // "M07 I0 I3 -> I0 V1 / I3 V0", "M07 A1 -> A1 V512".
    (X3, Some("M07 I0 I3"), "I0 V1", C::Part),
    (X3, Some("M07 I0 I3"), "I3 V0", C::Done),
    (X3, Some("M07 A1"), "A1 V512", C::Done),
    // A report of an input that was not asked for is an automatic one (M08).
    (X3, Some("M07 I0 I3"), "I2 V1", C::Other),
    (X3, Some("Infor"), "@Delta X Robotics", C::Part),
    (X3, Some("Infor"), "Main_board_version: V1.02", C::Part),
    (X3, Some("Infor"), "Firmware_version: 1.08", C::Part),
    (X3, Some("Infor"), "Model: DELTA_X_3", C::Done),
    (X3, Some("IMEI"), "IMEI:0002-0000-0001", C::Done),
    (X3, Some("HTs"), "111", C::Done),
    (X3, Some("DeltaState"), "Free", C::Done),
    (X3, Some("DeltaState"), "Running", C::Done),
    (X3, Some("Emergency:Stop"), "Delta:Stop", C::Done),
    (X3, Some("Emergency:Pause"), "Delta:Pause", C::Done),
    (X3, Some("Emergency:Reset"), "Delta:Reset", C::Done),
    // On this firmware Emergency:Resume answers with the completion reply.
    (X3, Some("Emergency:Resume"), "Ok", C::Ack),
    (X3, Some("FEEDBACK:Done"), "Done", C::Done),
    // The planner notice comes before the Ok of the move it belongs to.
    (
        X3,
        Some("G01 X0 Y0 Z-360 F500"),
        "Replace F100.000 A1000.000 J10000.000 S0.000 E0.000",
        C::Part,
    ),
    (X3, Some("G01 X0 Y0 Z-360 F500"), "Ok", C::Ack),
    // The software stop state refuses the command in flight.
    (X3, Some("G01 X0 Y0 Z-360"), "Delta:Stop", C::Fail),
    (X3, Some("G28"), "Delta:Pause", C::Fail),
    (X3, Some("G01 X0 Y0 Z-360"), "Error:out of range", C::Fail),
    (X3, Some("G01 X0 Y0 Z-360"), "Unknown:G01", C::Fail),
    // Automatic input reports do not disturb a move.
    (X3, Some("G01 X0 Y0 Z-360"), "I0 V1", C::Other),
    (X3, Some("G01 X0 Y0 Z-360"), "A1 V512", C::Other),
    (X3, Some("G01 X0 Y0 Z-360"), "", C::Other),
    // A command the profile does not list completes on the acknowledgement.
    (X3, Some("M609 P1"), "Ok", C::Ack),
    (X3, Some("M609 P1"), "some text", C::Part),
    (X3, Some("M609 P1"), "Unknown:M609", C::Fail),
    (X3, Some("M609 P1"), "Delta:Stop", C::Fail),
    // A command that awaits nothing is never completed by a later line.
    (X3, Some("Disconnect"), "Ok", C::Other),
    // Nothing in flight: nothing to complete.
    (X3, None, "Ok", C::Other),
    (X3, None, "Delta:Stop", C::Other),
    (X3, None, "Delta:Reset", C::Other),
    (X3, None, "I2 V1", C::Other),
    (X3, None, "YesDelta", C::Other),
    (X3, None, "Error:late", C::Other),
    (X3, None, "0.00,0.00,-360.00", C::Other),
    // ── Delta X 2: docs/reference/devices/robot-x2.md ──
    (X2, Some("G28"), "Ok", C::Ack),
    (X2, Some("Position"), "X30.4 Y90 Z-800 W50 U90", C::Done),
    (X2, Some("PositionOffset"), "X0.5 Y1.2 Z-2.2", C::Done),
    (X2, Some("Position"), "0.00,0.00,-237.99", C::Done),
    (X2, Some("M105"), "T:195", C::Done),
    (X2, Some("TempState"), "T:27.3", C::Done),
    (X2, Some("Temp"), "T:28.2", C::Done),
    (X2, Some("IsDelta"), "YesDelta", C::Done),
    (X2, Some("Emergency:Stop"), "Delta:Stop", C::Done),
    (X2, Some("Emergency:Resume"), "Delta:Resume", C::Done),
    (X2, Some("Emergency:Resume"), "Ok", C::Ack),
    (X2, Some("IMEI"), "0004-0000-0000-0012", C::Done),
    (X2, Some("M03"), "Ok", C::Ack),
    (X2, Some("G01 X0 Y0 Z-350 F200"), "Delta:Stop", C::Fail),
    (X2, None, "Delta:Resume", C::Other),
    (X2, None, "IP:192.168.4.1", C::Other),
    // ── X Conveyor: docs/reference/devices/conveyor-encoder-x.md §6C ──
    (XC, Some("IsXConveyor"), "YesXConveyor", C::Done),
    (XC, Some("IsXEncoder"), "YesXEncoder", C::Done),
    (XC, Some("M310 1"), "Ok", C::Ack),
    (XC, Some("M313 300"), "Ok", C::Ack),
    (XC, Some("M312 123"), "Ok", C::Ack),
    (XC, Some("M311 200"), "Ok", C::Ack),
    (XC, Some("M314 P2 V1"), "Ok", C::Ack),
    (XC, Some("M315"), "M:1 S:31.83 R:0", C::Done),
    (XC, Some("M315 S31.83"), "Ok", C::Ack),
    (XC, Some("M317"), "P0:5.32", C::Done),
    (XC, Some("M317 T500"), "Ok", C::Ack),
    (XC, Some("M318"), "M:1 C:2 S:10.24 R:1 T:500", C::Done),
    (XC, Some("M319 V1"), "I1 V1", C::Done),
    (XC, Some("M331 V0"), "I0 V1", C::Done),
    // The other channel's report is not the answer.
    (XC, Some("M319 V1"), "I0 V1", C::Other),
    (XC, Some("M395 18 52 86 120 171 5"), "Ok", C::Ack),
    (XC, Some("M397"), "E_port:8844", C::Part),
    (XC, Some("M397"), "E_ip:192.168.0.2", C::Part),
    (XC, Some("M397"), "E_dns:192.168.0.1", C::Part),
    (XC, Some("M397"), "E_gateway:192.168.0.1", C::Part),
    (XC, Some("M397"), "E_subnet:255.255.255.0", C::Part),
    (XC, Some("M397"), "E_mac:18.52.86.120.171.5", C::Done),
    (XC, Some("M398"), "E_mac:18.52.86.120.171.5", C::Done),
    (XC, Some("M399"), "E_port:8844", C::Part),
    (XC, Some("M399"), "E_mac:222.173.190.239.254.50", C::Done),
    (XC, Some("M333 P0 F0"), "Ok", C::Ack),
    (XC, Some("M330 P0 V1"), "Ok", C::Ack),
    (
        XC,
        Some("M330 P0 V1"),
        "Unknown:Output has function!",
        C::Fail,
    ),
    (XC, Some("M332 I0 F1 V50"), "Ok", C::Ack),
    (XC, Some("M332 I0"), "I0 F1 V50.00", C::Done),
    (XC, Some("M333 P1 F2 V50"), "Ok", C::Ack),
    (XC, Some("M333 P1"), "O1 F2 V50.00", C::Done),
    (
        XC,
        Some("FirmwareVersion"),
        "FirmwareVersion:2.1.1",
        C::Done,
    ),
    (XC, Some("Date"), "FirmwareDate:27/10/2026", C::Done),
    (
        XC,
        Some("MainboardVersion"),
        "MainboardVersion:2.1",
        C::Done,
    ),
    (XC, Some("Address"), "Address:1", C::Done),
    (XC, Some("Address:1"), "Ok", C::Ack),
    (XC, Some("M999"), "Unknown:Gcode!", C::Fail),
    (XC, Some("M310 1"), "Unknown:UART line too long!", C::Fail),
    // Periodic encoder reports while a move is under way belong to no command.
    (XC, Some("M312 123"), "P0:5.32", C::Other),
    (XC, Some("M310 1"), "I0 V1", C::Other),
    // "Reset: no Ok; XConveyor Reset on serial".
    (XC, Some("Reset"), "XConveyor Reset", C::Other),
    (XC, None, "XConveyor Reset", C::Other),
    (XC, None, "P0:5.32", C::Other),
    (XC, None, "I1 V0", C::Other),
    (XC, None, "Ok", C::Other),
    // ── Desktop Conveyor (firmware 1.1.3) ──
    (
        DC,
        Some("FirmwareVersion"),
        "FirmwareVersion:1.1.3",
        C::Done,
    ),
    (DC, Some("M315"), "M:2 S:31.83 R:0", C::Done),
    // Over TCP the text command is echoed before the six lines.
    (DC, Some("IP"), "IP", C::Part),
    (DC, Some("IP"), "E_port:8844", C::Part),
    (DC, Some("IP"), "E_mac:18.52.86.120.171.5", C::Done),
    // ── X Encoder ──
    (XE, Some("IsXEncoder"), "YesXEncoder", C::Done),
    (XE, Some("M317"), "P0:5.32", C::Done),
    (XE, Some("M317 R"), "Ok", C::Ack),
    (XE, Some("M317 T500"), "P0:5.32", C::Other),
    (XE, None, "P0:-12.50", C::Other),
    // ── Slider X: no reply is documented; `Ok` is assumed ──
    (SL, Some("M320"), "Ok", C::Ack),
    (SL, Some("M322 150"), "Ok", C::Ack),
    (SL, Some("M322 150"), "moving", C::Part),
    (SL, Some("M322 150"), "Error:limit", C::Fail),
    (SL, None, "Ok", C::Other),
    // ── Generic: the first line that comes back ends a command ──
    (GE, Some("AT"), "OK", C::Done),
    (GE, Some("AT"), "+VERSION 1.2", C::Done),
    (GE, Some("AT"), "Error: no such command", C::Fail),
    (GE, Some("AT"), "Unknown:AT", C::Fail),
    (GE, Some("AT"), "", C::Other),
    (GE, None, "hello", C::Other),
];

#[test]
fn documented_replies_get_the_expected_class() {
    let registry = registry();
    for (id, in_flight, line, expected) in SAMPLES {
        let protocol = registry.get(id).unwrap();
        let mut state = protocol.initial_state();
        let class = protocol.on_line(&mut state, *in_flight, line);
        assert_eq!(short(&class), *expected, "{id} {in_flight:?} <- {line:?}");
        if let LineClass::Error { message } = &class {
            // The device's own words are kept for the user.
            assert_eq!(message, line.trim(), "{id}");
        }
    }
}

#[test]
fn lines_without_a_command_in_flight_never_complete_anything() {
    let registry = registry();
    for (id, _, line, _) in SAMPLES {
        let protocol = registry.get(id).unwrap();
        let mut state = protocol.initial_state();
        assert_eq!(
            protocol.on_line(&mut state, None, line),
            LineClass::Unsolicited,
            "{id} <- {line:?}"
        );
    }
}

#[test]
fn error_lines_fail_whatever_is_in_flight() {
    let registry = registry();
    for (id, in_flight, _, _) in SAMPLES {
        let Some(in_flight) = in_flight else { continue };
        let protocol = registry.get(id).unwrap();
        if matches!(*in_flight, "Disconnect" | "Reset") {
            // Nothing is awaited after these.
            continue;
        }
        for line in [
            "Error:something broke",
            "Unknown:Gcode!",
            "error:lower case",
        ] {
            let mut state = protocol.initial_state();
            assert_eq!(
                protocol.on_line(&mut state, Some(in_flight), line),
                LineClass::Error {
                    message: line.to_string()
                },
                "{id} {in_flight:?} <- {line:?}"
            );
        }
    }
}

// ───────────────────────────── Robot state ─────────────────────────────

fn at(x: f64, y: f64, z: f64) -> Position {
    Position {
        x,
        y,
        z,
        ..Position::default()
    }
}

#[test]
fn a_position_is_trusted_only_after_homing() {
    // Delta X 2 answers Position before it is homed: shown, not trusted.
    let mut rig = Rig::new(X2);
    let (classes, end) = rig.send("Position", &["X30.4 Y90 Z-800 W50 U90"]);
    assert_eq!((short(&classes[0]), end), (C::Done, End::Ok));
    let robot = rig.robot();
    assert_eq!(
        robot.position,
        Some(Position {
            x: 30.4,
            y: 90.0,
            z: -800.0,
            w: Some(50.0),
            u: Some(90.0),
            v: None,
        })
    );
    assert!(!robot.position_trusted);
    assert_eq!(
        robot.homed,
        HomeState::Unknown,
        "a position answer is no proof of homing"
    );

    // Delta X 3 refuses the query until it is homed.
    let mut rig = Rig::new(X3);
    let (_, end) = rig.send(
        "Position",
        &["Error:XYZ position is unknown; home with G28"],
    );
    assert_eq!(
        end,
        End::Failed("Error:XYZ position is unknown; home with G28".into())
    );
    assert_eq!(rig.robot().position, None);

    // After G28 the position is unknown until the robot reports it.
    assert_eq!(rig.send("G28", &["Ok"]).1, End::Ok);
    let robot = rig.robot();
    assert_eq!(robot.homed, HomeState::Homed);
    assert_eq!(robot.position, None);
    assert!(!robot.position_trusted);
    assert_eq!(rig.send("Position", &["0.00,0.00,-304.09"]).1, End::Ok);
    assert_eq!(rig.robot().position, Some(at(0.0, 0.0, -304.09)));
    assert!(rig.robot().position_trusted);

    // G93 is the same query; the other three-number answers are not the tool position.
    assert_eq!(rig.send("G93", &["1.00,2.00,-310.00"]).1, End::Ok);
    assert_eq!(rig.robot().position, Some(at(1.0, 2.0, -310.0)));
    assert_eq!(rig.send("Angle", &["2.46,2.46,2.46"]).1, End::Ok);
    assert_eq!(rig.send("PositionOffset", &["0.00,0.00,0.00"]).1, End::Ok);
    assert_eq!(rig.robot().position, Some(at(1.0, 2.0, -310.0)));

    // Position reports no W or U: what the app knows about them is kept.
    assert_eq!(rig.send("G01 W90 U45", &["Ok"]).1, End::Ok);
    assert_eq!(rig.send("Position", &["1.00,2.00,-310.00"]).1, End::Ok);
    let position = rig.robot().position.unwrap();
    assert_eq!((position.w, position.u), (Some(90.0), Some(45.0)));
}

#[test]
fn finished_moves_update_the_position() {
    let mut rig = Rig::homed_robot(X3, "0.00,0.00,-360.00");
    let out = rig.raw("G01 X10 Y-5 Z-350").unwrap();
    rig.protocol.on_sent(&mut rig.state, &out.line);
    assert!(rig.robot().moving);
    assert_eq!(
        rig.robot().position,
        Some(at(0.0, 0.0, -360.0)),
        "not there yet"
    );
    rig.protocol.on_complete(&mut rig.state, &out.line, true);
    assert!(!rig.robot().moving);
    assert_eq!(rig.robot().position, Some(at(10.0, -5.0, -350.0)));
    assert!(rig.robot().position_trusted);

    // A line that names one axis moves one axis.
    assert_eq!(rig.send("G01 Z-355.5", &["Ok"]).1, End::Ok);
    assert_eq!(rig.robot().position, Some(at(10.0, -5.0, -355.5)));

    // Relative offsets add up, rounded like the wire.
    assert_eq!(rig.send("G91", &["Ok"]).1, End::Ok);
    for _ in 0..3 {
        assert_eq!(rig.send("G01 X0.1 Z-0.1", &["Ok"]).1, End::Ok);
    }
    assert_eq!(rig.robot().position, Some(at(10.3, -5.0, -355.8)));
    assert_eq!(rig.send("G90", &["Ok"]).1, End::Ok);

    // A refused move leaves the position where it was.
    let (_, end) = rig.send("G01 X50", &["Error:out of range"]);
    assert_eq!(end, End::Failed("Error:out of range".into()));
    assert!(!rig.robot().moving);
    assert_eq!(rig.robot().position, Some(at(10.3, -5.0, -355.8)));

    // An arc ends at its X/Y words; a line with only motion words moves nothing.
    assert_eq!(rig.send("G02 X0 Y10 I-5 J7", &["Ok"]).1, End::Ok);
    assert_eq!(rig.robot().position, Some(at(0.0, 10.0, -355.8)));
    let out = rig.raw("G01 F300").unwrap();
    rig.protocol.on_sent(&mut rig.state, &out.line);
    assert!(!rig.robot().moving);
    rig.protocol.on_complete(&mut rig.state, &out.line, true);
    assert_eq!(rig.robot().position, Some(at(0.0, 10.0, -355.8)));

    // After a joint move the tool position has to be read back.
    assert_eq!(rig.send("G06 X10 Y10 Z10", &["Ok"]).1, End::Ok);
    assert!(!rig.robot().position_trusted);
    assert_eq!(rig.robot().homed, HomeState::Homed);
    assert_eq!(rig.send("Position", &["0.00,0.00,-382.37"]).1, End::Ok);
    assert!(rig.robot().position_trusted);
}

#[test]
fn motion_parameters_are_tracked_from_what_was_acknowledged() {
    let mut rig = Rig::new(X3);
    assert_eq!(rig.robot().motion, MotionParams::default());

    // The documented M220 answer.
    let (classes, end) = rig.send("M220 I0", &["F:1500 A:15000 J:550000 S:50 E:50"]);
    assert_eq!((short(&classes[0]), end), (C::Done, End::Ok));
    let reported = MotionParams {
        feed: Some(1500.0),
        accel: Some(15000.0),
        jerk: Some(550_000.0),
        start_speed: Some(50.0),
        end_speed: Some(50.0),
    };
    assert_eq!(rig.robot().motion, reported);
    // The other M220 groups are not motion parameters.
    rig.send("M220 I1", &["WP:180.00 WQ:0.00 WH:90.00 WA:500 WB:2500"]);
    assert_eq!(rig.robot().motion, reported);

    // (line, feed, accel, jerk, start, end) after the line was acknowledged.
    let steps: [(&str, [f64; 5]); 6] = [
        ("M204 A20000", [1500.0, 20000.0, 550_000.0, 50.0, 50.0]),
        ("M203 S600000", [1500.0, 20000.0, 600_000.0, 50.0, 50.0]),
        ("M205 S30", [1500.0, 20000.0, 600_000.0, 30.0, 30.0]),
        ("M210 F800 E10", [800.0, 20000.0, 600_000.0, 30.0, 10.0]),
        ("G01 F200 A2000", [200.0, 2000.0, 600_000.0, 30.0, 10.0]),
        ("G02 I5 J0 F150 S5", [150.0, 2000.0, 600_000.0, 5.0, 10.0]),
    ];
    rig.safety.require_home = false;
    for (line, [feed, accel, jerk, start, end]) in steps {
        assert_eq!(rig.send(line, &["Ok"]).1, End::Ok, "{line}");
        assert_eq!(
            rig.robot().motion,
            MotionParams {
                feed: Some(feed),
                accel: Some(accel),
                jerk: Some(jerk),
                start_speed: Some(start),
                end_speed: Some(end),
            },
            "{line}"
        );
    }
    // A setting the robot refused is not in effect.
    let before = rig.robot().motion;
    rig.send("M204 A99999", &["Error:out of range"]);
    assert_eq!(rig.robot().motion, before);

    // On Delta X 2, M203 S is the feed and M205 S both edge speeds.
    let mut rig = Rig::new(X2);
    for line in ["M203 S500", "M204 A5000", "M205 S40"] {
        assert_eq!(rig.send(line, &["Ok"]).1, End::Ok);
    }
    assert_eq!(
        rig.robot().motion,
        MotionParams {
            feed: None,
            accel: Some(5000.0),
            jerk: None,
            start_speed: Some(40.0),
            end_speed: Some(40.0),
        }
    );
    assert_eq!(rig.send("G01 F200", &["Ok"]).1, End::Ok);
    assert_eq!(rig.robot().motion.feed, Some(200.0));
}

#[test]
fn inputs_outputs_and_tool_are_tracked() {
    let mut rig = Rig::new(X3);
    let input = |rig: &Rig, index: u8, analog: bool| {
        rig.robot()
            .inputs
            .iter()
            .find(|p| p.index == index && p.analog == analog)
            .unwrap()
            .value
    };
    let output = |rig: &Rig, index: u8, analog: bool| {
        rig.robot()
            .outputs
            .iter()
            .find(|p| p.index == index && p.analog == analog)
            .unwrap()
            .value
    };

    // The documented M07 exchange.
    let (classes, end) = rig.send("M07 I0 I3", &["I0 V1", "I3 V0"]);
    assert_eq!(
        classes.iter().map(short).collect::<Vec<_>>(),
        [C::Part, C::Done]
    );
    assert_eq!(end, End::Ok);
    assert_eq!(input(&rig, 0, false), Some(1.0));
    assert_eq!(input(&rig, 3, false), Some(0.0));
    assert_eq!(input(&rig, 1, false), None, "never read");
    assert_eq!(rig.send("M07 A1", &["A1 V512"]).1, End::Ok);
    assert_eq!(input(&rig, 1, true), Some(512.0));

    // The typed action reads everything the profile declares.
    rig.act(
        &DeviceAction::ReadInputs,
        &[
            &["I0 V0", "I1 V1", "I2 V0", "I3 V1"],
            &["A0 V17", "A1 V1023"],
        ],
    );
    let digital: Vec<_> = (0..4).map(|i| input(&rig, i, false)).collect();
    assert_eq!(digital, [Some(0.0), Some(1.0), Some(0.0), Some(1.0)]);
    assert_eq!(input(&rig, 0, true), Some(17.0));
    assert_eq!(input(&rig, 1, true), Some(1023.0));

    // Automatic reports (M08) arrive with or without a command in flight.
    assert_eq!(rig.hear("I2 V1"), LineClass::Unsolicited);
    assert_eq!(input(&rig, 2, false), Some(1.0));
    let (classes, _) = rig.send("G90", &["A0 V300", "Ok"]);
    assert_eq!(
        classes.iter().map(short).collect::<Vec<_>>(),
        [C::Other, C::Ack]
    );
    assert_eq!(input(&rig, 0, true), Some(300.0));
    // An input the model does not have is ignored.
    assert_eq!(rig.hear("I9 V1"), LineClass::Unsolicited);
    assert_eq!(rig.robot().inputs.len(), 6);

    // Outputs change when the robot acknowledged the line.
    assert_eq!(output(&rig, 2, false), None);
    rig.send("M03 D2", &["Ok"]);
    assert_eq!(output(&rig, 2, false), Some(1.0));
    rig.send("M05 D2", &["Ok"]);
    assert_eq!(output(&rig, 2, false), Some(0.0));
    rig.send("M03 D1", &["Error:no"]);
    assert_eq!(output(&rig, 1, false), None);
    rig.send("M03 P1 W128", &["Ok"]);
    assert_eq!(output(&rig, 1, true), Some(128.0));
    // M04 takes the 16-bit scale; the state keeps the 8-bit one.
    rig.send("M04 P0 W65535", &["Ok"]);
    assert_eq!(output(&rig, 0, true), Some(255.0));
    rig.send("M04 P0 W32768", &["Ok"]);
    assert_eq!(output(&rig, 0, true), Some(127.502));
    rig.send("M05 P1", &["Ok"]);
    assert_eq!(output(&rig, 1, true), Some(0.0));

    // D4 is the selected end effector, not an output of its own.
    let tool = |rig: &Rig| rig.robot().end_effector;
    assert_eq!(tool(&rig).kind, EndEffectorKind::None);
    rig.send("M03 D4", &["Ok"]);
    assert!(tool(&rig).on);
    assert_eq!(rig.robot().outputs.len(), 6);
    rig.send("M05", &["Ok"]);
    assert!(!tool(&rig).on);
    rig.send("M360 E1", &["Ok"]);
    assert_eq!(tool(&rig).kind, EndEffectorKind::Gripper);
    rig.send("M03 S40", &["Ok"]);
    assert_eq!((tool(&rig).on, tool(&rig).value), (true, Some(40.0)));
    rig.send("M05 D4", &["Ok"]);
    assert_eq!((tool(&rig).on, tool(&rig).value), (false, None));
    // Selecting a tool starts it switched off.
    rig.send("M03 S40", &["Ok"]);
    rig.send("M360 E0", &["Ok"]);
    assert_eq!(tool(&rig).kind, EndEffectorKind::Vacuum);
    assert!(!tool(&rig).on);
    rig.send("M360 E2", &["Ok"]);
    assert_eq!(tool(&rig).kind, EndEffectorKind::Pen);

    // Delta X 2: M03 with or without a level, and the tools only this model has.
    let mut rig = Rig::new(X2);
    rig.send("M360 E3", &["Ok"]);
    assert_eq!(rig.robot().end_effector.kind, EndEffectorKind::Laser);
    rig.send("M03 S128", &["Ok"]);
    assert_eq!(rig.robot().end_effector.value, Some(128.0));
    rig.send("M05", &["Ok"]);
    assert!(!rig.robot().end_effector.on);
    rig.send("M360 E5", &["Ok"]);
    assert_eq!(rig.robot().end_effector.kind, EndEffectorKind::Custom);
    rig.send("M03", &["Ok"]);
    assert_eq!(
        (rig.robot().end_effector.on, rig.robot().end_effector.value),
        (true, None)
    );
    // The printer head (E4) has no place in the app's tool list.
    rig.send("M360 E4", &["Ok"]);
    assert_eq!(rig.robot().end_effector.kind, EndEffectorKind::None);
}

#[test]
fn what_drops_the_home_reference() {
    // (line, reply) pairs after which the robot has to be homed again.
    let table: [(&str, &str, &str); 9] = [
        (X3, "M84", "Ok"),
        (X3, "M501", "Ok"),
        (X3, "M502", "Ok"),
        (X3, "Emergency:Stop", "Delta:Stop"),
        (X3, "Emergency:Pause", "Delta:Pause"),
        (X3, "Emergency:Reset", "Delta:Reset"),
        (X2, "M84", "Ok"),
        (X2, "M501", "Ok"),
        (X2, "Emergency:Stop", "Delta:Stop"),
    ];
    for (id, line, reply) in table {
        let mut rig = Rig::homed_robot(id, "0.00,0.00,-300.00");
        assert_eq!(rig.robot().homed, HomeState::Homed);
        assert_eq!(rig.send(line, &[reply]).1, End::Ok, "{id} {line}");
        let robot = rig.robot();
        assert_eq!(robot.homed, HomeState::Unknown, "{id} {line}");
        assert!(!robot.position_trusted, "{id} {line}");
        assert!(rig.raw("G01 X0 Y0 Z-320").is_err(), "{id} {line}");
    }

    // What does not: settings, queries, tools, and a refused M84.
    let keep: [(&str, &str); 7] = [
        ("M500", "Ok"),
        ("M85", "Ok"),
        ("M206 X0 Y0 Z0", "Ok"),
        ("M360 E1", "Ok"),
        ("Position", "0.00,0.00,-300.00"),
        ("Emergency:Resume", "Ok"),
        ("M84", "Error:busy"),
    ];
    let mut rig = Rig::homed_robot(X3, "0.00,0.00,-300.00");
    for (line, reply) in keep {
        rig.send(line, &[reply]);
        assert_eq!(rig.robot().homed, HomeState::Homed, "{line}");
        assert!(rig.robot().position_trusted, "{line}");
    }
    // Motors: known once a command said so.
    assert_eq!(rig.robot().motors_enabled, Some(true));
    rig.send("M84", &["Ok"]);
    assert_eq!(rig.robot().motors_enabled, Some(false));
    rig.send("M85", &["Ok"]);
    assert_eq!(rig.robot().motors_enabled, Some(true));
    assert_eq!(
        rig.robot().homed,
        HomeState::Unknown,
        "M85 does not bring the reference back"
    );
}

#[test]
fn the_software_stop_state_is_noticed_whenever_it_shows() {
    // Announced while a move is in flight: the move fails and the robot needs homing.
    let mut rig = Rig::homed_robot(X3, "0.00,0.00,-360.00");
    let (classes, end) = rig.send("G01 X0 Y0 Z-400", &["Delta:Stop"]);
    assert_eq!(short(&classes[0]), C::Fail);
    assert_eq!(end, End::Failed("Delta:Stop".into()));
    let robot = rig.robot();
    assert!(!robot.moving && !robot.position_trusted);
    assert_eq!(robot.homed, HomeState::Unknown);
    assert_eq!(
        robot.position,
        Some(Position {
            z: -360.0,
            ..Position::default()
        })
    );

    // Announced out of the blue (another client stopped the robot).
    let mut rig = Rig::homed_robot(X3, "0.00,0.00,-360.00");
    assert_eq!(rig.hear("Delta:Pause"), LineClass::Unsolicited);
    assert_eq!(rig.robot().homed, HomeState::Unknown);

    // The stop line itself takes effect when it is written, before any answer.
    let mut rig = Rig::homed_robot(X3, "0.00,0.00,-360.00");
    let stop = rig.protocol.stop_lines().remove(0);
    rig.protocol.on_sent(&mut rig.state, &stop.line);
    assert_eq!(rig.robot().homed, HomeState::Unknown);
    assert!(!rig.robot().moving);

    // A restart forgets everything.
    let mut rig = Rig::homed_robot(X3, "0.00,0.00,-360.00");
    rig.send("M360 E1", &["Ok"]);
    assert_eq!(rig.hear("Delta:Reset"), LineClass::Unsolicited);
    assert_eq!(rig.state, rig.protocol.initial_state());
}

// ───────────────────────────── Conveyor, encoder, slider ─────────────────────────────

#[test]
fn conveyor_state_follows_the_board() {
    use ConveyorMode::{Input, Manual, Output, Position, Unknown, Velocity};
    let mut rig = Rig::new(XC);
    assert_eq!(rig.conveyor().mode, Unknown);

    // The documented M315 answer.
    assert_eq!(rig.send("M315", &["M:1 S:31.83 R:0"]).1, End::Ok);
    assert_eq!(rig.conveyor().mode, Position);
    assert_eq!(
        rig.conveyor().position,
        None,
        "where the belt stands was not said"
    );

    assert_eq!(rig.send("M313 300", &["Ok"]).1, End::Ok);
    assert_eq!(rig.conveyor().speed, Some(300.0));
    let out = rig.raw("M312 123").unwrap();
    rig.protocol.on_sent(&mut rig.state, &out.line);
    assert!(rig.conveyor().running);
    // "Ok (sent when the move ends)".
    rig.protocol.on_line(&mut rig.state, Some("M312 123"), "Ok");
    rig.protocol.on_complete(&mut rig.state, &out.line, true);
    assert!(!rig.conveyor().running);
    assert_eq!(rig.conveyor().position, Some(123.0));
    // M311 is ignored in position mode (and still answered).
    rig.send("M311 50", &["Ok"]);
    assert_eq!(rig.conveyor().speed, Some(300.0));
    assert!(!rig.conveyor().running);

    // A real mode change stops the belt and zeroes the motor position.
    rig.send("M310 2", &["Ok"]);
    let belt = rig.conveyor();
    assert_eq!(
        (belt.mode, belt.speed, belt.position, belt.running),
        (Velocity, None, None, false)
    );
    rig.send("M311 200", &["Ok"]);
    assert_eq!(
        (rig.conveyor().speed, rig.conveyor().running),
        (Some(200.0), true)
    );
    rig.send("M311 -80.5", &["Ok"]);
    assert_eq!(
        (rig.conveyor().speed, rig.conveyor().running),
        (Some(-80.5), true)
    );
    // The move speed of position mode is another setting.
    rig.send("M313 10", &["Ok"]);
    assert_eq!(rig.conveyor().speed, Some(-80.5));
    rig.send("M311 0", &["Ok"]);
    assert_eq!(
        (rig.conveyor().speed, rig.conveyor().running),
        (Some(0.0), false)
    );
    rig.send("M311 200", &["Unknown:Gcode!"]);
    assert!(
        !rig.conveyor().running,
        "a refused run did not start the belt"
    );

    rig.send("M310 1", &["Ok"]);
    assert_eq!(
        (rig.conveyor().mode, rig.conveyor().position),
        (Position, Some(0.0))
    );
    // A move that failed did not arrive.
    let (_, end) = rig.send("M312 40", &["Unknown:Gcode!"]);
    assert_eq!(end, End::Failed("Unknown:Gcode!".into()));
    assert_eq!(
        (rig.conveyor().position, rig.conveyor().running),
        (Some(0.0), false)
    );
    // Stopped on the way: only the board knows where.
    rig.send("M312 40", &[]);
    assert!(rig.conveyor().running);
    rig.send("M315 P", &["Ok"]);
    assert_eq!(
        (rig.conveyor().position, rig.conveyor().running),
        (None, false)
    );
    assert_eq!(rig.conveyor().mode, Position);

    // The mode numbers of the two firmwares.
    let modes: [(&str, &str, ConveyorMode); 8] = [
        (XC, "M:0 S:31.83 R:0", Output),
        (XC, "M:1 S:31.83 R:0", Position),
        (XC, "M:2 S:31.83 R:0", Velocity),
        (XC, "M:3 S:31.83 R:0", Input),
        (XC, "M:7 S:31.83 R:0", Unknown),
        (DC, "M:2 S:5.12 R:0", Velocity),
        (DC, "M:3 S:5.12 R:0", Manual),
        (DC, "M:1 S:5.12 R:1", Position),
    ];
    for (id, reply, mode) in modes {
        let mut rig = Rig::new(id);
        assert_eq!(rig.send("M315", &[reply]).1, End::Ok, "{id} {reply}");
        assert_eq!(rig.conveyor().mode, mode, "{id} {reply}");
    }

    // The restart notice puts everything back to unknown.
    let mut rig = Rig::new(XC);
    rig.send("M310 2", &["Ok"]);
    rig.send("M311 100", &["Ok"]);
    assert_eq!(rig.hear("XConveyor Reset"), LineClass::Unsolicited);
    assert_eq!(rig.state, rig.protocol.initial_state());
    // So does the Reset command itself, which is answered by nothing.
    rig.send("M310 2", &["Ok"]);
    let (_, end) = rig.send("Reset", &[]);
    assert_eq!(end, End::Ok);
    assert_eq!(rig.state, rig.protocol.initial_state());
}

#[test]
fn encoder_position_follows_the_reports() {
    let mut rig = Rig::new(XE);
    assert_eq!(rig.encoder().position, None);

    // The documented read.
    let (classes, end) = rig.send("M317", &["P0:5.32"]);
    assert_eq!((short(&classes[0]), end), (C::Done, End::Ok));
    assert_eq!(rig.encoder().position, Some(5.32));

    // "M317 T500 -> Ok, then P0:<position> every 500 ms".
    assert_eq!(rig.send("M317 T500", &["Ok"]).1, End::Ok);
    assert_eq!(rig.encoder().auto_report_ms, Some(500));
    for (line, position) in [("P0:6.00", 6.0), ("P0:-12.50", -12.5), ("P0:7", 7.0)] {
        assert_eq!(rig.hear(line), LineClass::Unsolicited);
        assert_eq!(rig.encoder().position, Some(position));
    }
    // Reports keep arriving while another command waits for its answer.
    let (classes, end) = rig.send("M318", &["P0:8.25", "M:1 C:2 S:10.24 R:1 T:500"]);
    assert_eq!(
        classes.iter().map(short).collect::<Vec<_>>(),
        [C::Other, C::Done]
    );
    assert_eq!(end, End::Ok);
    assert_eq!(rig.encoder().position, Some(8.25));
    // Not a position.
    for line in ["P0:", "P0:abc", "P1:3.00", "P:3.00"] {
        rig.hear(line);
        assert_eq!(rig.encoder().position, Some(8.25), "{line}");
    }

    assert_eq!(rig.send("M317 R", &["Ok"]).1, End::Ok);
    assert_eq!(rig.encoder().position, Some(0.0));
    // "below 50, including 0, stops them".
    for (line, period) in [("M317 T0", 0), ("M317 T100", 100), ("M317 T20", 0)] {
        assert_eq!(rig.send(line, &["Ok"]).1, End::Ok);
        assert_eq!(rig.encoder().auto_report_ms, Some(period), "{line}");
    }
    // The period the board reports wins over what the app assumed.
    rig.send("M318", &["M:1 C:2 S:10.24 R:1 T:250"]);
    assert_eq!(rig.encoder().auto_report_ms, Some(250));
    // The time of a report is stamped by the runtime, which has the clock.
    assert_eq!(rig.encoder().updated_at, None);

    // The conveyor profile tracks the encoder on its own belt too (vision follows it).
    let mut belt = Rig::new(XC);
    assert_eq!(belt.hear("P0:5.32"), LineClass::Unsolicited);
    assert_eq!(belt.state.encoder.as_ref().unwrap().position, Some(5.32));
    assert_eq!(belt.send("M317", &["P0:7.5"]).1, End::Ok);
    assert_eq!(belt.state.encoder.as_ref().unwrap().position, Some(7.5));
    assert!(belt.state.conveyor.is_some());
}

#[test]
fn slider_state_follows_the_acknowledgements() {
    let mut rig = Rig::new(SL);
    let out = rig.raw("M320").unwrap();
    rig.protocol.on_sent(&mut rig.state, &out.line);
    assert_eq!(rig.slider().homed, HomeState::Homing);
    assert!(rig.slider().moving);
    rig.protocol.on_complete(&mut rig.state, &out.line, true);
    let slider = rig.slider();
    assert_eq!(
        (slider.homed, slider.position, slider.moving),
        (HomeState::Homed, Some(0.0), false)
    );

    rig.send("M321 60", &["Ok"]);
    rig.send("M324 500", &["Ok"]);
    assert_eq!(
        (rig.slider().speed, rig.slider().accel),
        (Some(60.0), Some(500.0))
    );
    rig.send("M322 150", &["Ok"]);
    assert_eq!(rig.slider().position, Some(150.0));
    let (_, end) = rig.send("M322 200", &["Error:stalled"]);
    assert_eq!(end, End::Failed("Error:stalled".into()));
    assert_eq!(
        (rig.slider().position, rig.slider().moving),
        (Some(150.0), false)
    );

    // Released by hand: the position reference is gone.
    rig.send("M323", &["Ok"]);
    assert_eq!(
        (rig.slider().homed, rig.slider().position),
        (HomeState::Unknown, None)
    );
    assert!(rig.raw("M322 10").is_err());

    // A failed home is no home.
    rig.send("M320", &["Error:no sensor"]);
    assert_eq!(
        (rig.slider().homed, rig.slider().moving),
        (HomeState::Unknown, false)
    );
}

#[test]
fn an_unknown_outcome_leaves_nothing_trusted() {
    // Robot: a timed-out move may have happened or not.
    let mut rig = Rig::homed_robot(X3, "0.00,0.00,-360.00");
    rig.send("G01 X0 Y0 Z-400", &[]);
    assert!(rig.robot().moving);
    rig.protocol.on_uncertain(&mut rig.state);
    let robot = rig.robot();
    assert_eq!(robot.homed, HomeState::Unknown);
    assert!(!robot.moving && !robot.position_trusted);
    assert_eq!(
        robot.position.map(|p| p.z),
        Some(-360.0),
        "kept for display only"
    );
    assert!(rig.raw("G01 X0 Y0 Z-400").is_err());

    let mut rig = Rig::new(XC);
    rig.send("M310 2", &["Ok"]);
    rig.send("M311 200", &["Ok"]);
    rig.protocol.on_uncertain(&mut rig.state);
    let belt = rig.conveyor();
    assert_eq!(
        (belt.running, belt.speed, belt.position),
        (false, None, None)
    );

    let mut rig = Rig::new(SL);
    rig.send("M320", &["Ok"]);
    rig.send("M322 100", &[]);
    rig.protocol.on_uncertain(&mut rig.state);
    let slider = rig.slider();
    assert_eq!(
        (slider.homed, slider.position, slider.moving),
        (HomeState::Unknown, None, false)
    );

    // Nothing to forget on these.
    for id in [XE, GE] {
        let mut rig = Rig::new(id);
        let before = rig.state.clone();
        rig.protocol.on_uncertain(&mut rig.state);
        assert_eq!(rig.state, before);
    }
}
