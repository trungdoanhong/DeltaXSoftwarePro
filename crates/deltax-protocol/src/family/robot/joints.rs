//! Joint tracking and reach checks for direct robot commands.
use super::*;
use crate::arm::ToolPose;

/// A straight move of a six-joint arm is checked every this many mm or degrees, at most
/// this many times.
const ARM_PATH_STEP_MM: f64 = 10.0;
const ARM_PATH_STEP_DEG: f64 = 5.0;
const ARM_PATH_STEPS: usize = 400;

impl Robot {
    /// On a six-joint arm, refuse a target the arm cannot reach within its joint limits and,
    /// for a straight move, a line that leaves its reach on the way. When the arm's model
    /// does not reach where the tool is now, the robot is set up differently and its own
    /// firmware decides: nothing is refused.
    pub(super) fn check_arm(
        &self,
        travel: &Travel,
        robot: &RobotState,
        straight: bool,
    ) -> Result<()> {
        let Some(arm) = &self.arm else {
            return Ok(());
        };
        if !travel.moved.iter().any(|m| *m) {
            return Ok(());
        }
        let pose_of = |values: &[Option<f64>; 6]| -> Option<ToolPose> {
            let [Some(x), Some(y), Some(z), Some(w), Some(u), Some(v)] = *values else {
                return None;
            };
            Some(ToolPose {
                at: [x, y, z],
                turn: [w, u, v],
            })
        };
        let (Some(from), Some(to)) = (pose_of(&travel.from), pose_of(&travel.to)) else {
            return Ok(());
        };
        let near = robot.joints.unwrap_or([0.0; 6]);
        let Some(start) = arm.inverse(&from, &near) else {
            return Ok(());
        };
        let pose = |p: &ToolPose| {
            format!(
                "X{} Y{} Z{} W{} U{} V{}",
                fmt(p.at[0]),
                fmt(p.at[1]),
                fmt(p.at[2]),
                fmt(p.turn[0]),
                fmt(p.turn[1]),
                fmt(p.turn[2])
            )
        };
        if arm.inverse(&to, &start).is_none() {
            return Err(outside(
                "Pose",
                format!("the arm cannot reach {} within its joint limits", pose(&to)),
            ));
        }
        if !straight {
            return Ok(());
        }
        let far = (0..3)
            .map(|k| (to.at[k] - from.at[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        let turn = (0..3)
            .map(|k| (to.turn[k] - from.turn[k]).abs())
            .fold(0.0, f64::max);
        let count = ((far / ARM_PATH_STEP_MM)
            .max(turn / ARM_PATH_STEP_DEG)
            .ceil() as usize)
            .clamp(1, ARM_PATH_STEPS);
        let mut q = start;
        for step in ArmGeometry::straight(&from, &to, count) {
            match arm.inverse(&step, &q) {
                Some(next) => q = next,
                None => {
                    return Err(outside(
                        "Path",
                        format!(
                            "a straight line to {} leaves the arm's reach near {}",
                            pose(&to),
                            pose(&step)
                        ),
                    ))
                }
            }
        }
        Ok(())
    }

    /// Derive angles only for a new pose. In particular, keep an explicit Angle
    /// report even if the last Cartesian sample is older than the report.
    pub(super) fn track_joints(&self, state: &mut DeviceState, previous: Option<Position>) {
        let (Some(arm), Some(robot)) = (&self.arm, state.robot.as_mut()) else {
            return;
        };
        if robot.position == previous {
            return;
        }
        robot.joints = robot.position.and_then(|p| {
            let (Some(w), Some(u), Some(v)) = (p.w, p.u, p.v) else {
                return None;
            };
            let pose = ToolPose {
                at: [p.x, p.y, p.z],
                turn: [w, u, v],
            };
            arm.inverse(&pose, &robot.joints.unwrap_or([0.0; 6]))
                .map(|q| q.map(|v| (v * 1000.0).round() / 1000.0))
        });
    }

    pub(super) fn check_joint_angles(&self, command: &Parsed, robot: &RobotState) -> Result<()> {
        if let Some(arm) = &self.arm {
            if !robot.absolute {
                return Ok(());
            }
            for (joint, letter) in ['X', 'Y', 'Z', 'W', 'U', 'R'].iter().enumerate() {
                let Some(angle) = command.value(*letter) else {
                    continue;
                };
                if angle < arm.min[joint] - THETA_TOLERANCE
                    || angle > arm.max[joint] + THETA_TOLERANCE
                {
                    return Err(outside(
                        "Joint",
                        format!(
                            "joint {} cannot go to {} degrees (its limits are {} to {})",
                            joint + 1,
                            fmt(angle),
                            fmt(arm.min[joint]),
                            fmt(arm.max[joint])
                        ),
                    ));
                }
            }
            return Ok(());
        }
        let Some(geometry) = &self.geometry else {
            return Ok(());
        };
        if !robot.absolute {
            return Ok(());
        }
        for (arm, letter) in ['X', 'Y', 'Z'].iter().enumerate() {
            let Some(angle) = command.value(*letter) else {
                continue;
            };
            let low = geometry
                .theta_min
                .is_some_and(|min| angle < min - THETA_TOLERANCE);
            let high = geometry
                .theta_max
                .is_some_and(|max| angle > max + THETA_TOLERANCE);
            if low || high {
                return Err(outside(
                    "Theta",
                    format!("arm {} cannot go to {} degrees", arm + 1, fmt(angle)),
                ));
            }
        }
        Ok(())
    }
}
