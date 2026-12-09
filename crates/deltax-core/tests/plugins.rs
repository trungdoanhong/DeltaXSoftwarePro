//! Plugins through the real `Engine`: what a plugin page may ask for, and what it is
//! refused, with a simulated robot in the project.

use deltax_core::*;
use serde_json::{json, Value};
use std::sync::Arc;

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

fn plugin_file(id: &str, permissions: &[&str]) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "format": PLUGIN_FILE_FORMAT,
        "manifest": {
            "id": id,
            "version": "1.0.0",
            "sdk": PLUGIN_SDK,
            "name": { "en": "Pen", "vi": "Bút" },
            "description": { "en": "Draws with a pen." },
            "author": "Tests",
            "namespace": "Pen",
            "permissions": permissions,
        },
        "page": "<!doctype html><title>pen</title>",
    }))
    .unwrap()
}

struct Bench {
    engine: Arc<Engine>,
    dir: tempfile::TempDir,
}

impl Bench {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
            .await
            .unwrap();
        Self { engine, dir }
    }

    fn install(&self, id: &str, permissions: &[&str]) -> PluginInfo {
        let path = self
            .dir
            .path()
            .join(format!("{id}.{PLUGIN_FILE_EXTENSION}"));
        std::fs::write(&path, plugin_file(id, permissions)).unwrap();
        self.engine
            .plugin_install(&path.to_string_lossy(), manual())
            .unwrap()
    }

    async fn call(&self, id: &str, method: &str, params: Value) -> Result<Value> {
        self.engine.plugin_call(id, method, params, manual()).await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_plugin_gets_only_what_it_was_given() {
    let bench = Bench::new().await;
    let robot = bench.engine.start_demo(None, manual()).await.unwrap();
    bench
        .engine
        .set_var(
            "Corner",
            VarValue::Point3(Point3 {
                x: 10.0,
                y: 20.0,
                z: -300.0,
            }),
            true,
            manual(),
        )
        .unwrap();

    bench.install("com.tests.reader", &["project.read"]);
    let view = bench
        .call("com.tests.reader", "project.info", Value::Null)
        .await
        .unwrap();
    let robots = view["robots"].as_array().unwrap();
    assert_eq!(robots.len(), 1);
    assert_eq!(robots[0]["id"], json!(robot.config.id));
    assert_eq!(robots[0]["simulated"], json!(true));
    assert_eq!(robots[0]["connected"], json!(true));
    assert!(robots[0]["workspace"]["radius"].as_f64().unwrap() > 0.0);
    assert!(view["points"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["name"] == json!("Corner") && p["z"] == json!(-300.0)));
    assert!(view.get("path").is_none(), "no file paths for a plugin");

    // Calls it was not given.
    for (method, params) in [
        (
            "points.save",
            json!({ "name": "PenA", "x": 0, "y": 0, "z": -300 }),
        ),
        ("programs.save", json!({ "name": "Pen", "source": "G28" })),
    ] {
        let e = bench
            .call("com.tests.reader", method, params)
            .await
            .unwrap_err();
        assert!(e.is(ErrorCode::PermissionDenied), "{method}: {e}");
    }
    let e = bench
        .call("com.tests.reader", "devices.move", json!({}))
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::Unsupported), "{e}");

    // Only at the computer.
    for origin in [
        CommandOrigin::Mcp,
        CommandOrigin::Api,
        CommandOrigin::System,
    ] {
        let e = bench
            .engine
            .plugin_call(
                "com.tests.reader",
                "project.info",
                Value::Null,
                origin.clone(),
            )
            .await
            .unwrap_err();
        assert!(e.is(ErrorCode::PermissionDenied), "{origin:?}: {e}");
        assert!(bench
            .engine
            .plugin_set_enabled("com.tests.reader", false, origin)
            .is_err());
    }

    // Turned off: nothing answers, the page does not open.
    bench
        .engine
        .plugin_set_enabled("com.tests.reader", false, manual())
        .unwrap();
    assert!(bench
        .call("com.tests.reader", "project.info", Value::Null)
        .await
        .unwrap_err()
        .is(ErrorCode::PermissionDenied));
    assert!(bench.engine.plugin_page("com.tests.reader").is_err());
    assert!(bench
        .call("com.tests.unknown", "project.info", Value::Null)
        .await
        .unwrap_err()
        .is(ErrorCode::NotFound));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn points_stay_in_the_namespace() {
    let bench = Bench::new().await;
    bench.install("com.tests.pen", &["points.write"]);
    bench
        .call(
            "com.tests.pen",
            "points.save",
            json!({ "name": "PenPaperA", "x": 1, "y": 2, "z": -3 }),
        )
        .await
        .unwrap();
    let saved = bench.engine.get_var("PenPaperA").unwrap();
    assert_eq!(
        saved.value,
        VarValue::Point3(Point3 {
            x: 1.0,
            y: 2.0,
            z: -3.0
        })
    );
    assert!(saved.persistent);
    for name in ["Place", "Pen", "Pen.X", "PenA B", "Pen#", "XPen"] {
        let e = bench
            .call(
                "com.tests.pen",
                "points.save",
                json!({ "name": name, "x": 0, "y": 0, "z": 0 }),
            )
            .await
            .unwrap_err();
        assert!(e.is(ErrorCode::InvalidArgument), "{name}: {e}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_plugin_replaces_only_its_own_programs() {
    let bench = Bench::new().await;
    let robot = bench.engine.start_demo(None, manual()).await.unwrap();
    bench.install("com.tests.pen", &["programs.write"]);
    bench.install("com.tests.other", &["programs.write"]);

    let made = bench
        .call(
            "com.tests.pen",
            "programs.save",
            json!({ "name": "Pen drawing", "source": "G28\n", "device": robot.config.id }),
        )
        .await
        .unwrap();
    let id = made["id"].as_str().unwrap().to_string();
    assert_eq!(made["defaultDevice"], json!(robot.config.id));
    let doc = bench.engine.get_program(&id).unwrap();
    assert!(
        doc.source
            .starts_with("; Made by the plugin com.tests.pen."),
        "{}",
        doc.source
    );
    assert!(doc.source.ends_with("G28\n"));

    // The same name again (any case) replaces it.
    bench
        .call(
            "com.tests.pen",
            "programs.save",
            json!({ "name": "pen DRAWING", "source": "G28\nG01 Z-300\n" }),
        )
        .await
        .unwrap();
    assert_eq!(bench.engine.list_programs().len(), 1);
    assert!(bench
        .engine
        .get_program(&id)
        .unwrap()
        .source
        .contains("Z-300"));

    // Another plugin, or the user's own program, is not replaced.
    let e = bench
        .call(
            "com.tests.other",
            "programs.save",
            json!({ "name": "Pen drawing", "source": "G28" }),
        )
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::Conflict), "{e}");
    bench
        .engine
        .create_program("Mine", Some("G28\n".into()), manual())
        .unwrap();
    let e = bench
        .call(
            "com.tests.pen",
            "programs.save",
            json!({ "name": "Mine", "source": "G28" }),
        )
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::Conflict), "{e}");

    // Once the user took the mark out, the program is theirs.
    let edited = bench
        .engine
        .get_program(&id)
        .unwrap()
        .source
        .replacen("; Made", "; Was made", 1);
    bench
        .engine
        .save_program(&id, &edited, None, manual())
        .unwrap();
    let e = bench
        .call(
            "com.tests.pen",
            "programs.save",
            json!({ "name": "Pen drawing", "source": "G28" }),
        )
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::Conflict), "{e}");

    // A device that is not in the project.
    let e = bench
        .call(
            "com.tests.pen",
            "programs.save",
            json!({ "name": "New", "source": "G28", "device": "robot9" }),
        )
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::NotFound), "{e}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_plugin_keeps_its_settings_in_the_project() {
    let bench = Bench::new().await;
    bench.install("com.tests.pen", &[]);
    assert_eq!(
        bench
            .call("com.tests.pen", "storage.get", Value::Null)
            .await
            .unwrap(),
        Value::Null
    );
    let value = json!({ "paper": "A4", "pens": ["black", "red"] });
    bench
        .call("com.tests.pen", "storage.set", json!({ "value": value }))
        .await
        .unwrap();
    assert_eq!(
        bench
            .call("com.tests.pen", "storage.get", Value::Null)
            .await
            .unwrap(),
        value
    );
    let file = std::path::Path::new(&bench.engine.project_info().path)
        .join("plugins")
        .join("com.tests.pen.json");
    assert!(file.exists());
    let big = "x".repeat(1024 * 1024 + 1);
    assert!(bench
        .call("com.tests.pen", "storage.set", json!({ "value": big }))
        .await
        .unwrap_err()
        .is(ErrorCode::InvalidArgument));

    // Uninstalled: the project keeps the file, the plugin is gone.
    bench
        .engine
        .plugin_uninstall("com.tests.pen", manual())
        .unwrap();
    assert!(file.exists());
    assert!(bench.engine.plugin_list().is_empty());
}
