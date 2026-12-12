//! Moves an arm plays from its joint buffer (Elbot `EBUF`): the app plans the tool's tip
//! along the line or arc of the move ([`super::ebuf`]) and uploads the joint angles; the
//! firmware plays them. Used for:
//! - a move that turns a tool whose tip is off the flange: the firmware's own G01 runs the
//!   flange straight and would swing the tip off the line;
//! - a move with an output on its path (`G01 … OUT D2 S200 E100`): the firmware's output
//!   watch (`ARC`) switches output D on S ms before the arm starts and off E ms after it
//!   stops, while the app keeps sending its beat; a missing beat, a stop or a fault turn the
//!   output off.
//!
//! The move is checked like any other (stop, home, words, the workspace, the table and the
//! keep-out boxes along the tip's own path, the speed cap at the tip) and the whole path is
//! solved before anything is sent. A move the planner cannot make is refused, not sent as an
//! ordinary line.

use super::ebuf::{self, JointDynamics, TipShape, BLOCK_SAMPLES, SAMPLE_BYTES};
use super::tool::{self, rebase};
use super::{has_axis_word, Fx, Robot, Travel};
use crate::arm::ToolPose;
use crate::line::command_text;
use deltax_contract::{
    CommandClass, DeviceState, EncodeCtx, Error, ErrorCode, Outgoing, Position, Result, RobotState,
};
use std::sync::atomic::{AtomicU32, Ordering};

/// The bank every move is uploaded to: a move is played to its end before the next one is
/// uploaded, so one bank is enough.
const BANK: u8 = 0;
/// The output watch's ignition time limit: without an input to confirm it, the output
/// counts as on at once.
const IGNITION_MS: u32 = 1000;
/// The longest delay before or after the path the firmware takes (ms).
const MAX_DELAY_MS: u32 = 60_000;

/// Each move gets its own job number (the firmware ties a bank and the output watch to it).
static NEXT_JOB: AtomicU32 = AtomicU32::new(1);

fn next_job() -> u32 {
    loop {
        let job = NEXT_JOB.fetch_add(1, Ordering::Relaxed) % 1_000_000;
        if job != 0 {
            return job;
        }
    }
}

/// An output switched on along a path: `OUT D<n> [T<0|1>] [S<ms>] [E<ms>]` at the end of a
/// move line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PathOutput {
    pub index: u8,
    /// On the tool flange (T1) rather than the controller.
    pub on_tool: bool,
    /// On this long before the arm starts, and off this long after it stops (ms).
    pub before_ms: u32,
    pub after_ms: u32,
}

/// The move without its `OUT …` part, and the output. A line without `OUT` is given back
/// as it is.
pub(super) fn split_output(line: &str) -> Result<(&str, Option<PathOutput>)> {
    let text = command_text(line).trim_end();
    let mut at = None;
    let mut offset = 0;
    for word in text.split_whitespace() {
        let start = offset + text[offset..].find(word).unwrap_or(0);
        offset = start + word.len();
        if word.eq_ignore_ascii_case("OUT") {
            at = Some(start);
            break;
        }
    }
    let Some(at) = at else {
        return Ok((line, None));
    };
    let words = &text[at + 3..];
    let mut output = PathOutput {
        index: u8::MAX,
        on_tool: false,
        before_ms: 0,
        after_ms: 0,
    };
    let bad = |what: &str| {
        Error::invalid(format!(
            "OUT {what}: write OUT D<output> [T1 on the tool flange] [S<ms on before the move>] [E<ms on after it>]"
        ))
    };
    for word in words.split_whitespace() {
        let mut chars = word.chars();
        let letter = chars.next().map(|c| c.to_ascii_uppercase());
        let value: f64 = chars
            .as_str()
            .parse()
            .map_err(|_| bad(&format!("does not take `{word}`")))?;
        let whole = |max: u32| -> Result<u32> {
            if value.fract() == 0.0 && (0.0..=f64::from(max)).contains(&value) {
                Ok(value as u32)
            } else {
                Err(bad(&format!(
                    "{word} is not a whole number from 0 to {max}"
                )))
            }
        };
        match letter {
            Some('D') => output.index = whole(255)? as u8,
            Some('T') => output.on_tool = whole(1)? == 1,
            Some('S') => output.before_ms = whole(MAX_DELAY_MS)?,
            Some('E') => output.after_ms = whole(MAX_DELAY_MS)?,
            _ => return Err(bad(&format!("does not take `{word}`"))),
        }
    }
    if output.index == u8::MAX {
        return Err(bad("needs the output"));
    }
    Ok((text[..at].trim_end(), Some(output)))
}

/// What a buffered move leaves for the lines after it.
pub(super) struct Buffered {
    pub outs: Vec<Outgoing>,
    /// Where it leaves the flange, and the joint angles there.
    pub end: (Position, [f64; 6]),
}

impl Robot {
    /// The lines of `line` played from the joint buffer, or `None` when it is an ordinary
    /// line (not an arm with a buffer, no `OUT`, no turn of a tool). `ctx.state` is where the
    /// moves queued before it leave the robot.
    pub(super) fn buffered(&self, line: &str, ctx: &EncodeCtx<'_>) -> Result<Option<Buffered>> {
        let (Some(def), Some(arm)) = (self.def.buffer.as_ref(), self.arm.as_ref()) else {
            return Ok(None);
        };
        let (line, output) = split_output(line)?;
        // Without OUT, every doubt leaves the line to the ordinary checks.
        let pass = |error: Error| -> Result<Option<Buffered>> {
            match output {
                Some(_) => Err(error),
                None => Ok(None),
            }
        };
        let plan = match self.base.plan(line) {
            Ok(plan) => plan,
            Err(error) => return pass(error),
        };
        let effect = plan.entry.and_then(|e| e.effect);
        let arc = match effect {
            Some(Fx::Move) => false,
            Some(Fx::Arc) => true,
            _ => {
                return pass(Error::invalid(
                    "OUT goes at the end of a move: G01, G02 or G03",
                ))
            }
        };
        if !has_axis_word(&plan.parsed) {
            return pass(Error::invalid("a move with OUT needs where it goes"));
        }
        let fresh;
        let robot = match ctx.state.robot.as_ref() {
            Some(robot) => robot,
            None => {
                fresh = self.fresh();
                &fresh
            }
        };
        let tool = tool::tool_of(ctx.options);
        let turns = ['W', 'U', 'V'].iter().any(|l| plan.parsed.has(*l));
        if output.is_none() && (tool.is_none() || !turns) {
            return Ok(None);
        }
        if robot.tracking.is_some() {
            return pass(Error::invalid(
                "a move with OUT does not follow a conveyor: send SYNC OFF first",
            ));
        }
        self.gate_stop(&plan, robot)?;
        Self::check_words(&plan.parsed)?;
        self.gate_home(robot, ctx.safety)?;
        if !robot.absolute {
            return Err(Error::invalid(
                "a move with OUT, or one that turns the tool, is written in absolute coordinates (G90)",
            ));
        }
        let here = tool::rebased(robot, tool);
        let travel = self.travel(&plan.parsed, &here);
        // Where it starts is not known yet (right after a program's own G28, until the app
        // has read it back): a turn goes as the firmware's own move, ending right.
        let (Some(from), Some(to)) = (pose(&travel.from), pose(&travel.to)) else {
            return pass(Error::invalid(
                "the app needs to know where the tool is and how it is turned for a move with OUT: read the position first",
            ));
        };
        // A turn that ends where it starts is no turn: the flange's own straight line keeps
        // the tip on it.
        if output.is_none() && !arc && (0..3).all(|i| (from.turn[i] - to.turn[i]).abs() < 1e-3) {
            return Ok(None);
        }
        // The workspace at the flange, as for any move.
        let flange = |p: &ToolPose| {
            let mut at = position(p);
            rebase(&mut at, tool, None);
            at
        };
        let (flange_from, flange_to) = (flange(&from), flange(&to));
        let flange_travel = Travel {
            from: axes(&flange_from),
            to: axes(&flange_to),
            moved: travel.moved,
        };
        self.check_travel(&flange_travel, ctx.options)?;
        // The table and the boxes along the tip's own path.
        self.check_keep_out(&plan.parsed, &travel, None, arc, ctx.options)?;

        let shape = if arc {
            if plan.parsed.has('R') {
                return Err(Error::invalid(
                    "an arc played at the tool's tip is written with its centre (I J), not R",
                ));
            }
            TipShape::Arc {
                centre_offset: [
                    plan.parsed.value('I').unwrap_or(0.0),
                    plan.parsed.value('J').unwrap_or(0.0),
                ],
                clockwise: matches!(plan.parsed.head.trim_start_matches(['G', 'g']), "2" | "02"),
            }
        } else {
            TipShape::Line
        };
        // The speed at the tip: the line's, else the robot's, within the speed cap.
        let feed = plan.parsed.value('F').or(robot.motion.feed);
        let speed = match (feed, ctx.safety.speed_cap()) {
            (Some(feed), Some(cap)) => feed.min(cap),
            (Some(feed), None) => feed,
            (None, Some(cap)) => cap,
            (None, None) => {
                return Err(Error::invalid(
                    "the app does not know the robot's speed: give the move an F",
                ))
            }
        };
        let accel = plan
            .parsed
            .value('A')
            .or(robot.motion.accel)
            .filter(|a| *a > 0.0)
            .unwrap_or(def.accel);

        // Where the arm starts: its joints now, or where the queued moves leave them.
        let Some(joints) = robot.joints else {
            return pass(Error::invalid(
                "the app needs the arm's joint angles for a move with OUT: read them (Angle)",
            ));
        };
        let start_pose = ToolPose {
            at: [flange_from.x, flange_from.y, flange_from.z],
            turn: from.turn,
        };
        let start = if robot.queued_end.is_some() {
            arm.inverse(&start_pose, &joints).ok_or_else(|| {
                Error::new(
                    ErrorCode::OutOfWorkspace,
                    "the arm cannot reach where the move starts",
                )
            })?
        } else {
            joints
        };
        let dynamics = JointDynamics {
            velocity: def.velocity,
            acceleration: def.acceleration,
        };
        let path = ebuf::plan_tip(
            arm,
            tool.unwrap_or([0.0; 3]),
            start,
            to,
            shape,
            speed,
            accel,
            def.hz,
            &dynamics,
        )
        .map_err(|message| Error::new(ErrorCode::OutOfWorkspace, message))?;
        let end_joints = *path.samples.last().expect("a plan has samples");

        // The lines: the speed kept for later moves, the upload, the run.
        let job = next_job();
        let hz = format!("{:.3}", def.hz);
        let mut lines: Vec<(String, Option<Vec<u8>>)> = Vec::new();
        let mut kept = Vec::new();
        for letter in ['F', 'A', 'J', 'S', 'E'] {
            // On an arc, J is its centre's offset, not the jerk.
            if arc && letter == 'J' {
                continue;
            }
            if let Some(value) = plan.parsed.value(letter) {
                let value = if letter == 'F' { speed } else { value };
                kept.push(format!("{letter}{}", num(value)));
            }
        }
        if !kept.is_empty() {
            lines.push((format!("G01 {}", kept.join(" ")), None));
        }
        if output.is_some() && robot.path_output_fault {
            lines.push(("ARC:CLEAR".to_string(), None));
        }
        let count = path.samples.len();
        lines.push((
            format!("EBUF:BEGIN P{BANK} N{count} H{hz} S1 T1 J{job} K0 C0"),
            None,
        ));
        let bytes = ebuf::encode_samples(&path.samples);
        for (k, block) in bytes.chunks(BLOCK_SAMPLES * SAMPLE_BYTES).enumerate() {
            let first = k * BLOCK_SAMPLES;
            let n = block.len() / SAMPLE_BYTES;
            let crc = ebuf::crc16_ccitt_false(block);
            lines.push((
                format!("EBUF:BLOCK P{BANK} I{first} N{n} C{crc:04X}"),
                Some(block.to_vec()),
            ));
        }
        lines.push((format!("EBUF:END P{BANK}"), None));
        let mut seconds = path.duration_s;
        match output {
            None => lines.push((format!("G120 P{BANK} H{hz}"), None)),
            Some(out) => {
                seconds += f64::from(out.before_ms + out.after_ms) / 1000.0;
                lines.push((
                    format!(
                        "ARC:ARM T{} U0 V1 Q0 R0 D{} I0 A{IGNITION_MS} B0 L{} S{} E{} J{job}",
                        u8::from(out.on_tool),
                        out.index,
                        def.beat_timeout_ms,
                        out.before_ms,
                        out.after_ms,
                    ),
                    None,
                ));
                lines.push((format!("ARC:RUN J{job} P{BANK} H{hz}"), None));
            }
        }
        let mut outs = Vec::with_capacity(lines.len());
        for (text, payload) in lines {
            let plan = self.base.plan(&text)?;
            let runs = plan.entry.and_then(|e| e.effect) == Some(Fx::Buffer);
            let timeout = if runs {
                self.base.motion_timeout(ctx.safety, Some(seconds))
            } else {
                ctx.safety.command_timeout_ms
            };
            let class = if plan.entry.and_then(|e| e.effect).is_some() {
                CommandClass::Motion
            } else {
                CommandClass::Change
            };
            let mut out = self
                .base
                .outgoing(&plan, ctx.safety, Some(class), Some(timeout));
            out.payload = payload;
            outs.push(out);
        }
        Ok(Some(Buffered {
            outs,
            end: (flange_to, end_joints),
        }))
    }

    /// Note in `state` what an admitted buffered move changes for the lines after it.
    pub(super) fn note_buffered(&self, state: &mut DeviceState, end: (Position, [f64; 6])) {
        if let Some(robot) = state.robot.as_mut() {
            robot.queued_end = Some(end.0);
            robot.buffered_ends.push(end);
        }
    }

    /// A buffered move ended (at the flange): where it left the arm, when it went well.
    pub(super) fn buffer_done(&self, robot: &mut RobotState, ok: bool) {
        robot.moving = false;
        let end = (!robot.buffered_ends.is_empty()).then(|| robot.buffered_ends.remove(0));
        match end {
            Some((at, joints)) if ok && robot.position_trusted => {
                robot.position = Some(at);
                robot.joints = Some(joints);
            }
            _ => {
                // Stopped part way, or the app lost count: read where it is.
                robot.position_trusted = false;
                robot.buffered_ends.clear();
            }
        }
    }

    /// The beat a line in flight needs (`Protocol::keep_alive`).
    pub(super) fn path_beat(&self, line: &str) -> Option<(String, u64)> {
        let def = self.def.buffer.as_ref()?;
        let text = line.trim();
        if !(text.starts_with("ARC:ARM ") || text.starts_with("ARC:RUN ")) {
            return None;
        }
        let job = text
            .split_whitespace()
            .find_map(|w| w.strip_prefix('J'))?
            .parse::<u32>()
            .ok()?;
        Some((format!("ARC:HB J{job}"), def.beat_ms))
    }
}

/// A pose of `[x y z w u v]`, when all are known.
fn pose(axes: &[Option<f64>; 6]) -> Option<ToolPose> {
    Some(ToolPose {
        at: [axes[0]?, axes[1]?, axes[2]?],
        turn: [axes[3]?, axes[4]?, axes[5]?],
    })
}

fn position(p: &ToolPose) -> Position {
    Position {
        x: p.at[0],
        y: p.at[1],
        z: p.at[2],
        w: Some(p.turn[0]),
        u: Some(p.turn[1]),
        v: Some(p.turn[2]),
    }
}

fn axes(p: &Position) -> [Option<f64>; 6] {
    [Some(p.x), Some(p.y), Some(p.z), p.w, p.u, p.v]
}

fn num(v: f64) -> String {
    let rounded = (v * 1000.0).round() / 1000.0;
    format!("{rounded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_is_read_from_the_end_of_a_move() {
        let (line, out) = split_output("G01 X10 Y20 Z300 F80 OUT D2 S200 E100").unwrap();
        assert_eq!(line, "G01 X10 Y20 Z300 F80");
        assert_eq!(
            out,
            Some(PathOutput {
                index: 2,
                on_tool: false,
                before_ms: 200,
                after_ms: 100
            })
        );
        let (_, out) = split_output("G02 X0 Y700 I0 J-40 out d1 t1").unwrap();
        assert_eq!(out.map(|o| (o.index, o.on_tool)), Some((1, true)));
        assert_eq!(split_output("G01 X10").unwrap(), ("G01 X10", None));
        assert!(split_output("G01 X10 OUT").is_err());
        assert!(split_output("G01 X10 OUT D2 S-5").is_err());
        assert!(split_output("G01 X10 OUT D2 Q1").is_err());
        assert!(split_output("G01 X10 OUT D2 S70000").is_err());
    }
}
