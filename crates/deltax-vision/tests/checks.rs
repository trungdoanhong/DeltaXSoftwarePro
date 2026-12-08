//! Checking parts, measured: on the checking practice camera every plate is known, good or
//! with one thing wrong, so the checks taught on a good one can be judged against the truth.

use deltax_contract::*;
use deltax_vision::scene::{Plate, SceneItem};
use deltax_vision::{VisionService, SIM_CHECKS_CAMERA};

/// Pixels of a sample are pixels of the frame here (the plates are small enough to be kept
/// whole): a frame pixel minus the corner of the crop the sample was cut from.
struct Sample {
    crop: [f64; 2],
}

/// The robot point at `along`, `across` mm from an item's centre, along its direction.
fn on_item(item: &SceneItem, along: f64, across: f64) -> [f64; 2] {
    let (s, c) = item.angle.to_radians().sin_cos();
    [
        item.x + along * c - across * s,
        item.y + along * s + across * c,
    ]
}

fn check(id: u32, name: &str, kind: CheckKind, min: Option<f64>, max: Option<f64>) -> PartCheck {
    PartCheck {
        id,
        name: name.into(),
        kind,
        min,
        max,
        enabled: true,
    }
}

fn spread(values: &[f64]) -> (f64, f64) {
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let worst = values
        .iter()
        .map(|v| (v - mean).abs())
        .fold(0.0f64, f64::max);
    (mean, worst)
}

#[test]
fn every_bad_plate_fails_for_its_fault_and_no_good_one_fails() {
    let vision = VisionService::new();
    let scene = vision.checks_scene();
    let job = vision
        .save_job(VisionJob {
            name: "Checks".into(),
            camera: Some(SIM_CHECKS_CAMERA.into()),
            ..VisionJob::default()
        })
        .unwrap();
    // Calibrated by clicking the tool to the nearest pixel.
    let points = [
        [-80.0, -60.0],
        [80.0, -60.0],
        [80.0, 60.0],
        [-80.0, 60.0],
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
            SIM_CHECKS_CAMERA,
            Calibration {
                points,
                ..Calibration::default()
            },
        )
        .unwrap();
    vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();

    // Teach a good plate by its outline.
    let good = *scene.items.iter().find(|i| i.kind == "Good").unwrap();
    let [u, v] = scene.to_pixel(good.x, good.y);
    let half = good.shape.reach() / scene.mm_per_px + 8.0;
    let sample_box = TeachBox {
        x: (u - half).round(),
        y: (v - half).round(),
        width: (2.0 * half).round(),
        height: (2.0 * half).round(),
        by: Some(TeachBy::Shape),
        ..Default::default()
    };
    let proposal = vision.teach(&job.id, sample_box.clone(), None).unwrap();
    let model = proposal.part.model.clone().expect("taught by its outline");
    assert_eq!(model.pixel, 1.0, "the sample is kept whole");
    assert_eq!(model.turns, 1, "the hole and the mark tell front from back");
    let sample = Sample {
        crop: [sample_box.x - model.area.x, sample_box.y - model.area.y],
    };
    let at = |along: f64, across: f64| {
        let [x, y] = on_item(&good, along, across);
        let [u, v] = scene.to_pixel(x, y);
        [u - sample.crop[0], v - sample.crop[1]]
    };
    let square = |along: f64, side_mm: f64| {
        let [cx, cy] = at(along, 0.0);
        let half = side_mm / 2.0 / scene.mm_per_px;
        VisionRegion {
            x: cx - half,
            y: cy - half,
            width: 2.0 * half,
            height: 2.0 * half,
        }
    };
    let hole_at = Plate::HOLE_AT;
    let checks = vec![
        check(
            1,
            "Length",
            CheckKind::Distance {
                from: at(-24.0, -7.0),
                to: at(24.0, -7.0),
            },
            Some(39.5),
            Some(40.5),
        ),
        check(
            2,
            "Hole",
            CheckKind::Circle {
                area: square(hole_at, 13.0),
                max_offset: Some(0.5),
            },
            Some(7.6),
            Some(8.4),
        ),
        check(
            3,
            "Mark",
            CheckKind::Present {
                area: square(-hole_at, 9.0),
            },
            Some(70.0),
            None,
        ),
        check(
            4,
            "Surface",
            CheckKind::Compare {
                area: None,
                threshold: 40.0,
            },
            None,
            Some(0.3),
        ),
    ];
    let mut edited = vision.job(&job.id).unwrap();
    // A bad part looks less like the good one: found with a lower score, to be checked.
    edited.parts.push(VisionPart {
        name: "Plate".into(),
        finder: Finder::Shape { min_score: 0.6 },
        checks,
        ..proposal.part
    });
    vision.save_job(edited).unwrap();

    let frame = vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();
    assert_eq!(frame.found.len(), scene.items.len(), "{:#?}", frame.found);

    let fault = |kind: &str| match kind {
        "No hole" | "Small hole" => "Hole",
        "Short" => "Length",
        "Scratched" => "Surface",
        "No mark" => "Mark",
        _ => "",
    };
    let (mut lengths, mut holes, mut marks, mut spots) = (vec![], vec![], vec![], vec![]);
    for item in &scene.items {
        let [u, v] = scene.to_pixel(item.x, item.y);
        let found = frame
            .found
            .iter()
            .min_by(|a, b| {
                let d = |p: &FoundPart| {
                    let [x, y] = p.box_centre.unwrap_or([p.u, p.v]);
                    (x - u).hypot(y - v)
                };
                d(a).total_cmp(&d(b))
            })
            .unwrap();
        let turn = found.angle.unwrap() - scene.angle_on_screen(item.angle);
        assert!(
            (turn - 360.0 * (turn / 360.0).round()).abs() < 0.5,
            "{} found facing {:?}",
            item.kind,
            found.angle
        );
        let value = |name: &str| {
            found
                .checks
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("{}: no {name} in {found:#?}", item.kind))
        };
        let failed: Vec<&str> = found
            .checks
            .iter()
            .filter(|c| c.fail.is_some())
            .map(|c| c.name.as_str())
            .collect();
        if item.kind == "Good" {
            assert_eq!(found.pass, Some(true), "a good plate failed: {found:#?}");
            lengths.push(value("Length").value.unwrap());
            holes.push(value("Hole").value.unwrap());
            marks.push(value("Mark").value.unwrap());
            spots.push(value("Surface").value.unwrap());
        } else {
            assert_eq!(found.pass, Some(false), "{} passed: {found:#?}", item.kind);
            assert!(
                failed.contains(&fault(item.kind)),
                "{} should fail {}: failed {failed:?} in {found:#?}",
                item.kind,
                fault(item.kind)
            );
            println!("{:<11} fails {failed:?}", item.kind);
        }
    }
    let (length, length_off) = spread(&lengths);
    let (hole, hole_off) = spread(&holes);
    let (mark, _) = spread(&marks);
    let largest = spots.iter().fold(0.0f64, |m, s| m.max(*s));
    println!(
        "good plates: length {length:.3} ± {length_off:.3} mm (true 40), hole {hole:.3} ± {hole_off:.3} mm (true 8), mark {mark:.1} % alike, largest spot {largest:.3} mm²; {:.0} ms for the picture",
        frame.took_ms
    );
    assert!(mark > 95.0, "mark {mark:.1} %");
    assert_eq!(largest, 0.0, "a spot on a good plate");
    assert!((length - 40.0).abs() < 0.15, "length {length:.3}");
    assert!(length_off < 0.1, "length spread {length_off:.3}");
    assert!((hole - 8.0).abs() < 0.15, "hole {hole:.3}");
    assert!(hole_off < 0.1, "hole spread {hole_off:.3}");
}
