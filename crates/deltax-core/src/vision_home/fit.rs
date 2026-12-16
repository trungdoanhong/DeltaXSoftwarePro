//! Estimation only. No simulator handle, motion commands or stored home.
use super::{
    geometry::{compose, inverse, Observation, Rig},
    Joints,
};
use crate::charuco_spec;
use deltax_protocol::arm::{self, ArmGeometry, ToolPose};
use deltax_vision::pose::{self, Pose, View};

// Experiment acceptance criteria, not hardware tolerances.
const MAX_RMS_PX: f64 = 0.65;
const MIN_BEND_DEG: f64 = 5.;

#[derive(Debug, PartialEq)]
pub enum Reject {
    PoorView,
    InsufficientMotion,
    Inconsistent,
    Singular,
    Ambiguous(usize),
}

#[derive(Clone)]
pub struct Sample {
    pub reported: Joints,
    pub image: Observation,
}

pub fn corrected(reported: Joints, offset: Joints) -> Joints {
    std::array::from_fn(|j| reported[j] + offset[j])
}

fn locate(rig: &Rig, view: &View) -> Result<pose::Located, Reject> {
    if view.len() != charuco_spec().corners() {
        return Err(Reject::PoorView);
    }
    pose::locate(&rig.camera, view, None)
        .filter(|p| p.rms_px <= MAX_RMS_PX)
        .ok_or(Reject::PoorView)
}

fn rms(residuals: &[f64]) -> f64 {
    (residuals.iter().map(|v| v * v).sum::<f64>() / (residuals.len() / 2) as f64).sqrt()
}

pub struct Calibration {
    pub offset: Joints,
    rig: Rig,
    camera_from_base: Pose,
}

impl Calibration {
    pub fn uncorrected(&self) -> Self {
        Self {
            offset: [0.; 6],
            ..*self
        }
    }

    fn residuals(&self, arm: &ArmGeometry, sample: &Sample, out: &mut Vec<f64>) {
        let (translation, rotation) =
            arm.forward_rotation(&corrected(sample.reported, self.offset));
        let wrist = compose(
            Pose {
                translation,
                rotation,
            },
            self.rig.wrist_mount(sample.image.squares.wrist),
        );
        pose::push_misses(
            &self.rig.camera,
            &compose(self.camera_from_base, wrist),
            &sample.image.wrist,
            out,
        );
    }

    pub fn wrist_rms(&self, arm: &ArmGeometry, samples: &[Sample]) -> f64 {
        let mut out = Vec::new();
        for s in samples {
            self.residuals(arm, s, &mut out);
        }
        rms(&out)
    }

    // Estimate a common fixed camera and six constant zero errors. The known base
    // board anchors J1; the indexed flange mount anchors J6.
    pub fn fit(arm: &ArmGeometry, rig: Rig, samples: &[Sample]) -> Result<Self, Reject> {
        if samples.len() < 12
            || (0..6).any(|j| {
                let (min, max) = samples
                    .iter()
                    .map(|s| s.reported[j])
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                        (lo.min(v), hi.max(v))
                    });
                max - min < 10.
            })
        {
            return Err(Reject::InsufficientMotion);
        }
        let seed = compose(
            locate(&rig, &samples[0].image.base)?.pose,
            inverse(rig.base_mount(samples[0].image.squares.base)),
        );
        let unpack = |p: &[f64]| Self {
            rig,
            offset: std::array::from_fn(|j| p[j]),
            camera_from_base: Pose {
                rotation: pose::mul(&pose::rot([p[6], p[7], p[8]]), &seed.rotation),
                translation: std::array::from_fn(|i| seed.translation[i] + p[9 + i]),
            },
        };
        let residuals = |p: &[f64], out: &mut Vec<f64>| {
            out.clear();
            let model = unpack(p);
            for s in samples {
                let base = compose(model.camera_from_base, rig.base_mount(s.image.squares.base));
                pose::push_misses(&rig.camera, &base, &s.image.base, out);
                model.residuals(arm, s, out);
            }
        };
        let p = pose::least_squares(vec![0.; 12], &residuals, 30).ok_or(Reject::Inconsistent)?;
        let model = unpack(&p);
        for s in samples {
            model.check_base(&s.image)?;
            let error = model.wrist_rms(arm, std::slice::from_ref(s));
            if !arm.within_limits(&corrected(s.reported, model.offset))
                || s.image.wrist.len() != charuco_spec().corners()
                || !error.is_finite()
                || error > MAX_RMS_PX
            {
                return Err(Reject::Inconsistent);
            }
        }
        Ok(model)
    }

    fn check_base(&self, image: &Observation) -> Result<(), Reject> {
        let mut errors = Vec::new();
        pose::push_misses(
            &self.rig.camera,
            &compose(
                self.camera_from_base,
                self.rig.base_mount(image.squares.base),
            ),
            &image.base,
            &mut errors,
        );
        if image.base.len() == charuco_spec().corners() && rms(&errors) <= MAX_RMS_PX {
            Ok(())
        } else {
            Err(Reject::PoorView)
        }
    }

    // After power loss the old offsets are invalid. Only the camera calibration
    // survives. Enumerate branches before consulting any external reference.
    pub(super) fn branches(
        &self,
        arm: &ArmGeometry,
        image: &Observation,
    ) -> Result<(Vec<Joints>, f64), Reject> {
        self.check_base(image)?;
        let located = locate(&self.rig, &image.wrist)?;
        let wrist = compose(inverse(self.camera_from_base), located.pose);
        let flange = compose(wrist, inverse(self.rig.wrist_mount(image.squares.wrist)));
        let target = ToolPose {
            at: flange.translation,
            turn: arm::turn_of(&flange.rotation),
        };
        let mut candidates = Vec::new();
        for branch in arm.solutions(&target, &[0.; 6]) {
            // Only J6 spans more than 360 degrees. IK gives its closest turn.
            for turns in -2..=2 {
                let mut q = branch;
                q[5] += f64::from(turns) * 360.;
                if arm.within_limits(&q) {
                    if q[4].abs() < MIN_BEND_DEG {
                        return Err(Reject::Singular);
                    }
                    candidates.push(q);
                }
            }
        }
        if candidates.is_empty() {
            return Err(Reject::Inconsistent);
        }
        Ok((candidates, located.rms_px))
    }

    pub fn recover(
        &self,
        arm: &ArmGeometry,
        image: &Observation,
        prior: Option<(Joints, Joints)>,
    ) -> Result<Joints, Reject> {
        let (mut candidates, _) = self.branches(arm, image)?;
        if let Some((near, bounds)) = prior {
            candidates.retain(|q| (0..6).all(|j| (q[j] - near[j]).abs() <= bounds[j]));
        }
        match candidates.as_slice() {
            [] => Err(Reject::Inconsistent),
            [q] => Ok(*q),
            _ => Err(Reject::Ambiguous(candidates.len())),
        }
    }
}
