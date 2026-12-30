//! Plugins with more rights (stages 24 to 26) through the real `Engine`: the data a plugin
//! may read and keep, the network addresses it may reach, the cell it may control only while
//! its switch is on, and the helper program it may bring. A simulated robot and the practice
//! camera; no hardware.

use base64::Engine as _;
use deltax_core::*;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

fn plugin_file(id: &str, namespace: &str, permissions: &[&str], more: Value) -> Vec<u8> {
    let mut manifest = json!({
        "id": id,
        "version": "1.0.0",
        "sdk": PLUGIN_SDK,
        "name": { "en": namespace },
        "description": { "en": "A plugin of the tests." },
        "author": "Tests",
        "namespace": namespace,
        "permissions": permissions,
    });
    let mut file =
        json!({ "format": PLUGIN_FILE_FORMAT, "page": "<!doctype html><title>t</title>" });
    if let Value::Object(more) = more {
        for (key, value) in more {
            if key == "files" {
                file["files"] = value;
            } else {
                manifest[key] = value;
            }
        }
    }
    file["manifest"] = manifest;
    serde_json::to_vec(&file).unwrap()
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

    fn file(&self, id: &str, namespace: &str, permissions: &[&str], more: Value) -> String {
        let path = self
            .dir
            .path()
            .join(format!("{id}.{PLUGIN_FILE_EXTENSION}"));
        std::fs::write(&path, plugin_file(id, namespace, permissions, more)).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn install(&self, id: &str, namespace: &str, permissions: &[&str]) -> PluginInfo {
        self.install_with(id, namespace, permissions, json!({}))
            .unwrap()
    }

    fn install_with(
        &self,
        id: &str,
        namespace: &str,
        permissions: &[&str],
        more: Value,
    ) -> Result<PluginInfo> {
        let path = self.file(id, namespace, permissions, more);
        self.engine.plugin_install(&path, manual())
    }

    async fn call(&self, id: &str, method: &str, params: Value) -> Result<Value> {
        self.engine.plugin_call(id, method, params, manual()).await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn data_calls_read_the_cell_and_keep_files_in_the_plugins_folder() {
    let bench = Bench::new().await;
    let robot = bench.engine.start_demo(None, manual()).await.unwrap();
    let job = bench.engine.vision_practice(false, manual()).unwrap();
    let id = "com.tests.data";
    bench.install(
        id,
        "Data",
        &[
            "camera.read",
            "journal.read",
            "devices.read",
            "variables.read",
            "variables.write",
            "files",
        ],
    );
    bench.install("com.tests.pen", "Pen", &["points.write"]);

    // Camera pictures.
    let jobs = bench.call(id, "vision.jobs", Value::Null).await.unwrap();
    let listed = jobs
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["id"] == json!(job.id))
        .expect("the practice job");
    assert_eq!(listed["finder"], json!("app"));
    let shot = bench
        .call(id, "vision.picture", json!({ "job": job.id }))
        .await
        .unwrap();
    assert!(shot["width"].as_u64().unwrap() > 0, "{shot}");
    let jpeg = base64::engine::general_purpose::STANDARD
        .decode(shot["jpeg"].as_str().unwrap())
        .unwrap();
    assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "a JPEG");

    // Devices, their log, the journal.
    let devices = bench.call(id, "devices.list", Value::Null).await.unwrap();
    assert!(devices
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["id"] == json!(robot.config.id) && d["simulated"] == json!(true)));
    assert!(bench
        .call(id, "devices.log", json!({ "limit": 5 }))
        .await
        .unwrap()
        .is_object());
    let report = bench.call(id, "journal.report", json!({})).await.unwrap();
    assert!(report["total"].is_object(), "{report}");

    // Variables, but not the names of another plugin.
    bench
        .call(
            id,
            "variables.set",
            json!({ "name": "LabelCount", "value": { "type": "number", "value": 3 } }),
        )
        .await
        .unwrap();
    let got = bench
        .call(id, "variables.get", json!({ "name": "LabelCount" }))
        .await
        .unwrap();
    assert_eq!(
        got["value"],
        json!({ "type": "number", "value": 3.0 }),
        "{got}"
    );
    let e = bench
        .call(
            id,
            "variables.set",
            json!({ "name": "PenCorner", "value": { "type": "number", "value": 1 } }),
        )
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::PermissionDenied), "{e}");

    // Files, in <project>/plugins/<id>/ and nowhere else.
    bench
        .call(
            id,
            "files.write",
            json!({ "path": "a/b.txt", "text": "one" }),
        )
        .await
        .unwrap();
    bench
        .call(
            id,
            "files.write",
            json!({ "path": "a/b.txt", "text": " two", "append": true }),
        )
        .await
        .unwrap();
    let read = bench
        .call(id, "files.read", json!({ "path": "a/b.txt" }))
        .await
        .unwrap();
    assert_eq!(read["text"], json!("one two"));
    let project = bench.engine.project_info().path;
    let on_disk = std::path::Path::new(&project)
        .join("plugins")
        .join(id)
        .join("a")
        .join("b.txt");
    assert_eq!(std::fs::read_to_string(on_disk).unwrap(), "one two");
    let list = bench.call(id, "files.list", json!({})).await.unwrap();
    assert_eq!(list[0]["name"], json!("a"));
    assert_eq!(list[0]["dir"], json!(true));
    for path in [
        "../escape.txt",
        "/etc/passwd",
        "a/../../x",
        ".hidden",
        "a//b",
        "C:/x",
    ] {
        let e = bench
            .call(id, "files.write", json!({ "path": path, "text": "x" }))
            .await
            .unwrap_err();
        assert!(e.is(ErrorCode::InvalidArgument), "{path}: {e}");
    }
    bench
        .call(id, "files.delete", json!({ "path": "a" }))
        .await
        .unwrap();
    let e = bench
        .call(id, "files.read", json!({ "path": "a/b.txt" }))
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::NotFound), "{e}");

    // Each call needs its permission.
    for (method, params) in [
        ("vision.picture", json!({ "job": job.id })),
        ("journal.report", json!({})),
        ("devices.list", json!({})),
        ("variables.list", json!({})),
        ("files.list", json!({})),
        ("net.fetch", json!({ "url": "https://example.com" })),
        ("control.state", json!({})),
        ("helper.state", json!({})),
    ] {
        let e = bench
            .call("com.tests.pen", method, params)
            .await
            .unwrap_err();
        assert!(e.is(ErrorCode::PermissionDenied), "{method}: {e}");
    }
    bench.engine.shutdown().await;
}

/// A web server on this computer that answers every request: "hello <method> <path> <body
/// length>", and a redirect at /away.
async fn web_server() -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 4096];
                // Headers, then the body its Content-Length says.
                let (head, length) = loop {
                    let n = socket.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buffer.extend_from_slice(&chunk[..n]);
                    if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        buffer.drain(..end + 4);
                        break (head, length);
                    }
                };
                while buffer.len() < length {
                    let n = socket.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buffer.extend_from_slice(&chunk[..n]);
                }
                let mut first = head.lines().next().unwrap_or("").split(' ');
                let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
                let answer = if path == "/away" {
                    "HTTP/1.1 302 Found\r\nLocation: http://example.com/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                } else {
                    let body = format!("hello {method} {path} {}", buffer.len());
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                };
                let _ = socket.write_all(answer.as_bytes()).await;
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_network_is_only_the_addresses_of_the_manifest() {
    let bench = Bench::new().await;
    let port = web_server().await;
    let origin = format!("http://127.0.0.1:{port}");
    let id = "com.tests.net";
    bench
        .install_with(
            id,
            "Net",
            &["network", "files"],
            json!({ "network": [origin] }),
        )
        .unwrap();

    let answer = bench
        .call(
            id,
            "net.fetch",
            json!({ "url": format!("{origin}/upload"), "method": "POST", "text": "12345" }),
        )
        .await
        .unwrap();
    assert_eq!(answer["status"], json!(200));
    assert_eq!(answer["text"], json!("hello POST /upload 5"));

    // A file of its folder as the body, and an answer saved to a file.
    bench
        .call(
            id,
            "files.write",
            json!({ "path": "data.bin", "text": "abcdefgh" }),
        )
        .await
        .unwrap();
    let answer = bench
        .call(
            id,
            "net.fetch",
            json!({ "url": format!("{origin}/f"), "method": "PUT", "file": "data.bin", "saveTo": "got.txt" }),
        )
        .await
        .unwrap();
    assert_eq!(answer["size"], json!("hello PUT /f 8".len()));
    let saved = bench
        .call(id, "files.read", json!({ "path": "got.txt" }))
        .await
        .unwrap();
    assert_eq!(saved["text"], json!("hello PUT /f 8"));

    // Redirects are not followed: the answer is the redirect.
    let away = bench
        .call(id, "net.fetch", json!({ "url": format!("{origin}/away") }))
        .await
        .unwrap();
    assert_eq!(away["status"], json!(302));

    // Any other address is refused before anything is sent.
    for url in [
        format!("http://localhost:{port}/x"),
        format!("http://127.0.0.1:{}/x", port.wrapping_add(1)),
        format!("https://127.0.0.1:{port}/x"),
        format!("http://user:pw@127.0.0.1:{port}/x"),
        "file:///etc/passwd".to_string(),
        "https://example.com/".to_string(),
    ] {
        let e = bench
            .call(id, "net.fetch", json!({ "url": url }))
            .await
            .unwrap_err();
        assert!(e.is(ErrorCode::PermissionDenied), "{url}: {e}");
    }

    // A manifest asks for the network with its addresses, and only then.
    for (permissions, more) in [
        (vec!["network"], json!({})),
        (vec!["files"], json!({ "network": [origin] })),
        (
            vec!["network"],
            json!({ "network": ["http://127.0.0.1:80/path"] }),
        ),
    ] {
        let e = bench
            .install_with("com.tests.badnet", "Bad", &permissions, more)
            .unwrap_err();
        assert!(e.is(ErrorCode::InvalidArgument), "{e}");
    }

    // An update that asks for another address says so before it is installed.
    let path = bench.file(
        id,
        "Net",
        &["network", "files"],
        json!({ "network": [origin, "https://example.com"], "version": "1.1.0" }),
    );
    let preview = bench.engine.plugin_inspect(&path).unwrap();
    assert_eq!(preview.new_network, vec!["https://example.com".to_string()]);
    bench.engine.shutdown().await;
}

async fn wait_idle(engine: &Engine) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while engine.cell_state().mode != CellMode::Ready {
        assert!(
            tokio::time::Instant::now() < deadline,
            "{:?}",
            engine.cell_state()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A robot that follows the phone moves in the plugin's name: refused and journalled like its
/// other moves, and turning the switch off ends a motion that goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_phone_moves_the_robot_in_the_plugins_name() {
    let bench = Bench::new().await;
    let robot = bench.engine.start_demo(None, manual()).await.unwrap();
    let device = robot.config.id.clone();
    let id = "com.tests.hand";
    bench.install(id, "Hand", &["devices.control", "phone"]);
    bench.install("com.tests.mover", "Mover", &["devices.control"]);
    bench
        .engine
        .device_action(&device, DeviceAction::Home, manual())
        .await
        .unwrap();
    let follow = json!({ "device": device, "feed": 100.0 });

    let e = bench
        .call("com.tests.mover", "phone.follow", follow.clone())
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::PermissionDenied), "{e}");
    let e = bench
        .call(id, "phone.follow", follow.clone())
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::ControlDisabled), "{e}");

    bench.engine.plugin_set_control(id, true, manual()).unwrap();
    let lease = bench.call(id, "phone.follow", follow).await.unwrap()["id"]
        .as_u64()
        .unwrap();
    let to = |x: f64| FollowTarget {
        x,
        y: 0.0,
        z: -330.0,
        turn: None,
    };
    bench.engine.follow_target(lease, to(5.0)).unwrap();
    bench
        .engine
        .plugin_set_control(id, false, manual())
        .unwrap();
    let e = bench.engine.follow_target(lease, to(50.0)).unwrap_err();
    assert!(e.is(ErrorCode::ControlDisabled), "{e}");
    // No heartbeat gets through any more, so the core ends it by itself.
    tokio::time::sleep(Duration::from_millis(900)).await;
    let e = bench.engine.follow_target(lease, to(50.0)).unwrap_err();
    assert!(
        e.is(ErrorCode::NotFound) || e.is(ErrorCode::ControlDisabled),
        "{e}"
    );
    let x = |engine: &Engine| {
        let robot = engine
            .list_devices()
            .into_iter()
            .find(|d| d.config.id == device)
            .and_then(|d| d.state.robot)
            .unwrap();
        robot.position.unwrap().x
    };
    let stopped = x(&bench.engine);
    assert!(stopped <= 6.0, "it went on to X{stopped}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(x(&bench.engine), stopped);

    let commands = bench.engine.production_report(0, u64::MAX).plugin_commands;
    let lines: Vec<_> = commands
        .iter()
        .filter(|c| c.what == format!("{device} follows the phone"))
        .collect();
    assert_eq!(lines.len(), 2, "{commands:?}");
    assert_eq!(lines.iter().filter(|c| c.error.is_none()).count(), 1);
    bench.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugin_controls_the_cell_only_while_its_switch_is_on() {
    let bench = Bench::new().await;
    let robot = bench.engine.start_demo(None, manual()).await.unwrap();
    let device = robot.config.id.clone();
    let id = "com.tests.mover";
    bench.install(id, "Mover", &["devices.control"]);
    bench.install("com.tests.reader", "Reader", &["project.read"]);
    let home = json!({ "device": device, "action": { "type": "home" } });
    let move_to = |x: f64| {
        json!({ "device": device, "action": {
            "type": "moveTo", "target": { "x": x, "y": 0.0, "z": -320.0 }, "relative": false, "motion": null
        } })
    };

    // Off until the person at the computer turns it on.
    let state = bench.call(id, "control.state", json!({})).await.unwrap();
    assert_eq!(state["allowed"], json!(false));
    let e = bench
        .call(id, "control.act", home.clone())
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::ControlDisabled), "{e}");
    for origin in [
        CommandOrigin::Mcp,
        CommandOrigin::Api,
        CommandOrigin::System,
    ] {
        let e = bench
            .engine
            .plugin_set_control(id, true, origin)
            .unwrap_err();
        assert!(e.is(ErrorCode::ConfirmRequired), "{e}");
    }
    let e = bench
        .engine
        .plugin_set_control("com.tests.reader", true, manual())
        .unwrap_err();
    assert!(e.is(ErrorCode::PermissionDenied), "{e}");

    let info = bench.engine.plugin_set_control(id, true, manual()).unwrap();
    assert!(info.control);
    bench.call(id, "control.act", home.clone()).await.unwrap();
    bench.call(id, "control.act", move_to(10.0)).await.unwrap();
    let e = bench
        .call(id, "control.act", move_to(5000.0))
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::OutOfWorkspace), "the engine's checks: {e}");

    // Not while a program runs (Auto); its own programs run through the engine.
    let program = bench
        .engine
        .create_program("Wait", Some("G01 Z-320\nG04 P3000\n".into()), manual())
        .unwrap();
    bench
        .call(id, "control.run", json!({ "program": program.id }))
        .await
        .unwrap();
    let e = bench
        .call(id, "control.act", move_to(20.0))
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::CellAuto), "{e}");

    // STOP wins: the program ends, and the robot takes nothing but Home.
    bench.engine.stop_all(manual()).await;
    wait_idle(&bench.engine).await;
    let e = bench
        .call(id, "control.act", move_to(20.0))
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::Stopped), "{e}");
    bench.call(id, "control.act", home.clone()).await.unwrap();

    // The journal names the plugin and what it did, refusals too.
    let report = bench.engine.production_report(0, u64::MAX);
    let commands = &report.plugin_commands;
    assert!(commands.iter().all(|c| c.plugin == id));
    assert!(commands
        .iter()
        .any(|c| c.what == "allowed to control the cell"));
    assert!(commands
        .iter()
        .any(|c| c.what.contains("run program") && c.error.is_none()));
    assert!(commands
        .iter()
        .any(|c| c.what.contains(&device) && c.error.is_some()));

    // Turning it off, or the plugin off, ends it.
    let info = bench
        .engine
        .plugin_set_enabled(id, false, manual())
        .unwrap();
    assert!(!info.control);
    bench.engine.plugin_set_enabled(id, true, manual()).unwrap();
    let e = bench
        .call(id, "control.act", home.clone())
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::ControlDisabled), "{e}");

    // And it is off when the app starts again.
    bench.engine.plugin_set_control(id, true, manual()).unwrap();
    bench.engine.shutdown().await;
    drop(bench.engine);
    let engine = Engine::with_dirs(
        bench.dir.path().join("data"),
        bench.dir.path().join("projects"),
    )
    .await
    .unwrap();
    let info = engine
        .plugin_list()
        .into_iter()
        .find(|p| p.manifest.id == id)
        .unwrap();
    assert!(!info.control, "off when the app starts");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_helper_program_needs_developer_mode_when_it_comes_from_a_file() {
    let bench = Bench::new().await;
    let id = "com.tests.helper";
    let more = json!({
        "helper": { "command": "sh", "args": ["run.sh"], "finder": false },
        "files": { "run.sh": base64::engine::general_purpose::STANDARD.encode("sleep 30\n") },
    });
    let e = bench
        .install_with(id, "Helper", &["helper"], more.clone())
        .unwrap_err();
    assert!(e.is(ErrorCode::PermissionDenied), "{e}");
    let path = bench.file(id, "Helper", &["helper"], more.clone());
    let preview = bench.engine.plugin_inspect(&path).unwrap();
    assert!(preview.needs_developer_mode);
    assert!(preview.helper_size > 0);

    // Only someone at the computer turns developer mode on.
    let e = bench
        .engine
        .plugin_set_developer_mode(true, CommandOrigin::Mcp)
        .unwrap_err();
    assert!(e.is(ErrorCode::ConfirmRequired), "{e}");
    bench
        .engine
        .plugin_set_developer_mode(true, manual())
        .unwrap();
    assert!(bench.engine.get_settings().plugins.developer_mode);
    let info = bench.install_with(id, "Helper", &["helper"], more).unwrap();
    assert!(info.helper_run.is_some(), "it runs: {info:?}");

    // Developer mode off: a helper from a file stops.
    bench
        .engine
        .plugin_set_developer_mode(false, manual())
        .unwrap();
    let info = bench
        .engine
        .plugin_list()
        .into_iter()
        .find(|p| p.manifest.id == id)
        .unwrap();
    assert!(info.helper_run.is_none(), "{info:?}");

    // What it kept goes with it.
    let data = bench.dir.path().join("data").join("plugin-data").join(id);
    bench
        .engine
        .plugin_set_developer_mode(true, manual())
        .unwrap();
    assert!(data.exists());
    bench.engine.plugin_uninstall(id, manual()).unwrap();
    assert!(!data.exists());

    // The manifest and the file agree.
    for (permissions, more) in [
        (vec!["helper"], json!({})),
        (vec![], json!({ "helper": { "command": "sh" } })),
        (
            vec!["helper"],
            json!({ "helper": { "command": "bin/run" }, "files": { "run.sh": "eA==" } }),
        ),
        (vec![], json!({ "files": { "run.sh": "eA==" } })),
    ] {
        let e = bench
            .install_with("com.tests.badhelper", "Bad", &permissions, more)
            .unwrap_err();
        assert!(e.is(ErrorCode::InvalidArgument), "{e}");
    }
    bench.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn updating_and_removing_a_plugin_while_its_helper_is_running() {
    let bench = Bench::new().await;
    bench
        .engine
        .plugin_set_developer_mode(true, manual())
        .unwrap();
    let id = "com.tests.running";
    let root = bench.dir.path().join("data");
    let data = root.join("plugin-data").join(id);
    let marker = data.join("kept.txt");
    let run = || {
        bench
            .engine
            .plugin_list()
            .into_iter()
            .find(|p| p.manifest.id == id)
            .and_then(|p| p.helper_run)
            .expect("the installed plugin has a helper")
    };

    // Keep the command identical. Only a fresh process reads the replacement file.
    let helper = if cfg!(windows) {
        json!({
            "command": "powershell.exe",
            "args": ["-NoProfile", "-NonInteractive", "-Command",
                     "Get-Content version.txt; Start-Sleep -Seconds 30"]
        })
    } else {
        json!({ "command": "sh", "args": ["-c", "cat version.txt && exec sleep 30"] })
    };
    let install = async |version: &str| {
        let ready = format!("ready {version}");
        let file = base64::engine::general_purpose::STANDARD.encode(format!("{ready}\n"));
        let more = json!({
            "version": version, "helper": helper, "files": { "version.txt": file }
        });
        let info = bench
            .install_with(id, "Running", &["helper", "devices.control"], more)
            .unwrap();
        assert_eq!(info.manifest.version, version);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let current = run();
            assert_eq!(current.state, DetectorRunState::Running, "{current:?}");
            if current.pid.is_some() && current.output.contains(&ready) {
                return current;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "{ready}: {current:?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };

    install("1.0.0").await;
    std::fs::write(&marker, "saved").unwrap();
    let updated = install("2.0.0").await;
    bench.engine.plugin_set_control(id, true, manual()).unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "saved");

    let e = bench
        .engine
        .plugin_uninstall(id, CommandOrigin::Mcp)
        .unwrap_err();
    assert!(e.is(ErrorCode::ConfirmRequired), "{e}");
    assert!(bench.engine.plugin_may_control(id));
    let after = run();
    assert_eq!(
        after.pid, updated.pid,
        "a refusal must not restart the helper"
    );
    assert_eq!(after.state, DetectorRunState::Running);
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "saved");

    bench.engine.plugin_uninstall(id, manual()).unwrap();
    assert!(!bench
        .engine
        .plugin_list()
        .iter()
        .any(|p| p.manifest.id == id));
    assert!(!root.join("plugins").join(id).exists());
    assert!(!data.exists());
    let fresh = bench.install(id, "Running", &["devices.control"]);
    assert!(!fresh.control && !bench.engine.plugin_may_control(id));
    bench.engine.shutdown().await;
}

/// The finder of a plugin: a helper program that answers Vision. Its first answer comes too
/// late (refused), then it finds a part. Needs `python3`.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugins_finder_answers_vision_and_a_late_answer_is_refused() {
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("no python3 here: skipped");
        return;
    }
    const FINDER: &str = r#"
import json, os, sys, time
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, urlparse
port = int(sys.argv[sys.argv.index("--port") + 1])
slow = os.path.join(os.environ["DELTAX_PLUGIN_DATA"], "slow")
class H(BaseHTTPRequestHandler):
    def answer(self, value):
        body = json.dumps(value).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        self.answer({"name": "Test finder", "classes": {"0": "part"}})
    def do_POST(self):
        q = parse_qs(urlparse(self.path).query)
        self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if os.path.exists(slow):
            os.remove(slow)
            time.sleep(2)
        w, h = int(q["width"][0]), int(q["height"][0])
        self.answer({"objects": [{"class": 0, "box": [w * 0.45, h * 0.45, w * 0.55, h * 0.55], "confidence": 0.9}]})
    def log_message(self, *a):
        pass
HTTPServer(("127.0.0.1", port), H).serve_forever()
"#;
    let bench = Bench::new().await;
    bench.engine.start_demo(None, manual()).await.unwrap();
    bench
        .engine
        .plugin_set_developer_mode(true, manual())
        .unwrap();
    let id = "com.tests.finder";
    bench
        .install_with(
            id,
            "Finder",
            &["helper"],
            json!({
                "helper": { "command": "python3", "args": ["finder.py", "--port", "{port}"], "finder": true },
                "files": { "finder.py": base64::engine::general_purpose::STANDARD.encode(FINDER) },
            }),
        )
        .unwrap();

    let mut job = bench.engine.vision_practice(false, manual()).unwrap();
    job.parts.truncate(1);
    job.parts[0].finder = Finder::External { class: 0 };
    job.detector = Some(Detector::External(ExternalDetector {
        plugin: Some(id.into()),
        timeout_ms: 1000,
        ..Default::default()
    }));
    let job = bench.engine.vision_save_job(job, manual()).unwrap();
    let options = || FrameOptions {
        detect: true,
        image: false,
        max_width: None,
        camera: None,
    };

    // Until the helper answers.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let frame = loop {
        match bench.engine.vision_frame(&job.id, options()).await {
            Ok(frame) if frame.problem.is_none() => break frame,
            other => {
                assert!(tokio::time::Instant::now() < deadline, "{other:?}");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    };
    assert_eq!(frame.found.len(), 1, "{:?}", frame.found);
    assert!(frame.found[0].x.is_some(), "in robot mm");

    // A late answer is refused, as from any detector.
    let data = bench.dir.path().join("data").join("plugin-data").join(id);
    std::fs::write(data.join("slow"), "").unwrap();
    let late = bench.engine.vision_frame(&job.id, options()).await;
    let late_refused = match &late {
        Err(e) => e.is(ErrorCode::Timeout),
        Ok(frame) => frame.found.is_empty() && frame.problem.is_some(),
    };
    assert!(late_refused, "{late:?}");
    bench.engine.shutdown().await;
}

/// What a learning plugin needs (Delta X Learn): a picture with the parts the job's own finder
/// saw, to propose boxes; and a vision job set up to find its parts with the plugin's finder,
/// one part per class.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugin_sees_what_vision_found_and_sets_a_job_to_its_finder() {
    let bench = Bench::new().await;
    bench.engine.start_demo(None, manual()).await.unwrap();
    let job = bench.engine.vision_practice(false, manual()).unwrap();

    // camera.read: the picture of the search area and the parts on it, in its pixels.
    let eyes = "com.tests.eyes";
    bench.install(eyes, "Eyes", &["camera.read"]);
    let seen = bench
        .call(eyes, "vision.found", json!({ "job": job.id }))
        .await
        .unwrap();
    let (width, height) = (
        seen["width"].as_f64().unwrap(),
        seen["height"].as_f64().unwrap(),
    );
    assert!(!seen["jpeg"].as_str().unwrap().is_empty());
    let parts = seen["parts"].as_array().unwrap();
    assert!(!parts.is_empty(), "{seen}");
    for part in parts {
        let (cx, cy) = (part["cx"].as_f64().unwrap(), part["cy"].as_f64().unwrap());
        assert!(
            (0.0..=width).contains(&cx) && (0.0..=height).contains(&cy),
            "{part}"
        );
        assert!(part["length"].as_f64().unwrap() >= part["width"].as_f64().unwrap());
        assert!(job
            .parts
            .iter()
            .any(|p| p.name == part["name"].as_str().unwrap()));
    }
    // Without camera.read, nothing.
    bench.install("com.tests.blind", "Blind", &[]);
    let e = bench
        .call("com.tests.blind", "vision.found", json!({ "job": job.id }))
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::PermissionDenied), "{e}");

    // vision.useFinder: only a plugin whose helper is a finder.
    let e = bench
        .call(
            eyes,
            "vision.useFinder",
            json!({ "job": job.id, "classes": ["a"] }),
        )
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::PermissionDenied), "{e}");
    bench
        .engine
        .plugin_set_developer_mode(true, manual())
        .unwrap();
    let helper = |finder: bool| {
        json!({
            "helper": { "command": "sh", "args": ["run.sh"], "finder": finder },
            "files": { "run.sh": base64::engine::general_purpose::STANDARD.encode("sleep 30\n") },
        })
    };
    bench
        .install_with("com.tests.worker", "Worker", &["helper"], helper(false))
        .unwrap();
    let e = bench
        .call(
            "com.tests.worker",
            "vision.useFinder",
            json!({ "job": job.id, "classes": ["a"] }),
        )
        .await
        .unwrap_err();
    assert!(e.is(ErrorCode::PermissionDenied), "{e}");

    let learn = "com.tests.learn";
    bench
        .install_with(learn, "Learn", &["helper"], helper(true))
        .unwrap();
    for wrong in [
        json!({ "job": job.id, "classes": [] }),
        json!({ "job": job.id, "classes": ["a"], "minConfidence": 2 }),
        json!({ "job": "nope", "classes": ["a"] }),
    ] {
        assert!(bench
            .call(learn, "vision.useFinder", wrong.clone())
            .await
            .is_err());
    }
    let set = bench
        .call(
            learn,
            "vision.useFinder",
            json!({ "job": job.id, "classes": ["Round", "Block"], "minConfidence": 0.4 }),
        )
        .await
        .unwrap();
    assert_eq!(set["parts"].as_array().unwrap().len(), 2, "{set}");
    let after = bench
        .engine
        .vision_state()
        .jobs
        .into_iter()
        .find(|j| j.id == job.id)
        .unwrap();
    let Some(Detector::External(detector)) = &after.detector else {
        panic!("{:?}", after.detector)
    };
    assert_eq!(detector.plugin.as_deref(), Some(learn));
    assert!((detector.min_confidence - 0.4).abs() < 1e-9);
    // The colour finder's parts went; one part per class came.
    let names: Vec<_> = after
        .parts
        .iter()
        .map(|p| (p.name.as_str(), p.finder.clone()))
        .collect();
    assert_eq!(
        names,
        [
            ("Round", Finder::External { class: 0 }),
            ("Block", Finder::External { class: 1 })
        ]
    );

    // A model with one class less: the part of the class gone is turned off, not deleted.
    bench
        .call(
            learn,
            "vision.useFinder",
            json!({ "job": job.id, "classes": ["Round"] }),
        )
        .await
        .unwrap();
    let after = bench
        .engine
        .vision_state()
        .jobs
        .into_iter()
        .find(|j| j.id == job.id)
        .unwrap();
    assert_eq!(after.parts.len(), 2);
    assert!(after.parts[0].enabled && !after.parts[1].enabled);
    bench.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugin_tries_its_programs_and_shows_a_path() {
    let bench = Bench::new().await;
    let robot = bench.engine.start_demo(None, manual()).await.unwrap();
    let device = robot.config.id.to_string();
    let id = "com.tests.try";
    bench.install(id, "Try", &["programs.write", "programs.try"]);
    bench.install("com.tests.draw", "Draw", &["view.draw"]);
    let source = "G28\nG01 X0 Y0 Z-350 F200\nG01 X50\n";

    // A text, tried on the twin: nothing moves here.
    let report = bench
        .call(
            id,
            "programs.dryRun",
            json!({ "source": source, "device": device, "homed": true, "path": true }),
        )
        .await
        .unwrap();
    assert_eq!(report["verdict"], json!("completed"), "{report}");
    let path = report["devices"][0]["robot"]["path"].as_array().unwrap();
    assert!(path.len() > 2, "{report}");

    // The table refuses the same move it would on the real robot.
    let mut config = robot.config.clone();
    config.options.table_z = Some(-340.0);
    bench.engine.update_device(config, manual()).unwrap();
    let report = bench
        .call(
            id,
            "programs.dryRun",
            json!({ "source": source, "device": device, "homed": true }),
        )
        .await
        .unwrap();
    assert_eq!(report["verdict"], json!("failed"), "{report}");
    assert!(
        report["error"]["message"]
            .as_str()
            .unwrap()
            .contains("below the table"),
        "{report}"
    );

    // Its own programs, not another's.
    let saved = bench
        .call(
            id,
            "programs.save",
            json!({ "name": "Try square", "source": "G28\n" }),
        )
        .await
        .unwrap();
    let report = bench
        .call(
            id,
            "programs.dryRun",
            json!({ "program": saved["id"], "homed": true }),
        )
        .await
        .unwrap();
    assert_eq!(report["verdict"], json!("completed"), "{report}");
    let other = bench
        .engine
        .create_program("Mine", Some("G28\n".into()), manual())
        .unwrap();
    let e = bench
        .call(id, "programs.dryRun", json!({ "program": other.id }))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::PermissionDenied, "{e}");
    // Played in the 3D view only with "view.draw".
    let e = bench
        .call(
            id,
            "programs.dryRun",
            json!({ "source": "G28\n", "show": true }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::PermissionDenied, "{e}");
    let e = bench
        .call(
            "com.tests.draw",
            "programs.dryRun",
            json!({ "source": "G28\n" }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::PermissionDenied, "{e}");

    // A planned path, checked and given back for the window to draw.
    let points =
        json!([{ "x": 0, "y": 0, "z": -350 }, { "x": 50, "y": 0, "z": -350, "tool": true }]);
    let shown = bench
        .call(
            "com.tests.draw",
            "view.show",
            json!({ "device": device, "name": "Layer 1", "points": points }),
        )
        .await
        .unwrap();
    assert_eq!(shown["name"], json!("Layer 1"));
    assert_eq!(shown["points"][1]["tool"], json!(true));
    for (params, code) in [
        (
            json!({ "device": "nobody", "points": points }),
            ErrorCode::NotFound,
        ),
        (
            json!({ "device": device, "points": [{ "x": 0, "y": 0, "z": 0 }] }),
            ErrorCode::InvalidArgument,
        ),
        (
            json!({ "device": device, "points": [{ "x": 0, "y": 0 }, { "x": 1, "y": 0, "z": 0 }] }),
            ErrorCode::InvalidArgument,
        ),
    ] {
        let e = bench
            .call("com.tests.draw", "view.show", params)
            .await
            .unwrap_err();
        assert_eq!(e.code, code, "{e}");
    }
    let e = bench
        .call(
            id,
            "view.show",
            json!({ "device": device, "points": points }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::PermissionDenied, "{e}");
}
