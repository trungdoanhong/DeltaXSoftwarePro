use super::detectors::{file_stem, out_of_reach};
use super::jobs::check_pictures;
use super::*;

#[test]
fn a_plugins_finder_loses_the_parts_no_robot_reaches() {
    let job = VisionJob {
        parts: vec![VisionPart {
            id: 1,
            name: "Disc".into(),
            finder: Finder::External { class: 3 },
            ..VisionPart::default()
        }],
        ..VisionJob::default()
    };
    let part = |x: f64, y: f64| FoundPart {
        part: 1,
        name: "Disc".into(),
        x: Some(x),
        y: Some(y),
        ..FoundPart::default()
    };
    let mut found = vec![part(100.0, 50.0), part(300.0, 300.0), part(0.0, -199.0)];
    let mut ignored = Vec::new();
    out_of_reach(&job, &mut found, &mut ignored, 200.0);
    assert_eq!(found.len(), 2);
    assert_eq!(ignored.len(), 1);
    assert_eq!(ignored[0].why, IgnoredWhy::OutOfReach);
    assert_eq!(ignored[0].class, 3);
    // Not in robot mm (no calibration): kept, nothing to compare.
    let mut found = vec![FoundPart::default()];
    out_of_reach(&job, &mut found, &mut ignored, 200.0);
    assert_eq!(found.len(), 1);
}

#[test]
fn a_trigger_needs_a_camera_that_can_follow_it() {
    assert!(check_pictures(PictureTrigger::Travel { mm: 40.0 }, Some(SIM_CAMERA)).is_ok());
    assert!(check_pictures(PictureTrigger::Travel { mm: 0.0 }, None).is_err());
    let line = PictureTrigger::Line {
        line: 0,
        falling: false,
        strobe: Some(1),
    };
    assert!(check_pictures(line, Some(SIM_BELT_CAMERA)).is_ok());
    assert!(check_pictures(line, Some("gige:A1")).is_ok());
    assert!(check_pictures(line, Some(SIM_CAMERA)).is_err());
    let same = PictureTrigger::Line {
        line: 2,
        falling: false,
        strobe: Some(2),
    };
    assert!(check_pictures(same, None).is_err());
}

fn job(name: &str) -> VisionJob {
    VisionJob {
        name: name.to_string(),
        camera: Some(SIM_CAMERA.to_string()),
        ..VisionJob::default()
    }
}

#[test]
fn sample_pictures_are_named_after_the_job() {
    assert_eq!(file_stem("  Phân loại / màu 2 "), "phân-loại-màu-2");
    assert_eq!(file_stem("YOLO Mac"), "yolo-mac");
    assert_eq!(file_stem("///"), "picture");
    let dir = tempfile::tempdir().unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    let plain = vision.save_job(job("Plain")).unwrap();
    // A job that finds its parts itself has no detector to try.
    let refused = vision.save_detector_sample(&plain.id, None).unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidArgument);
    assert!(!dir.path().join("detectors").exists());
}

#[test]
fn jobs_are_created_checked_and_saved_with_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    let a = vision.save_job(job("  Sorting ")).unwrap();
    assert_eq!((a.id.as_str(), a.name.as_str()), ("job-1", "Sorting"));
    let b = vision.save_job(job("Boxes")).unwrap();
    assert_eq!(b.id, "job-2");
    assert_eq!(
        vision.save_job(job("sorting")).unwrap_err().code,
        ErrorCode::Conflict
    );
    assert!(vision.save_job(job("")).is_err());
    let mut bad = job("List");
    bad.output.list = "my list".into();
    assert!(vision.save_job(bad).is_err());
    assert_eq!(vision.job("BOXES").unwrap().id, "job-2");
    vision.delete_job("job-1").unwrap();
    assert!(vision.delete_job("job-1").is_err());

    let again = VisionService::new();
    again.open(dir.path());
    let state = again.state();
    assert_eq!(state.jobs.len(), 1);
    assert_eq!(state.jobs[0].name, "Boxes");
    assert_eq!(state.cameras[0].id, SIM_CAMERA);
    // Another project folder starts empty.
    let other = tempfile::tempdir().unwrap();
    again.open(other.path());
    assert!(again.state().jobs.is_empty());
}

#[test]
fn a_camera_a_job_uses_stays_listed_and_says_it_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    for (name, camera) in [
        ("Gone", "usb:No Such Camera 7f3"),
        ("Picture", "file:/nowhere/shot.png"),
    ] {
        vision
            .save_job(VisionJob {
                camera: Some(camera.to_string()),
                ..job(name)
            })
            .unwrap();
    }
    let cameras = vision.state().cameras;
    let gone = cameras
        .iter()
        .find(|c| c.id == "usb:No Such Camera 7f3")
        .unwrap();
    assert_eq!(
        (gone.name.as_str(), gone.kind, gone.missing),
        ("No Such Camera 7f3", CameraKind::Usb, true)
    );
    let file = cameras
        .iter()
        .find(|c| c.id == "file:/nowhere/shot.png")
        .unwrap();
    assert!(file.missing);
    // Cameras that are there are not marked.
    assert!(cameras
        .iter()
        .filter(|c| c.kind == CameraKind::Simulated)
        .all(|c| !c.missing));
}

#[test]
fn a_damaged_file_is_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), b"{ not json").unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    assert!(vision.state().jobs.is_empty());
    assert!(dir.path().join("vision.json.bad").exists());
}

#[test]
fn a_picture_shows_parts_and_gets_robot_positions_once_calibrated() {
    let dir = tempfile::tempdir().unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    let made = vision.save_job(job("Table")).unwrap();
    let first = vision
        .frame(&made.id, FrameOptions::default(), None)
        .unwrap();
    assert_eq!((first.width, first.height), (800, 600));
    assert!(!first.jpeg.is_empty() && first.found.is_empty() && !first.calibrated);
    assert_eq!(vision.job(&made.id).unwrap().image_size, Some([800, 600]));

    // Teach the red disc at the top left from a box around it.
    let scene = vision.scene();
    let [u, v] = scene.to_pixel(-65.0, 40.0);
    let sample = TeachBox {
        x: u - 50.0,
        y: v - 50.0,
        width: 100.0,
        height: 100.0,
        ..Default::default()
    };
    let proposal = vision.teach(&made.id, sample, None).unwrap();
    assert_eq!(proposal.found, 4, "{proposal:?}");
    assert_eq!(proposal.quality, TeachQuality::Good);
    // The parts it counted are handed over, to show on the picture.
    assert_eq!(clear_count(&proposal.like), 4);
    let mut with_part = vision.job(&made.id).unwrap();
    with_part.parts.push(proposal.part);
    vision.save_job(with_part).unwrap();

    let options = FrameOptions {
        image: false,
        ..FrameOptions::default()
    };
    let seen = vision.frame(&made.id, options, None).unwrap();
    assert!(seen.jpeg.is_empty());
    assert_eq!(seen.found.iter().filter(|f| f.unclear.is_none()).count(), 4);
    assert!(seen.found.iter().all(|f| f.x.is_none()));
    assert!(vision.detect(&made.id, None).is_err(), "no calibration yet");

    let calibration = vision
        .set_calibration(SIM_CAMERA, scene.calibration())
        .unwrap();
    assert!(calibration.fit.is_some() && calibration.updated_ms.is_some());
    let detection = vision.detect("table", None).unwrap();
    assert_eq!(detection.list, "Parts");
    assert_eq!(detection.parts.len(), 4);
    assert_eq!(detection.unclear, 1, "the two discs that touch");
    // Nearest to the robot's centre first.
    let reach: Vec<f64> = detection
        .parts
        .iter()
        .map(|p| p.x.unwrap().hypot(p.y.unwrap()))
        .collect();
    assert!(reach.windows(2).all(|w| w[0] <= w[1]), "{reach:?}");
    assert!((detection.parts[0].width_mm.unwrap() - 20.0).abs() < 0.6);

    // Forgetting the calibration takes the robot positions away again.
    vision
        .set_calibration(
            SIM_CAMERA,
            Calibration {
                revision: calibration.revision,
                ..Calibration::default()
            },
        )
        .unwrap();
    assert!(vision.state().setups.is_empty());
}

#[test]
fn a_picture_file_is_a_camera_too() {
    let dir = tempfile::tempdir().unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    let path = dir.path().join("table.jpg");
    std::fs::write(&path, vision.scene().render(None).to_jpeg(92).unwrap()).unwrap();
    let mut from_file = job("File");
    from_file.camera = Some(format!("file:{}", path.display()));
    let made = vision.save_job(from_file).unwrap();
    let frame = vision
        .frame(&made.id, FrameOptions::default(), None)
        .unwrap();
    assert_eq!((frame.width, frame.height), (800, 600));
    assert!(vision
        .state()
        .cameras
        .iter()
        .any(|c| c.kind == CameraKind::File && c.name == "table.jpg"));
    let mut missing = vision.job(&made.id).unwrap();
    missing.camera = Some("file:/nowhere/at/all.png".into());
    vision.save_job(missing).unwrap();
    assert!(vision
        .frame(&made.id, FrameOptions::default(), None)
        .is_err());
}

#[test]
fn a_folder_of_pictures_shows_them_one_after_the_other() {
    let dir = tempfile::tempdir().unwrap();
    let pictures = dir.path().join("Shots");
    std::fs::create_dir(&pictures).unwrap();
    // Sorted by name, whatever the case; hidden files and other files are left out.
    for (name, width) in [("b.JPG", 300), ("a.jpg", 200), ("c.png", 400)] {
        let frame = Frame::filled(width, 100, [90, 90, 90]);
        std::fs::write(pictures.join(name), frame.to_jpeg(90).unwrap()).unwrap();
    }
    std::fs::write(pictures.join("._a.jpg"), b"not a picture").unwrap();
    std::fs::write(pictures.join("notes.txt"), b"hello").unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    let camera = format!("folder:{}", pictures.display());
    let mut from_folder = job("Folder");
    from_folder.camera = Some(camera.clone());
    let made = vision.save_job(from_folder).unwrap();
    assert!(vision.is_simulated_camera(&camera));
    let width = || {
        vision
            .frame(&made.id, FrameOptions::default(), None)
            .unwrap()
            .width
    };
    let listed = |state: VisionState| {
        state
            .cameras
            .into_iter()
            .find(|c| c.id == camera)
            .expect("the folder is listed")
    };
    let shown = listed(vision.state());
    assert_eq!(shown.kind, CameraKind::Folder);
    assert_eq!(shown.name, "Shots");
    assert_eq!(
        shown.folder,
        Some(FolderPlace {
            at: 0,
            count: 3,
            name: "a.jpg".into()
        })
    );
    assert_eq!(width(), 200);
    // A picture shown again is the same one until the folder is turned.
    assert_eq!(width(), 200);
    let on = listed(vision.step_folder(&camera, 1).unwrap());
    assert_eq!(on.folder.map(|p| p.name), Some("b.JPG".into()));
    assert_eq!(width(), 300);
    // Round from the first to the last and back.
    vision.turn_folder(&camera, -2).unwrap();
    assert_eq!(width(), 400);
    vision.turn_folder(&camera, 1).unwrap();
    assert_eq!(width(), 200);
    // A picture taken away: the place stays inside what is left.
    vision.turn_folder(&camera, 2).unwrap();
    std::fs::remove_file(pictures.join("c.png")).unwrap();
    assert_eq!(width(), 300);
    assert!(vision.turn_folder("file:/a.png", 1).is_err());
    // An empty folder, and one that is not there.
    let empty = dir.path().join("Empty");
    std::fs::create_dir(&empty).unwrap();
    let mut none = vision.job(&made.id).unwrap();
    none.camera = Some(format!("folder:{}", empty.display()));
    none.revision = vision.save_job(none.clone()).unwrap().revision;
    assert!(vision
        .frame(&made.id, FrameOptions::default(), None)
        .is_err());
    assert!(vision
        .turn_folder(none.camera.as_deref().unwrap(), 1)
        .is_err());
    none.camera = Some("folder:/nowhere/at/all".into());
    vision.save_job(none).unwrap();
    let gone = listed_by(vision.state(), "folder:/nowhere/at/all");
    assert!(gone.missing && gone.folder.is_none());
}

fn listed_by(state: VisionState, id: &str) -> CameraInfo {
    state.cameras.into_iter().find(|c| c.id == id).unwrap()
}

#[test]
fn the_practice_job_is_ready_to_run() {
    let vision = VisionService::new();
    let made = vision.practice(false).unwrap();
    assert_eq!(made.parts.len(), 4);
    let detection = vision.detect(PRACTICE_JOB, None).unwrap();
    assert_eq!(detection.parts.len(), 11, "{:?}", detection.parts);
    assert_eq!(detection.unclear, 1);
    // Asking again keeps one job, not two.
    let again = vision.practice(false).unwrap();
    assert_eq!(again.id, made.id);
    assert_eq!(vision.state().jobs.len(), 1);
}

#[test]
fn the_checking_practice_passes_the_good_plates_and_fails_the_bad_ones() {
    let vision = VisionService::new();
    let made = vision.practice_checks().unwrap();
    assert_eq!(made.parts[0].checks.len(), 4);
    let detection = vision.detect(CHECKS_PRACTICE_JOB, None).unwrap();
    assert_eq!(detection.list, "Plates");
    let passed = detection
        .parts
        .iter()
        .filter(|p| p.pass == Some(true))
        .count();
    let failed = detection
        .parts
        .iter()
        .filter(|p| p.pass == Some(false))
        .count();
    assert_eq!((passed, failed), (4, 5), "{:#?}", detection.parts);
    let again = vision.practice_checks().unwrap();
    assert_eq!(again.id, made.id);
}

#[test]
fn the_codes_practice_reads_every_label_where_it_lies() {
    let vision = VisionService::new();
    vision.practice_codes().unwrap();
    let detection = vision.detect(CODES_PRACTICE_JOB, None).unwrap();
    assert_eq!(detection.list, "Codes");
    assert_eq!(detection.parts.len(), 9, "{:#?}", detection.parts);
    for item in &vision.codes_scene().items {
        let found = detection
            .parts
            .iter()
            .find(|p| p.text.as_deref() == Some(item.kind))
            .unwrap_or_else(|| panic!("\"{}\" was not read", item.kind));
        let (x, y) = (found.x.unwrap(), found.y.unwrap());
        assert!(
            (x - item.x).hypot(y - item.y) < 0.5,
            "\"{}\" at {x:.2}, {y:.2}",
            item.kind
        );
        let square = matches!(found.code, Some(CodeKind::Qr | CodeKind::DataMatrix));
        assert_eq!(found.part, if square { 1 } else { 2 }, "{}", item.kind);
    }
    // A code part that reads nothing, or is checked, is refused.
    let mut job = vision.job(CODES_PRACTICE_JOB).unwrap();
    job.parts[0].finder = Finder::Code {
        kinds: CodeSet::default(),
    };
    assert!(vision.save_job(job).is_err());
}

#[test]
fn the_camera_measures_how_fast_the_practice_belt_really_runs() {
    let vision = VisionService::new();
    vision.practice(true).unwrap();
    // The belt runs at 24 mm/s, not the 30 the job says, already full of parts.
    let start = tokio::time::Instant::now();
    vision.drive_practice_belt(Arc::new(move |at: tokio::time::Instant| {
        Some(270.0 + 24.0 * at.saturating_duration_since(start).as_secs_f64())
    }));
    let m = vision.measure_belt(BELT_PRACTICE_JOB, 2.0, None).unwrap();
    println!("{m:?}");
    assert!((m.velocity[0] - 24.0).abs() < 0.3, "{m:?}");
    assert!(m.velocity[1].abs() < 0.3, "{m:?}");
    // Debug builds draw the practice picture slowly: a handful of pictures is enough.
    assert!(m.tracks >= 2 && m.pictures >= 4, "{m:?}");
    // A still table: nothing moves.
    vision.practice(false).unwrap();
    let still = vision.measure_belt(PRACTICE_JOB, 1.0, None).unwrap();
    assert!(still.speed < 0.1, "{still:?}");
}

/// The belt's speed is the belt's: what the job says of it changes nothing, and measuring
/// finds the truth.
#[tokio::test(start_paused = true)]
async fn the_practice_belt_runs_at_its_own_speed() {
    let dir = tempfile::tempdir().unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    let own = |speed| CameraSettings {
        camera: SIM_BELT_CAMERA.into(),
        sim_speed: Some(speed),
        ..CameraSettings::default()
    };
    vision.set_camera_settings(own(20.0)).unwrap();
    let mut job = vision.practice(true).unwrap();
    assert_eq!(job.belt.as_ref().unwrap().velocity, [20.0, 0.0]);
    let start = tokio::time::Instant::now();
    let ran = |s: f64| {
        let at = start + std::time::Duration::from_secs_f64(s);
        vision.belt_run(at) - vision.belt_run(start)
    };
    assert!((ran(10.0) - 200.0).abs() < 1e-6);
    // A wrong speed in the job, and a marked part in it, do not move the belt.
    job.belt.as_mut().unwrap().velocity = [45.0, 0.0];
    job.parts[0].shape = PartShape::Marked;
    vision.save_job(job).unwrap();
    assert!((ran(10.0) - 200.0).abs() < 1e-6);
    assert!(vision.set_camera_settings(own(400.0)).is_err());
    let table = CameraSettings {
        camera: SIM_CAMERA.into(),
        ..own(20.0)
    };
    assert!(vision.set_camera_settings(table).is_err());
    // Kept with the project.
    let again = VisionService::new();
    again.open(dir.path());
    assert_eq!(again.belt_recipe_now().speed, 20.0);
}

/// A project of an earlier version made for pouches at 20 mm/s keeps that belt speed.
#[test]
fn an_old_project_keeps_its_practice_belt_speed() {
    for (shape, layout, expected) in [
        ("marked", false, 20.0),
        ("any", true, 20.0),
        // Not made for pouches: the belt ran at 30 whatever the job said.
        ("any", false, 30.0),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let vision = VisionService::new();
        vision.open(dir.path());
        let mut job = vision.practice(true).unwrap();
        job.belt.as_mut().unwrap().velocity = [20.0, 0.0];
        vision.save_job(job).unwrap();
        let path = dir.path().join(FILE);
        let mut file: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        file["version"] = 1.into();
        file["jobs"][0]["parts"][0]["shape"] = shape.into();
        if layout {
            file["cameraSettings"] = serde_json::json!([{
                "camera": SIM_BELT_CAMERA,
                "simParts": { "parts": [{ "part": "pouch:100", "share": 1 }],
                              "spacingMm": 200.0, "turned": true, "count": 1 },
            }]);
        }
        std::fs::write(&path, file.to_string()).unwrap();
        let vision = VisionService::new();
        vision.open(dir.path());
        assert_eq!(vision.belt_recipe_now().speed, expected, "{shape} {layout}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_belt_practice_job_finds_the_parts_riding_past() {
    let vision = VisionService::new();
    // A while after the belt started: a few parts in view.
    tokio::time::advance(std::time::Duration::from_secs(9)).await;
    let made = vision.practice(true).unwrap();
    assert_eq!(made.parts.len(), 4);
    assert_eq!(made.belt.map(|b| b.velocity), Some(belt::BELT_VELOCITY));
    let (detection, at) = vision.detect_stamped(BELT_PRACTICE_JOB, None).unwrap();
    // Parts cut by the edge of the picture are left out; the others are where they are.
    let truth = vision.belt_parts(at);
    for found in &detection.parts {
        let (x, y) = (found.x.unwrap(), found.y.unwrap());
        let near = truth
            .iter()
            .map(|p| (p.item.x - x).hypot(p.item.y - y))
            .fold(f64::INFINITY, f64::min);
        assert!(near < 0.5, "{found:?} is {near} mm from every part");
    }
    // The part furthest along the belt comes first.
    let xs: Vec<f64> = detection.parts.iter().map(|p| p.x.unwrap()).collect();
    assert!(xs.len() >= 2, "{xs:?}");
    assert!(xs.windows(2).all(|w| w[0] >= w[1]), "{xs:?}");
    assert_eq!(vision.state().jobs.len(), 1);
}

#[test]
fn an_old_copy_is_refused_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    let first = vision.practice(false).unwrap();
    let kept = vision.calibration(SIM_CAMERA).unwrap();
    let mut tuned = first.clone();
    tuned.parts[0].tolerance = 0.11;
    let second = vision.save_job(tuned).unwrap();
    assert!(second.revision > first.revision);
    // Saved again without a change: the same revision, so nobody else's copy gets old.
    assert_eq!(vision.save_job(second.clone()).unwrap(), second);

    let file = || std::fs::read(dir.path().join(FILE)).unwrap();
    let (stored, written) = (vision.jobs(), file());
    let mut old = first.clone();
    old.name = "Mine".into();
    assert_eq!(vision.save_job(old).unwrap_err().code, ErrorCode::Conflict);
    let old = Calibration {
        revision: 0,
        ..Calibration::default()
    };
    let refused = vision.set_calibration(SIM_CAMERA, old).unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!((vision.jobs(), file()), (stored, written));
    assert_eq!(vision.calibration(SIM_CAMERA).unwrap(), kept);
    assert_eq!(
        vision.set_calibration(SIM_CAMERA, kept.clone()).unwrap(),
        kept
    );

    // A deleted job's number is not given again, also after a restart.
    vision.delete_job(&second.id).unwrap();
    let again = VisionService::new();
    again.open(dir.path());
    assert!(again.save_job(job("New")).unwrap().revision > second.revision);
}

#[test]
fn every_change_of_the_set_up_is_announced() {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::new();
    let vision = VisionService::with_bus(bus.clone());
    vision.open(dir.path());
    let mut heard = bus.subscribe();
    let mut told = |what: &str| {
        assert!(
            matches!(heard.try_recv(), Ok(CoreEvent::Vision {})),
            "{what} says nothing"
        );
        while heard.try_recv().is_ok() {}
    };
    let made = vision.practice(false).unwrap();
    told("a practice job");
    let mut next = made.clone();
    next.name = "Table".into();
    let next = vision.save_job(next).unwrap();
    told("a saved job");
    let mut calibration = vision.calibration(SIM_CAMERA).unwrap();
    calibration.points.pop();
    vision.set_calibration(SIM_CAMERA, calibration).unwrap();
    told("a calibration");
    vision
        .set_camera_settings(CameraSettings {
            camera: SIM_CAMERA.into(),
            hdr: true,
            ..CameraSettings::default()
        })
        .unwrap();
    told("a camera's settings");
    vision.show_practice_board(true);
    told("the practice chessboard");
    vision.delete_job(&next.id).unwrap();
    told("a deleted job");
    // `keep` is the only writer, so a new command cannot forget to say so.
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/service");
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.ends_with("tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("write(&inner)") && !text.contains("vision.json"),
            "{} writes the set-up itself",
            path.display()
        );
    }
}

/// A camera a job names is listed for what it is: only one the operating system or a disk no
/// longer has is missing.
#[test]
fn a_camera_a_job_names_is_listed_for_what_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let picture = dir.path().join("tray.png");
    std::fs::write(&picture, b"x").unwrap();
    let service = VisionService::new();
    let listed = |id: &str| {
        let camera = service.camera_of_job(id);
        (camera.kind, camera.name, camera.missing)
    };
    let here = picture.to_string_lossy();
    assert_eq!(
        listed(&format!("file:{here}")),
        (CameraKind::File, "tray.png".into(), false)
    );
    assert_eq!(
        listed(&format!("depth:{here}")),
        (CameraKind::File, "tray.png".into(), false)
    );
    assert_eq!(
        listed("file:/no/such/tray.png"),
        (CameraKind::File, "tray.png".into(), true)
    );
    assert_eq!(
        listed("3d:http://10.0.0.5"),
        (CameraKind::Network, "http://10.0.0.5".into(), false)
    );
    assert_eq!(listed("usb:Cam"), (CameraKind::Usb, "Cam".into(), true));
    assert_eq!(
        listed("gige:77"),
        (CameraKind::Industrial, "77".into(), true)
    );
    assert!(listed("folder:/no/such").2);
    let state = service.state();
    assert!(state
        .cameras
        .iter()
        .any(|c| c.id == SIM_BIN_CAMERA && c.kind == CameraKind::Simulated));
    assert_eq!(
        state
            .cameras
            .iter()
            .filter(|c| c.kind == CameraKind::Simulated)
            .count(),
        13
    );
}
