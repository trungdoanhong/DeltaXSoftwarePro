//! Elbot dialect (six-axis arm, ELBOT-V1). Motion parameters travel as on the Delta X S:
//! `F A J S E` on the move line itself, or on `M210` when no move is wanted. What differs is
//! that the robot reports its drives (`M463`, `DriveFault:…`), which the shared robot family
//! folds into `RobotState::drives`.
//!
//! The rest is data in `profiles/elbot.toml`: Home leaves the emergency stop only when it is
//! latched, switches the drives on (`M85`) and moves every joint to its home angle (`G28`);
//! motors off (`M84`), the brakes, the Home reference and the stored settings are the
//! operator's.
//!
//! Source: `docs/reference/devices/robot-elbot.md`.

use super::delta_xs::DeltaXs;
use super::robot::{Dialect, Robot};
use deltax_contract::{MotionParams, Result, RobotState};

pub(crate) struct Elbot;

impl Dialect for Elbot {
    fn move_lines(
        &self,
        robot: &Robot,
        coords: &str,
        motion: &MotionParams,
        state: &RobotState,
    ) -> Result<Vec<String>> {
        DeltaXs.move_lines(robot, coords, motion, state)
    }

    fn set_motion_lines(
        &self,
        robot: &Robot,
        motion: &MotionParams,
        state: &RobotState,
    ) -> Result<Vec<String>> {
        DeltaXs.set_motion_lines(robot, motion, state)
    }

    fn edges_on_move_line(&self) -> bool {
        true
    }

    fn reports_drives(&self) -> bool {
        true
    }

    /// Outside the reach or a joint limit, or a straight line the joints cannot follow
    /// (Home's straight wrist). Nothing has moved.
    fn refuses_reach(&self, message: &str) -> bool {
        message.contains("DesiredPoint is outside the moving area")
            || message.contains("Linear move is unreachable or discontinuous")
    }
}
