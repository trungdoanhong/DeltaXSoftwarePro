//! The whole road of Delta X Learn with a real YOLO, through the plugin's own calls: pictures
//! of the practice belt with the parts Vision's own finder saw on them (`vision.found`, the
//! boxes the page proposes and a person takes), the dataset sent to the plugin's helper,
//! training there, the model kept in the project and loaded as the one Vision uses, the job
//! set to the plugin's finder (`vision.useFinder`), and Vision finding the parts with it.
//!
//! Slow and needs a Python with Ultralytics and the built plugin:
//!
//!   npm run plugins
//!   DELTAX_YOLO_PYTHON=~/.deltax/yolo/bin/python DELTAX_YOLO_BASE=~/models/yolo26n.pt \
//!     cargo test -p deltax-core --test plugin_learn -- --ignored --nocapture
//!
//! DELTAX_YOLO_BASE is the model training starts from; without it Ultralytics downloads
//! yolo26n.pt (into the helper's own folder).
//!
//! DELTAX_LEARN_KEEP=<folder> keeps a copy of the helper's data (the dataset, the models,
//! the pictures Vision was not sure about) to look at after the run.

#![cfg(unix)]

use deltax_core::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LEARN: &str = "com.deltaxrobot.learn";
const PICTURES: usize = 80;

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

/// A part Vision saw, as a straight YOLO box (`class cx cy w h`, shares of the picture).
fn yolo_line(class: usize, part: &Value, width: f64, height: f64) -> String {
    let (cx, cy) = (part["cx"].as_f64().unwrap(), part["cy"].as_f64().unwrap());
    let length = part["length"].as_f64().unwrap();
    let (w, h) = match part["angle"].as_f64() {
        // Counter-clockwise on screen; the box around the turned part.
        Some(angle) => {
            let side = part["width"].as_f64().unwrap();
            let (s, c) = angle.to_radians().sin_cos();
            (
                length * c.abs() + side * s.abs(),
                length * s.abs() + side * c.abs(),
            )
        }
        None => (length, length),
    };
    let share = |v: f64, of: f64| (v / of).clamp(0.0, 1.0);
    format!(
        "{class} {:.6} {:.6} {:.6} {:.6}",
        share(cx, width),
        share(cy, height),
        share(w, width),
        share(h, height)
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "slow; needs DELTAX_YOLO_PYTHON (a Python with Ultralytics) and npm run plugins"]
async fn learn_the_practice_parts_and_find_them_with_the_model() {
    assert!(
        std::env::var("DELTAX_YOLO_PYTHON").is_ok(),
        "DELTAX_YOLO_PYTHON: the helper runs again with it"
    );
    let manual = || CommandOrigin::Manual;
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .unwrap();
    engine.start_demo(None, manual()).await.unwrap();
    // The practice belt: its parts move on, so each picture is another one.
    let job = engine.vision_practice(true, manual()).unwrap();
    // A helper from a file: developer mode.
    engine.plugin_set_developer_mode(true, manual()).unwrap();
    engine
        .plugin_install(&built("learn").to_string_lossy(), manual())
        .unwrap();
    let call = |method: &'static str, params: Value| {
        let engine = engine.clone();
        async move {
            engine
                .plugin_call(LEARN, method, params, CommandOrigin::Manual)
                .await
        }
    };
    let helper = |path: String, more: Value| {
        let mut params = json!({ "path": path });
        if let (Value::Object(p), Value::Object(more)) = (&mut params, more) {
            p.extend(more);
        }
        call("helper.fetch", params)
    };
    let helper_json = |path: String, more: Value| {
        let answer = helper(path.clone(), more);
        async move {
            let answer = answer.await.unwrap();
            assert_eq!(answer["status"], json!(200), "{path}: {answer}");
            serde_json::from_str::<Value>(answer["text"].as_str().unwrap_or("null")).unwrap()
        }
    };

    // The helper answers, with Ultralytics.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(90);
    loop {
        match helper("/state".into(), json!({})).await {
            Ok(answer) if answer["status"] == json!(200) => {
                let state: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
                assert!(state["ultralytics"].is_string(), "{state}");
                break;
            }
            other => {
                assert!(tokio::time::Instant::now() < deadline, "helper: {other:?}");
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
    }

    // 1. Pictures with Vision's boxes, while the belt moves the parts on; to the helper.
    helper_json("/dataset/reset".into(), json!({ "method": "POST" })).await;
    let mut classes: Vec<String> = Vec::new();
    let mut boxes = 0;
    for n in 1..=PICTURES {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let seen = call("vision.found", json!({ "job": job.id }))
            .await
            .unwrap();
        let (width, height) = (
            seen["width"].as_f64().unwrap(),
            seen["height"].as_f64().unwrap(),
        );
        let mut lines = Vec::new();
        for part in seen["parts"].as_array().unwrap() {
            let name = part["name"].as_str().unwrap().to_string();
            let class = match classes.iter().position(|c| *c == name) {
                Some(class) => class,
                None => {
                    classes.push(name);
                    classes.len() - 1
                }
            };
            lines.push(yolo_line(class, part, width, height));
        }
        boxes += lines.len();
        let part = if n % 5 == 0 { "val" } else { "train" };
        helper_json(
            format!("/dataset/file?path=images/{part}/{n:04}.jpg"),
            json!({ "method": "PUT", "base64": seen["jpeg"] }),
        )
        .await;
        helper_json(
            format!("/dataset/file?path=labels/{part}/{n:04}.txt"),
            json!({ "method": "PUT", "text": lines.join("\n") + "\n" }),
        )
        .await;
    }
    assert!(boxes >= PICTURES, "boxes {boxes}");
    let names: String = classes
        .iter()
        .enumerate()
        .map(|(i, c)| format!("  {i}: {}\n", serde_json::to_string(c).unwrap()))
        .collect();
    helper_json(
        "/dataset/file?path=data.yaml".into(),
        json!({ "method": "PUT", "text": format!("path: .\ntrain: images/train\nval: images/val\nnames:\n{names}") }),
    )
    .await;

    // 2. Training in the helper.
    helper_json(
        "/train?device=auto".into(),
        json!({ "method": "POST", "text": json!({ "epochs": 60, "imgsz": 640, "size": "n", "kind": "box" }).to_string(),
                "headers": { "Content-Type": "application/json" } }),
    )
    .await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(900);
    let result = loop {
        let state = helper_json("/state".into(), json!({})).await;
        let training = &state["training"];
        if training["state"] == json!("done") {
            break training["result"].clone();
        }
        assert_ne!(training["state"], json!("failed"), "{training}");
        assert!(
            tokio::time::Instant::now() < deadline,
            "training took too long"
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
    };
    eprintln!("trained: {result}");
    assert_eq!(result["classes"], json!(classes));
    assert!(result["epochs"].as_u64().unwrap() <= 60, "{result}");
    // The confidence the job keeps: the best balance on the pictures kept apart (a young
    // model is right well below the usual 0.5).
    let threshold = result["threshold"].as_f64().expect("a threshold");
    assert!((0.05..=0.9).contains(&threshold), "{result}");

    // 3. Kept in the project as v1, and loaded as the model Vision uses.
    let kept = helper(
        "/train/model".into(),
        json!({ "saveTo": "models/v1.pt", "timeoutMs": 120000 }),
    )
    .await
    .unwrap();
    assert!(kept["size"].as_u64().unwrap() > 100_000, "{kept}");
    let active = helper_json(
        "/model?slot=active&version=v1".into(),
        json!({ "method": "POST", "file": "models/v1.pt", "timeoutMs": 120000 }),
    )
    .await;
    assert_eq!(active["classes"], json!(classes));

    // 4. A second job on the same camera, set to the plugin's finder; the first keeps the
    //    colour finder to compare with.
    let mut by_model = job.clone();
    by_model.id = String::new();
    by_model.name = "Practice by Learn".into();
    let by_model = engine.vision_save_job(by_model, manual()).unwrap();
    let set = call(
        "vision.useFinder",
        json!({ "job": by_model.id, "classes": classes, "minConfidence": threshold }),
    )
    .await
    .unwrap();
    assert_eq!(
        set["parts"].as_array().unwrap().len(),
        classes.len(),
        "{set}"
    );

    // 5. Vision finds the parts with the model about as the colour finder does.
    let options = || FrameOptions {
        detect: true,
        image: false,
        max_width: None,
        camera: None,
    };
    let (mut found_total, mut expected_total) = (0, 0);
    for _ in 0..5 {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let by_colour = engine.vision_frame(&job.id, options()).await.unwrap();
        let found = engine.vision_frame(&by_model.id, options()).await.unwrap();
        assert!(found.problem.is_none(), "{:?}", found.problem);
        eprintln!(
            "colour finder {} parts, the model {} parts ({} left out)",
            by_colour.found.len(),
            found.found.len(),
            found.ignored.len()
        );
        for left in &found.ignored {
            eprintln!(
                "  left out: {:?} class {} at {:.2} ({:.0}, {:.0}) px",
                left.why, left.class, left.confidence, left.u, left.v
            );
        }
        assert!(found.found.iter().all(|p| p.x.is_some()), "in robot mm");
        found_total += found.found.len();
        expected_total += by_colour.found.len();
    }
    if let Ok(keep) = std::env::var("DELTAX_LEARN_KEEP") {
        let _ = std::process::Command::new("cp")
            .arg("-R")
            .arg(dir.path().join("data").join("plugin-data").join(LEARN))
            .arg(keep)
            .status();
    }
    assert!(
        found_total * 10 >= expected_total * 8 && found_total <= expected_total + 5,
        "the model found {found_total} parts where the colour finder found {expected_total}"
    );
    engine.shutdown().await;
}
