//! Vision Home Recovery experiment. All movement is confined to an in-memory Elbot.
//! Run with cargo test --offline -p deltax-core --test vision_home_recovery -- --nocapture
//! Optionally save the simulated recovery image with VISION_HOME_FRAME=/path/to/frame.jpg.
use deltax_core::vision_home::{
    calibration_pose, camera, fit, Joints, EXAMPLE, RESET_BIAS, TRAIN_BIAS,
};

use camera::{detect, Scene};
use deltax_contract::{LinkEvent, OpenLink};
use deltax_protocol::arm;
use deltax_sim::{SimOptions, Simulator};
use deltax_vision::pose::Pose;
use fit::{corrected, Calibration, Reject, Sample};
use std::time::Duration;

async fn settle(sim: &Simulator, link: &mut OpenLink, target: Joints) -> (Joints, Pose) {
    let [x, y, z, w, u, r] = target;
    link.tx
        .send_line(&format!("G07 X{x} Y{y} Z{z} W{w} U{u} R{r}"))
        .await
        .unwrap();
    let Some(LinkEvent::Line { text, .. }) =
        tokio::time::timeout(Duration::from_secs(120), link.rx.recv())
            .await
            .unwrap()
    else {
        panic!("missing simulator reply")
    };
    assert_eq!(text, "Ok");
    let snap = sim.snapshot();
    assert_eq!(snap["moving"], false);
    let joints = serde_json::from_value(snap["joints"].clone()).unwrap();
    let [x, y, z, w, u, v] =
        ["x", "y", "z", "w", "u", "v"].map(|k| snap["position"][k].as_f64().unwrap());
    (
        joints,
        Pose {
            rotation: arm::rotation([w, u, v]),
            translation: [x, y, z],
        },
    )
}

fn difference(a: Joints, b: Joints) -> Joints {
    std::array::from_fn(|i| a[i] - b[i])
}

fn max_error(a: Joints, b: Joints) -> f64 {
    difference(a, b)
        .into_iter()
        .map(f64::abs)
        .fold(0., f64::max)
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f64>()
        .sqrt()
}

#[tokio::test(start_paused = true)]
async fn estimate_joint_zeros_then_recover_at_rest() {
    let sim = Simulator::spawn(
        "elbot",
        SimOptions {
            time_scale: 1.,
            start_homed: true,
        },
    )
    .unwrap();
    let mut link = sim.connect();
    let mut scene = Scene::default();
    let arm = arm::elbot();
    let bias = TRAIN_BIAS;
    let mut samples = Vec::new();
    let mut truth = Vec::new();
    for i in 0..40 {
        let q = calibration_pose(i);
        let (actual, flange) = settle(&sim, &mut link, q).await;
        truth.push((actual, flange.translation));
        samples.push(Sample {
            reported: difference(actual, bias),
            image: detect(&scene.capture(flange)).unwrap(),
        });
    }
    let (training, held_out) = samples.split_at(32);
    let unseen = &truth[training.len()..];
    let model = Calibration::fit(&arm, training).unwrap();
    let before = model.uncorrected();
    let initial = before.wrist_rms(&arm, held_out);
    let final_px = model.wrist_rms(&arm, held_out);
    let max_mm = held_out
        .iter()
        .zip(unseen)
        .map(|(s, (_, p))| distance(arm.forward(&corrected(s.reported, model.offset)).at, *p))
        .fold(0., f64::max);
    println!(
        "32 poses | injected {bias:?} deg | fitted {:.4?} deg | max error {:.4} deg",
        model.offset,
        max_error(model.offset, bias)
    );
    println!("8 unseen poses | wrist RMS {initial:.3} -> {final_px:.3} px | max position error {max_mm:.3} mm");
    assert!(max_error(model.offset, bias) < 0.1);
    assert!(final_px < 0.5 && final_px < initial / 10.);
    assert!(max_mm < 1.);
    assert!(matches!(
        Calibration::fit(&arm, &vec![samples[0].clone(); 32]),
        Err(Reject::InsufficientMotion)
    ));

    // Replay each unseen view independently with changed references, without
    // feeding any previous recovery into the next one.
    let reset_bias = RESET_BIAS;
    let mut accepted = 0;
    for (s, &(actual, position)) in held_out.iter().zip(unseen) {
        let near = difference(actual, reset_bias);
        assert!(model.recover(&arm, &s.image, None).is_err());
        match model.recover(&arm, &s.image, Some((near, [15.; 6]))) {
            Ok(q) => {
                accepted += 1;
                let deg = max_error(q, actual);
                let mm = distance(arm.forward(&q).at, position);
                assert!(deg < 1. && mm < 1.);
                println!("J5 {} deg | error {deg:.4} deg | {mm:.3} mm", actual[4]);
            }
            Err(e) => {
                assert_eq!(e, Reject::Singular);
                assert!(actual[4].abs() < 5.);
                println!("J5 {} deg | {e:?}", actual[4]);
            }
        }
    }

    assert_eq!(accepted, 7);

    let (_, straight) = settle(&sim, &mut link, [0.; 6]).await;
    let view = detect(&scene.capture(straight)).unwrap();
    assert_eq!(model.recover(&arm, &view, None), Err(Reject::Singular));

    // Simulated loss of joint references at rest. These new errors are unrelated
    // to the training set. The estimator never sees the simulator's true angles.
    let (actual, flange) = settle(&sim, &mut link, EXAMPLE).await;
    drop(link);
    let reported = difference(actual, reset_bias);
    let frame = scene.capture(flange);
    if let Some(path) = std::env::var_os("VISION_HOME_FRAME") {
        std::fs::write(path, frame.to_jpeg(93).unwrap()).unwrap();
    }
    let image = detect(&frame).unwrap();
    let mut obscured = frame;
    for row in obscured.rgb.chunks_exact_mut(obscured.width as usize * 3) {
        row[camera::SPLIT as usize * 3..].fill(80);
    }
    assert!(detect(&obscured).is_err());
    let unknown = model.recover(&arm, &image, None);
    println!("One image, no prior: {unknown:?}");
    assert_eq!(unknown, Err(Reject::Ambiguous(4)));
    let mut bounds = [15.; 6];
    bounds[5] = 720.;
    assert_eq!(
        model.recover(&arm, &image, Some((reported, bounds))),
        Err(Reject::Ambiguous(2))
    );
    let prior = Some((reported, [15.; 6]));
    let q = model.recover(&arm, &image, prior).unwrap();
    let mm = distance(arm.forward(&q).at, flange.translation);
    let correction = difference(q, reported);
    println!("One image, +/-15 deg prior | correction {correction:.4?} deg | max error {:.4} deg | position error {mm:.3} mm", max_error(q,actual));
    assert!(max_error(correction, reset_bias) < 1. && mm < 1.);
    // Same picture, different independently known turn. A wrong prior would
    // silently select the wrong turn, so a stale pose is no guarantee.
    let mut other_turn = reported;
    other_turn[5] -= 360.;
    let alternative = model
        .recover(&arm, &image, Some((other_turn, [15.; 6])))
        .unwrap();
    assert!((q[5] - alternative[5] - 360.).abs() < 1e-6);
    assert_eq!(
        model.recover(&arm, &image, Some((reported, [1.; 6]))),
        Err(Reject::Inconsistent)
    );
    let mut bad = image.clone();
    bad.wrist[0].1[0] += 25.;
    assert_eq!(model.recover(&arm, &bad, prior), Err(Reject::PoorView));
    let mut moved = image;
    for (_, xy) in &mut moved.base {
        xy[0] += 5.;
    }
    assert_eq!(model.recover(&arm, &moved, prior), Err(Reject::PoorView));
}

#[tokio::test]
async fn desktop_views_read_only_a_connected_simulated_arm() {
    use deltax_core::{CommandOrigin::Manual, Engine, HomeQuality, HomeView};
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .unwrap();
    let id = engine
        .start_demo(Some("elbot".into()), Manual)
        .await
        .unwrap()
        .config
        .id;
    let before = engine.get_device(&id).unwrap().state.robot.unwrap();
    for (view, quality) in [
        (HomeView::Example, HomeQuality::Measured),
        (HomeView::Straight, HomeQuality::Singular),
        (HomeView::Obscured, HomeQuality::PoorView),
        (HomeView::Live, HomeQuality::Singular),
    ] {
        let obs = engine.vision_home(&id, view).unwrap();
        assert_eq!(obs.quality, quality, "{view:?}");
        if quality == HomeQuality::Measured {
            assert_eq!(obs.candidates.len(), 4);
            assert_eq!(obs.boards.len(), 2);
            assert!(obs.rms_px.unwrap() < 0.5);
            assert_eq!(
                obs.candidates
                    .iter()
                    .filter(|q| max_error(**q, obs.reported) <= 15.)
                    .count(),
                1
            );
        } else {
            assert!(obs.candidates.is_empty());
        }
        // Optional compact replay for the browser mock, with original sensor coordinates.
        if let Some(dir) = std::env::var_os("VISION_HOME_FIXTURES") {
            use base64::{engine::general_purpose::STANDARD, Engine as _};
            use deltax_vision::frame::Frame;
            let mut obs = obs;
            let jpeg = STANDARD.decode(&obs.jpeg).unwrap();
            obs.jpeg = STANDARD.encode(
                Frame::decode(&jpeg)
                    .unwrap()
                    .scaled_down(576)
                    .to_jpeg(75)
                    .unwrap(),
            );
            for xy in obs.boards.iter_mut().flatten() {
                *xy = xy.map(|v| (v * 10.).round() / 10.);
            }
            let path = std::path::PathBuf::from(dir).join(format!("{view:?}.json"));
            std::fs::write(path, serde_json::to_vec(&obs).unwrap()).unwrap();
        }
    }
    let after = engine.get_device(&id).unwrap().state.robot.unwrap();
    assert_eq!(
        (before.homed, before.joints, before.position),
        (after.homed, after.joints, after.position)
    );
    // Move only the in-memory simulator via the normal engine, then read it live.
    for line in ["G28", "G07 X4 Y-4 Z2 W35 U-30 R15"] {
        let reply = engine
            .send_command_wait(&id, line, Manual, None)
            .await
            .unwrap();
        assert_eq!(reply.state, deltax_core::CommandState::Done);
    }
    let live = engine.vision_home(&id, HomeView::Live).unwrap();
    assert_eq!(live.quality, HomeQuality::Measured);
    assert!(live.candidates.iter().any(|q| max_error(*q, EXAMPLE) < 0.5));
    engine.disconnect_device(&id, Manual).await.unwrap();
    assert!(engine.vision_home(&id, HomeView::Example).is_err());
}
