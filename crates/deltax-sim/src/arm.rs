//! Six-joint arm kinematics for the simulated Elbot, from the geometry table of
//! `docs/reference/devices/robot-elbot.md` §1 (standard Denavit–Hartenberg parameters, the
//! base and tool frames, the `Rz(V)·Ry(U)·Rx(W)` orientation). Written for the simulator only.
//!
//! The forward solution is closed form; the inverse is numerical (damped least squares from
//! a starting set of angles), which is what a path that must stay continuous needs anyway.

type M3 = [[f64; 3]; 3];

/// A tool pose: position in mm and orientation `W U V` in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub p: [f64; 3],
    pub r: M3,
}

const A: [f64; 6] = [140.0, 460.0, 100.0, 0.0, 0.0, 0.0];
const D: [f64; 6] = [315.0, 0.0, 0.0, 600.0, 0.0, -115.0];
const ALPHA: [f64; 6] = [90.0, 0.0, 90.0, -90.0, -90.0, 0.0];
const OFFSET: [f64; 6] = [0.0, 90.0, 0.0, 0.0, 0.0, 0.0];
const DIRECTION: [f64; 6] = [1.0, 1.0, 1.0, 1.0, 1.0, -1.0];
/// Joint limits in degrees (page §1).
pub(crate) const LIMITS: [(f64, f64); 6] = [
    (-170.0, 170.0),
    (-85.0, 135.0),
    (-80.0, 90.0),
    (-160.0, 160.0),
    (-125.0, 125.0),
    (-360.0, 360.0),
];

fn mul(a: &M3, b: &M3) -> M3 {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn apply(a: &M3, v: [f64; 3]) -> [f64; 3] {
    [
        a[0][0] * v[0] + a[0][1] * v[1] + a[0][2] * v[2],
        a[1][0] * v[0] + a[1][1] * v[1] + a[1][2] * v[2],
        a[2][0] * v[0] + a[2][1] * v[1] + a[2][2] * v[2],
    ]
}

fn transpose(a: &M3) -> M3 {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in a.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            out[j][i] = *v;
        }
    }
    out
}

/// The tool pose of six joint angles (degrees).
pub(crate) fn forward(q: [f64; 6]) -> Pose {
    // Base frame: the chain turned +90° about Z.
    let mut r: M3 = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    let mut p = [0.0; 3];
    for i in 0..6 {
        let th = (DIRECTION[i] * q[i] + OFFSET[i]).to_radians();
        let al = ALPHA[i].to_radians();
        let (st, ct, sa, ca) = (th.sin(), th.cos(), al.sin(), al.cos());
        let link: M3 = [
            [ct, -st * ca, st * sa],
            [st, ct * ca, -ct * sa],
            [0.0, sa, ca],
        ];
        let offset = apply(&r, [A[i] * ct, A[i] * st, D[i]]);
        p = [p[0] + offset[0], p[1] + offset[1], p[2] + offset[2]];
        r = mul(&r, &link);
    }
    let tool: M3 = [[0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]];
    Pose {
        p,
        r: mul(&r, &tool),
    }
}

/// `R = Rz(v)·Ry(u)·Rx(w)`, degrees.
pub(crate) fn rotation(w: f64, u: f64, v: f64) -> M3 {
    let (sw, cw) = w.to_radians().sin_cos();
    let (su, cu) = u.to_radians().sin_cos();
    let (sv, cv) = v.to_radians().sin_cos();
    [
        [cv * cu, cv * su * sw - sv * cw, cv * su * cw + sv * sw],
        [sv * cu, sv * su * sw + cv * cw, sv * su * cw - cv * sw],
        [-su, cu * sw, cu * cw],
    ]
}

/// `[w, u, v]` in degrees of a rotation (`u` within ±90).
pub(crate) fn angles(r: &M3) -> [f64; 3] {
    let u = (-r[2][0]).atan2(r[2][1].hypot(r[2][2]));
    let w = r[2][1].atan2(r[2][2]);
    let v = r[1][0].atan2(r[0][0]);
    [w.to_degrees(), u.to_degrees(), v.to_degrees()]
}

/// The rotation vector (axis × angle, radians) that turns `from` into `to`.
fn log(from: &M3, to: &M3) -> [f64; 3] {
    let rel = mul(to, &transpose(from));
    let cos = ((rel[0][0] + rel[1][1] + rel[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0);
    let angle = cos.acos();
    let v = [
        rel[2][1] - rel[1][2],
        rel[0][2] - rel[2][0],
        rel[1][0] - rel[0][1],
    ];
    if angle < 1e-9 {
        return [v[0] / 2.0, v[1] / 2.0, v[2] / 2.0];
    }
    let s = angle.sin();
    if s.abs() < 1e-6 {
        // Half a turn: the axis is the column of the largest diagonal entry.
        let i = (0..3)
            .max_by(|a, b| rel[*a][*a].total_cmp(&rel[*b][*b]))
            .unwrap_or(0);
        let mut axis = [0.0; 3];
        let d = ((rel[i][i] + 1.0) / 2.0).max(0.0).sqrt();
        for (j, slot) in axis.iter_mut().enumerate() {
            *slot = if j == i { d } else { rel[j][i] / (2.0 * d) };
        }
        return [axis[0] * angle, axis[1] * angle, axis[2] * angle];
    }
    let k = angle / (2.0 * s);
    [v[0] * k, v[1] * k, v[2] * k]
}

/// The rotation of a rotation vector (radians).
fn exp(w: [f64; 3]) -> M3 {
    let angle = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
    if angle < 1e-12 {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let (x, y, z) = (w[0] / angle, w[1] / angle, w[2] / angle);
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ]
}

/// `pose` moved by `along` (mm) and turned by `about` (degrees, a rotation vector), both
/// in the base frame, or in the tool's frame when `tool` is set.
/// `tcp`: the tool's tip in the flange's frame; the turn is about it, the tip moves `along`.
pub(crate) fn nudged(
    pose: &Pose,
    along: [f64; 3],
    about: [f64; 3],
    tool: bool,
    tcp: [f64; 3],
) -> Pose {
    let (along, about) = if tool {
        (apply(&pose.r, along), apply(&pose.r, about))
    } else {
        (along, about)
    };
    let turn = exp(about.map(f64::to_radians));
    let r = mul(&turn, &pose.r);
    let before = apply(&pose.r, tcp);
    let after = apply(&r, tcp);
    Pose {
        p: [0, 1, 2].map(|i| pose.p[i] + before[i] + along[i] - after[i]),
        r,
    }
}

/// The pose a fraction `k` of the way from `a` to `b`: straight for the position, the
/// shortest turn for the orientation.
pub(crate) fn between(a: &Pose, b: &Pose, k: f64) -> Pose {
    let w = log(&a.r, &b.r);
    Pose {
        p: [
            a.p[0] + (b.p[0] - a.p[0]) * k,
            a.p[1] + (b.p[1] - a.p[1]) * k,
            a.p[2] + (b.p[2] - a.p[2]) * k,
        ],
        r: mul(&exp([w[0] * k, w[1] * k, w[2] * k]), &a.r),
    }
}

/// The angle of the turn from `a` to `b`, degrees.
pub(crate) fn turn(a: &Pose, b: &Pose) -> f64 {
    let w = log(&a.r, &b.r);
    (w[0] * w[0] + w[1] * w[1] + w[2] * w[2])
        .sqrt()
        .to_degrees()
}

pub(crate) fn within_limits(q: &[f64; 6]) -> bool {
    q.iter()
        .zip(LIMITS)
        .all(|(v, (lo, hi))| *v >= lo - 1e-6 && *v <= hi + 1e-6)
}

/// Millimetres one radian of orientation error weighs against position error.
const TURN_WEIGHT: f64 = 300.0;

fn error(target: &Pose, q: [f64; 6]) -> [f64; 6] {
    let now = forward(q);
    let w = log(&now.r, &target.r);
    [
        target.p[0] - now.p[0],
        target.p[1] - now.p[1],
        target.p[2] - now.p[2],
        w[0] * TURN_WEIGHT,
        w[1] * TURN_WEIGHT,
        w[2] * TURN_WEIGHT,
    ]
}

/// Solve `m x = b` (6×6) by Gaussian elimination with partial pivoting.
fn solve(mut m: [[f64; 6]; 6], mut b: [f64; 6]) -> Option<[f64; 6]> {
    for col in 0..6 {
        let pivot = (col..6).max_by(|x, y| m[*x][col].abs().total_cmp(&m[*y][col].abs()))?;
        if m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        b.swap(col, pivot);
        let top = m[col];
        for row in col + 1..6 {
            let f = m[row][col] / top[col];
            for (cell, above) in m[row].iter_mut().zip(top).skip(col) {
                *cell -= f * above;
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = [0.0; 6];
    for row in (0..6).rev() {
        let rest: f64 = (row + 1..6).map(|k| m[row][k] * x[k]).sum();
        x[row] = (b[row] - rest) / m[row][row];
    }
    Some(x)
}

/// Joint angles (degrees) that put the tool at `target`, found from `seed`; `None` when the
/// arm cannot reach it within its joint limits.
pub(crate) fn inverse(target: &Pose, seed: [f64; 6]) -> Option<[f64; 6]> {
    let mut q = seed;
    let norm = |e: &[f64; 6]| e.iter().map(|v| v * v).sum::<f64>().sqrt();
    let mut e = error(target, q);
    for _ in 0..200 {
        if norm(&e) < 1e-4 {
            break;
        }
        // Jacobian by finite differences, degrees.
        let mut jac = [[0.0; 6]; 6];
        let h = 1e-4;
        for j in 0..6 {
            let mut moved = q;
            moved[j] += h;
            let e2 = error(target, moved);
            for i in 0..6 {
                // error = target − now, so d(now)/dq = −d(error)/dq.
                jac[i][j] = (e[i] - e2[i]) / h;
            }
        }
        let lambda = 1.0 + norm(&e).min(100.0);
        let mut m = [[0.0; 6]; 6];
        let mut b = [0.0; 6];
        for r in 0..6 {
            for c in 0..6 {
                m[r][c] = (0..6).map(|i| jac[i][r] * jac[i][c]).sum();
            }
            m[r][r] += lambda * lambda * 1e-2;
            b[r] = (0..6).map(|i| jac[i][r] * e[i]).sum();
        }
        let step = solve(m, b)?;
        let largest = step.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let scale = if largest > 10.0 { 10.0 / largest } else { 1.0 };
        for j in 0..6 {
            q[j] += step[j] * scale;
        }
        e = error(target, q);
    }
    if norm(&e) > 1e-2 {
        return None;
    }
    within_limits(&q).then_some(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn the_home_angles_put_the_tool_where_the_page_says() {
        let home = forward([0.0; 6]);
        assert!(close(home.p[0], 0.0) && close(home.p[1], 855.0) && close(home.p[2], 875.0));
        let [w, u, v] = angles(&home.r);
        assert!(
            close(w, -90.0) && close(u, 0.0) && close(v, 0.0),
            "{w} {u} {v}"
        );
    }

    #[test]
    fn orientation_angles_round_trip() {
        for (w, u, v) in [
            (10.0, 20.0, 30.0),
            (-170.0, -45.0, 120.0),
            (180.0, 0.0, -90.0),
        ] {
            let [w2, u2, v2] = angles(&rotation(w, u, v));
            let back = rotation(w2, u2, v2);
            let r = rotation(w, u, v);
            for i in 0..3 {
                for j in 0..3 {
                    assert!((back[i][j] - r[i][j]).abs() < 1e-9);
                }
            }
        }
    }

    #[test]
    fn inverse_finds_the_angles_of_a_reachable_pose() {
        let q = [20.0, 30.0, -10.0, 15.0, -40.0, 60.0];
        let target = forward(q);
        let found = inverse(&target, [15.0, 25.0, -5.0, 10.0, -35.0, 55.0]).expect("reachable");
        let pose = forward(found);
        for i in 0..3 {
            assert!((pose.p[i] - target.p[i]).abs() < 1e-3);
        }
        assert!(turn(&pose, &target) < 1e-3);
    }

    #[test]
    fn inverse_refuses_what_the_arm_cannot_reach() {
        let far = Pose {
            p: [0.0, 2000.0, 875.0],
            r: forward([0.0; 6]).r,
        };
        assert_eq!(inverse(&far, [0.0; 6]), None);
    }
}
