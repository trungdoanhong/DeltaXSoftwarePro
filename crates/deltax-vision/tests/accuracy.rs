//! Vision, measured: on the practice scene every part has a known robot position, so the
//! whole chain — teach from a sample, calibrate by clicking, find, convert to millimetres —
//! can be compared with the truth.

use deltax_contract::*;
use deltax_vision::scene::Shape;
use deltax_vision::{VisionService, SIM_CAMERA};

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
        let half = match item.shape {
            Shape::Disc(d) => d / 2.0,
            Shape::Bar(l, w) => (l / 2.0).hypot(w / 2.0),
        } / scene.mm_per_px
            + 8.0;
        let sample = TeachBox {
            x: (u - half).round(),
            y: (v - half).round(),
            width: (2.0 * half).round(),
            height: (2.0 * half).round(),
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
            Shape::Disc(d) => (d, d),
            Shape::Bar(l, w) => (l, w),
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
