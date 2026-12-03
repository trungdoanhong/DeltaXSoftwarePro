//! Property-style checks: a few rules that must hold for every input, tried on many
//! generated ones, and the kinematics through the public API. The generator is seeded, so
//! a failure repeats.

mod common;

use common::{jog, move_by, move_to, move_with, registry, Dice, End, Rig, LINE_LIMITS};
use deltax_contract::{
    Axis, CommandClass, Completion, ConveyorMode, DeviceAction, DeviceKind, DeviceOptions,
    EndEffectorKind, ErrorCode, HomeState, LineClass, MotionParams, Outgoing, Position,
    PositionTarget, ProfileSource, SafetySettings, Workspace,
};
use deltax_protocol::kinematics::{check_workspace, forward, inverse, DeltaGeometry};

// ───────────────────────────── kinematics ─────────────────────────────

/// One robot model: the `[robot.geometry]` of its profile and where it sits after homing.
/// `accepted_moves_follow_the_workspace_and_the_arms` ties these numbers to the profiles.
struct Arm {
    profile: &'static str,
    geometry: DeltaGeometry,
    theta_min: f64,
    theta_max: f64,
    home: &'static str,
}

const ARMS: [Arm; 2] = [
    Arm {
        profile: "delta-x-3",
        geometry: DeltaGeometry {
            f: 290.0,
            e: 105.0,
            rf: 120.0,
            re: 340.0,
            z_offset: 68.0,
        },
        theta_min: -35.5,
        theta_max: 90.0,
        home: "0,0,-304.09",
    },
    Arm {
        profile: "delta-x-2",
        geometry: DeltaGeometry {
            f: 290.0,
            e: 106.7,
            rf: 120.0,
            re: 340.5,
            z_offset: 0.0,
        },
        // The home angle, confirmed on a real robot (conflict 10).
        theta_min: -33.472,
        theta_max: 90.0,
        home: "0,0,-237.99",
    },
];

/// The tolerance of the joint limits (degrees).
const THETA_SLACK: f64 = 0.25;

fn workspace_of(profile: &str) -> Workspace {
    registry()
        .get(profile)
        .and_then(|protocol| protocol.info().workspace.clone())
        .unwrap_or_else(|| panic!("{profile} has a workspace"))
}

#[test]
fn forward_undoes_inverse_over_the_workspace() {
    for arm in &ARMS {
        let ws = workspace_of(arm.profile);
        let (mut reachable, mut total) = (0, 0);
        let mut x = -ws.radius;
        while x <= ws.radius {
            let mut y = -ws.radius;
            while y <= ws.radius {
                let mut z = ws.z_min;
                while z <= ws.z_max {
                    if x.hypot(y) <= ws.radius {
                        total += 1;
                        if let Some(angles) = inverse(&arm.geometry, x, y, z) {
                            reachable += 1;
                            let (fx, fy, fz) = forward(&arm.geometry, angles)
                                .unwrap_or_else(|| panic!("{}: {angles:?}", arm.profile));
                            let error = (fx - x).abs().max((fy - y).abs()).max((fz - z).abs());
                            assert!(
                                error < 1e-6,
                                "{}: X{x} Y{y} Z{z} came back as X{fx} Y{fy} Z{fz}",
                                arm.profile
                            );
                        }
                        // The middle of the workspace is reachable everywhere. (Towards
                        // the top the joint limits cut the corners off.)
                        if x.hypot(y) <= 80.0 && z >= ws.z_min + 40.0 && z <= ws.z_max - 60.0 {
                            let angles = inverse(&arm.geometry, x, y, z)
                                .unwrap_or_else(|| panic!("{}: X{x} Y{y} Z{z}", arm.profile));
                            for angle in angles {
                                assert!(
                                    angle > arm.theta_min && angle < arm.theta_max,
                                    "{}: X{x} Y{y} Z{z} needs {angle} degrees",
                                    arm.profile
                                );
                            }
                        }
                    }
                    z += 7.0;
                }
                y += 10.0;
            }
            x += 10.0;
        }
        assert!(total > 20_000, "{}: {total} points", arm.profile);
        assert!(
            reachable * 10 >= total * 8,
            "{}: only {reachable} of {total} points have a solution",
            arm.profile
        );
    }
}

#[test]
fn documented_poses_of_the_delta_x3() {
    let x3 = &ARMS[0].geometry;
    // The two data points of the reference: all joints at 0° and at 10°.
    for (angle, z) in [(0.0, -360.46), (10.0, -382.37)] {
        let (x, y, found) = forward(x3, [angle; 3]).unwrap();
        assert!(x.abs() < 1e-9 && y.abs() < 1e-9, "{angle}°: X{x} Y{y}");
        assert!(
            (found - z).abs() < 0.01,
            "{angle}°: Z{found}, documented {z}"
        );
        let angles = inverse(x3, 0.0, 0.0, z).unwrap();
        for found in angles {
            assert!((found - angle).abs() < 0.01, "Z{z}: {found}°");
        }
    }
    // Lower means a larger angle; the home position is the upper end of the travel.
    let mut last = f64::NEG_INFINITY;
    for step in 0..=20 {
        let z = -304.09 - f64::from(step) * 10.0;
        let [a, b, c] = inverse(x3, 0.0, 0.0, z).unwrap();
        assert!((a - b).abs() < 1e-9 && (b - c).abs() < 1e-9, "Z{z}");
        assert!(a > last, "Z{z}: {a}° after {last}°");
        last = a;
    }
    let [home, _, _] = inverse(x3, 0.0, 0.0, -304.09).unwrap();
    assert!((home + 34.44).abs() < 0.05, "home is at {home}°");
}

#[test]
fn the_three_arms_are_alike() {
    let mut dice = Dice::new(7);
    for arm in &ARMS {
        let ws = workspace_of(arm.profile);
        let mut checked = 0;
        while checked < 300 {
            let (x, y) = (dice.range(-120.0, 120.0), dice.range(-120.0, 120.0));
            let z = dice.range(ws.z_min + 40.0, ws.z_max - 20.0);
            let Some([a, b, c]) = inverse(&arm.geometry, x, y, z) else {
                continue;
            };
            checked += 1;
            // Arm 1 lies on the Y axis: mirroring X swaps the two other arms.
            let mirrored = inverse(&arm.geometry, -x, y, z).unwrap();
            for (found, expected) in mirrored.into_iter().zip([a, c, b]) {
                assert!((found - expected).abs() < 1e-7, "X{x} Y{y} Z{z}");
            }
            // A third of a turn about Z hands every arm the work of its neighbour.
            let (sin, cos) = 120.0_f64.to_radians().sin_cos();
            let turned = inverse(&arm.geometry, x * cos - y * sin, x * sin + y * cos, z).unwrap();
            let shifted = [[b, c, a], [c, a, b]];
            assert!(
                shifted.iter().any(|expected| {
                    turned
                        .iter()
                        .zip(expected)
                        .all(|(found, expected)| (found - expected).abs() < 1e-7)
                }),
                "X{x} Y{y} Z{z}: {turned:?} is not a rotation of {:?}",
                [a, b, c]
            );
        }
    }
}

#[test]
fn unreachable_points_have_no_solution() {
    let x3 = ARMS[0].geometry;
    let unreachable = [
        (600.0, 0.0, -400.0),
        (0.0, -600.0, -400.0),
        (0.0, 0.0, -530.0),
        (0.0, 0.0, -1000.0),
        (300.0, 300.0, -500.0),
        // The plane of the shoulders.
        (0.0, 0.0, -68.0),
        (f64::NAN, 0.0, -400.0),
        (0.0, f64::INFINITY, -400.0),
        (0.0, 0.0, f64::NEG_INFINITY),
    ];
    for (x, y, z) in unreachable {
        assert_eq!(inverse(&x3, x, y, z), None, "X{x} Y{y} Z{z}");
    }
    // A geometry that is not one.
    let broken = [
        DeltaGeometry { rf: 0.0, ..x3 },
        DeltaGeometry { re: -340.0, ..x3 },
        DeltaGeometry { f: f64::NAN, ..x3 },
        DeltaGeometry {
            z_offset: f64::INFINITY,
            ..x3
        },
    ];
    for geometry in broken {
        assert_eq!(inverse(&geometry, 0.0, 0.0, -400.0), None, "{geometry:?}");
        assert_eq!(forward(&geometry, [0.0; 3]), None, "{geometry:?}");
    }
    // Poses no linkage can take.
    assert_eq!(forward(&x3, [f64::NAN, 0.0, 0.0]), None);
    assert_eq!(forward(&x3, [0.0, f64::INFINITY, 0.0]), None);
    let short_forearms = DeltaGeometry { re: 10.0, ..x3 };
    assert_eq!(forward(&short_forearms, [0.0; 3]), None);
    assert_eq!(inverse(&short_forearms, 0.0, 0.0, -400.0), None);
}

#[test]
fn workspace_boundaries() {
    let ws = workspace_of("delta-x-3");
    assert_eq!((ws.radius, ws.z_min, ws.z_max), (170.0, -518.0, -300.0));
    let at = |x: f64, y: f64, z: f64| Position {
        x,
        y,
        z,
        ..Position::default()
    };
    let turned = |w: Option<f64>, u: Option<f64>, v: Option<f64>| Position {
        z: -400.0,
        w,
        u,
        v,
        ..Position::default()
    };
    // (position, the axis named by the refusal; `None` = inside)
    let cases: &[(Position, Option<&str>)] = &[
        (at(0.0, 0.0, -400.0), None),
        // The rim, to half the resolution of the wire (0.001 mm).
        (at(170.0, 0.0, -400.0), None),
        (at(0.0, -170.0, -400.0), None),
        (at(170.0004, 0.0, -400.0), None),
        (at(170.001, 0.0, -400.0), Some("XY")),
        (at(-170.001, 0.0, -400.0), Some("XY")),
        // The limit is a circle, not a square.
        (at(120.2, 120.2, -400.0), None),
        (at(120.3, -120.3, -400.0), Some("XY")),
        (at(169.0, 169.0, -400.0), Some("XY")),
        // Floor and ceiling.
        (at(0.0, 0.0, -518.0), None),
        (at(0.0, 0.0, -518.0004), None),
        (at(0.0, 0.0, -518.001), Some("Z")),
        (at(0.0, 0.0, -300.0), None),
        (at(0.0, 0.0, -299.999), Some("Z")),
        (at(0.0, 0.0, 0.0), Some("Z")),
        // The first limit that is broken is the one named.
        (at(500.0, 0.0, -900.0), Some("XY")),
        // The turning axes, when the position has them.
        (turned(Some(0.0), Some(360.0), None), None),
        (turned(Some(360.001), None, None), Some("W")),
        (turned(Some(-0.001), None, None), Some("W")),
        (turned(Some(180.0), Some(-1.0), None), Some("U")),
        (turned(None, Some(361.0), None), Some("U")),
        // This model has no V axis, so no V limit either.
        (turned(None, None, Some(99_999.0)), None),
        // Not a number is not inside.
        (at(f64::NAN, 0.0, -400.0), Some("XY")),
        (at(0.0, 0.0, f64::NAN), Some("Z")),
        (turned(Some(f64::INFINITY), None, None), Some("W")),
    ];
    for (position, expected) in cases {
        match (check_workspace(&ws, position), expected) {
            (Ok(()), None) => {}
            (Err(error), Some(axis)) => {
                assert_eq!(error.code, ErrorCode::OutOfWorkspace, "{position:?}");
                assert!(
                    error.message.starts_with(&format!("{axis} is outside")),
                    "{position:?}: {}",
                    error.message
                );
            }
            (found, _) => panic!("{position:?}: expected {expected:?}, got {found:?}"),
        }
    }
    // Every model's workspace holds its own home position.
    for arm in &ARMS {
        let ws = workspace_of(arm.profile);
        let home = Rig::homed_robot(arm.profile, arm.home);
        let position = home.robot().position.unwrap();
        assert_eq!(check_workspace(&ws, &position), Ok(()), "{}", arm.profile);
    }
}

// ───────────────────────────── moves against the workspace ─────────────────────────────

fn round3(value: f64) -> f64 {
    let rounded = (value * 1000.0).round() / 1000.0;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

fn axis_slot(position: &mut Position, axis: Axis) -> Option<&mut f64> {
    match axis {
        Axis::X => Some(&mut position.x),
        Axis::Y => Some(&mut position.y),
        Axis::Z => Some(&mut position.z),
        Axis::W => position.w.as_mut(),
        Axis::U => position.u.as_mut(),
        Axis::V => position.v.as_mut(),
    }
}

fn set_axis(position: &mut Position, axis: Axis, value: f64) {
    match axis {
        Axis::X => position.x = value,
        Axis::Y => position.y = value,
        Axis::Z => position.z = value,
        Axis::W => position.w = Some(value),
        Axis::U => position.u = Some(value),
        Axis::V => position.v = Some(value),
    }
}

fn named(target: &PositionTarget) -> Vec<(Axis, f64)> {
    [
        (Axis::X, target.x),
        (Axis::Y, target.y),
        (Axis::Z, target.z),
        (Axis::W, target.w),
        (Axis::U, target.u),
        (Axis::V, target.v),
    ]
    .into_iter()
    .filter_map(|(axis, value)| Some((axis, value?)))
    .collect()
}

/// Where the tool is after `action`, worked out independently of the crate. An offset on a
/// turning axis whose angle is not known leaves it unknown.
fn destination(from: Position, action: &DeviceAction) -> Position {
    let mut to = from;
    let mut shift = |axis: Axis, offset: f64| {
        if let Some(slot) = axis_slot(&mut to, axis) {
            *slot = round3(*slot + round3(offset));
        }
    };
    match action {
        DeviceAction::Jog { axis, distance, .. } => shift(*axis, *distance),
        DeviceAction::MoveTo {
            target,
            relative: true,
            ..
        } => {
            for (axis, offset) in named(target) {
                shift(axis, offset);
            }
        }
        DeviceAction::MoveTo { target, .. } => {
            for (axis, value) in named(target) {
                set_axis(&mut to, axis, round3(value));
            }
        }
        other => panic!("{other:?} is not a move"),
    }
    to
}

/// Whether a position is allowed: `None` when it is too close to a limit to say without
/// knowing the tolerances.
fn allowed(arm: &Arm, ws: &Workspace, position: &Position) -> Option<bool> {
    const EDGE: f64 = 0.002;
    let radius = position.x.hypot(position.y);
    let mut close = (radius - ws.radius).abs() < EDGE
        || (position.z - ws.z_min).abs() < EDGE
        || (position.z - ws.z_max).abs() < EDGE;
    let mut inside = radius <= ws.radius && position.z >= ws.z_min && position.z <= ws.z_max;
    let turning = [(position.w, ws.w), (position.u, ws.u), (position.v, ws.v)];
    for (value, range) in turning {
        if let (Some(value), Some(range)) = (value, range) {
            close |= (value - range.min).abs() < EDGE || (value - range.max).abs() < EDGE;
            inside &= value >= range.min && value <= range.max;
        }
    }
    match inverse(&arm.geometry, position.x, position.y, position.z) {
        None => inside = false,
        Some(angles) => {
            for angle in angles {
                close |= (angle - arm.theta_min).abs() < 2.0 * THETA_SLACK
                    || (angle - arm.theta_max).abs() < 2.0 * THETA_SLACK;
                inside &= angle >= arm.theta_min && angle <= arm.theta_max;
            }
        }
    }
    (!close).then_some(inside)
}

fn some_axes(
    dice: &mut Dice,
    axes: &[Axis],
    mut value: impl FnMut(&mut Dice, Axis) -> f64,
) -> Vec<(Axis, f64)> {
    loop {
        let mut chosen = Vec::new();
        for axis in axes {
            if dice.below(3) == 0 {
                chosen.push((*axis, value(dice, *axis)));
            }
        }
        if !chosen.is_empty() {
            return chosen;
        }
    }
}

/// A random walk of moves and jogs, each one executed when the app lets it through.
#[test]
fn accepted_moves_follow_the_workspace_and_the_arms() {
    for arm in &ARMS {
        let mut dice = Dice::new(0xD17A);
        let ws = workspace_of(arm.profile);
        let mut rig = Rig::homed_robot(arm.profile, arm.home);
        let axes = rig.protocol.info().axes.clone();
        let coordinate = |dice: &mut Dice, axis: Axis| match axis {
            Axis::X | Axis::Y => dice.range(-ws.radius * 1.1, ws.radius * 1.1),
            Axis::Z => dice.range(ws.z_min - 12.0, ws.z_max + 12.0),
            _ => dice.range(-40.0, 400.0),
        };
        let offset = |dice: &mut Dice, _: Axis| {
            let size = dice.range(0.5, 60.0);
            if dice.coin() {
                size
            } else {
                -size
            }
        };
        let (mut accepted, mut refused, mut unclear) = (0, 0, 0);
        for step in 0..4000 {
            let action = match dice.below(4) {
                0 => move_to(&[
                    (Axis::X, coordinate(&mut dice, Axis::X)),
                    (Axis::Y, coordinate(&mut dice, Axis::Y)),
                    (Axis::Z, coordinate(&mut dice, Axis::Z)),
                ]),
                1 => move_to(&some_axes(&mut dice, &axes, coordinate)),
                2 => {
                    let axis = dice.pick(&axes);
                    jog(axis, offset(&mut dice, axis))
                }
                _ => move_by(&some_axes(&mut dice, &axes, offset)),
            };
            let from = rig.robot().position.expect("a known position");
            let to = destination(from, &action);
            let verdict = allowed(arm, &ws, &to);
            let context = format!("{} step {step}: {action:?} from {from:?}", arm.profile);
            match rig.encode(&action) {
                Ok(lines) => {
                    assert_ne!(verdict, Some(false), "{context} was let through");
                    for line in &lines {
                        let (_, end) = rig.exchange(line, &["Ok"]);
                        assert_eq!(end, End::Ok, "{context}");
                    }
                    // The app's view of the robot is where the move went...
                    let now = rig.robot().position.unwrap();
                    assert_eq!(now, to, "{context}");
                    assert!(
                        rig.robot().absolute && rig.robot().position_trusted,
                        "{context}"
                    );
                    // ...and that is a place the robot may be.
                    assert_eq!(check_workspace(&ws, &now), Ok(()), "{context}");
                    let angles = inverse(&arm.geometry, now.x, now.y, now.z)
                        .unwrap_or_else(|| panic!("{context}: out of reach"));
                    for angle in angles {
                        assert!(
                            angle >= arm.theta_min - THETA_SLACK - 1e-9
                                && angle <= arm.theta_max + THETA_SLACK + 1e-9,
                            "{context}: an arm at {angle} degrees"
                        );
                    }
                    accepted += 1;
                }
                Err(error) => {
                    assert_eq!(
                        error.code,
                        ErrorCode::OutOfWorkspace,
                        "{context}: {error:?}"
                    );
                    assert_ne!(verdict, Some(true), "{context} was refused: {error:?}");
                    assert_eq!(rig.robot().position, Some(from), "{context}");
                    refused += 1;
                }
            }
            if verdict.is_none() {
                unclear += 1;
            }
        }
        assert!(accepted > 1000, "{}: {accepted} accepted", arm.profile);
        assert!(refused > 500, "{}: {refused} refused", arm.profile);
        assert!(
            unclear < 200,
            "{}: {unclear} too close to call",
            arm.profile
        );
    }
}

/// The digits after the decimal point of a number as it is written on the wire.
fn decimals(text: &str) -> usize {
    text.split_once('.')
        .map_or(0, |(_, fraction)| fraction.len())
}

#[test]
fn coordinates_go_out_rounded_to_a_thousandth() {
    let mut dice = Dice::new(42);
    for arm in &ARMS {
        let rig = Rig::homed_robot(arm.profile, arm.home);
        for _ in 0..2000 {
            let wanted = [
                (Axis::X, dice.range(-60.0, 60.0)),
                (Axis::Y, dice.range(-60.0, 60.0)),
                (Axis::Z, dice.range(-420.0, -340.0)),
                // Now and then a value that rounds to zero from below.
                (
                    Axis::W,
                    if dice.below(8) == 0 {
                        -0.0004
                    } else {
                        dice.range(0.0, 360.0)
                    },
                ),
            ];
            let lines = rig.lines(&move_to(&wanted));
            let line = lines.last().unwrap();
            let mut words = line.split(' ');
            assert_eq!(words.next(), Some("G01"), "{line}");
            for (axis, value) in wanted {
                let word = words
                    .next()
                    .unwrap_or_else(|| panic!("{line}: no {axis:?} word"));
                let letter = format!("{axis:?}");
                let number = word
                    .strip_prefix(&letter)
                    .unwrap_or_else(|| panic!("{line}"));
                assert!(decimals(number) <= 3, "{line}");
                assert!(!number.contains(['e', 'E', '+']), "{line}");
                assert!(!number.ends_with('.') && number != "-0", "{line}");
                assert!(
                    !(number.contains('.') && number.ends_with('0')),
                    "{line}: trailing zero"
                );
                let sent: f64 = number.parse().unwrap_or_else(|_| panic!("{line}"));
                assert!((sent - value).abs() <= 0.0005 + 1e-9, "{line}: {value}");
            }
        }
    }
}

// ───────────────────────────── generated actions ─────────────────────────────

/// A number as a caller may pass it: mostly ordinary, now and then absurd.
fn wild(dice: &mut Dice, low: f64, high: f64) -> f64 {
    match dice.below(26) {
        0 => f64::NAN,
        1 => f64::INFINITY,
        2 => f64::NEG_INFINITY,
        3 => 1e300,
        4 => -1e300,
        5 => f64::MAX,
        6 => 0.0,
        7 => -0.0,
        8 => 123_456_789.123_456_79,
        9 => 1e-9,
        10 => -1e-4,
        _ => dice.range(low, high),
    }
}

fn perhaps(dice: &mut Dice, low: f64, high: f64) -> Option<f64> {
    (dice.below(3) != 0).then(|| wild(dice, low, high))
}

fn wild_motion(dice: &mut Dice) -> MotionParams {
    MotionParams {
        feed: perhaps(dice, 0.0, 2500.0),
        accel: perhaps(dice, 0.0, 60_000.0),
        jerk: perhaps(dice, 0.0, 2_000_000.0),
        start_speed: perhaps(dice, 0.0, 900.0),
        end_speed: perhaps(dice, 0.0, 900.0),
    }
}

const AXES: [Axis; 6] = [Axis::X, Axis::Y, Axis::Z, Axis::W, Axis::U, Axis::V];
const TOOLS: [EndEffectorKind; 6] = [
    EndEffectorKind::None,
    EndEffectorKind::Vacuum,
    EndEffectorKind::Gripper,
    EndEffectorKind::Pen,
    EndEffectorKind::Laser,
    EndEffectorKind::Custom,
];
const MODES: [ConveyorMode; 6] = [
    ConveyorMode::Unknown,
    ConveyorMode::Output,
    ConveyorMode::Position,
    ConveyorMode::Velocity,
    ConveyorMode::Input,
    ConveyorMode::Manual,
];

/// Any action with any arguments, for any kind of device.
fn wild_action(dice: &mut Dice) -> DeviceAction {
    match dice.below(22) {
        0 => DeviceAction::Home,
        1 | 2 => DeviceAction::Jog {
            axis: dice.pick(&AXES),
            distance: wild(dice, -80.0, 80.0),
            feed: perhaps(dice, 0.0, 2500.0),
        },
        3..=6 => DeviceAction::MoveTo {
            target: PositionTarget {
                x: perhaps(dice, -200.0, 200.0),
                y: perhaps(dice, -200.0, 200.0),
                z: perhaps(dice, -550.0, -200.0),
                w: perhaps(dice, -50.0, 400.0),
                u: (dice.below(4) == 0).then(|| wild(dice, -50.0, 400.0)),
                v: (dice.below(12) == 0).then(|| wild(dice, -50.0, 400.0)),
            },
            relative: dice.below(3) == 0,
            motion: dice.coin().then(|| wild_motion(dice)),
        },
        7 => DeviceAction::SetMotion {
            motion: wild_motion(dice),
        },
        8 => DeviceAction::SetEndEffector {
            on: dice.coin(),
            value: perhaps(dice, -10.0, 300.0),
        },
        9 => DeviceAction::SelectEndEffector {
            kind: dice.pick(&TOOLS),
        },
        10 => DeviceAction::SetOutput {
            index: dice.below(40) as u8,
            analog: dice.coin(),
            value: wild(dice, -10.0, 300.0),
        },
        11 => DeviceAction::ReadInputs,
        12 => DeviceAction::SetMotors {
            enabled: dice.coin(),
        },
        13 => DeviceAction::QueryPosition,
        14 => DeviceAction::ConveyorSetMode {
            mode: dice.pick(&MODES),
        },
        15 => DeviceAction::ConveyorRun {
            speed: wild(dice, -600.0, 600.0),
        },
        16 => DeviceAction::ConveyorMoveTo {
            position: wild(dice, -5000.0, 5000.0),
            speed: perhaps(dice, -10.0, 600.0),
        },
        17 => DeviceAction::EncoderRead,
        18 => DeviceAction::EncoderReset,
        19 => DeviceAction::EncoderAutoReport {
            interval_ms: dice.pick(&[0, 1, 5, 10, 100, 500, 60_000, u32::MAX]),
        },
        20 => DeviceAction::SliderHome,
        _ => {
            if dice.below(4) == 0 {
                DeviceAction::SliderRelease
            } else {
                DeviceAction::SliderMoveTo {
                    position: wild(dice, -50.0, 400.0),
                    speed: perhaps(dice, -5.0, 120.0),
                    accel: perhaps(dice, -5.0, 1500.0),
                }
            }
        }
    }
}

fn home_reply(profile: &str) -> &'static str {
    ARMS.iter()
        .find(|arm| arm.profile == profile)
        .map_or("0,0,-350", |arm| arm.home)
}

/// Name of the state of a robot in its software stop (see `a_stopped_robot_is_only_asked`).
const STOPPED: &str = "stopped";

/// The software stop of a robot is latched.
fn is_stopped(rig: &Rig) -> bool {
    rig.state.robot.as_ref().is_some_and(|robot| robot.stopped)
}

/// A device of this profile in each of the states that change what it may be sent.
fn states(profile: &str) -> Vec<(&'static str, Rig)> {
    let fresh = Rig::new(profile);
    let kind = fresh.protocol.info().kind;
    let mut rigs = vec![("just connected", fresh)];
    match kind {
        DeviceKind::Robot => {
            rigs.push(("homed", Rig::homed_robot(profile, home_reply(profile))));
            let mut relative = Rig::homed_robot(profile, "20.5,-30.25,-380.125");
            assert_eq!(relative.send("G91", &["Ok"]).1, End::Ok);
            rigs.push(("homed, relative coordinates", relative));
            let mut homing = Rig::new(profile);
            assert_eq!(homing.send("G28", &[]).1, End::Pending);
            rigs.push(("homing", homing));
            let mut lost = Rig::homed_robot(profile, home_reply(profile));
            lost.protocol.on_uncertain(&mut lost.state);
            rigs.push(("after an unknown outcome", lost));
            let mut stopped = Rig::homed_robot(profile, home_reply(profile));
            let stop = stopped.protocol.stop_lines();
            assert_eq!(stopped.exchange(&stop[0], &["Delta:Stop"]).1, End::Ok);
            rigs.push((STOPPED, stopped));
        }
        DeviceKind::Slider => {
            let mut homed = Rig::new(profile);
            homed.act(&DeviceAction::SliderHome, &[&["Ok"]]);
            rigs.push(("homed", homed));
            let mut homing = Rig::new(profile);
            assert_eq!(homing.send("M320", &[]).1, End::Pending);
            rigs.push(("homing", homing));
            let mut released = Rig::new(profile);
            released.act(&DeviceAction::SliderHome, &[&["Ok"]]);
            released.act(&DeviceAction::SliderRelease, &[&["Ok"]]);
            rigs.push(("released", released));
        }
        DeviceKind::Conveyor => {
            for (name, line) in [("position mode", "M310 1"), ("velocity mode", "M310 2")] {
                let mut rig = Rig::new(profile);
                assert_eq!(rig.send(line, &["Ok"]).1, End::Ok);
                rigs.push((name, rig));
            }
        }
        _ => {}
    }
    rigs
}

fn is_homed(rig: &Rig) -> bool {
    let robot = rig.state.robot.as_ref().map(|robot| robot.homed);
    let slider = rig.state.slider.as_ref().map(|slider| slider.homed);
    robot.or(slider) == Some(HomeState::Homed)
}

/// What holds for every line the protocol hands to the runtime.
fn assert_sendable(out: &Outgoing, limit: usize, safety: &SafetySettings, context: &str) {
    let line = &out.line;
    assert!(!line.is_empty(), "{context}: an empty line");
    assert_eq!(line, line.trim(), "{context}");
    assert!(
        line.chars().count() <= limit,
        "{context}: `{line}` is longer than {limit} characters"
    );
    assert!(!line.chars().any(char::is_control), "{context}: {line:?}");
    assert!(out.timeout_ms > 0, "{context}: `{line}` has no time limit");
    if out.class == CommandClass::Motion {
        assert!(
            out.timeout_ms <= safety.motion_timeout_ms,
            "{context}: `{line}` may take {} ms",
            out.timeout_ms
        );
    }
}

fn settings() -> Vec<(SafetySettings, DeviceOptions)> {
    let free = SafetySettings {
        require_home: false,
        cautious_motion: false,
        command_timeout_ms: 800,
        motion_timeout_ms: 2000,
        ..SafetySettings::default()
    };
    let narrow = DeviceOptions {
        workspace: Some(Workspace {
            radius: 90.0,
            z_min: -410.0,
            z_max: -320.0,
            w: None,
            u: None,
            v: None,
        }),
        end_effector: EndEffectorKind::Gripper,
        ..DeviceOptions::default()
    };
    vec![
        (SafetySettings::default(), DeviceOptions::default()),
        (SafetySettings::default(), narrow.clone()),
        (free.clone(), DeviceOptions::default()),
        (free, narrow),
    ]
}

#[test]
fn no_line_is_longer_than_the_device_accepts() {
    let mut dice = Dice::new(2026);
    for (profile, limit) in LINE_LIMITS {
        // The lines the profile itself sends.
        let protocol = registry().get(profile).unwrap();
        for (safety, options) in settings() {
            let fixed = protocol
                .identify()
                .into_iter()
                .chain(protocol.on_connect(&safety, &options))
                .chain(protocol.stop_lines());
            for out in fixed {
                assert_sendable(&out, limit, &safety, profile);
            }
        }
        assert!(
            protocol.handshake().send.chars().count() <= limit,
            "{profile}"
        );

        // The lines of any action, in any state, under any settings.
        let (mut accepted, mut refused) = (0, 0);
        for (safety, options) in settings() {
            for (name, mut rig) in states(profile) {
                rig.safety = safety.clone();
                rig.options = options.clone();
                for _ in 0..500 {
                    let action = wild_action(&mut dice);
                    let context = format!("{profile}, {name}: {action:?}");
                    match rig.encode(&action) {
                        Ok(lines) => {
                            assert!(!lines.is_empty(), "{context}: nothing to send");
                            for out in &lines {
                                assert_sendable(out, limit, &safety, &context);
                            }
                            // The first line is checked against the state as it is, so
                            // typing it by hand gives the same.
                            assert_eq!(
                                rig.raw(&lines[0].line).as_ref(),
                                Ok(&lines[0]),
                                "{context}"
                            );
                            accepted += 1;
                        }
                        Err(error) => {
                            assert!(
                                matches!(
                                    error.code,
                                    ErrorCode::InvalidArgument
                                        | ErrorCode::Unsupported
                                        | ErrorCode::NotHomed
                                        | ErrorCode::OutOfWorkspace
                                ) || (error.code == ErrorCode::Stopped && name == STOPPED),
                                "{context}: {error:?}"
                            );
                            assert!(!error.message.is_empty(), "{context}");
                            refused += 1;
                        }
                    }
                }
            }
        }
        if profile == "generic" {
            assert_eq!(accepted, 0, "a generic device has no typed action");
        } else {
            assert!(accepted > 100, "{profile}: {accepted} accepted");
        }
        assert!(refused > 100, "{profile}: {refused} refused");
    }
}

#[test]
fn a_long_line_is_refused_not_cut() {
    for (profile, limit) in LINE_LIMITS {
        let rig = Rig::new(profile);
        let fits = format!("M{}", "9".repeat(limit - 1));
        let too_long = format!("M{}", "9".repeat(limit));
        assert_eq!(rig.raw(&fits).unwrap().line, fits, "{profile}");
        assert_eq!(
            rig.raw(&too_long).unwrap_err().code,
            ErrorCode::InvalidArgument,
            "{profile}"
        );
        // White space around the command does not count.
        assert_eq!(
            rig.raw(&format!("   {fits}  ")).unwrap().line,
            fits,
            "{profile}"
        );
    }
    // A number too large to write within a line: the action is refused as a whole.
    let free = SafetySettings {
        require_home: false,
        ..SafetySettings::default()
    };
    for (profile, action) in [
        ("delta-x-2", move_to(&[(Axis::W, 1e300)])),
        ("delta-x-2", jog(Axis::W, -1e300)),
        (
            "x-conveyor",
            DeviceAction::ConveyorMoveTo {
                position: 1e300,
                speed: None,
            },
        ),
        (
            "desktop-conveyor",
            DeviceAction::ConveyorMoveTo {
                position: -1e300,
                speed: Some(10.0),
            },
        ),
    ] {
        let mut rig = Rig::new(profile);
        rig.safety = free.clone();
        assert_eq!(
            rig.refusal(&action),
            ErrorCode::InvalidArgument,
            "{profile}: {action:?}"
        );
    }
}

// ───────────────────────────── the home gate ─────────────────────────────

/// A motion line as someone may type it, in every spelling a firmware may accept.
struct Typed {
    line: String,
    /// An axis letter appears somewhere in the words.
    names_axis: bool,
}

fn typed_motion(dice: &mut Dice) -> Typed {
    const HEADS: &[&str] = &[
        "G0", "G1", "G00", "G01", "g1", "g01", "G001", "G2", "G3", "G02", "G03", "g3", "G5", "G05",
        "G6", "G06", "g6", "G7", "G38",
    ];
    const LETTERS: &[char] = &[
        'X', 'Y', 'Z', 'W', 'U', 'V', 'x', 'y', 'z', 'I', 'J', 'F', 'A', 'S', 'E', 'P', 'Q',
    ];
    let head = dice.pick(HEADS);
    let mut words = Vec::new();
    for _ in 0..dice.below(5) {
        let letter = dice.pick(LETTERS);
        let number = match dice.below(14) {
            0 => String::new(),
            1 => "abc".to_string(),
            2 => "1e2".to_string(),
            3 => "--5".to_string(),
            // Two words without the space between them.
            4 => format!("{}Y5", dice.below(50)),
            5 => format!("{}z-300", dice.below(50)),
            _ => format!("{:.*}", dice.below(4), dice.range(-400.0, 400.0)),
        };
        words.push(format!("{letter}{number}"));
    }
    let names_axis = words.iter().any(|word| {
        word.chars()
            .any(|c| "XYZWUV".contains(c.to_ascii_uppercase()))
    });
    let gap = dice.pick(&[" ", "  ", "\t"]);
    let mut line = String::new();
    if dice.below(6) == 0 {
        line.push_str(&format!("N{} ", dice.below(1000)));
    }
    if dice.below(6) == 0 {
        line.insert(0, ' ');
    }
    line.push_str(head);
    // Now and then the first word follows the code without a space: `G01X5`.
    if words.is_empty() || dice.below(5) != 0 {
        line.push_str(gap);
    }
    line.push_str(&words.join(gap));
    if dice.below(5) == 0 {
        line.push_str(" ; then X5 Y5 Z-300");
    }
    Typed { line, names_axis }
}

#[test]
fn nothing_moves_before_homing() {
    let mut dice = Dice::new(0x0F0F);
    for profile in ["delta-x-3", "delta-x-2", "slider-x"] {
        for (name, rig) in states(profile) {
            // A stopped robot is sent even less: `a_stopped_robot_is_only_asked`.
            if is_homed(&rig) || is_stopped(&rig) {
                continue;
            }
            assert!(rig.safety.require_home);

            // Typed actions: whatever is let through holds no motion.
            let mut let_through = 0;
            for _ in 0..3000 {
                let action = wild_action(&mut dice);
                let context = format!("{profile}, {name}: {action:?}");
                let homing = matches!(action, DeviceAction::Home | DeviceAction::SliderHome);
                let moving = matches!(
                    action,
                    DeviceAction::Jog { .. }
                        | DeviceAction::MoveTo { .. }
                        | DeviceAction::SliderMoveTo { .. }
                );
                match rig.encode(&action) {
                    Ok(_) if moving => panic!("{context} was let through"),
                    Ok(lines) if !homing => {
                        for out in lines {
                            assert_ne!(out.class, CommandClass::Motion, "{context}: {}", out.line);
                        }
                        let_through += 1;
                    }
                    _ => {}
                }
            }
            assert!(let_through > 20, "{profile}, {name}: {let_through}");
            // Homing itself is always allowed.
            let home = if profile == "slider-x" {
                DeviceAction::SliderHome
            } else {
                DeviceAction::Home
            };
            let lines = rig.encode(&home).unwrap();
            assert!(
                lines.iter().any(|out| out.class == CommandClass::Motion),
                "{profile}"
            );

            // Lines typed by hand.
            if profile == "slider-x" {
                for _ in 0..500 {
                    let head = dice.pick(&["M322", "m322", "M0322", "N4 M322"]);
                    let gap = dice.pick(&[" ", "  ", "\t"]);
                    let line = match dice.below(6) {
                        0 => head.to_string(),
                        1 => format!("{head}{gap}X{}", dice.below(300)),
                        // The code glued to a word: `M322X150`.
                        2 => format!("{head}P{}", dice.below(300)),
                        _ => format!("{head}{gap}{:.*}", dice.below(3), dice.range(-20.0, 320.0)),
                    };
                    assert!(
                        rig.raw(&line).is_err(),
                        "{profile}, {name}: `{line}` was let through"
                    );
                }
                continue;
            }
            let (mut refused, mut passed) = (0, 0);
            for _ in 0..6000 {
                let typed = typed_motion(&mut dice);
                let context = format!("{profile}, {name}: `{}`", typed.line);
                match rig.raw(&typed.line) {
                    Ok(out) => {
                        assert!(
                            !typed.names_axis,
                            "{context} was let through as `{}`",
                            out.line
                        );
                        assert_ne!(out.class, CommandClass::Motion, "{context}");
                        passed += 1;
                    }
                    Err(error) => {
                        assert!(
                            matches!(error.code, ErrorCode::NotHomed | ErrorCode::InvalidArgument),
                            "{context}: {error:?}"
                        );
                        refused += 1;
                    }
                }
            }
            assert!(
                refused > 3000 && passed > 100,
                "{profile}: {refused} refused, {passed} passed"
            );
        }
    }
}

#[test]
fn odd_spellings_do_not_slip_past_the_checks() {
    use CommandClass::{Change, Motion};
    use ErrorCode::{InvalidArgument, NotHomed, OutOfWorkspace};
    // (profile, homed, typed line, what is sent and as what — or the refusal)
    type Expected = Result<(&'static str, CommandClass), ErrorCode>;
    let cases: &[(&str, bool, &str, Expected)] = &[
        // The sequence number of a program line is not part of the command.
        (
            "delta-x-3",
            false,
            "N10 G01 X100 Y-100 Z-300",
            Err(NotHomed),
        ),
        (
            "delta-x-3",
            true,
            "N10 G01 X100 Y-100 Z-400",
            Ok(("G01 X100 Y-100 Z-400", Motion)),
        ),
        ("delta-x-3", true, "N10 G01 X500", Err(OutOfWorkspace)),
        ("delta-x-3", false, "N5 M03", Ok(("M03", Change))),
        ("delta-x-3", false, "N0 G28", Ok(("G28", Motion))),
        (
            "delta-x-3",
            false,
            "N10 Position",
            Ok(("N10 Position", Change)),
        ),
        // A code the app cannot read is not passed on for the firmware to guess at.
        ("delta-x-3", false, "G1.0 X5", Err(InvalidArgument)),
        ("delta-x-3", true, "G1.0 X5", Err(InvalidArgument)),
        ("delta-x-3", false, "G01,X5", Err(InvalidArgument)),
        ("delta-x-2", false, "M3=1", Err(InvalidArgument)),
        // Nor a word of a move.
        ("delta-x-3", true, "G01 F100Y500", Err(InvalidArgument)),
        ("delta-x-3", false, "G01 F100Y5", Err(InvalidArgument)),
        ("delta-x-3", true, "G01 X5 Fast", Err(InvalidArgument)),
        ("delta-x-3", true, "G01 5 5 -400", Err(InvalidArgument)),
        ("delta-x-2", true, "G01 X1e2", Err(InvalidArgument)),
        ("delta-x-2", true, "G01 X10Y20", Err(InvalidArgument)),
        // The code glued to its first word is read like the spaced form.
        ("delta-x-3", false, "G01X5", Err(NotHomed)),
        ("delta-x-3", true, "G01X500", Err(OutOfWorkspace)),
        ("delta-x-3", true, "g1 x5", Ok(("g1 x5", Motion))),
        // One command per line.
        ("delta-x-3", true, "G90 G01 X500", Err(InvalidArgument)),
        ("delta-x-3", true, "G01 X5 M03", Err(InvalidArgument)),
        ("slider-x", false, "M321 60 M322 150", Err(InvalidArgument)),
        ("x-conveyor", false, "M310 1 M312 5", Err(InvalidArgument)),
        // What a comment says is not sent, so it cannot move anything.
        ("delta-x-3", false, "G90 ; G01 X500", Ok(("G90", Change))),
        ("delta-x-3", false, "M03;G01 X500", Ok(("M03", Change))),
        // A G code this model does not list: sent, but not with an axis before homing.
        ("delta-x-3", false, "G7 X5", Err(NotHomed)),
        ("delta-x-3", false, "G7 I10Y5", Err(NotHomed)),
        ("delta-x-3", false, "G05 I0 J3 P0 Q-3 X1 Y1", Err(NotHomed)),
        ("delta-x-3", false, "G7 P1", Ok(("G7 P1", Change))),
        ("delta-x-3", true, "G7 X5", Ok(("G7 X5", Change))),
        // Settings are never held back, known or not.
        ("delta-x-3", false, "M999 X5", Ok(("M999 X5", Change))),
        (
            "delta-x-3",
            false,
            "M206 X0 Y0 Z10",
            Ok(("M206 X0 Y0 Z10", Change)),
        ),
        // The other families.
        ("slider-x", false, "N1 M322 150", Err(NotHomed)),
        ("slider-x", false, "M322.5 150", Err(InvalidArgument)),
        ("slider-x", true, "N1 M322 150", Ok(("M322 150", Motion))),
        ("x-conveyor", false, "N3 M311 50", Ok(("M311 50", Change))),
        // A device with no known language gets the line exactly as typed.
        (
            "generic",
            false,
            " N10 G1 X5*33 ; keep ",
            Ok(("N10 G1 X5*33 ; keep", Change)),
        ),
        ("generic", false, "G38.2 Z-10", Ok(("G38.2 Z-10", Change))),
        ("generic", false, "G1 X5 M3", Ok(("G1 X5 M3", Change))),
        (
            "generic",
            false,
            "; not a comment here",
            Ok(("; not a comment here", Change)),
        ),
    ];
    for (profile, homed, line, expected) in cases {
        let rig = match (*homed, *profile) {
            (false, _) => Rig::new(profile),
            (true, "slider-x") => {
                let mut rig = Rig::new(profile);
                rig.act(&DeviceAction::SliderHome, &[&["Ok"]]);
                rig
            }
            (true, _) => Rig::homed_robot(profile, "0,0,-350"),
        };
        let found = rig
            .raw(line)
            .map(|out| (out.line, out.class))
            .map_err(|error| error.code);
        let expected = expected.map(|(text, class)| (text.to_string(), class));
        assert_eq!(found, expected, "{profile} (homed: {homed}): `{line}`");
    }
}

// ───────────────────────────── motion words ─────────────────────────────

// ───────────────────────────── the stop latch ─────────────────────────────

/// The first word of a line is a G or M code, in any spelling the app reads as one.
fn starts_with_code(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let mut head = words.next().unwrap_or("");
    if head.len() > 1
        && head.starts_with(['N', 'n'])
        && head[1..].bytes().all(|b| b.is_ascii_digit())
    {
        head = words.next().unwrap_or("");
    }
    let mut chars = head.chars();
    matches!(chars.next(), Some('G' | 'g' | 'M' | 'm'))
        && chars.next().is_some_and(|c| c.is_ascii_digit())
}

/// While the software stop is latched, whatever is asked of the app, nothing reaches the
/// robot but text questions and `Emergency:` commands: no G or M code that would wait in
/// its queue and run after the next resume.
#[test]
fn a_stopped_robot_is_only_asked() {
    let mut dice = Dice::new(0x57A7);
    for profile in ["delta-x-3", "delta-x-2"] {
        let examples: Vec<String> = registry()
            .get(profile)
            .unwrap()
            .reference()
            .into_iter()
            .filter_map(|item| item.example)
            .collect();
        // The ways a session gets to know that the robot is stopped.
        let sent = {
            let mut rig = Rig::homed_robot(profile, home_reply(profile));
            let stop = rig.protocol.stop_lines();
            rig.protocol.on_sent(&mut rig.state, &stop[0].line);
            rig
        };
        let heard = {
            let mut rig = Rig::homed_robot(profile, home_reply(profile));
            rig.hear("Delta:Stop");
            rig
        };
        let asked = {
            let mut rig = Rig::new(profile);
            assert_eq!(rig.send("DeltaState", &["Stop"]).1, End::Ok);
            rig
        };
        let lost = {
            let mut rig = Rig::homed_robot(profile, home_reply(profile));
            rig.hear("Delta:Pause");
            rig.protocol.on_uncertain(&mut rig.state);
            rig
        };
        let rigs = [
            ("stop sent", sent),
            ("stop heard", heard),
            ("stop learned on connect", asked),
            ("stopped, then a lost reply", lost),
        ];
        for (name, mut rig) in rigs {
            assert!(is_stopped(&rig), "{profile}, {name}");
            for (safety, options) in settings() {
                rig.safety = safety;
                rig.options = options;

                // Typed actions: only Home (it resumes first) and the position query.
                for _ in 0..1500 {
                    let action = wild_action(&mut dice);
                    let context = format!("{profile}, {name}: {action:?}");
                    match rig.encode(&action) {
                        Ok(lines) => match action {
                            DeviceAction::Home => {
                                assert_eq!(lines[0].line, "Emergency:Resume", "{context}");
                            }
                            DeviceAction::QueryPosition => {
                                for out in &lines {
                                    assert_eq!(out.class, CommandClass::Query, "{context}");
                                    assert!(!starts_with_code(&out.line), "{context}");
                                }
                            }
                            _ => panic!("{context} was let through"),
                        },
                        Err(error) => assert!(
                            matches!(
                                error.code,
                                ErrorCode::Stopped
                                    | ErrorCode::InvalidArgument
                                    | ErrorCode::Unsupported
                            ),
                            "{context}: {error:?}"
                        ),
                    }
                }

                // Lines typed by hand or sent by a program.
                let (mut passed, mut refused) = (0, 0);
                for round in 0..4000 {
                    let line = match round % 4 {
                        0 => typed_motion(&mut dice).line,
                        1 => noise(&mut dice),
                        2 => dice
                            .pick(&examples.iter().map(String::as_str).collect::<Vec<_>>())
                            .to_string(),
                        _ => format!(
                            "{}{}",
                            dice.pick(&["G", "M", "g", "m", "N5 G", "N5 M"]),
                            dice.below(1000)
                        ),
                    };
                    let context = format!("{profile}, {name}: {line:?}");
                    match rig.raw(&line) {
                        Ok(out) => {
                            assert!(
                                !starts_with_code(&out.line),
                                "{context} went out as `{}`",
                                out.line
                            );
                            assert!(
                                out.class == CommandClass::Query
                                    || out.line.starts_with("Emergency:"),
                                "{context} went out as `{}`",
                                out.line
                            );
                            passed += 1;
                        }
                        Err(error) => {
                            assert!(
                                matches!(
                                    error.code,
                                    ErrorCode::Stopped | ErrorCode::InvalidArgument
                                ),
                                "{context}: {error:?}"
                            );
                            refused += 1;
                        }
                    }
                }
                assert!(
                    passed > 100 && refused > 2500,
                    "{profile}, {name}: {passed} passed, {refused} refused"
                );
                // Asking does not take the latch off.
                assert!(is_stopped(&rig), "{profile}, {name}");
            }
        }
    }
}

fn word_value(line: &str, letter: char) -> Option<&str> {
    line.split(' ')
        .skip(1)
        .find_map(|word| word.strip_prefix(letter))
}

fn sane_motion(dice: &mut Dice) -> MotionParams {
    let feed = (dice.below(4) != 0).then(|| dice.range(0.5, 2400.0));
    let edge = |dice: &mut Dice| (dice.below(3) != 0).then(|| dice.range(0.0, 2600.0));
    MotionParams {
        feed,
        accel: (dice.below(3) != 0).then(|| dice.range(1.0, 50_000.0)),
        jerk: (dice.below(3) != 0).then(|| dice.range(1.0, 1_000_000.0)),
        start_speed: edge(dice),
        end_speed: edge(dice),
    }
}

#[test]
fn delta_x3_edge_speeds_stay_below_the_feed() {
    let mut dice = Dice::new(303);
    let rig = Rig::homed_robot("delta-x-3", "0,0,-304.09");
    let known_feed = rig.robot().motion.feed.expect("the feed set by Home");
    let (mut limited, mut seen) = (0, 0);
    for _ in 0..4000 {
        let motion = sane_motion(&mut dice);
        let action = match dice.below(3) {
            0 => DeviceAction::SetMotion { motion },
            1 => move_with(&[(Axis::Z, dice.range(-450.0, -320.0))], motion),
            _ => move_with(
                &[
                    (Axis::X, dice.range(-50.0, 50.0)),
                    (Axis::Y, dice.range(-50.0, 50.0)),
                    (Axis::Z, dice.range(-450.0, -320.0)),
                    (Axis::W, dice.range(0.0, 360.0)),
                    (Axis::U, dice.range(0.0, 360.0)),
                ],
                motion,
            ),
        };
        let Ok(lines) = rig.encode(&action) else {
            continue;
        };
        for out in &lines {
            let line = &out.line;
            // The five words are whole numbers, in the order of the reference.
            let mut order = Vec::new();
            for word in line.split(' ').skip(1) {
                let letter = word.chars().next().unwrap();
                if "FAJSE".contains(letter) {
                    assert!(word[1..].bytes().all(|b| b.is_ascii_digit()), "{line}");
                    order.push("FAJSE".find(letter).unwrap());
                }
            }
            assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{line}");
            if order.is_empty() {
                continue;
            }
            assert!(
                line.starts_with("G01 ") || line.starts_with("M210 "),
                "{line}"
            );
            let number = |letter| word_value(line, letter).map(|text| text.parse::<f64>().unwrap());
            let feed = number('F').unwrap_or(known_feed);
            for (letter, asked) in [('S', motion.start_speed), ('E', motion.end_speed)] {
                let Some(sent) = number(letter) else {
                    continue;
                };
                seen += 1;
                assert!(
                    sent <= (feed - 2.0).max(0.0),
                    "{line}: {letter} above F - 2"
                );
                if asked.is_some_and(|asked| asked.round() > sent) {
                    limited += 1;
                }
            }
        }
        // Motion words and coordinates that do not fit one line are sent as two. A line
        // after the move puts the working values back.
        let end = lines
            .iter()
            .position(|out| out.line.starts_with("G01 "))
            .map_or(lines.len(), |i| i + 1);
        let lines = &lines[..end];
        if lines.len() == 2 {
            assert!(lines[0].line.starts_with("M210 "), "{lines:?}");
            assert!(word_value(&lines[1].line, 'F').is_none(), "{lines:?}");
            let joined = lines[0].line.len() + lines[1].line.len() - "M210".len();
            assert!(joined > 79, "{lines:?} would have fitted one line");
        }
    }
    assert!(
        seen > 1000 && limited > 300,
        "{seen} edge speeds, {limited} limited"
    );
}

#[test]
fn delta_x2_moves_carry_only_the_feed() {
    let mut dice = Dice::new(202);
    // After the first move: the cautious acceleration and edge speed (which this robot's
    // Home does not send) are known, so only what the action asks for is added.
    let mut rig = Rig::homed_robot("delta-x-2", "0,0,-237.99");
    assert_eq!(rig.send("M204 A1000", &["Ok"]).1, End::Ok);
    assert_eq!(rig.send("M205 S20", &["Ok"]).1, End::Ok);
    let mut accepted = 0;
    for _ in 0..4000 {
        // What this firmware has: a feed, an acceleration and one begin/end speed.
        let edge = dice.range(1.0, 800.0);
        let motion = MotionParams {
            feed: (dice.below(4) != 0).then(|| dice.range(1.0, 800.0)),
            accel: (dice.below(3) != 0).then(|| dice.range(1.0, 20_000.0)),
            jerk: None,
            start_speed: (dice.below(3) != 0).then_some(edge),
            end_speed: (dice.below(3) != 0).then_some(edge),
        };
        let relative = dice.below(4) == 0;
        let action = DeviceAction::MoveTo {
            target: PositionTarget {
                x: dice.coin().then(|| dice.range(-40.0, 40.0)),
                y: dice.coin().then(|| dice.range(-40.0, 40.0)),
                z: Some(if relative {
                    dice.range(-60.0, -1.0)
                } else {
                    dice.range(-420.0, -260.0)
                }),
                w: dice.coin().then(|| dice.range(-180.0, 180.0)),
                ..PositionTarget::default()
            },
            relative,
            motion: Some(motion),
        };
        let Ok(lines) = rig.encode(&action) else {
            continue;
        };
        accepted += 1;
        let texts: Vec<&str> = lines.iter().map(|out| out.line.as_str()).collect();
        let moves: Vec<&&str> = texts
            .iter()
            .filter(|line| line.starts_with("G01 "))
            .collect();
        assert_eq!(moves.len(), 1, "{texts:?}");
        let line = moves[0];
        for word in line.split(' ').skip(1) {
            let letter = word.chars().next().unwrap();
            assert!(
                "XYZWF".contains(letter),
                "{line}: a {letter} word on a move"
            );
        }
        // The feed is on the line whenever it is known: asked for now, or set by Home.
        let feed = word_value(line, 'F').unwrap_or_else(|| panic!("{line}: no feed"));
        if let Some(asked) = motion.feed {
            assert!(
                (feed.parse::<f64>().unwrap() - asked).abs() <= 0.0005 + 1e-9,
                "{line}"
            );
        }
        // Everything else has its own command, sent before the move.
        for text in &texts {
            let head = text.split(' ').next().unwrap();
            assert!(
                matches!(head, "G01" | "G90" | "G91" | "M204" | "M205"),
                "{texts:?}"
            );
        }
        assert_eq!(
            texts.iter().any(|line| line.starts_with("M204 A")),
            motion.accel.is_some(),
            "{texts:?}"
        );
        assert_eq!(
            texts.iter().any(|line| line.starts_with("M205 S")),
            motion.start_speed.or(motion.end_speed).is_some(),
            "{texts:?}"
        );
    }
    assert!(accepted > 1000, "{accepted} accepted");
}

// ───────────────────────────── noise ─────────────────────────────

fn noise(dice: &mut Dice) -> String {
    const PIECES: &[&str] = &[
        "G",
        "M",
        "g",
        "N",
        "0",
        "1",
        "28",
        "01",
        "322",
        "X",
        "Y",
        "Z",
        "-",
        ".",
        " ",
        "  ",
        "\t",
        ";",
        ":",
        "Ok",
        "ok",
        "Error:",
        "Unknown:",
        "P0:",
        "I",
        "V",
        "T:",
        "é",
        "→",
        "\n",
        "\r",
        "\u{0}",
        "Position",
        "Emergency:",
        "Stop",
        "Delta:",
        "5",
        "9",
        "e",
        "+",
        ",",
        "#",
        "=",
        "(",
        ")",
        "YesDelta",
        "M:1 S:2 R:0",
        "0,0,-350",
        "I1 V1",
    ];
    let mut text: String = (0..dice.below(12)).map(|_| dice.pick(PIECES)).collect();
    if dice.below(40) == 0 {
        text.push_str(&"X9".repeat(700));
    }
    text
}

#[test]
fn a_typed_line_is_sent_whole_or_not_at_all() {
    let mut dice = Dice::new(99);
    for (profile, limit) in LINE_LIMITS {
        for (name, rig) in states(profile) {
            let (mut sent, mut refused) = (0, 0);
            for _ in 0..1500 {
                let text = noise(&mut dice);
                let context = format!("{profile}, {name}: {text:?}");
                match rig.raw(&text) {
                    Ok(out) => {
                        assert_sendable(&out, limit, &rig.safety, &context);
                        // Nothing is made up: what goes out is a piece of what was typed.
                        assert!(text.contains(&out.line), "{context} became {:?}", out.line);
                        if profile == "generic" {
                            assert_eq!(out.line, text.trim(), "{context}");
                            assert_eq!(out.completion, Completion::Reply, "{context}");
                        }
                        sent += 1;
                    }
                    Err(error) => {
                        assert!(
                            matches!(
                                error.code,
                                ErrorCode::InvalidArgument
                                    | ErrorCode::NotHomed
                                    | ErrorCode::OutOfWorkspace
                            ) || (error.code == ErrorCode::Stopped && name == STOPPED),
                            "{context}: {error:?}"
                        );
                        refused += 1;
                    }
                }
            }
            // A stopped robot is sent next to nothing.
            let enough = if name == STOPPED { 0 } else { 300 };
            assert!(
                sent > enough && refused > 50,
                "{profile}, {name}: {sent} sent, {refused} refused"
            );
        }
    }
}

#[test]
fn noise_from_the_device_completes_nothing_by_itself() {
    let mut dice = Dice::new(1234);
    for (profile, _) in LINE_LIMITS {
        let commands: Vec<String> = registry()
            .get(profile)
            .unwrap()
            .reference()
            .into_iter()
            .filter_map(|item| item.example)
            .chain(["WHATEVER 1".to_string(), "M999".to_string()])
            .collect();
        for (name, mut rig) in states(profile) {
            let kind = rig.protocol.info().kind;
            for _ in 0..1500 {
                let text = noise(&mut dice);
                // Nothing is waiting: whatever arrives is the device talking by itself.
                assert_eq!(
                    rig.hear(&text),
                    LineClass::Unsolicited,
                    "{profile}, {name}: {text:?}"
                );
                // Something is waiting: any class may come out, but nothing breaks, and
                // an error always carries the device's own words.
                let command = dice.pick(&commands.iter().map(String::as_str).collect::<Vec<_>>());
                match rig.protocol.on_line(&mut rig.state, Some(command), &text) {
                    LineClass::Error { message } => {
                        assert_eq!(message, text.trim(), "{profile}: {command} heard {text:?}");
                    }
                    LineClass::Ack | LineClass::Data { .. } | LineClass::Unsolicited => {}
                }
                // The runtime may report anything as sent or finished.
                rig.protocol.on_sent(&mut rig.state, &text);
                rig.protocol.on_complete(&mut rig.state, &text, dice.coin());
            }
            // The state still has exactly the part of its kind.
            let state = &rig.state;
            assert_eq!(
                state.robot.is_some(),
                kind == DeviceKind::Robot,
                "{profile}"
            );
            assert_eq!(
                state.conveyor.is_some(),
                kind == DeviceKind::Conveyor,
                "{profile}"
            );
            assert_eq!(
                state.slider.is_some(),
                kind == DeviceKind::Slider,
                "{profile}"
            );
            // Conveyor boards with an encoder input track it too.
            assert_eq!(
                state.encoder.is_some(),
                kind == DeviceKind::Encoder
                    || ["x-conveyor", "desktop-conveyor"].contains(&profile),
                "{profile}"
            );
        }
    }
}
