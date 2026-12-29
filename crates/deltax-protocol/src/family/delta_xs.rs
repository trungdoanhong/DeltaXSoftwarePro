//! Delta X S dialect (V5, sizes D400 / D600 / D800): the motion parameters `F A J S E` ride
//! on the move line itself, or on `M210` when no move is wanted. Unlike the Delta X 3 the
//! jerk has its own setting `M203 J` (not `S`), and the firmware states no margin between the
//! start/end speed and the feed.
//!
//! What else differs from the Delta X 3 is data in the profile: `G02` turns clockwise seen
//! from +Z (`G03` counter-clockwise), outputs take `W1`/`W0`, there is no end-effector
//! command, and the waiting queue is cleared with `Robot:QueueClear`.
//!
//! Source: `docs/reference/devices/robot-xs-v5.md` §6.1 (`G0/G1`, `G2/G3`, `M203`, `M210`).

use super::robot::{Dialect, Robot};
use deltax_contract::{Error, MotionParams, Result, RobotState};

pub(crate) struct DeltaXs;

/// ` F.. A.. J.. S.. E..` for the given parameters (empty when none is given).
fn motion_words(robot: &Robot, motion: &MotionParams) -> String {
    let words = [
        ('F', motion.feed),
        ('A', motion.accel),
        ('J', motion.jerk),
        ('S', motion.start_speed),
        ('E', motion.end_speed),
    ];
    words
        .into_iter()
        .filter_map(|(letter, value)| Some(format!(" {letter}{}", robot.number(value?))))
        .collect()
}

impl Dialect for DeltaXs {
    fn queue_alternative(&self, line: &str) -> Option<(&'static str, &'static str)> {
        // Both spellings shipped as V0.97. Infor alone cannot select the right one.
        (line == "Robot:QueueClear").then_some(("Unknown:Gcode!", "Queue:Clear"))
    }

    fn move_lines(
        &self,
        robot: &Robot,
        coords: &str,
        motion: &MotionParams,
        _state: &RobotState,
    ) -> Result<Vec<String>> {
        let words = motion_words(robot, motion);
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
        _state: &RobotState,
    ) -> Result<Vec<String>> {
        let words = motion_words(robot, motion);
        if words.is_empty() {
            return Err(Error::invalid("no motion parameter was given"));
        }
        Ok(vec![format!("M210{words}")])
    }
}
