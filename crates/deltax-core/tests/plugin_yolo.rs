//! The whole road of stages 24 and 26 with a real YOLO: Delta X Label takes pictures of the
//! practice camera through its calls, a script boxes the parts (standing in for the person),
//! the plugin sends the dataset to `trainer.py` over its network address, the model comes
//! back, Delta X YOLO Finder's helper loads it, and Vision finds the parts with it.
//!
//! Slow and needs a Python with Ultralytics and the built plugins:
//!
//!   npm run plugins
//!   DELTAX_YOLO_PYTHON=~/.deltax/yolo/bin/python DELTAX_YOLO_BASE=~/models/yolov8n.pt \
//!     cargo test -p deltax-core --test plugin_yolo -- --ignored --nocapture
//!
//! DELTAX_YOLO_BASE is the model training starts from; without it Ultralytics downloads
//! yolov8n.pt (into the test's own folder).

#![cfg(unix)]

use base64::Engine as _;
use deltax_core::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LABEL: &str = "com.deltaxrobot.label";
const FINDER: &str = "com.deltaxrobot.yolo-finder";
const PICTURES: usize = 80;

/// Boxes the coloured parts of each picture, as a person would in Delta X Label.
const BOX_THEM: &str = r#"
import sys, cv2, glob, os
images, labels = sys.argv[1], sys.argv[2]
os.makedirs(labels, exist_ok=True)
total = 0
for path in sorted(glob.glob(os.path.join(images, "*.jpg"))):
    picture = cv2.imread(path)
    h, w = picture.shape[:2]
    hsv = cv2.cvtColor(picture, cv2.COLOR_BGR2HSV)
    mask = cv2.inRange(hsv, (0, 90, 70), (180, 255, 255))
    mask = cv2.morphologyEx(mask, cv2.MORPH_OPEN, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (5, 5)))
    count, _, stats, _ = cv2.connectedComponentsWithStats(mask)
    lines = []
    for x, y, bw, bh, area in stats[1:]:
        if area < 150:
            continue
        lines.append("0 %.6f %.6f %.6f %.6f" % ((x + bw / 2) / w, (y + bh / 2) / h, bw / w, bh / h))
    total += len(lines)
    stem = os.path.splitext(os.path.basename(path))[0]
    open(os.path.join(labels, stem + ".txt"), "w").write("\n".join(lines) + "\n")
print(total)
"#;

fn built(folder: &str) -> PathBuf {
    let dist = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins")
        .join(folder)
        .join("dist");
    std::fs::read_dir(&dist)
        .unwrap_or_else(|_| panic!("{} missing: run npm run plugins", dist.display()))
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == PLUGIN_FILE_EXTENSION))
        .expect("a built plugin")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "slow; needs DELTAX_YOLO_PYTHON (a Python with Ultralytics) and npm run plugins"]
async fn label_train_and_find_the_practice_parts_with_yolo() {
    let python = std::env::var("DELTAX_YOLO_PYTHON").expect("DELTAX_YOLO_PYTHON");
    let manual = || CommandOrigin::Manual;
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .unwrap();
    engine.start_demo(None, manual()).await.unwrap();
    // The practice belt: its parts move on, so each picture is another one.
    let job = engine.vision_practice(true, manual()).unwrap();
    engine
        .plugin_install(&built("labeler").to_string_lossy(), manual())
        .unwrap();
    let call = |id: &'static str, method: &'static str, params: Value| {
        let engine = engine.clone();
        async move {
            engine
                .plugin_call(id, method, params, CommandOrigin::Manual)
                .await
        }
    };

    // 1. Pictures, through the labeler's calls, while the belt moves the parts on.
    for n in 1..=PICTURES {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let shot = call(LABEL, "vision.picture", json!({ "job": job.id }))
            .await
            .unwrap();
        let path = format!("dataset/images/train/{n:04}.jpg");
        call(
            LABEL,
            "files.write",
            json!({ "path": path, "base64": shot["jpeg"] }),
        )
        .await
        .unwrap();
    }
    let folder = Path::new(&engine.project_info().path)
        .join("plugins")
        .join(LABEL)
        .join("dataset");

    // 2. The boxes (a script for the person), and data.yaml as the labeler writes it.
    let boxed = std::process::Command::new(&python)
        .args(["-c", BOX_THEM])
        .arg(folder.join("images/train"))
        .arg(folder.join("labels/train"))
        .output()
        .unwrap();
    assert!(
        boxed.status.success(),
        "{}",
        String::from_utf8_lossy(&boxed.stderr)
    );
    let boxes: usize = String::from_utf8_lossy(&boxed.stdout)
        .trim()
        .parse()
        .unwrap();
    assert!(boxes >= PICTURES, "boxes {boxes}");
    std::fs::write(
        folder.join("data.yaml"),
        "path: .\ntrain: images/train\nval: images/train\nnames:\n  0: \"part\"\n",
    )
    .unwrap();

    // 3. To the training computer, through the plugin's network address.
    let work = dir.path().join("trainer");
    let trainer_script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/labeler/trainer/trainer.py");
    /// Ends the trainer, also when the test fails.
    struct Running(std::process::Child);
    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    std::fs::create_dir_all(&work).unwrap();
    let base_model = std::env::var("DELTAX_YOLO_BASE").unwrap_or_else(|_| "yolov8n.pt".into());
    let trainer = std::process::Command::new(&python)
        .arg(&trainer_script)
        .args([
            "--imgsz",
            "320",
            "--device",
            "cpu",
            "--model",
            &base_model,
            "--work",
        ])
        .arg(&work)
        .current_dir(&work)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let trainer = Running(trainer);
    let base = "http://127.0.0.1:8855";
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while call(
        LABEL,
        "net.fetch",
        json!({ "url": format!("{base}/status") }),
    )
    .await
    .is_err()
    {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the trainer never answered"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let mut files = Vec::new();
    for sub in ["images/train", "labels/train"] {
        for entry in std::fs::read_dir(folder.join(sub)).unwrap().flatten() {
            files.push(format!("{sub}/{}", entry.file_name().to_string_lossy()));
        }
    }
    files.push("data.yaml".into());
    for path in &files {
        let sent = call(
            LABEL,
            "net.fetch",
            json!({ "url": format!("{base}/files?path={path}"), "method": "PUT", "file": format!("dataset/{path}") }),
        )
        .await
        .unwrap();
        assert_eq!(sent["status"], json!(200), "{sent}");
    }
    call(
        LABEL,
        "net.fetch",
        json!({ "url": format!("{base}/train?epochs=40"), "method": "POST" }),
    )
    .await
    .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(900);
    loop {
        let status = call(
            LABEL,
            "net.fetch",
            json!({ "url": format!("{base}/status") }),
        )
        .await
        .unwrap();
        let status: Value = serde_json::from_str(status["text"].as_str().unwrap()).unwrap();
        if status["state"] == json!("done") {
            break;
        }
        assert_ne!(status["state"], json!("failed"), "{status}");
        assert!(
            tokio::time::Instant::now() < deadline,
            "training took too long"
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    let model = call(
        LABEL,
        "net.fetch",
        json!({ "url": format!("{base}/model"), "saveTo": "models/best.pt", "timeoutMs": 120000 }),
    )
    .await
    .unwrap();
    assert!(model["size"].as_u64().unwrap() > 100_000, "{model}");
    drop(trainer);
    let best = std::fs::read(folder.parent().unwrap().join("models/best.pt")).unwrap();

    // 4. The finder plugin, from a file: developer mode. Its helper loads the model.
    engine.plugin_set_developer_mode(true, manual()).unwrap();
    engine
        .plugin_install(&built("yolo-finder").to_string_lossy(), manual())
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        match call(FINDER, "helper.fetch", json!({ "path": "/state" })).await {
            Ok(answer) if answer["status"] == json!(200) => break,
            other => {
                assert!(tokio::time::Instant::now() < deadline, "helper: {other:?}");
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
    }
    let loaded = call(
        FINDER,
        "helper.fetch",
        json!({
            "path": "/model?name=best.pt", "method": "POST",
            "base64": base64::engine::general_purpose::STANDARD.encode(&best), "timeoutMs": 120000
        }),
    )
    .await
    .unwrap();
    assert_eq!(loaded["status"], json!(200), "{loaded}");

    // 5. Vision, with the app's colour finder and then with the plugin's: the same parts.
    let options = || FrameOptions {
        detect: true,
        image: false,
        max_width: None,
    };
    let mut by_yolo = job.clone();
    by_yolo.id = String::new();
    by_yolo.name = "Practice by YOLO".into();
    by_yolo.parts.truncate(1);
    by_yolo.parts[0].finder = Finder::External { class: 0 };
    by_yolo.detector = Some(Detector::External(ExternalDetector {
        plugin: Some(FINDER.into()),
        timeout_ms: 5000,
        min_confidence: 0.35,
        ..Default::default()
    }));
    let by_yolo = engine.vision_save_job(by_yolo, manual()).unwrap();
    let mut found_total = 0;
    let mut expected_total = 0;
    for _ in 0..5 {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let by_colour = engine.vision_frame(&job.id, options()).await.unwrap();
        let found = engine.vision_frame(&by_yolo.id, options()).await.unwrap();
        assert!(found.problem.is_none(), "{:?}", found.problem);
        eprintln!(
            "colour finder {} parts, YOLO {} parts ({} left out)",
            by_colour.found.len(),
            found.found.len(),
            found.ignored.len()
        );
        for left in &found.ignored {
            eprintln!(
                "  left out: {:?} at ({:.0}, {:.0}) px",
                left.why, left.u, left.v
            );
        }

        assert!(found.found.iter().all(|p| p.x.is_some()), "in robot mm");
        found_total += found.found.len();
        expected_total += by_colour.found.len();
    }
    assert!(
        found_total * 10 >= expected_total * 8 && found_total <= expected_total + 5,
        "YOLO found {found_total} parts where the colour finder found {expected_total}"
    );
    engine.shutdown().await;
}
