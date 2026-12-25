//! Picking from a bin: the parts on top of the practice pile are found where they lie, highest
//! first, never one that another lies on, and always with room for the tool; taking them one
//! after the other empties the bin. The depth camera is calibrated from points touched, and
//! reads depth picture files and a 3D camera's program (the Delta X 3D API).

use base64::Engine as _;
use deltax_contract::*;
use deltax_vision::bin::{self, DepthMap, Pile, PileBox};
use deltax_vision::{VisionService, BIN_PRACTICE_JOB, SIM_BIN_CAMERA};
use std::io::{Read, Write};
use std::net::TcpListener;

fn fold(degrees: f64) -> f64 {
    (degrees + 90.0).rem_euclid(180.0) - 90.0
}

/// The box a pick lands on, and how far from its top's middle, mm.
fn landed<'a>(boxes: &'a [PileBox], part: &FoundPart) -> Option<(&'a PileBox, f64)> {
    let (x, y) = (part.x.unwrap(), part.y.unwrap());
    boxes
        .iter()
        .map(|b| (b, (b.x - x).hypot(b.y - y)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The tool, as wide as the job's bin says, comes down on (x, y) without touching a wall.
fn clears_walls(pick: &BinPick, x: f64, y: f64) -> bool {
    let keep = pick.tool_radius + pick.clearance;
    let (s, c) = pick.angle.to_radians().sin_cos();
    let (dx, dy) = (x - pick.x, y - pick.y);
    let (a, b) = (dx * c + dy * s, -dx * s + dy * c);
    a.abs() <= pick.length / 2.0 - keep + 0.5 && b.abs() <= pick.width / 2.0 - keep + 0.5
}

#[test]
fn the_parts_on_top_are_found_where_they_lie_highest_first() {
    let vision = VisionService::new();
    let job = vision.practice_bin().unwrap();
    let pick = job.bin.clone().unwrap();
    let fit = pick
        .fit
        .clone()
        .expect("calibrated from the four points of the rim");
    assert!(fit.rms_mm < 0.01, "{}", fit.rms_mm);
    let pile = vision.practice_pile();
    assert_eq!(pile.boxes.len(), 14);
    let on_top = pile.uncovered();
    assert!(on_top.len() < pile.boxes.len(), "some boxes lie on others");
    let detection = vision.detect(BIN_PRACTICE_JOB, None).unwrap();
    assert!(!detection.parts.is_empty());
    let mut last = f64::INFINITY;
    for part in &detection.parts {
        let (b, off) = landed(&pile.boxes, part).unwrap();
        assert!(
            off < 1.0,
            "picked {off:.2} mm from the middle of a box: {part:#?}"
        );
        assert!(
            on_top.iter().any(|t| t == b),
            "a box another lies on was given: {part:#?}"
        );
        let z = part.z.unwrap();
        assert!((z - b.z).abs() < 0.5, "top at {z:.2}, is {:.2}", b.z);
        assert!(z <= last + 1e-9, "highest first");
        last = z;
        let turn = fold(part.angle_robot.unwrap() - b.angle);
        assert!(turn.abs() < 2.0, "turned {turn:.2}° off");
        assert!(clears_walls(&pick, part.x.unwrap(), part.y.unwrap()));
        assert!((part.length_mm.unwrap() - b.length).abs() < 2.5);
        assert!((part.width_mm.unwrap() - b.width).abs() < 2.5);
    }
    // Every box on top with room for the tool is found.
    let free = on_top
        .iter()
        .filter(|b| clears_walls(&pick, b.x, b.y))
        .count();
    assert_eq!(detection.parts.len(), free, "{:#?}", detection.parts);
    eprintln!(
        "{} on top of {}, {} given, {} left out (covered or out of reach)",
        on_top.len(),
        pile.boxes.len(),
        detection.parts.len(),
        detection.unclear
    );
}

#[test]
fn taking_the_highest_part_each_time_empties_the_bin() {
    let vision = VisionService::new();
    let job = vision.practice_bin().unwrap();
    let pick = job.bin.clone().unwrap();
    let count = vision.practice_pile().boxes.len();
    let mut worst: f64 = 0.0;
    let mut worst_z: f64 = 0.0;
    for n in 0..count {
        let pile = vision.practice_pile();
        let detection = vision.detect(BIN_PRACTICE_JOB, None).unwrap();
        let Some(part) = detection.parts.first() else {
            panic!("nothing to take after {n} of {count}: {:#?}", pile.boxes);
        };
        let (b, off) = landed(&pile.boxes, part).unwrap();
        assert!(pile.uncovered().contains(b), "box {n} had another on it");
        assert!(clears_walls(&pick, part.x.unwrap(), part.y.unwrap()));
        worst = worst.max(off);
        worst_z = worst_z.max((part.z.unwrap() - b.z).abs());
        let taken = vision
            .practice_bin_take(part.x.unwrap(), part.y.unwrap())
            .unwrap();
        assert_eq!(&taken, b);
    }
    assert!(vision.practice_pile().boxes.is_empty());
    let last = vision.detect(BIN_PRACTICE_JOB, None).unwrap();
    assert!(last.parts.is_empty(), "the bin is empty: {:#?}", last.parts);
    assert!(worst < 1.0 && worst_z < 0.5);
    eprintln!("{count} boxes taken, the worst {worst:.2} mm from a middle, {worst_z:.2} mm in Z");
}

#[test]
fn the_depth_camera_is_calibrated_from_the_points_touched() {
    let vision = VisionService::new();
    let mut job = vision.practice_bin().unwrap();
    let pile = vision.practice_pile();
    // Points touched by hand are off a little: the fit still finds the camera.
    let mut points = pile.touch_points();
    for (i, p) in points.iter_mut().enumerate() {
        p.robot[i % 3] += if i % 2 == 0 { 0.3 } else { -0.3 };
    }
    job.bin.as_mut().unwrap().points = points.clone();
    let saved = vision.save_job(job.clone()).unwrap();
    job.revision = saved.revision;
    let fit = saved.bin.unwrap().fit.unwrap();
    assert!(fit.rms_mm < 0.5, "{}", fit.rms_mm);
    for p in &points {
        let back = bin::to_robot(&fit, p.camera);
        let off = (0..3)
            .map(|k| (back[k] - p.robot[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!(off < 0.6, "{off}");
    }
    // A point seen on the picture: where the camera sees it.
    let p = points[0];
    let seen = vision.depth_point(BIN_PRACTICE_JOB, p.pixel).unwrap();
    let off = (0..3)
        .map(|k| (seen[k] - p.camera[k]).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!(off < 1.0, "seen {seen:?}, is {:?}", p.camera);
    // Two points: no fit; three in a line: refused.
    job.bin.as_mut().unwrap().points = points[..2].to_vec();
    let two = vision.save_job(job.clone()).unwrap();
    job.revision = two.revision;
    assert!(two.bin.unwrap().fit.is_none());
    let line: Vec<DepthPoint> = (0..3)
        .map(|i| DepthPoint {
            pixel: [0.0, 0.0],
            camera: [i as f64 * 40.0, 0.0, 400.0],
            robot: [i as f64 * 40.0, 0.0, -350.0],
        })
        .collect();
    job.bin.as_mut().unwrap().points = line;
    assert!(vision.save_job(job).is_err());
}

#[test]
fn a_depth_picture_file_reads_as_the_camera_took_it() {
    let pile = Pile::practice();
    let depth = pile.render();
    let png = depth.encode_png().unwrap();
    let back = DepthMap::decode_png(&png, pile.lens.clone()).unwrap();
    assert_eq!((back.width, back.height), (depth.width, depth.height));
    let unit = pile.lens.mm_per_unit as f32;
    assert!(depth
        .depth
        .iter()
        .zip(&back.depth)
        .all(|(a, b)| (a - b).abs() <= unit / 2.0 + 1e-3));

    // A job reading it finds the same parts as the practice camera.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bin.png");
    std::fs::write(&path, &png).unwrap();
    let vision = VisionService::new();
    let practice = vision.practice_bin().unwrap();
    let mut job = practice.clone();
    job.id = String::new();
    job.name = "From a file".to_string();
    job.camera = Some(format!("depth:{}", path.display()));
    // Without its lens the file cannot be read.
    assert!(vision.save_job(job.clone()).is_err());
    job.bin.as_mut().unwrap().lens = Some(pile.lens.clone());
    vision.save_job(job).unwrap();
    let from_file = vision.detect("From a file", None).unwrap();
    let from_camera = vision.detect(BIN_PRACTICE_JOB, None).unwrap();
    assert_eq!(from_file.parts.len(), from_camera.parts.len());
    // Parts at the same height may come in either order.
    for a in &from_file.parts {
        let nearest = from_camera
            .parts
            .iter()
            .map(|b| (a.x.unwrap() - b.x.unwrap()).hypot(a.y.unwrap() - b.y.unwrap()))
            .fold(f64::INFINITY, f64::min);
        assert!(nearest < 0.3, "{nearest}");
    }

    // An 8-bit picture is not a depth picture.
    let gray = image::GrayImage::new(4, 4);
    let mut eight = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageLuma8(gray)
        .write_to(&mut eight, image::ImageFormat::Png)
        .unwrap();
    assert!(DepthMap::decode_png(&eight.into_inner(), pile.lens.clone()).is_err());
}

#[test]
fn a_3d_cameras_program_answers_the_delta_x_3d_api() {
    let pile = Pile::practice();
    let depth = pile.render();
    let units: Vec<u8> = depth
        .depth
        .iter()
        .flat_map(|&d| ((d as f64 / pile.lens.mm_per_unit).round() as u16).to_le_bytes())
        .collect();
    let answer = serde_json::json!({
        "width": depth.width,
        "height": depth.height,
        "fx": pile.lens.fx,
        "fy": pile.lens.fy,
        "cx": pile.lens.cx,
        "cy": pile.lens.cy,
        "mmPerUnit": pile.lens.mm_per_unit,
        "depth": base64::engine::general_purpose::STANDARD.encode(&units),
    });
    let body = serde_json::to_vec(&answer).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            let asked = String::from_utf8_lossy(&head);
            let (status, body) = if asked.starts_with("GET /depth ") {
                (200, body.clone())
            } else {
                (404, b"{}".to_vec())
            };
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    let vision = VisionService::new();
    let mut job = vision.practice_bin().unwrap();
    job.id = String::new();
    job.name = "From a 3D camera".to_string();
    job.camera = Some(format!("3d:http://127.0.0.1:{port}"));
    vision.save_job(job).unwrap();
    let from_api = vision.detect("From a 3D camera", None).unwrap();
    let from_camera = vision.detect(BIN_PRACTICE_JOB, None).unwrap();
    assert_eq!(from_api.parts.len(), from_camera.parts.len());
    assert!(!from_api.parts.is_empty());

    // Nothing answering: a clear error, not a hang.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead = closed.local_addr().unwrap().port();
    drop(closed);
    let mut job = vision.job("From a 3D camera").unwrap();
    job.camera = Some(format!("3d:http://127.0.0.1:{dead}"));
    vision.save_job(job).unwrap();
    let error = vision.detect("From a 3D camera", None).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotConnected, "{}", error.message);
}

#[test]
fn a_bin_job_needs_a_depth_camera_and_parts_by_their_top() {
    let vision = VisionService::new();
    let job = vision.practice_bin().unwrap();
    let mut wrong = job.clone();
    wrong.camera = Some("sim".to_string());
    assert!(vision.save_job(wrong).is_err());
    let mut wrong = job.clone();
    wrong.parts[0].size_mm = None;
    assert!(vision.save_job(wrong).is_err());
    let mut wrong = job.clone();
    wrong.bin.as_mut().unwrap().top_z = -500.0;
    assert!(vision.save_job(wrong).is_err());
    let mut wrong = job.clone();
    wrong.parts[0].finder = Finder::Brightness {
        brighter: true,
        threshold: 0.5,
    };
    assert!(vision.save_job(wrong).is_err());
    // A Top part in a job without a bin is refused too.
    let mut wrong = job.clone();
    wrong.bin = None;
    wrong.camera = Some(SIM_BIN_CAMERA.to_string());
    assert!(vision.save_job(wrong).is_err());
    // Teaching by drawing a box does not apply.
    let sample = TeachBox {
        x: 10.0,
        y: 10.0,
        width: 50.0,
        height: 50.0,
        ..Default::default()
    };
    assert!(vision.teach(BIN_PRACTICE_JOB, sample, None).is_err());
    // The panel sees the depth picture and the parts on it.
    let frame = vision
        .frame(BIN_PRACTICE_JOB, FrameOptions::default(), None)
        .unwrap();
    assert!(frame.calibrated);
    assert!(frame.found.iter().any(|f| f.unclear.is_none()));
    assert!(frame
        .found
        .iter()
        .all(|f| f.u >= 0.0 && f.u < frame.width as f64));
}
