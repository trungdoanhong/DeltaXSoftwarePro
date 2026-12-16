//! Read-only Vision Home Recovery for a simulated Elbot. No ports, motion or Home writes.
pub mod detection;
pub mod fit;
pub mod geometry;
mod print;
pub mod simulation;

use crate::{
    charuco_spec, ConnectionState, Engine, Error, HomeObservation, HomeQuality, HomeSquares,
    HomeView, LinkConfig, Result,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use deltax_protocol::arm;
use fit::Reject;
use simulation::{Scene, EXAMPLE, RESET_BIAS};

pub type Joints = [f64; 6];

fn check_squares(squares: HomeSquares) -> Result<()> {
    if !charuco_spec().fits_mounts(squares) {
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
        let calibration = simulation::calibration(&arm)?;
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
        let mut scene = Scene::new(squares);
        let mut frame = scene.capture(simulation::flange(&arm, q));
        if view == HomeView::Obscured {
            scene.obscure_wrist(&mut frame);
        }
        let size = simulation::rig().camera.size;
        let mut observation = HomeObservation {
            jpeg: STANDARD.encode(frame.scaled_down(size[0]).to_jpeg(82)?),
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
            size,
        };
        if moving {
            return Ok(observation);
        }
        let Ok(image) = scene.detect(&frame) else {
            return Ok(observation);
        };
        observation.boards = [&image.base, &image.wrist]
            .iter()
            .map(|view| view.iter().map(|(_, xy)| *xy).collect())
            .collect();
        observation.quality = match calibration.branches(&arm, &image) {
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
