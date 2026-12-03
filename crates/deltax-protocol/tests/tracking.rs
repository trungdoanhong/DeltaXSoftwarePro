//! Conveyor tracking in the robot protocol: `SYNC (vx, vy, vz)` … `SYNC OFF`.

mod common;

use common::{jog, Rig};
use deltax_contract::{Axis, ErrorCode};

const HOME: &str = "0.00,0.00,-300.00";

/// The numbers after the letters of a `G01` line.
fn words(line: &str) -> (Option<[f64; 3]>, Option<f64>) {
    let mut xyz = [None; 3];
    let mut feed = None;
    for word in line.split_whitespace().skip(1) {
        let (letter, value) = word.split_at(1);
        let value: f64 = value.parse().expect("number");
        match letter {
            "X" => xyz[0] = Some(value),
            "Y" => xyz[1] = Some(value),
            "Z" => xyz[2] = Some(value),
            "F" => feed = Some(value),
            _ => {}
        }
    }
    let point = match xyz {
        [Some(x), Some(y), Some(z)] => Some([x, y, z]),
        _ => None,
    };
    (point, feed)
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Follow planned Delta X 2 moves (constant speed: `M205 S800` is at or above every `F`)
/// from `start` at time `t`. Returns where and when the last one ends.
fn walk_x2(lines: &[String], start: [f64; 3], t: f64) -> ([f64; 3], f64) {
    let (mut at, mut t) = (start, t);
    for line in lines {
        let (Some(to), Some(feed)) = words(line) else {
            panic!("`{line}` is not a full move");
        };
        t += distance(at, to) / feed;
        at = to;
    }
    (at, t)
}

fn tracking_x2() -> Rig {
    let mut rig = Rig::homed_robot("delta-x-2", HOME);
    assert_eq!(rig.run("SYNC (0, 100, 0)"), ["M205 S800"]);
    let tracking = rig.robot().tracking.clone().expect("following");
    assert_eq!(tracking.velocity, [0.0, 100.0, 0.0]);
    rig
}

#[test]
fn a_move_reaches_the_point_on_the_object() {
    let mut rig = tracking_x2();
    let lines = rig.run("G01 X10 Y0 Z-300 F50");
    // The first move after SYNC speeds up in steps first.
    assert!(lines.len() > 2, "{lines:?}");
    let (end, t) = walk_x2(&lines, [0.0, 0.0, -300.0], 0.0);
    // Where the object point is when the robot gets there.
    let object = [10.0, 100.0 * t, -300.0];
    assert!(distance(end, object) < 0.002, "{end:?} vs {object:?}");
    assert_eq!(rig.robot().position.map(|p| p.x), Some(10.0));

    // The next move follows on at once: it starts where and when the first one ends.
    let more = rig.run("G01 X20 Y5");
    assert_eq!(more.len(), 1, "{more:?}");
    let (end, t) = walk_x2(&more, end, t);
    let object = [20.0, 5.0 + 100.0 * t, -300.0];
    assert!(distance(end, object) < 0.002, "{end:?} vs {object:?}");
    // F is the speed along the object: 5 mm/s sideways and 50 along the line.
    let (_, feed) = words(&more[0]);
    let along = (10.0f64.powi(2) + 5.0f64.powi(2)).sqrt();
    let seconds = along / 50.0;
    let world = (10.0f64.powi(2) + (5.0 + 100.0 * seconds).powi(2)).sqrt() / seconds;
    assert!((feed.unwrap() - world).abs() < 0.01, "{feed:?} vs {world}");
}

#[test]
fn a_dwell_stays_over_the_same_point() {
    let mut rig = tracking_x2();
    rig.run("G01 X10 Y0 F50");
    let before = rig.robot().tracking.clone().unwrap().last_target.unwrap();
    let lines = rig.run("G04 P200");
    let (end, _) = walk_x2(&lines[lines.len() - 1..], before, 0.0);
    assert_eq!(end[0], before[0]);
    assert!((end[1] - before[1] - 20.0).abs() < 0.002, "{end:?}");
}

#[test]
fn arcs_become_short_moves_on_the_object() {
    let mut rig = tracking_x2();
    rig.run("G01 X10 Y0 F50");
    let lines = rig.run("G02 X-10 Y0 I-10 J0");
    // Half a circle of radius 10 in pieces of about 1 mm.
    assert!(lines.len() >= 31, "{}", lines.len());
    assert!(lines.iter().all(|l| l.starts_with("G01 ")), "{lines:?}");
}

#[test]
fn sync_off_puts_the_robot_back() {
    let mut rig = tracking_x2();
    rig.run("G01 X10 Y0 F50");
    rig.now_s = 60.0;
    // The robot stopped long ago: only the speeds come back (the cautious ones, as the app
    // never learnt this robot's own).
    assert_eq!(rig.run("SYNC OFF"), ["G01 F50", "M205 S20"]);
    assert!(rig.robot().tracking.is_none());
    assert!(rig.admit("SYNC OFF").is_err());
}

#[test]
fn sync_off_while_moving_slows_down_first() {
    let mut rig = tracking_x2();
    rig.run("G01 X10 Y0 F50");
    let lines = rig.run("SYNC OFF");
    assert!(lines.len() > 2, "{lines:?}");
    let (_, slowest) = words(&lines[lines.len() - 3]);
    let (_, faster) = words(&lines[0]);
    assert!(slowest.unwrap() < faster.unwrap(), "{lines:?}");
    assert_eq!(lines[lines.len() - 2..], ["G01 F50", "M205 S20"]);
}

#[test]
fn hand_moves_wait_for_sync_off() {
    let mut rig = tracking_x2();
    assert_eq!(rig.refusal(&jog(Axis::X, 5.0)), ErrorCode::InvalidArgument);
    assert!(rig.admit("G91").is_err());
    assert!(rig.admit("G01 X10 Y0 S50 F50").is_err());
    // Home ends the following.
    rig.home(HOME);
    assert!(rig.robot().tracking.is_none());
}

#[test]
fn sync_needs_a_homed_robot_and_a_known_speed() {
    let mut rig = Rig::connected_robot("delta-x-2", HOME);
    assert_eq!(
        rig.admit("SYNC (0, 100, 0)").unwrap_err().code,
        ErrorCode::NotHomed
    );
    let mut rig = tracking_x2();
    let error = rig.admit("G01 X10 Y0").unwrap_err();
    assert!(error.message.contains("F"), "{}", error.message);
    assert!(rig.admit("SYNC (0, 900, 0)").is_err());
    assert!(rig.admit("SYNC (1, 2)").is_ok());
}

#[test]
fn the_speed_limit_holds_for_the_robot_speed() {
    let mut rig = tracking_x2();
    rig.safety.limit_speed = true;
    rig.safety.speed_limit = 50.0;
    // 50 mm/s along the object is more than 50 mm/s for the robot on a moving belt.
    let error = rig.admit("G01 X10 Y0 F50").unwrap_err();
    assert!(error.message.contains("speed limit"), "{}", error.message);
}

#[test]
fn a_point_out_of_reach_is_refused() {
    let mut rig = tracking_x2();
    rig.run("G01 X10 Y0 F50");
    // Ten seconds later the object is a metre down the belt.
    rig.now_s = 10.0;
    assert!(rig.admit("G01 X20 Y0").is_err());
}

#[test]
fn delta_x3_carries_the_edge_speeds_on_each_move() {
    let mut rig = Rig::homed_robot("delta-x-3", "0,0,-350");
    rig.run("SYNC (100, 0, 0)");
    let lines = rig.run("G01 X0 Y10 Z-350 F60");
    for line in &lines {
        assert!(line.contains(" S") && line.contains(" E"), "{line}");
    }
    let lines = rig.run("G03 X0 Y-10 I0 J-10");
    assert!(lines.len() > 20, "{lines:?}");
}

#[test]
fn the_older_form_marks_the_moves_that_follow() {
    let mut rig = tracking_x2();
    let lines = rig.run("G01 X10 Y0 Z-300 F50 SYNC");
    assert!(
        lines.len() > 2 && lines.iter().all(|l| !l.contains("SYNC")),
        "{lines:?}"
    );
    // A move without the mark stays where it says.
    assert_eq!(rig.run("G01 X0 Y0 Z-280 F100"), ["G01 X0 Y0 Z-280 F100"]);
    let tracked = rig.run("G04 P100 SYNC");
    assert!(tracked.iter().all(|l| l.starts_with("G01")), "{tracked:?}");
    // Without a belt velocity the mark is refused.
    let mut still = Rig::homed_robot("delta-x-2", HOME);
    assert!(still.admit("G01 X10 SYNC").is_err());
}

#[test]
fn sync_at_a_past_moment_follows_the_object_from_there() {
    // The picture was taken half a second before SYNC: the part is 50 mm further along.
    let mut rig = Rig::homed_robot("delta-x-2", HOME);
    rig.now_s = 3.0;
    rig.run("SYNC (0, 100, 0) AT 2.5");
    assert_eq!(rig.robot().tracking.clone().unwrap().anchor_s, 2.5);
    let lines = rig.run("G01 X10 Y-60 Z-300 F50");
    let (end, t) = walk_x2(&lines, [0.0, 0.0, -300.0], 3.0);
    let object = [10.0, -60.0 + 100.0 * (t - 2.5), -300.0];
    assert!(distance(end, object) < 0.002, "{end:?} vs {object:?}");
    // A moment still to come is refused, and so is a missing one.
    let mut rig = Rig::homed_robot("delta-x-2", HOME);
    rig.now_s = 3.0;
    assert!(rig.admit("SYNC (0, 100, 0) AT 4").is_err());
    assert!(rig.admit("SYNC (0, 100, 0) AT").is_err());
    assert!(rig.robot().tracking.is_none());
}
