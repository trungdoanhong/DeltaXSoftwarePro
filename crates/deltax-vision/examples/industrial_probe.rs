//! Look for industrial cameras the way the app does, open the first one (or the one named)
//! and save one picture. For checking a camera on a new computer:
//!
//! ```bash
//! cargo run -p deltax-vision --example industrial_probe                  # list, open the first
//! cargo run -p deltax-vision --example industrial_probe -- gige:K12345 out.png
//! cargo run -p deltax-vision --example industrial_probe -- gige:K12345 out.jpg 20000 6
//! ```
//!
//! The last two values, both optional, are the exposure in microseconds and the gain.

use deltax_contract::{CameraKind, CameraSettings, FrameOptions, VisionJob};
use deltax_vision::VisionService;

fn main() {
    let mut args = std::env::args().skip(1);
    let wanted = args.next();
    let out = args.next().unwrap_or_else(|| "industrial-probe.jpg".into());
    let exposure_us = args
        .next()
        .map(|v| v.parse().expect("exposure in microseconds"));
    let gain = args.next().map(|v| v.parse().expect("a gain"));
    // A fresh project each run: a job saved by an earlier run would clash with this one.
    let dir = std::env::temp_dir().join(format!("deltax-industrial-probe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary project");
    let vision = VisionService::new();
    vision.open(&dir);
    let state = vision.find_cameras();
    let industrial: Vec<_> = state
        .cameras
        .iter()
        .filter(|c| c.kind == CameraKind::Industrial)
        .collect();
    if industrial.is_empty() {
        println!("No industrial camera answered.");
        return;
    }
    for c in &industrial {
        println!(
            "{}  {}  address {}{}",
            c.id,
            c.name,
            c.address.as_deref().unwrap_or("?"),
            c.off_network
                .as_deref()
                .map(|n| format!("  (outside this computer's network {n})"))
                .unwrap_or_default()
        );
    }
    let camera = match wanted {
        Some(id) => id,
        None => industrial[0].id.clone(),
    };
    if exposure_us.is_some() || gain.is_some() {
        vision
            .set_camera_settings(CameraSettings {
                camera: camera.clone(),
                exposure_us,
                gain,
                hdr: false,
                sim_place: None,
                sim_parts: None,
                sim_speed: None,
            })
            .expect("the settings are saved");
        println!("exposure {exposure_us:?} us, gain {gain:?}");
    }
    let job = vision
        .save_job(VisionJob {
            name: "Probe".into(),
            camera: Some(camera.clone()),
            ..VisionJob::default()
        })
        .expect("a job");
    for n in 1..=3 {
        let started = std::time::Instant::now();
        match vision.frame(
            &job.id,
            FrameOptions {
                detect: false,
                image: true,
                ..FrameOptions::default()
            },
            None,
        ) {
            Ok(frame) => {
                println!(
                    "picture {n}: {} x {} in {} ms, sharpness {:.0}, burnt-out {:.1} %",
                    frame.width,
                    frame.height,
                    started.elapsed().as_millis(),
                    frame.sharpness,
                    frame.clipped
                );
                if n == 3 {
                    use base64::Engine;
                    let jpeg = base64::engine::general_purpose::STANDARD
                        .decode(frame.jpeg)
                        .expect("a JPEG");
                    std::fs::write(&out, jpeg).expect("the picture is saved");
                    println!("saved {out}");
                }
            }
            Err(e) => {
                println!("picture {n} failed: {:?}: {}", e.code, e.message);
                return;
            }
        }
    }
}
