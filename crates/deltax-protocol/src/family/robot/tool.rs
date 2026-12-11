//! The tool's tip of a six-joint arm. The arm moves, reports and checks its flange; the app
//! shows, teaches and runs programs at the tip (`DeviceOptions::tool_length` along the
//! tool's axis, `tool_offset` across it). A position the app keeps is of the tip of
//! `RobotState::tool`; the lines on the wire and the family's own checks are of the flange.
//!
//! A move that turns the tool keeps the tip right at both ends; between them the arm runs
//! its flange straight, so the tip does not follow a straight line.

use super::Robot;
use crate::arm::rotation;
use crate::line::{command_text, split_code, Parsed};
use deltax_contract::{DeviceOptions, DeviceState, Error, Position, Result, RobotState};

use super::{Fx, AXES};

/// Where the tip lies in the flange's frame, or `None` for a tool that is not set.
pub(super) fn tool_of(options: &DeviceOptions) -> Option<[f64; 3]> {
    let length = options.tool_length.filter(|v| v.is_finite());
    let offset = options
        .tool_offset
        .filter(|o| o.iter().all(|v| v.is_finite()));
    if length.is_none() && offset.is_none() {
        return None;
    }
    let [x, y] = offset.unwrap_or([0.0, 0.0]);
    let tool = [x, y, length.unwrap_or(0.0)];
    (tool.iter().any(|v| v.abs() > 1e-9)).then_some(tool)
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// The tool's vector in the base frame for the turn of `p`, or `None` without a turn.
fn reach_of(p: &Position, tool: [f64; 3]) -> Option<[f64; 3]> {
    let (Some(w), Some(u), Some(v)) = (p.w, p.u, p.v) else {
        return None;
    };
    let r = rotation([w, u, v]);
    Some([0, 1, 2].map(|i| r[i][0] * tool[0] + r[i][1] * tool[1] + r[i][2] * tool[2]))
}

/// `p` moved from one tool's tip to another's (either `None`: the flange).
pub(super) fn rebase(p: &mut Position, from: Option<[f64; 3]>, to: Option<[f64; 3]>) {
    if from == to {
        return;
    }
    let mut shift = [0.0; 3];
    if let Some(d) = from.and_then(|t| reach_of(p, t)) {
        (0..3).for_each(|i| shift[i] -= d[i]);
    }
    if let Some(d) = to.and_then(|t| reach_of(p, t)) {
        (0..3).for_each(|i| shift[i] += d[i]);
    }
    p.x = round3(p.x + shift[0]);
    p.y = round3(p.y + shift[1]);
    p.z = round3(p.z + shift[2]);
}

/// The robot with its position of the tip of `tool` (`None`: the flange).
pub(super) fn rebased(robot: &RobotState, tool: Option<[f64; 3]>) -> RobotState {
    let mut out = robot.clone();
    set_tool(&mut out, tool);
    out
}

/// Keep the robot's position of the tip of `tool` from now on.
pub(super) fn set_tool(robot: &mut RobotState, tool: Option<[f64; 3]>) {
    if robot.tool == tool {
        return;
    }
    if let Some(p) = robot.position.as_mut() {
        rebase(p, robot.tool, tool);
    }
    robot.tool = tool;
}

impl Robot {
    /// Run `f` on the device as the family knows it, at the flange, then keep the tip again.
    pub(super) fn at_flange<T>(
        &self,
        state: &mut DeviceState,
        f: impl FnOnce(&mut DeviceState) -> T,
    ) -> T {
        let tool = state.robot.as_ref().and_then(|r| r.tool);
        if self.arm.is_none() || tool.is_none() {
            return f(state);
        }
        if let Some(robot) = state.robot.as_mut() {
            set_tool(robot, None);
        }
        let out = f(state);
        if let Some(robot) = state.robot.as_mut() {
            set_tool(robot, tool);
        }
        out
    }

    /// A move line at the tip, written at the flange for `tool`. `None`: the line is not a
    /// move, or moves the tip as it moves the flange (relative, without a turn). `robot` is
    /// at the tip of `tool`.
    pub(super) fn line_at_flange(
        &self,
        line: &str,
        robot: &RobotState,
        tool: [f64; 3],
    ) -> Result<Option<String>> {
        let Ok(plan) = self.base.plan(line) else {
            return Ok(None);
        };
        let Some(entry) = plan.entry else {
            return Ok(None);
        };
        let parsed = &plan.parsed;
        let effect = entry.effect;
        if !matches!(effect, Some(Fx::Move | Fx::Arc)) || !super::has_axis_word(parsed) {
            return Ok(None);
        }
        let turns = ['W', 'U', 'V'].iter().any(|l| parsed.has(*l));
        if effect == Some(Fx::Arc) {
            if turns {
                return Err(Error::invalid(
                    "with a tool set, an arc keeps the tool's turn: turn it in a G01 first",
                ));
            }
            if !robot.absolute {
                return Ok(None);
            }
            let Some(here) = robot.position.filter(|_| robot.position_trusted) else {
                return Err(unknown());
            };
            let Some(d) = reach_of(&here, tool) else {
                return Err(unknown());
            };
            return Ok(Some(self.rewritten(
                line,
                parsed,
                |letter, value| match letter {
                    'X' => Some(value - d[0]),
                    'Y' => Some(value - d[1]),
                    'Z' => Some(value - d[2]),
                    _ => None,
                },
            )));
        }
        if !robot.absolute {
            if turns {
                return Err(Error::invalid(
                    "with a tool set, turn the tool in absolute moves (G90): a relative turn would swing the tip",
                ));
            }
            return Ok(None);
        }
        let travel = self.travel(parsed, robot);
        let [Some(x), Some(y), Some(z), Some(w), Some(u), Some(v)] = travel.to else {
            return Err(unknown());
        };
        let mut flange = Position {
            x,
            y,
            z,
            w: Some(w),
            u: Some(u),
            v: Some(v),
        };
        rebase(&mut flange, Some(tool), None);
        Ok(Some(self.with_pose(
            line,
            parsed,
            [flange.x, flange.y, flange.z, w, u, v],
        )))
    }

    /// `line` with every axis word replaced by the six of `pose`, its other words kept.
    fn with_pose(&self, line: &str, parsed: &Parsed, pose: [f64; 6]) -> String {
        let name = command_text(line)
            .split_whitespace()
            .next()
            .map(|first| split_code(first).0.to_string())
            .unwrap_or_default();
        let mut out = vec![name];
        for (letter, value) in AXES.iter().zip(pose) {
            out.push(format!("{letter}{}", self.number(round3(value))));
        }
        for word in &parsed.words {
            if !word.letter.is_some_and(|l| AXES.contains(&l)) {
                out.push(word.text.clone());
            }
        }
        out.join(" ")
    }

    /// `line` with the words `change` gives a new value for replaced, the others kept.
    fn rewritten(
        &self,
        line: &str,
        parsed: &Parsed,
        change: impl Fn(char, f64) -> Option<f64>,
    ) -> String {
        let name = command_text(line)
            .split_whitespace()
            .next()
            .map(|first| split_code(first).0.to_string())
            .unwrap_or_default();
        let mut out = vec![name];
        for word in &parsed.words {
            match (word.letter, word.value) {
                (Some(letter), Some(value)) => match change(letter, value) {
                    Some(new) => out.push(format!("{letter}{}", self.number(round3(new)))),
                    None => out.push(word.text.clone()),
                },
                _ => out.push(word.text.clone()),
            }
        }
        out.join(" ")
    }
}

fn unknown() -> Error {
    Error::invalid(
        "with a tool set, the app needs to know where the tool is: home the robot first, or give X Y Z W U V",
    )
}
