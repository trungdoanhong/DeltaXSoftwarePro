//! Vision Home Recovery experiment. All movement is confined to an in-memory Elbot.
//! Run with cargo test --offline -p deltax-core --test vision_home_recovery -- --nocapture
//! Optionally save the simulated recovery image with VISION_HOME_FRAME=/path/to/frame.jpg.
use deltax_core::vision_home::{
    fit,
    simulation::{calibration_pose, rig, Scene, EXAMPLE, RESET_BIAS, TRAIN_BIAS},
    Joints,
};

use deltax_contract::{LinkEvent, OpenLink};
use deltax_protocol::arm;
use deltax_sim::{SimOptions, Simulator};
use deltax_vision::pose::Pose;
use fit::{corrected, Calibration, Reject, Sample};
use std::time::Duration;

mod independent;
mod prints;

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
        let frame = scene.capture(flange);
        samples.push(Sample {
            reported: difference(actual, bias),
            image: scene.detect(&frame).unwrap(),
        });
    }
    let (training, held_out) = samples.split_at(32);
    let unseen = &truth[training.len()..];
    let model = Calibration::fit(&arm, rig(), training).unwrap();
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
        Calibration::fit(&arm, rig(), &vec![samples[0].clone(); 32]),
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
    let straight_frame = scene.capture(straight);
    let view = scene.detect(&straight_frame).unwrap();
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
    let image = scene.detect(&frame).unwrap();
    let mut obscured = frame;
    scene.obscure_wrist(&mut obscured);
    assert!(scene.detect(&obscured).is_err());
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
    for (prefix, squares) in [
        ("", deltax_core::HomeSquares::default()),
        (
            "A4",
            deltax_core::HomeSquares {
                base: 23,
                wrist: 23,
            },
        ),
    ] {
        for (view, quality) in [
            (HomeView::Example, HomeQuality::Measured),
            (HomeView::Straight, HomeQuality::Singular),
            (HomeView::Obscured, HomeQuality::PoorView),
            (HomeView::Live, HomeQuality::Singular),
        ] {
            let obs = engine.vision_home(&id, view, squares).unwrap();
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
            // The browser mock replays these; Live is the straight pose there.
            if view != HomeView::Live {
                check_replay(&format!("{prefix}{view:?}"), obs);
            }
        }
    }
    for (base, wrist) in [(34, 31), (50, 31), (20, 20), (60, 20), (20, 31)] {
        let sizes = deltax_core::HomeSquares { base, wrist };
        let obs = engine.vision_home(&id, HomeView::Example, sizes).unwrap();
        assert_eq!(obs.quality, HomeQuality::Measured, "{sizes:?}");
        assert!(obs.candidates.iter().any(|q| max_error(*q, EXAMPLE) < 0.5));
        assert_eq!(
            obs.boards.iter().map(Vec::len).collect::<Vec<_>>(),
            [49, 49]
        );
    }
    assert!(engine
        .vision_home(
            &id,
            HomeView::Example,
            deltax_core::HomeSquares { base: 0, wrist: 31 }
        )
        .is_err());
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
    let live = engine
        .vision_home(&id, HomeView::Live, Default::default())
        .unwrap();
    assert_eq!(live.quality, HomeQuality::Measured);
    assert!(live.candidates.iter().any(|q| max_error(*q, EXAMPLE) < 0.5));
    engine.disconnect_device(&id, Manual).await.unwrap();
    assert!(engine
        .vision_home(&id, HomeView::Example, Default::default())
        .is_err());
}

#[tokio::test]
async fn true_size_prints_for_each_simulated_mount() {
    use deltax_core::{
        CommandOrigin::Manual, Engine, HomeBoard::*, HomeFormat::*, HomePaper::*, HomePrint,
        HomeSquares,
    };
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
    let small = HomeSquares {
        base: 23,
        wrist: 23,
    };
    let mut request = HomePrint {
        board: Base,
        paper: A1,
        squares: HomeSquares::default(),
        format: Pdf,
    };
    let dest = dir.path().join("sheet.pdf");
    for (board, paper, squares, width, height, parity) in [
        (Base, A1, HomeSquares::default(), 594, 841, 1),
        (Wrist, A3, HomeSquares::default(), 297, 420, 0),
        (
            Base,
            A2,
            HomeSquares {
                base: 50,
                wrist: 31,
            },
            420,
            594,
            1,
        ),
        (Base, A4, small, 210, 297, 1),
        (Wrist, A4, small, 210, 297, 0),
    ] {
        let square = if board == Base {
            squares.base
        } else {
            squares.wrist
        };
        for (format, ext) in [(Pdf, "pdf"), (Svg, "svg")] {
            request = HomePrint {
                board,
                paper,
                squares,
                format,
            };
            let path = dest.with_extension(ext);
            engine
                .export_home_board(&id, request, path.to_str().unwrap(), Manual)
                .unwrap();
            let page = std::fs::read_to_string(path).unwrap();
            prints::check_grid(&page, width, height, square, parity);
            assert!(page.contains(&format!("{square} mm")));
            assert!(page.contains("100 mm"));
            match format {
                Pdf => {
                    assert!(page.contains(&format!(
                        "/MediaBox [0 0 {:.6} {:.6}]",
                        f64::from(width) * 72. / 25.4,
                        f64::from(height) * 72. / 25.4
                    )));
                    let offset: usize = page.lines().rev().nth(1).unwrap().parse().unwrap();
                    assert!(page[offset..].starts_with("xref\n"));
                }
                Svg => assert!(page.contains(&format!(r#"width="{width}mm" height="{height}mm""#))),
            }
            // Optional round trip through independent PDF and SVG rasterizers.
            let name = format!("Elbot-{board:?}-{paper:?}-{square}mm.{ext}");
            if let Some(folder) = std::env::var_os("VISION_HOME_PRINTS") {
                std::fs::write(std::path::Path::new(&folder).join(&name), page).unwrap();
            }
            if let Some(folder) = std::env::var_os("VISION_HOME_RASTERS") {
                use deltax_vision::{charuco, frame::Frame};
                let bytes =
                    std::fs::read(std::path::Path::new(&folder).join(format!("{name}.png")))
                        .unwrap();
                let frame = Frame::decode(&bytes).unwrap();
                let found =
                    charuco::find_on_sheet(&frame).unwrap_or_else(|e| panic!("{name}: {e}"));
                assert_eq!(
                    (found.parity, found.markers, found.corners.len()),
                    (parity, 32, 49),
                    "{name}"
                );
                let mm_per_px = f64::from(height) / f64::from(frame.height);
                for ([col, row], [x, y]) in found.corners {
                    let expected = |index: u32, extent: i32| {
                        f64::from(extent) / 2. + (f64::from(index) - 4.) * f64::from(square)
                    };
                    assert!(
                        (x * mm_per_px - expected(col, width)).abs() < 1.5 * mm_per_px,
                        "{name}"
                    );
                    assert!(
                        (y * mm_per_px - expected(row, height)).abs() < 1.5 * mm_per_px,
                        "{name}"
                    );
                }
            }
        }
    }
    let out = dest.to_str().unwrap();
    std::fs::write(out, "keep").unwrap();
    assert!(engine.export_home_board(&id, request, out, Manual).is_err()); // SVG with a PDF suffix
    request.format = Pdf;
    request.squares = HomeSquares::default();
    assert!(engine.export_home_board(&id, request, out, Manual).is_err()); // too large for A4
    engine.disconnect_device(&id, Manual).await.unwrap();
    request.paper = A3;
    assert!(engine.export_home_board(&id, request, out, Manual).is_err());
    assert_eq!(std::fs::read_to_string(out).unwrap(), "keep");
}

/// The browser mock's replays are recordings of the simulator: they must still say what it does.
/// `UPDATE_FIXTURES=1` records them again, compact and with the original sensor coordinates.
fn check_replay(name: &str, mut obs: deltax_core::HomeObservation) {
    let file = format!(
        "{}/../../src/api/mock/vision/home/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let jpeg = STANDARD.decode(&obs.jpeg).unwrap();
        obs.jpeg = STANDARD.encode(
            deltax_vision::frame::Frame::decode(&jpeg)
                .unwrap()
                .scaled_down(576)
                .to_jpeg(75)
                .unwrap(),
        );
        for xy in obs.boards.iter_mut().flatten() {
            *xy = xy.map(|v| (v * 10.).round() / 10.);
        }
        std::fs::write(&file, serde_json::to_vec(&obs).unwrap()).unwrap();
        return;
    }
    let kept: deltax_core::HomeObservation =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    // The picture itself is not compared: its encoding differs between computers.
    let same = kept.quality == obs.quality
        && kept.boards.len() == obs.boards.len()
        && kept.boards.iter().zip(&obs.boards).all(|(a, b)| {
            a.len() == b.len()
                && a.iter()
                    .flatten()
                    .zip(b.iter().flatten())
                    .all(|(p, q)| (p - q).abs() <= 0.5)
        })
        && kept.candidates.len() == obs.candidates.len()
        && kept
            .candidates
            .iter()
            .all(|q| obs.candidates.iter().any(|p| max_error(*p, *q) <= 0.5));
    assert!(
        same,
        "{name}.json is out of date: run UPDATE_FIXTURES=1 cargo test -p deltax-core \
         --test vision_home_recovery"
    );
}
