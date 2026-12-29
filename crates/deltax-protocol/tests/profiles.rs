//! The built-in profiles as the rest of the app sees them: the list, what each one says
//! about its model, the reference entries, probing and recognition.

mod common;

use common::{registry, Rig, LINE_LIMITS};
use deltax_contract::{
    Axis, AxisRange, CommandClass, Completion, ConveyorMode, DeviceAction, DeviceIdentity,
    DeviceKind, EndEffectorKind, ErrorCode, HomeState, MotionParams, ProfileSource,
    ReferenceCategory, ToolInfo,
};
use std::collections::BTreeSet;

const IDS: [&str; 13] = [
    "delta-x-3",
    "delta-x-2",
    "delta-x-s-d400",
    "delta-x-s-d600",
    "delta-x-s-d800",
    "x-conveyor",
    "desktop-conveyor",
    "x-encoder",
    "slider-x",
    "generic",
    "modbus-io",
    "elbot",
    "welder-sim",
];

#[test]
fn every_profile_loads_once_in_a_stable_order() {
    let registry = registry();
    let list = registry.list();
    let ids: Vec<&str> = list.iter().map(|info| info.id.as_str()).collect();
    assert_eq!(ids, IDS);
    assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len());

    for info in &list {
        let protocol = registry.get(&info.id).expect("listed profile");
        assert_eq!(protocol.info(), info);
    }
    assert!(registry.get("delta-x-9").is_none());
    assert!(registry.get("").is_none());

    // The line limits the other test files rely on name exactly these profiles.
    // The PLC profile is not among them: its lines never reach a device (its link turns
    // them into Modbus requests), so no device limits their length.
    let limited: Vec<&str> = LINE_LIMITS.iter().map(|(id, _)| *id).collect();
    let with_lines: Vec<&str> = IDS
        .iter()
        .copied()
        .filter(|id| !matches!(*id, "modbus-io" | "welder-sim"))
        .collect();
    assert_eq!(limited, with_lines);
}

struct Expected {
    id: &'static str,
    kind: DeviceKind,
    family: &'static str,
    axes: &'static [Axis],
    tools: &'static [EndEffectorKind],
    /// Digital in, digital out, analog in, PWM out.
    io: [u8; 4],
    modes: &'static [ConveyorMode],
    tcp_port: Option<u16>,
    simulated: bool,
    /// XY radius, lowest Z, highest Z.
    workspace: Option<(f64, f64, f64)>,
}

const EXPECTED: [Expected; 11] = [
    Expected {
        id: "delta-x-3",
        kind: DeviceKind::Robot,
        family: "delta-x3",
        axes: &[Axis::X, Axis::Y, Axis::Z, Axis::W, Axis::U],
        tools: &[
            EndEffectorKind::Vacuum,
            EndEffectorKind::Gripper,
            EndEffectorKind::Pen,
        ],
        io: [4, 4, 2, 2],
        modes: &[],
        tcp_port: Some(8844),
        simulated: true,
        workspace: Some((170.0, -518.0, -300.0)),
    },
    Expected {
        id: "delta-x-2",
        kind: DeviceKind::Robot,
        family: "delta-x2",
        axes: &[Axis::X, Axis::Y, Axis::Z, Axis::W],
        tools: &[
            EndEffectorKind::Vacuum,
            EndEffectorKind::Gripper,
            EndEffectorKind::Pen,
            EndEffectorKind::Laser,
            EndEffectorKind::Custom,
        ],
        io: [0, 0, 0, 0],
        modes: &[],
        tcp_port: None,
        simulated: true,
        workspace: Some((160.0, -450.0, -235.0)),
    },
    Expected {
        id: "delta-x-s-d400",
        kind: DeviceKind::Robot,
        family: "delta-xs",
        axes: &[Axis::X, Axis::Y, Axis::Z, Axis::W, Axis::U, Axis::V],
        tools: &[EndEffectorKind::Vacuum],
        io: [4, 8, 2, 8],
        modes: &[],
        tcp_port: None,
        simulated: true,
        workspace: Some((160.0, -751.0, -568.0)),
    },
    Expected {
        id: "delta-x-s-d600",
        kind: DeviceKind::Robot,
        family: "delta-xs",
        axes: &[Axis::X, Axis::Y, Axis::Z, Axis::W, Axis::U, Axis::V],
        tools: &[EndEffectorKind::Vacuum],
        io: [4, 8, 2, 8],
        modes: &[],
        tcp_port: None,
        simulated: true,
        workspace: Some((220.0, -829.0, -618.0)),
    },
    Expected {
        id: "delta-x-s-d800",
        kind: DeviceKind::Robot,
        family: "delta-xs",
        axes: &[Axis::X, Axis::Y, Axis::Z, Axis::W, Axis::U, Axis::V],
        tools: &[EndEffectorKind::Vacuum],
        io: [4, 8, 2, 8],
        modes: &[],
        tcp_port: None,
        simulated: true,
        workspace: Some((320.0, -968.0, -728.0)),
    },
    Expected {
        id: "x-conveyor",
        kind: DeviceKind::Conveyor,
        family: "x-conveyor",
        axes: &[],
        tools: &[],
        io: [4, 4, 0, 0],
        modes: &[
            ConveyorMode::Output,
            ConveyorMode::Position,
            ConveyorMode::Velocity,
            ConveyorMode::Input,
        ],
        tcp_port: Some(8844),
        simulated: true,
        workspace: None,
    },
    Expected {
        id: "desktop-conveyor",
        kind: DeviceKind::Conveyor,
        family: "x-conveyor",
        axes: &[],
        tools: &[],
        io: [0, 0, 0, 0],
        modes: &[
            ConveyorMode::Output,
            ConveyorMode::Position,
            ConveyorMode::Velocity,
            ConveyorMode::Manual,
        ],
        tcp_port: Some(8844),
        simulated: false,
        workspace: None,
    },
    Expected {
        id: "x-encoder",
        kind: DeviceKind::Encoder,
        family: "x-conveyor",
        axes: &[],
        tools: &[],
        io: [0, 0, 0, 0],
        modes: &[],
        tcp_port: Some(8844),
        simulated: true,
        workspace: None,
    },
    Expected {
        id: "slider-x",
        kind: DeviceKind::Slider,
        family: "slider-x",
        axes: &[],
        tools: &[],
        io: [0, 0, 0, 0],
        modes: &[],
        tcp_port: None,
        simulated: true,
        workspace: None,
    },
    Expected {
        id: "generic",
        kind: DeviceKind::Generic,
        family: "generic",
        axes: &[],
        tools: &[],
        io: [0, 0, 0, 0],
        modes: &[],
        tcp_port: None,
        simulated: false,
        workspace: None,
    },
    Expected {
        id: "elbot",
        kind: DeviceKind::Robot,
        family: "elbot",
        axes: &[Axis::X, Axis::Y, Axis::Z, Axis::W, Axis::U, Axis::V],
        tools: &[EndEffectorKind::Vacuum],
        io: [10, 8, 4, 2],
        modes: &[],
        tcp_port: None,
        simulated: true,
        workspace: Some((1100.0, 0.0, 1400.0)),
    },
];

#[test]
fn profile_info_matches_the_documents() {
    let registry = registry();
    for expected in &EXPECTED {
        let id = expected.id;
        let info = registry.get(id).expect(id).info().clone();
        assert_eq!(info.kind, expected.kind, "{id}");
        assert_eq!(info.family, expected.family, "{id}");
        assert_eq!(info.axes, expected.axes, "{id}");
        assert_eq!(info.end_effectors, expected.tools, "{id}");
        assert_eq!(
            [
                info.digital_inputs,
                info.digital_outputs,
                info.analog_inputs,
                info.pwm_outputs
            ],
            expected.io,
            "{id}"
        );
        let modes: BTreeSet<String> = info
            .conveyor_modes
            .iter()
            .map(|m| format!("{m:?}"))
            .collect();
        let wanted: BTreeSet<String> = expected.modes.iter().map(|m| format!("{m:?}")).collect();
        assert_eq!(modes, wanted, "{id}");
        assert_eq!(info.conveyor_modes.len(), expected.modes.len(), "{id}");
        assert_eq!(
            info.tcp.as_ref().map(|tcp| tcp.port),
            expected.tcp_port,
            "{id}"
        );
        assert_eq!(info.simulated, expected.simulated, "{id}");
        assert_eq!(
            info.workspace
                .as_ref()
                .map(|w| (w.radius, w.z_min, w.z_max)),
            expected.workspace,
            "{id}"
        );
    }
}

#[test]
fn profile_info_is_sane() {
    for info in registry().list() {
        let id = &info.id;
        assert!(!info.name.trim().is_empty(), "{id}");
        assert!(
            info.description.len() > 20,
            "{id}: the description is shown to the user"
        );
        // Modbus RTU devices leave the factory at 9600.
        let baud = if info.kind == DeviceKind::Io {
            9_600
        } else {
            115_200
        };
        assert_eq!(info.baud, baud, "{id}");
        if let Some(url) = &info.docs_url {
            assert!(url.starts_with("https://docs.deltaxrobot.com/"), "{id}");
        }
        assert_eq!(
            info.kind == DeviceKind::Robot,
            info.workspace.is_some(),
            "{id}"
        );
        assert_eq!(
            info.kind == DeviceKind::Robot,
            info.motion.is_some(),
            "{id}"
        );
        assert_eq!(
            info.kind == DeviceKind::Robot,
            !info.axes.is_empty(),
            "{id}"
        );
        assert_eq!(
            info.kind == DeviceKind::Conveyor,
            !info.conveyor_modes.is_empty(),
            "{id}"
        );
        assert!(
            !info.conveyor_modes.contains(&ConveyorMode::Unknown),
            "{id}"
        );
        assert!(!info.end_effectors.contains(&EndEffectorKind::None), "{id}");

        if let Some(workspace) = &info.workspace {
            assert!(workspace.radius > 0.0, "{id}");
            assert!(workspace.z_min < workspace.z_max, "{id}");
            for range in [workspace.w, workspace.u, workspace.v]
                .into_iter()
                .flatten()
            {
                assert!(range.min < range.max, "{id}");
            }
            // A range is only given for an axis the model has.
            assert!(
                workspace.w.is_none() || info.axes.contains(&Axis::W),
                "{id}"
            );
            assert!(
                workspace.u.is_none() || info.axes.contains(&Axis::U),
                "{id}"
            );
            assert!(
                workspace.v.is_none() || info.axes.contains(&Axis::V),
                "{id}"
            );
        }
        if let Some(caps) = &info.motion {
            assert!(caps.min_step > 0.0 && caps.min_step < 1.0, "{id}");
            let within = |value: Option<f64>, max: Option<f64>, what: &str| {
                if let Some(value) = value {
                    let max =
                        max.unwrap_or_else(|| panic!("{id}: {what} has a value but no limit"));
                    assert!((0.0..=max).contains(&value), "{id}: {what} {value} > {max}");
                }
            };
            for (name, set) in [("default", &caps.default), ("cautious", &caps.cautious)] {
                within(set.feed, caps.max.feed, name);
                within(set.accel, caps.max.accel, name);
                within(set.jerk, caps.max.jerk, name);
                within(set.start_speed, caps.max.start_speed, name);
                within(set.end_speed, caps.max.end_speed, name);
            }
            let (cautious, default) = (caps.cautious.feed.unwrap(), caps.default.feed.unwrap());
            assert!(
                cautious < default,
                "{id}: cautious motion is slower than the default"
            );
            assert!(caps.max.feed.is_some() && caps.max.accel.is_some(), "{id}");
        }
    }
}

#[test]
fn motion_limits_per_model() {
    let registry = registry();
    let caps = |id: &str| registry.get(id).unwrap().info().motion.clone().unwrap();

    let x3 = caps("delta-x-3");
    // The first-move test of the maker's guide.
    assert_eq!(
        x3.cautious,
        MotionParams {
            feed: Some(100.0),
            accel: Some(1000.0),
            jerk: Some(10000.0),
            start_speed: Some(0.0),
            end_speed: Some(0.0),
        }
    );
    assert_eq!(x3.min_step, 0.1);
    assert!(x3.max.jerk.is_some());

    let x2 = caps("delta-x-2");
    // The firmware's feed cap (900 mm/s; the site says 800), the specification's 20000 mm/s2,
    // no jerk setting.
    assert_eq!(x2.max.feed, Some(900.0));
    assert_eq!(x2.max.accel, Some(20000.0));
    assert_eq!(x2.max.jerk, None);
    assert_eq!(x2.cautious.jerk, None);
    assert_eq!(x2.cautious.start_speed, x2.cautious.end_speed);

    // Delta X S: the specification (3 m/s, 50 m/s2) and the guide's first move, every size.
    for id in ["delta-x-s-d400", "delta-x-s-d600", "delta-x-s-d800"] {
        let xs = caps(id);
        assert_eq!(xs.max.feed, Some(3000.0), "{id}");
        assert_eq!(xs.max.accel, Some(50000.0), "{id}");
        assert_eq!(xs.cautious, x3.cautious, "{id}");
    }
}

fn tool(
    kind: EndEffectorKind,
    on: Option<&str>,
    on_value: Option<&str>,
    off: Option<&str>,
    level: Option<(f64, f64)>,
) -> ToolInfo {
    ToolInfo {
        kind,
        on: on.map(String::from),
        on_value: on_value.map(String::from),
        off: off.map(String::from),
        level: level.map(|(min, max)| AxisRange { min, max }),
    }
}

#[test]
fn tools_say_how_each_end_effector_is_switched() {
    use EndEffectorKind::{Custom, Gripper, Laser, Pen, Vacuum};
    let registry = registry();
    let tools = |id: &str| registry.get(id).unwrap().info().tools.clone();

    // Delta X 3: the vacuum is output D4, the gripper takes an opening, pen mode has
    // nothing to switch.
    assert_eq!(
        tools("delta-x-3"),
        [
            tool(Vacuum, Some("M03 D4"), None, Some("M05"), None),
            tool(
                Gripper,
                None,
                Some("M03 S{value}"),
                Some("M05"),
                Some((0.0, 100.0))
            ),
            tool(Pen, None, None, None, None),
        ]
    );
    // Delta X 2: a bare M03 is the vacuum; the laser never switches on without a power.
    assert_eq!(
        tools("delta-x-2"),
        [
            tool(Vacuum, Some("M03"), None, Some("M05"), None),
            tool(
                Gripper,
                Some("M03"),
                Some("M03 S{value}"),
                Some("M05"),
                Some((0.0, 100.0))
            ),
            tool(Pen, None, None, None, None),
            tool(
                Laser,
                None,
                Some("M03 S{value}"),
                Some("M05"),
                Some((0.0, 255.0))
            ),
            tool(
                Custom,
                Some("M03"),
                Some("M03 S{value}"),
                Some("M05"),
                Some((0.0, 255.0))
            ),
        ]
    );

    // Delta X S: no end-effector command; the vacuum is digital output D0 (an assumed
    // wiring), switched with W1 and off with M05 D0.
    for id in ["delta-x-s-d400", "delta-x-s-d600", "delta-x-s-d800"] {
        assert_eq!(
            tools(id),
            [tool(Vacuum, Some("M03 D0 W1"), None, Some("M05 D0"), None)],
            "{id}"
        );
    }

    for id in IDS {
        let info = registry.get(id).unwrap().info().clone();
        // One entry per end effector, in the same order; none where there is no tool.
        let kinds: Vec<EndEffectorKind> = info.tools.iter().map(|tool| tool.kind).collect();
        assert_eq!(kinds, info.end_effectors, "{id}");
        if info.kind != DeviceKind::Robot {
            assert!(info.tools.is_empty(), "{id}");
            continue;
        }
        // The lines are the ones the typed action writes once the tool is selected.
        let position = if id == "delta-x-3" {
            "0.00,0.00,-360.00"
        } else {
            "X0 Y0 Z-300"
        };
        for tool in &info.tools {
            let context = format!("{id} {:?}", tool.kind);
            let mut rig = Rig::homed_robot(id, position);
            // A model without a select command (Delta X S) has only its default tool.
            let select = DeviceAction::SelectEndEffector { kind: tool.kind };
            if rig.encode(&select).is_ok() {
                rig.act(&select, &[&["Ok"]]);
            }
            let switch = |on: bool, value: Option<f64>| DeviceAction::SetEndEffector { on, value };
            if let Some(on) = &tool.on {
                assert_eq!(rig.lines(&switch(true, None)), [on.as_str()], "{context}");
            }
            match (&tool.on_value, tool.level) {
                (Some(on_value), Some(level)) => {
                    assert!(level.min < level.max, "{context}");
                    for value in [level.min, level.max] {
                        assert_eq!(
                            rig.lines(&switch(true, Some(value))),
                            [on_value.replace("{value}", &format!("{value}"))],
                            "{context}"
                        );
                    }
                    assert_eq!(
                        rig.refusal(&switch(true, Some(level.max + 1.0))),
                        ErrorCode::InvalidArgument,
                        "{context}"
                    );
                }
                (None, None) => {}
                other => panic!("{context}: a level line and its range go together: {other:?}"),
            }
            match &tool.off {
                Some(off) => {
                    assert_eq!(rig.lines(&switch(false, None)), [off.as_str()], "{context}")
                }
                None => {
                    assert_eq!(
                        rig.refusal(&switch(false, None)),
                        ErrorCode::Unsupported,
                        "{context}"
                    );
                    assert_eq!(tool.on, None, "{context}");
                    assert_eq!(tool.on_value, None, "{context}");
                }
            }
        }
    }
}

#[test]
fn initial_state_has_exactly_the_part_of_the_kind() {
    for info in registry().list() {
        let rig = Rig::new(&info.id);
        let state = &rig.state;
        let parts = [
            state.robot.is_some(),
            state.conveyor.is_some(),
            state.encoder.is_some(),
            state.slider.is_some(),
            state.signals.is_some(),
            state.text.is_some(),
        ];
        let wanted = [
            info.kind == DeviceKind::Robot,
            info.kind == DeviceKind::Conveyor,
            // A conveyor board with an encoder input (its profile has `[encoder]`) also
            // tracks the encoder on its belt.
            info.kind == DeviceKind::Encoder
                || ["x-conveyor", "desktop-conveyor"].contains(&info.id.as_str()),
            info.kind == DeviceKind::Slider,
            info.kind == DeviceKind::Io,
            info.kind == DeviceKind::Generic,
        ];
        assert_eq!(parts, wanted, "{}", info.id);

        if let Some(robot) = &state.robot {
            assert_eq!(robot.homed, HomeState::Unknown);
            assert!(!robot.position_trusted && !robot.moving);
            assert_eq!(robot.position, None);
            assert!(robot.absolute, "robots start in absolute coordinates");
            assert_eq!(robot.motion, MotionParams::default());
            assert_eq!(robot.end_effector.kind, EndEffectorKind::None);
            let count = |analog: bool, points: &[deltax_contract::IoPoint]| {
                points.iter().filter(|p| p.analog == analog).count() as u8
            };
            assert_eq!(count(false, &robot.inputs), info.digital_inputs);
            assert_eq!(count(true, &robot.inputs), info.analog_inputs);
            assert_eq!(count(false, &robot.outputs), info.digital_outputs);
            assert_eq!(count(true, &robot.outputs), info.pwm_outputs);
            assert!(robot
                .inputs
                .iter()
                .chain(&robot.outputs)
                .all(|p| p.value.is_none()));
        }
        if let Some(conveyor) = &state.conveyor {
            assert_eq!(conveyor.mode, ConveyorMode::Unknown);
            assert!(!conveyor.running);
        }
        if let Some(slider) = &state.slider {
            assert_eq!(slider.homed, HomeState::Unknown);
            assert_eq!(slider.position, None);
        }
    }
}

#[test]
fn reference_entries_are_complete_and_sendable() {
    let registry = registry();
    for (id, limit) in LINE_LIMITS {
        let mut rig = Rig::new(id);
        // The examples are checked as text here, not as moves a robot may make right now.
        rig.safety.require_home = false;
        let reference = registry.get(id).unwrap().reference();
        let mut names = BTreeSet::new();
        for item in &reference {
            assert_eq!(
                item.category,
                ReferenceCategory::DeviceCommand,
                "{id} {}",
                item.name
            );
            assert_eq!(item.profile.as_deref(), Some(id), "{id} {}", item.name);
            assert!(!item.name.trim().is_empty(), "{id}");
            assert!(!item.signature.trim().is_empty(), "{id} {}", item.name);
            assert!(item.summary.len() > 10, "{id} {}", item.name);
            assert!(
                item.summary.ends_with('.'),
                "{id} {}: {}",
                item.name,
                item.summary
            );
            assert!(
                names.insert(item.name.clone()),
                "{id}: {} is listed twice",
                item.name
            );
            assert!(
                item.signature.starts_with(item.name.trim_end_matches(':')),
                "{id}: signature {} does not show {}",
                item.signature,
                item.name
            );
            let example = item
                .example
                .as_deref()
                .unwrap_or_else(|| panic!("{id} {}: no example", item.name));
            assert!(example.chars().count() <= limit, "{id}: {example}");
            let out = rig
                .raw(example)
                .unwrap_or_else(|error| panic!("{id}: example {example:?} refused: {error:?}"));
            assert_eq!(out.line, example, "{id}");
            assert!(out.timeout_ms > 0, "{id}: {example}");
        }
    }
}

#[test]
fn reference_covers_the_documented_commands() {
    let registry = registry();
    let names = |id: &str| -> BTreeSet<String> {
        registry
            .get(id)
            .unwrap()
            .reference()
            .into_iter()
            .map(|item| item.name)
            .collect()
    };
    let has = |id: &str, wanted: &[&str]| {
        let found = names(id);
        for name in wanted {
            assert!(
                found.contains(*name),
                "{id} has no reference entry for {name}"
            );
        }
    };
    let lacks = |id: &str, unwanted: &[&str]| {
        let found = names(id);
        for name in unwanted {
            assert!(!found.contains(*name), "{id} must not list {name}");
        }
    };

    // docs/reference/devices/robot-x3.md: the G-code page and the text commands.
    has(
        "delta-x-3",
        &[
            "G01",
            "G02",
            "G04",
            "G06",
            "G28",
            "G90",
            "G91",
            "G93",
            "M03",
            "M04",
            "M05",
            "M07",
            "M08",
            "M9",
            "M43",
            "M44",
            "M50",
            "M51",
            "M52",
            "M53",
            "M54",
            "M55",
            "M56",
            "M57",
            "M58",
            "M60",
            "M61",
            "M62",
            "M84",
            "M85",
            "M203",
            "M204",
            "M205",
            "M206",
            "M207",
            "M210",
            "M220",
            "M360",
            "M361",
            "M500",
            "M501",
            "M502",
            "IsDelta",
            "Position",
            "PositionOffset",
            "Angle",
            "HTs",
            "IMEI",
            "Infor",
            "DeltaState",
            "FEEDBACK:",
            "Emergency:Stop",
            "Emergency:Pause",
            "Emergency:Resume",
            "Emergency:Reset",
        ],
    );
    // docs/reference/devices/robot-x2.md.
    has(
        "delta-x-2",
        &[
            "G01",
            "G02",
            "G04",
            "G05",
            "G06",
            "G28",
            "G90",
            "G91",
            "G93",
            "M03",
            "M05",
            "M84",
            "M104",
            "M105",
            "M109",
            "M203",
            "M204",
            "M205",
            "M206",
            "M360",
            "M361",
            "M362",
            "M402",
            "M500",
            "M501",
            "M502",
            "IsDelta",
            "Position",
            "PositionOffset",
            "Emergency:Stop",
            "TempState",
        ],
    );
    // No inputs, outputs or motion words beyond F on this model.
    lacks("delta-x-2", &["M07", "M08", "M210", "M220", "M85"]);

    // docs/reference/devices/robot-xs-v5.md, every size (the table is shared).
    for id in ["delta-x-s-d400", "delta-x-s-d600", "delta-x-s-d800"] {
        has(
            id,
            &[
                "G01",
                "G02",
                "G04",
                "G06",
                "G28",
                "G90",
                "G91",
                "G93",
                "M03",
                "M04",
                "M05",
                "M07",
                "M08",
                "M40",
                "M41",
                "M42",
                "M49",
                "M50",
                "M51",
                "M52",
                "M53",
                "M54",
                "M55",
                "M56",
                "M57",
                "M60",
                "M61",
                "M62",
                "M84",
                "M100",
                "M203",
                "M204",
                "M205",
                "M206",
                "M207",
                "M210",
                "M211",
                "M212",
                "M213",
                "M220",
                "M500",
                "M501",
                "M502",
                "M600",
                "M601",
                "IsDelta",
                "Position",
                "PositionOffset",
                "Angle",
                "HTs",
                "IMEI",
                "Infor",
                "Emergency:Stop",
                "Emergency:Pause",
                "Emergency:Resume",
                "Emergency:Reset",
                "Robot:QueueClear",
                "Queue:Clear",
            ],
        );
        // No end-effector commands, no state query, no motors-on command.
        lacks(id, &["M360", "M85", "DeltaState", "FEEDBACK:"]);
    }

    // docs/reference/devices/conveyor-encoder-x.md.
    let board = [
        "M310",
        "M311",
        "M312",
        "M313",
        "M314",
        "M315",
        "M316",
        "M317",
        "M318",
        "M319",
        "M389",
        "M390",
        "M391",
        "M392",
        "M393",
        "M394",
        "M395",
        "M396",
        "M397",
        "M398",
        "IsXConveyor",
        "IsXEncoder",
        "FirmwareVersion",
        "Date",
        "Address",
        "IP",
    ];
    let v2_only = [
        "M330",
        "M331",
        "M332",
        "M333",
        "M399",
        "Reset",
        "MainboardVersion",
    ];
    has("x-conveyor", &board);
    has("x-conveyor", &v2_only);
    has("x-encoder", &board);
    has("desktop-conveyor", &board);
    lacks("desktop-conveyor", &v2_only);

    assert_eq!(
        names("slider-x"),
        ["M320", "M321", "M322", "M323", "M324"]
            .into_iter()
            .map(String::from)
            .collect()
    );
    assert!(names("generic").is_empty());
}

#[test]
fn probe_steps_ask_each_question_once() {
    let steps = registry().probe_steps();
    let seen: Vec<(&str, &str, DeviceKind, &str, u64)> = steps
        .iter()
        .map(|s| {
            (
                s.send.as_str(),
                s.expect.as_str(),
                s.kind,
                s.profile.as_str(),
                s.timeout_ms,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("IsDelta", "YesDelta", DeviceKind::Robot, "delta-x-3", 800),
            (
                "IsXConveyor",
                "YesXConveyor",
                DeviceKind::Conveyor,
                "x-conveyor",
                800
            ),
            (
                "IsXEncoder",
                "YesXEncoder",
                DeviceKind::Encoder,
                "x-encoder",
                800
            ),
            ("IsElbot", "YesElbot", DeviceKind::Robot, "elbot", 800),
        ]
    );
}

#[test]
fn handshake_and_identity_queries_per_profile() {
    // (profile, handshake send, expected answer, identity queries)
    let table: [(&str, &str, &str, &[&str]); 10] = [
        ("delta-x-3", "IsDelta", "YesDelta", &["Infor"]),
        ("delta-x-2", "IsDelta", "YesDelta", &["Infor"]),
        ("delta-x-s-d400", "IsDelta", "YesDelta", &["Infor"]),
        ("delta-x-s-d600", "IsDelta", "YesDelta", &["Infor"]),
        ("delta-x-s-d800", "IsDelta", "YesDelta", &["Infor"]),
        (
            "x-conveyor",
            "IsXConveyor",
            "YesXConveyor",
            &["FirmwareVersion", "MainboardVersion"],
        ),
        (
            "desktop-conveyor",
            "IsXConveyor",
            "YesXConveyor",
            &["FirmwareVersion"],
        ),
        (
            "x-encoder",
            "IsXEncoder",
            "YesXEncoder",
            &["FirmwareVersion", "MainboardVersion"],
        ),
        // Never probed: the only candidate command would release the slider's motor.
        ("slider-x", "", "", &[]),
        ("generic", "", "", &[]),
    ];
    let registry = registry();
    for (id, send, expect, queries) in table {
        let protocol = registry.get(id).unwrap();
        let step = protocol.handshake();
        assert_eq!(
            (step.send.as_str(), step.expect.as_str()),
            (send, expect),
            "{id}"
        );
        assert_eq!(step.profile, id);
        assert_eq!(step.kind, protocol.info().kind, "{id}");
        assert_eq!(step.timeout_ms > 0, !send.is_empty(), "{id}");

        let identify = protocol.identify();
        let lines: Vec<&str> = identify.iter().map(|o| o.line.as_str()).collect();
        assert_eq!(lines, queries, "{id}");
        for out in &identify {
            assert_eq!(out.completion, Completion::Reply, "{id} {}", out.line);
            assert_eq!(out.class, CommandClass::Query, "{id} {}", out.line);
            // Robots answer `Infor` at once; a silent Delta X 2 (observed) costs the whole
            // wait on every scan, so theirs is short. The boards keep a second.
            let wait = if id.starts_with("delta-x-") {
                400
            } else {
                1000
            };
            assert_eq!(out.timeout_ms, wait, "{id} {}", out.line);
        }
    }
}

fn identity(model: Option<&str>, firmware: Option<&str>) -> DeviceIdentity {
    DeviceIdentity {
        model: model.map(String::from),
        firmware: firmware.map(String::from),
        ..DeviceIdentity::default()
    }
}

#[test]
fn profiles_are_recognised_from_the_identity() {
    use DeviceKind::{Conveyor, Encoder, Generic, Robot, Slider};
    // (kind, model, firmware, profile)
    type Row = (
        DeviceKind,
        Option<&'static str>,
        Option<&'static str>,
        Option<&'static str>,
    );
    let table: [Row; 27] = [
        // `Infor` of a Delta X 3 (robot-useful-commands.md): firmware 1.08.
        (Robot, Some("DELTA_X_3"), Some("1.08"), Some("delta-x-3")),
        (Robot, Some("DELTA_X_3"), Some("V1.02"), Some("delta-x-3")),
        (Robot, Some(" DELTA_X_3 "), Some("1.9.9"), Some("delta-x-3")),
        // Firmware 2.x of the Delta X 3 speaks another dialect: no profile yet.
        (Robot, Some("DELTA_X_3"), Some("2.0.0"), None),
        (Robot, Some("DELTA_X_3"), Some("2.1"), None),
        // The firmware rule cannot be checked without a version.
        (Robot, Some("DELTA_X_3"), None, None),
        (Robot, Some("DELTA_X_3"), Some("beta"), None),
        (Robot, Some("DELTA_X_2"), None, Some("delta-x-2")),
        (Robot, Some("DELTA_X_2"), Some("3.4"), Some("delta-x-2")),
        // Delta X S V5, one profile per size. [assumed] model strings: only a V4 one is
        // documented. A Delta X 3 or 2 is never taken for one, nor the other way round.
        (
            Robot,
            Some("DELTA_XS_V5_D400"),
            Some("V1.0"),
            Some("delta-x-s-d400"),
        ),
        (
            Robot,
            Some("DELTA_XS_V5_D600"),
            None,
            Some("delta-x-s-d600"),
        ),
        (
            Robot,
            Some("DELTA_XS_V5_D800"),
            Some("V1.0"),
            Some("delta-x-s-d800"),
        ),
        (Robot, Some("DELTA_XS_D800"), None, Some("delta-x-s-d800")),
        (Robot, Some("DELTA_XS_V5_D1000"), None, None),
        (Robot, Some("DELTA_XS_V5"), None, None),
        (Robot, Some("DELTA_X_S"), None, None),
        (Robot, Some("DELTA_X_3_D800"), Some("1.08"), None),
        // Models without a profile, and robots that did not answer `Infor`: the user picks.
        // The V4 turns its arcs the other way, so no V5 profile takes it.
        (Robot, Some("DELTA_XS_V4_D800"), Some("V1.0"), None),
        (Robot, Some("DELTA_X_30"), Some("1.0"), None),
        (Robot, None, None, None),
        // The same handshake, told apart by the firmware version.
        (Conveyor, None, Some("2.1.1"), Some("x-conveyor")),
        (Conveyor, None, Some("2.0.0"), Some("x-conveyor")),
        (Conveyor, None, Some("1.1.3"), Some("desktop-conveyor")),
        (Conveyor, None, None, None),
        (Encoder, None, Some("1.1.3"), Some("x-encoder")),
        (Slider, None, None, Some("slider-x")),
        (Generic, Some("anything"), None, Some("generic")),
    ];
    let registry = registry();
    for (kind, model, firmware, profile) in table {
        assert_eq!(
            registry
                .match_profile(kind, &identity(model, firmware))
                .as_deref(),
            profile,
            "{kind:?} {model:?} {firmware:?}"
        );
    }
}

#[test]
fn identity_replies_are_folded_through_the_trait() {
    let strings = |lines: &[&str]| lines.iter().map(|l| l.to_string()).collect::<Vec<_>>();
    let registry = registry();

    // robot-useful-commands.md: the four lines of `Infor`.
    let robot = registry.get("delta-x-3").unwrap();
    let mut identity = DeviceIdentity {
        handshake: "YesDelta".into(),
        ..DeviceIdentity::default()
    };
    robot.on_identity(
        &mut identity,
        "Infor",
        &strings(&[
            "@Delta X Robotics",
            "Main_board_version: V1.02",
            "Firmware_version: 1.08",
            "Model: DELTA_X_3",
        ]),
    );
    assert_eq!(identity.model.as_deref(), Some("DELTA_X_3"));
    assert_eq!(identity.firmware.as_deref(), Some("1.08"));
    assert_eq!(
        registry
            .match_profile(DeviceKind::Robot, &identity)
            .as_deref(),
        Some("delta-x-3")
    );

    // conveyor-encoder-x.md: one `Key:value` line per query.
    let board = registry.get("x-conveyor").unwrap();
    let mut identity = DeviceIdentity {
        handshake: "YesXConveyor".into(),
        ..DeviceIdentity::default()
    };
    board.on_identity(
        &mut identity,
        "FirmwareVersion",
        &strings(&["FirmwareVersion:1.1.3"]),
    );
    // The older board does not document this query: silence changes nothing.
    board.on_identity(&mut identity, "MainboardVersion", &[]);
    assert_eq!(identity.firmware.as_deref(), Some("1.1.3"));
    assert!(identity.extra.is_empty());
    assert_eq!(
        registry
            .match_profile(DeviceKind::Conveyor, &identity)
            .as_deref(),
        Some("desktop-conveyor")
    );

    let mut identity = DeviceIdentity::default();
    board.on_identity(
        &mut identity,
        "FirmwareVersion",
        &strings(&["FirmwareVersion:2.1.1"]),
    );
    board.on_identity(
        &mut identity,
        "MainboardVersion",
        &strings(&["MainboardVersion:2.1"]),
    );
    assert_eq!(identity.extra["MainboardVersion"], "2.1");
    assert_eq!(
        registry
            .match_profile(DeviceKind::Conveyor, &identity)
            .as_deref(),
        Some("x-conveyor")
    );
}
