//! A path through several points played as one joint-buffer move (`PATH … | G01 … | G02 …`):
//! a glue bead along a contour goes on without stopping at every point.
//!
//! The tip follows each move in turn (a line, or an arc in the XY plane), the tool turning
//! evenly over each one. Its speed along the path is planned point by point:
//! - at most the path's speed, and the tool's turn at most [`TURN_SPEED_DEG_S`];
//! - on a corner, at most what a curve that cuts it by [`CORNER_MM`] allows at the path's
//!   acceleration (as a CNC planner's junction deviation): a gentle bend keeps the speed, a
//!   sharp corner slows down, a reversal stops; a turn of the tool that changes its rate
//!   slows down too;
//! - every joint within its speed and acceleration, first from the traced path, then
//!   measured on the samples as the firmware plays them: where a joint still goes too fast,
//!   the path slows down there, and only as a last resort everywhere;
//! - from rest to rest, the acceleration along the path within the path's.

use super::{
    biggest_change, check_inputs, joint_peaks, num, ArmGeometry, JointDynamics, Path, Rotation,
    TipPlan, TipShape, ToolPose, DYNAMICS_MARGIN, MAX_ROUNDS, MAX_SAMPLES, TINY_DEG, TINY_MM,
    TRACE_DEG, TRACE_MM, TURN_ACCEL_DEG_S2, TURN_SPEED_DEG_S,
};
use crate::arm::rotation;

/// The most moves in one path.
pub(crate) const MAX_MOVES: usize = 5000;
/// How far the tip may cut a sharp corner (mm): its speed there is what a curve that far
/// inside the corner allows at the path's acceleration.
const CORNER_MM: f64 = 0.05;
/// Moves meeting at less than this (degrees) go on as one line.
const STRAIGHT_DEG: f64 = 0.5;
/// The most traced points in one path (every [`TRACE_MM`] and [`TRACE_DEG`]).
const MAX_PATH_TRACE: usize = 100_000;
/// Rounds that slow the path where a joint goes too fast, before slowing it everywhere.
const LOCAL_ROUNDS: usize = 24;
/// Traced points on each side of a sample that went too fast, slowed with it.
const SLOW_SPREAD: usize = 4;

/// One move of a path: where the tip goes and how.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PathMove {
    pub end: ToolPose,
    pub shape: TipShape,
}

/// A move of the path that goes somewhere, with its share of the path parameter `u` (its
/// length in mm, or its turn in degrees for a turn on the spot).
struct Piece {
    path: Path,
    /// Its place in the moves given (for errors).
    index: usize,
    start_u: f64,
    len_u: f64,
    speed_u: f64,
    accel_u: f64,
}

impl Piece {
    fn moves(&self) -> bool {
        self.path.length >= TINY_MM
    }

    /// The tool's turn rate along `u`, in the robot's frame (degrees per unit of `u`).
    fn turn_rate(&self) -> [f64; 3] {
        let axis = super::apply(&self.path.start_turn, self.path.axis);
        let k = self.path.turn_deg() / self.len_u;
        axis.map(|a| a * k)
    }

    /// Which way the tip goes at `s` (a unit vector), from a short step along it.
    fn heading(&self, s: f64) -> [f64; 3] {
        const STEP: f64 = 1e-4;
        let (a, b) = if s >= 1.0 {
            (self.path.tip(1.0 - STEP), self.path.tip(1.0))
        } else {
            (self.path.tip(s), self.path.tip(s + STEP))
        };
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if n < 1e-12 {
            [0.0; 3]
        } else {
            d.map(|v| v / n)
        }
    }

    fn fail(&self, message: String) -> String {
        format!("move {} of the path: {message}", self.index + 1)
    }
}

/// A traced point: where along the path and the joints there.
#[derive(Clone, Copy)]
struct Traced {
    u: f64,
    piece: usize,
    s: f64,
    q: [f64; 6],
}

/// Plan the tip of `tool` through `moves` from where `start_joints` put it, as one move from
/// rest to rest at `speed_mm_s` (accelerating within `accel_mm_s2`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_path(
    geometry: &ArmGeometry,
    tool: [f64; 3],
    start_joints: [f64; 6],
    moves: &[PathMove],
    speed_mm_s: f64,
    accel_mm_s2: f64,
    hz: f64,
    dynamics: &JointDynamics,
) -> Result<TipPlan, String> {
    if moves.is_empty() {
        return Err("the path has no moves".into());
    }
    if moves.len() > MAX_MOVES {
        return Err(format!(
            "the path has {} moves, more than {MAX_MOVES}: split it",
            moves.len()
        ));
    }
    check_inputs(
        geometry,
        tool,
        &start_joints,
        moves.iter().map(|m| &m.end),
        speed_mm_s,
        accel_mm_s2,
        hz,
        dynamics,
    )?;

    // The moves that go somewhere, one after the other.
    let (flange, turn) = geometry.forward_rotation(&start_joints);
    let mut from = super::tip_of(flange, &turn, tool);
    let mut from_turn: Rotation = turn;
    let mut pieces: Vec<Piece> = Vec::new();
    let mut total_u = 0.0;
    for (index, m) in moves.iter().enumerate() {
        let path = Path::between(tool, from, from_turn, m.end, m.shape)
            .map_err(|e| format!("move {} of the path: {e}", index + 1))?;
        from = m.end.at;
        from_turn = rotation(m.end.turn);
        let turn_deg = path.turn_deg();
        if path.length < TINY_MM && turn_deg < TINY_DEG {
            continue;
        }
        let len_u = if path.length >= TINY_MM {
            path.length
        } else {
            turn_deg
        };
        let (mut speed_u, mut accel_u) = (f64::INFINITY, f64::INFINITY);
        if path.length >= TINY_MM {
            speed_u = speed_u.min(speed_mm_s * len_u / path.length);
            accel_u = accel_u.min(accel_mm_s2 * len_u / path.length);
        }
        if turn_deg >= TINY_DEG {
            speed_u = speed_u.min(TURN_SPEED_DEG_S * len_u / turn_deg);
            accel_u = accel_u.min(TURN_ACCEL_DEG_S2 * len_u / turn_deg);
        }
        pieces.push(Piece {
            path,
            index,
            start_u: total_u,
            len_u,
            speed_u,
            accel_u,
        });
        total_u += len_u;
    }
    if pieces.is_empty() {
        return Ok(TipPlan {
            samples: vec![start_joints; 2],
            hz,
            duration_s: 1.0 / hz,
            path_mm: 0.0,
            turn_deg: 0.0,
        });
    }

    let trace = trace(geometry, &pieces, start_joints)?;
    let n = trace.len();

    // The highest speed at each traced point and the acceleration over each step (index i:
    // the step from i - 1 to i), in units of `u` per second.
    let mut top = vec![f64::INFINITY; n];
    let mut accel = vec![f64::INFINITY; n];
    for i in 0..n {
        let piece = &pieces[trace[i].piece];
        top[i] = top[i].min(piece.speed_u);
        if i > 0 {
            accel[i] = piece.accel_u;
            let du = trace[i].u - trace[i - 1].u;
            for j in 0..6 {
                let slope = (trace[i].q[j] - trace[i - 1].q[j]).abs() / du;
                if slope > 1e-12 {
                    let v = DYNAMICS_MARGIN * dynamics.velocity[j] / slope;
                    top[i] = top[i].min(v);
                    top[i - 1] = top[i - 1].min(v);
                    accel[i] = accel[i].min(DYNAMICS_MARGIN * dynamics.acceleration[j] / slope);
                }
            }
        }
    }
    // Where one move meets the next.
    for i in 1..n - 1 {
        let (a, b) = (trace[i].piece, trace[i + 1].piece);
        if a == b || trace[i].s < 1.0 {
            continue;
        }
        top[i] = top[i].min(corner(&pieces[a], &pieces[b], accel_mm_s2, hz));
        top[i] = top[i].min(pieces[b].speed_u);
    }
    top[0] = 0.0;
    top[n - 1] = 0.0;

    let mut rounds = 0;
    loop {
        rounds += 1;
        let speed = speeds(&trace, &top, &accel);
        let samples = sample(geometry, &pieces, &trace, &speed, hz)?;
        let (velocity, acceleration) = joint_peaks(&samples.q, hz);
        let over = |v: f64, a: f64, j: usize| {
            (v / (DYNAMICS_MARGIN * dynamics.velocity[j]))
                .max((a / (DYNAMICS_MARGIN * dynamics.acceleration[j])).sqrt())
        };
        let worst = (0..6)
            .map(|j| over(velocity[j], acceleration[j], j))
            .fold(0.0, f64::max);
        if worst <= 1.0 {
            let path_mm = pieces.iter().map(|p| p.path.length).sum();
            let turn_deg = pieces.iter().map(|p| p.path.turn_deg()).sum();
            return Ok(TipPlan {
                duration_s: (samples.q.len() - 1) as f64 / hz,
                samples: samples.q,
                hz,
                path_mm,
                turn_deg,
            });
        }
        if rounds > MAX_ROUNDS + LOCAL_ROUNDS {
            let last = pieces.last().expect("a path has pieces");
            return Err(last.fail(
                "the joints cannot keep within their limits on this path: smooth its corners or slow it down".into(),
            ));
        }
        // Where the samples go too fast, slow the path down there.
        let mut slowed = false;
        if rounds <= LOCAL_ROUNDS {
            let q = &samples.q;
            for k in 1..q.len() - 1 {
                let f = (0..6)
                    .map(|j| {
                        let v = (q[k][j] - q[k - 1][j])
                            .abs()
                            .max((q[k + 1][j] - q[k][j]).abs())
                            * hz;
                        let a = (q[k + 1][j] - 2.0 * q[k][j] + q[k - 1][j]).abs() * hz * hz;
                        over(v, a, j)
                    })
                    .fold(0.0, f64::max);
                if f <= 1.0 {
                    continue;
                }
                let k_slow = f * 1.05;
                let (lo, hi) = (samples.u[k - 1], samples.u[k + 1]);
                let first = trace
                    .partition_point(|t| t.u < lo)
                    .saturating_sub(SLOW_SPREAD);
                let last = (trace.partition_point(|t| t.u <= hi) + SLOW_SPREAD).min(n);
                for i in first..last {
                    top[i] = top[i].min(speed[i] / k_slow);
                    accel[i] /= k_slow * k_slow;
                }
                slowed = true;
            }
        }
        if !slowed {
            // Only the curve between the samples goes too fast: slow everything evenly.
            let k = worst * 1.01;
            for i in 0..n {
                top[i] = top[i].min(speed[i]) / k;
                accel[i] /= k * k;
            }
        }
    }
}

/// The joints along the path every [`TRACE_MM`] and [`TRACE_DEG`] (at least two steps a
/// move), from `start`.
fn trace(geometry: &ArmGeometry, pieces: &[Piece], start: [f64; 6]) -> Result<Vec<Traced>, String> {
    let mut out = vec![Traced {
        u: 0.0,
        piece: 0,
        s: 0.0,
        q: start,
    }];
    for (k, piece) in pieces.iter().enumerate() {
        let count = ((piece.path.length / TRACE_MM)
            .max(piece.path.turn_deg() / TRACE_DEG)
            .ceil() as usize)
            .max(2);
        if out.len() + count > MAX_PATH_TRACE {
            return Err(format!(
                "the path is longer than one joint buffer plays (about {} m, or {} turns of the tool): split it",
                num(MAX_PATH_TRACE as f64 * TRACE_MM / 1000.0),
                num(MAX_PATH_TRACE as f64 * TRACE_DEG / 360.0)
            ));
        }
        for i in 1..=count {
            let s = i as f64 / count as f64;
            let near = out.last().expect("traced").q;
            let q = piece
                .path
                .solve(geometry, s, &near)
                .map_err(|e| piece.fail(e))?;
            if let Some((joint, by)) = biggest_change(&near, &q) {
                return Err(piece.fail(piece.path.jump(s, joint, by)));
            }
            out.push(Traced {
                u: piece.start_u + piece.len_u * s,
                piece: k,
                s,
                q,
            });
        }
    }
    Ok(out)
}

/// The highest speed (in `u` per second) where `a` meets `b`.
fn corner(a: &Piece, b: &Piece, accel_mm_s2: f64, hz: f64) -> f64 {
    let mut top = f64::INFINITY;
    match (a.moves(), b.moves()) {
        (true, true) => {
            let (d1, d2) = (a.heading(1.0), b.heading(0.0));
            let cos = (d1[0] * d2[0] + d1[1] * d2[1] + d1[2] * d2[2]).clamp(-1.0, 1.0);
            if cos.acos().to_degrees() > STRAIGHT_DEG {
                // The angle between going on and going back: half of it sets the curve.
                let sin_half = (0.5 * (1.0 + cos)).sqrt();
                top = if sin_half >= 1.0 - 1e-12 {
                    f64::INFINITY
                } else {
                    (accel_mm_s2 * CORNER_MM * sin_half / (1.0 - sin_half)).sqrt()
                };
            }
        }
        // The tip stops where the tool turns on the spot.
        (true, false) | (false, true) => return 0.0,
        (false, false) => {}
    }
    // A change in how fast the tool turns: at most what its acceleration gives in a sample.
    let (ra, rb) = (a.turn_rate(), b.turn_rate());
    let change =
        ((ra[0] - rb[0]).powi(2) + (ra[1] - rb[1]).powi(2) + (ra[2] - rb[2]).powi(2)).sqrt();
    if change > 1e-9 {
        top = top.min(TURN_ACCEL_DEG_S2 / hz / change);
    }
    top
}

/// The speed at each traced point: from rest to rest, within `top`, changing within `accel`.
fn speeds(trace: &[Traced], top: &[f64], accel: &[f64]) -> Vec<f64> {
    let n = trace.len();
    let mut v = top.to_vec();
    v[0] = 0.0;
    for i in 1..n {
        let du = trace[i].u - trace[i - 1].u;
        v[i] = v[i].min((v[i - 1] * v[i - 1] + 2.0 * accel[i] * du).sqrt());
    }
    v[n - 1] = 0.0;
    for i in (0..n - 1).rev() {
        let du = trace[i + 1].u - trace[i].u;
        v[i] = v[i].min((v[i + 1] * v[i + 1] + 2.0 * accel[i + 1] * du).sqrt());
    }
    v
}

/// The samples of a planned path: the joints, and where along the path each one is.
struct Samples {
    q: Vec<[f64; 6]>,
    u: Vec<f64>,
}

/// The joints every `1 / hz` s at the speeds `v` (the acceleration even over each traced
/// step), stretched a little so the end falls on a sample.
fn sample(
    geometry: &ArmGeometry,
    pieces: &[Piece],
    trace: &[Traced],
    v: &[f64],
    hz: f64,
) -> Result<Samples, String> {
    let n = trace.len();
    let mut t = vec![0.0; n];
    for i in 1..n {
        let du = trace[i].u - trace[i - 1].u;
        let sum = v[i - 1] + v[i];
        if sum <= 1e-12 {
            return Err(
                "the path stops between two of its points: a move is too short to plan".into(),
            );
        }
        t[i] = t[i - 1] + 2.0 * du / sum;
    }
    let total = t[n - 1];
    let intervals = (total * hz - 1e-9).ceil().max(1.0);
    if intervals + 1.0 > MAX_SAMPLES as f64 {
        return Err(format!(
            "the path takes {} s, longer than one joint buffer holds ({} s at {} samples a second): split it or speed it up",
            num(intervals / hz),
            num((MAX_SAMPLES - 1) as f64 / hz),
            num(hz)
        ));
    }
    let count = intervals as usize;
    let stretch = intervals / (total * hz);
    let mut q = Vec::with_capacity(count + 1);
    let mut us = Vec::with_capacity(count + 1);
    q.push(trace[0].q);
    us.push(0.0);
    let mut i = 1;
    for k in 1..=count {
        let (u, near) = if k == count {
            (trace[n - 1].u, trace[n - 1].q)
        } else {
            let at = k as f64 / hz / stretch;
            while i < n - 1 && t[i] < at {
                i += 1;
            }
            let du = trace[i].u - trace[i - 1].u;
            let dt = t[i] - t[i - 1];
            let tau = (at - t[i - 1]).clamp(0.0, dt);
            let (v0, v1) = (v[i - 1], v[i]);
            let a = (v1 * v1 - v0 * v0) / (2.0 * du);
            let u =
                (trace[i - 1].u + v0 * tau + 0.5 * a * tau * tau).clamp(trace[i - 1].u, trace[i].u);
            let f = if du > 0.0 {
                (u - trace[i - 1].u) / du
            } else {
                1.0
            };
            let near = [0, 1, 2, 3, 4, 5]
                .map(|j| trace[i - 1].q[j] + (trace[i].q[j] - trace[i - 1].q[j]) * f);
            (u, near)
        };
        // The move `u` falls in, and how far along it.
        let index = pieces
            .partition_point(|p| p.start_u + p.len_u < u)
            .min(pieces.len() - 1);
        let piece = &pieces[index];
        let s = ((u - piece.start_u) / piece.len_u).clamp(0.0, 1.0);
        let joints = piece
            .path
            .solve(geometry, s, &near)
            .map_err(|e| piece.fail(e))?;
        if let Some((joint, by)) = biggest_change(&near, &joints) {
            return Err(piece.fail(piece.path.jump(s, joint, by)));
        }
        q.push(joints);
        us.push(u);
    }
    Ok(Samples { q, u: us })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{elbot, READY, TOOL};
    use super::*;

    const HZ: f64 = 100.0;
    const DYN: JointDynamics = JointDynamics::ELBOT_DEFAULT;

    fn tip(arm: &ArmGeometry, q: &[f64; 6]) -> [f64; 3] {
        let (at, r) = arm.forward_rotation(q);
        super::super::tip_of(at, &r, TOOL)
    }

    fn start(arm: &ArmGeometry) -> ([f64; 3], [f64; 3]) {
        let (at, r) = arm.forward_rotation(&READY);
        (super::super::tip_of(at, &r, TOOL), crate::arm::turn_of(&r))
    }

    fn line(at: [f64; 3], turn: [f64; 3]) -> PathMove {
        PathMove {
            end: ToolPose { at, turn },
            shape: TipShape::Line,
        }
    }

    /// Distance from `p` to the segment a–b.
    fn off_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
        let len2 = ab.iter().map(|v| v * v).sum::<f64>();
        let t = if len2 > 0.0 {
            ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let c = [0, 1, 2].map(|i| a[i] + ab[i] * t);
        (0..3).map(|i| (p[i] - c[i]).powi(2)).sum::<f64>().sqrt()
    }

    fn square(arm: &ArmGeometry) -> (Vec<PathMove>, Vec<[f64; 3]>) {
        let (p, turn) = start(arm);
        let corners = [
            p,
            [p[0] + 100.0, p[1], p[2]],
            [p[0] + 100.0, p[1] + 60.0, p[2]],
            [p[0], p[1] + 60.0, p[2]],
            p,
        ];
        let moves = corners[1..].iter().map(|c| line(*c, turn)).collect();
        (moves, corners.to_vec())
    }

    #[test]
    fn a_square_goes_round_without_stopping_at_its_corners_and_keeps_to_its_sides() {
        let arm = elbot();
        let (moves, corners) = square(&arm);
        let plan = plan_path(&arm, TOOL, READY, &moves, 50.0, 500.0, HZ, &DYN).unwrap();
        // Every sample is on one of the sides.
        for q in &plan.samples {
            let p = tip(&arm, q);
            let off = corners
                .windows(2)
                .map(|w| off_segment(p, w[0], w[1]))
                .fold(f64::INFINITY, f64::min);
            assert!(off < 0.2, "{p:?} is {off} mm off the square");
        }
        assert!((plan.path_mm - 320.0).abs() < 1e-6);
        // Four stops would take much longer than going round: 320 mm at 50 mm/s is 6.4 s.
        assert!(plan.duration_s < 9.0, "{} s", plan.duration_s);
        // It does not stop at a corner: the tip moves in every sample between the ends.
        let tips: Vec<_> = plan.samples.iter().map(|q| tip(&arm, q)).collect();
        let still = tips[1..tips.len() - 1]
            .windows(2)
            .filter(|w| super::super::tests::distance(w[0], w[1]) < 1e-3)
            .count();
        assert_eq!(still, 0);
        // The speed along the sides reaches the path's.
        let fastest = tips
            .windows(2)
            .map(|w| super::super::tests::distance(w[0], w[1]) * HZ)
            .fold(0.0, f64::max);
        assert!(fastest > 45.0 && fastest < 50.5, "{fastest} mm/s");
        let (velocity, acceleration) = joint_peaks(&plan.samples, HZ);
        for j in 0..6 {
            assert!(velocity[j] <= DYN.velocity[j] * DYNAMICS_MARGIN + 1e-6);
            assert!(acceleration[j] <= DYN.acceleration[j] * DYNAMICS_MARGIN + 1e-6);
        }
    }

    #[test]
    fn a_gentle_bend_keeps_the_speed_and_a_reversal_stops() {
        let arm = elbot();
        let (p, turn) = start(&arm);
        let bend = [
            line([p[0] + 100.0, p[1], p[2]], turn),
            line([p[0] + 200.0, p[1] + 1.0, p[2]], turn),
        ];
        let back = [
            line([p[0] + 100.0, p[1], p[2]], turn),
            line([p[0], p[1], p[2]], turn),
        ];
        let speed_at_middle = |moves: &[PathMove]| {
            let plan = plan_path(&arm, TOOL, READY, moves, 50.0, 500.0, HZ, &DYN).unwrap();
            let tips: Vec<_> = plan.samples.iter().map(|q| tip(&arm, q)).collect();
            let k = tips
                .iter()
                .enumerate()
                .min_by(|a, b| {
                    let d = |t: &[f64; 3]| (t[0] - p[0] - 100.0).abs() + (t[1] - p[1]).abs();
                    d(a.1).total_cmp(&d(b.1))
                })
                .map(|(k, _)| k)
                .unwrap();
            super::super::tests::distance(tips[k], tips[(k + 1).min(tips.len() - 1)]) * HZ
        };
        assert!(speed_at_middle(&bend) > 45.0);
        assert!(speed_at_middle(&back) < 5.0);
    }

    #[test]
    fn an_arc_and_a_line_join_and_the_tip_keeps_to_the_arc() {
        let arm = elbot();
        let (p, turn) = start(&arm);
        // A line, then a quarter circle of radius 40 turning left, tangent to it.
        let a = [p[0] + 80.0, p[1], p[2]];
        let b = [a[0] + 40.0, a[1] + 40.0, p[2]];
        let moves = [
            line(a, turn),
            PathMove {
                end: ToolPose { at: b, turn },
                shape: TipShape::Arc {
                    centre_offset: [0.0, 40.0],
                    clockwise: false,
                },
            },
        ];
        let plan = plan_path(&arm, TOOL, READY, &moves, 40.0, 500.0, HZ, &DYN).unwrap();
        let centre = [a[0], a[1] + 40.0];
        for q in &plan.samples {
            let t = tip(&arm, q);
            if t[0] > a[0] + 0.5 {
                let r = (t[0] - centre[0]).hypot(t[1] - centre[1]);
                assert!((r - 40.0).abs() < 0.2, "{t:?} is {r} mm from the centre");
            } else {
                assert!((t[1] - p[1]).abs() < 0.2);
            }
        }
        let end = tip(&arm, plan.samples.last().unwrap());
        assert!(super::super::tests::distance(end, b) < 0.01);
    }

    #[test]
    fn a_path_out_of_reach_or_too_long_is_refused_and_says_which_move() {
        let arm = elbot();
        let (p, turn) = start(&arm);
        let far = [
            line([p[0] + 10.0, p[1], p[2]], turn),
            line([p[0] + 3000.0, p[1], p[2]], turn),
        ];
        let e = plan_path(&arm, TOOL, READY, &far, 50.0, 500.0, HZ, &DYN).unwrap_err();
        assert!(e.starts_with("move 2 of the path"), "{e}");
        // 70 s of zig-zag at 10 mm/s: more than one buffer.
        let zig: Vec<_> = (0..8)
            .map(|k| {
                let y = if k % 2 == 0 { 100.0 } else { 0.0 };
                line([p[0] + 10.0 * k as f64, p[1] + y, p[2]], turn)
            })
            .collect();
        let e = plan_path(&arm, TOOL, READY, &zig, 10.0, 500.0, HZ, &DYN).unwrap_err();
        assert!(e.contains("longer than one joint buffer"), "{e}");
        assert!(plan_path(&arm, TOOL, READY, &[], 10.0, 500.0, HZ, &DYN).is_err());
    }

    #[test]
    fn points_where_the_tip_already_is_are_skipped() {
        let arm = elbot();
        let (p, turn) = start(&arm);
        let plan = plan_path(&arm, TOOL, READY, &[line(p, turn)], 50.0, 500.0, HZ, &DYN).unwrap();
        assert_eq!(plan.samples, vec![READY; 2]);
        let plan = plan_path(
            &arm,
            TOOL,
            READY,
            &[
                line(p, turn),
                line([p[0] + 50.0, p[1], p[2]], turn),
                line([p[0] + 50.0, p[1], p[2]], turn),
            ],
            50.0,
            500.0,
            HZ,
            &DYN,
        )
        .unwrap();
        assert!((plan.path_mm - 50.0).abs() < 1e-6);
    }
}
