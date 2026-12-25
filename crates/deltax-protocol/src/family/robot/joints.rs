//! Joint tracking and reach checks for direct robot commands.
use super::*;
use crate::arm::ToolPose;

/// A straight move of a six-joint arm is checked every this many mm or degrees, at most
/// this many times.
const ARM_PATH_STEP_MM: f64 = 10.0;
const ARM_PATH_STEP_DEG: f64 = 5.0;
const ARM_PATH_STEPS: usize = 400;

/// G07's letters for an arm's joints 1 to 6.
const JOINT_LETTERS: [char; 6] = ['X', 'Y', 'Z', 'W', 'U', 'R'];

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

    /// An arm's move to joint angles, said as an absolute one whatever the mode is.
    pub(super) fn joint_move_lines(
        &self,
        robot: &RobotState,
        action: &DeviceAction,
        joints: &[Option<f64>; 6],
        feed: Option<f64>,
    ) -> Result<Vec<String>> {
        if self.arm.is_none() {
            return Err(wrong_action(&self.base.info, action));
        }
        if joints.iter().flatten().chain(&feed).any(|v| !v.is_finite()) {
            return Err(Error::invalid("the joint angles must be numbers"));
        }
        let words: Vec<String> = JOINT_LETTERS
            .iter()
            .zip(joints)
            .filter_map(|(letter, angle)| angle.map(|a| format!("{letter}{}", fmt(a))))
            .collect();
        if words.is_empty() {
            return Err(Error::invalid("the move names no joint"));
        }
        let motion = MotionParams {
            feed,
            ..MotionParams::default()
        };
        self.check_motion(&motion)?;
        let mut line = format!("G07 {}", words.join(" "));
        if let Some(feed) = feed {
            line.push_str(&format!(" F{}", fmt(feed)));
        }
        let mut lines = vec![line];
        if !robot.absolute {
            lines.insert(0, "G90".to_string());
            lines.push("G91".to_string());
        }
        lines.extend(self.restore_lines(&motion, robot)?);
        // Where the tool is after it has to be read back, with the angles.
        lines.push(self.def.position_query.clone());
        lines.extend(self.def.angles_query.clone());
        Ok(lines)
    }

    pub(super) fn check_joint_angles(&self, command: &Parsed, robot: &RobotState) -> Result<()> {
        if let Some(arm) = &self.arm {
            for (joint, letter) in JOINT_LETTERS.iter().enumerate() {
                let Some(mut angle) = command.value(*letter) else {
                    continue;
                };
                // In relative mode the value is a turn from where the joint is.
                if !robot.absolute {
                    let Some(from) = robot.joints.filter(|_| robot.position_trusted) else {
                        return Ok(());
                    };
                    angle += from[joint];
                }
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
