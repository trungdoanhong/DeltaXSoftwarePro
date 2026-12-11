//! Vision, measured: on the practice scene every part has a known robot position, so the
//! whole chain — teach from a sample, calibrate by clicking, find, convert to millimetres —
//! can be compared with the truth.

use deltax_contract::*;
use deltax_vision::scene::Shape;
use deltax_vision::{VisionService, SIM_CAMERA, SIM_SHAPES_CAMERA};

/// Largest distance between a found part and where it really is, mm (a pixel is 0.25 mm).
const TOLERANCE_MM: f64 = 0.3;
/// Largest error of the direction of a bar, degrees.
const TOLERANCE_DEG: f64 = 2.0;

fn fold(degrees: f64) -> f64 {
    let a = degrees.rem_euclid(180.0);
    if a > 90.0 {
        a - 180.0
    } else {
        a
    }
}

#[test]
fn parts_are_found_where_they_are() {
    let vision = VisionService::new();
    let scene = vision.scene();
    let job = vision
        .save_job(VisionJob {
            name: "Accuracy".into(),
            camera: Some(SIM_CAMERA.into()),
            ..VisionJob::default()
        })
        .unwrap();
    vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();

    // Teach: one box around the first part of every kind, the way a user draws it.
    let mut kinds: Vec<&str> = Vec::new();
    for item in scene.items.iter().filter(|i| !i.touching) {
        if kinds.contains(&item.kind) {
            continue;
        }
        kinds.push(item.kind);
        let [u, v] = scene.to_pixel(item.x, item.y);
        let half = item.shape.reach() / scene.mm_per_px + 8.0;
        let sample = TeachBox {
            x: (u - half).round(),
            y: (v - half).round(),
            width: (2.0 * half).round(),
            height: (2.0 * half).round(),
            ..Default::default()
        };
        let proposal = vision.teach(&job.id, sample, None).unwrap();
        assert_ne!(
            proposal.quality,
            TeachQuality::Poor,
            "{}: {proposal:?}",
            item.kind
        );
        let mut edited = vision.job(&job.id).unwrap();
        edited.parts.push(VisionPart {
            name: item.kind.to_string(),
            ..proposal.part
        });
        vision.save_job(edited).unwrap();
    }
    assert_eq!(kinds.len(), 4);

    // Calibrate: the robot touches five places; the user clicks its tool on the picture,
    // never better than to the nearest pixel. A sixth place only checks.
    let touched = [
        ([-70.0, -45.0], false),
        ([70.0, -45.0], false),
        ([70.0, 50.0], false),
        ([-70.0, 50.0], false),
        ([0.0, 0.0], false),
        ([35.0, -20.0], true),
    ];
    let points = touched
        .iter()
        .map(|&(robot, check)| {
            let [u, v] = scene.to_pixel(robot[0], robot[1]);
            CalibrationPoint {
                image: [u.round(), v.round()],
                robot,
                check,
                ..Default::default()
            }
        })
        .collect();
    let calibration = vision
        .set_calibration(
            SIM_CAMERA,
            Calibration {
                points,
                ..Calibration::default()
            },
        )
        .unwrap();
    let fit = calibration.fit.expect("a fit");
    assert_eq!(fit.kind, FitKind::Homography);
    assert_eq!(calibration.image_size, Some([800, 600]));
    assert!(fit.max_mm < 0.2, "fit error {:.3} mm", fit.max_mm);
    assert!(
        fit.check_max_mm.unwrap() < 0.2,
        "check {:?}",
        fit.check_max_mm
    );

    let detection = vision.detect("Accuracy", None).unwrap();
    let clear: Vec<_> = scene.items.iter().filter(|i| !i.touching).collect();
    assert_eq!(detection.parts.len(), clear.len(), "{:?}", detection.parts);
    assert_eq!(
        detection.unclear, 1,
        "the two discs that touch are one unclear blob"
    );

    let (mut worst, mut worst_angle, mut worst_size) = (0.0f64, 0.0f64, 0.0f64);
    for item in clear {
        let found = detection
            .parts
            .iter()
            .min_by(|a, b| {
                let d = |p: &&FoundPart| (p.x.unwrap() - item.x).hypot(p.y.unwrap() - item.y);
                d(a).total_cmp(&d(b))
            })
            .unwrap();
        let off = (found.x.unwrap() - item.x).hypot(found.y.unwrap() - item.y);
        assert!(off < TOLERANCE_MM, "{}: {off:.3} mm off", item.kind);
        assert_eq!(found.name, item.kind);
        worst = worst.max(off);
        let (length, width) = match item.shape {
            Shape::Disc(d) | Shape::Clear(d) => (d, d),
            Shape::Look(_) => (
                deltax_vision::scene::LOOK_DISC,
                deltax_vision::scene::LOOK_DISC,
            ),
            Shape::Bar(l, w) => (l, w),
            Shape::Bracket(l, w, _) | Shape::Tab(l, w, _) => (l, w),
            Shape::Plate(p) => (p.length, p.width),
            Shape::Label(n) => deltax_vision::scene::printed_codes()[n as usize].label(),
            Shape::Printed(n) => deltax_vision::scene::printed_texts()[n as usize].label(),
            Shape::Model(n) => {
                let m = deltax_vision::model::get(n).unwrap();
                (m.size[0], m.size[1])
            }
        };
        let size_off = (found.length_mm.unwrap() - length)
            .abs()
            .max((found.width_mm.unwrap() - width).abs());
        assert!(size_off < 1.0, "{}: size {size_off:.2} mm off", item.kind);
        worst_size = worst_size.max(size_off);
        if matches!(item.shape, Shape::Bar(l, w) if l > w * 1.2) {
            let angle = found.angle_robot.expect("a bar has a direction");
            let off = fold(angle - item.angle).abs();
            assert!(off < TOLERANCE_DEG, "{}: {off:.2}° off", item.kind);
            worst_angle = worst_angle.max(off);
        } else if matches!(item.shape, Shape::Bar(..)) {
            // A square: the direction of one of its sides, so right to a quarter turn.
            let angle = found.angle_robot.expect("a square has sides");
            let off = (angle - item.angle).rem_euclid(90.0);
            let off = off.min(90.0 - off);
            assert!(off < TOLERANCE_DEG, "{}: {off:.2}° off", item.kind);
        } else {
            assert!(found.angle_robot.is_none(), "{}: {found:?}", item.kind);
        }
    }
    println!(
        "vision accuracy: position {worst:.3} mm, direction {worst_angle:.2}°, size {worst_size:.2} mm over {} parts",
        detection.parts.len()
    );
}

#[test]
fn a_smaller_picture_of_the_same_camera_keeps_the_calibration() {
    // Calibrated and taught on the full picture, then the same view arrives at half size
    // (another resolution): positions stay right, only a little coarser.
    let dir = tempfile::tempdir().unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    let practice = vision.practice(false).unwrap();
    let small = vision.scene().render(None).scaled_down(400);
    let path = dir.path().join("small.png");
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        &small.rgb,
        small.width,
        small.height,
        image::ExtendedColorType::Rgb8,
    )
    .unwrap();
    std::fs::write(&path, png).unwrap();
    let camera = format!("file:{}", path.display());
    let mut sim = vision
        .state()
        .setups
        .into_iter()
        .find(|s| s.camera == SIM_CAMERA)
        .unwrap()
        .calibration;
    sim.updated_ms = None;
    vision.set_calibration(&camera, sim).unwrap();
    let mut job = practice.clone();
    job.id = String::new();
    job.name = "Small".into();
    job.camera = Some(camera);
    vision.save_job(job).unwrap();

    let detection = vision.detect("Small", None).unwrap();
    let scene = vision.scene();
    let clear: Vec<_> = scene.items.iter().filter(|i| !i.touching).collect();
    assert_eq!(detection.parts.len(), clear.len(), "{:?}", detection.parts);
    for item in clear {
        let off = detection
            .parts
            .iter()
            .map(|p| (p.x.unwrap() - item.x).hypot(p.y.unwrap() - item.y))
            .fold(f64::INFINITY, f64::min);
        assert!(off < 0.6, "{}: {off:.3} mm off at half size", item.kind);
    }
}

/// Largest error of the way a part found by its shape faces, degrees.
const TOLERANCE_TURN_DEG: f64 = 0.5;

fn fold_turn(degrees: f64) -> f64 {
    let a = degrees.rem_euclid(360.0);
    if a > 180.0 {
        a - 360.0
    } else {
        a
    }
}

#[test]
fn parts_the_colour_of_the_table_are_found_by_their_outline_facing_their_way() {
    let vision = VisionService::new();
    let scene = vision.shapes_scene();
    let job = vision
        .save_job(VisionJob {
            name: "Shapes".into(),
            camera: Some(SIM_SHAPES_CAMERA.into()),
            ..VisionJob::default()
        })
        .unwrap();
    // Calibrated by clicking the tool to the nearest pixel, as in the test above.
    let points = [
        [-70.0, -45.0],
        [70.0, -45.0],
        [70.0, 50.0],
        [-70.0, 50.0],
        [0.0, 0.0],
    ]
    .iter()
    .map(|&robot| {
        let [u, v] = scene.to_pixel(robot[0], robot[1]);
        CalibrationPoint {
            image: [u.round(), v.round()],
            robot,
            ..Default::default()
        }
    })
    .collect();
    vision
        .set_calibration(
            SIM_SHAPES_CAMERA,
            Calibration {
                points,
                ..Calibration::default()
            },
        )
        .unwrap();
    vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();

    // By colour or brightness the parts cannot be told from the table…
    let first = |kind: &str| *scene.items.iter().find(|i| i.kind == kind).unwrap();
    let box_around = |item: &deltax_vision::scene::SceneItem, by: Option<TeachBy>| {
        let [u, v] = scene.to_pixel(item.x, item.y);
        let half = item.shape.reach() / scene.mm_per_px + 8.0;
        TeachBox {
            x: (u - half).round(),
            y: (v - half).round(),
            width: (2.0 * half).round(),
            height: (2.0 * half).round(),
            by,
            ..Default::default()
        }
    };
    let look = vision
        .teach(
            &job.id,
            box_around(&first("Bracket"), Some(TeachBy::Look)),
            None,
        )
        .unwrap();
    assert_eq!(look.quality, TeachQuality::Poor, "{look:?}");

    // …so a box drawn around one teaches it by its outline.
    for kind in ["Bracket", "Tab"] {
        let item = first(kind);
        let proposal = vision
            .teach(&job.id, box_around(&item, None), None)
            .unwrap();
        assert!(
            matches!(proposal.part.finder, Finder::Shape { .. }),
            "{kind}: {:?}",
            proposal.part.finder
        );
        let model = proposal.part.model.as_ref().unwrap();
        assert_eq!(model.turns, 1, "{kind}: front and back differ");
        assert_eq!(proposal.quality, TeachQuality::Good, "{kind}");
        let all = scene.items.iter().filter(|i| i.kind == kind).count() as u32;
        assert_eq!(proposal.found, all, "{kind}");
        assert!(!proposal.edges.is_empty());
        let mut edited = vision.job(&job.id).unwrap();
        edited.parts.push(VisionPart {
            name: kind.to_string(),
            ..proposal.part
        });
        vision.save_job(edited).unwrap();
    }

    let frame = vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();
    let detection = vision.detect("Shapes", None).unwrap();
    assert_eq!(
        detection.parts.len(),
        scene.items.len(),
        "{:?}",
        detection.parts
    );
    assert_eq!(detection.unclear, 0);

    let (mut worst, mut worst_turn) = (0.0f64, 0.0f64);
    // The angle of the part each kind was taught on: every other one faces its own way
    // from there, as far as it is turned from that one.
    let taught = |kind: &str| {
        let item = first(kind);
        let found = detection
            .parts
            .iter()
            .find(|p| (p.x.unwrap() - item.x).hypot(p.y.unwrap() - item.y) < 2.0)
            .unwrap();
        (found.angle_robot.unwrap(), item.angle)
    };
    for item in &scene.items {
        let found = detection
            .parts
            .iter()
            .min_by(|a, b| {
                let d = |p: &&FoundPart| (p.x.unwrap() - item.x).hypot(p.y.unwrap() - item.y);
                d(a).total_cmp(&d(b))
            })
            .unwrap();
        assert_eq!(found.name, item.kind);
        let off = (found.x.unwrap() - item.x).hypot(found.y.unwrap() - item.y);
        assert!(
            off < TOLERANCE_MM,
            "{} at {},{}: {off:.3} mm off",
            item.kind,
            item.x,
            item.y
        );
        worst = worst.max(off);
        assert_eq!(found.angle_period, Some(360.0));
        let (sample_found, sample_true) = taught(item.kind);
        let turn =
            fold_turn((found.angle_robot.unwrap() - sample_found) - (item.angle - sample_true))
                .abs();
        assert!(
            turn < TOLERANCE_TURN_DEG,
            "{} at {},{}: {turn:.2}° off",
            item.kind,
            item.x,
            item.y
        );
        worst_turn = worst_turn.max(turn);
        let (length, width) = match item.shape {
            Shape::Bracket(l, w, _) | Shape::Tab(l, w, _) => (l, w),
            _ => unreachable!(),
        };
        assert!((found.length_mm.unwrap() - length).abs() < 1.0, "{found:?}");
        assert!((found.width_mm.unwrap() - width).abs() < 1.0, "{found:?}");
    }
    eprintln!(
        "shapes: {} parts, worst {worst:.3} mm, {worst_turn:.3}°, {:.0} ms for the picture",
        detection.parts.len(),
        frame.took_ms
    );
}
