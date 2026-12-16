//! Read-only Vision Home Recovery for a simulated Elbot. No ports, motion or Home writes.
pub mod camera;
pub mod fit;
mod print;

use crate::{
    ConnectionState, Engine, Error, HomeObservation, HomeQuality, HomeSquares, HomeView,
    LinkConfig, Result,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use camera::{detect, Scene};
use deltax_protocol::arm::{self, ArmGeometry};
use deltax_vision::pose::Pose;
use fit::{Calibration, Reject, Sample};
use std::sync::OnceLock;

pub type Joints = [f64; 6];
pub const TRAIN_BIAS: Joints = [3.4, -2.6, 5.2, -4.6, 2.1, 7.0];
pub const RESET_BIAS: Joints = [-7., 3., -4., 6., -2., 8.];
pub const EXAMPLE: Joints = [4., -4., 2., 35., -30., 15.];

pub fn calibration_pose(i: i32) -> Joints {
    [(7, 17), (5, 19), (11, 25), (29, 83), (17, 41), (23, 73)]
        .map(|(a, b)| f64::from((i * a) % b - b / 2))
}

fn flange(arm: &ArmGeometry, q: Joints) -> Pose {
    let (translation, rotation) = arm.forward_rotation(&q);
    Pose {
        translation,
        rotation,
    }
}

// A single fixed virtual rig shared by all demos. Only synthetic training views
// go into this cache, never a user's picture or current device state.
fn calibration(arm: &ArmGeometry) -> Result<&'static Calibration> {
    static RIG: OnceLock<Option<Calibration>> = OnceLock::new();
    RIG.get_or_init(|| {
        let mut scene = Scene::default();
        let mut samples = Vec::new();
        for i in 0..32 {
            let q = calibration_pose(i);
            samples.push(Sample {
                reported: std::array::from_fn(|j| q[j] - TRAIN_BIAS[j]),
                image: detect(&scene.capture(flange(arm, q)), HomeSquares::default()).ok()?,
            });
        }
        Calibration::fit(arm, &samples).ok()
    })
    .as_ref()
    .ok_or_else(|| Error::internal("virtual camera calibration failed"))
}

fn check_squares(squares: HomeSquares) -> Result<()> {
    let max = HomeSquares::default();
    if !(20..=max.base).contains(&squares.base) || !(20..=max.wrist).contains(&squares.wrist) {
        return Err(Error::invalid(
            "board size outside the simulated mount limits",
        ));
    }
    Ok(())
}

impl Engine {
    fn check_home_simulator(&self, device: &str) -> Result<()> {
        let info = self.get_device(device)?;
        if info.connection != ConnectionState::Connected
            || info.config.profile != "elbot"
            || !matches!(info.config.link, LinkConfig::Simulated {ref model} if model=="elbot")
        {
            return Err(Error::invalid("select a connected simulated Elbot"));
        }
        Ok(())
    }

    /// On the blocking pool. The snapshot is read directly from the simulator,
    /// even when the controller has no known position after a power cycle.
    pub fn vision_home(
        &self,
        device: &str,
        view: HomeView,
        squares: HomeSquares,
    ) -> Result<HomeObservation> {
        self.check_home_simulator(device)?;
        check_squares(squares)?;
        let arm = arm::elbot();
        let rig = calibration(&arm)?;
        let (q, moving) = match view {
            HomeView::Live => {
                let snap = self
                    .devices
                    .simulated_snapshot(device)
                    .ok_or_else(|| Error::invalid("simulator unavailable"))?;
                let joints = serde_json::from_value(snap["joints"].clone())
                    .map_err(|_| Error::invalid("no simulated joint readings"))?;
                (joints, snap["moving"].as_bool().unwrap_or(true))
            }
            HomeView::Example | HomeView::Obscured => (EXAMPLE, false),
            HomeView::Straight => ([0.; 6], false),
        };
        if !arm.within_limits(&q) {
            return Err(Error::invalid("invalid simulated joint readings"));
        }
        let mut frame = Scene::new(squares).capture(flange(&arm, q));
        if view == HomeView::Obscured {
            for row in frame.rgb.chunks_exact_mut(frame.width as usize * 3) {
                row[(camera::SPLIT * camera::scale(squares)) as usize * 3..].fill(80);
            }
        }
        let mut observation = HomeObservation {
            jpeg: STANDARD.encode(frame.scaled_down(camera::camera().size[0]).to_jpeg(82)?),
            quality: if moving {
                HomeQuality::Moving
            } else {
                HomeQuality::PoorView
            },
            reported: std::array::from_fn(|j| q[j] - RESET_BIAS[j]),
            candidates: Vec::new(),
            flange: None,
            rms_px: None,
            boards: Vec::new(),
            size: camera::camera().size,
        };
        if moving {
            return Ok(observation);
        }
        let Ok(image) = detect(&frame, squares) else {
            return Ok(observation);
        };
        observation.boards = [&image.base, &image.wrist]
            .iter()
            .map(|view| view.iter().map(|(_, xy)| *xy).collect())
            .collect();
        observation.quality = match rig.branches(&arm, &image) {
            Ok((candidates, rms)) => {
                observation.flange = candidates.first().map(|q| {
                    let p = arm.forward(q);
                    let [x, y, z] = p.at;
                    let [w, u, v] = p.turn;
                    [x, y, z, w, u, v]
                });
                observation.candidates = candidates;
                observation.rms_px = Some(rms);
                HomeQuality::Measured
            }
            Err(Reject::Singular) => HomeQuality::Singular,
            Err(Reject::PoorView) => HomeQuality::PoorView,
            Err(_) => HomeQuality::Unreachable,
        };
        Ok(observation)
    }
}
