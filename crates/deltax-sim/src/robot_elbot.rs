//! Elbot, the six-axis arm (ELBOT-V1).
//!
//! Source: `docs/reference/devices/robot-elbot.md` only. Everything that page leaves open is
//! marked `ASSUMPTION` here and listed in `ASSUMPTIONS.md` (section "Elbot"). The joint buffer
//! (`EBUF:`, `G120`, `src/ebuf.rs`) and the ARC controller (`ARC:`, `robot_elbot/arc.rs`) are
//! not on the page: they follow the arm's firmware.
//!
//! Model: text commands (and `M463`) are answered at once; `G`/`M` lines go into a FIFO and
//! run one at a time, each answered when it completes. The arm is a chain of six joints: a
//! linear move is solved along its path, so a target the arm cannot reach, or a path it
//! cannot follow, is refused before anything moves.
//!
//! ASSUMPTION: every link is the arm's USB port, so its unsolicited lines go to all of them.

use crate::arm::{self, Pose};
use crate::device::{secs_to_micros, Device, LinkId, Micros, Outbox, MS};
use crate::ebuf::{self, ExecBuffer, Handled};

mod arc;
mod io;
use crate::motion::Profile;
use crate::parse::{fixed, int_in, parse_gline, GLine};
use deltax_contract::{Error, Result};
use serde_json::json;
use std::collections::VecDeque;
use std::f64::consts::TAU;

// ASSUMPTION: the queue depth is not stated; 50 lines, and a line that does not fit is
// answered `Unknown:Queue full!`.
const QUEUE_DEPTH: usize = 50;
/// Page §2: longer lines are dropped with a reply.
const MAX_LINE: usize = 255;
/// Page §4: a move shorter than this is not made.
const MIN_MOVE: f64 = 0.2;
/// Page §4: the firmware's motion value limits.
const MAX_F: f64 = 4000.0;
const MAX_A: f64 = 60_000.0;
const MAX_J: f64 = 6_000_000.0;
// ASSUMPTION: a linear path is checked every 5 mm (or 2° of turn); a joint that would
// jump more than 15° between two checks makes the path discontinuous.
const PATH_STEP_MM: f64 = 5.0;
const PATH_STEP_DEG: f64 = 2.0;
const MAX_JOINT_JUMP: f64 = 15.0;
// ASSUMPTION: within 5° of a straight wrist, joints 4 and 6 may swing as far as they need.
const WRIST_STRAIGHT: f64 = 5.0;
// ASSUMPTION: no joint turns faster than 180°/s, whatever F says.
const MAX_JOINT_SPEED: f64 = 180.0;
// ASSUMPTION: clearing a drive fault (`M208`) takes 1 s.
const FAULT_RESET_TIME: Micros = 1_000 * MS;
// ASSUMPTION: `Emergency:Reset` restarts after 100 ms and boots for 1.5 s; lines sent
// meanwhile are lost; the robot then says `Init Success!`.
const RESET_DELAY: Micros = 100 * MS;
const BOOT_TIME: Micros = 1_500 * MS;
/// Page §4: a jog stops 350 ms after the last heartbeat.
const JOG_DEADMAN: Micros = 350 * MS;
/// Page §4: the fastest jog.
const JOG_MAX_FEED: f64 = 300.0;
const JOG_MAX_TURN: f64 = 120.0;
/// The farthest tool tip a jog takes (`I J K`), mm.
const JOG_MAX_TCP_MM: f64 = 2500.0;
// ASSUMPTION: the jog moves the arm every 10 ms.
const JOG_TICK: Micros = 10 * MS;

/// `F A J S E` of one motion group.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Motion {
    f: f64,
    a: f64,
    j: f64,
    s: f64,
    e: f64,
}

/// Page §4: the power-on values.
const MOVE_DEFAULT: Motion = Motion {
    f: 100.0,
    a: 100.0,
    j: 5000.0,
    s: 0.0,
    e: 0.0,
};
/// Page §4: `G28`'s own profile, in joint degrees.
// ASSUMPTION: the page names the command, not the values; 8°/s, 100°/s², 5000°/s³.
const HOME_DEFAULT: Motion = Motion {
    f: 8.0,
    a: 100.0,
    j: 5000.0,
    s: 0.0,
    e: 0.0,
};

#[derive(Clone, Debug, PartialEq)]
struct Settings {
    motion: Motion,
    home: Motion,
    origins: [i64; 6],
    ack: String,
}

impl Settings {
    fn factory() -> Settings {
        Settings {
            motion: MOVE_DEFAULT,
            home: HOME_DEFAULT,
            origins: [0; 6],
            ack: "Ok".to_string(),
        }
    }
}

/// A motion: joint angles sampled along it, run on one trapezoid.
#[derive(Clone, Debug, PartialEq)]
struct Path {
    /// Joint angles at evenly spaced points of the path, first and last included.
    samples: Vec<[f64; 6]>,
    profile: Profile,
}

impl Path {
    /// Joint angles are linear in path distance between samples. Bound the peak
    /// speed there by the cruise speed and both ramps (v² = v0² + 2 a s).
    /// Check even the first interval and a straight wrist where J4/J6 can swing.
    fn speed_error(&self, limits: &[f64; 6]) -> Option<String> {
        let p = &self.profile;
        let count = self.samples.len().checked_sub(1)?;
        if count == 0 || p.dist <= 0.0 {
            return None;
        }
        let step = p.dist / count as f64;
        for (i, pair) in self.samples.windows(2).enumerate() {
            let accelerating = (p.vs * p.vs + 2.0 * p.a * step * (i + 1) as f64).sqrt();
            let braking = (p.ve * p.ve + 2.0 * p.a * step * (count - i) as f64).sqrt();
            let peak = p.vp.min(accelerating).min(braking);
            for (axis, &limit) in limits.iter().enumerate() {
                let speed = (pair[1][axis] - pair[0][axis]).abs() * peak / step;
                if speed > limit + 1e-6 {
                    return Some(format!(
                        "Unknown:Estimated J{} speed {speed:.2} deg/s exceeds {limit:.2} deg/s near {:.2}% of the move",
                        axis + 1,
                        100.0 * i as f64 / count as f64,
                    ));
                }
            }
        }
        None
    }

    fn joints_at(&self, seconds: f64) -> [f64; 6] {
        let last = self.samples.len() - 1;
        let k = if self.profile.dist > 0.0 {
            (self.profile.distance_at(seconds) / self.profile.dist).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let at = k * last as f64;
        let i = (at.floor() as usize).min(last);
        let j = (i + 1).min(last);
        let f = at - i as f64;
        let (a, b) = (self.samples[i], self.samples[j]);
        std::array::from_fn(|n| a[n] + (b[n] - a[n]) * f)
    }

    fn end(&self) -> [f64; 6] {
        self.samples[self.samples.len() - 1]
    }
}

/// A joint buffer bank playing (`G120`), and the one queued behind it (`EBUF:QUEUE`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Playback {
    bank: usize,
    hz: f64,
    queued: Option<(usize, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Work {
    Move(Path),
    /// `start`..`end` of the `Active` is the playing bank's own time.
    Exec(Playback),
    Dwell,
    FaultReset,
}

#[derive(Clone, Debug, PartialEq)]
struct Active {
    seq: u64,
    link: LinkId,
    work: Work,
    start: Micros,
    end: Micros,
}

#[derive(Clone, Debug, PartialEq)]
struct Queued {
    seq: u64,
    link: LinkId,
    text: String,
}

/// What a running jog moves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum JogKind {
    /// One joint, degrees/s.
    Joint { n: usize, speed: f64 },
    /// The tool: mm/s along and degrees/s about the base axes, or the tool's (`tool`).
    Tool {
        along: [f64; 3],
        about: [f64; 3],
        tool: bool,
        /// The tool's tip in the flange's frame (`I J K`): turns are about it.
        tcp: [f64; 3],
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Jog {
    kind: JogKind,
    link: LinkId,
    /// Where the arm was last moved to.
    at: Micros,
    last_beat: Micros,
}

#[derive(Default)]
struct Counters {
    commands_executed: u64,
    moves_completed: u64,
    errors: u64,
    queue_overflows: u64,
    overlong_lines: u64,
    lines_lost_while_booting: u64,
    outputs_switched_on: u64,
    drive_faults: u64,
}

pub(crate) struct Elbot {
    dry_run: bool,
    saved: Settings,
    s: Settings,

    /// Joint angles, degrees.
    q: [f64; 6],
    absolute: bool,
    drives_on: bool,
    /// Held: the emergency stop, motors off, a fault (page: `robot_stop`).
    robot_stop: bool,
    /// The emergency stop is latched until `Emergency:Resume`.
    latched: bool,
    estop_pressed: bool,
    motion_stop: bool,
    /// The node of a faulted drive.
    fault: Option<u8>,
    output_mode: u8,
    outputs: [bool; 8],
    tool_outputs: [bool; 2],
    dac: [u16; 2],
    tool_reports: [Option<LinkId>; 2],
    digital_in: [bool; 10],
    analog_in: [u16; 4],
    tool_in: [bool; 2],
    digital_reports: [Option<LinkId>; 10],

    queue: VecDeque<Queued>,
    active: Option<Active>,
    jog: Option<Jog>,
    rebooting_until: Option<Micros>,
    ebuf: ExecBuffer,
    arc: arc::ArcController,
    counters: Counters,
}

/// `+000.000`: a sign, three decimals, no negative zero.
fn signed3(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    let r = if r == 0.0 { 0.0 } else { r };
    format!("{r:+08.3}")
}

/// Whether the joints jump between two near poses. Near a straight wrist (J5 about 0)
/// joints 4 and 6 turn against each other freely, so only the others count.
fn jumps(from: &[f64; 6], to: &[f64; 6]) -> bool {
    let straight = to[4].abs() < WRIST_STRAIGHT || from[4].abs() < WRIST_STRAIGHT;
    (0..6)
        .filter(|i| !(straight && (*i == 3 || *i == 5)))
        .any(|i| (to[i] - from[i]).abs() > MAX_JOINT_JUMP)
}

/// Page §4: the limits of the motion values.
fn valid(m: Motion) -> bool {
    m.f > 0.0
        && m.f <= MAX_F
        && m.a > 0.0
        && m.a <= MAX_A
        && m.j > 0.0
        && m.j <= MAX_J
        && (0.0..=m.f).contains(&m.s)
        && (0.0..=m.f).contains(&m.e)
}

fn pose_of(q: [f64; 6]) -> ([f64; 3], [f64; 3]) {
    let pose = arm::forward(q);
    (pose.p, arm::angles(&pose.r))
}

impl Elbot {
    pub fn new(dry_run: bool) -> Elbot {
        let s = Settings::factory();
        Elbot {
            dry_run,
            saved: s.clone(),
            s,
            // ASSUMPTION: at power-on the arm stands at its home angles with its drives on;
            // the drives always know where they are, so there is nothing to home.
            q: [0.0; 6],
            absolute: true,
            drives_on: true,
            robot_stop: false,
            latched: false,
            estop_pressed: false,
            motion_stop: false,
            fault: None,
            output_mode: 1,
            outputs: [false; 8],
            tool_outputs: [false; 2],
            dac: [0; 2],
            tool_reports: [None; 2],
            digital_in: [false; 10],
            analog_in: [0; 4],
            tool_in: [false; 2],
            digital_reports: [None; 10],
            queue: VecDeque::new(),
            active: None,
            jog: None,
            rebooting_until: None,
            ebuf: ExecBuffer::new(),
            arc: arc::ArcController::new(),
            counters: Counters::default(),
        }
    }

    fn ack(&self, cmd: &Queued, out: &mut Outbox) {
        out.reply(cmd.link, cmd.seq, self.s.ack.clone());
    }

    fn error(&mut self, cmd: &Queued, out: &mut Outbox, text: &str) {
        self.counters.errors += 1;
        out.reply(cmd.link, cmd.seq, text);
    }

    fn joints_at(&self, now: Micros) -> [f64; 6] {
        match &self.active {
            Some(Active {
                work: Work::Move(path),
                start,
                ..
            }) => path.joints_at(now.saturating_sub(*start) as f64 / 1e6),
            Some(Active {
                work: Work::Exec(play),
                start,
                ..
            }) => {
                // Sample k plays k / H seconds after the bank started.
                let index = now.saturating_sub(*start) as f64 / 1e6 * play.hz;
                self.ebuf.sample_deg(play.bank, index)
            }
            _ => self.q,
        }
    }

    fn position_text(&self, now: Micros) -> String {
        let (p, r) = pose_of(self.joints_at(now));
        p.iter()
            .chain(r.iter())
            .map(|v| signed3(*v))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Stop whatever runs at once (the drives quick-stop); its reply is never sent. Every
    /// joint buffer bank is purged, as the firmware's safety paths do.
    fn abort(&mut self, now: Micros) {
        let here = self.joints_at(now);
        if let Some(active) = self.active.take() {
            if matches!(active.work, Work::Move(_) | Work::Exec(_)) {
                self.q = here;
            }
        }
        self.queue.clear();
        self.jog = None;
        self.ebuf.abort_all();
    }

    fn latch(&mut self, now: Micros) {
        self.abort(now);
        self.latched = true;
        self.robot_stop = true;
        self.motion_stop = false;
    }

    fn start_move(&mut self, t: Micros, cmd: &Queued, path: Path, out: &mut Outbox) {
        if self.dry_run {
            if let Some(error) = path.speed_error(&self.ebuf.dynamics.max_velocity) {
                return self.error(cmd, out, &error);
            }
        }
        let seconds = path.profile.duration();
        self.start(t, cmd, Work::Move(path), seconds);
    }

    fn start(&mut self, t: Micros, cmd: &Queued, work: Work, seconds: f64) {
        self.active = Some(Active {
            seq: cmd.seq,
            link: cmd.link,
            work,
            start: t,
            end: t + secs_to_micros(seconds),
        });
    }

    /// The motion values of a line: its own words over the current ones, checked.
    fn line_motion(&self, g: &GLine, base: Motion) -> std::result::Result<Motion, ()> {
        let m = Motion {
            f: g.get('F').unwrap_or(base.f),
            a: g.get('A').unwrap_or(base.a),
            j: g.get('J').unwrap_or(base.j),
            s: g.get('S').unwrap_or(base.s),
            e: g.get('E').unwrap_or(base.e),
        };
        if valid(m) {
            Ok(m)
        } else {
            Err(())
        }
    }

    /// A joint path from the current angles to `to`, timed in joint degrees.
    fn joint_path(&self, to: [f64; 6], m: Motion) -> Path {
        let travel = (0..6)
            .map(|i| (to[i] - self.q[i]).abs())
            .fold(0.0, f64::max);
        let feed = if self.dry_run {
            m.f
        } else {
            m.f.min(MAX_JOINT_SPEED)
        };
        let profile = Profile::plan(travel, feed, m.a, m.s, m.e);
        Path {
            samples: vec![self.q, to],
            profile,
        }
    }

    /// Solve a Cartesian path given as poses at fractions 0..=1 (`at`). `Err` with the
    /// firmware's reply when the target or the path cannot be reached.
    fn cartesian_path(
        &self,
        target: &Pose,
        length: f64,
        steps: usize,
        at: impl Fn(f64) -> Pose,
        m: Motion,
    ) -> std::result::Result<Path, &'static str> {
        // The target solved from where the arm is; when that does not converge (a long arc
        // round the base), the path's own last step tells.
        let target_known = arm::inverse(target, self.q).is_some();
        let mut samples = vec![self.q];
        let mut seed = self.q;
        for n in 1..=steps {
            let pose = at(n as f64 / steps as f64);
            let q = arm::inverse(&pose, seed).filter(|q| !jumps(&seed, q));
            let Some(q) = q else {
                return Err(if target_known {
                    "Unknown:Linear move is unreachable or discontinuous!"
                } else {
                    "Unknown:DesiredPoint is outside the moving area!"
                });
            };
            samples.push(q);
            seed = q;
        }
        // ASSUMPTION: the tool's speed is F; a turn counts its degrees as millimetres, and no
        // joint goes faster than MAX_JOINT_SPEED.
        let joint_travel = samples
            .windows(2)
            .map(|w| {
                (0..6)
                    .map(|i| (w[1][i] - w[0][i]).abs())
                    .fold(0.0, f64::max)
            })
            .sum::<f64>();
        let mut profile = Profile::plan(length, m.f, m.a, m.s, m.e);
        let fastest = joint_travel / profile.duration().max(1e-9);
        if !self.dry_run && fastest > MAX_JOINT_SPEED {
            profile = profile.slowed(fastest / MAX_JOINT_SPEED);
        }
        Ok(Path { samples, profile })
    }

    fn linear_move(&mut self, t: Micros, cmd: &Queued, g: &GLine, out: &mut Outbox) {
        let Ok(m) = self.line_motion(g, self.s.motion) else {
            let text = "Unknown:Motion parameters require finite F/A/J > 0 and 0 <= Vs/Ve <= F";
            return self.error(cmd, out, text);
        };
        self.s.motion = m;
        let from = arm::forward(self.q);
        let (p, r) = pose_of(self.q);
        let word = |letter: char, now: f64| match (g.get(letter), self.absolute) {
            (Some(v), true) => v,
            (Some(v), false) => now + v,
            (None, _) => now,
        };
        let axes = ['X', 'Y', 'Z', 'W', 'U', 'V'];
        if !axes.iter().any(|a| g.has(*a)) {
            // Motion words only.
            return self.ack(cmd, out);
        }
        let to_p = [word('X', p[0]), word('Y', p[1]), word('Z', p[2])];
        let to_r = [word('W', r[0]), word('U', r[1]), word('V', r[2])];
        let target = Pose {
            p: to_p,
            r: arm::rotation(to_r[0], to_r[1], to_r[2]),
        };
        let length = crate::motion::distance(from.p, target.p);
        let turn = arm::turn(&from, &target);
        if length < MIN_MOVE && turn < MIN_MOVE {
            return self.ack(cmd, out);
        }
        let steps = ((length / PATH_STEP_MM).max(turn / PATH_STEP_DEG).ceil() as usize).max(1);
        match self.cartesian_path(
            &target,
            length.max(turn),
            steps,
            |k| arm::between(&from, &target, k),
            m,
        ) {
            Ok(path) => {
                self.start_move(t, cmd, path, out);
            }
            Err(text) => self.error(cmd, out, text),
        }
    }

    fn arc_move(&mut self, t: Micros, cmd: &Queued, g: &GLine, out: &mut Outbox) {
        let (Some(i), Some(j)) = (g.get('I'), g.get('J')) else {
            return self.error(cmd, out, "Unknown:Gcode!");
        };
        // J is the centre here, not the jerk.
        let mut m = self.s.motion;
        for (letter, slot) in [
            ('F', &mut m.f),
            ('A', &mut m.a),
            ('S', &mut m.s),
            ('E', &mut m.e),
        ] {
            if let Some(v) = g.get(letter) {
                *slot = v;
            }
        }
        if !valid(m) {
            let text = "Unknown:Motion parameters require finite F/A/J > 0 and 0 <= Vs/Ve <= F";
            return self.error(cmd, out, text);
        }
        self.s.motion = m;
        let from = arm::forward(self.q);
        let p = from.p;
        let rel = |letter: char, now: f64| match (g.get(letter), self.absolute) {
            (Some(v), true) => v,
            (Some(v), false) => now + v,
            (None, _) => now,
        };
        let end = [rel('X', p[0]), rel('Y', p[1])];
        let center = [p[0] + i, p[1] + j];
        let radius = i.hypot(j);
        let a0 = (p[1] - center[1]).atan2(p[0] - center[0]);
        let a1 = (end[1] - center[1]).atan2(end[0] - center[0]);
        // ASSUMPTION: G2 turns clockwise seen from above, G3 counter-clockwise.
        let ccw = g.code == 3;
        let same = (end[0] - p[0]).hypot(end[1] - p[1]) < 1e-6;
        let sweep = if same {
            TAU
        } else if ccw {
            (a1 - a0).rem_euclid(TAU)
        } else {
            (a0 - a1).rem_euclid(TAU)
        };
        let sweep = if ccw { sweep } else { -sweep };
        let (_, r) = pose_of(self.q);
        let to_r = [rel('W', r[0]), rel('U', r[1]), rel('V', r[2])];
        let target_r = arm::rotation(to_r[0], to_r[1], to_r[2]);
        let target = Pose {
            p: [end[0], end[1], p[2]],
            r: target_r,
        };
        let length = radius * sweep.abs();
        let steps = ((length / PATH_STEP_MM).ceil() as usize).max(2);
        let at = |k: f64| {
            let angle = a0 + sweep * k;
            let turned = arm::between(&from, &target, k);
            Pose {
                p: [
                    center[0] + radius * angle.cos(),
                    center[1] + radius * angle.sin(),
                    p[2],
                ],
                r: turned.r,
            }
        };
        match self.cartesian_path(&target, length, steps, at, m) {
            Ok(path) => {
                self.start_move(t, cmd, path, out);
            }
            Err(text) => self.error(cmd, out, text),
        }
    }

    /// The angles of a joint line (`X Y Z W U R` = J1..J6); joints left out keep theirs.
    fn joint_words(&self, g: &GLine) -> [f64; 6] {
        let letters = ['X', 'Y', 'Z', 'W', 'U', 'R'];
        std::array::from_fn(|i| match (g.get(letters[i]), self.absolute) {
            (Some(v), true) => v,
            (Some(v), false) => self.q[i] + v,
            (None, _) => self.q[i],
        })
    }

    fn execute(&mut self, t: Micros, cmd: &Queued, out: &mut Outbox) {
        let Some(g) = parse_gline(&cmd.text) else {
            return self.error(cmd, out, "Unknown:Gcode!");
        };
        if g.letter == 'G' {
            // Page §3: a G code while the button is pressed, or while the robot is held.
            if self.estop_pressed {
                return self.error(cmd, out, "Delta:EStop Pressing!");
            }
            if self.robot_stop || self.motion_stop || self.latched {
                return self.error(cmd, out, "Delta:Robot is stopped or paused!");
            }
            return self.g_code(t, cmd, &g, out);
        }
        self.m_code(t, cmd, &g, out);
    }

    fn g_code(&mut self, t: Micros, cmd: &Queued, g: &GLine, out: &mut Outbox) {
        let moves = matches!(g.code, 0..=3 | 6 | 7 | 28);
        if moves && !self.drives_on {
            return self.error(cmd, out, "Unknown:Motors disabled");
        }
        match g.code {
            0 | 1 => self.linear_move(t, cmd, g, out),
            2 | 3 => self.arc_move(t, cmd, g, out),
            4 => match g.get('P') {
                Some(p) if (0.0..=86_400_000.0).contains(&p) => {
                    self.start(t, cmd, Work::Dwell, p / 1000.0)
                }
                _ => self.error(cmd, out, "Unknown:G4 P must be 0..86400000 ms"),
            },
            6 => {
                let to = self.joint_words(g);
                if !arm::within_limits(&to) {
                    return self.error(
                        cmd,
                        out,
                        "Unknown:DesiredPoint is outside the moving area!",
                    );
                }
                let from = arm::forward(self.q);
                let target = arm::forward(to);
                let length = crate::motion::distance(from.p, target.p);
                let turn = arm::turn(&from, &target);
                let steps =
                    ((length / PATH_STEP_MM).max(turn / PATH_STEP_DEG).ceil() as usize).max(1);
                let m = self.s.motion;
                match self.cartesian_path(
                    &target,
                    length.max(turn),
                    steps,
                    |k| arm::between(&from, &target, k),
                    m,
                ) {
                    Ok(mut path) => {
                        // Arrive at exactly the angles asked for.
                        let last = path.samples.len() - 1;
                        path.samples[last] = to;
                        self.start_move(t, cmd, path, out);
                    }
                    Err(text) => self.error(cmd, out, text),
                }
            }
            7 => {
                let Ok(m) = self.line_motion(g, self.s.motion) else {
                    let text =
                        "Unknown:Motion parameters require finite F/A/J > 0 and 0 <= Vs/Ve <= F";
                    return self.error(cmd, out, text);
                };
                self.s.motion = m;
                let to = self.joint_words(g);
                if !arm::within_limits(&to) {
                    return self.error(
                        cmd,
                        out,
                        "Unknown:DesiredPoint is outside the moving area!",
                    );
                }
                // ASSUMPTION: F of a joint move is degrees/s of the joint that turns most.
                let path = self.joint_path(to, m);
                self.start_move(t, cmd, path, out);
            }
            28 => {
                let path = self.joint_path([0.0; 6], self.s.home);
                self.start_move(t, cmd, path, out);
            }
            90 => {
                self.absolute = true;
                self.ack(cmd, out);
            }
            91 => {
                self.absolute = false;
                self.ack(cmd, out);
            }
            // Page §4: the position line, nothing after it.
            93 => out.reply(cmd.link, cmd.seq, self.position_text(t)),
            120 => self.exec_start(t, cmd, g, out),
            _ => self.error(cmd, out, "Unknown:Gcode!"),
        }
    }

    // ASSUMPTION: 1000 simulated encoder counts per degree and no following
    // error at rest. A new Home changes both origins, never the physical counts.
    fn counts(&self) -> [i64; 6] {
        std::array::from_fn(|i| self.s.origins[i] + (self.q[i] * 1000.0).round() as i64)
    }

    fn m_code(&mut self, t: Micros, cmd: &Queued, g: &GLine, out: &mut Outbox) {
        match g.code {
            3..=5 | 7 | 8 => self.io_command(t, cmd, g, out),
            11 => {
                let mode = match g.get('P') {
                    Some(1.0) => 1,
                    Some(2.0) => 2,
                    _ => return self.error(cmd, out, "Mode must be 1(PNP) or 2(NPN)"),
                };
                let changed = self.output_mode != mode;
                if changed {
                    self.outputs.fill(false);
                    self.dac.fill(0);
                    self.output_mode = mode;
                }
                out.reply(
                    cmd.link,
                    cmd.seq,
                    format!("DO MODE ALL:{mode} SAFE_OFF:{}", u8::from(changed)),
                );
                self.ack(cmd, out);
            }
            12 => {
                let m = self.output_mode;
                out.reply(
                    cmd.link,
                    cmd.seq,
                    format!("DO MODE:{m},{m},{m},{m},{m},{m},{m},{m}"),
                );
                self.ack(cmd, out);
            }
            86 | 87 | 41 | 43 | 50..=56 | 430 | 432 | 434..=436 | 460 | 461 | 600..=602 => {
                self.ack(cmd, out)
            }
            84 => {
                if self.latched || self.fault.is_some() {
                    return self.error(cmd, out, "DriveDisable:FAIL");
                }
                self.drives_on = false;
                self.robot_stop = true;
                self.ack(cmd, out);
            }
            85 => {
                if self.latched || self.estop_pressed || self.motion_stop || self.fault.is_some() {
                    return self.error(cmd, out, "DriveEnable:FAIL");
                }
                self.drives_on = true;
                self.robot_stop = false;
                self.ack(cmd, out);
            }
            208 => {
                if self.fault.is_none() {
                    return out.reply(cmd.link, cmd.seq, "DriveFault:None");
                }
                self.start(t, cmd, Work::FaultReset, FAULT_RESET_TIME as f64 / 1e6);
            }
            209 => {
                if self.latched || self.fault.is_some() || self.ebuf.has_prepared_data() {
                    let text = "Unknown:Set home blocked by active motion, prepared data, E-stop or drive fault";
                    return self.error(cmd, out, text);
                }
                // The pose the arm is in becomes its home angles.
                self.s.origins = self.counts();
                self.saved.origins = self.s.origins;
                self.q = [0.0; 6];
                out.reply(cmd.link, cmd.seq, "OK");
            }
            210 => match self.line_motion(g, self.s.motion) {
                Ok(m) => {
                    self.s.motion = m;
                    self.ack(cmd, out);
                }
                Err(()) => self.error(
                    cmd,
                    out,
                    "Unknown:Motion parameters require finite F/A/J > 0 and 0 <= Vs/Ve <= F",
                ),
            },
            211..=214 => {
                let counts = if matches!(g.code, 212 | 213) {
                    self.counts()
                } else {
                    self.s.origins
                };
                let prefix = if g.code == 214 { 'C' } else { 'T' };
                let line = counts
                    .iter()
                    .enumerate()
                    .map(|(i, value)| format!("{prefix}{}:{value}", i + 1))
                    .collect::<Vec<_>>()
                    .join(",");
                out.reply(cmd.link, cmd.seq, line);
            }
            216 => {
                if g.words.is_empty() {
                    let h = self.s.home;
                    let text = format!("HomeMotion:F{} A{} J{} S{} E{}", h.f, h.a, h.j, h.s, h.e);
                    return out.reply(cmd.link, cmd.seq, text);
                }
                match self.line_motion(g, self.s.home) {
                    Ok(m) => {
                        self.s.home = m;
                        self.ack(cmd, out);
                    }
                    Err(()) => self.error(cmd, out, "Unknown:Gcode!"),
                }
            }
            431 => out.reply(cmd.link, cmd.seq, "Map:OFF"),
            433 => {
                // Only the fixed six-axis limits are modeled by this simulator.
                for line in [
                    "KinematicFrames:BEGIN",
                    "KinematicContract:1",
                    "JointLimits:-170,-85,-80,-160,-125,-360,170,135,90,160,125,360",
                    "KinematicFrames:END",
                ] {
                    out.reply(cmd.link, cmd.seq, line);
                }
            }
            437 => out.reply(
                cmd.link,
                cmd.seq,
                "JointDynamics:E0 V180,180,180,180,180,180 A100,100,100,100,100,100",
            ),
            462 => {
                out.reply(cmd.link, cmd.seq, "DriveMode=CSP cycle_ms=2.0");
                out.reply(cmd.link, cmd.seq, "PlannerTiming:simulated");
            }
            500 => {
                self.saved = self.s.clone();
                self.ack(cmd, out);
            }
            501 => {
                self.s = self.saved.clone();
                self.ack(cmd, out);
            }
            502 => {
                self.s = Settings::factory();
                self.ack(cmd, out);
            }
            _ => self.error(cmd, out, "Unknown:Gcode!"),
        }
    }

    fn motor_state(&self) -> String {
        // CiA 402 status words: operation enabled, switch-on disabled, fault.
        let word = if self.fault.is_some() {
            "0x1608"
        } else if self.drives_on && !self.latched {
            "0x1637"
        } else {
            "0x1640"
        };
        let words = [word; 6].join(",");
        let flag = |b: bool| u8::from(b);
        format!(
            "MotorState:axes=6 status_words=[{words}] valid=[1,1,1,1,1,1] fault={} maintenance_disabled={} config_pending=0 estop_latched={} estop_pressed={} motion_stop={} robot_stop={} busy={}",
            flag(self.fault.is_some()),
            flag(!self.drives_on),
            flag(self.latched),
            flag(self.estop_pressed),
            flag(self.motion_stop),
            flag(self.robot_stop),
            flag(self.active.is_some()),
        )
    }

    fn pump(&mut self, t: Micros, out: &mut Outbox) {
        // ASSUMPTION: G and M codes sent during a jog wait until it has stopped.
        while self.active.is_none() && self.jog.is_none() && self.rebooting_until.is_none() {
            let Some(cmd) = self.queue.pop_front() else {
                break;
            };
            self.counters.commands_executed += 1;
            self.execute(t, &cmd, out);
        }
    }

    fn next_event(&self) -> Option<Micros> {
        [
            self.active.as_ref().map(|a| a.end),
            self.rebooting_until,
            self.jog.map(|j| j.at + JOG_TICK),
            self.ebuf.deadline(),
            self.arc_deadline()
                .filter(|_| self.rebooting_until.is_none()),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn fire(&mut self, t: Micros, out: &mut Outbox) {
        if self.ebuf.deadline().is_some_and(|at| at <= t) && self.rebooting_until.is_none() {
            return self.ebuf.poll(t, out);
        }
        if self.arc_deadline().is_some_and(|at| at <= t) && self.rebooting_until.is_none() {
            return self.arc_service(t, out);
        }
        if self.rebooting_until.is_some_and(|at| at <= t) {
            self.rebooting_until = None;
            let saved = self.saved.clone();
            let q = self.q;
            *self = Elbot::new(self.dry_run);
            self.saved = saved.clone();
            self.s = saved;
            self.q = q;
            out.broadcast("Init Success!");
            return;
        }
        if let Some(jog) = self.jog.filter(|j| j.at + JOG_TICK <= t) {
            self.jog_tick(jog, jog.at + JOG_TICK, out);
            if self.jog.is_none() {
                self.pump(t, out);
            }
            return;
        }
        let Some(active) = self.active.clone().filter(|a| a.end <= t) else {
            return;
        };
        if let Work::Exec(play) = active.work {
            if let Some(next) = self.exec_end(&active, play, out) {
                self.active = Some(next);
                return;
            }
        }
        self.active = None;
        match &active.work {
            Work::Exec(_) => {}
            Work::Move(path) => {
                self.q = path.end();
                self.counters.moves_completed += 1;
                out.reply(active.link, active.seq, self.s.ack.clone());
            }
            Work::Dwell => out.reply(active.link, active.seq, self.s.ack.clone()),
            Work::FaultReset => {
                // Page §4: the drives come back; the emergency latch stays as it was.
                self.fault = None;
                self.robot_stop = self.latched;
                out.reply(active.link, active.seq, "DriveFault:ResetOK");
            }
        }
        self.pump(active.end, out);
    }

    // ───────────────────────── joint buffer ─────────────────────────

    /// `G120 P<bank> [H<hz>]`: play a finished bank. Answered `EBUF:STARTED P<bank>` at once
    /// and `EBUF:PATHDONE`, `EBUF:FINISHED P<bank>` at its end, never `Ok`.
    fn exec_start(&mut self, t: Micros, cmd: &Queued, g: &GLine, out: &mut Outbox) {
        let bank = match g.get('P') {
            Some(p) if p.fract() == 0.0 && (0.0..ebuf::BANKS as f64).contains(&p) => p as usize,
            _ => return self.error(cmd, out, "Unknown:Exec bank P must be 0 or 1"),
        };
        if g.get('H').is_some_and(|h| !h.is_finite() || h <= 0.0) {
            return self.error(cmd, out, "Unknown:Exec servoHz H must be > 0");
        }
        let hz = g.get('H').map_or(self.ebuf.hz(bank), |h| h as f32);
        match self.exec_begin(t, cmd, bank, hz, false) {
            Ok(()) => out.reply(cmd.link, cmd.seq, format!("EBUF:STARTED P{bank}")),
            Err(text) => self.error(cmd, out, text),
        }
    }

    /// The firmware's `G120` after its own words are read: start playing `bank` at `hz`, or
    /// the reply that refuses it. `arc_owned`: the ARC controller starts it (`ARC:RUN`).
    fn exec_begin(
        &mut self,
        t: Micros,
        cmd: &Queued,
        bank: usize,
        hz: f32,
        arc_owned: bool,
    ) -> std::result::Result<(), &'static str> {
        if !self.drives_on {
            return Err("Unknown:Motors disabled");
        }
        if !self.ebuf.is_ready(bank) || self.ebuf.count(bank) < 2 {
            return Err("Unknown:Exec buffer not ready!");
        }
        if self.ebuf.is_running(bank) {
            return Err("Unknown:Exec buffer is already running!");
        }
        if !self.arc.allows_exec_start(self.ebuf.job(bank), arc_owned) {
            return Err("Unknown:Arc-managed exec buffer requires ARC:RUN");
        }
        self.ebuf.start_check(bank, &self.q)?;
        let rate = f64::from(hz);
        if !rate.is_finite() || rate <= 0.0 || rate > ebuf::max_sample_hz() + 0.001 {
            return Err("Unknown:Exec buffer sample rate out of range!");
        }
        let (start, stop) = (self.ebuf.rest_start(bank), self.ebuf.rest_stop(bank));
        if !self.ebuf.validate_dynamics(bank, hz, start, stop) {
            return Err("Unknown:Exec buffer exceeds enabled joint dynamics limits!");
        }
        self.ebuf.set_running(bank, true);
        let play = Playback {
            bank,
            hz: rate,
            queued: None,
        };
        let seconds = self.ebuf.duration(bank, rate);
        self.start(t, cmd, Work::Exec(play), seconds);
        Ok(())
    }

    /// `EBUF:QUEUE`: let `bank` follow the playing one without a stop. Whether it was taken.
    fn exec_queue(&mut self, bank: usize, hz: f32) -> bool {
        let Some(Active {
            work: Work::Exec(play),
            ..
        }) = self.active.as_mut()
        else {
            return false;
        };
        if play.queued.is_some() {
            return false;
        }
        let Some(hz) = self.ebuf.queue_check(play.bank, play.hz, bank, hz) else {
            return false;
        };
        play.queued = Some((bank, f64::from(hz)));
        self.ebuf.set_running(bank, true)
    }

    /// The playing bank reached its last sample. Returns the activity that goes on (the
    /// queued bank), or `None` when playback is over.
    fn exec_end(&mut self, active: &Active, play: Playback, out: &mut Outbox) -> Option<Active> {
        let reply = |out: &mut Outbox, text: String| out.reply(active.link, active.seq, text);
        let bank = play.bank;
        if let Some((next, hz)) = play.queued {
            // The next bank starts where this one ended; its first sample is the seam.
            self.ebuf.set_running(bank, false);
            reply(out, format!("EBUF:SWITCH P{next} F{bank}"));
            let seconds = self.ebuf.duration(next, hz);
            return Some(Active {
                work: Work::Exec(Playback {
                    bank: next,
                    hz,
                    queued: None,
                }),
                start: active.end,
                end: active.end + secs_to_micros(seconds),
                ..active.clone()
            });
        }
        self.q = self.ebuf.last_deg(bank);
        self.counters.moves_completed += 1;
        let job = self.ebuf.job(bank);
        if job != 0 && self.ebuf.expects_continuation(bank) {
            // The next part of the job did not come in time: the arm stops at the end of
            // what it had, held as after `Motion:Stop`, and both banks are purged.
            self.ebuf.abort_all();
            self.motion_stop = true;
            self.counters.errors += 1;
            reply(out, format!("EBUF:UNDERRUN P{bank}"));
            self.arc_underrun(active.end, job, out);
            return None;
        }
        reply(out, format!("EBUF:PATHDONE P{bank}"));
        self.arc_path_done(active.end, job, out);
        // ASSUMPTION: the drives settle at once, so FINISHED follows PATHDONE.
        self.ebuf.set_running(bank, false);
        reply(out, format!("EBUF:FINISHED P{bank}"));
        None
    }

    // ───────────────────────── text commands ─────────────────────────

    fn text_command(&mut self, now: Micros, cmd: &Queued, out: &mut Outbox) {
        let reply = |out: &mut Outbox, text: &str| out.reply(cmd.link, cmd.seq, text.to_string());
        match cmd.text.as_str() {
            "IsElbot" => reply(out, "YesElbot"),
            "Infor" => {
                for text in [
                    "@Delta X Robotics",
                    "Main_board_version: V2.0",
                    "Firmware_version: 1.00",
                    "Model: ELBOT-V1",
                ] {
                    reply(out, text);
                }
            }
            "FirmwareVersion" => reply(out, "FirmwareVersion:1.00"),
            "ROBOTMODEL" => reply(out, "MODEL:ELBOT-V1"),
            // ASSUMPTION: the identity text is not stated.
            "IMEI" => reply(out, "IMEI:ELBOT-SIM-0001"),
            "Position" => reply(out, &self.position_text(now)),
            "Angle" => {
                let q = self.joints_at(now);
                let text = q.iter().map(|v| fixed(*v, 3)).collect::<Vec<_>>().join(",");
                reply(out, &text);
            }
            "State" => {
                let q = self.joints_at(now);
                let (p, r) = pose_of(q);
                let joints = q.iter().map(|v| fixed(*v, 4)).collect::<Vec<_>>().join(",");
                let pose = p
                    .iter()
                    .chain(r.iter())
                    .map(|v| fixed(*v, 4))
                    .collect::<Vec<_>>()
                    .join(",");
                reply(out, &format!("State:{joints};{pose}"));
            }
            "M463" => reply(out, &self.motor_state()),
            "Emergency:Stop" | "Emergency:Pause" => {
                self.latch(now);
                let text = if cmd.text == "Emergency:Stop" {
                    "Delta:Stop"
                } else {
                    "Delta:Pause"
                };
                reply(out, text);
            }
            "Emergency:Resume" => {
                if !self.latched || self.estop_pressed || self.fault.is_some() {
                    self.counters.errors += 1;
                    return reply(
                        out,
                        "Unknown:Emergency resume failed; robot remains stopped",
                    );
                }
                self.latched = false;
                self.robot_stop = false;
                self.drives_on = true;
                reply(out, "Delta:Resume");
            }
            "Emergency:Reset" => {
                self.ebuf.forget_binary();
                self.abort(now);
                reply(out, "Delta:Reset");
                self.rebooting_until = Some(now + RESET_DELAY + BOOT_TIME);
            }
            "Motion:Stop" => {
                self.ebuf.abort_binary("Motion:UploadAborted", out);
                // ASSUMPTION: the controlled stop takes no time in the simulator.
                self.abort(now);
                self.motion_stop = true;
                reply(out, "Motion:Stopping");
                reply(out, "Motion:Stopped");
            }
            "Motion:Resume" => {
                if !self.motion_stop || self.latched || self.fault.is_some() {
                    self.counters.errors += 1;
                    return reply(
                        out,
                        "Unknown:Motion resume blocked: no motion stop to resume",
                    );
                }
                // ASSUMPTION: the interrupted move is not continued (its queue was emptied).
                self.motion_stop = false;
                reply(out, "Motion:Resumed");
            }
            "Robot:QueueClear" => {
                self.queue.clear();
                self.ack(cmd, out);
            }
            text if text.starts_with("Feedback:") => {
                // Page §3: the completion text can be changed.
                let word = text["Feedback:".len()..].trim();
                if !word.is_empty() {
                    self.s.ack = word.to_string();
                }
                self.ack(cmd, out);
            }
            text if text.starts_with("Jog:") => self.jog_command(now, cmd, out),
            text if text.starts_with("ARC:") || text.starts_with("arc:") => {
                self.arc_command(now, cmd, &text["ARC:".len()..], out)
            }
            text if text.starts_with("EBUF:") || text.starts_with("ebuf:") => {
                if let Handled::Queue { bank, hz } =
                    self.ebuf
                        .command(now, cmd.link, cmd.seq, &text["EBUF:".len()..], out)
                {
                    let text = if self.exec_queue(bank, hz) {
                        format!("EBUF:QUEUED P{bank}")
                    } else {
                        self.counters.errors += 1;
                        "Unknown:Exec buffer queue rejected!".to_string()
                    };
                    reply(out, &text);
                }
            }
            _ => {
                self.counters.errors += 1;
                reply(out, "Unknown:Gcode!");
            }
        }
    }

    // ───────────────────────── jog ─────────────────────────

    fn jog_command(&mut self, now: Micros, cmd: &Queued, out: &mut Outbox) {
        let reply = |out: &mut Outbox, text: &str| out.reply(cmd.link, cmd.seq, text.to_string());
        let mut parts = cmd.text.split_whitespace();
        match parts.next().unwrap_or_default() {
            "Jog:START" => {
                let words: Vec<(char, f64)> = parts
                    .map(|w| {
                        let mut chars = w.chars();
                        let letter = chars.next()?.to_ascii_uppercase();
                        Some((letter, chars.as_str().parse::<f64>().ok()?))
                    })
                    .collect::<Option<_>>()
                    .unwrap_or_default();
                match self.jog_refusal(&words) {
                    Err(reason) => {
                        self.counters.errors += 1;
                        reply(out, &format!("Jog:Rejected {reason}"));
                    }
                    Ok(kind) => {
                        self.jog = Some(Jog {
                            kind,
                            link: cmd.link,
                            at: now,
                            last_beat: now,
                        });
                        reply(out, "Jog:Started");
                    }
                }
            }
            "Jog:HEARTBEAT" => {
                if let Some(jog) = self.jog.as_mut() {
                    jog.last_beat = now;
                }
            }
            "Jog:STOP" => {
                if self.jog.take().is_some() {
                    // ASSUMPTION: the arm settles at once.
                    reply(out, "Jog:Stopping");
                    reply(out, "Jog:Stopped USER");
                    self.pump(now, out);
                } else {
                    reply(out, "Jog:Stopped IDLE");
                }
            }
            "Jog:STATE" => reply(
                out,
                if self.jog.is_some() {
                    "Jog:State ACTIVE"
                } else {
                    "Jog:State IDLE"
                },
            ),
            _ => {
                self.counters.errors += 1;
                reply(out, "Unknown:Gcode!");
            }
        }
    }

    /// What a `Jog:START` would move, or why it is rejected.
    fn jog_refusal(&self, words: &[(char, f64)]) -> std::result::Result<JogKind, &'static str> {
        let get = |letter: char| words.iter().find(|(l, _)| *l == letter).map(|(_, v)| *v);
        if self.jog.is_some() || self.active.is_some() || !self.queue.is_empty() {
            return Err("BUSY");
        }
        if self.estop_pressed {
            return Err("ESTOP");
        }
        if self.fault.is_some() {
            return Err("DRIVE_FAULT");
        }
        if !self.drives_on {
            return Err("DRIVE_NOT_READY");
        }
        if self.latched || self.robot_stop {
            return Err("ROBOT_STOP");
        }
        if self.motion_stop {
            return Err("MOTION_STOP");
        }
        match get('T') {
            Some(0.0) => {
                let n = get('N').filter(|n| int_in(*n, 0.0, 5.0)).ok_or("INVALID")?;
                let speed = get('Q')
                    .filter(|q| q.abs() <= JOG_MAX_TURN && *q != 0.0)
                    .ok_or("INVALID")?;
                Ok(JogKind::Joint {
                    n: n as usize,
                    speed,
                })
            }
            Some(1.0) => {
                let tool = match get('F').unwrap_or(0.0) {
                    0.0 => false,
                    1.0 => true,
                    _ => return Err("INVALID"),
                };
                let along = ['X', 'Y', 'Z'].map(|l| get(l).unwrap_or(0.0));
                let about = ['A', 'B', 'C'].map(|l| get(l).unwrap_or(0.0));
                let fast = along.iter().any(|v| v.abs() > JOG_MAX_FEED)
                    || about.iter().any(|v| v.abs() > JOG_MAX_TURN);
                let still = along.iter().chain(about.iter()).all(|v| *v == 0.0);
                if fast || still {
                    return Err("INVALID");
                }
                let tcp = ['I', 'J', 'K'].map(|l| get(l).unwrap_or(0.0));
                if tcp.iter().map(|v| v * v).sum::<f64>().sqrt() > JOG_MAX_TCP_MM {
                    return Err("INVALID");
                }
                Ok(JogKind::Tool {
                    along,
                    about,
                    tool,
                    tcp,
                })
            }
            _ => Err("INVALID"),
        }
    }

    /// Move the jogging arm on to `t`, or stop it: no heartbeat, a joint limit, the reach.
    fn jog_tick(&mut self, jog: Jog, t: Micros, out: &mut Outbox) {
        let stop = |me: &mut Elbot, out: &mut Outbox, reason: &str| {
            me.jog = None;
            out.report(jog.link, "Jog:Stopping");
            out.report(jog.link, format!("Jog:Stopped {reason}"));
        };
        if t.saturating_sub(jog.last_beat) > JOG_DEADMAN {
            return stop(self, out, "DEADMAN");
        }
        let dt = JOG_TICK as f64 / 1e6;
        let next = match jog.kind {
            JogKind::Joint { n, speed } => {
                let mut q = self.q;
                q[n] += speed * dt;
                if !arm::within_limits(&q) {
                    return stop(self, out, "LIMIT");
                }
                q
            }
            JogKind::Tool {
                along,
                about,
                tool,
                tcp,
            } => {
                let pose = arm::nudged(
                    &arm::forward(self.q),
                    along.map(|v| v * dt),
                    about.map(|v| v * dt),
                    tool,
                    tcp,
                );
                let Some(q) = arm::inverse(&pose, self.q) else {
                    return stop(self, out, "IK");
                };
                if jumps(&self.q, &q) {
                    return stop(self, out, "IK_JUMP");
                }
                q
            }
        };
        self.q = next;
        if let Some(j) = self.jog.as_mut() {
            j.at = t;
        }
    }

    /// What the firmware's main loop does next: a block whose bank a stop or `EBUF:CLEAR`
    /// purged is dropped, and the ARC controller looks at the arm.
    fn after_event(&mut self, now: Micros, out: &mut Outbox) {
        if self.rebooting_until.is_none() {
            self.ebuf.purge_stale_binary(out);
            self.arc_service(now, out);
        }
    }

    /// A drive faults: every drive quick-stops and the robot is held until `M208`.
    fn drive_fault(&mut self, now: Micros, node: u8, out: &mut Outbox) {
        self.abort(now);
        self.fault = Some(node);
        self.robot_stop = true;
        self.counters.drive_faults += 1;
        out.broadcast(format!("DriveFault:CODE=0x2310 NODE={node} SW=0x1608"));
    }
}

impl Device for Elbot {
    fn on_line(&mut self, now: Micros, from: LinkId, seq: u64, line: &str, out: &mut Outbox) {
        if self.rebooting_until.is_some() {
            self.counters.lines_lost_while_booting += 1;
            return;
        }
        let cmd = Queued {
            seq,
            link: from,
            text: line.trim().to_string(),
        };
        if line.chars().count() > MAX_LINE {
            self.counters.overlong_lines += 1;
            return out.reply(from, seq, "Unknown:Line too long, dropped");
        }
        // `M463` and `Motion:` lines are handled at once, ahead of the G/M queue (a stop
        // must never wait behind the move it stops).
        let immediate = cmd.text == "M463" || cmd.text.starts_with("Motion:");
        let code = cmd.text.starts_with('G') || cmd.text.starts_with('M');
        if code && !immediate {
            let waiting = self.queue.len() + usize::from(self.active.is_some());
            if waiting >= QUEUE_DEPTH {
                self.counters.queue_overflows += 1;
                return out.reply(from, seq, "Unknown:Queue full!");
            }
            self.queue.push_back(cmd);
            self.pump(now, out);
        } else {
            self.text_command(now, &cmd, out);
        }
        self.after_event(now, out);
    }

    fn on_bytes(&mut self, now: Micros, from: LinkId, bytes: &[u8], out: &mut Outbox) {
        if self.rebooting_until.is_none() {
            self.ebuf.on_bytes(now, from, bytes, out);
        }
    }

    fn binary_expected(&self, from: LinkId) -> usize {
        if self.rebooting_until.is_some() {
            0
        } else {
            self.ebuf.expects(from)
        }
    }

    fn poll(&mut self, now: Micros, out: &mut Outbox) {
        while let Some(t) = self.next_event().filter(|t| *t <= now) {
            self.fire(t, out);
        }
        self.after_event(now, out);
    }

    fn deadline(&self) -> Option<Micros> {
        self.next_event()
    }

    fn snapshot(&self, now: Micros) -> serde_json::Value {
        let q = self.joints_at(now);
        let (p, r) = pose_of(q);
        let m = self.s.motion;
        json!({
            "kind": "robot",
            "profile": "elbot",
            // The drives always know where the arm is.
            "homed": true,
            "moving": self.jog.is_some()
                || matches!(self.active, Some(Active { work: Work::Move(_) | Work::Exec(_), .. })),
            "ebuf": self.ebuf.snapshot(),
            "arc": self.arc.snapshot(),
            "jogging": self.jog.is_some(),
            "position": { "x": p[0], "y": p[1], "z": p[2], "w": r[0], "u": r[1], "v": r[2] },
            "joints": q,
            "absolute": self.absolute,
            "stopped": self.latched,
            "motionStop": self.motion_stop,
            "estopPressed": self.estop_pressed,
            "fault": self.fault,
            "rebooting": self.rebooting_until.is_some(),
            "motorsEnabled": self.drives_on,
            "motion": { "f": m.f, "a": m.a, "j": m.j, "s": m.s, "e": m.e },
            "outputs": {
                "digital": self.outputs,
                "tool": self.outputs[0],
                "flange": self.tool_outputs,
                "dac": self.dac,
            },
            "inputs": { "digital": self.digital_in, "analog": self.analog_in, "flange": self.tool_in },
            "queueLength": self.queue.len() + usize::from(self.active.is_some()),
            "robot": {
                "outputsSwitchedOn": self.counters.outputs_switched_on,
                "commandsExecuted": self.counters.commands_executed,
                "movesCompleted": self.counters.moves_completed,
                "errors": self.counters.errors,
                "queueOverflows": self.counters.queue_overflows,
                "overlongLines": self.counters.overlong_lines,
                "linesLostWhileBooting": self.counters.lines_lost_while_booting,
                "driveFaults": self.counters.drive_faults,
            },
        })
    }

    fn set_input(&mut self, now: Micros, name: &str, value: f64, out: &mut Outbox) -> Result<()> {
        let bad = || {
            Error::invalid(format!(
                "Elbot inputs are I0..I9, A0..A3, T0, T1 (tool flange), estop and fault, not {name}"
            ))
        };
        let index = |max: usize| -> Option<usize> {
            name.get(1..)?.parse::<usize>().ok().filter(|i| *i < max)
        };
        match name {
            "estop" => {
                let pressed = value != 0.0;
                if pressed && !self.estop_pressed {
                    self.latch(now);
                    out.broadcast("Delta:EStop Pressing!");
                    self.after_event(now, out);
                }
                self.estop_pressed = pressed;
                Ok(())
            }
            "fault" => {
                if !(1.0..=6.0).contains(&value) || value.fract() != 0.0 {
                    return Err(Error::invalid("fault takes the node of a drive, 1 to 6"));
                }
                if self.fault.is_none() {
                    self.drive_fault(now, value as u8, out);
                    self.after_event(now, out);
                }
                Ok(())
            }
            _ => match name.chars().next() {
                Some('I') => {
                    let i = index(10).ok_or_else(bad)?;
                    let level = value != 0.0;
                    if self.digital_in[i] != level {
                        self.digital_in[i] = level;
                        if let Some(link) = self.digital_reports[i] {
                            out.report(link, format!("I{i} V{}", u8::from(level)));
                        }
                    }
                    Ok(())
                }
                Some('A') => {
                    let i = index(4).ok_or_else(bad)?;
                    // ASSUMPTION: 12-bit analog inputs.
                    self.analog_in[i] = value.clamp(0.0, 4095.0).round() as u16;
                    Ok(())
                }
                Some('T') => {
                    let i = index(2).ok_or_else(bad)?;
                    let level = value != 0.0;
                    if self.tool_in[i] != level {
                        self.tool_in[i] = level;
                        if let Some(link) = self.tool_reports[i] {
                            out.report(link, format!("TI{i} V{}", u8::from(level)));
                        }
                    }
                    Ok(())
                }
                _ => Err(bad()),
            },
        }
    }
}
