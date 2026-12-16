//! Surveyed inputs to estimation. The optical pose relative to the base is unknown.
use crate::{charuco_spec, HomeSquares};
use deltax_vision::pose::{self, Camera, Pose, View};

#[derive(Clone, Copy)]
pub struct Rig {
    pub camera: Camera,
    /// Pose of the reference board centre in the robot base frame.
    pub base_centre: Pose,
    /// Pose of the moving board centre in the flange frame.
    pub wrist_centre: Pose,
}

impl Rig {
    pub fn base_mount(&self, square: u8) -> Pose {
        origin(self.base_centre, square)
    }
    pub fn wrist_mount(&self, square: u8) -> Pose {
        origin(self.wrist_centre, square)
    }
}

// The measured centres stay in place when the grid dimensions change.
fn origin(centre: Pose, square: u8) -> Pose {
    let half = f64::from(charuco_spec().grid) * f64::from(square) / 2.;
    Pose {
        translation: pose::apply(&centre, [-half, -half, 0.]),
        ..centre
    }
}

pub fn compose(a: Pose, b: Pose) -> Pose {
    Pose {
        rotation: pose::mul(&a.rotation, &b.rotation),
        translation: pose::apply(&a, b.translation),
    }
}

pub fn inverse(p: Pose) -> Pose {
    Pose {
        rotation: std::array::from_fn(|i| std::array::from_fn(|j| p.rotation[j][i])),
        translation: p.position(),
    }
}

#[derive(Clone)]
pub struct Observation {
    pub squares: HomeSquares,
    pub base: View,
    pub wrist: View,
}
