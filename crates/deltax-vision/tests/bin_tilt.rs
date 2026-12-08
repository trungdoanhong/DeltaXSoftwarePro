//! Tilted parts in a bin and real 3D cameras: the top of each part on a pile where boxes lean
//! on others is measured as a plane (how far it is tilted, which way it faces), a part tilted
//! more than the tool takes is not given, and the bridge program for 3D cameras serves a depth
//! file the app reads as its own.

use deltax_contract::*;
use deltax_vision::bin::{Pile, PileBox};
use deltax_vision::{VisionService, BIN_PRACTICE_JOB};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

/// The most the practice tool takes, degrees.
const MOST: f64 = 30.0;

fn turned(a: f64, b: f64) -> f64 {
    ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
}

/// A job on a depth picture file of `pile`, as the bin practice has it, its tool taking
/// tilts up to `MOST`.
fn job_on(vision: &VisionService, pile: &Pile, dir: &std::path::Path, name: &str) -> VisionJob {
    let path = dir.join(format!("{name}.png"));
    std::fs::write(&path, pile.render().encode_png().unwrap()).unwrap();
    let mut job = vision.practice_bin().unwrap();
    job.id = String::new();
    job.name = name.to_string();
    job.camera = Some(format!("depth:{}", path.display()));
    let bin = job.bin.as_mut().unwrap();
    bin.lens = Some(pile.lens.clone());
    bin.max_tilt = Some(MOST);
    vision.save_job(job).unwrap()
}

#[test]
fn a_tilted_top_is_measured_as_a_plane_and_too_steep_a_part_is_not_given() {
    let pile = Pile::tilted();
    let tilted: Vec<&PileBox> = pile.boxes.iter().filter(|b| b.tilt > 1.0).collect();
    assert!(tilted.len() >= 4, "{tilted:#?}");
    assert!(tilted.iter().any(|b| b.tilt > MOST) && tilted.iter().any(|b| b.tilt < MOST));
    let on_top = pile.uncovered();
    let vision = VisionService::new();
    let dir = tempfile::tempdir().unwrap();
    let job = job_on(&vision, &pile, dir.path(), "Tilted");
    let frame = vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();
    let (mut worst_tilt, mut worst_lean, mut worst_z, mut worst_off) = (0f64, 0f64, 0f64, 0f64);
    let mut steep = 0;
    for part in frame
        .found
        .iter()
        .filter(|p| p.unclear != Some(Unclear::Covered))
    {
        let (x, y) = (part.x.unwrap(), part.y.unwrap());
        let b = on_top
            .iter()
            .min_by(|a, b| {
                (a.x - x)
                    .hypot(a.y - y)
                    .total_cmp(&(b.x - x).hypot(b.y - y))
            })
            .unwrap();
        let off = (b.x - x).hypot(b.y - y);
        let tilt = part.tilt.unwrap();
        worst_off = worst_off.max(off);
        worst_tilt = worst_tilt.max((tilt - b.tilt).abs());
        worst_z = worst_z.max((part.z.unwrap() - b.z).abs());
        if b.tilt > 1.0 {
            worst_lean = worst_lean.max(turned(part.lean.unwrap(), b.lean()));
        }
        assert!(off < 1.5, "{off:.2} mm off {b:?}: {part:#?}");
        assert!(
            (tilt - b.tilt).abs() < 1.0,
            "tilt {tilt:.2}°, is {:.2}°",
            b.tilt
        );
        assert!(
            (part.length_mm.unwrap() - b.length).abs() < 2.5,
            "{part:#?}"
        );
        assert!((part.width_mm.unwrap() - b.width).abs() < 2.5, "{part:#?}");
        if tilt > MOST {
            steep += 1;
            assert_eq!(part.unclear, Some(Unclear::Tilted), "{part:#?}");
        }
    }
    assert!(steep >= 1, "no part on top tilted beyond the tool");
    println!(
        "{} tilted of {} boxes; found on top: tilt within {worst_tilt:.2}°, facing within {worst_lean:.1}°, top within {worst_z:.2} mm, middle within {worst_off:.2} mm; {steep} too steep",
        tilted.len(),
        pile.boxes.len(),
    );
    // What a program gets: never a part tilted beyond the tool.
    let detection = vision.detect(&job.name, None).unwrap();
    assert!(!detection.parts.is_empty());
    assert!(detection
        .parts
        .iter()
        .all(|p| p.unclear.is_none() && p.tilt.unwrap() <= MOST));
    assert!(detection.parts.iter().any(|p| p.tilt.unwrap() > 1.0));
    // The flat practice bin: every top level.
    let flat = vision.frame_found(BIN_PRACTICE_JOB);
    assert!(flat.iter().all(|p| p.tilt.unwrap() < 1.0), "{flat:#?}");
}

trait Found {
    fn frame_found(&self, job: &str) -> Vec<FoundPart>;
}

impl Found for VisionService {
    fn frame_found(&self, job: &str) -> Vec<FoundPart> {
        self.frame(job, FrameOptions::default(), None)
            .unwrap()
            .found
    }
}

/// A program started by the test, stopped when the test ends (passed or not).
struct Running(std::process::Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A Python 3 to run the bridge with, when this computer has one.
fn python() -> Option<&'static str> {
    ["python3", "python"].into_iter().find(|p| {
        Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains(" 3."))
    })
}

#[test]
fn the_bridge_serves_a_depth_file_the_app_reads_as_its_own() {
    let Some(python) = python() else {
        eprintln!("no Python 3 here: the bridge is not tried");
        return;
    };
    let pile = Pile::tilted();
    let vision = VisionService::new();
    let dir = tempfile::tempdir().unwrap();
    let file = job_on(&vision, &pile, dir.path(), "From the file");
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/depth/deltax_depth_bridge.py"
    );
    let l = &pile.lens;
    let mut bridge = Running(
        Command::new(python)
            .arg(script)
            .arg("--file")
            .arg(dir.path().join("From the file.png"))
            .args(["--fx", &l.fx.to_string(), "--fy", &l.fy.to_string()])
            .args(["--cx", &l.cx.to_string(), "--cy", &l.cy.to_string()])
            .args(["--mm-per-unit", &l.mm_per_unit.to_string(), "--port", "0"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    // "... answers the Delta X 3D API at http://127.0.0.1:<port>"
    let mut line = String::new();
    BufReader::new(bridge.0.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let address = line
        .split_whitespace()
        .last()
        .filter(|a| a.starts_with("http://"))
        .unwrap_or_else(|| panic!("the bridge said: {line}"))
        .to_string();
    let mut job = file.clone();
    job.id = String::new();
    job.name = "From the bridge".to_string();
    job.camera = Some(format!("3d:{address}"));
    job.bin.as_mut().unwrap().lens = None;
    vision.save_job(job).unwrap();
    let from_bridge = vision.frame_found("From the bridge");
    let from_file = vision.frame_found("From the file");
    drop(bridge);
    assert!(!from_file.is_empty());
    assert_eq!(from_bridge.len(), from_file.len());
    for (a, b) in from_bridge.iter().zip(&from_file) {
        assert_eq!(a.unclear, b.unclear);
        assert!((a.x.unwrap() - b.x.unwrap()).abs() < 1e-6);
        assert!((a.z.unwrap() - b.z.unwrap()).abs() < 1e-6);
        assert_eq!(a.tilt, b.tilt);
    }
    println!(
        "the bridge ({python}) served the file: {} parts, as read from the file",
        from_bridge.len()
    );
}
