//! Conveyor tracking: `SYNC (vx, vy, vz)` … `SYNC OFF`.
//!
//! While a robot follows a conveyor, the coordinates of its moves are on the object the belt
//! carries, given as where that point was when `SYNC` was accepted (the anchor). The app
//! turns each move into robot coordinates: it knows when the move will start (the end of
//! the moves it already planned, or now) and how long it takes, so it knows how far the belt
//! has gone by then.
//!
//! `SYNC` raises the start/end speed so that every move runs at one constant speed. A
//! straight move at constant speed that starts and ends on two moving points stays on the
//! straight line between them as seen from the object, so the drawing keeps its shape, and
//! its duration is exact. `F` is the speed along the object; the app works out the speed the
//! robot needs (`F` on the wire).
//!
//! Arcs are cut into short straight moves here (the firmware would draw them still). A
//! dwell (`G04`) keeps the tool over the same point of the object. The first move after
//! `SYNC` speeds up in small steps, and `SYNC OFF` slows a moving robot down the same way,
//! so the robot never jumps from rest to the belt speed or back.
//!
//! The older form, of Delta X Software 2: `SYNC` only says the belt velocity, and a move
//! with the word `SYNC` at its end is a meeting. It is one ordinary move, with the robot's
//! own speeding up and slowing down, to where the object will be when the robot gets
//! there; the coordinates are where the object lies as the move is sent. The robot does not
//! ride along afterwards, and the moves without the mark go where they say.

use super::{has_axis_word, Fx, Robot};
use crate::line::{command_text, fmt, round3, Parsed};
use deltax_contract::{
    DeviceState, EncodeCtx, Error, MotionParams, Outgoing, Protocol, Result, RobotState,
    TrackedLeg, Tracking, WrittenEnd,
};

/// Longest straight piece of an arc the app cuts, mm.
const ARC_SEGMENT_MM: f64 = 1.0;
/// At most this many pieces per arc.
const ARC_MAX_SEGMENTS: usize = 720;
/// At most this many speed steps to start or stop.
const RAMP_MAX_STEPS: usize = 30;
/// The smallest speed step of a soft start or stop, mm/s.
const RAMP_MIN_STEP: f64 = 10.0;
/// A move this short (mm) is not worth sending.
const TINY_MM: f64 = 0.0005;
/// `SYNC … AT t` may be this far ahead of the device clock (s): rounding, not a plan.
const FUTURE_SLACK_S: f64 = 0.05;

/// A `SYNC` line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sync {
    /// The belt velocity, and when the object lay where the coordinates say (device clock,
    /// seconds): `None` for the moment the line is accepted. `true`: the older form, only
    /// the moves marked with `SYNC` at their end meet the object.
    On([f64; 3], Option<f64>, bool),
    Off,
}

/// `Some` when `line` is a `SYNC` line: `SYNC (vx, vy, vz)`, `SYNC (vx vy vz)`, the older
/// `SYNC (speed, angle)` (degrees from +X in the XY plane) or `SYNC OFF`. `… AT t` gives the
/// moment the coordinates are for, on the device clock (a picture's capture time).
/// `… MARKED` is what the app sends for a program of the older form (it marks moves with
/// `SYNC` at their end).
pub(super) fn parse_sync(line: &str) -> Option<Result<Sync>> {
    let text = command_text(line).trim();
    let head = text.get(..4)?;
    if !head.eq_ignore_ascii_case("SYNC") {
        return None;
    }
    let rest = text[4..].trim();
    if !(rest.is_empty() || text[4..].starts_with([' ', '\t', '('])) {
        return None;
    }
    if rest.eq_ignore_ascii_case("OFF") {
        return Some(Ok(Sync::Off));
    }
    let usage = || {
        Error::invalid(
            "SYNC takes the belt velocity as (vx, vy, vz) in mm/s, or OFF to stop following",
        )
    };
    // `… AT t` or `… MARKED`: after the closing parenthesis.
    let marked = rest
        .rfind(')')
        .is_some_and(|close| rest[close + 1..].trim().eq_ignore_ascii_case("MARKED"));
    let rest = match rest.rfind(')') {
        Some(close) if marked => &rest[..=close],
        _ => rest,
    };
    let (rest, at) = match rest.rfind(')') {
        Some(close) if !rest[close + 1..].trim().is_empty() => {
            let tail = rest[close + 1..].trim();
            let time = tail
                .get(..2)
                .filter(|w| w.eq_ignore_ascii_case("AT"))
                .and_then(|_| tail[2..].trim().parse::<f64>().ok())
                .filter(|t| t.is_finite());
            match time {
                Some(t) => (&rest[..=close], Some(t)),
                None => {
                    return Some(Err(Error::invalid(
                        "SYNC (vx, vy, vz) AT t: t is when the object lay there, in seconds of the app's clock",
                    )))
                }
            }
        }
        _ => (rest, None),
    };
    let Some(inner) = rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) else {
        return Some(Err(usage()));
    };
    let parts: Vec<&str> = if inner.contains(',') {
        inner.split(',').map(str::trim).collect()
    } else {
        inner.split_whitespace().collect()
    };
    let numbers: Option<Vec<f64>> = parts
        .iter()
        .map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect();
    let vector = match numbers.as_deref() {
        Some([x, y, z]) => [*x, *y, *z],
        Some([speed, angle]) => {
            let a = angle.to_radians();
            [speed * a.cos(), speed * a.sin(), 0.0]
        }
        _ => return Some(Err(usage())),
    };
    Some(Ok(Sync::On(vector, at, marked)))
}

/// `G01 X10 SYNC` → `G01 X10`: the line without a last word `SYNC` (comment dropped), or
/// `None` when it has none.
/// Whether a line is a SYNC line or a move that follows the conveyor (`… SYNC`).
pub(super) fn mentions_sync(line: &str) -> bool {
    parse_sync(line).is_some() || strip_sync_suffix(line).is_some()
}

fn strip_sync_suffix(line: &str) -> Option<&str> {
    let text = command_text(line).trim_end();
    let (head, last) = text.rsplit_once(char::is_whitespace)?;
    last.eq_ignore_ascii_case("SYNC").then(|| head.trim_end())
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn norm(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Seconds a straight move of `dist` mm takes, and the speed it ends at: a ramp from `vs` up
/// to `feed` with acceleration `accel`, then down to `ve` (both limited to `feed`). The same
/// trapezoid the simulated robots run.
pub(super) fn move_time(dist: f64, feed: f64, accel: f64, vs: f64, ve: f64) -> (f64, f64) {
    let dist = dist.abs();
    let v = feed.abs().max(1e-6);
    let vs = vs.clamp(0.0, v);
    let ve = ve.clamp(0.0, v);
    if accel <= 0.0 || dist == 0.0 {
        return (dist / v, v);
    }
    let ramps_at = |vp: f64| (2.0 * vp * vp - vs * vs - ve * ve) / (2.0 * accel);
    let (vp, cruise) = if ramps_at(v) <= dist {
        (v, dist - ramps_at(v))
    } else {
        (((2.0 * accel * dist + vs * vs + ve * ve) / 2.0).sqrt(), 0.0)
    };
    if vp < vs.max(ve) {
        let vp = vs.max(ve);
        return (dist / vp, vp);
    }
    ((vp - vs) / accel + cruise / vp + (vp - ve) / accel, ve)
}

/// One straight move the app planned, in robot coordinates.
#[derive(Clone)]
struct Leg {
    to: [f64; 3],
    feed: f64,
    seconds: f64,
    /// Robot velocity when the move ends.
    end_velocity: [f64; 3],
    /// Too short for the firmware (it drops moves below its smallest step): the robot waits
    /// as long instead (`G04`).
    wait: bool,
    /// The point on the object and the speed along it, for a move planned again when it is
    /// written; `None` for a move in robot coordinates.
    goal: Option<([f64; 3], f64)>,
    /// Words that go out with the move as they are (` W30`): the angle of the tool. The
    /// robot turns it while the arm moves; it does not change how long the move takes.
    extra: String,
    /// The robot speeds up and slows down by itself on this move (a meeting): the line
    /// carries no start or end speed.
    own_ramps: bool,
}

/// Where the planning stands while one line turns into moves.
struct Cursor {
    /// Robot position where the next move starts.
    at: [f64; 3],
    /// When it starts (device clock, seconds).
    start: f64,
    /// Robot velocity there.
    velocity: [f64; 3],
}

impl Robot {
    /// Admit one raw line for a robot that may be following a conveyor.
    pub(super) fn admit_line(
        &self,
        line: &str,
        ctx: &EncodeCtx<'_>,
        state: &mut DeviceState,
    ) -> Result<Vec<Outgoing>> {
        if let Some(sync) = parse_sync(line) {
            self.base.gate_operator_only(line, ctx.origin)?;
            return match sync? {
                Sync::On(velocity, at, marked) => self.sync_on(velocity, at, marked, ctx, state),
                Sync::Off => self.sync_off(ctx, state),
            };
        }
        let following = state.robot.as_ref().is_some_and(|r| r.tracking.is_some());
        // The older form: `G01 … SYNC` follows the conveyor, a move without it does not.
        let (line, tagged) = match strip_sync_suffix(line) {
            Some(bare) => (bare, true),
            None => (line, false),
        };
        if !following {
            if tagged {
                return Err(Error::invalid(
                    "a move ending in SYNC needs the belt velocity first: SYNC (vx, vy, vz)",
                ));
            }
            return self.prepare_raw(line, ctx).map(|out| vec![out]);
        }
        self.base.gate_operator_only(line, ctx.origin)?;
        let tracking = state
            .robot
            .as_mut()
            .and_then(|r| r.tracking.as_mut())
            .expect("following");
        // A marked move while every move followed (typed by hand, or built by the program
        // as text): from here on only the marked moves meet the object.
        let switched = tagged && !tracking.per_move;
        tracking.per_move |= tagged;
        if tracking.per_move && !tagged {
            return self.still_line(line, ctx, state);
        }
        if tagged && tracking.fresh && !tracking.anchor_given {
            // The coordinates of a marked move are where the object lies as the move is sent
            // (the program read them a moment ago). The marked moves right after it are for
            // the same object, so they keep this moment.
            tracking.anchor_s = ctx.now_s;
        }
        if tracking.per_move {
            return self.meeting_line(line, switched, ctx, state);
        }
        self.tracked_line(line, ctx, state)
    }

    /// A line without `SYNC` at its end in a program that marks the moves that follow: it
    /// runs where it says, and the next following move starts from rest where it ends.
    fn still_line(
        &self,
        line: &str,
        ctx: &EncodeCtx<'_>,
        state: &mut DeviceState,
    ) -> Result<Vec<Outgoing>> {
        let out = self.prepare_raw(line, ctx)?;
        let tracking = state
            .robot
            .as_mut()
            .and_then(|r| r.tracking.as_mut())
            .expect("following");
        tracking.last_target = None;
        tracking.last_velocity = [0.0; 3];
        tracking.busy_until_s = ctx.now_s;
        tracking.fresh = true;
        tracking.queue.clear();
        tracking.written = None;
        Ok(vec![out])
    }

    /// Lines that make every following move run at one constant speed: the start and end
    /// speed at the robot's maximum. A firmware that takes them on the move line (Delta X 3)
    /// gets them there as well.
    fn constant_speed_lines(&self, robot: &RobotState) -> Result<Vec<String>> {
        let edge = self.edge_max();
        let motion = MotionParams {
            start_speed: Some(edge),
            end_speed: Some(edge),
            ..MotionParams::default()
        };
        self.dialect.set_motion_lines(self, &motion, robot)
    }

    fn edge_max(&self) -> f64 {
        self.base
            .info
            .motion
            .as_ref()
            .and_then(|m| m.max.start_speed.or(m.max.feed))
            .unwrap_or(1000.0)
    }

    fn feed_max(&self) -> Option<f64> {
        self.base.info.motion.as_ref().and_then(|m| m.max.feed)
    }

    /// The robot's own start and end speed, as before `SYNC` raised them.
    fn own_edges(&self, tracking: &Tracking) -> (f64, f64) {
        (
            tracking.saved_start.unwrap_or_else(|| self.cautious_edge()),
            tracking.saved_end.unwrap_or_else(|| self.cautious_edge()),
        )
    }

    /// Lines that give the robot its own start and end speed back. A move that meets a
    /// part is timed from the robot's acceleration too: where the app does not know it (a
    /// robot that cannot be asked, and nothing set it in this session), it is set to the
    /// cautious value here, the one the timing then counts with.
    fn own_edge_lines(&self, tracking: &Tracking, robot: &RobotState) -> Result<Vec<String>> {
        let (start, end) = self.own_edges(tracking);
        let back = MotionParams {
            accel: robot.motion.accel.is_none().then(|| self.accel_of(robot)),
            start_speed: Some(start),
            end_speed: Some(end),
            ..MotionParams::default()
        };
        self.dialect.set_motion_lines(self, &back, robot)
    }

    fn sync_on(
        &self,
        velocity: [f64; 3],
        at: Option<f64>,
        marked: bool,
        ctx: &EncodeCtx<'_>,
        state: &mut DeviceState,
    ) -> Result<Vec<Outgoing>> {
        let name = &self.base.info.name;
        // A moment still to come is a mistake: the clock is the one pictures are stamped with.
        if at.is_some_and(|t| t > ctx.now_s + FUTURE_SLACK_S) {
            return Err(Error::invalid(format!(
                "SYNC … AT {}: that moment has not come yet (the app's clock is at {})",
                fmt(at.unwrap_or_default()),
                fmt(round3(ctx.now_s))
            )));
        }
        let anchor_s = at.unwrap_or(ctx.now_s).min(ctx.now_s);
        let robot = state
            .robot
            .as_ref()
            .ok_or_else(|| Error::invalid("not a robot"))?;
        self.gate_home(robot, ctx.safety)?;
        if !robot.absolute {
            return Err(Error::invalid(format!(
                "{name} must use absolute coordinates (G90) to follow a conveyor"
            )));
        }
        if robot.position.is_none() || !robot.position_trusted {
            return Err(Error::invalid(format!(
                "where {name} is is not known: home it before it follows a conveyor"
            )));
        }
        let speed = norm(velocity);
        if let Some(max) = self.feed_max() {
            if speed > max {
                return Err(Error::invalid(format!(
                    "the belt speed {} mm/s is more than {name} can follow ({} mm/s)",
                    fmt(speed),
                    fmt(max)
                )));
            }
        }
        let previous = robot.tracking.clone();
        let tracking = match previous {
            // Following already: a new object, same robot motion.
            Some(old) => Tracking {
                velocity,
                anchor_s,
                anchor_given: at.is_some(),
                per_move: marked,
                // A change of form starts anew.
                fresh: old.fresh || old.per_move != marked,
                ..old
            },
            None => Tracking {
                velocity,
                anchor_s,
                anchor_given: at.is_some(),
                busy_until_s: ctx.now_s,
                feed: robot.motion.feed,
                last_velocity: [0.0; 3],
                last_target: None,
                per_move: marked,
                setup_lines: 0,
                queue: Vec::new(),
                written: None,
                fresh: true,
                saved_start: robot.motion.start_speed,
                saved_end: robot.motion.end_speed,
            },
        };
        let lines = if marked {
            // Only the marked moves meet the object, each with the robot's own speeding up
            // and slowing down: its start and end speed stay (or come back) as they were.
            self.own_edge_lines(&tracking, robot)?
        } else {
            self.constant_speed_lines(robot)?
        };
        let outs = self.prepare_all(&lines, robot, ctx)?;
        state.robot.as_mut().expect("checked above").tracking = Some(tracking);
        Ok(outs)
    }

    fn sync_off(&self, ctx: &EncodeCtx<'_>, state: &mut DeviceState) -> Result<Vec<Outgoing>> {
        let robot = state
            .robot
            .as_ref()
            .ok_or_else(|| Error::invalid("not a robot"))?;
        let Some(tracking) = robot.tracking.clone() else {
            return Err(Error::invalid(format!(
                "{} is not following a conveyor",
                self.base.info.name
            )));
        };
        let mut outs = Vec::new();
        // Still moving at the end of the last planned move: slow down in steps along the
        // way it goes, as the firmware itself would from its start/end speed.
        let moving = tracking.busy_until_s > self.ready_at(ctx, "G01 X0 Y0 Z0 F0");
        if moving && norm(tracking.last_velocity) > self.ramp_step(&tracking) {
            let from = Cursor {
                at: tracking
                    .last_target
                    .unwrap_or_else(|| self.position_of(robot)),
                start: tracking.busy_until_s,
                velocity: tracking.last_velocity,
            };
            // A stop that would leave the reach is not worth refusing SYNC OFF for: the
            // robot then stops where the last move ended.
            if let Ok(lines) = self.ramp(&from, [0.0; 3], &tracking, robot) {
                if let Ok(prepared) = self.prepare_legs(&lines, robot, ctx) {
                    outs.extend(prepared);
                }
            }
        }
        let (start, end) = self.own_edges(&tracking);
        let back = MotionParams {
            // The speed along the object becomes the robot's speed again (a robot whose
            // marked moves only met the object kept its own).
            feed: tracking.feed.filter(|_| !tracking.per_move),
            start_speed: Some(start),
            end_speed: Some(end),
            ..MotionParams::default()
        };
        let lines = self.dialect.set_motion_lines(self, &back, robot)?;
        outs.extend(self.prepare_all(&lines, robot, ctx)?);
        state.robot.as_mut().expect("checked above").tracking = None;
        Ok(outs)
    }

    fn cautious_edge(&self) -> f64 {
        self.base
            .info
            .motion
            .as_ref()
            .and_then(|m| m.cautious.start_speed)
            .unwrap_or(20.0)
    }

    /// Prepare plain lines as the robot is now.
    fn prepare_all(
        &self,
        lines: &[String],
        robot: &RobotState,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Vec<Outgoing>> {
        lines
            .iter()
            .map(|line| self.prepare(line, Some(robot), ctx.safety, ctx.options))
            .collect()
    }

    /// The robot position the app knows.
    fn position_of(&self, robot: &RobotState) -> [f64; 3] {
        robot.position.map_or([0.0; 3], |p| [p.x, p.y, p.z])
    }

    /// When a line written now reaches the robot: a serial link takes ten bit times per
    /// character.
    fn ready_at(&self, ctx: &EncodeCtx<'_>, line: &str) -> f64 {
        let wire = ctx.baud.filter(|b| *b > 0).map_or(0.0, |baud| {
            (line.len() as f64 + 2.0) * 10.0 / f64::from(baud)
        });
        ctx.now_s + wire
    }

    /// The speed step of a soft start or stop: the robot's own start/end speed before `SYNC`
    /// (the jump the firmware makes at the start of every move anyway).
    fn ramp_step(&self, tracking: &Tracking) -> f64 {
        tracking
            .saved_start
            .unwrap_or_else(|| self.cautious_edge())
            .max(RAMP_MIN_STEP)
    }

    fn accel_of(&self, robot: &RobotState) -> f64 {
        robot
            .motion
            .accel
            .or_else(|| {
                self.base
                    .info
                    .motion
                    .as_ref()
                    .and_then(|m| m.cautious.accel)
            })
            .unwrap_or(1000.0)
    }

    /// Steps of constant velocity from `from.velocity` to `to`, each a speed step apart, at
    /// the robot's acceleration. Robot coordinates, not tied to the object.
    fn ramp(
        &self,
        from: &Cursor,
        to: [f64; 3],
        tracking: &Tracking,
        robot: &RobotState,
    ) -> Result<Vec<Leg>> {
        let change = sub(to, from.velocity);
        let step = self.ramp_step(tracking);
        let steps = ((norm(change) / step).ceil() as usize).saturating_sub(1);
        let steps = steps.min(RAMP_MAX_STEPS);
        if steps == 0 {
            return Ok(Vec::new());
        }
        let each = norm(change) / (steps + 1) as f64;
        // Each step long enough that the firmware does not drop it.
        let slowest = self
            .quantize(norm(add(
                from.velocity,
                scale(change, 1.0 / (steps + 1) as f64),
            )))
            .max(1e-6);
        let seconds = (each / self.accel_of(robot)).max(1.5 * self.min_step() / slowest);
        let mut at = from.at;
        let mut legs = Vec::with_capacity(steps);
        for k in 1..=steps {
            let velocity = add(from.velocity, scale(change, k as f64 / (steps + 1) as f64));
            let speed = self.quantize(norm(velocity));
            if speed <= 0.0 {
                continue;
            }
            let length = speed * seconds;
            let dir = scale(velocity, 1.0 / norm(velocity));
            at = add(at, scale(dir, length));
            let (vs, ve) = self.edges(speed);
            let (took, _) = move_time(length, speed, self.accel_of(robot), vs, ve);
            legs.push(Leg {
                to: at.map(round3),
                feed: speed,
                seconds: took,
                end_velocity: velocity,
                wait: false,
                goal: None,
                extra: String::new(),
                own_ramps: false,
            });
        }
        Ok(legs)
    }

    /// A feed for the wire: whole numbers on a firmware that wants them, else 0.001.
    fn quantize(&self, feed: f64) -> f64 {
        if self.def.integer_motion {
            feed.round()
        } else {
            round3(feed)
        }
    }

    /// The start and end speed a move at `feed` really runs with.
    fn edges(&self, feed: f64) -> (f64, f64) {
        if self.dialect.edges_on_move_line() {
            // Written on every tracked move line, limited the way the firmware limits them.
            let margin = self.def.edge_speed_margin.unwrap_or(0.0);
            let edge = (feed.round() - margin).max(0.0).min(self.edge_max());
            (edge, edge)
        } else {
            // `SYNC` set them to the maximum (the robot may not have confirmed it yet).
            let edge = self.edge_max().min(feed);
            (edge, edge)
        }
    }

    /// Plan a straight move from `cursor` to the object point `goal` at `speed` along the
    /// object.
    fn leg_to(
        &self,
        cursor: &Cursor,
        goal: [f64; 3],
        speed: f64,
        tracking: &Tracking,
        robot: &RobotState,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Option<Leg>> {
        let v = tracking.velocity;
        let here = sub(cursor.at, scale(v, cursor.start - tracking.anchor_s));
        let along = sub(goal, here);
        let length = norm(along);
        if length < TINY_MM {
            return Ok(None);
        }
        let ideal = length / speed;
        let feed = self
            .quantize(norm(add(along, scale(v, ideal))) / ideal)
            .max(if self.def.integer_motion { 1.0 } else { 0.001 });
        self.check_feed(feed, ctx)?;
        let (vs, ve) = self.edges(feed);
        let accel = self.accel_of(robot);
        // The duration decides how far the belt goes, and that the length: settle both.
        // Newton from the ideal duration: the rounded feed moves the answer only a little,
        // and a plain iteration diverges where the robot goes slower than the belt.
        let took = |t: f64| move_time(norm(add(along, scale(v, t))), feed, accel, vs, ve).0;
        let mut seconds = ideal;
        let mut settled = false;
        for _ in 0..60 {
            let miss = took(seconds) - seconds;
            if miss.abs() < 1e-10 {
                settled = true;
                break;
            }
            let h = (seconds * 1e-6).max(1e-9);
            let slope = (took(seconds + h) - took(seconds - h)) / (2.0 * h) - 1.0;
            if slope.abs() < 1e-9 {
                break;
            }
            seconds = (seconds - miss / slope).max(seconds * 0.5);
        }
        // Where it does not settle (the rounded feed leaves no answer close by), the move
        // keeps the length planned for the ideal duration and takes what the robot needs for
        // it at the rounded feed: a few micrometres off, and the next move starts on time.
        // The other meeting time a straight move may have is not the one meant here.
        let near = (seconds - ideal).abs() <= 0.25 * ideal + 0.002;
        let (travel, seconds) = if settled && near && seconds > 0.0 {
            (add(along, scale(v, seconds)), seconds)
        } else {
            let travel = add(along, scale(v, ideal));
            (travel, move_time(norm(travel), feed, accel, vs, ve).0)
        };
        if !seconds.is_finite() || seconds <= 0.0 {
            return Err(Error::invalid(format!(
                "{} cannot follow the object at F{}",
                self.base.info.name,
                fmt(speed)
            )));
        }
        let end_speed = move_time(norm(travel), feed, accel, vs, ve).1;
        let to = add(cursor.at, travel).map(round3);
        let dir = scale(travel, 1.0 / norm(travel).max(1e-12));
        Ok(self.short_as_wait(
            cursor.at,
            Leg {
                to,
                feed,
                seconds,
                end_velocity: scale(dir, end_speed),
                wait: false,
                goal: Some((goal, speed)),
                extra: String::new(),
                own_ramps: false,
            },
        ))
    }

    /// A move shorter than the firmware's smallest step would be dropped and take no time:
    /// the robot waits as long where it is instead. `None` when even that is under 1 ms.
    fn short_as_wait(&self, from: [f64; 3], leg: Leg) -> Option<Leg> {
        let length = norm(sub(leg.to, from));
        if length >= 1.2 * self.min_step() {
            return Some(leg);
        }
        let millis = (leg.seconds * 1000.0).round();
        (millis >= 1.0).then_some(Leg {
            to: from,
            feed: 0.0,
            seconds: millis / 1000.0,
            end_velocity: [0.0; 3],
            wait: true,
            goal: leg.goal,
            extra: String::new(),
            own_ramps: false,
        })
    }

    fn check_feed(&self, feed: f64, ctx: &EncodeCtx<'_>) -> Result<()> {
        let name = &self.base.info.name;
        if let Some(max) = self.feed_max() {
            if feed > max {
                return Err(Error::invalid(format!(
                    "following the conveyor here needs {} mm/s, more than {name} can do ({} mm/s): slow the move down",
                    fmt(feed),
                    fmt(max)
                )));
            }
        }
        if let Some(cap) = ctx.safety.speed_cap() {
            if feed > cap {
                return Err(Error::invalid(format!(
                    "following the conveyor here needs {} mm/s and the speed limit is {} mm/s: turn the speed limit off or slow the move down",
                    fmt(feed),
                    fmt(cap)
                )));
            }
        }
        Ok(())
    }

    /// The wire line of a planned move.
    fn leg_line(&self, leg: &Leg, robot: &RobotState) -> Result<String> {
        if leg.wait {
            return Ok(format!("G04 P{}", fmt(leg.seconds * 1000.0)));
        }
        let coords = format!(
            "X{} Y{} Z{}{}",
            fmt(leg.to[0]),
            fmt(leg.to[1]),
            fmt(leg.to[2]),
            leg.extra
        );
        let edges =
            (self.dialect.edges_on_move_line() && !leg.own_ramps).then_some(self.edge_max());
        let motion = MotionParams {
            feed: Some(leg.feed),
            start_speed: edges,
            end_speed: edges,
            ..MotionParams::default()
        };
        let lines = self.dialect.move_lines(self, &coords, &motion, robot)?;
        match lines.as_slice() {
            [line] => Ok(line.clone()),
            _ => Err(Error::invalid(format!(
                "a move of {} does not fit on one line",
                self.base.info.name
            ))),
        }
    }

    /// Prepare planned moves one after the other: each one is checked from where the one
    /// before it ends.
    fn prepare_legs(
        &self,
        legs: &[Leg],
        robot: &RobotState,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Vec<Outgoing>> {
        let mut at = robot.clone();
        let mut outs = Vec::with_capacity(legs.len());
        for leg in legs {
            let line = self.leg_line(leg, &at)?;
            let mut out = self.prepare(&line, Some(&at), ctx.safety, ctx.options)?;
            out.timeout_ms = self.base.motion_timeout(ctx.safety, Some(leg.seconds));
            outs.push(out);
            let mut position = at.position.unwrap_or_default();
            position.x = leg.to[0];
            position.y = leg.to[1];
            position.z = leg.to[2];
            at.position = Some(position);
            at.position_trusted = true;
            if !leg.wait {
                at.motion.feed = Some(leg.feed);
            }
        }
        Ok(outs)
    }

    /// Remember planned moves until they are written (see [`Robot::write_leg`]). Moves left
    /// from an earlier line never went out (their group was cancelled): forget them.
    fn queue_legs(tracking: &mut Tracking, legs: &[Leg], outs: &[Outgoing]) {
        tracking.queue.clear();
        tracking.setup_lines = 0;
        for (leg, out) in legs.iter().zip(outs) {
            tracking.queue.push(TrackedLeg {
                line: out.line.clone(),
                goal: leg.goal,
                to: leg.to,
                seconds: leg.seconds,
                end_velocity: leg.end_velocity,
                extra: leg.extra.clone(),
            });
        }
    }

    /// A line goes on the wire now. A planned move is planned again from where and when the
    /// move before it really ends (a late reply, a slow link); anything else stops the robot.
    pub(super) fn write_leg(
        &self,
        state: &mut DeviceState,
        out: &mut Outgoing,
        ctx: &EncodeCtx<'_>,
    ) {
        let Some(before) = ctx.state.robot.as_ref() else {
            return;
        };
        let Some(tracking) = state.robot.as_mut().and_then(|r| r.tracking.as_mut()) else {
            return;
        };
        if tracking.queue.first().map(|leg| leg.line.as_str()) != Some(out.line.as_str()) {
            if tracking.setup_lines > 0 {
                // A line that sets the robot up for the planned move behind it.
                tracking.setup_lines -= 1;
                return;
            }
            // Not a planned move: the firmware finishes its move first, then runs it.
            tracking.queue.clear();
            if let Some(end) = tracking.written.as_mut() {
                end.velocity = [0.0; 3];
            }
            return;
        }
        let leg = tracking.queue.remove(0);
        let last = tracking.written.unwrap_or(WrittenEnd {
            at: self.position_of(before),
            until_s: ctx.now_s,
            velocity: [0.0; 3],
        });
        let start = self.ready_at(ctx, &out.line).max(last.until_s);
        let idle = start > last.until_s + 1e-9;
        let cursor = Cursor {
            at: last.at,
            start,
            velocity: if idle { [0.0; 3] } else { last.velocity },
        };
        let mut end = (leg.to, leg.seconds, leg.end_velocity);
        if let (Some((goal, speed)), Some(plan)) = (leg.goal, before.tracking.as_ref()) {
            let again = if plan.per_move {
                self.meeting_leg(&cursor, goal, speed, plan, before, ctx)
            } else {
                self.leg_to(&cursor, goal, speed, plan, before, ctx)
            };
            let again = again.ok().flatten();
            if let Some(mut again) = again {
                if !again.wait {
                    again.extra = leg.extra.clone();
                }
                let mut from = before.clone();
                let mut position = from.position.unwrap_or_default();
                [position.x, position.y, position.z] = cursor.at;
                from.position = Some(position);
                // Checked like every planned move; if it fails, the admitted line goes.
                if let Ok(mut outs) = self.prepare_legs(std::slice::from_ref(&again), &from, ctx) {
                    if let Some(prepared) = outs.pop() {
                        *out = prepared;
                        end = (again.to, again.seconds, again.end_velocity);
                    }
                }
            }
        }
        let written = WrittenEnd {
            at: end.0,
            until_s: start + end.1,
            velocity: end.2,
        };
        tracking.written = Some(written);
        if tracking.queue.is_empty() {
            tracking.busy_until_s = written.until_s;
            tracking.last_target = Some(written.at);
            tracking.last_velocity = written.velocity;
        }
    }

    /// One ordinary move from `cursor` that ends on the object point `goal` when the robot
    /// gets there, at the robot's speed `feed`, speeding up and slowing down by itself.
    fn meeting_leg(
        &self,
        cursor: &Cursor,
        goal: [f64; 3],
        feed: f64,
        tracking: &Tracking,
        robot: &RobotState,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Option<Leg>> {
        let v = tracking.velocity;
        let here = sub(cursor.at, scale(v, cursor.start - tracking.anchor_s));
        let along = sub(goal, here);
        let feed = self
            .quantize(feed)
            .max(if self.def.integer_motion { 1.0 } else { 0.001 });
        self.check_feed(feed, ctx)?;
        let (vs, ve) = self.own_edges(tracking);
        let accel = self.accel_of(robot);
        // The longer the move takes, the further the object has gone: the duration `t` at
        // which the move to where the object is then takes exactly `t`.
        let late = |t: f64| move_time(norm(add(along, scale(v, t))), feed, accel, vs, ve).0 - t;
        let mut low = 0.0f64;
        let mut high = late(0.0).max(0.001);
        while late(high) > 0.0 {
            low = high;
            high *= 2.0;
            if high > 60.0 {
                return Err(Error::invalid(format!(
                    "{} cannot catch the part at F{}: the belt carries it away faster. Give the move a higher speed.",
                    self.base.info.name,
                    fmt(feed)
                )));
            }
        }
        for _ in 0..80 {
            let middle = 0.5 * (low + high);
            if late(middle) > 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        let seconds = high;
        let travel = add(along, scale(v, seconds));
        if norm(travel) < TINY_MM {
            return Ok(None);
        }
        Ok(Some(Leg {
            to: add(cursor.at, travel).map(round3),
            feed,
            seconds,
            // It slows down to its end speed and stops.
            end_velocity: [0.0; 3],
            wait: false,
            goal: Some((goal, feed)),
            extra: String::new(),
            own_ramps: true,
        }))
    }

    /// `G04 P<ms> SYNC`: one ordinary move along the belt, as far as the belt goes in that
    /// time, at the belt's speed. `None` when the belt stands still or the time is none.
    fn riding_leg(
        &self,
        cursor: &Cursor,
        parsed: &Parsed,
        tracking: &Tracking,
        robot: &RobotState,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Option<Leg>> {
        let belt = norm(tracking.velocity);
        let Some(millis) = parsed.value('P').filter(|p| *p > 0.0 && belt > 0.0) else {
            return Ok(None);
        };
        let feed = self
            .quantize(belt)
            .max(if self.def.integer_motion { 1.0 } else { 0.001 });
        self.check_feed(feed, ctx)?;
        let travel = scale(tracking.velocity, millis / 1000.0);
        let (vs, ve) = self.own_edges(tracking);
        let seconds = move_time(norm(travel), feed, self.accel_of(robot), vs, ve).0;
        Ok(self.short_as_wait(
            cursor.at,
            Leg {
                to: add(cursor.at, travel).map(round3),
                feed,
                seconds,
                end_velocity: [0.0; 3],
                wait: false,
                goal: None,
                extra: String::new(),
                own_ramps: true,
            },
        ))
    }

    /// A move with `SYNC` at its end (the older form): one ordinary move to where the
    /// object will be when the robot gets there. `switched`: until now every move followed
    /// the object, so the robot's own start and end speed come back first.
    fn meeting_line(
        &self,
        line: &str,
        switched: bool,
        ctx: &EncodeCtx<'_>,
        state: &mut DeviceState,
    ) -> Result<Vec<Outgoing>> {
        let name = self.base.info.name.clone();
        let robot = state.robot.clone().expect("following implies a robot");
        let mut tracking = robot.tracking.clone().expect("checked by the caller");
        let plan = self.base.plan(line)?;
        let parsed = &plan.parsed;
        let effect = plan.entry.and_then(|e| e.effect);
        let curve = matches!(parsed.head.as_str(), "G2" | "G3") || effect == Some(Fx::Arc);
        if curve {
            return Err(Error::invalid(format!(
                "{} (a curve) cannot end in SYNC: only a straight move (G01) meets a part. To draw on a moving part, use SYNC (vx, vy, vz) … SYNC OFF without the word at the end of the moves.",
                parsed.head
            )));
        }
        let mut outs = Vec::new();
        if switched {
            let lines = self.own_edge_lines(&tracking, &robot)?;
            outs.extend(self.prepare_all(&lines, &robot, ctx)?);
        } else {
            // Its own speeds as the robot has them now (a program may have changed them).
            tracking.saved_start = robot.motion.start_speed.or(tracking.saved_start);
            tracking.saved_end = robot.motion.end_speed.or(tracking.saved_end);
        }
        let setup = outs.len() as u8;
        let start_at = self.ready_at(ctx, line).max(tracking.busy_until_s);
        let cursor = Cursor {
            at: tracking
                .last_target
                .unwrap_or_else(|| self.position_of(&robot)),
            start: start_at,
            velocity: [0.0; 3],
        };
        let has_point = ['X', 'Y', 'Z'].into_iter().any(|l| parsed.has(l));
        let leg = if parsed.head == "G4" {
            // A marked wait: the robot rides along with the belt for that long.
            self.riding_leg(&cursor, parsed, &tracking, &robot, ctx)?
        } else if effect == Some(Fx::Move) && has_point {
            None
        } else {
            // Nothing that goes to a place on the object: it runs as it says.
            outs.extend(self.still_line(line, ctx, state)?);
            return Ok(outs);
        };
        if let Some(leg) = leg {
            let legs = [leg];
            let prepared = self.prepare_legs(&legs, &robot, ctx)?;
            Self::queue_legs(&mut tracking, &legs, &prepared);
            tracking.setup_lines = setup;
            outs.extend(prepared);
            tracking.busy_until_s = cursor.start + legs[0].seconds;
            tracking.last_velocity = [0.0; 3];
            tracking.last_target = Some(legs[0].to);
            tracking.fresh = false;
            state.robot.as_mut().expect("robot").tracking = Some(tracking);
            return Ok(outs);
        }
        if parsed.head == "G4" {
            // A belt that stands still, or no time: an ordinary wait.
            outs.extend(self.still_line(line, ctx, state)?);
            return Ok(outs);
        }
        if !robot.absolute {
            return Err(Error::invalid(format!(
                "{name} must use absolute coordinates (G90) for a move ending in SYNC"
            )));
        }
        Self::check_words(parsed)?;
        for letter in ['V', 'S', 'E', 'A', 'J'] {
            if parsed.has(letter) {
                return Err(Error::invalid(format!(
                    "a {letter} word is not possible on a move ending in SYNC: set it on a line of its own before the move"
                )));
            }
        }
        let feed = parsed
            .value('F')
            .or(robot.motion.feed)
            .or(tracking.feed)
            .ok_or_else(|| {
                Error::invalid("give the speed with F (mm/s) on the first move ending in SYNC")
            })?;
        if feed <= 0.0 {
            return Err(Error::invalid("F must be above 0"));
        }
        // The angle of the tool goes out as written.
        let extra: String = ['W', 'U']
            .into_iter()
            .filter_map(|letter| Some(format!(" {letter}{}", fmt(parsed.value(letter)?))))
            .collect();
        let here = sub(
            cursor.at,
            scale(tracking.velocity, cursor.start - tracking.anchor_s),
        );
        let goal = [
            parsed.value('X').unwrap_or(here[0]),
            parsed.value('Y').unwrap_or(here[1]),
            parsed.value('Z').unwrap_or(here[2]),
        ];
        let Some(mut leg) = self.meeting_leg(&cursor, goal, feed, &tracking, &robot, ctx)? else {
            // Already there: only the speed is set (and the tool turned).
            tracking.fresh = false;
            state.robot.as_mut().expect("robot").tracking = Some(tracking);
            let only = format!("G01{extra} F{}", self.number(feed));
            outs.push(self.prepare(&only, Some(&robot), ctx.safety, ctx.options)?);
            return Ok(outs);
        };
        leg.extra = extra;
        let legs = [leg];
        let prepared = self.prepare_legs(&legs, &robot, ctx)?;
        Self::queue_legs(&mut tracking, &legs, &prepared);
        tracking.setup_lines = setup;
        outs.extend(prepared);
        tracking.busy_until_s = cursor.start + legs[0].seconds;
        tracking.last_velocity = [0.0; 3];
        tracking.last_target = Some(legs[0].to);
        tracking.fresh = false;
        state.robot.as_mut().expect("robot").tracking = Some(tracking);
        Ok(outs)
    }

    /// A line while the robot follows a conveyor.
    fn tracked_line(
        &self,
        line: &str,
        ctx: &EncodeCtx<'_>,
        state: &mut DeviceState,
    ) -> Result<Vec<Outgoing>> {
        let name = self.base.info.name.clone();
        let robot = state.robot.clone().expect("following implies a robot");
        let mut tracking = robot.tracking.clone().expect("checked by the caller");
        let plan = self.base.plan(line)?;
        let parsed = &plan.parsed;
        let effect = plan.entry.and_then(|e| e.effect);
        let not_now = |what: &str| {
            Err(Error::invalid(format!(
                "{what} is not possible while {name} follows a conveyor: send SYNC OFF first"
            )))
        };
        match (parsed.head.as_str(), effect) {
            (_, Some(Fx::Home)) => {
                // Homing ends the following; Home sets the motion up again.
                let out = self.prepare_raw(line, ctx)?;
                state.robot.as_mut().expect("robot").tracking = None;
                return Ok(vec![out]);
            }
            (_, Some(Fx::Relative)) => return not_now("relative coordinates (G91)"),
            (_, Some(Fx::Joint)) => return not_now("a joint move"),
            ("G4", _) => return self.tracked_dwell(line, parsed, ctx, state),
            ("G2" | "G3", _) => {}
            (_, Some(Fx::Arc)) => return not_now(&format!("{} (a curve)", parsed.head)),
            (_, Some(Fx::Move)) => {}
            _ if parsed.head.starts_with('G') && has_axis_word(parsed) => {
                return not_now(&format!("{} with coordinates", parsed.head));
            }
            _ => {
                // Anything else goes out as it is. The robot stops while it runs (the
                // firmware waits for the move to end before an M code).
                let out = self.prepare_raw(line, ctx)?;
                let t = state
                    .robot
                    .as_mut()
                    .and_then(|r| r.tracking.as_mut())
                    .expect("following");
                t.last_velocity = [0.0; 3];
                return Ok(vec![out]);
            }
        }
        Self::check_words(parsed)?;
        if let Some(feed) = parsed.value('F') {
            if feed <= 0.0 {
                return Err(Error::invalid("F must be above 0"));
            }
            tracking.feed = Some(feed);
        }
        let arc = matches!(parsed.head.as_str(), "G2" | "G3");
        for letter in ['V', 'S', 'E', 'A', 'J'] {
            // On an arc, J is the centre.
            if parsed.has(letter) && !(arc && letter == 'J') {
                return not_now(&format!("a {letter} word on a move"));
            }
        }
        // The angle of the tool goes out as written: the robot turns it while the arm moves.
        let extra: String = ['W', 'U']
            .into_iter()
            .filter_map(|letter| Some(format!(" {letter}{}", fmt(parsed.value(letter)?))))
            .collect();
        let has_point = ['X', 'Y', 'Z', 'I'].into_iter().any(|l| parsed.has(l));
        if !has_point && !extra.is_empty() {
            // Only the tool turns: nothing to follow.
            return Ok(vec![self.prepare_raw(line, ctx)?]);
        }
        if !has_axis_word(parsed) {
            // Only the speed: remembered as the speed along the object.
            state.robot.as_mut().expect("robot").tracking = Some(tracking);
            return Ok(vec![self.prepare_raw(line, ctx)?]);
        }
        let speed = tracking.feed.ok_or_else(|| {
            Error::invalid(
                "give the speed along the object with F (mm/s) on the first move after SYNC",
            )
        })?;
        let start_at = self.ready_at(ctx, line).max(tracking.busy_until_s);
        let idle = start_at > tracking.busy_until_s + 1e-9;
        let mut cursor = Cursor {
            at: tracking
                .last_target
                .unwrap_or_else(|| self.position_of(&robot)),
            start: start_at,
            velocity: if idle {
                [0.0; 3]
            } else {
                tracking.last_velocity
            },
        };
        let here = sub(
            cursor.at,
            scale(tracking.velocity, cursor.start - tracking.anchor_s),
        );
        let goal = [
            parsed.value('X').unwrap_or(here[0]),
            parsed.value('Y').unwrap_or(here[1]),
            parsed.value('Z').unwrap_or(here[2]),
        ];
        let points = if arc {
            self.arc_points(parsed, here, goal)?
        } else {
            vec![goal]
        };

        let mut legs = Vec::new();
        if tracking.fresh {
            // The first move after SYNC: speed up in steps towards the velocity it needs.
            if let Some(first) = self.leg_to(&cursor, points[0], speed, &tracking, &robot, ctx)? {
                let target = scale(sub(first.to, cursor.at), 1.0 / first.seconds.max(1e-9));
                for leg in self.ramp(&cursor, target, &tracking, &robot)? {
                    cursor = Cursor {
                        at: leg.to,
                        start: cursor.start + leg.seconds,
                        velocity: leg.end_velocity,
                    };
                    legs.push(leg);
                }
            }
        }
        for point in points {
            if let Some(leg) = self.leg_to(&cursor, point, speed, &tracking, &robot, ctx)? {
                cursor = Cursor {
                    at: leg.to,
                    start: cursor.start + leg.seconds,
                    velocity: leg.end_velocity,
                };
                legs.push(leg);
            }
        }
        if legs.is_empty() {
            // Already there: only the speed is set (and the tool turned).
            state.robot.as_mut().expect("robot").tracking = Some(tracking);
            let feed = format!("G01{extra} F{}", self.number(speed));
            return Ok(vec![self.prepare(
                &feed,
                Some(&robot),
                ctx.safety,
                ctx.options,
            )?]);
        }
        let mut turned = extra.is_empty();
        for leg in legs.iter_mut().filter(|leg| !leg.wait) {
            leg.extra = extra.clone();
            turned = true;
        }
        let mut outs = self.prepare_legs(&legs, &robot, ctx)?;
        Self::queue_legs(&mut tracking, &legs, &outs);
        if !turned {
            // Every piece was too short to send: the tool still turns.
            let turn = format!("G01{extra}");
            outs.push(self.prepare(&turn, Some(&robot), ctx.safety, ctx.options)?);
        }
        tracking.busy_until_s = cursor.start;
        tracking.last_velocity = cursor.velocity;
        tracking.last_target = Some(cursor.at);
        tracking.fresh = false;
        state.robot.as_mut().expect("robot").tracking = Some(tracking);
        Ok(outs)
    }

    /// `G04 P<ms>` while following: the tool stays over the same point of the object.
    fn tracked_dwell(
        &self,
        line: &str,
        parsed: &Parsed,
        ctx: &EncodeCtx<'_>,
        state: &mut DeviceState,
    ) -> Result<Vec<Outgoing>> {
        let robot = state.robot.clone().expect("robot");
        let mut tracking = robot.tracking.clone().expect("following");
        let millis = parsed.value('P').filter(|p| *p >= 0.0);
        let belt = norm(tracking.velocity);
        let (Some(millis), true) = (millis, belt > 0.0) else {
            return Ok(vec![self.prepare_raw(line, ctx)?]);
        };
        let start_at = self.ready_at(ctx, line).max(tracking.busy_until_s);
        let idle = start_at > tracking.busy_until_s + 1e-9;
        let at = tracking
            .last_target
            .unwrap_or_else(|| self.position_of(&robot));
        let feed = self
            .quantize(belt)
            .max(if self.def.integer_motion { 1.0 } else { 0.001 });
        self.check_feed(feed, ctx)?;
        let seconds = millis / 1000.0;
        let mut cursor = Cursor {
            at,
            start: start_at,
            velocity: if idle {
                [0.0; 3]
            } else {
                tracking.last_velocity
            },
        };
        let mut legs = Vec::new();
        // Until the dwell ends the tool moves with the belt, from the start: speeding up in
        // steps would leave the point it should stay over.
        let end = start_at + seconds;
        let left = (end - cursor.start).max(0.0);
        if left * belt > TINY_MM {
            let to = add(cursor.at, scale(tracking.velocity, left)).map(round3);
            let leg = self.short_as_wait(
                cursor.at,
                Leg {
                    to,
                    feed,
                    seconds: left,
                    end_velocity: tracking.velocity,
                    wait: false,
                    goal: None,
                    extra: String::new(),
                    own_ramps: false,
                },
            );
            if let Some(leg) = leg {
                cursor = Cursor {
                    at: leg.to,
                    start: cursor.start + leg.seconds,
                    velocity: leg.end_velocity,
                };
                legs.push(leg);
            }
        }
        if legs.is_empty() {
            return Ok(vec![self.prepare_raw(line, ctx)?]);
        }
        let outs = self.prepare_legs(&legs, &robot, ctx)?;
        Self::queue_legs(&mut tracking, &legs, &outs);
        tracking.busy_until_s = cursor.start;
        tracking.last_velocity = cursor.velocity;
        tracking.last_target = Some(cursor.at);
        tracking.fresh = false;
        state.robot.as_mut().expect("robot").tracking = Some(tracking);
        Ok(outs)
    }

    /// Points along an arc on the object, from `from` to `to` around the centre `I`/`J` away
    /// from the start, in the direction this firmware turns for `G2`/`G3`. Z goes evenly
    /// from the start height to the end height.
    pub(super) fn arc_points(
        &self,
        parsed: &Parsed,
        from: [f64; 3],
        to: [f64; 3],
    ) -> Result<Vec<[f64; 3]>> {
        let (Some(i), Some(j)) = (parsed.value('I'), parsed.value('J')) else {
            return Err(Error::invalid(format!(
                "{} needs the centre of the arc as I and J",
                parsed.head
            )));
        };
        let center = [from[0] + i, from[1] + j];
        let radius = i.hypot(j);
        if radius < TINY_MM {
            return Err(Error::invalid("the arc has no radius"));
        }
        let a0 = (from[1] - center[1]).atan2(from[0] - center[0]);
        let a1 = (to[1] - center[1]).atan2(to[0] - center[0]);
        let g2 = parsed.head == "G2";
        let counter_clockwise = g2 == self.dialect.g2_counter_clockwise();
        let same = (from[0] - to[0]).hypot(from[1] - to[1]) < 1e-6;
        let tau = std::f64::consts::TAU;
        let turn = if same {
            tau
        } else if counter_clockwise {
            (a1 - a0).rem_euclid(tau)
        } else {
            (a0 - a1).rem_euclid(tau)
        };
        let sweep = if counter_clockwise { turn } else { -turn };
        let pieces = ((radius * turn / ARC_SEGMENT_MM).ceil() as usize).clamp(2, ARC_MAX_SEGMENTS);
        let end_radius = (to[0] - center[0]).hypot(to[1] - center[1]);
        if (end_radius - radius).abs() > 0.05 * radius.max(1.0) {
            return Err(Error::invalid(format!(
                "the end of the {} arc is not on its circle",
                parsed.head
            )));
        }
        let points = (1..=pieces)
            .map(|k| {
                let f = k as f64 / pieces as f64;
                if k == pieces {
                    return [to[0], to[1], to[2]];
                }
                let a = a0 + sweep * f;
                [
                    center[0] + radius * a.cos(),
                    center[1] + radius * a.sin(),
                    from[2] + (to[2] - from[2]) * f,
                ]
            })
            .collect();
        Ok(points)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_lines_are_read() {
        assert_eq!(
            parse_sync("SYNC (0, 120, 0)").unwrap().unwrap(),
            Sync::On([0.0, 120.0, 0.0], None, false)
        );
        assert_eq!(
            parse_sync("sync (10 0 0)").unwrap().unwrap(),
            Sync::On([10.0, 0.0, 0.0], None, false)
        );
        assert_eq!(
            parse_sync("SYNC (0, 30, 0) AT 12.25").unwrap().unwrap(),
            Sync::On([0.0, 30.0, 0.0], Some(12.25), false)
        );
        assert_eq!(
            parse_sync("SYNC (0 30 0) at -1").unwrap().unwrap(),
            Sync::On([0.0, 30.0, 0.0], Some(-1.0), false)
        );
        assert!(parse_sync("SYNC (0, 30, 0) AT").unwrap().is_err());
        assert!(parse_sync("SYNC (0, 30, 0) NOW").unwrap().is_err());
        assert_eq!(parse_sync("SYNC OFF").unwrap().unwrap(), Sync::Off);
        assert_eq!(
            parse_sync("SYNC (0, 200, 0) marked").unwrap().unwrap(),
            Sync::On([0.0, 200.0, 0.0], None, true)
        );
        let Sync::On(v, _, _) = parse_sync("SYNC (100, 90)").unwrap().unwrap() else {
            panic!()
        };
        assert!(v[0].abs() < 1e-9 && (v[1] - 100.0).abs() < 1e-9);
        assert!(parse_sync("SYNC").unwrap().is_err());
        assert!(parse_sync("SYNC (1, 2, x)").unwrap().is_err());
        assert!(parse_sync("SYNCHRO 5").is_none());
        assert!(parse_sync("G01 X10").is_none());
    }

    #[test]
    fn move_time_matches_a_trapezoid() {
        // 100 mm at 100 mm/s, 1000 mm/s², from and to rest: 0.1 s ramps + 0.9 s.
        let (t, end) = move_time(100.0, 100.0, 1000.0, 0.0, 0.0);
        assert!((t - 1.1).abs() < 1e-9 && end == 0.0);
        // A start/end speed at the feed: constant speed.
        let (t, end) = move_time(10.0, 100.0, 1000.0, 800.0, 800.0);
        assert!((t - 0.1).abs() < 1e-12 && (end - 100.0).abs() < 1e-12);
    }
}
