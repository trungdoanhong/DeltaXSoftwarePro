//! Independent projections, with no scene, training poses, or simulator clock.
use deltax_contract::HomeSquares;
use deltax_core::vision_home::{
    fit::{Calibration, Sample},
    geometry::{compose, Observation, Rig},
    Joints,
};
use deltax_protocol::arm;
use deltax_vision::pose::{Camera, Pose, View};

#[test]
fn calibration_uses_the_supplied_camera_and_mounts() {
    let arm = arm::elbot();
    let rig = Rig {
        camera: Camera {
            size: [1600, 1200],
            focal: 1520.,
            centre: [776., 578.],
            lens: Default::default(),
        },
        base_centre: Pose {
            translation: [715., 48., 580.],
            rotation: arm::rotation([115., 8., -10.]),
        },
        wrist_centre: Pose {
            translation: [45., 23., 54.],
            rotation: arm::rotation([10., 5., 160.]),
        },
    };
    let eye = Pose {
        rotation: [[-1., 0., 0.], [0., 0., -1.], [0., -1., 0.]],
        translation: [235., 755., 2460.],
    };
    // Construct the measured corners directly relative to each surveyed centre.
    let project = |centre: Pose, square: u8| -> View {
        let mut view = Vec::new();
        for y in 1..8 {
            for x in 1..8 {
                let s = f64::from(square);
                let point = [f64::from(x) * s, f64::from(8 - y) * s, 0.];
                let offset = [point[0] - 4. * s, point[1] - 4. * s, 0.];
                let px = rig.camera.project(&compose(eye, centre), offset).unwrap();
                view.push((point, px));
            }
        }
        view
    };
    let observe = |q: Joints, squares: HomeSquares| {
        let (translation, rotation) = arm.forward_rotation(&q);
        Observation {
            squares,
            base: project(rig.base_centre, squares.base),
            wrist: project(
                compose(
                    Pose {
                        translation,
                        rotation,
                    },
                    rig.wrist_centre,
                ),
                squares.wrist,
            ),
        }
    };
    let bias = [1.5, -0.9, 2.1, -1.2, 2.6, -3.];
    let samples: Vec<_> = (0..24)
        .map(|i| {
            let q = [3, 5, 7, 11, 13, 17].map(|k| f64::from((i * k) % 23 - 11));
            Sample {
                reported: std::array::from_fn(|j| q[j] - bias[j]),
                image: observe(
                    q,
                    HomeSquares {
                        base: 47,
                        wrist: 28,
                    },
                ),
            }
        })
        .collect();
    let fit = Calibration::fit(&arm, rig, &samples).unwrap();
    assert!(super::max_error(fit.offset, bias) < 0.01);
    let target = [2., 3., -4., 24., -28., 13.];
    let image = observe(
        target,
        HomeSquares {
            base: 22,
            wrist: 21,
        },
    );
    let recovered = fit.recover(&arm, &image, Some((target, [10.; 6]))).unwrap();
    assert!(super::max_error(recovered, target) < 0.01);
}

#[test]
fn invalid_sensor_geometry_is_rejected_before_cropping() {
    use deltax_core::vision_home::detection::detect;
    use deltax_vision::frame::Frame;
    let blank = Frame::filled(16, 12, [255; 3]);
    for (split, size) in [(0, [16, 12]), (17, [16, 12]), (5, [12, 16]), (5, [0, 0])] {
        assert_eq!(
            detect(&blank, HomeSquares::default(), split, size)
                .err()
                .as_deref(),
            Some("frame does not match calibration")
        );
    }
}
