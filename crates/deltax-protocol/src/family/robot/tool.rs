//! The tool's tip of a six-joint arm. The arm moves, reports and checks its flange; the app
//! shows, teaches and runs programs at the tip (`DeviceOptions::tool_length` along the
//! tool's axis, `tool_offset` across it). A position the app keeps is of the tip of
//! `RobotState::tool`; the lines on the wire and the family's own checks are of the flange.
//!
//! A move that turns the tool keeps the tip right at both ends; between them the arm runs
//! its flange straight, so the tip does not follow a straight line.

use super::Robot;
use crate::arm::{rotation, turn_of};
use crate::line::{command_text, split_code, Parsed};
use deltax_contract::{Axis, DeviceOptions, DeviceState, Error, Position, Result, RobotState};

use super::{Fx, AXES};

/// Where the tip lies in the flange's frame, or `None` for a tool that is not set.
pub(super) fn tool_of(options: &DeviceOptions) -> Option<[f64; 3]> {
    options.tool_tip()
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

/// The product of two turns, `a` after `b` (`a · b`).
fn times(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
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

    /// The pose (X Y Z W U V of the tip) a step in the tool's own frame ends at: along the
    /// tool's X Y Z (mm) or about them (W U V, degrees), from the tool's tip. `robot` is at the
    /// tip of whatever tool it last had.
    pub(super) fn tool_step(
        &self,
        robot: &RobotState,
        options: &DeviceOptions,
        axis: Axis,
        step: f64,
    ) -> Result<[f64; 6]> {
        self.frame_step(robot, options, axis, step, true)
    }

    /// The pose a turn step in the robot's frame ends at: about the robot's own X Y Z (W U V,
    /// degrees), through the tool's tip, which stays where it is. Adding the step to the
    /// angle would not do: the angles are applied V, then U, then W, so a W turn written that
    /// way is about the tool's X, and a U turn about an axis between the two frames. A held
    /// jog turns about the robot's axes too (the firmware's own jog).
    pub(super) fn robot_turn_step(
        &self,
        robot: &RobotState,
        options: &DeviceOptions,
        axis: Axis,
        step: f64,
    ) -> Result<[f64; 6]> {
        self.frame_step(robot, options, axis, step, false)
    }

    fn frame_step(
        &self,
        robot: &RobotState,
        options: &DeviceOptions,
        axis: Axis,
        step: f64,
        in_tool: bool,
    ) -> Result<[f64; 6]> {
        if self.arm.is_none() {
            return Err(Error::unsupported(format!(
                "{} has no tool frame to jog in",
                self.base.info.name
            )));
        }
        let here = rebased(robot, tool_of(options));
        let Some(p) = here.position.filter(|_| here.position_trusted) else {
            return Err(Error::invalid(
                "the app needs to know where the tool is to jog it: home the robot first",
            ));
        };
        let (Some(w), Some(u), Some(v)) = (p.w, p.u, p.v) else {
            return Err(Error::invalid(
                "the app needs to know how the tool is turned to jog it: read the position first",
            ));
        };
        let r = rotation([w, u, v]);
        if !in_tool {
            let mut about = [0.0; 3];
            match axis {
                Axis::W => about[0] = step,
                Axis::U => about[1] = step,
                Axis::V => about[2] = step,
                _ => {
                    return Err(Error::invalid(
                        "a step along the robot's X Y Z is a relative move, not a turn",
                    ))
                }
            }
            let next = times(&rotation(about), &r);
            let [nw, nu, nv] = turn_of(&next);
            return Ok([p.x, p.y, p.z, round3(nw), round3(nu), round3(nv)]);
        }
        let index = match axis {
            Axis::X | Axis::W => 0,
            Axis::Y | Axis::U => 1,
            Axis::Z | Axis::V => 2,
        };
        if matches!(axis, Axis::X | Axis::Y | Axis::Z) {
            let d = [r[0][index] * step, r[1][index] * step, r[2][index] * step];
            return Ok([p.x + d[0], p.y + d[1], p.z + d[2], w, u, v]);
        }
        let mut about = [0.0; 3];
        about[index] = step;
        let next = times(&r, &rotation(about));
        let [nw, nu, nv] = turn_of(&next);
        Ok([p.x, p.y, p.z, round3(nw), round3(nu), round3(nv)])
    }

    /// `line` with every axis word replaced by the six of `pose`, its other words kept.
    pub(super) fn with_pose(&self, line: &str, parsed: &Parsed, pose: [f64; 6]) -> String {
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
    pub(super) fn rewritten(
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
