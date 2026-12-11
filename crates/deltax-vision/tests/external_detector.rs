//! External detectors over HTTP (the Delta X Detector API), end to end on loopback: a fake
//! detector that knows where the practice scene's parts really are answers like a YOLO script
//! would (pixels of the picture it was sent), and the app must turn that into the right robot
//! positions.

use deltax_contract::*;
use deltax_vision::scene::{SceneItem, Shape};
use deltax_vision::Scene;
use deltax_vision::VisionService;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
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

/// One request the fake detector got.
struct Asked {
    method: String,
    path: String,
    query: HashMap<String, String>,
    content_type: String,
    body: Vec<u8>,
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            out.push(u8::from_str_radix(&value[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

fn read_request(stream: &mut TcpStream) -> Option<Asked> {
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];
    let head_end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        data.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&data[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let target = first.next()?.to_string();
    let mut length = 0;
    let mut content_type = String::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            match name.trim().to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().ok()?,
                "content-type" => content_type = value.trim().to_string(),
                _ => {}
            }
        }
    }
    let mut body = data[head_end..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        body.extend_from_slice(&buf[..n]);
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let query = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.to_string(), decode(v)))
        .collect();
    Some(Asked {
        method,
        path: path.to_string(),
        query,
        content_type,
        body,
    })
}

/// A detector: a web server on a free port that answers with `answer` (status and JSON;
/// `None`: it closes without a word). Returns its address.
fn detector(answer: impl Fn(&Asked) -> Option<(u16, Value)> + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let answer = answer.clone();
            std::thread::spawn(move || {
                let mut stream = stream;
                let Some(asked) = read_request(&mut stream) else {
                    return;
                };
                let Some((status, body)) = answer(&asked) else {
                    return;
                };
                let body = serde_json::to_vec(&body).unwrap();
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            });
        }
    });
    address
}

/// Answers `/detect` with `objects` (from the request), `/info` with nothing much.
fn detecting(
    objects: impl Fn(&Asked) -> Vec<Value> + Send + Sync + 'static,
) -> impl Fn(&Asked) -> Option<(u16, Value)> + Send + Sync + 'static {
    move |asked| match asked.path.as_str() {
        "/detect" => Some((200, json!({ "objects": objects(asked) }))),
        _ => Some((404, json!({"error": "not here"}))),
    }
}

fn sent_size(asked: &Asked) -> (f64, f64) {
    (
        asked.query["width"].parse().unwrap(),
        asked.query["height"].parse().unwrap(),
    )
}

/// A project with the practice camera calibrated and a job whose parts the detector at `url`
/// finds: type 0 red discs, 1 blue bars, 2 green discs, 3 white blocks.
fn project(dir: &std::path::Path, url: Option<&str>) -> (VisionService, VisionJob) {
    let vision = VisionService::new();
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
                url: url.map(str::to_string),
                ..ExternalDetector::default()
            })),
            ..practice
        })
        .unwrap();
    (vision, job)
}

fn with_timeout(vision: &VisionService, mut job: VisionJob, ms: u32) -> VisionJob {
    if let Some(Detector::External(detector)) = &mut job.detector {
        detector.timeout_ms = ms;
    }
    vision.save_job(job).unwrap()
}

fn sides(item: &SceneItem) -> (f64, f64) {
    match item.shape {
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
/// to `width` wide: every part whose box lies inside, with its type and label.
fn truth(vision: &VisionService, width: f64) -> Vec<Value> {
    let scene = vision.scene();
    let k = width / REGION.width;
    let kinds = ["Red disc", "Blue bar", "Green disc", "White block"];
    let mut list = Vec::new();
    for item in in_region(scene) {
        let [u, v] = scene.to_pixel(item.x, item.y);
        let (long, short) = sides(&item);
        let class = kinds.iter().position(|k| *k == item.kind).unwrap();
        list.push(json!({
            "class": class,
            "label": item.kind,
            "confidence": 0.9,
            "rbox": {
                "cx": (u - REGION.x) * k,
                "cy": (v - REGION.y) * k,
                "w": long / scene.mm_per_px * k,
                "h": short / scene.mm_per_px * k,
                // Angles turn clockwise on screen; the scene's turn counter-clockwise.
                "angle": -scene.angle_on_screen(item.angle),
            },
        }));
    }
    list
}

#[test]
fn a_detector_finds_the_parts_and_the_app_places_them_in_robot_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    // The detector knows the scene of the service it answers, set once it exists.
    let slot: Arc<OnceLock<Arc<VisionService>>> = Arc::new(OnceLock::new());
    let seen = slot.clone();
    let url = detector(move |asked| {
        assert_eq!(asked.method, "POST");
        assert_eq!(asked.path, "/detect");
        assert_eq!(asked.content_type, "image/jpeg");
        assert_eq!(asked.query["job"], "Detector");
        assert_eq!(asked.query["width"], SENT_WIDTH.to_string());
        // A JPEG, as sent: no base64, no wrapping.
        assert_eq!(&asked.body[..2], &[0xFF, 0xD8]);
        let vision = seen.get().unwrap();
        Some((200, json!({ "objects": truth(vision, sent_size(asked).0) })))
    });
    let (vision, job) = project(dir.path(), Some(&url));
    let vision = Arc::new(vision);
    let _ = slot.set(vision.clone());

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
    assert_eq!((info.sent, info.answered, info.failed), (1, 1, 0));
    assert!(info.ready);
    assert_eq!(info.url.as_deref(), Some(url.as_str()));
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
fn plain_yolo_boxes_types_without_a_part_unsure_and_cut_objects() {
    let dir = tempfile::tempdir().unwrap();
    let url = detector(detecting(|asked| {
        let (w, h) = sent_size(asked);
        let object = |class: i32, confidence: f64, x: f64| {
            json!({"class": class, "confidence": confidence,
                   "box": [x - 10.0, h / 2.0 - 5.0, x + 10.0, h / 2.0 + 5.0]})
        };
        vec![
            object(0, 0.95, w * 0.3),
            // No part has type 7.
            object(7, 0.99, w * 0.5),
            // Less sure than the job's 0.5.
            object(1, 0.2, w * 0.6),
            // Its box reaches the left edge: maybe cut, its centre maybe wrong.
            object(2, 0.9, 8.0),
        ]
    }));
    let (vision, job) = project(dir.path(), Some(&url));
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
fn an_answer_too_late_ends_the_detect_and_the_next_picture_gets_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let url = detector(detecting(move |_| {
        if counted.fetch_add(1, Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(500));
        }
        Vec::new()
    }));
    let (vision, job) = project(dir.path(), Some(&url));
    let job = with_timeout(&vision, job, 200);
    let late = vision.detect(&job.name, None).unwrap_err();
    assert!(late.is(ErrorCode::Timeout), "{late:?}");
    assert!(late.message.contains("200 ms"), "{}", late.message);
    std::thread::sleep(Duration::from_millis(400));
    let next = vision.detect(&job.name, None).unwrap();
    assert!(next.parts.is_empty());
    let info = &vision.state().external.detectors[0];
    assert_eq!((info.sent, info.answered, info.failed), (2, 1, 1));
}

#[test]
fn errors_and_broken_answers_are_refused_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let url = detector(|asked| match asked.query.get("job").map(String::as_str) {
        Some("Detector") => Some((500, json!({"error": "CUDA out of memory"}))),
        _ => Some((200, json!({"objects": [{"class": 0, "x": 5}]}))),
    });
    let (vision, job) = project(dir.path(), Some(&url));
    let error = vision.detect(&job.name, None).unwrap_err();
    assert!(
        error.message.contains("HTTP 500: CUDA out of memory"),
        "{}",
        error.message
    );
    assert!(vision.state().external.detectors[0].problem.is_some());
    let other = vision
        .save_job(VisionJob {
            id: String::new(),
            name: "Other".into(),
            ..job.clone()
        })
        .unwrap();
    let broken = vision.detect(&other.name, None).unwrap_err();
    assert!(broken.message.contains("object 0"), "{}", broken.message);
    // Something that does not speak HTTP at all.
    let raw = TcpListener::bind("127.0.0.1:0").unwrap();
    let raw_url = format!("http://127.0.0.1:{}", raw.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for mut stream in raw.incoming().flatten() {
            let _ = stream.write_all(b"deltax\n");
        }
    });
    let mut odd = other.clone();
    if let Some(Detector::External(d)) = &mut odd.detector {
        d.url = Some(raw_url);
    }
    let odd = vision.save_job(odd).unwrap();
    let error = vision.detect(&odd.name, None).unwrap_err();
    assert!(error.message.contains("cannot read"), "{}", error.message);
}

#[test]
fn without_a_detector_a_program_is_told_and_the_panel_still_sees() {
    let dir = tempfile::tempdir().unwrap();
    // No address and no command yet.
    let (vision, job) = project(dir.path(), None);
    let error = vision.detect(&job.name, None).unwrap_err();
    assert!(error.is(ErrorCode::NotConnected));
    assert!(
        error.message.contains("no detector yet"),
        "{}",
        error.message
    );
    let info = &vision.detectors().detectors[0];
    assert!(info.url.is_none() && !info.ready && info.problem.is_some());
    // An address where nothing answers.
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", free.local_addr().unwrap().port());
    drop(free);
    let mut job = job;
    if let Some(Detector::External(d)) = &mut job.detector {
        d.url = Some(url.clone());
        d.timeout_ms = 3000;
    }
    let job = vision.save_job(job).unwrap();
    let error = vision.detect(&job.name, None).unwrap_err();
    // Windows tries a closed port again for a while: it may run out of time first.
    assert!(
        error.is(ErrorCode::NotConnected) || error.is(ErrorCode::Timeout),
        "{error:?}"
    );
    let frame = vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();
    assert!(!frame.jpeg.is_empty() && frame.found.is_empty());
    assert!(frame.problem.is_some());
}

#[test]
fn its_info_names_the_detector_and_lists_its_types() {
    let dir = tempfile::tempdir().unwrap();
    let url = detector(|asked| match (asked.method.as_str(), asked.path.as_str()) {
        ("GET", "/yolo/info") => Some((
            200,
            json!({"name": "YOLOv8 bottles", "classes": {"0": "bottle", "2": "can"}}),
        )),
        _ => Some((404, json!({}))),
    });
    let (vision, _job) = project(dir.path(), Some(&format!("{url}/yolo/")));
    let mut info = None;
    for _ in 0..200 {
        info = vision.detectors().detectors.first().cloned();
        if info.as_ref().is_some_and(|i| i.ready) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let info = info.unwrap();
    assert!(info.ready, "{info:?}");
    assert_eq!(info.url.as_deref(), Some(format!("{url}/yolo").as_str()));
    assert_eq!(info.name.as_deref(), Some("YOLOv8 bottles"));
    let classes: Vec<_> = info
        .classes
        .iter()
        .map(|c| (c.class, c.label.clone().unwrap()))
        .collect();
    assert_eq!(classes, [(0, "bottle".into()), (2, "can".into())]);
}

#[test]
fn one_detector_can_serve_several_jobs_it_knows_them_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let url = detector(detecting(|asked| match asked.query["job"].as_str() {
        "Detector" => vec![json!({"class": 0, "box": [140, 110, 160, 130]})],
        _ => Vec::new(),
    }));
    let (vision, job) = project(dir.path(), Some(&url));
    let other = vision
        .save_job(VisionJob {
            id: String::new(),
            name: "Other job".into(),
            ..job.clone()
        })
        .unwrap();
    assert_eq!(vision.detect(&job.name, None).unwrap().parts.len(), 1);
    assert!(vision.detect(&other.name, None).unwrap().parts.is_empty());
    assert_eq!(vision.state().external.detectors.len(), 2);
}

#[test]
fn a_job_finds_its_parts_one_way() {
    let dir = tempfile::tempdir().unwrap();
    let (vision, job) = project(dir.path(), Some("localhost:8765/"));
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
        ..Default::default()
    };
    assert!(vision.teach(&job.name, sample, None).is_err());
    // The project keeps the detector.
    // An address that is not one.
    let mut wrong = job.clone();
    if let Some(Detector::External(d)) = &mut wrong.detector {
        d.url = Some("https://gpu-pc:8000".into());
    }
    let error = vision.save_job(wrong).unwrap_err();
    assert!(error.message.contains("https"), "{}", error.message);
    // The address is kept written out in full, and the project keeps the detector.
    let Some(Detector::External(saved)) = &job.detector else {
        panic!("the job has its detector");
    };
    assert_eq!(saved.url.as_deref(), Some("http://localhost:8765"));
    let again = VisionService::new();
    again.open(dir.path());
    assert_eq!(again.job(&job.name).unwrap().detector, job.detector);
    assert_eq!(
        again.state().external.detectors[0].url.as_deref(),
        Some("http://localhost:8765")
    );
}

#[test]
fn a_late_info_answer_keeps_the_reason_a_picture_was_refused() {
    let dir = tempfile::tempdir().unwrap();
    let url = detector(|asked| match asked.path.as_str() {
        "/info" => {
            std::thread::sleep(Duration::from_millis(300));
            Some((200, json!({ "classes": ["part"] })))
        }
        _ => Some((500, json!({"error": "CUDA out of memory"}))),
    });
    let (vision, job) = project(dir.path(), Some(&url));
    // Starts asking `/info`; the picture is refused before it answers.
    vision.state();
    let error = vision.detect(&job.name, None).unwrap_err();
    assert!(
        error.message.contains("CUDA out of memory"),
        "{}",
        error.message
    );
    std::thread::sleep(Duration::from_millis(600));
    let info = &vision.state().external.detectors[0];
    assert!(
        info.problem
            .as_deref()
            .is_some_and(|p| p.contains("CUDA out of memory")),
        "{info:?}"
    );
}
