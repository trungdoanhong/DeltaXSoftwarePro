//! Motion timing: a trapezoidal velocity profile along a path, and the delta-robot kinematics
//! used for joint angles, the home pose and reach checks.

/// Trapezoidal profile over `dist` millimetres: ramp from `vs` to the peak `vp` with
/// acceleration `a`, cruise, ramp down to `ve`. Times in seconds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Profile {
    pub dist: f64,
    pub vs: f64,
    pub vp: f64,
    pub ve: f64,
    pub a: f64,
    t_acc: f64,
    t_cruise: f64,
    t_dec: f64,
}

impl Profile {
    /// Plan a move of `dist` mm with speed limit `v` (mm/s), acceleration `a` (mm/s²; 0 means
    /// no ramps), start speed `vs` and end speed `ve` (both limited to `v`).
    pub fn plan(dist: f64, v: f64, a: f64, vs: f64, ve: f64) -> Profile {
        let dist = dist.abs();
        let v = v.abs().max(1e-6);
        let vs = vs.clamp(0.0, v);
        let ve = ve.clamp(0.0, v);
        if a <= 0.0 || dist == 0.0 {
            return Profile {
                dist,
                vs: v,
                vp: v,
                ve: v,
                a: 0.0,
                t_acc: 0.0,
                t_cruise: dist / v,
                t_dec: 0.0,
            };
        }
        let ramps_at = |vp: f64| (2.0 * vp * vp - vs * vs - ve * ve) / (2.0 * a);
        let (vp, cruise_dist) = if ramps_at(v) <= dist {
            (v, dist - ramps_at(v))
        } else {
            // Too short to reach `v`: triangular profile.
            let vp = ((2.0 * a * dist + vs * vs + ve * ve) / 2.0).sqrt();
            (vp, 0.0)
        };
        if vp < vs.max(ve) {
            // Too short even to go from `vs` to `ve`: cross it at the faster of the two.
            let vp = vs.max(ve);
            return Profile {
                dist,
                vs: vp,
                vp,
                ve: vp,
                a: 0.0,
                t_acc: 0.0,
                t_cruise: dist / vp,
                t_dec: 0.0,
            };
        }
        Profile {
            dist,
            vs,
            vp,
            ve,
            a,
            t_acc: (vp - vs) / a,
            t_cruise: cruise_dist / vp,
            t_dec: (vp - ve) / a,
        }
    }

    /// Total time in seconds.
    pub fn duration(&self) -> f64 {
        self.t_acc + self.t_cruise + self.t_dec
    }

    /// Distance covered `t` seconds after the start (clamped to the move).
    pub fn distance_at(&self, t: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= self.duration() {
            return self.dist;
        }
        let d_acc = self.vs * self.t_acc + 0.5 * self.a * self.t_acc * self.t_acc;
        let d = if t < self.t_acc {
            self.vs * t + 0.5 * self.a * t * t
        } else if t < self.t_acc + self.t_cruise {
            d_acc + self.vp * (t - self.t_acc)
        } else {
            let tau = t - self.t_acc - self.t_cruise;
            d_acc + self.vp * self.t_cruise + self.vp * tau - 0.5 * self.a * tau * tau
        };
        d.clamp(0.0, self.dist)
    }

    /// Speed `t` seconds after the start (zero before the start and after the end).
    pub fn speed_at(&self, t: f64) -> f64 {
        if t < 0.0 || t >= self.duration() {
            0.0
        } else if t < self.t_acc {
            self.vs + self.a * t
        } else if t < self.t_acc + self.t_cruise {
            self.vp
        } else {
            self.vp - self.a * (t - self.t_acc - self.t_cruise)
        }
    }

    /// The same path run `factor` times slower (speeds ÷ factor, acceleration ÷ factor²).
    pub fn slowed(&self, factor: f64) -> Profile {
        Profile {
            dist: self.dist,
            vs: self.vs / factor,
            vp: self.vp / factor,
            ve: self.ve / factor,
            a: self.a / (factor * factor),
            t_acc: self.t_acc * factor,
            t_cruise: self.t_cruise * factor,
            t_dec: self.t_dec * factor,
        }
    }
}

/// Rotary delta geometry (millimetres): base triangle side `f`, platform triangle side `e`,
/// upper arm `rf`, lower arm `re`. Z is negative below the base plane; a positive joint angle
/// points the upper arm downwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Delta {
    pub f: f64,
    pub e: f64,
    pub rf: f64,
    pub re: f64,
}

const TAN30: f64 = 0.577_350_269_189_625_8;
const TAN60: f64 = 1.732_050_807_568_877_2;
const SIN120: f64 = 0.866_025_403_784_438_6;
const COS120: f64 = -0.5;

impl Delta {
    /// Joint angles (degrees) that put the platform at `p`, or `None` when out of reach.
    pub fn inverse(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        let [x, y, z] = p;
        Some([
            self.arm_angle(x, y, z)?,
            self.arm_angle(x * COS120 + y * SIN120, y * COS120 - x * SIN120, z)?,
            self.arm_angle(x * COS120 - y * SIN120, y * COS120 + x * SIN120, z)?,
        ])
    }

    fn arm_angle(&self, x0: f64, y0: f64, z0: f64) -> Option<f64> {
        if z0 == 0.0 {
            return None;
        }
        let y1 = -0.5 * TAN30 * self.f;
        let y0 = y0 - 0.5 * TAN30 * self.e;
        let a = (x0 * x0 + y0 * y0 + z0 * z0 + self.rf * self.rf - self.re * self.re - y1 * y1)
            / (2.0 * z0);
        let b = (y1 - y0) / z0;
        let d = -(a + b * y1) * (a + b * y1) + self.rf * (b * b * self.rf + self.rf);
        if d < 0.0 {
            return None;
        }
        let yj = (y1 - a * b - d.sqrt()) / (b * b + 1.0);
        let zj = a + b * yj;
        let theta = (-zj / (y1 - yj)).atan().to_degrees() + if yj > y1 { 180.0 } else { 0.0 };
        theta.is_finite().then_some(theta)
    }

    /// Platform position for joint angles in degrees, or `None` when the pose cannot exist.
    pub fn forward(&self, theta: [f64; 3]) -> Option<[f64; 3]> {
        let t = (self.f - self.e) * TAN30 / 2.0;
        let [t1, t2, t3] = theta.map(f64::to_radians);
        let y1 = -(t + self.rf * t1.cos());
        let z1 = -self.rf * t1.sin();
        let y2 = (t + self.rf * t2.cos()) * 0.5;
        let x2 = y2 * TAN60;
        let z2 = -self.rf * t2.sin();
        let y3 = (t + self.rf * t3.cos()) * 0.5;
        let x3 = -y3 * TAN60;
        let z3 = -self.rf * t3.sin();
        let dnm = (y2 - y1) * x3 - (y3 - y1) * x2;
        let w1 = y1 * y1 + z1 * z1;
        let w2 = x2 * x2 + y2 * y2 + z2 * z2;
        let w3 = x3 * x3 + y3 * y3 + z3 * z3;
        let a1 = (z2 - z1) * (y3 - y1) - (z3 - z1) * (y2 - y1);
        let b1 = -((w2 - w1) * (y3 - y1) - (w3 - w1) * (y2 - y1)) / 2.0;
        let a2 = -(z2 - z1) * x3 + (z3 - z1) * x2;
        let b2 = ((w2 - w1) * x3 - (w3 - w1) * x2) / 2.0;
        let a = a1 * a1 + a2 * a2 + dnm * dnm;
        let b = 2.0 * (a1 * b1 + a2 * (b2 - y1 * dnm) - z1 * dnm * dnm);
        let c =
            (b2 - y1 * dnm) * (b2 - y1 * dnm) + b1 * b1 + dnm * dnm * (z1 * z1 - self.re * self.re);
        let d = b * b - 4.0 * a * c;
        if d < 0.0 || dnm == 0.0 {
            return None;
        }
        let z0 = -0.5 * (b + d.sqrt()) / a;
        let p = [(a1 * z0 + b1) / dnm, (a2 * z0 + b2) / dnm, z0];
        p.iter().all(|v| v.is_finite()).then_some(p)
    }
}

/// Straight-line distance between two points.
pub(crate) fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn trapezoid_with_cruise() {
        // 100 mm at 100 mm/s, 1000 mm/s², from and to rest: 0.1 s ramps (5 mm each) + 0.9 s.
        let p = Profile::plan(100.0, 100.0, 1000.0, 0.0, 0.0);
        assert!(close(p.duration(), 1.1, 1e-9));
        assert!(close(p.distance_at(0.1), 5.0, 1e-9));
        assert!(close(p.distance_at(0.55), 50.0, 1e-9));
        assert!(close(p.distance_at(2.0), 100.0, 1e-9));
        assert_eq!(p.distance_at(-1.0), 0.0);
        assert!(close(p.speed_at(0.05), 50.0, 1e-9));
        assert!(close(p.speed_at(0.5), 100.0, 1e-9));
        assert!(close(p.speed_at(1.05), 50.0, 1e-9));
        assert_eq!(p.speed_at(5.0), 0.0);
    }

    #[test]
    fn triangle_when_too_short() {
        // 10 mm cannot reach 1000 mm/s at 1000 mm/s²: peak = sqrt(a·d) = 100 mm/s, 0.2 s.
        let p = Profile::plan(10.0, 1000.0, 1000.0, 0.0, 0.0);
        assert!(close(p.vp, 100.0, 1e-9));
        assert!(close(p.duration(), 0.2, 1e-9));
        assert!(close(p.distance_at(0.1), 5.0, 1e-9));
    }

    #[test]
    fn start_and_end_speed_shorten_the_move() {
        let rest = Profile::plan(100.0, 100.0, 1000.0, 0.0, 0.0);
        let rolling = Profile::plan(100.0, 100.0, 1000.0, 50.0, 50.0);
        assert!(rolling.duration() < rest.duration());
        // No acceleration means constant speed.
        let flat = Profile::plan(100.0, 50.0, 0.0, 0.0, 0.0);
        assert!(close(flat.duration(), 2.0, 1e-9));
        // Slowing by 2 doubles the time and keeps the distance.
        let slow = rest.slowed(2.0);
        assert!(close(slow.duration(), 2.2, 1e-9));
        assert!(close(slow.distance_at(1.1), 50.0, 1e-9));
    }

    #[test]
    fn kinematics_match_the_documented_x3_poses() {
        // robot-x3.md §2: all joint angles 0° → about X0 Y0 Z-360.46, all 10° → Z-382.37
        // (user Z is 68 mm below the kinematic Z).
        let x3 = Delta {
            f: 290.0,
            e: 105.0,
            rf: 120.0,
            re: 340.0,
        };
        let p0 = x3.forward([0.0; 3]).unwrap();
        assert!(close(p0[0], 0.0, 1e-6) && close(p0[1], 0.0, 1e-6));
        assert!(close(p0[2] - 68.0, -360.46, 0.01), "{p0:?}");
        let p10 = x3.forward([10.0; 3]).unwrap();
        assert!(close(p10[2] - 68.0, -382.37, 0.01), "{p10:?}");
    }

    #[test]
    fn inverse_undoes_forward() {
        let d = Delta {
            f: 290.0,
            e: 105.0,
            rf: 120.0,
            re: 340.0,
        };
        for angles in [[0.0, 0.0, 0.0], [10.0, 25.0, -5.0], [-30.0, 40.0, 12.0]] {
            let p = d.forward(angles).unwrap();
            let back = d.inverse(p).unwrap();
            for i in 0..3 {
                assert!(close(back[i], angles[i], 1e-6), "{angles:?} -> {back:?}");
            }
        }
        assert!(d.inverse([0.0, 0.0, -900.0]).is_none());
    }
}
