//! Synthetic calibration samples and test views. No device or file access.
mod scene;
use super::{
    fit::{Calibration, Sample},
    Joints,
};
use crate::{Error, Result};
use deltax_protocol::arm::ArmGeometry;
use deltax_vision::pose::Pose;
pub use scene::{rig, Scene};
use std::sync::OnceLock;

pub const TRAIN_BIAS: Joints = [3.4, -2.6, 5.2, -4.6, 2.1, 7.0];
pub const RESET_BIAS: Joints = [-7., 3., -4., 6., -2., 8.];
pub const EXAMPLE: Joints = [4., -4., 2., 35., -30., 15.];

pub fn calibration_pose(i: i32) -> Joints {
    [(7, 17), (5, 19), (11, 25), (29, 83), (17, 41), (23, 73)]
        .map(|(a, b)| f64::from((i * a) % b - b / 2))
}

pub(super) fn flange(arm: &ArmGeometry, q: Joints) -> Pose {
    let (translation, rotation) = arm.forward_rotation(&q);
    Pose {
        translation,
        rotation,
    }
}

// A single fixed virtual rig shared by all demos. Only synthetic training views
// go into this cache, never a user's picture or current device state.
pub(super) fn calibration(arm: &ArmGeometry) -> Result<&'static Calibration> {
    static RIG: OnceLock<Option<Calibration>> = OnceLock::new();
    RIG.get_or_init(|| {
        let mut scene = Scene::default();
        let mut samples = Vec::new();
        for i in 0..32 {
            let q = calibration_pose(i);
            let frame = scene.capture(flange(arm, q));
            samples.push(Sample {
                reported: std::array::from_fn(|j| q[j] - TRAIN_BIAS[j]),
                image: scene.detect(&frame).ok()?,
            });
        }
        Calibration::fit(arm, rig(), &samples).ok()
    })
    .as_ref()
    .ok_or_else(|| Error::internal("virtual camera calibration failed"))
}
