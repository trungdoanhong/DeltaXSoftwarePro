//! Delta X 2 dialect: a move line carries only the feed. Acceleration is set with `M204 A`
//! and the single begin/end speed with `M205 S`; there is no jerk setting. The firmware
//! accepts `M203 S` but ignores it (its handler is empty), so the feed is set with
//! `G01 F` alone, as Delta X Software 2 does.
//!
//! Source: `docs/reference/devices/robot-x2.md` §6.1 (`G00/G01`, `M203`, `M204`, `M205`) and
//! the Arduino tutorial sequence in `robot-useful-commands.md` §4.2.

use super::robot::{Dialect, Robot};
use deltax_contract::{Error, MotionParams, Result, RobotState};

pub(crate) struct DeltaX2;

/// The one value this firmware uses for both the begin and the end speed.
fn edge_speed(robot: &Robot, motion: &MotionParams) -> Result<Option<f64>> {
    match (motion.start_speed, motion.end_speed) {
        (Some(start), Some(end)) if (start - end).abs() > 0.0005 => Err(Error::invalid(format!(
            "{} uses one value for the start and the end speed",
            robot.info_ref().name
        ))),
        (Some(start), _) => Ok(Some(start)),
        (None, end) => Ok(end),
    }
}

/// `M204 A..` and `M205 S..` for the parameters that are given.
fn setting_lines(robot: &Robot, motion: &MotionParams) -> Result<Vec<String>> {
    if motion.jerk.is_some() {
        return Err(Error::unsupported(format!(
            "{} has no jerk setting",
            robot.info_ref().name
        )));
    }
    let mut lines = Vec::new();
    if let Some(accel) = motion.accel {
        lines.push(format!("M204 A{}", robot.number(accel)));
    }
    if let Some(speed) = edge_speed(robot, motion)? {
        lines.push(format!("M205 S{}", robot.number(speed)));
    }
    Ok(lines)
}

impl Dialect for DeltaX2 {
    fn move_lines(
        &self,
        robot: &Robot,
        coords: &str,
        motion: &MotionParams,
        state: &RobotState,
    ) -> Result<Vec<String>> {
        let mut lines = setting_lines(robot, motion)?;
        // The feed is written on every move when it is known, so a line never runs at a
        // speed left behind by something else.
        let line = match motion.feed.or(state.motion.feed) {
            Some(feed) => format!("G01 {coords} F{}", robot.number(feed)),
            None => format!("G01 {coords}"),
        };
        lines.push(line);
        Ok(lines)
    }

    fn set_motion_lines(
        &self,
        robot: &Robot,
        motion: &MotionParams,
        _state: &RobotState,
    ) -> Result<Vec<String>> {
        let mut lines = Vec::new();
        // `F` on a move line is the only thing that sets the speed: this firmware accepts
        // `M203 S` and does nothing with it. A `G01` without coordinates moves nothing.
        if let Some(feed) = motion.feed {
            lines.push(format!("G01 F{}", robot.number(feed)));
        }
        lines.extend(setting_lines(robot, motion)?);
        if lines.is_empty() {
            return Err(Error::invalid("no motion parameter was given"));
        }
        Ok(lines)
    }
}
