//! Delta X 3 dialect (firmware below 2.0.0): the motion parameters `F A J S E` ride on the
//! move line itself, or on `M210` when no move is wanted.
//!
//! Source: `docs/reference/devices/robot-x3.md` §6.1 (`G0/G1`, `M210`).

use super::robot::{Dialect, Robot};
use deltax_contract::{Error, MotionParams, Result, RobotState};

pub(crate) struct DeltaX3;

/// ` F.. A.. J.. S.. E..` for the given parameters (empty when none is given).
///
/// The firmware limits the start and end speed to the feed minus a margin (`F − 2`). The
/// words are written already limited, so the stored values are the ones the planner uses.
fn motion_words(robot: &Robot, motion: &MotionParams, state: &RobotState) -> String {
    let feed = motion.feed.or(state.motion.feed);
    let limit = match (robot.def().edge_speed_margin, feed) {
        (Some(margin), Some(feed)) => Some((feed.round() - margin).max(0.0)),
        _ => None,
    };
    let limited = |speed: f64| limit.map_or(speed, |limit| speed.min(limit));
    let words = [
        ('F', motion.feed),
        ('A', motion.accel),
        ('J', motion.jerk),
        ('S', motion.start_speed.map(limited)),
        ('E', motion.end_speed.map(limited)),
    ];
    words
        .into_iter()
        .filter_map(|(letter, value)| Some(format!(" {letter}{}", robot.number(value?))))
        .collect()
}

impl Dialect for DeltaX3 {
    fn edges_on_move_line(&self) -> bool {
        true
    }

    /// `G2` turns counter-clockwise seen from +Z (`robot-x3.md` §6.1).
    fn g2_counter_clockwise(&self) -> bool {
        true
    }

    fn move_lines(
        &self,
        robot: &Robot,
        coords: &str,
        motion: &MotionParams,
        state: &RobotState,
    ) -> Result<Vec<String>> {
        let words = motion_words(robot, motion, state);
        let line = format!("G01 {coords}{words}");
        if words.is_empty() || line.chars().count() <= robot.max_line_len() {
            return Ok(vec![line]);
        }
        // Too long for one line: set the parameters first, then move.
        Ok(vec![format!("M210{words}"), format!("G01 {coords}")])
    }

    fn set_motion_lines(
        &self,
        robot: &Robot,
        motion: &MotionParams,
        state: &RobotState,
    ) -> Result<Vec<String>> {
        let words = motion_words(robot, motion, state);
        if words.is_empty() {
            return Err(Error::invalid("no motion parameter was given"));
        }
        Ok(vec![format!("M210{words}")])
    }
}
