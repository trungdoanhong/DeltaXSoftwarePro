//! External detectors over DXV1, end to end on loopback: a fake detector that knows where the
//! practice scene's parts really are answers like a YOLO script would (pixels of the picture
//! it was sent), and the app must turn that into the right robot positions.

use deltax_contract::*;
use deltax_vision::scene::{SceneItem, Shape};
use deltax_vision::Scene;
use deltax_vision::VisionService;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Region of the job, pixels of the 800 × 600 practice picture.
const REGION: VisionRegion = VisionRegion {
    x: 120.0,
    y: 60.0,
    width: 600.0,
    height: 480.0,
};
/// Pictures are scaled to this width before they are sent.
const SENT_WIDTH: u32 = 300;

fn fold(degrees: f64) -> f64 {
    let a = degrees.rem_euclid(180.0);
    if a > 90.0 {
        a - 180.0
    } else {
        a
    }
}

fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    let mut header = String::new();
    if reader.read_line(&mut header).ok()? == 0 {
        return None;
    }
    let size: usize = header.trim().strip_prefix("DXV1 ")?.parse().ok()?;
    let mut payload = vec![0; size];
    reader.read_exact(&mut payload).ok()?;
    serde_json::from_slice(&payload).ok()
}

fn write_message(stream: &mut TcpStream, message: &Value) {
    let payload = serde_json::to_vec(message).unwrap();
    stream
        .write_all(format!("DXV1 {}\n", payload.len()).as_bytes())
        .unwrap();
    stream.write_all(&payload).unwrap();
}

/// A detector as Delta X Software's `dxv1_client.py` connects: greeting, handshake, then one
/// answer per picture (`answer` may wait or say nothing). Returns the stream to keep it open.
fn detector(
    address: &str,
    handshake: &str,
    answer: impl Fn(&Value) -> Option<Value> + Send + 'static,
) -> TcpStream {
    let stream = TcpStream::connect(address).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut greeting = String::new();
    reader.read_line(&mut greeting).unwrap();
    assert_eq!(greeting, "deltax\n");
    let mut writer = stream.try_clone().unwrap();
    writer.write_all(handshake.as_bytes()).unwrap();
    std::thread::spawn(move || {
        while let Some(message) = read_message(&mut reader) {
            if message["type"] == "image" {
                if let Some(reply) = answer(&message) {
                    write_message(&mut writer, &reply);
                }
            }
        }
    });
    stream
}

fn reply(image: &Value, list: Vec<Value>) -> Value {
    json!({
        "type": "objects",
        "protocol": "DXV1",
        "schemaVersion": 1,
        "frameId": image["frameId"],
        "requestId": image["requestId"],
        "trackingId": image["trackingId"],
        "coordinateSpace": "image",
        "listName": "#Objects",
        "list": list,
    })
}

/// A project with the practice camera calibrated and a job whose parts the detector finds:
/// type 0 red discs, 1 blue bars, 2 green discs, 3 white blocks.
fn project(dir: &std::path::Path) -> (VisionService, VisionJob) {
    let vision = VisionService::new();
    vision.use_detector_port(0);
    vision.open(dir);
    let practice = vision.practice(false).unwrap();
    let kinds = ["Red disc", "Blue bar", "Green disc", "White block"];
    let job = vision
        .save_job(VisionJob {
            id: String::new(),
            name: "Detector".into(),
            region: Some(REGION),
            parts: kinds
                .iter()
                .enumerate()
                .map(|(i, kind)| VisionPart {
                    id: i as u32 + 1,
                    name: kind.to_string(),
                    color: "#e5484d".into(),
                    finder: Finder::External { class: i as i32 },
                    tolerance: 0.3,
                    enabled: true,
                    ..Default::default()
                })
                .collect(),
            output: JobOutput {
                list: "Found".into(),
                ..JobOutput::default()
            },
            detector: Some(Detector::External(ExternalDetector {
                timeout_ms: 1500,
                max_image_width: Some(SENT_WIDTH),
                ..ExternalDetector::default()
            })),
            ..practice
        })
        .unwrap();
    (vision, job)
}

fn address(vision: &VisionService) -> String {
    vision.state().external.address.expect("the server runs")
}

fn sides(item: &SceneItem) -> (f64, f64) {
    match item.shape {
        Shape::Disc(d) => (d, d),
        Shape::Bar(l, w) => (l, w),
    }
}

/// The parts of the scene well inside `REGION`, untouched by neighbours.
fn in_region(scene: &Scene) -> Vec<SceneItem> {
    scene
        .items
        .iter()
        .filter(|item| {
            let [u, v] = scene.to_pixel(item.x, item.y);
            let (long, short) = sides(item);
            let reach = 0.5 * long.hypot(short) / scene.mm_per_px + 6.0;
            !item.touching
                && u - reach > REGION.x
                && v - reach > REGION.y
                && u + reach < REGION.x + REGION.width
                && v + reach < REGION.y + REGION.height
        })
        .copied()
        .collect()
}

/// What a perfect detector reports for the practice scene on a picture of `REGION` scaled
/// to `width` × `height`: every part whose box lies inside, with its type and label.
fn truth(vision: &VisionService, image: &Value) -> Vec<Value> {
    let scene = vision.scene();
    let k = image["width"].as_f64().unwrap() / REGION.width;
    let kinds = ["Red disc", "Blue bar", "Green disc", "White block"];
    let mut list = Vec::new();
    for item in in_region(scene) {
        let [u, v] = scene.to_pixel(item.x, item.y);
        let (long, short) = sides(&item);
        let class = kinds.iter().position(|k| *k == item.kind).unwrap();
        list.push(json!({
            "type": class,
            "label": item.kind,
            "confidence": 0.9,
            "x": (u - REGION.x) * k,
            "y": (v - REGION.y) * k,
            "z": 0.0,
            "w": long / scene.mm_per_px * k,
            "h": short / scene.mm_per_px * k,
            // DXV1 angles turn clockwise on screen; the scene's turn counter-clockwise.
            "angle": -scene.angle_on_screen(item.angle),
        }));
    }
    list
}

#[test]
fn a_detector_finds_the_parts_and_the_app_places_them_in_robot_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let (vision, job) = project(dir.path());
    let vision = Arc::new(vision);
    let seen = vision.clone();
    let _detector = detector(&address(&vision), "ExternalVision DXV1\n", move |image| {
        assert_eq!(image["encoding"], "jpg");
        assert_eq!(image["width"], SENT_WIDTH);
        assert_eq!(image["trackingId"], -3);
        assert_ne!(image["requestId"], "0");
        assert!(!image["payload"].as_str().unwrap().is_empty());
        Some(reply(image, truth(&seen, image)))
    });

    let detection = vision.detect(&job.name, None).unwrap();
    let expected = in_region(vision.scene());
    assert!(expected.len() >= 6, "the region holds most parts");
    assert_eq!(detection.parts.len(), expected.len());
    assert_eq!(detection.unclear, 0);
    assert_eq!(detection.list, "Found");
    for item in expected {
        let found = detection
            .parts
            .iter()
            .find(|p| (p.x.unwrap() - item.x).hypot(p.y.unwrap() - item.y) < 1.0)
            .unwrap_or_else(|| panic!("{} at ({}, {}) not found", item.kind, item.x, item.y));
        assert_eq!(found.name, item.kind);
        assert!((found.confidence - 0.9).abs() < 1e-9);
        if let Shape::Bar(l, w) = item.shape {
            if l > w {
                let error = fold(found.angle_robot.unwrap() - item.angle);
                assert!(error.abs() < 1.0, "{} turned {error}°", item.kind);
                assert!((found.length_mm.unwrap() - l).abs() < 1.5);
                assert!((found.width_mm.unwrap() - w).abs() < 1.5);
            }
        }
    }
    let state = vision.state().external;
    assert_eq!(state.detectors.len(), 1);
    let info = &state.detectors[0];
    assert_eq!((info.sent, info.answered, info.stale), (1, 1, 0));
    // The types it reported, with their labels, for adding parts.
    let mut kinds: Vec<&str> = Vec::new();
    for item in in_region(vision.scene()) {
        if !kinds.contains(&item.kind) {
            kinds.push(item.kind);
        }
    }
    assert_eq!(info.classes.len(), kinds.len());
    assert!(info
        .classes
        .iter()
        .any(|c| c.class == 1 && c.label.as_deref() == Some("Blue bar")));
}

#[test]
fn types_without_a_part_unsure_objects_and_cut_objects_are_not_picked() {
    let dir = tempfile::tempdir().unwrap();
    let (vision, job) = project(dir.path());
    let _detector = detector(&address(&vision), "ExternalVision DXV1\n", |image| {
        let (w, h) = (
            image["width"].as_f64().unwrap(),
            image["height"].as_f64().unwrap(),
        );
        let object = |class: i32, confidence: f64, x: f64| {
            json!({"type": class, "confidence": confidence, "x": x, "y": h / 2.0,
                   "w": 20.0, "h": 10.0, "angle": 0.0})
        };
        Some(reply(
            image,
            vec![
                object(0, 0.95, w * 0.3),
                // No part has type 7.
                object(7, 0.99, w * 0.5),
                // Less sure than the job's 0.5.
                object(1, 0.2, w * 0.6),
                // Its box reaches the left edge: maybe cut, its centre maybe wrong.
                object(2, 0.9, 8.0),
            ],
        ))
    });
    let detection = vision.detect(&job.name, None).unwrap();
    assert_eq!(detection.parts.len(), 1);
    assert_eq!(detection.parts[0].name, "Red disc");
    assert_eq!(detection.unclear, 1);
    // The panel sees the left-out objects too, greyed, with the reason.
    let frame = vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();
    let why: Vec<_> = frame.ignored.iter().map(|o| (o.class, o.why)).collect();
    assert_eq!(
        why,
        [(7, IgnoredWhy::NoPart), (1, IgnoredWhy::LowConfidence)]
    );
    assert!(frame
        .ignored
        .iter()
        .all(|o| o.length > o.width && o.u > 0.0));
    // The detector told its types through its answers: parts can be added for them.
    let classes: Vec<_> = vision.detectors().detectors[0]
        .classes
        .iter()
        .map(|c| c.class)
        .collect();
    assert_eq!(classes, [0, 1, 2, 7]);
}

#[test]
fn an_answer_too_late_ends_the_detect_and_is_dropped_when_it_comes() {
    let dir = tempfile::tempdir().unwrap();
    let (vision, mut job) = project(dir.path());
    if let Some(Detector::External(detector)) = &mut job.detector {
        detector.timeout_ms = 200;
    }
    let job = vision.save_job(job).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let _detector = detector(&address(&vision), "ExternalVision DXV1\n", move |image| {
        if counted.fetch_add(1, Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(500));
        }
        Some(reply(image, Vec::new()))
    });
    let late = vision.detect(&job.name, None).unwrap_err();
    assert!(late.is(ErrorCode::Timeout), "{late:?}");
    assert!(late.message.contains("200 ms"), "{}", late.message);
    // The late answer comes and is dropped; the next picture gets its own.
    std::thread::sleep(Duration::from_millis(400));
    let next = vision.detect(&job.name, None).unwrap();
    assert!(next.parts.is_empty());
    let info = &vision.state().external.detectors[0];
    assert_eq!((info.sent, info.answered, info.stale), (2, 1, 1));
}

#[test]
fn an_answer_for_another_picture_is_never_used() {
    let dir = tempfile::tempdir().unwrap();
    let (vision, mut job) = project(dir.path());
    if let Some(Detector::External(detector)) = &mut job.detector {
        detector.timeout_ms = 300;
    }
    let job = vision.save_job(job).unwrap();
    let _detector = detector(&address(&vision), "ExternalVision DXV1\n", |image| {
        let mut wrong = reply(
            image,
            vec![json!({"type": 0, "x": 50, "y": 50, "w": 20, "h": 20, "angle": 0})],
        );
        wrong["frameId"] = json!("999999");
        Some(wrong)
    });
    let error = vision.detect(&job.name, None).unwrap_err();
    assert!(error.is(ErrorCode::Timeout), "{error:?}");
    assert_eq!(vision.state().external.detectors[0].stale, 1);
}

#[test]
fn a_broken_answer_or_calibrated_coordinates_are_refused_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let (vision, job) = project(dir.path());
    let _detector = detector(&address(&vision), "ExternalVision DXV1\n", |image| {
        let mut answer = reply(
            image,
            vec![json!({"type": 0, "x": 50, "y": 50, "w": 20, "h": 20, "angle": 0})],
        );
        answer["coordinateSpace"] = json!("conveyor");
        Some(answer)
    });
    let error = vision.detect(&job.name, None).unwrap_err();
    assert!(
        error.message.contains("coordinateSpace"),
        "{}",
        error.message
    );
    assert!(vision.state().external.detectors[0].problem.is_some());
}

#[test]
fn without_a_detector_a_program_is_told_how_to_start_one_and_the_panel_still_sees() {
    let dir = tempfile::tempdir().unwrap();
    let (vision, job) = project(dir.path());
    let address = address(&vision);
    let error = vision.detect(&job.name, None).unwrap_err();
    assert!(error.is(ErrorCode::NotConnected));
    assert!(error.message.contains(&address), "{}", error.message);
    let frame = vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();
    assert!(!frame.jpeg.is_empty() && frame.found.is_empty());
    assert!(frame.problem.unwrap().contains("No external detector"));
}

#[test]
fn one_detector_per_job_and_a_second_one_is_turned_away() {
    let dir = tempfile::tempdir().unwrap();
    let (vision, job) = project(dir.path());
    let other = vision
        .save_job(VisionJob {
            id: String::new(),
            name: "Other".into(),
            ..job.clone()
        })
        .unwrap();
    let address = address(&vision);
    let _any = detector(&address, "ExternalVision DXV1\n", |image| {
        Some(reply(
            image,
            vec![json!({"type": 0, "x": 150, "y": 120, "w": 20, "h": 20, "angle": 0})],
        ))
    });
    let _own = detector(&address, "ExternalVision DXV1 job=Other\n", |image| {
        assert_eq!(image["job"], "Other");
        Some(reply(image, Vec::new()))
    });
    // A second detector for every job: refused, with the reason.
    let second = TcpStream::connect(&address).unwrap();
    let mut reader = BufReader::new(second.try_clone().unwrap());
    let mut greeting = String::new();
    reader.read_line(&mut greeting).unwrap();
    (&second).write_all(b"ExternalVision DXV1\n").unwrap();
    let refusal = read_message(&mut reader).unwrap();
    assert_eq!(refusal["type"], "error");
    assert!(refusal["message"]
        .as_str()
        .unwrap()
        .contains("already active"));

    assert_eq!(vision.detect(&job.name, None).unwrap().parts.len(), 1);
    assert!(vision.detect(&other.name, None).unwrap().parts.is_empty());
    let detectors = vision.state().external.detectors;
    assert_eq!(detectors.len(), 2);
}

#[test]
fn a_hello_names_the_detector_and_lists_its_types() {
    let dir = tempfile::tempdir().unwrap();
    let (vision, _job) = project(dir.path());
    let mut stream = detector(&address(&vision), "ExternalVision DXV1\n", |_| None);
    write_message(
        &mut stream,
        &json!({"type": "hello", "name": "YOLOv8 bottles", "classes": {"0": "bottle", "2": "can"}}),
    );
    let mut info = None;
    for _ in 0..100 {
        info = vision.state().external.detectors.first().cloned();
        if info.as_ref().is_some_and(|i| i.name.is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let info = info.unwrap();
    assert_eq!(info.name.as_deref(), Some("YOLOv8 bottles"));
    let classes: Vec<_> = info
        .classes
        .iter()
        .map(|c| (c.class, c.label.clone().unwrap()))
        .collect();
    assert_eq!(classes, [(0, "bottle".into()), (2, "can".into())]);
}

#[test]
fn a_job_finds_its_parts_one_way() {
    let dir = tempfile::tempdir().unwrap();
    let (vision, job) = project(dir.path());
    // A colour part in a job with a detector.
    let mut mixed = job.clone();
    mixed.parts[0].finder = Finder::default();
    mixed.parts[0].width = 10.0;
    mixed.parts[0].length = 10.0;
    assert!(vision.save_job(mixed).is_err());
    // A detector part in a job without one.
    let mut alone = job.clone();
    alone.detector = None;
    assert!(vision.save_job(alone).is_err());
    // Two parts for one type.
    let mut twice = job.clone();
    twice.parts[1].finder = Finder::External { class: 0 };
    assert!(vision.save_job(twice).is_err());
    // Parts come from the detector's types, not from samples.
    let sample = TeachBox {
        x: 100.0,
        y: 100.0,
        width: 40.0,
        height: 40.0,
    };
    assert!(vision.teach(&job.name, sample, None).is_err());
    // The project keeps the detector.
    let again = VisionService::new();
    again.use_detector_port(0);
    again.open(dir.path());
    assert_eq!(again.job(&job.name).unwrap().detector, job.detector);
    assert!(again.state().external.address.is_some());
}

/// Delta X Software's own sample detector, unchanged. Runs when `DXV1_LEGACY_SCRIPT` names
/// its `receive_image_json.py` (Python 3 needed); otherwise there is nothing to run.
#[test]
fn the_sample_detector_of_delta_x_software_works_unchanged() {
    let Ok(script) = std::env::var("DXV1_LEGACY_SCRIPT") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (vision, job) = project(dir.path());
    let port = address(&vision).rsplit(':').next().unwrap().to_string();
    let mut child = std::process::Command::new("python3")
        .args([
            &script,
            "--host",
            "127.0.0.1",
            "--port",
            &port,
            "--demo-boxes",
        ])
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .spawn()
        .expect("python3 runs");
    let mut result = None;
    for _ in 0..50 {
        if !vision.state().external.detectors.is_empty() {
            result = Some(vision.detect(&job.name, None));
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    let detection = result.expect("the script connected").unwrap();
    // Its two demo boxes: type 0 and type 1, both well inside the picture.
    let mut names: Vec<_> = detection.parts.iter().map(|p| p.name.clone()).collect();
    names.sort();
    assert_eq!(names, ["Blue bar", "Red disc"]);
}
