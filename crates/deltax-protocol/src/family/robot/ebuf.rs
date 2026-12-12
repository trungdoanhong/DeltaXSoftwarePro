//! The Elbot's joint buffer (EBUF): a tip path planned by the app, as joint samples the
//! firmware plays.
//!
//! The firmware's own G01 runs the flange straight. With a tool whose tip lies off the last
//! joint's axis, a move that turns the tool then swings the tip off the line. Here the app
//! plans the tip instead: the tip goes along a straight line (or an arc in the XY plane, Z
//! changing evenly, like G02/G03 with I J) while the tool turns evenly about one axis (slerp),
//! and the joint angles are solved at every sample. The firmware plays the samples at a
//! fixed rate, joining them with a shape-preserving C1 Hermite curve.
//!
//! Timing, along the path parameter `s` from 0 to 1:
//! - A smooth profile: the speed rises along half a cosine (the acceleration starts and ends
//!   at 0 and peaks mid-ramp), runs level, and falls the same way. The move starts and ends
//!   at rest, as the firmware asks of a buffer that starts and stops the arm.
//! - The tip's speed along the path stays within `speed_mm_s` and its acceleration along the
//!   path within `accel_mm_s2`.
//! - The tool's turn stays within [`TURN_SPEED_DEG_S`] and [`TURN_ACCEL_DEG_S2`]: this is
//!   what times a turn on the spot, where the tip does not travel.
//! - Every joint stays within [`DYNAMICS_MARGIN`] of its velocity and acceleration limits,
//!   measured both as the firmware's finite differences of the samples and as the extrema of
//!   the Hermite curve it plays: when a joint would go faster, the whole profile slows down
//!   evenly (a time scale), so the path stays the same.
//! - The samples are `1 / hz` apart; the profile is stretched a little so that its end falls
//!   on a sample.

// `robot.rs` will use these to send a move with a tool as a joint buffer.
#![allow(dead_code)]

use crate::arm::{rotation, turn_of, ArmGeometry, Rotation, ToolPose};
use std::f64::consts::{PI, TAU};

mod path;
pub(crate) use path::{plan_path, PathMove, MAX_MOVES};

/// The most samples one bank of the buffer holds.
pub(crate) const MAX_SAMPLES: usize = 6000;
/// The most samples one upload block carries.
pub(crate) const BLOCK_SAMPLES: usize = 128;
/// The bytes of one sample on the wire.
pub(crate) const SAMPLE_BYTES: usize = 32;
/// The firmware plays at most this many samples a second (its 2 ms CAN cycle).
pub(crate) const MAX_HZ: f64 = 500.0;

/// The tool's turn, at most (degrees per second), and how fast it gets there (degrees per
/// second squared).
pub(crate) const TURN_SPEED_DEG_S: f64 = 90.0;
pub(crate) const TURN_ACCEL_DEG_S2: f64 = 360.0;
/// The joints are planned within this share of their limits.
pub(crate) const DYNAMICS_MARGIN: f64 = 0.95;

/// The path is first traced every this many mm and degrees, to follow the arm's pose along
/// it and to find where it cannot go.
const TRACE_MM: f64 = 1.0;
const TRACE_DEG: f64 = 1.0;
const MAX_TRACE: usize = 20_000;
/// A joint turning more than this between two traced points (at most 1 mm and 1° apart)
/// means the arm changes its pose: it passes a pose it cannot hold.
const MAX_JUMP_DEG: f64 = 10.0;
/// Shorter than this and turning less than this, the move goes nowhere.
const TINY_MM: f64 = 1e-4;
const TINY_DEG: f64 = 1e-4;
/// The end of an arc may lie off its circle by this share of the radius.
const ARC_RADIUS_SLACK: f64 = 0.05;
/// How many times the profile is slowed down before giving up.
const MAX_ROUNDS: usize = 40;

/// How fast each joint may turn (degrees per second) and change its speed (degrees per
/// second squared).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct JointDynamics {
    pub velocity: [f64; 6],
    pub acceleration: [f64; 6],
}

impl JointDynamics {
    /// The Elbot firmware's defaults.
    pub(crate) const ELBOT_DEFAULT: Self = Self {
        velocity: [180.0, 180.0, 180.0, 250.0, 250.0, 360.0],
        acceleration: [800.0; 6],
    };
}

/// A planned move: joint samples `1 / hz` apart, the first the joints the move starts from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TipPlan {
    /// Joint angles (degrees), J1..J6.
    pub samples: Vec<[f64; 6]>,
    pub hz: f64,
    pub duration_s: f64,
    /// How far the tip goes (mm) and how far the tool turns (degrees).
    pub path_mm: f64,
    pub turn_deg: f64,
}

/// The tip's path between its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TipShape {
    Line,
    /// An arc in the XY plane about the point `centre_offset` (I J, mm) from the start, Z
    /// changing evenly; `clockwise` seen from above (G02).
    Arc {
        centre_offset: [f64; 2],
        clockwise: bool,
    },
}

fn mul(a: &Rotation, b: &Rotation) -> Rotation {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn apply(a: &Rotation, v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i][0] * v[0] + a[i][1] * v[1] + a[i][2] * v[2])
}

fn transpose(a: &Rotation) -> Rotation {
    [0, 1, 2].map(|i| [a[0][i], a[1][i], a[2][i]])
}

/// The axis and angle (radians) of a rotation.
fn axis_angle(r: &Rotation) -> ([f64; 3], f64) {
    let cos = ((r[0][0] + r[1][1] + r[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0);
    let angle = cos.acos();
    if angle < 1e-9 {
        return ([0.0, 0.0, 1.0], 0.0);
    }
    if (PI - angle) < 1e-6 {
        // Half a turn: the axis is the column of `R + I` with the largest length.
        let k = (0..3)
            .max_by(|&a, &b| r[a][a].total_cmp(&r[b][b]))
            .unwrap_or(0);
        let col = [0, 1, 2].map(|i| r[i][k] + if i == k { 1.0 } else { 0.0 });
        let n = (col[0] * col[0] + col[1] * col[1] + col[2] * col[2]).sqrt();
        return (col.map(|v| v / n), angle);
    }
    let s = 2.0 * angle.sin();
    (
        [
            (r[2][1] - r[1][2]) / s,
            (r[0][2] - r[2][0]) / s,
            (r[1][0] - r[0][1]) / s,
        ],
        angle,
    )
}

/// The rotation of `angle` radians about a unit `axis`.
fn about(axis: [f64; 3], angle: f64) -> Rotation {
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    let [x, y, z] = axis;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ]
}

fn num(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    let r = if r == 0.0 { 0.0 } else { r };
    if r == r.trunc() {
        format!("{r:.0}")
    } else {
        format!("{r:.1}")
    }
}

fn point(p: [f64; 3]) -> String {
    format!("X{} Y{} Z{}", num(p[0]), num(p[1]), num(p[2]))
}

/// Where the tip of `tool` is for the flange at `at` turned `r`.
fn tip_of(at: [f64; 3], r: &Rotation, tool: [f64; 3]) -> [f64; 3] {
    let d = apply(r, tool);
    [0, 1, 2].map(|i| at[i] + d[i])
}

#[derive(Clone, Copy, Debug)]
enum Curve {
    Line,
    /// A spiral that is a circle when `r0 == r1`: angle `a0 + sweep · s`.
    Arc {
        centre: [f64; 2],
        r0: f64,
        r1: f64,
        a0: f64,
        sweep: f64,
    },
}

/// The tip's path and the tool's turn along it, `s` from 0 to 1.
struct Path {
    tool: [f64; 3],
    from: [f64; 3],
    to: [f64; 3],
    end: ToolPose,
    curve: Curve,
    start_turn: Rotation,
    axis: [f64; 3],
    angle: f64,
    /// The length used for timing (mm): the path's own, or a little more on a spiral.
    length: f64,
}

impl Path {
    fn new(
        geometry: &ArmGeometry,
        tool: [f64; 3],
        start_joints: &[f64; 6],
        end: ToolPose,
        shape: TipShape,
    ) -> Result<Self, String> {
        let (flange, start_turn) = geometry.forward_rotation(start_joints);
        let from = tip_of(flange, &start_turn, tool);
        Self::between(tool, from, start_turn, end, shape)
    }

    /// The tip going from `from`, the tool turned `start_turn`, to `end`.
    fn between(
        tool: [f64; 3],
        from: [f64; 3],
        start_turn: Rotation,
        end: ToolPose,
        shape: TipShape,
    ) -> Result<Self, String> {
        let to = end.at;
        let (axis, angle) = axis_angle(&mul(&transpose(&start_turn), &rotation(end.turn)));
        let dz = to[2] - from[2];
        let (curve, length) = match shape {
            TipShape::Line => (
                Curve::Line,
                (0..3)
                    .map(|i| (to[i] - from[i]).powi(2))
                    .sum::<f64>()
                    .sqrt(),
            ),
            TipShape::Arc {
                centre_offset,
                clockwise,
            } => {
                let centre = [from[0] + centre_offset[0], from[1] + centre_offset[1]];
                let r0 = centre_offset[0].hypot(centre_offset[1]);
                if r0 < 1e-3 {
                    return Err("the arc has no radius: its centre (I J) is where it starts".into());
                }
                let r1 = (to[0] - centre[0]).hypot(to[1] - centre[1]);
                if (r1 - r0).abs() > ARC_RADIUS_SLACK * r0.max(1.0) {
                    return Err(format!(
                        "the end of the arc is not on its circle: {} mm from the centre, the start {} mm",
                        num(r1),
                        num(r0)
                    ));
                }
                let a0 = (from[1] - centre[1]).atan2(from[0] - centre[0]);
                let a1 = (to[1] - centre[1]).atan2(to[0] - centre[0]);
                let same = (from[0] - to[0]).hypot(from[1] - to[1]) < 1e-6;
                let turn = if same {
                    TAU
                } else if clockwise {
                    (a0 - a1).rem_euclid(TAU)
                } else {
                    (a1 - a0).rem_euclid(TAU)
                };
                let sweep = if clockwise { -turn } else { turn };
                let along = r0.max(r1) * turn;
                let length = (along * along + (r1 - r0).powi(2) + dz * dz).sqrt();
                (
                    Curve::Arc {
                        centre,
                        r0,
                        r1,
                        a0,
                        sweep,
                    },
                    length,
                )
            }
        };
        Ok(Self {
            tool,
            from,
            to,
            end,
            curve,
            start_turn,
            axis,
            angle,
            length,
        })
    }

    fn turn_deg(&self) -> f64 {
        self.angle.to_degrees()
    }

    /// The tip at `s`.
    fn tip(&self, s: f64) -> [f64; 3] {
        if s >= 1.0 {
            return self.to;
        }
        match self.curve {
            Curve::Line => [0, 1, 2].map(|i| self.from[i] + (self.to[i] - self.from[i]) * s),
            Curve::Arc {
                centre,
                r0,
                r1,
                a0,
                sweep,
            } => {
                let a = a0 + sweep * s;
                let r = r0 + (r1 - r0) * s;
                [
                    centre[0] + r * a.cos(),
                    centre[1] + r * a.sin(),
                    self.from[2] + (self.to[2] - self.from[2]) * s,
                ]
            }
        }
    }

    /// The flange pose that puts the tip at `s`.
    fn flange(&self, s: f64) -> ToolPose {
        if s >= 1.0 {
            let r = rotation(self.end.turn);
            let d = apply(&r, self.tool);
            return ToolPose {
                at: [0, 1, 2].map(|i| self.end.at[i] - d[i]),
                turn: self.end.turn,
            };
        }
        let r = mul(&self.start_turn, &about(self.axis, self.angle * s));
        let tip = self.tip(s);
        let d = apply(&r, self.tool);
        ToolPose {
            at: [0, 1, 2].map(|i| tip[i] - d[i]),
            turn: turn_of(&r),
        }
    }

    fn going(&self) -> String {
        let how = match self.curve {
            Curve::Line if self.length < TINY_MM => "turn on the spot at",
            Curve::Line => "go straight from",
            Curve::Arc { .. } => "follow the arc from",
        };
        if self.length < TINY_MM {
            format!("the tool cannot {how} {}", point(self.from))
        } else {
            format!(
                "the tool cannot {how} {} to {}",
                point(self.from),
                point(self.to)
            )
        }
    }

    /// Where `s` is, for an error.
    fn place(&self, s: f64) -> String {
        if self.length < TINY_MM {
            format!("{}° into the turn", num(self.turn_deg() * s))
        } else {
            format!("{}, {} mm along", point(self.tip(s)), num(self.length * s))
        }
    }

    /// The joints at `s`, the solution closest to `near`.
    fn solve(&self, geometry: &ArmGeometry, s: f64, near: &[f64; 6]) -> Result<[f64; 6], String> {
        let pose = self.flange(s);
        let Some(mut q) = geometry.inverse(&pose, near) else {
            if s >= 1.0 {
                let t = self.end.turn;
                return Err(format!(
                    "the arm cannot reach the tool's tip at {} W{} U{} V{}",
                    point(self.to),
                    num(t[0]),
                    num(t[1]),
                    num(t[2])
                ));
            }
            return Err(format!(
                "{}: the arm cannot reach the tip at {}",
                self.going(),
                self.place(s)
            ));
        };
        for (i, v) in q.iter_mut().enumerate() {
            *v = v.clamp(geometry.min[i], geometry.max[i]);
        }
        Ok(q)
    }

    fn jump(&self, s: f64, joint: usize, by: f64) -> String {
        format!(
            "{}: near {}, it passes too close to a pose the arm cannot hold (joint {} would turn {}° at once)",
            self.going(),
            self.place(s),
            joint + 1,
            num(by)
        )
    }

    /// The joints along the path every [`TRACE_MM`] and [`TRACE_DEG`], from `start`.
    fn trace(&self, geometry: &ArmGeometry, start: [f64; 6]) -> Result<Vec<[f64; 6]>, String> {
        let count = ((self.length / TRACE_MM)
            .max(self.turn_deg() / TRACE_DEG)
            .ceil() as usize)
            .clamp(2, MAX_TRACE);
        let mut out = Vec::with_capacity(count + 1);
        out.push(start);
        for k in 1..=count {
            let s = k as f64 / count as f64;
            let near = out[k - 1];
            let q = self.solve(geometry, s, &near)?;
            if let Some((joint, by)) = biggest_change(&near, &q) {
                return Err(self.jump(s, joint, by));
            }
            out.push(q);
        }
        Ok(out)
    }
}

/// The joint that changes most from `a` to `b` and by how much, when that is more than
/// [`MAX_JUMP_DEG`].
fn biggest_change(a: &[f64; 6], b: &[f64; 6]) -> Option<(usize, f64)> {
    (0..6)
        .map(|i| (i, (b[i] - a[i]).abs()))
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .filter(|(_, by)| *by > MAX_JUMP_DEG)
}

/// The traced joints at `s`, between the traced points.
fn traced_at(trace: &[[f64; 6]], s: f64) -> [f64; 6] {
    let n = trace.len() - 1;
    let x = (s * n as f64).clamp(0.0, n as f64);
    let i = (x.floor() as usize).min(n - 1);
    let f = x - i as f64;
    [0, 1, 2, 3, 4, 5].map(|j| trace[i][j] + (trace[i + 1][j] - trace[i][j]) * f)
}

/// The path parameter over time: half a cosine up to `speed`, level, half a cosine down.
#[derive(Clone, Copy, Debug)]
struct Profile {
    speed: f64,
    ramp: f64,
    level: f64,
}

impl Profile {
    /// From `s = 0` to 1 at rest at both ends, the speed of `s` within `speed` and its
    /// acceleration within `accel` (its peak, mid-ramp).
    fn new(speed: f64, accel: f64) -> Self {
        // v(t) = V/2 · (1 − cos(π t / T)): the peak acceleration is π V / (2 T), the ramp
        // covers V T / 2.
        let mut v = speed;
        let mut ramp = PI * v / (2.0 * accel);
        let covered = v * ramp / 2.0;
        let level = if 2.0 * covered > 1.0 {
            v = (2.0 * accel / PI).sqrt();
            ramp = PI * v / (2.0 * accel);
            0.0
        } else {
            (1.0 - 2.0 * covered) / v
        };
        Self {
            speed: v,
            ramp,
            level,
        }
    }

    fn duration(&self) -> f64 {
        2.0 * self.ramp + self.level
    }

    fn ramp_at(&self, t: f64) -> f64 {
        self.speed / 2.0 * (t - self.ramp / PI * (PI * t / self.ramp).sin())
    }

    fn at(&self, t: f64) -> f64 {
        let covered = self.speed * self.ramp / 2.0;
        let s = if t <= self.ramp {
            self.ramp_at(t.max(0.0))
        } else if t <= self.ramp + self.level {
            covered + self.speed * (t - self.ramp)
        } else {
            1.0 - self.ramp_at((self.duration() - t).max(0.0))
        };
        s.clamp(0.0, 1.0)
    }
}

/// The highest velocity and acceleration of each joint (degrees per second, per second
/// squared) in samples `1 / hz` apart, as the firmware measures them: the finite differences
/// of the samples and the extrema of the Hermite curve it plays between them (at rest at both
/// ends).
pub(crate) fn joint_peaks(samples: &[[f64; 6]], hz: f64) -> ([f64; 6], [f64; 6]) {
    let mut velocity = [0.0_f64; 6];
    let mut acceleration = [0.0_f64; 6];
    let n = samples.len();
    if n < 2 {
        return (velocity, acceleration);
    }
    for axis in 0..6 {
        let p = |i: usize| samples[i][axis];
        let tangent = |i: usize| -> f64 {
            if i == 0 || i == n - 1 {
                return 0.0;
            }
            let (left, right) = (p(i) - p(i - 1), p(i + 1) - p(i));
            if left * right <= 0.0 {
                0.0
            } else {
                2.0 * left * right / (left + right)
            }
        };
        let (mut v_max, mut a_max) = (0.0_f64, 0.0_f64);
        for i in 0..n - 1 {
            let d = p(i + 1) - p(i);
            let (m, k) = (tangent(i), tangent(i + 1));
            let b = 3.0 * d - 2.0 * m - k;
            let a = m + k - 2.0 * d;
            let mut v = m.abs().max(k.abs()).max(d.abs());
            if a != 0.0 {
                let u = -b / (3.0 * a);
                if u > 0.0 && u < 1.0 {
                    v = v.max((m + u * (2.0 * b + 3.0 * a * u)).abs());
                }
            }
            v_max = v_max.max(v);
            a_max = a_max.max((2.0 * b).abs()).max((2.0 * b + 6.0 * a).abs());
            if i >= 1 {
                a_max = a_max.max((p(i + 1) - 2.0 * p(i) + p(i - 1)).abs());
            }
        }
        velocity[axis] = v_max * hz;
        acceleration[axis] = a_max * hz * hz;
    }
    (velocity, acceleration)
}

/// Plan the tip of `tool` (in the flange's frame, mm) going from where `start_joints`
/// (degrees) put it to `end` (a tip pose), straight or on the arc, the tool turning evenly on
/// the way. `speed_mm_s` and `accel_mm_s2` bound the tip along its path; `hz` is the sample
/// rate.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_tip(
    geometry: &ArmGeometry,
    tool: [f64; 3],
    start_joints: [f64; 6],
    end: ToolPose,
    shape: TipShape,
    speed_mm_s: f64,
    accel_mm_s2: f64,
    hz: f64,
    dynamics: &JointDynamics,
) -> Result<TipPlan, String> {
    check_inputs(
        geometry,
        tool,
        &start_joints,
        std::iter::once(&end),
        speed_mm_s,
        accel_mm_s2,
        hz,
        dynamics,
    )?;
    let path = Path::new(geometry, tool, &start_joints, end, shape)?;
    let turn_deg = path.turn_deg();
    if path.length < TINY_MM && turn_deg < TINY_DEG {
        return Ok(TipPlan {
            samples: vec![start_joints; 2],
            hz,
            duration_s: 1.0 / hz,
            path_mm: 0.0,
            turn_deg: 0.0,
        });
    }
    // An end out of reach says so, before where along the way the arm gives up.
    if geometry
        .solutions(&path.flange(1.0), &start_joints)
        .is_empty()
    {
        path.solve(geometry, 1.0, &start_joints)?;
    }
    let trace = path.trace(geometry, start_joints)?;

    // The bounds of ds/dt and d²s/dt²: the tip, the turn, then the joints at first order.
    let (mut speed, mut accel) = (f64::INFINITY, f64::INFINITY);
    if path.length >= TINY_MM {
        speed = speed.min(speed_mm_s / path.length);
        accel = accel.min(accel_mm_s2 / path.length);
    }
    if turn_deg >= TINY_DEG {
        speed = speed.min(TURN_SPEED_DEG_S / turn_deg);
        accel = accel.min(TURN_ACCEL_DEG_S2 / turn_deg);
    }
    let steps = (trace.len() - 1) as f64;
    for j in 0..6 {
        let slope = trace
            .windows(2)
            .map(|w| (w[1][j] - w[0][j]).abs() * steps)
            .fold(0.0, f64::max);
        if slope > 0.0 {
            speed = speed.min(DYNAMICS_MARGIN * dynamics.velocity[j] / slope);
            accel = accel.min(DYNAMICS_MARGIN * dynamics.acceleration[j] / slope);
        }
    }

    let mut limiting: Option<usize> = None;
    for _ in 0..MAX_ROUNDS {
        let profile = Profile::new(speed, accel);
        let intervals = (profile.duration() * hz - 1e-9).ceil().max(1.0);
        if intervals + 1.0 > MAX_SAMPLES as f64 {
            let seconds = intervals / hz;
            let room = (MAX_SAMPLES - 1) as f64 / hz;
            let why = match limiting {
                Some(j) if path.length >= TINY_MM => format!(
                    " (joint {} holds the tip to {} mm/s: the path passes close to a pose the arm cannot hold well)",
                    j + 1,
                    num(profile.speed * path.length)
                ),
                Some(j) => format!(" (joint {} holds it back)", j + 1),
                None => String::new(),
            };
            return Err(format!(
                "the move takes {} s{why}, longer than one joint buffer holds ({} s at {} samples a second): split it or speed it up",
                num(seconds),
                num(room),
                num(hz)
            ));
        }
        let n = intervals as usize;
        let total = profile.duration();
        let mut samples = Vec::with_capacity(n + 1);
        samples.push(start_joints);
        for k in 1..=n {
            let s = if k == n {
                1.0
            } else {
                profile.at(k as f64 * total / n as f64)
            };
            let near = traced_at(&trace, s);
            let q = path.solve(geometry, s, &near)?;
            if let Some((joint, by)) = biggest_change(&near, &q) {
                return Err(path.jump(s, joint, by));
            }
            samples.push(q);
        }

        let (velocity, acceleration) = joint_peaks(&samples, hz);
        let mut worst = 0.0_f64;
        for j in 0..6 {
            let over_v = velocity[j] / (DYNAMICS_MARGIN * dynamics.velocity[j]);
            let over_a = (acceleration[j] / (DYNAMICS_MARGIN * dynamics.acceleration[j])).sqrt();
            let over = over_v.max(over_a);
            if over > worst {
                worst = over;
                if over > 1.0 {
                    limiting = Some(j);
                }
            }
        }
        if worst <= 1.0 {
            return Ok(TipPlan {
                samples,
                hz,
                duration_s: n as f64 / hz,
                path_mm: path.length,
                turn_deg,
            });
        }
        // Slow the whole profile down evenly: a time scale `k` divides the speeds by `k` and
        // the accelerations by `k²`.
        let k = worst * 1.01;
        speed /= k;
        accel /= k * k;
    }
    Err(format!(
        "{}: the joints cannot keep within their limits on this path",
        path.going()
    ))
}

/// What every plan needs: speeds, a sample rate and numbers that are numbers, and a start
/// within the joints' limits.
#[allow(clippy::too_many_arguments)]
fn check_inputs<'a>(
    geometry: &ArmGeometry,
    tool: [f64; 3],
    start_joints: &[f64; 6],
    mut ends: impl Iterator<Item = &'a ToolPose>,
    speed_mm_s: f64,
    accel_mm_s2: f64,
    hz: f64,
    dynamics: &JointDynamics,
) -> Result<(), String> {
    let positive = |v: f64| v.is_finite() && v > 0.0;
    if !positive(speed_mm_s) || !positive(accel_mm_s2) {
        return Err("the move needs a speed and an acceleration above 0".into());
    }
    if !positive(hz) || hz > MAX_HZ {
        return Err(format!(
            "the joint buffer plays between 0 and {} samples a second, not {}",
            num(MAX_HZ),
            num(hz)
        ));
    }
    if !(0..6).all(|i| positive(dynamics.velocity[i]) && positive(dynamics.acceleration[i])) {
        return Err("every joint needs a speed and an acceleration limit above 0".into());
    }
    let finite = |v: &[f64]| v.iter().all(|x| x.is_finite());
    if !finite(start_joints) || !finite(&tool) || ends.any(|e| !finite(&e.at) || !finite(&e.turn)) {
        return Err("the move has a number that is not a number".into());
    }
    if let Some(i) = (0..6).find(|&i| {
        start_joints[i] < geometry.min[i] - 1e-3 || start_joints[i] > geometry.max[i] + 1e-3
    }) {
        return Err(format!(
            "joint {} is at {}°, outside its limits ({}° to {}°): the move cannot start there",
            i + 1,
            num(start_joints[i]),
            num(geometry.min[i]),
            num(geometry.max[i])
        ));
    }
    Ok(())
}

/// The samples as the firmware reads them, 32 bytes each, little-endian: J1..J6 in radians
/// (f32), the speed (f32, 0), the dwell (u16, 0), the flags (u8, 0) and a spare byte (0).
pub(crate) fn encode_samples(samples: &[[f64; 6]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * SAMPLE_BYTES);
    for q in samples {
        for v in q {
            out.extend_from_slice(&(v.to_radians() as f32).to_le_bytes());
        }
        out.extend_from_slice(&0.0_f32.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.push(0);
        out.push(0);
    }
    out
}

/// CRC-16/CCITT-FALSE: polynomial 0x1021, start 0xFFFF, not reflected, no final XOR.
pub(crate) fn crc16_ccitt_false(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for byte in data {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Elbot's geometry, as `profiles/elbot.toml` gives it.
    pub(super) fn elbot() -> ArmGeometry {
        ArmGeometry {
            a: [140.0, 460.0, 100.0, 0.0, 0.0, 0.0],
            d: [315.0, 0.0, 0.0, 600.0, 0.0, -115.0],
            alpha: [90.0, 0.0, 90.0, -90.0, -90.0, 0.0],
            offset: [0.0, 90.0, 0.0, 0.0, 0.0, 0.0],
            direction: [1.0, 1.0, 1.0, 1.0, 1.0, -1.0],
            base_turn: 90.0,
            tool: [[0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
            min: [-170.0, -85.0, -80.0, -160.0, -125.0, -360.0],
            max: [170.0, 135.0, 90.0, 160.0, 125.0, 360.0],
        }
    }

    /// The profile's Ready pose: the tool straight down at X0 Y740 Z760.
    pub(super) const READY: [f64; 6] = [0.0, 0.0, 0.0, 0.0, -90.0, 0.0];
    pub(super) const TOOL: [f64; 3] = [40.0, 0.0, 150.0];
    const HZ: f64 = 100.0;

    fn tip(arm: &ArmGeometry, q: &[f64; 6], tool: [f64; 3]) -> [f64; 3] {
        let (at, r) = arm.forward_rotation(q);
        tip_of(at, &r, tool)
    }

    pub(super) fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
    }

    /// How far `p` lies from the segment `a`–`b`.
    fn off_line(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
        let ab = [0, 1, 2].map(|i| b[i] - a[i]);
        let len2: f64 = ab.iter().map(|v| v * v).sum();
        let t = if len2 == 0.0 {
            0.0
        } else {
            ((0..3).map(|i| (p[i] - a[i]) * ab[i]).sum::<f64>() / len2).clamp(0.0, 1.0)
        };
        distance(p, [0, 1, 2].map(|i| a[i] + ab[i] * t))
    }

    fn midpoint(a: &[f64; 6], b: &[f64; 6]) -> [f64; 6] {
        [0, 1, 2, 3, 4, 5].map(|i| (a[i] + b[i]) / 2.0)
    }

    /// The worst distance of the samples' tips, and of the tips halfway between samples,
    /// from a path.
    fn deviations(
        arm: &ArmGeometry,
        plan: &TipPlan,
        tool: [f64; 3],
        off: impl Fn([f64; 3]) -> f64,
    ) -> (f64, f64) {
        let at = plan
            .samples
            .iter()
            .map(|q| off(tip(arm, q, tool)))
            .fold(0.0, f64::max);
        let between = plan
            .samples
            .windows(2)
            .map(|w| off(tip(arm, &midpoint(&w[0], &w[1]), tool)))
            .fold(0.0, f64::max);
        (at, between)
    }

    fn turn_close(arm: &ArmGeometry, q: &[f64; 6], turn: [f64; 3]) -> bool {
        let (_, r) = arm.forward_rotation(q);
        let want = rotation(turn);
        (0..3).all(|i| (0..3).all(|j| (r[i][j] - want[i][j]).abs() < 1e-6))
    }

    fn line_case(speed: f64, accel: f64) -> (ArmGeometry, ToolPose, [f64; 3], TipPlan) {
        line_to([150.0, -60.0, -100.0], 90.0, speed, accel)
    }

    /// From Ready, the tip `by` mm away, the tool turned `v` degrees about Z.
    fn line_to(
        by: [f64; 3],
        v: f64,
        speed: f64,
        accel: f64,
    ) -> (ArmGeometry, ToolPose, [f64; 3], TipPlan) {
        let arm = elbot();
        let from = tip(&arm, &READY, TOOL);
        let end = ToolPose {
            at: [0, 1, 2].map(|i| from[i] + by[i]),
            turn: [180.0, 0.0, v],
        };
        let plan = plan_tip(
            &arm,
            TOOL,
            READY,
            end,
            TipShape::Line,
            speed,
            accel,
            HZ,
            &JointDynamics::ELBOT_DEFAULT,
        )
        .expect("the line is reachable");
        (arm, end, from, plan)
    }

    #[test]
    fn a_turning_tool_keeps_its_tip_on_the_line() {
        let (arm, end, from, plan) = line_case(100.0, 500.0);
        assert_eq!(plan.samples[0], READY);
        let last = plan.samples.last().unwrap();
        assert!(distance(tip(&arm, last, TOOL), end.at) < 0.01);
        assert!(turn_close(&arm, last, end.turn));
        assert!((plan.turn_deg - 90.0).abs() < 1e-6, "{}", plan.turn_deg);
        let (at, between) = deviations(&arm, &plan, TOOL, |p| off_line(p, from, end.at));
        eprintln!(
            "line: {} samples, {:.2} s, {:.1} mm, off the line {at:.2e} mm, between {between:.4} mm",
            plan.samples.len(),
            plan.duration_s,
            plan.path_mm
        );
        assert!(at < 0.05, "{at}");
        assert!(between < 0.5, "{between}");
        // The firmware's own move, the flange straight, would swing the tip off the line.
        let start = arm.forward(&READY);
        let flange_end = ToolPose {
            at: {
                let d = apply(&rotation(end.turn), TOOL);
                [0, 1, 2].map(|i| end.at[i] - d[i])
            },
            turn: end.turn,
        };
        let swing = ArmGeometry::straight(&start, &flange_end, 20)
            .iter()
            .map(|p| off_line(tip_of(p.at, &rotation(p.turn), TOOL), from, end.at))
            .fold(0.0, f64::max);
        eprintln!("line: the flange run straight takes the tip {swing:.1} mm off");
        assert!(swing > 5.0, "{swing}");
    }

    #[test]
    fn an_arc_keeps_its_tip_on_the_arc() {
        let arm = elbot();
        let tool = [0.0, 30.0, 100.0];
        let from = tip(&arm, &READY, tool);
        let (i, j) = (-80.0, 0.0);
        let centre = [from[0] + i, from[1] + j];
        let r = 80.0_f64;
        // A quarter turn clockwise seen from above (G02), down 20 mm, the tool turning 45°.
        let a0 = (from[1] - centre[1]).atan2(from[0] - centre[0]);
        let a1 = a0 - PI / 2.0;
        let end = ToolPose {
            at: [
                centre[0] + r * a1.cos(),
                centre[1] + r * a1.sin(),
                from[2] - 20.0,
            ],
            turn: [180.0, 0.0, 45.0],
        };
        let plan = plan_tip(
            &arm,
            tool,
            READY,
            end,
            TipShape::Arc {
                centre_offset: [i, j],
                clockwise: true,
            },
            150.0,
            800.0,
            HZ,
            &JointDynamics::ELBOT_DEFAULT,
        )
        .expect("the arc is reachable");
        assert_eq!(plan.samples[0], READY);
        assert!(distance(tip(&arm, plan.samples.last().unwrap(), tool), end.at) < 0.01);
        let off_arc = |p: [f64; 3]| {
            let radius = (p[0] - centre[0]).hypot(p[1] - centre[1]);
            let a = (p[1] - centre[1]).atan2(p[0] - centre[0]);
            // Clockwise from a0: how far along, 0 to 1.
            let f = ((a0 - a).rem_euclid(TAU) / (PI / 2.0)).min(1.0);
            let z = from[2] - 20.0 * f;
            (radius - r).hypot(p[2] - z)
        };
        let (at, between) = deviations(&arm, &plan, tool, off_arc);
        eprintln!(
            "arc: {} samples, {:.2} s, {:.1} mm, off the arc {at:.2e} mm, between {between:.4} mm",
            plan.samples.len(),
            plan.duration_s,
            plan.path_mm
        );
        assert!(at < 0.05, "{at}");
        assert!(between < 0.5, "{between}");
        // It went clockwise: the quarter point lies between the ends on that side.
        let mid = tip(&arm, &plan.samples[plan.samples.len() / 2], tool);
        let a = (mid[1] - centre[1]).atan2(mid[0] - centre[0]);
        assert!((a0 - a).rem_euclid(TAU) < PI / 2.0, "{a}");
    }

    #[test]
    fn a_turn_on_the_spot_keeps_the_tip_still() {
        let arm = elbot();
        let from = tip(&arm, &READY, TOOL);
        let end = ToolPose {
            at: from,
            turn: [180.0, 0.0, 90.0],
        };
        let plan = plan_tip(
            &arm,
            TOOL,
            READY,
            end,
            TipShape::Line,
            100.0,
            500.0,
            HZ,
            &JointDynamics::ELBOT_DEFAULT,
        )
        .expect("the turn is reachable");
        let (at, between) = deviations(&arm, &plan, TOOL, |p| distance(p, from));
        eprintln!(
            "turn: {} samples, {:.2} s, the tip moves {at:.2e} mm, between {between:.4} mm",
            plan.samples.len(),
            plan.duration_s
        );
        assert!(at < 0.05, "{at}");
        assert!(between < 0.5, "{between}");
        assert!(turn_close(&arm, plan.samples.last().unwrap(), end.turn));
        // Timed by the turn's own limits: 90° at 90°/s and 360°/s², more than a second.
        assert!(plan.duration_s > 1.0, "{}", plan.duration_s);
        let rates: Vec<f64> = plan
            .samples
            .windows(2)
            .map(|w| {
                let (_, a) = arm.forward_rotation(&w[0]);
                let (_, b) = arm.forward_rotation(&w[1]);
                axis_angle(&mul(&transpose(&a), &b)).1.to_degrees() * HZ
            })
            .collect();
        let fastest = rates.iter().fold(0.0_f64, |a, b| a.max(*b));
        assert!(fastest <= TURN_SPEED_DEG_S * 1.001, "{fastest}");
    }

    fn check_dynamics(arm: &ArmGeometry, plan: &TipPlan, tool: [f64; 3], speed: f64, accel: f64) {
        let tips: Vec<[f64; 3]> = plan.samples.iter().map(|q| tip(arm, q, tool)).collect();
        let speeds: Vec<f64> = tips.windows(2).map(|w| distance(w[0], w[1]) * HZ).collect();
        let fastest = speeds.iter().fold(0.0_f64, |a, b| a.max(*b));
        let hardest = speeds
            .windows(2)
            .map(|w| (w[1] - w[0]).abs() * HZ)
            .fold(0.0, f64::max);
        let (velocity, acceleration) = joint_peaks(&plan.samples, HZ);
        eprintln!(
            "tip at most {fastest:.1} mm/s, {hardest:.0} mm/s²; joints {velocity:.1?} °/s, {acceleration:.0?} °/s²"
        );
        assert!(fastest <= speed * 1.001, "{fastest}");
        assert!(hardest <= accel * 1.01, "{hardest}");
        let limits = JointDynamics::ELBOT_DEFAULT;
        for j in 0..6 {
            assert!(velocity[j] <= limits.velocity[j] * DYNAMICS_MARGIN + 1e-9);
            assert!(acceleration[j] <= limits.acceleration[j] * DYNAMICS_MARGIN + 1e-9);
        }
        // At rest at both ends.
        let n = plan.samples.len();
        for j in 0..6 {
            assert!((plan.samples[1][j] - plan.samples[0][j]).abs() * HZ < 1.0);
            assert!((plan.samples[n - 1][j] - plan.samples[n - 2][j]).abs() * HZ < 1.0);
        }
    }

    #[test]
    fn the_tip_and_the_joints_keep_within_their_limits() {
        let (arm, _, _, plan) = line_case(100.0, 500.0);
        check_dynamics(&arm, &plan, TOOL, 100.0, 500.0);
        // Asked far beyond what the joints can do, the move slows down to them.
        let (arm, end, from, fast) = line_to([-400.0, -200.0, 0.0], 0.0, 5000.0, 50000.0);
        check_dynamics(&arm, &fast, TOOL, 5000.0, 50000.0);
        let (velocity, acceleration) = joint_peaks(&fast.samples, HZ);
        let limits = JointDynamics::ELBOT_DEFAULT;
        let closest = (0..6)
            .map(|j| {
                (velocity[j] / limits.velocity[j]).max(acceleration[j] / limits.acceleration[j])
            })
            .fold(0.0, f64::max);
        assert!(closest > 0.85, "no joint near its limit: {closest}");
        let (at, between) = deviations(&arm, &fast, TOOL, |p| off_line(p, from, end.at));
        eprintln!(
            "fast line: {} samples, {:.2} s, off {at:.2e} mm, between {between:.4} mm",
            fast.samples.len(),
            fast.duration_s
        );
        assert!(at < 0.05 && between < 0.5, "{at} {between}");
    }

    #[test]
    fn an_end_out_of_reach_is_refused() {
        let arm = elbot();
        let end = ToolPose {
            at: [0.0, 1500.0, 300.0],
            turn: [180.0, 0.0, 0.0],
        };
        let err = plan_tip(
            &arm,
            TOOL,
            READY,
            end,
            TipShape::Line,
            100.0,
            500.0,
            HZ,
            &JointDynamics::ELBOT_DEFAULT,
        )
        .unwrap_err();
        eprintln!("{err}");
        assert!(
            err.contains("the arm cannot reach the tool's tip at X0 Y1500 Z300"),
            "{err}"
        );
        // Reachable at both ends, out of reach between them: past the arm's column.
        let down = [180.0, 0.0, 0.0];
        let flange_at = |p: [f64; 3]| {
            let d = apply(&rotation(down), TOOL);
            ToolPose {
                at: [0, 1, 2].map(|i| p[i] - d[i]),
                turn: down,
            }
        };
        let (a, b) = ([-400.0, 30.0, 350.0], [400.0, 30.0, 350.0]);
        let start = arm.inverse(&flange_at(a), &READY).expect("one end");
        assert!(
            arm.inverse(&flange_at(b), &start).is_some(),
            "the other end"
        );
        let err = plan_tip(
            &arm,
            TOOL,
            start,
            ToolPose { at: b, turn: down },
            TipShape::Line,
            100.0,
            500.0,
            HZ,
            &JointDynamics::ELBOT_DEFAULT,
        )
        .unwrap_err();
        eprintln!("{err}");
        assert!(
            err.starts_with("the tool cannot go straight from X-400 Y30 Z350 to X400 Y30 Z350: the arm cannot reach the tip at"),
            "{err}"
        );
    }

    #[test]
    fn a_wrist_that_would_flip_is_refused() {
        let arm = elbot();
        let start = [0.0, 0.0, 0.0, 150.0, -60.0, 0.0];
        // Joint 4 past its limit: the same pose has another wrist within the limits, half a
        // turn away.
        let beyond = [0.0, 0.0, 0.0, 175.0, -60.0, 0.0];
        let (at, r) = arm.forward_rotation(&beyond);
        let end = ToolPose {
            at: tip_of(at, &r, TOOL),
            turn: turn_of(&r),
        };
        assert!(arm.inverse(&arm.forward(&beyond), &start).is_some());
        let err = plan_tip(
            &arm,
            TOOL,
            start,
            end,
            TipShape::Line,
            100.0,
            500.0,
            HZ,
            &JointDynamics::ELBOT_DEFAULT,
        )
        .unwrap_err();
        eprintln!("{err}");
        assert!(
            err.contains("too close to a pose the arm cannot hold"),
            "{err}"
        );
    }

    #[test]
    fn a_move_too_long_for_one_buffer_is_refused() {
        let arm = elbot();
        let from = tip(&arm, &READY, TOOL);
        let end = ToolPose {
            at: [from[0] + 200.0, from[1], from[2]],
            turn: [180.0, 0.0, 0.0],
        };
        let err = plan_tip(
            &arm,
            TOOL,
            READY,
            end,
            TipShape::Line,
            1.0,
            500.0,
            HZ,
            &JointDynamics::ELBOT_DEFAULT,
        )
        .unwrap_err();
        eprintln!("{err}");
        assert!(err.contains("longer than one joint buffer holds"), "{err}");
    }

    #[test]
    fn bad_arguments_and_a_move_to_nowhere() {
        let arm = elbot();
        let from = tip(&arm, &READY, TOOL);
        let here = ToolPose {
            at: from,
            turn: [180.0, 0.0, 0.0],
        };
        let plan = |hz: f64, shape: TipShape, end: ToolPose| {
            plan_tip(
                &arm,
                TOOL,
                READY,
                end,
                shape,
                100.0,
                500.0,
                hz,
                &JointDynamics::ELBOT_DEFAULT,
            )
        };
        let still = plan(HZ, TipShape::Line, here).expect("nowhere is fine");
        assert_eq!(still.samples, vec![READY; 2]);
        assert!(plan(600.0, TipShape::Line, here).is_err());
        let off_circle = ToolPose {
            at: [from[0] - 50.0, from[1] + 70.0, from[2]],
            turn: here.turn,
        };
        let err = plan(
            HZ,
            TipShape::Arc {
                centre_offset: [-50.0, 0.0],
                clockwise: false,
            },
            off_circle,
        )
        .unwrap_err();
        assert!(err.contains("not on its circle"), "{err}");
    }

    #[test]
    fn samples_are_32_bytes_in_radians() {
        let bytes = encode_samples(&[[0.0, 90.0, -180.0, 45.0, 1.0, 360.0], [0.0; 6]]);
        assert_eq!(bytes.len(), 2 * SAMPLE_BYTES);
        let f = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        assert_eq!(f(0), 0.0);
        assert_eq!(f(4), std::f32::consts::FRAC_PI_2);
        assert_eq!(f(8), -std::f32::consts::PI);
        assert_eq!(f(12), std::f32::consts::FRAC_PI_4);
        assert_eq!(f(16), 1.0_f64.to_radians() as f32);
        assert_eq!(f(20), std::f32::consts::TAU);
        // Speed, dwell, flags and the spare byte are 0.
        assert!(bytes[24..32].iter().all(|b| *b == 0));
        assert!(bytes[32..].iter().all(|b| *b == 0));
    }

    #[test]
    fn the_crc_is_ccitt_false() {
        assert_eq!(crc16_ccitt_false(b"123456789"), 0x29B1);
        assert_eq!(crc16_ccitt_false(b""), 0xFFFF);
    }
}
