//! The small pictures of the practice scenes that the Vision panel shows before a job
//! exists (`src/panels/vision/practice/*.jpg`): each one the core's own practice camera,
//! taken from the ready-made job the card makes.
//!
//! `UPDATE_FIXTURES=1 cargo test -p deltax-core --test practice_pictures` writes them again;
//! without it the test checks that every card has its picture.

use base64::Engine as _;
use deltax_core::*;
use std::path::PathBuf;

/// The width the pictures are kept at: twice what a card shows, for sharp screens.
const WIDTH: u32 = 320;
/// How long the practice belt runs before its picture: long enough to fill the picture.
const BELT_RUN_S: u64 = 20;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src/panels/vision/practice")
}

#[tokio::test(start_paused = true)]
async fn every_practice_card_has_a_picture_of_its_scene() {
    let names = [
        "table", "belt", "bin", "wide", "checks", "codes", "text", "shiny", "kinds",
    ];
    if std::env::var_os("UPDATE_FIXTURES").is_none() {
        for name in names {
            let path = folder().join(format!("{name}.jpg"));
            assert!(path.exists(), "{} is missing", path.display());
        }
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts");
    let origin = || CommandOrigin::Manual;
    std::fs::create_dir_all(folder()).expect("folder");
    for name in names {
        let job = match name {
            "table" => engine.vision_practice(false, origin()),
            "belt" => engine.vision_practice(true, origin()),
            "bin" => engine.vision_practice_bin(origin()),
            "wide" => engine.vision_practice_wide(origin()),
            "checks" => engine.vision_practice_checks(origin()),
            "codes" => engine.vision_practice_codes(origin()),
            "text" => engine.vision_practice_text(origin()),
            "shiny" => engine.vision_practice_shiny(origin()),
            "kinds" => engine.vision_practice_kinds(origin()),
            _ => unreachable!(),
        }
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        if name == "belt" {
            // The belt starts empty: let it bring its parts under the camera.
            tokio::time::sleep(std::time::Duration::from_secs(BELT_RUN_S)).await;
        }
        let frame = engine
            .vision_frame(
                &job.id,
                FrameOptions {
                    detect: false,
                    image: true,
                    max_width: Some(WIDTH),
                    camera: None,
                },
            )
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let jpeg = base64::engine::general_purpose::STANDARD
            .decode(&frame.jpeg)
            .expect("a JPEG");
        std::fs::write(folder().join(format!("{name}.jpg")), jpeg).expect("written");
    }
    engine.shutdown().await;
}
