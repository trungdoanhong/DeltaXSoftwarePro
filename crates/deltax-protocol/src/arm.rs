//! Kinematics of a six-joint arm with a spherical wrist (Elbot): the tool pose of a set of
//! joint angles, and the joint angles of a tool pose, for the reach check and for the joint
//! angles the app shows and draws.
//!
//! The arm is given by its standard Denavit–Hartenberg table (the profile's `[robot.arm]`,
//! from `docs/reference/devices/robot-elbot.md` §1). The inverse is closed form: joints 4, 5
//! and 6 turn about one point (the wrist centre), so the first three joints place that point
//! (two shoulder and two elbow solutions) and the last three turn the tool (two wrist
//! solutions). Every candidate is checked by the forward solution before it counts, and the
//! one closest to the angles the arm has now is chosen.
//!
//! Orientation is `W U V` in degrees: `R = Rz(V) · Ry(U) · Rx(W)`, `U` within ±90.

/// A 3×3 rotation, rows.
pub type Rotation = [[f64; 3]; 3];

/// The geometry of a six-joint arm.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmGeometry {
    /// Link lengths `a` (mm).
    pub a: [f64; 6],
    /// Link offsets `d` (mm).
    pub d: [f64; 6],
    /// Link twists `α` (degrees).
    pub alpha: [f64; 6],
    /// The chain's angle is `direction × joint angle + offset` (degrees).
    pub offset: [f64; 6],
    pub direction: [f64; 6],
    /// The base frame is the chain's turned this far about Z (degrees).
    pub base_turn: f64,
    /// The tool frame is the last link's frame times this.
    pub tool: Rotation,
    /// Joint limits (degrees).
    pub min: [f64; 6],
    pub max: [f64; 6],
}

/// A tool pose: where (mm) and which way (`W U V`, degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolPose {
    pub at: [f64; 3],
    pub turn: [f64; 3],
}

/// A pose counts as reached when the forward solution of the angles found lies this close
/// (mm, and the tool's axes within about 0.01°).
const POSITION_TOLERANCE: f64 = 0.01;
const TURN_TOLERANCE: f64 = 2e-4;
/// Joint limits are met within this (degrees): the firmware's own rounding.
const LIMIT_TOLERANCE: f64 = 0.01;
/// Below this `sin` of joint 5 the wrist is straight: joints 4 and 6 turn about one axis and
/// only their sum counts. Joint 4 then keeps the angle it has.
const STRAIGHT: f64 = 1e-6;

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

fn rz(deg: f64) -> Rotation {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

/// `Rz(θ) · Rx(α)`: the turn of one link.
fn link(theta: f64, alpha: f64) -> Rotation {
    let (st, ct) = theta.to_radians().sin_cos();
    let (sa, ca) = alpha.to_radians().sin_cos();
    [
        [ct, -st * ca, st * sa],
        [st, ct * ca, -ct * sa],
        [0.0, sa, ca],
    ]
}

/// `R = Rz(v) · Ry(u) · Rx(w)` of `[w, u, v]` in degrees.
pub fn rotation(turn: [f64; 3]) -> Rotation {
    let (sw, cw) = turn[0].to_radians().sin_cos();
    let (su, cu) = turn[1].to_radians().sin_cos();
    let (sv, cv) = turn[2].to_radians().sin_cos();
    [
        [cv * cu, cv * su * sw - sv * cw, cv * su * cw + sv * sw],
        [sv * cu, sv * su * sw + cv * cw, sv * su * cw - cv * sw],
        [-su, cu * sw, cu * cw],
    ]
}

/// `[w, u, v]` in degrees of a rotation, `u` within ±90.
pub fn turn_of(r: &Rotation) -> [f64; 3] {
    let u = (-r[2][0]).atan2(r[2][1].hypot(r[2][2]));
    let w = r[2][1].atan2(r[2][2]);
    let v = r[1][0].atan2(r[0][0]);
    [w.to_degrees(), u.to_degrees(), v.to_degrees()]
}

impl From<&crate::profile::ArmDef> for ArmGeometry {
    fn from(a: &crate::profile::ArmDef) -> Self {
        Self {
            a: a.a,
            d: a.d,
            alpha: a.alpha,
            offset: a.offset,
            direction: a.direction,
            base_turn: a.base_turn,
            tool: a.tool,
            min: a.min,
            max: a.max,
        }
    }
}

/// Nominal Elbot kinematics for offline calculations. A controller may have
/// different settings. The simulator maintains an independent model.
pub fn elbot() -> ArmGeometry {
    let profile = crate::ProfileFile::parse(include_str!("../../../profiles/elbot.toml"))
        .expect("built-in Elbot profile");
    let arm = profile.robot.and_then(|r| r.arm).expect("Elbot arm table");
    ArmGeometry::from(&arm)
}

impl ArmGeometry {
    fn theta(&self, i: usize, q: f64) -> f64 {
        self.direction[i] * q + self.offset[i]
    }

    fn joint(&self, i: usize, theta: f64) -> f64 {
        (theta - self.offset[i]) / self.direction[i]
    }

    /// The tool's position and rotation for these joint angles (degrees).
    pub fn forward_rotation(&self, q: &[f64; 6]) -> ([f64; 3], Rotation) {
        let mut r = rz(self.base_turn);
        let mut p = [0.0; 3];
        for (i, angle) in q.iter().enumerate() {
            let theta = self.theta(i, *angle);
            let (st, ct) = theta.to_radians().sin_cos();
            let step = apply(&r, [self.a[i] * ct, self.a[i] * st, self.d[i]]);
            p = [p[0] + step[0], p[1] + step[1], p[2] + step[2]];
            r = mul(&r, &link(theta, self.alpha[i]));
        }
        (p, mul(&r, &self.tool))
    }

    /// The tool pose for these joint angles (degrees).
    pub fn forward(&self, q: &[f64; 6]) -> ToolPose {
        let (at, r) = self.forward_rotation(q);
        ToolPose {
            at,
            turn: turn_of(&r),
        }
    }

    /// Whether the angles are within the joint limits.
    pub fn within_limits(&self, q: &[f64; 6]) -> bool {
        (0..6)
            .all(|i| q[i] >= self.min[i] - LIMIT_TOLERANCE && q[i] <= self.max[i] + LIMIT_TOLERANCE)
    }

    /// The joint angle of `value` (any turn) within the limits and closest to `near`; none
    /// when no whole turn of it fits.
    fn fit(&self, i: usize, value: f64, near: f64) -> Option<f64> {
        let mut best: Option<f64> = None;
        for k in -2..=2 {
            let q = value + 360.0 * f64::from(k);
            if q < self.min[i] - LIMIT_TOLERANCE || q > self.max[i] + LIMIT_TOLERANCE {
                continue;
            }
            if best.is_none_or(|b| (q - near).abs() < (b - near).abs()) {
                best = Some(q);
            }
        }
        best
    }

    /// Every set of joint angles within the limits that puts the tool at `pose`.
    pub fn solutions(&self, pose: &ToolPose, near: &[f64; 6]) -> Vec<[f64; 6]> {
        let target = rotation(pose.turn);
        let flange = mul(&target, &transpose(&self.tool));
        // Into the chain's frame.
        let unturn = rz(-self.base_turn);
        let flange = mul(&unturn, &flange);
        let at = apply(&unturn, pose.at);
        // The wrist centre: back from the flange along its axis by the last link's offset.
        let axis = [flange[0][2], flange[1][2], flange[2][2]];
        let wrist = [0, 1, 2].map(|k| at[k] - self.d[5] * axis[k]);

        let mut found = Vec::new();
        let reach = wrist[0].hypot(wrist[1]);
        let height = wrist[2] - self.d[0];
        // The forearm from joint 3 to the wrist centre: `a3` along it, `d4` across.
        let forearm = self.a[2].hypot(self.d[3]);
        let lean = self.a[2].atan2(self.d[3]);
        for (theta1, out) in [
            (wrist[1].atan2(wrist[0]), reach - self.a[0]),
            (
                wrist[1].atan2(wrist[0]) + std::f64::consts::PI,
                -reach - self.a[0],
            ),
        ] {
            let squared = out * out + height * height;
            let sine =
                (squared - self.a[1] * self.a[1] - self.a[2] * self.a[2] - self.d[3] * self.d[3])
                    / (2.0 * self.a[1] * forearm);
            if sine.abs() > 1.0 + 1e-9 {
                continue;
            }
            let bend = sine.clamp(-1.0, 1.0).asin();
            for theta3 in [bend - lean, std::f64::consts::PI - bend - lean] {
                let (s3, c3) = theta3.sin_cos();
                let along = self.a[1] + self.a[2] * c3 + self.d[3] * s3;
                let across = self.a[2] * s3 - self.d[3] * c3;
                let theta2 = height.atan2(out) - across.atan2(along);
                let deg = [theta1, theta2, theta3].map(f64::to_degrees);
                let mut r3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
                for (i, theta) in deg.iter().enumerate() {
                    r3 = mul(&r3, &link(*theta, self.alpha[i]));
                }
                let wrist_turn = mul(&transpose(&r3), &flange);
                self.wrists(deg, &wrist_turn, pose, near, &mut found);
            }
        }
        found
    }

    /// The two wrist solutions of one shoulder and elbow.
    fn wrists(
        &self,
        theta: [f64; 3],
        wrist: &Rotation,
        pose: &ToolPose,
        near: &[f64; 6],
        found: &mut Vec<[f64; 6]>,
    ) {
        // With α4 = α5 = −90° the third column of the wrist's turn is
        // (−cos θ4 sin θ5, −sin θ4 sin θ5, −cos θ5).
        let c5 = (-wrist[2][2]).clamp(-1.0, 1.0);
        let s5 = (1.0 - c5 * c5).sqrt();
        let straight = s5 < STRAIGHT;
        for sign in [1.0, -1.0] {
            let theta5 = (sign * s5).atan2(c5).to_degrees();
            let theta4 = if straight {
                self.theta(3, near[3])
            } else {
                (-sign * wrist[1][2])
                    .atan2(-sign * wrist[0][2])
                    .to_degrees()
            };
            let r5 = mul(&link(theta4, self.alpha[3]), &link(theta5, self.alpha[4]));
            let rest = mul(&transpose(&r5), wrist);
            let theta6 = rest[1][0].atan2(rest[0][0]).to_degrees();
            let chain = [theta[0], theta[1], theta[2], theta4, theta5, theta6];
            let mut q = [0.0; 6];
            let mut fits = true;
            for i in 0..6 {
                match self.fit(i, self.joint(i, chain[i]), near[i]) {
                    Some(v) => q[i] = v,
                    None => fits = false,
                }
            }
            if fits && self.reaches(&q, pose) {
                found.push(q);
            }
            if straight {
                break;
            }
        }
    }

    fn reaches(&self, q: &[f64; 6], pose: &ToolPose) -> bool {
        let (at, r) = self.forward_rotation(q);
        let target = rotation(pose.turn);
        let far = (0..3)
            .map(|k| (at[k] - pose.at[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        let off = (0..3)
            .flat_map(|i| (0..3).map(move |j| (i, j)))
            .map(|(i, j)| (r[i][j] - target[i][j]).abs())
            .fold(0.0, f64::max);
        far <= POSITION_TOLERANCE && off <= TURN_TOLERANCE
    }

    /// The joint angles within the limits that put the tool at `pose`, the ones closest to
    /// `near` (the angles the arm has now); none when the arm cannot get there.
    pub fn inverse(&self, pose: &ToolPose, near: &[f64; 6]) -> Option<[f64; 6]> {
        self.solutions(pose, near).into_iter().min_by(|a, b| {
            let cost = |q: &[f64; 6]| -> f64 { (0..6).map(|i| (q[i] - near[i]).abs()).sum() };
            cost(a).total_cmp(&cost(b))
        })
    }

    /// The poses a straight move from `from` to `to` passes, `count` of them after `from`,
    /// the tool turning evenly about one axis on the way.
    pub fn straight(from: &ToolPose, to: &ToolPose, count: usize) -> Vec<ToolPose> {
        let start = rotation(from.turn);
        let end = rotation(to.turn);
        let (axis, angle) = axis_angle(&mul(&transpose(&start), &end));
        (1..=count)
            .map(|k| {
                let t = k as f64 / count as f64;
                let at = [0, 1, 2].map(|i| from.at[i] + (to.at[i] - from.at[i]) * t);
                let turn = turn_of(&mul(&start, &about(axis, angle * t)));
                ToolPose { at, turn }
            })
            .collect()
    }
}

/// The axis and angle (radians) of a rotation.
fn axis_angle(r: &Rotation) -> ([f64; 3], f64) {
    let cos = ((r[0][0] + r[1][1] + r[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0);
    let angle = cos.acos();
    if angle < 1e-9 {
        return ([0.0, 0.0, 1.0], 0.0);
    }
    if (std::f64::consts::PI - angle) < 1e-6 {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[f64], b: &[f64], tolerance: f64) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tolerance)
    }

    #[test]
    fn home_is_where_the_device_page_says() {
        let pose = elbot().forward(&[0.0; 6]);
        assert!(close(&pose.at, &[0.0, 855.0, 875.0], 1e-9), "{pose:?}");
        assert!(close(&pose.turn, &[-90.0, 0.0, 0.0], 1e-9), "{pose:?}");
    }

    #[test]
    fn the_inverse_finds_the_angles_back() {
        let arm = elbot();
        let mut seed = 7_u64;
        let mut next = |lo: f64, hi: f64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            lo + (hi - lo) * ((seed >> 11) as f64 / (1_u64 << 53) as f64)
        };
        for _ in 0..500 {
            let q = [
                next(-160.0, 160.0),
                next(-80.0, 130.0),
                next(-75.0, 85.0),
                next(-150.0, 150.0),
                next(-120.0, 120.0),
                next(-300.0, 300.0),
            ];
            if q[4].abs() < 2.0 {
                continue;
            }
            let pose = arm.forward(&q);
            let found = arm.inverse(&pose, &q).expect("reachable");
            assert!(close(&found, &q, 1e-6), "{q:?} → {found:?}");
            // From elsewhere it still finds a pose that puts the tool there.
            let other = arm.inverse(&pose, &[0.0; 6]).expect("reachable");
            let back = arm.forward(&other);
            assert!(close(&back.at, &pose.at, 0.01));
        }
    }

    #[test]
    fn a_straight_wrist_keeps_joint_four() {
        let arm = elbot();
        let home = arm.forward(&[0.0; 6]);
        let near = [0.0, 0.0, 0.0, 30.0, 0.0, 0.0];
        let q = arm.inverse(&home, &near).expect("home is reachable");
        assert!((q[3] - 30.0).abs() < 1e-9, "{q:?}");
        assert!(close(&arm.forward(&q).at, &home.at, 1e-6));
    }

    #[test]
    fn what_lies_beyond_the_arm_has_no_angles() {
        let arm = elbot();
        let far = ToolPose {
            at: [0.0, 1500.0, 300.0],
            turn: [180.0, 0.0, 0.0],
        };
        assert_eq!(arm.inverse(&far, &[0.0; 6]), None);
        // Joint 5 can bend no further than its limit.
        let q = [0.0, 20.0, 10.0, 0.0, 124.0, 0.0];
        let pose = arm.forward(&q);
        assert!(arm.inverse(&pose, &q).is_some());
        let mut narrow = arm.clone();
        narrow.min[4] = -120.0;
        narrow.max[4] = 120.0;
        assert_eq!(narrow.inverse(&pose, &q), None);
    }

    #[test]
    fn a_straight_path_turns_evenly() {
        let from = ToolPose {
            at: [0.0, 700.0, 600.0],
            turn: [180.0, 0.0, 0.0],
        };
        let to = ToolPose {
            at: [100.0, 700.0, 400.0],
            turn: [180.0, 0.0, 90.0],
        };
        let path = ArmGeometry::straight(&from, &to, 4);
        assert_eq!(path.len(), 4);
        assert!(close(&path[1].at, &[50.0, 700.0, 500.0], 1e-9));
        assert!(
            close(&path[3].turn, &[180.0, 0.0, 90.0], 1e-6),
            "{:?}",
            path[3]
        );
        assert!((path[1].turn[2] - 45.0).abs() < 1e-6, "{:?}", path[1]);
    }
}
