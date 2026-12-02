//! Delta-robot geometry: inverse/forward kinematics and workspace checks.
//!
//! The firmware solves kinematics itself; the app needs them for reach checks before
//! sending, for display, and later for the motion-time model.
//!
//! The model is the classic rotary delta: three arms 120° apart, arm 1 in the −Y direction,
//! angles in degrees with 0° = upper arm horizontal and positive = downwards. It reproduces
//! the data points of the Delta X 3 reference (`docs/reference/devices/robot-x3.md`): all
//! joints at 0° → Z −360.46, all at 10° → Z −382.37.
//!
//! OWNER: core-protocol.

use deltax_contract::{Error, ErrorCode, Position, Result, Workspace};

/// Rotary delta geometry (mm). Names follow the firmware documents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeltaGeometry {
    /// Base size: the firmware's `F`, the side of the base triangle whose edge midpoints are
    /// the shoulder joints (so the shoulders sit `f·tan30°/2` from the centre).
    pub f: f64,
    /// Effector size: the firmware's `E`, the side of the moving-platform triangle (wrist
    /// joints sit `e·tan30°/2` from its centre).
    pub e: f64,
    /// Upper arm length.
    pub rf: f64,
    /// Forearm (parallelogram) length.
    pub re: f64,
    /// Internal Z minus user Z (the firmware's vertical offset).
    pub z_offset: f64,
}

const TAN30: f64 = 0.577_350_269_189_625_8;
const TAN60: f64 = 1.732_050_807_568_877_2;
const SIN30: f64 = 0.5;
const SIN120: f64 = 0.866_025_403_784_438_6;
const COS120: f64 = -0.5;

/// Tolerance of the workspace comparisons (mm): half the wire resolution.
const EPSILON: f64 = 0.0005;

fn valid(geometry: &DeltaGeometry) -> bool {
    [geometry.f, geometry.e, geometry.rf, geometry.re]
        .iter()
        .all(|v| v.is_finite() && *v > 0.0)
        && geometry.z_offset.is_finite()
}

/// Angle of one arm for a tool point given in that arm's frame (internal Z).
fn arm_angle(geometry: &DeltaGeometry, x0: f64, y0: f64, z0: f64) -> Option<f64> {
    if z0 == 0.0 {
        return None;
    }
    let y1 = -0.5 * TAN30 * geometry.f;
    let y0 = y0 - 0.5 * TAN30 * geometry.e;
    // The elbow lies on the line z = a + b·y.
    let a = (x0 * x0 + y0 * y0 + z0 * z0 + geometry.rf * geometry.rf
        - geometry.re * geometry.re
        - y1 * y1)
        / (2.0 * z0);
    let b = (y1 - y0) / z0;
    let d = -(a + b * y1) * (a + b * y1) + geometry.rf * (b * b * geometry.rf + geometry.rf);
    if d < 0.0 || !d.is_finite() {
        return None;
    }
    let yj = (y1 - a * b - d.sqrt()) / (b * b + 1.0);
    let zj = a + b * yj;
    let mut theta = (-zj / (y1 - yj)).atan().to_degrees();
    if yj > y1 {
        theta += 180.0;
    }
    theta.is_finite().then_some(theta)
}

/// Arm angles in degrees for a tool position, or `None` when unreachable.
pub fn inverse(geometry: &DeltaGeometry, x: f64, y: f64, z: f64) -> Option<[f64; 3]> {
    if !(valid(geometry) && x.is_finite() && y.is_finite() && z.is_finite()) {
        return None;
    }
    let z = z + geometry.z_offset;
    let theta1 = arm_angle(geometry, x, y, z)?;
    let theta2 = arm_angle(
        geometry,
        x * COS120 + y * SIN120,
        y * COS120 - x * SIN120,
        z,
    )?;
    let theta3 = arm_angle(
        geometry,
        x * COS120 - y * SIN120,
        y * COS120 + x * SIN120,
        z,
    )?;
    Some([theta1, theta2, theta3])
}

/// Tool position for three arm angles in degrees, or `None` when the pose is impossible.
pub fn forward(geometry: &DeltaGeometry, angles: [f64; 3]) -> Option<(f64, f64, f64)> {
    if !valid(geometry) || angles.iter().any(|a| !a.is_finite()) {
        return None;
    }
    let t = (geometry.f - geometry.e) * TAN30 / 2.0;
    let rf = geometry.rf;
    let [theta1, theta2, theta3] = angles.map(f64::to_radians);

    let y1 = -(t + rf * theta1.cos());
    let z1 = -rf * theta1.sin();

    let y2 = (t + rf * theta2.cos()) * SIN30;
    let x2 = y2 * TAN60;
    let z2 = -rf * theta2.sin();

    let y3 = (t + rf * theta3.cos()) * SIN30;
    let x3 = -y3 * TAN60;
    let z3 = -rf * theta3.sin();

    let dnm = (y2 - y1) * x3 - (y3 - y1) * x2;
    if dnm == 0.0 {
        return None;
    }

    let w1 = y1 * y1 + z1 * z1;
    let w2 = x2 * x2 + y2 * y2 + z2 * z2;
    let w3 = x3 * x3 + y3 * y3 + z3 * z3;

    // x = (a1·z + b1) / dnm
    let a1 = (z2 - z1) * (y3 - y1) - (z3 - z1) * (y2 - y1);
    let b1 = -((w2 - w1) * (y3 - y1) - (w3 - w1) * (y2 - y1)) / 2.0;

    // y = (a2·z + b2) / dnm
    let a2 = -(z2 - z1) * x3 + (z3 - z1) * x2;
    let b2 = ((w2 - w1) * x3 - (w3 - w1) * x2) / 2.0;

    // a·z² + b·z + c = 0
    let a = a1 * a1 + a2 * a2 + dnm * dnm;
    let b = 2.0 * (a1 * b1 + a2 * (b2 - y1 * dnm) - z1 * dnm * dnm);
    let c = (b2 - y1 * dnm) * (b2 - y1 * dnm)
        + b1 * b1
        + dnm * dnm * (z1 * z1 - geometry.re * geometry.re);

    let d = b * b - 4.0 * a * c;
    if d < 0.0 || !d.is_finite() {
        return None;
    }
    let z0 = -0.5 * (b + d.sqrt()) / a;
    let x0 = (a1 * z0 + b1) / dnm;
    let y0 = (a2 * z0 + b2) / dnm;
    let z = z0 - geometry.z_offset;
    (x0.is_finite() && y0.is_finite() && z.is_finite()).then_some((x0, y0, z))
}

pub(crate) fn outside(axis: &str, detail: String) -> Error {
    Error::new(
        ErrorCode::OutOfWorkspace,
        format!("{axis} is outside the workspace: {detail}"),
    )
}

/// Check the X/Y distance from the centre against the workspace radius.
pub(crate) fn check_radius(workspace: &Workspace, x: f64, y: f64) -> Result<()> {
    let distance = x.hypot(y);
    if !distance.is_finite() || distance > workspace.radius + EPSILON {
        return Err(outside(
            "XY",
            format!(
                "X{x:.3} Y{y:.3} is {distance:.3} mm from the centre, the limit is {:.3} mm",
                workspace.radius
            ),
        ));
    }
    Ok(())
}

/// Check one axis value against a range.
pub(crate) fn check_range(axis: &str, value: f64, min: f64, max: f64) -> Result<()> {
    if !value.is_finite() || value < min - EPSILON || value > max + EPSILON {
        return Err(outside(
            axis,
            format!("{value:.3} is not between {min:.3} and {max:.3}"),
        ));
    }
    Ok(())
}

/// `Ok` when `position` lies inside `workspace`, else `outOfWorkspace` naming the axis.
pub fn check_workspace(workspace: &Workspace, position: &Position) -> Result<()> {
    check_radius(workspace, position.x, position.y)?;
    check_range("Z", position.z, workspace.z_min, workspace.z_max)?;
    let extra = [
        ("W", position.w, workspace.w),
        ("U", position.u, workspace.u),
        ("V", position.v, workspace.v),
    ];
    for (axis, value, range) in extra {
        if let (Some(value), Some(range)) = (value, range) {
            check_range(axis, value, range.min, range.max)?;
        }
    }
    Ok(())
}

/// The part of `tighter` that also lies inside `base` (a device option may only narrow the
/// profile's workspace, never widen it).
pub(crate) fn intersect(base: &Workspace, tighter: &Workspace) -> Workspace {
    let range =
        |a: Option<deltax_contract::AxisRange>, b: Option<deltax_contract::AxisRange>| match (a, b)
        {
            (Some(a), Some(b)) => Some(deltax_contract::AxisRange {
                min: a.min.max(b.min),
                max: a.max.min(b.max),
            }),
            (a, b) => a.or(b),
        };
    Workspace {
        radius: base.radius.min(tighter.radius),
        z_min: base.z_min.max(tighter.z_min),
        z_max: base.z_max.min(tighter.z_max),
        w: range(base.w, tighter.w),
        u: range(base.u, tighter.u),
        v: range(base.v, tighter.v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltax_contract::AxisRange;

    const X3: DeltaGeometry = DeltaGeometry {
        f: 290.0,
        e: 105.0,
        rf: 120.0,
        re: 340.0,
        z_offset: 68.0,
    };
    const X2: DeltaGeometry = DeltaGeometry {
        f: 290.0,
        e: 106.7,
        rf: 120.0,
        re: 340.5,
        z_offset: 0.0,
    };

    fn workspace() -> Workspace {
        Workspace {
            radius: 170.0,
            z_min: -518.0,
            z_max: -300.0,
            w: Some(AxisRange {
                min: 0.0,
                max: 360.0,
            }),
            u: None,
            v: None,
        }
    }

    #[test]
    fn matches_the_documented_x3_points() {
        // docs/reference/devices/robot-x3.md §2: joint angles 0° and 10°.
        let cases = [(0.0, -360.46), (10.0, -382.37)];
        for (angle, z) in cases {
            let (x, y, got) = forward(&X3, [angle; 3]).unwrap();
            assert!(x.abs() < 1e-6 && y.abs() < 1e-6, "{angle}: X{x} Y{y}");
            assert!((got - z).abs() < 0.01, "{angle}°: Z{got}, expected {z}");
            let angles = inverse(&X3, 0.0, 0.0, z).unwrap();
            for a in angles {
                assert!((a - angle).abs() < 0.01, "{angle}°: got {a}");
            }
        }
    }

    #[test]
    fn forward_of_inverse_is_identity_over_the_workspace() {
        for (geometry, z_range, radius) in [(X3, (-510, -310), 170.0), (X2, (-440, -250), 160.0)] {
            let mut checked = 0;
            let mut z = z_range.0;
            while z <= z_range.1 {
                let mut x = -160;
                while x <= 160 {
                    let mut y = -160;
                    while y <= 160 {
                        let (xf, yf, zf) = (x as f64, y as f64, z as f64);
                        if xf.hypot(yf) <= radius {
                            if let Some(angles) = inverse(&geometry, xf, yf, zf) {
                                let (bx, by, bz) = forward(&geometry, angles).unwrap();
                                assert!(
                                    (bx - xf).abs() < 1e-6
                                        && (by - yf).abs() < 1e-6
                                        && (bz - zf).abs() < 1e-6,
                                    "X{xf} Y{yf} Z{zf} → {angles:?} → X{bx} Y{by} Z{bz}"
                                );
                                checked += 1;
                            }
                        }
                        y += 20;
                    }
                    x += 20;
                }
                z += 10;
            }
            assert!(checked > 1000, "only {checked} reachable grid points");
        }
    }

    #[test]
    fn centre_column_is_reachable_and_far_points_are_not() {
        for z in [-320.0, -360.0, -420.0, -500.0] {
            assert!(inverse(&X3, 0.0, 0.0, z).is_some(), "Z{z}");
        }
        let unreachable = [
            (0.0, 0.0, -700.0),
            (600.0, 0.0, -360.0),
            (0.0, -600.0, -360.0),
            (0.0, 0.0, -68.0),
            (f64::NAN, 0.0, -360.0),
            (0.0, f64::INFINITY, -360.0),
        ];
        for (x, y, z) in unreachable {
            assert!(inverse(&X3, x, y, z).is_none(), "X{x} Y{y} Z{z}");
        }
        assert!(forward(&X3, [f64::NAN, 0.0, 0.0]).is_none());
        let broken = DeltaGeometry { re: 0.0, ..X3 };
        assert!(inverse(&broken, 0.0, 0.0, -360.0).is_none());
        assert!(forward(&broken, [0.0; 3]).is_none());
        // Arms too short to close the chain.
        let short = DeltaGeometry { re: 10.0, ..X3 };
        assert!(forward(&short, [0.0, 80.0, -30.0]).is_none());
    }

    #[test]
    fn arms_follow_the_tool() {
        // Moving towards −Y (arm 1's side) lowers arm 1 less than the other two.
        let centre = inverse(&X3, 0.0, 0.0, -400.0).unwrap();
        let moved = inverse(&X3, 0.0, -80.0, -400.0).unwrap();
        assert!((centre[0] - centre[1]).abs() < 1e-9 && (centre[1] - centre[2]).abs() < 1e-9);
        assert!((moved[1] - moved[2]).abs() < 1e-9);
        assert!(moved[0] != moved[1]);
    }

    #[test]
    fn workspace_boundaries() {
        let ws = workspace();
        let at = |x: f64, y: f64, z: f64| Position {
            x,
            y,
            z,
            ..Position::default()
        };
        let inside = [
            at(0.0, 0.0, -360.0),
            at(170.0, 0.0, -300.0),
            at(0.0, -170.0, -518.0),
            at(120.2, 120.2, -400.0),
            at(170.0004, 0.0, -300.0004),
        ];
        for p in inside {
            assert!(check_workspace(&ws, &p).is_ok(), "{p:?}");
        }
        let outside = [
            (at(170.01, 0.0, -360.0), "XY"),
            (at(121.0, 121.0, -360.0), "XY"),
            (at(0.0, 0.0, -299.9), "Z"),
            (at(0.0, 0.0, -518.1), "Z"),
            (at(f64::NAN, 0.0, -360.0), "XY"),
            (at(0.0, 0.0, f64::NAN), "Z"),
        ];
        for (p, axis) in outside {
            let error = check_workspace(&ws, &p).unwrap_err();
            assert_eq!(error.code, ErrorCode::OutOfWorkspace, "{p:?}");
            assert!(error.message.starts_with(axis), "{p:?}: {}", error.message);
        }
        let mut p = at(0.0, 0.0, -360.0);
        p.w = Some(360.0);
        p.u = Some(9999.0); // no U range in this workspace: not checked
        assert!(check_workspace(&ws, &p).is_ok());
        p.w = Some(-1.0);
        let error = check_workspace(&ws, &p).unwrap_err();
        assert!(error.message.starts_with('W'), "{}", error.message);
    }

    #[test]
    fn options_only_narrow_the_workspace() {
        let base = workspace();
        let wide = Workspace {
            radius: 500.0,
            z_min: -900.0,
            z_max: 0.0,
            w: Some(AxisRange {
                min: -90.0,
                max: 90.0,
            }),
            u: Some(AxisRange {
                min: 0.0,
                max: 10.0,
            }),
            v: None,
        };
        let both = intersect(&base, &wide);
        assert_eq!(
            (both.radius, both.z_min, both.z_max),
            (170.0, -518.0, -300.0)
        );
        assert_eq!(
            both.w,
            Some(AxisRange {
                min: 0.0,
                max: 90.0
            })
        );
        assert_eq!(
            both.u,
            Some(AxisRange {
                min: 0.0,
                max: 10.0
            })
        );
        let tight = Workspace {
            radius: 100.0,
            z_min: -400.0,
            z_max: -350.0,
            w: None,
            u: None,
            v: None,
        };
        let both = intersect(&base, &tight);
        assert_eq!(
            (both.radius, both.z_min, both.z_max),
            (100.0, -400.0, -350.0)
        );
        assert_eq!(both.w, base.w);
    }
}
