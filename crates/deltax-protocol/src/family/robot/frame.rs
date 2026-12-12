//! A work frame of a six-joint arm (`DeviceOptions::frame_name`): a line a program or the
//! console writes after `useFrame` is in the frame, and is turned here into the robot's own
//! coordinates, at the tip, before the tool and the checks see it. Typed actions (Go to, a
//! jog) stay in the robot's own coordinates: their numbers come from the app.

use super::Robot;
use super::{has_axis_word, Fx};
use crate::arm::{rotation, turn_of, Rotation};
use crate::line::{command_text, split_code, Parsed};
use deltax_contract::{EncodeCtx, Error, Result, RobotState, WorkFrame};

fn round3(v: f64) -> f64 {
    let r = (v * 1000.0).round() / 1000.0;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

/// A frame's rotation (its axes as columns) and origin.
pub(crate) struct Placed {
    pub r: Rotation,
    pub origin: [f64; 3],
}

impl Placed {
    pub(crate) fn of(frame: &WorkFrame) -> Option<Self> {
        Some(Placed {
            r: frame.axes()?,
            origin: frame.origin,
        })
    }

    /// A point of the frame in the robot's coordinates.
    pub(crate) fn to_robot(&self, p: [f64; 3]) -> [f64; 3] {
        let r = &self.r;
        [0, 1, 2].map(|i| self.origin[i] + r[i][0] * p[0] + r[i][1] * p[1] + r[i][2] * p[2])
    }

    /// A point of the robot's coordinates in the frame.
    pub(crate) fn of_robot(&self, p: [f64; 3]) -> [f64; 3] {
        let d = [0, 1, 2].map(|i| p[i] - self.origin[i]);
        let r = &self.r;
        [0, 1, 2].map(|j| r[0][j] * d[0] + r[1][j] * d[1] + r[2][j] * d[2])
    }

    /// A direction of the frame in the robot's coordinates.
    fn turn_vector(&self, d: [f64; 3]) -> [f64; 3] {
        let r = &self.r;
        [0, 1, 2].map(|i| r[i][0] * d[0] + r[i][1] * d[1] + r[i][2] * d[2])
    }

    /// The tool's turn `[w, u, v]` given in the frame, in the robot's coordinates.
    pub(crate) fn turn_to_robot(&self, turn: [f64; 3]) -> [f64; 3] {
        turn_of(&multiply(&self.r, &rotation(turn)))
    }

    /// The tool's turn in the robot's coordinates, in the frame.
    pub(crate) fn turn_of_robot(&self, turn: [f64; 3]) -> [f64; 3] {
        turn_of(&multiply(&transpose(&self.r), &rotation(turn)))
    }

    /// The frame's Z is the robot's: an arc in the frame's XY plane is one in the robot's.
    fn level(&self) -> bool {
        self.r[2][2] > 1.0 - 1e-9
    }
}

fn multiply(a: &Rotation, b: &Rotation) -> Rotation {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn transpose(a: &Rotation) -> Rotation {
    [0, 1, 2].map(|i| [0, 1, 2].map(|j| a[j][i]))
}

/// `robot` (at the tip, in the robot's coordinates) with its position in the frame.
fn in_frame(robot: &RobotState, placed: &Placed) -> RobotState {
    let mut out = robot.clone();
    if let Some(p) = out.position.as_mut() {
        let [x, y, z] = placed.of_robot([p.x, p.y, p.z]);
        p.x = round3(x);
        p.y = round3(y);
        p.z = round3(z);
        if let (Some(w), Some(u), Some(v)) = (p.w, p.u, p.v) {
            let [w, u, v] = placed.turn_of_robot([w, u, v]);
            p.w = Some(round3(w));
            p.u = Some(round3(u));
            p.v = Some(round3(v));
        }
    }
    out
}

impl Robot {
    /// A move line written in `frame`, rewritten in the robot's coordinates (at the tip).
    /// `None`: the line is not a move. `robot` is at the tip of the tool in use.
    pub(super) fn line_from_frame(
        &self,
        line: &str,
        robot: &RobotState,
        frame: &WorkFrame,
    ) -> Result<Option<String>> {
        let name = frame.name.trim();
        let Ok(plan) = self.base.plan(line) else {
            return Ok(None);
        };
        let Some(entry) = plan.entry else {
            return Ok(None);
        };
        let parsed = &plan.parsed;
        let effect = entry.effect;
        if !matches!(effect, Some(Fx::Move | Fx::Arc)) || !has_axis_word(parsed) {
            return Ok(None);
        }
        if self.arm.is_none() {
            return Err(Error::unsupported(format!(
                "{} moves in its own coordinates: work frames are for six-joint arms (\"{name}\" is in use)",
                self.base.info.name
            )));
        }
        let Some(placed) = Placed::of(frame) else {
            return Err(Error::invalid(format!(
                "work frame \"{name}\" has points too near each other or on one line: teach it again"
            )));
        };
        let turns = ['W', 'U', 'V'].iter().any(|l| parsed.has(*l));
        if effect == Some(Fx::Arc) {
            return self.arc_from_frame(line, parsed, robot, &placed, name, turns);
        }
        if !robot.absolute {
            if turns {
                return Err(Error::invalid(format!(
                    "in work frame \"{name}\", turn the tool in absolute moves (G90)"
                )));
            }
            // A relative step along the frame's axes.
            let step = ['X', 'Y', 'Z'].map(|l| parsed.value(l).unwrap_or(0.0));
            let d = placed.turn_vector(step);
            let moved: Vec<char> = ['X', 'Y', 'Z']
                .into_iter()
                .zip(d)
                .filter(|(_, v)| v.abs() > 1e-9)
                .map(|(l, _)| l)
                .collect();
            return Ok(Some(self.rewritten_axes(line, parsed, |letter| {
                match letter {
                    'X' => Some(d[0]),
                    'Y' => Some(d[1]),
                    'Z' => Some(d[2]),
                    _ => None,
                }
                .filter(|_| moved.contains(&letter) || parsed.has(letter))
            })));
        }
        let here = in_frame(robot, &placed);
        let travel = self.travel(parsed, &here);
        let [Some(x), Some(y), Some(z)] = [travel.to[0], travel.to[1], travel.to[2]] else {
            return Err(unknown(name));
        };
        let [x, y, z] = placed.to_robot([x, y, z]);
        match [travel.to[3], travel.to[4], travel.to[5]] {
            [Some(w), Some(u), Some(v)] => {
                let [w, u, v] = placed.turn_to_robot([w, u, v]);
                Ok(Some(self.with_pose(line, parsed, [x, y, z, w, u, v])))
            }
            _ if turns => Err(unknown(name)),
            // No turn known or asked: the tool keeps its turn, only the place moves.
            _ => Ok(Some(self.rewritten_axes(
                line,
                parsed,
                |letter| match letter {
                    'X' => Some(x),
                    'Y' => Some(y),
                    'Z' => Some(z),
                    _ => None,
                },
            ))),
        }
    }

    /// An arc in a frame whose Z is the robot's: its end and its centre turned and moved.
    fn arc_from_frame(
        &self,
        line: &str,
        parsed: &Parsed,
        robot: &RobotState,
        placed: &Placed,
        name: &str,
        turns: bool,
    ) -> Result<Option<String>> {
        if !placed.level() {
            return Err(Error::invalid(format!(
                "work frame \"{name}\" is tilted: an arc runs in the robot's XY plane, so write it with useFrame() or in a level frame"
            )));
        }
        if turns {
            return Err(Error::invalid(format!(
                "in work frame \"{name}\", an arc keeps the tool's turn: turn it in a G01 first"
            )));
        }
        let ij = placed.turn_vector([
            parsed.value('I').unwrap_or(0.0),
            parsed.value('J').unwrap_or(0.0),
            0.0,
        ]);
        let end = if robot.absolute {
            let here = in_frame(robot, placed);
            let travel = self.travel(parsed, &here);
            let [Some(x), Some(y), Some(z)] = [travel.to[0], travel.to[1], travel.to[2]] else {
                return Err(unknown(name));
            };
            placed.to_robot([x, y, z])
        } else {
            let step = ['X', 'Y', 'Z'].map(|l| parsed.value(l).unwrap_or(0.0));
            placed.turn_vector(step)
        };
        Ok(Some(self.rewritten_axes(
            line,
            parsed,
            |letter| match letter {
                'X' => Some(end[0]),
                'Y' => Some(end[1]),
                'Z' if parsed.has('Z') => Some(end[2]),
                'I' => Some(ij[0]),
                'J' => Some(ij[1]),
                _ => None,
            },
        )))
    }

    /// `line` with X Y Z I J written first, in that order: the number `value` gives for a
    /// letter, else the line's own word; then the line's other words.
    fn rewritten_axes(
        &self,
        line: &str,
        parsed: &Parsed,
        value: impl Fn(char) -> Option<f64>,
    ) -> String {
        const PLACE: [char; 5] = ['X', 'Y', 'Z', 'I', 'J'];
        let name = command_text(line)
            .split_whitespace()
            .next()
            .map(|first| split_code(first).0.to_string())
            .unwrap_or_default();
        let mut out = vec![name];
        for letter in PLACE {
            match value(letter) {
                Some(v) => out.push(format!("{letter}{}", self.number(round3(v)))),
                None => out.extend(
                    parsed
                        .words
                        .iter()
                        .filter(|w| w.letter == Some(letter))
                        .map(|w| w.text.clone()),
                ),
            }
        }
        for word in &parsed.words {
            if !word.letter.is_some_and(|l| PLACE.contains(&l)) {
                out.push(word.text.clone());
            }
        }
        out.join(" ")
    }
}

/// Where a move in a frame starts must be known to fill in the words it leaves out.
fn unknown(name: &str) -> Error {
    Error::invalid(format!(
        "in work frame \"{name}\", the app needs to know where the tool is: home the robot first, or give X Y Z W U V"
    ))
}

impl Robot {
    /// A raw line in the robot's coordinates: as it is without a frame in use, else turned
    /// out of the frame. A line that follows a conveyor is refused in a frame: the belt runs
    /// in the robot's coordinates.
    pub(super) fn line_out_of_frame(
        &self,
        line: &str,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Option<String>> {
        let Some(name) = ctx.options.frame_name.as_deref() else {
            return Ok(None);
        };
        let frame = ctx
            .options
            .frame_named(name)
            .ok_or_else(|| Error::invalid(format!("there is no work frame \"{}\"", name.trim())))?;
        let fresh;
        let robot = match ctx.state.robot.as_ref() {
            Some(robot) => robot,
            None => {
                fresh = self.fresh();
                &fresh
            }
        };
        let follows = robot.tracking.is_some() || super::tracking::mentions_sync(line);
        if follows {
            return Err(Error::invalid(format!(
                "a conveyor is followed in the robot's own coordinates: useFrame() before SYNC (work frame \"{}\" is in use)",
                frame.name.trim()
            )));
        }
        let here = super::tool::rebased(robot, super::tool::tool_of(ctx.options));
        self.line_from_frame(line, &here, frame)
    }
}
