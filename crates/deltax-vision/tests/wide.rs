//! A table wider than one picture: a camera on the robot's arm gives every part where it
//! really is wherever the robot takes the picture from (at the height it was calibrated
//! at), and two cameras side by side list every part once. Practice cameras; no hardware.

use deltax_contract::{Error, ErrorCode, FoundPart, FrameOptions, VisionJob};
use deltax_vision::scene::SceneItem;
use deltax_vision::{
    VisionService, ARM_MOUNT, ARM_PRACTICE_JOB, PRACTICE_ARM_AT, SIM_ARM_CAMERA, SIM_LEFT_CAMERA,
    WIDE_PRACTICE_JOB,
};
use std::sync::{Arc, Mutex};

/// Every part found is a real item of its kind, at most `within` mm from it, and no item is
/// listed twice. Answers the items found.
fn matched<'a>(items: &'a [SceneItem], found: &[FoundPart], within: f64) -> Vec<&'a SceneItem> {
    let mut seen: Vec<&SceneItem> = Vec::new();
    for part in found {
        let (x, y) = (part.x.unwrap(), part.y.unwrap());
        let (item, off) = items
            .iter()
            .filter(|i| i.kind == part.name)
            .map(|i| (i, (i.x - x).hypot(i.y - y)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or_else(|| panic!("no {} on the table", part.name));
        assert!(off <= within, "{} found {off:.2} mm from it", part.name);
        assert!(
            !seen.iter().any(|s| std::ptr::eq(*s, item)),
            "{} at ({:.0}, {:.0}) is listed twice",
            item.kind,
            item.x,
            item.y
        );
        seen.push(item);
    }
    seen
}

#[test]
fn two_cameras_side_by_side_list_every_part_once() {
    let vision = VisionService::new();
    vision.practice_wide().unwrap();
    let job = vision.job(WIDE_PRACTICE_JOB).unwrap();
    assert_eq!(job.camera.as_deref(), Some(SIM_LEFT_CAMERA));
    assert_eq!(job.more_cameras.len(), 1);
    let items = &vision.wide_scene().items;
    let detection = vision.detect(WIDE_PRACTICE_JOB, None).unwrap();
    let found = matched(items, &detection.parts, 0.5);
    assert_eq!(found.len(), items.len(), "{:#?}", detection.parts);
    assert_eq!(detection.unclear, 0);
    // The panel shows each camera's own picture, placed with that camera's calibration.
    let picture = |camera: &str| {
        let options = FrameOptions {
            image: false,
            camera: Some(camera.to_string()),
            ..FrameOptions::default()
        };
        vision.frame(WIDE_PRACTICE_JOB, options, None)
    };
    let right = picture(&job.more_cameras[0]).unwrap();
    assert_eq!(right.camera, job.more_cameras[0]);
    assert!(right.calibrated);
    let clear: Vec<FoundPart> = right
        .found
        .into_iter()
        .filter(|f| f.unclear.is_none())
        .collect();
    let seen = matched(items, &clear, 0.5).len();
    assert!(
        seen >= 6 && seen < items.len(),
        "the right camera sees {seen}"
    );
    assert_eq!(picture(SIM_LEFT_CAMERA).unwrap().camera, SIM_LEFT_CAMERA);
    let other = picture(SIM_ARM_CAMERA).expect_err("not a camera of this job");
    assert!(other.message.contains("does not use"), "{other:?}");
    // Each camera alone sees only part of the table.
    let mut alone = job.clone();
    alone.id = String::new();
    alone.name = "Left only".into();
    alone.more_cameras.clear();
    vision.save_job(alone).unwrap();
    let left = vision.detect("Left only", None).unwrap();
    let left = matched(items, &left.parts, 0.5).len();
    assert!(
        left < items.len() && left >= 6,
        "the left camera sees {left}"
    );
}

#[test]
fn more_cameras_are_for_parts_that_stay_put() {
    let vision = VisionService::new();
    vision.practice(true).unwrap();
    let mut belt = vision.job("Belt practice").unwrap();
    belt.more_cameras = vec![SIM_LEFT_CAMERA.into()];
    let refused = vision
        .save_job(belt)
        .expect_err("a belt follows one camera");
    assert!(refused.message.contains("belt"), "{refused:?}");
    let job = VisionJob {
        name: "Same camera twice".into(),
        camera: Some(SIM_LEFT_CAMERA.into()),
        more_cameras: vec![SIM_LEFT_CAMERA.into(), " ".into()],
        ..VisionJob::default()
    };
    assert!(vision.save_job(job).unwrap().more_cameras.is_empty());
}

#[test]
fn a_camera_on_the_arm_gives_parts_where_they_are_wherever_the_robot_looks_from() {
    let vision = VisionService::new();
    vision.practice_wide().unwrap();
    let calibration = vision.calibration(SIM_ARM_CAMERA).unwrap();
    assert_eq!(calibration.on_arm, Some(PRACTICE_ARM_AT));
    let wide = vision.wide_scene();

    // No robot: the practice robot stands where it was calibrated.
    let at_home = vision.detect(ARM_PRACTICE_JOB, None).unwrap();
    assert!(matched(&wide.items, &at_home.parts, 0.5).len() >= 6);

    let robot: Arc<Mutex<Result<[f64; 3], Error>>> = Arc::new(Mutex::new(Ok(PRACTICE_ARM_AT)));
    let source = robot.clone();
    vision.use_robot_position(Arc::new(move |_| source.lock().unwrap().clone()));
    let z = PRACTICE_ARM_AT[2];
    let mut everything = Vec::new();
    for at in [[-100.0, 0.0], [0.0, 0.0], [100.0, -5.0], [60.0, 20.0]] {
        *robot.lock().unwrap() = Ok([at[0], at[1], z]);
        let detection = vision.detect(ARM_PRACTICE_JOB, None).unwrap();
        let found = matched(&wide.items, &detection.parts, 0.5);
        // Everything the camera sees whole from there, and only that.
        let view = wide.seen_from([at[0] + ARM_MOUNT[0], at[1] + ARM_MOUNT[1]], 0.0);
        let shown = wide.items.iter().filter(|i| view.shows(i, 2.0)).count();
        assert_eq!(found.len(), shown, "from {at:?}: {:#?}", detection.parts);
        for item in found {
            if !everything.iter().any(|s| std::ptr::eq(*s, item)) {
                everything.push(item);
            }
        }
    }
    assert_eq!(
        everything.len(),
        wide.items.len(),
        "every part, seen from somewhere"
    );

    // At another height the table looks bigger: no positions.
    *robot.lock().unwrap() = Ok([0.0, 0.0, z + 30.0]);
    let refused = vision.detect(ARM_PRACTICE_JOB, None).unwrap_err();
    assert!(refused.message.contains("Z"), "{refused:?}");
    // A robot that does not know where it is gives none either.
    *robot.lock().unwrap() = Err(Error::new(ErrorCode::NotHomed, "The robot is not homed."));
    let refused = vision.detect(ARM_PRACTICE_JOB, None).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotHomed);
    assert!(refused.message.contains("not homed"), "{refused:?}");
}
