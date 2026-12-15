//! The core's arm arithmetic, written out for the interface to check itself against: how a
//! turn W U V becomes a matrix and back, where a tool's tip is for a flange, and where a step
//! in the tool's frame ends. `src/api/armPose.test.ts` reads `fixtures/arm/poses.json`; this
//! test fails when the file no longer says what the core does, and
//! `UPDATE_FIXTURES=1 cargo test -p deltax-protocol --test arm_pose_fixture` writes it again.

mod common;

use common::Rig;
use deltax_contract::{Axis, DeviceAction, WorkFrame};
use deltax_protocol::arm::{rotation, turn_of};
use serde_json::{json, Value};

/// A small fixed sequence, so the file is the same at every run.
struct Seq(u64);

impl Seq {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
    fn between(&mut self, lo: f64, hi: f64) -> f64 {
        let v = lo + (hi - lo) * self.next();
        (v * 1000.0).round() / 1000.0
    }
}

fn position_line(p: [f64; 6]) -> String {
    p.iter()
        .map(|v| format!("{v:.3}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn pose_json(rig: &Rig) -> Value {
    let p = rig.robot().position.expect("a position");
    json!([p.x, p.y, p.z, p.w, p.u, p.v])
}

fn written() -> Value {
    let mut seq = Seq(34);
    let mut turns = vec![
        [0.0, 0.0, 0.0],
        [180.0, 0.0, 0.0],
        [180.0, 0.0, 90.0],
        [-90.0, 45.0, 170.0],
        [30.0, 89.0, -20.0],
    ];
    for _ in 0..20 {
        turns.push([
            seq.between(-180.0, 180.0),
            seq.between(-85.0, 85.0),
            seq.between(-180.0, 180.0),
        ]);
    }
    let turns: Vec<Value> = turns
        .iter()
        .map(|t| {
            let r = rotation(*t);
            json!({ "turn": t, "matrix": r, "back": turn_of(&r) })
        })
        .collect();

    // Poses the arm reaches, around its working pose (tool down at X0 Y740 Z760).
    let mut poses = Vec::new();
    for _ in 0..8 {
        let flange = [
            seq.between(-120.0, 120.0),
            seq.between(640.0, 820.0),
            seq.between(620.0, 820.0),
            seq.between(160.0, 200.0),
            seq.between(-20.0, 20.0),
            seq.between(-60.0, 60.0),
        ];
        let tool = [
            seq.between(-40.0, 40.0),
            seq.between(-40.0, 40.0),
            seq.between(50.0, 200.0),
        ];
        let mut rig = Rig::homed_robot("elbot", &position_line(flange));
        rig.options.tool_length = Some(tool[2]);
        rig.options.tool_offset = Some([tool[0], tool[1]]);
        rig.run("G04 P1");
        let tip = pose_json(&rig);
        let mut steps = Vec::new();
        for (axis, name, step) in [
            (Axis::X, "x", 7.5),
            (Axis::Y, "y", -4.0),
            (Axis::Z, "z", 10.0),
            (Axis::W, "w", 5.0),
            (Axis::U, "u", -6.0),
            (Axis::V, "v", 12.0),
        ] {
            let mut moved = Rig::homed_robot("elbot", &position_line(flange));
            moved.options = rig.options.clone();
            moved.run("G04 P1");
            moved.run_action(&DeviceAction::ToolJog {
                axis,
                distance: step,
                feed: None,
            });
            let to = pose_json(&moved);
            assert_ne!(to, tip, "the step {name} {step} from {tip} was refused");
            steps.push(json!({ "axis": name, "step": step, "to": to }));
        }
        // A turn in the robot's frame: about the robot's axes, through the tip.
        let mut turns = Vec::new();
        for (axis, name, step) in [
            (Axis::W, "w", 5.0),
            (Axis::U, "u", -6.0),
            (Axis::V, "v", 12.0),
        ] {
            let mut moved = Rig::homed_robot("elbot", &position_line(flange));
            moved.options = rig.options.clone();
            moved.run("G04 P1");
            moved.run_action(&DeviceAction::Jog {
                axis,
                distance: step,
                feed: None,
            });
            let to = pose_json(&moved);
            assert_ne!(to, tip, "the turn {name} {step} from {tip} was refused");
            turns.push(json!({ "axis": name, "step": step, "to": to }));
        }
        poses.push(
            json!({ "flange": flange, "tool": tool, "tip": tip, "steps": steps, "turns": turns }),
        );
    }
    // Work frames near the working pose, a little tilted, and moves written in them.
    let mut frames = Vec::new();
    for index in 0..6 {
        let origin = [
            seq.between(-80.0, 80.0),
            seq.between(660.0, 760.0),
            seq.between(620.0, 700.0),
        ];
        let turn = [
            seq.between(-15.0, 15.0),
            seq.between(-15.0, 15.0),
            seq.between(-180.0, 180.0),
        ];
        let r = rotation(turn);
        let at = |p: [f64; 3]| {
            [0, 1, 2].map(|i| {
                let v = origin[i] + r[i][0] * p[0] + r[i][1] * p[1] + r[i][2] * p[2];
                (v * 1000.0).round() / 1000.0
            })
        };
        let frame = WorkFrame {
            name: format!("F{index}"),
            origin,
            x_point: at([seq.between(60.0, 200.0), 0.0, 0.0]),
            plane_point: at([seq.between(-50.0, 50.0), seq.between(40.0, 150.0), 0.0]),
        };
        let mut moves = Vec::new();
        for _ in 0..4 {
            let pose = [
                seq.between(-40.0, 40.0),
                seq.between(-40.0, 40.0),
                seq.between(20.0, 80.0),
                seq.between(165.0, 195.0),
                seq.between(-10.0, 10.0),
                seq.between(-40.0, 40.0),
            ];
            let mut rig = Rig::homed_robot("elbot", "0,740,760,180,0,0");
            rig.options.frames = vec![frame.clone()];
            rig.options.frame_name = Some(frame.name.clone());
            let line = format!(
                "G01 X{} Y{} Z{} W{} U{} V{}",
                pose[0], pose[1], pose[2], pose[3], pose[4], pose[5]
            );
            rig.run(&line);
            moves.push(json!({ "inFrame": pose, "robot": pose_json(&rig) }));
        }
        frames.push(json!({
            "origin": frame.origin,
            "xPoint": frame.x_point,
            "planePoint": frame.plane_point,
            "axes": frame.axes().expect("a frame"),
            "moves": moves,
        }));
    }
    json!({
        "about": "Written by crates/deltax-protocol/tests/arm_pose_fixture.rs; checked by src/api/armPose.test.ts.",
        "turns": turns,
        "poses": poses,
        "frames": frames,
    })
}

// Platform math libraries can differ in the last bits of sin_cos, atan2 and hypot.
// Only the unrounded matrices and recovered angles need a tolerance. Protocol
// coordinates, steps, inputs, names and the shape of the fixture must match exactly.
fn check_value(expected: &Value, actual: &Value, path: &str, unrounded: bool) {
    match (expected, actual) {
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: field count");
            for (key, value) in a {
                let child = format!("{path}.{key}");
                let other = b.get(key).unwrap_or_else(|| panic!("missing {child}"));
                check_value(
                    value,
                    other,
                    &child,
                    matches!(key.as_str(), "matrix" | "axes" | "back"),
                );
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: array length");
            for (i, (left, right)) in a.iter().zip(b).enumerate() {
                check_value(left, right, &format!("{path}[{i}]"), unrounded);
            }
        }
        (Value::Number(a), Value::Number(b)) if unrounded => {
            assert!(
                (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() <= 1e-10,
                "{path}: expected {a}, got {b}"
            );
        }
        _ => assert_eq!(expected, actual, "{path}"),
    }
}

#[test]
fn the_fixture_says_what_the_core_does() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/arm/poses.json");
    let text = serde_json::to_string_pretty(&written()).unwrap() + "\n";
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let kept = std::fs::read_to_string(&path).unwrap();
    check_value(
        &serde_json::from_str(&kept).unwrap(),
        &serde_json::from_str(&text).unwrap(),
        "fixtures/arm/poses.json",
        false,
    );
}
