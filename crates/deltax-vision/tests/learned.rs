//! Defects learned from good parts, measured: on the checking practice camera the good and
//! the bad plates are known, so a check learned from the good ones can be judged against
//! the truth, and against comparing with one good sample when the lamp changes.

use deltax_contract::*;
use deltax_vision::scene::Lamp;
use deltax_vision::{VisionService, CHECKS_PRACTICE_JOB};

const LEARNED: u32 = 5;

/// The checking practice with a check learned from good parts next to its Surface check.
fn practice() -> (VisionService, VisionJob) {
    let vision = VisionService::new();
    let mut job = vision.practice_checks().unwrap();
    job.parts[0].checks.push(PartCheck {
        id: LEARNED,
        name: "Defects".into(),
        kind: CheckKind::Learned {
            area: None,
            tolerance: 5.0,
            look: None,
        },
        min: None,
        max: Some(0.3),
        enabled: true,
    });
    let job = vision.save_job(job).unwrap();
    (vision, job)
}

/// Each plate of the picture: its kind, and the value and failure of `check`.
fn judged(
    vision: &VisionService,
    job: &VisionJob,
    check: &str,
) -> Vec<(&'static str, Option<f64>, Option<CheckFail>)> {
    let scene = vision.checks_scene();
    let frame = vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();
    scene
        .items
        .iter()
        .map(|item| {
            let [u, v] = scene.to_pixel(item.x, item.y);
            let found = frame
                .found
                .iter()
                .find(|p| {
                    let [x, y] = p.box_centre.unwrap_or([p.u, p.v]);
                    (x - u).hypot(y - v) < 10.0
                })
                .unwrap_or_else(|| panic!("{} not found", item.kind));
            let result = found.checks.iter().find(|c| c.name == check).unwrap();
            (item.kind, result.value, result.fail)
        })
        .collect()
}

/// Learn every good plate of the picture, one click each.
fn learn_good(vision: &VisionService, job: &VisionJob) -> VisionJob {
    let scene = vision.checks_scene();
    vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();
    let mut learned = job.clone();
    for item in scene.items.iter().filter(|i| i.kind == "Good") {
        let at = scene.to_pixel(item.x, item.y);
        learned = vision
            .learn_check(&job.id, job.parts[0].id, LEARNED, Some(at))
            .unwrap();
    }
    learned
}

fn parts_learned(job: &VisionJob) -> u32 {
    match &job.parts[0]
        .checks
        .iter()
        .find(|c| c.id == LEARNED)
        .unwrap()
        .kind
    {
        CheckKind::Learned { look, .. } => look.as_ref().map_or(0, |l| l.parts),
        _ => unreachable!(),
    }
}

/// Bad plates that pass and good plates that fail.
fn misjudged(results: &[(&str, Option<f64>, Option<CheckFail>)]) -> (Vec<String>, Vec<String>) {
    let mut missed = Vec::new();
    let mut false_alarms = Vec::new();
    for (kind, value, fail) in results {
        match (*kind == "Good", fail.is_some()) {
            (true, true) => false_alarms.push(format!("{kind} {value:?}")),
            (false, false) => missed.push(format!("{kind} {value:?}")),
            _ => {}
        }
    }
    (missed, false_alarms)
}

#[test]
fn learned_from_good_plates_every_bad_plate_fails_under_a_changed_lamp_and_no_good_one() {
    let (vision, job) = practice();
    assert_eq!(job.name, CHECKS_PRACTICE_JOB);
    // Nothing learned yet: the check says so.
    for (_, _, fail) in judged(&vision, &job, "Defects") {
        assert_eq!(fail, Some(CheckFail::NotLearned));
    }
    // A click beside every part is refused.
    let err = vision
        .learn_check(&job.id, job.parts[0].id, LEARNED, Some([5.0, 5.0]))
        .unwrap_err();
    assert!(err.message.contains("click the middle"), "{}", err.message);

    // The good plates learned under the lamp of the practice and two others.
    let mut learned = learn_good(&vision, &job);
    assert_eq!(parts_learned(&learned), 4);
    for lamp in [
        Lamp {
            gain: 1.12,
            slope: [-0.12, 0.06],
        },
        Lamp {
            gain: 0.86,
            slope: [0.1, -0.08],
        },
    ] {
        vision.set_checks_lamp(lamp);
        learned = learn_good(&vision, &learned);
    }
    assert_eq!(parts_learned(&learned), 12);
    // Comparing with one good sample as finely as the learned check looks at a plain part
    // (five times the sensor's noise of 3 grey levels).
    if let CheckKind::Compare { threshold, .. } = &mut learned.parts[0].checks[3].kind {
        *threshold = 15.0;
    }
    let learned = vision.save_job(learned).unwrap();

    // Under the lamp it was set up with, and under one never seen.
    for (name, lamp) in [
        ("same lamp", Lamp::SAME),
        (
            "another lamp",
            Lamp {
                gain: 0.8,
                slope: [0.22, 0.15],
            },
        ),
        (
            "a dim lamp low on one side",
            Lamp {
                gain: 0.7,
                slope: [0.35, 0.25],
            },
        ),
        (
            "a bright lamp low on the other side",
            Lamp {
                gain: 1.2,
                slope: [-0.3, 0.2],
            },
        ),
    ] {
        vision.set_checks_lamp(lamp);
        let defects = judged(&vision, &learned, "Defects");
        let surface = judged(&vision, &learned, "Surface");
        let (missed, false_alarms) = misjudged(&defects);
        let (_, compare_alarms) = misjudged(&surface);
        let largest_good = defects
            .iter()
            .filter(|r| r.0 == "Good")
            .fold(0.0f64, |m, r| m.max(r.1.unwrap()));
        let smallest_bad = defects
            .iter()
            .filter(|r| r.0 != "Good")
            .fold(f64::MAX, |m, r| m.min(r.1.unwrap()));
        println!(
            "{name}: learned: largest spot on a good plate {largest_good:.3} mm², smallest on a bad one {smallest_bad:.3} mm²; one good sample: false alarms {compare_alarms:?}\n  {defects:?}\n  {surface:?}"
        );
        assert!(missed.is_empty(), "{name}: bad plates passed: {missed:?}");
        assert!(
            false_alarms.is_empty(),
            "{name}: good plates failed: {false_alarms:?}"
        );
        if lamp != Lamp::SAME {
            assert!(
                !compare_alarms.is_empty(),
                "{name}: one good sample gave no false alarm: the lamp is not a test"
            );
        }
    }
}

#[test]
fn what_was_learned_is_kept_with_the_job_and_forgotten_by_clearing_it() {
    let (vision, job) = practice();
    let learned = learn_good(&vision, &job);
    let again = vision.job(&job.id).unwrap();
    assert_eq!(again, learned);
    // Every part of the picture at once (bad plates too) is refused nothing, and counts.
    let all = vision
        .learn_check(&job.id, job.parts[0].id, LEARNED, None)
        .unwrap();
    assert_eq!(parts_learned(&all), 4 + 9);
    // A tolerance out of range is refused on save.
    let mut wrong = all.clone();
    if let CheckKind::Learned { tolerance, .. } = &mut wrong.parts[0].checks[4].kind {
        *tolerance = 0.5;
    }
    assert!(vision.save_job(wrong).is_err());
    // Forgotten: the check is not learned any more.
    let mut forgot = all;
    if let CheckKind::Learned { look, .. } = &mut forgot.parts[0].checks[4].kind {
        *look = None;
    }
    let forgot = vision.save_job(forgot).unwrap();
    assert_eq!(parts_learned(&forgot), 0);
}
