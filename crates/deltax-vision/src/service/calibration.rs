//! Camera mappings, board measurements and conversion to robot coordinates.

use super::*;

impl VisionService {
    /// Store the calibration of a camera and return it with its fit. No points: forget it.
    pub fn set_calibration(
        &self,
        camera: &str,
        mut calibration: Calibration,
    ) -> Result<Calibration> {
        for p in &calibration.points {
            let all = [p.image[0], p.image[1], p.robot[0], p.robot[1]];
            if all.iter().any(|v| !v.is_finite()) {
                return Err(Error::invalid("A calibration point has no position."));
            }
        }
        if let Some(tool) = &calibration.tool {
            if !tool.gaps_mm.iter().all(|g| g.is_finite() && *g > 0.0) {
                return Err(Error::invalid(
                    "Give the tool's three gaps (P1–P2, P2–P3, P3–P4) in mm, each more than 0.",
                ));
            }
            let marks = tool
                .placements
                .iter()
                .flat_map(|p| p.image.iter().chain(&p.robot));
            if marks.flatten().any(|v| !v.is_finite())
                || tool
                    .placements
                    .iter()
                    .any(|p| p.image.len() > 2 || p.robot.len() > 2)
            {
                return Err(Error::invalid(
                    "A tool placement has a mark with no position, or more than 2 marks on one side.",
                ));
            }
        }
        if calibration.image_size.is_none() {
            calibration.image_size = self
                .last
                .lock()
                .get(camera)
                .map(|shot| [shot.frame.width, shot.frame.height]);
        }
        calibration.updated_ms = Some(now_ms());
        let mut calibration = calib::solved(calibration);
        let mut inner = self.inner.lock();
        // One calibration per camera and robot: it replaces the one it is for, in its place
        // (the camera's first stays first: parts are listed in its robot's coordinates).
        let same = |s: &CameraSetup| s.camera == camera && same_robot(&s.calibration, &calibration);
        let at = inner.stored.setups.iter().position(same);
        let now = at.map(|at| &inner.stored.setups[at].calibration);
        // Nothing there yet: nobody's work is lost (one copied from another camera, or made
        // for another robot, brings a revision of its own).
        if let Some(now) = now {
            if now.revision != calibration.revision {
                return Err(Error::stale(
                    format!("the calibration of camera {camera}"),
                    now.revision,
                    calibration.revision,
                ));
            }
            let updated_ms = now.updated_ms;
            if *now
                == (Calibration {
                    updated_ms,
                    ..calibration.clone()
                })
            {
                return Ok(now.clone());
            }
        }
        inner.stored.setups.retain(|s| !same(s));
        // A chessboard alone is kept too: the marks that place it come next.
        calibration.revision = 0;
        if !calibration.points.is_empty() || calibration.board.is_some() {
            calibration.revision = inner.stored.next_revision();
            let setup = CameraSetup {
                camera: camera.to_string(),
                calibration: calibration.clone(),
            };
            match at {
                Some(at) => inner.stored.setups.insert(at, setup),
                None => inner.stored.setups.push(setup),
            }
        }
        self.keep(&inner)?;
        Ok(calibration)
    }

    /// The first calibration of `camera` (parts are listed in its robot's coordinates), when
    /// it has one.
    pub fn calibration(&self, camera: &str) -> Option<Calibration> {
        self.calibrations(camera).into_iter().next()
    }

    /// Every calibration of `camera`, one per robot, the first one first.
    pub fn calibrations(&self, camera: &str) -> Vec<Calibration> {
        let inner = self.inner.lock();
        inner
            .stored
            .setups
            .iter()
            .filter(|s| s.camera == camera)
            .map(|s| s.calibration.clone())
            .collect()
    }

    /// Pixels of `frame` → robot mm now, when the camera is calibrated: for a camera on the
    /// arm, moved by as much as the robot moved since the calibration. An error when the
    /// robot's place is not known or it is at another height.
    pub(super) fn fit_now(&self, camera: &str, frame: &Frame) -> Result<Option<calib::Mapping>> {
        let Some(fit) = self.fit_for(camera, frame) else {
            return Ok(None);
        };
        let Some((on_arm, robot)) = self
            .calibration(camera)
            .and_then(|c| c.on_arm.map(|at| (at, c.robot)))
        else {
            return Ok(Some(fit));
        };
        let now = match self.robot_now(robot.as_deref()) {
            Ok(now) => now,
            // Practice without a robot: it stands where it was calibrated.
            Err(e) if camera == SIM_ARM_CAMERA && e.code == ErrorCode::NotFound => PRACTICE_ARM_AT,
            Err(e) => {
                return Err(Error::new(
                    e.code,
                    format!(
                        "The camera rides on the robot, so its parts need where the robot is: {}",
                        e.message
                    ),
                ))
            }
        };
        if (now[2] - on_arm[2]).abs() > ARM_Z_TOLERANCE {
            return Err(Error::invalid(format!(
                "The camera rides on the robot and was calibrated with the robot at Z {:.1} mm; the robot is at Z {:.1} mm. Take pictures at the calibration's height.",
                on_arm[2], now[2]
            )));
        }
        Ok(Some(fit.shifted([now[0] - on_arm[0], now[1] - on_arm[1]])))
    }

    /// Pixels of `frame` → robot mm, when the camera is calibrated (for a camera on the arm,
    /// with the robot where it stood for the calibration).
    pub(super) fn fit_for(&self, camera: &str, frame: &Frame) -> Option<calib::Mapping> {
        let inner = self.inner.lock();
        let calibration = &inner
            .stored
            .setups
            .iter()
            .find(|s| s.camera == camera)?
            .calibration;
        Some(calib::mapping(calibration)?.for_width(frame.width))
    }

    /// Find a chessboard in a new picture of `camera` and fit it (lens and plane). Nothing is
    /// stored: the calibration step saves it with its points.
    pub fn find_board(
        &self,
        camera: &str,
        spec: BoardSpec,
        tool: Option<[f64; 2]>,
    ) -> Result<BoardCalibration> {
        let frame = self.capture(camera, tool, tokio::time::Instant::now())?;
        calib::board_calibration(&frame, spec).map_err(|e| Error::new(ErrorCode::NotFound, e))
    }
}

/// `found` with robot coordinates when there is a calibration.
pub(super) fn in_robot_mm(
    mut found: Vec<FoundPart>,
    fit: Option<&calib::Mapping>,
) -> Vec<FoundPart> {
    let Some(m) = fit else {
        return found;
    };
    for part in &mut found {
        let [x, y] = m.apply([part.u, part.v]);
        part.x = Some(x);
        part.y = Some(y);
        // The size and the direction are of the box, measured at its middle.
        let at = part.box_centre.unwrap_or([part.u, part.v]);
        part.box_centre_mm = part.box_centre.map(|c| m.apply(c));
        match part.angle {
            Some(angle) => {
                part.length_mm = Some(m.length_mm(at, angle, part.length));
                part.width_mm = Some(m.length_mm(at, angle + 90.0, part.width));
                part.angle_robot = Some(match part.angle_period {
                    Some(period) => crate::shape::fold(m.direction_robot(at, angle), period),
                    None => m.angle_robot(at, angle),
                });
            }
            None => {
                let size = m.mm_per_px(at);
                part.length_mm = Some(part.length * size);
                part.width_mm = Some(part.width * size);
            }
        }
    }
    found
}

/// Whether two calibrations of one camera are for the same robot. One made before robots
/// were told apart (no robot) stands for any.
pub(super) fn same_robot(a: &Calibration, b: &Calibration) -> bool {
    match (a.robot.as_deref(), b.robot.as_deref()) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => true,
    }
}
