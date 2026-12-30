//! The remote door end to end: a real `Engine`, the door on a real port, and a browser
//! played by an HTTP client that keeps its cookie.

use deltax_core::*;
use deltax_remote::{assets_from_dir, Headless, RemoteController};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

struct Cell {
    engine: Arc<Engine>,
    door: Arc<RemoteController>,
    base: String,
    _dir: tempfile::TempDir,
}

/// An engine without a window, its door open on a free port, with a tiny interface.
async fn cell() -> Cell {
    cell_with_lan(false).await
}

async fn cell_with_lan(lan: bool) -> Cell {
    let dir = tempfile::tempdir().expect("temp dir");
    let ui = dir.path().join("ui");
    std::fs::create_dir_all(ui.join("assets")).unwrap();
    std::fs::write(
        ui.join("index.html"),
        "<!doctype html><html><head><title>x</title></head><body></body></html>",
    )
    .unwrap();
    std::fs::write(ui.join("assets/app-1a2b.js"), "console.log(1)").unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        data.join("settings.json"),
        r#"{"safety":{"autoProbePorts":false}}"#,
    )
    .unwrap();
    if lan {
        std::fs::write(data.join("lan-operator.json"), r#""127.0.0.1""#).unwrap();
    }
    let engine = Engine::with_dirs(data, dir.path().join("projects"))
        .await
        .expect("engine starts");
    let door = RemoteController::new(
        engine.clone(),
        assets_from_dir(ui),
        Some(Headless { port: Some(0) }),
    );
    let status = door.apply().await;
    assert!(status.running, "{status:?}");
    let port = door.port().await.expect("the door is open");
    Cell {
        engine,
        door,
        base: format!("http://127.0.0.1:{port}"),
        _dir: dir,
    }
}

/// An HTTP client. In a build of the whole workspace reqwest comes without a rustls crypto
/// provider and panics when a client is made, so one is installed first.
fn http() -> reqwest::Client {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    reqwest::Client::new()
}

/// Give the paired device `id` one right more, or take it away.
async fn right(cell: &Cell, id: &str, grant: DeviceGrant, on: bool) {
    let mut grants = cell
        .door
        .status()
        .await
        .devices
        .into_iter()
        .find(|d| d.id == id)
        .expect("paired")
        .grants;
    grants.retain(|g| *g != grant);
    if on {
        grants.push(grant);
    }
    cell.door.set_grants(id, grants).await.unwrap();
}

/// A browser: an HTTP client and the cookie it was given.
struct Browser {
    base: String,
    client: reqwest::Client,
    cookie: Option<String>,
}

impl Browser {
    fn new(cell: &Cell) -> Self {
        Self {
            base: cell.base.clone(),
            client: http(),
            cookie: None,
        }
    }

    async fn post(&mut self, path: &str, body: Value) -> (u16, Value) {
        let mut request = self
            .client
            .post(format!("{}{path}", self.base))
            .header("content-type", "application/json")
            .body(body.to_string());
        if path == "/api/lan-operator" {
            request = request.header("origin", &self.base);
        }
        if let Some(cookie) = &self.cookie {
            request = request.header("cookie", cookie);
        }
        let response = request.send().await.expect("the door answers");
        let status = response.status().as_u16();
        if let Some(set) = response.headers().get("set-cookie") {
            let text = set.to_str().unwrap();
            assert!(
                text.contains("HttpOnly") && text.contains("SameSite=Strict"),
                "{text}"
            );
            let pair = text.split(';').next().unwrap().to_string();
            self.cookie = (!pair.ends_with('=')).then_some(pair);
        }
        let text = response.text().await.unwrap();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn call(&mut self, name: &str, args: Value) -> (u16, Value) {
        self.post("/api/call", json!({ "name": name, "args": args }))
            .await
    }

    /// A call that must work.
    async fn ok(&mut self, name: &str, args: Value) -> Value {
        let (status, body) = self.call(name, args).await;
        assert_eq!(status, 200, "{name}: {body}");
        body
    }

    /// A call that must be refused; returns the HTTP status and the error code.
    async fn refused(&mut self, name: &str, args: Value) -> (u16, String) {
        let (status, body) = self.call(name, args).await;
        assert_ne!(status, 200, "{name} should be refused: {body}");
        (
            status,
            body["code"].as_str().unwrap_or_default().to_string(),
        )
    }

    async fn pair(&mut self, cell: &Cell, name: &str) {
        let code = cell
            .door
            .start_pairing()
            .await
            .unwrap()
            .pairing
            .unwrap()
            .code;
        let (status, body) = self
            .post("/api/pair", json!({ "code": code, "name": name }))
            .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["role"], "operator");
        assert_eq!(body["door"], "remote");
        assert!(self.cookie.is_some());
    }

    async fn get(&self, path: &str) -> reqwest::Response {
        let mut request = self.client.get(format!("{}{path}", self.base));
        if let Some(cookie) = &self.cookie {
            request = request.header("cookie", cookie);
        }
        request.send().await.expect("the door answers")
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lan_operators_are_separate_temporary_browsers_without_pendant_grants() {
    let cell = cell_with_lan(true).await;
    let mut first = Browser::new(&cell);
    let mut other = Browser::new(&cell);
    for phone in [&mut first, &mut other] {
        assert_eq!(phone.call("access_status", json!({})).await.0, 401);
        let hello: Value =
            serde_json::from_str(&phone.get("/api/hello").await.text().await.unwrap()).unwrap();
        assert_eq!(hello["paired"], false);
        assert_eq!(hello["lanOperator"], true);
        let path = "/api/lan-operator";
        let bad = phone
            .client
            .post(format!("{}{path}", phone.base))
            .header("origin", "http://unrelated.example")
            .send()
            .await
            .unwrap();
        assert!(!bad.status().is_success());
        assert_eq!(phone.post(path, json!({})).await.0, 200);
        assert!(phone.cookie.is_some());
        assert_eq!(
            phone.ok("access_status", json!({})).await["role"],
            "operator"
        );
        phone.ok("stop_all", json!({})).await;
        assert_eq!(phone.get("/api/events").await.status(), 200);
        for name in [
            "remote_status",
            "create_program",
            "send_command",
            "access_set_password",
        ] {
            assert_eq!(phone.refused(name, json!({})).await.0, 403);
        }
        assert_ne!(phone.call("pendant_output", json!({})).await.0, 200);
    }
    assert_ne!(first.cookie, other.cookie);
    assert!(cell.door.status().await.devices.is_empty());
    assert_eq!(
        first
            .refused("access_unlock", json!({"password":""}))
            .await
            .0,
        403
    );
    cell.engine
        .access_set_password(None, Some("local-test-only"), manual())
        .unwrap();
    assert_eq!(
        first
            .refused("access_unlock", json!({"password":"incorrect-test-value"}))
            .await
            .0,
        403
    );
    assert_eq!(first.refused("remote_status", json!({})).await.0, 403);
    assert_eq!(
        first.ok("access_status", json!({})).await["role"],
        "operator"
    );
    assert_eq!(
        first
            .ok("access_unlock", json!({"password":"local-test-only"}))
            .await["role"],
        "engineer"
    );
    assert_eq!(
        other.ok("access_status", json!({})).await["role"],
        "operator"
    );
    let stale = first.cookie.clone();
    assert_eq!(first.post("/api/forget", json!({})).await.0, 200);
    first.cookie = stale;
    assert_eq!(first.call("access_status", json!({})).await.0, 401);
    other.pair(&cell, "Panel").await;
    assert_eq!(
        other.ok("access_status", json!({})).await["device"],
        "Panel"
    );
    assert_eq!(cell.door.status().await.devices.len(), 1);
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_pairing_nothing_but_the_interface_is_answered() {
    let cell = cell().await;
    let mut stranger = Browser::new(&cell);
    assert_eq!(stranger.post("/api/lan-operator", json!({})).await.0, 401);

    // The interface's files are there, and the page says it is behind the remote door.
    let page = stranger.get("/").await;
    assert_eq!(page.status(), 200);
    assert!(page.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .contains("frame-ancestors 'none'"));
    let text = page.text().await.unwrap();
    assert!(
        text.contains(r#"<meta name="deltax-door" content="remote" />"#),
        "{text}"
    );
    assert_eq!(stranger.get("/assets/app-1a2b.js").await.status(), 200);
    assert_eq!(stranger.get("/assets/missing.js").await.status(), 404);
    assert_eq!(stranger.get("/../data/settings.json").await.status(), 404);
    // A page address of the interface is the interface.
    assert_eq!(stranger.get("/operator").await.status(), 200);

    let hello: Value =
        serde_json::from_str(&stranger.get("/api/hello").await.text().await.unwrap()).unwrap();
    assert_eq!(hello["paired"], false);

    // No call, no events, not even a question.
    for name in ["list_devices", "stop_all", "operator_run", "access_status"] {
        assert_eq!(stranger.call(name, json!({})).await.0, 401, "{name}");
    }
    assert_eq!(stranger.get("/api/events").await.status(), 401);
    assert_eq!(stranger.post("/api/forget", json!({})).await.0, 401);

    // A made-up cookie is no better.
    stranger.cookie = Some(format!("dx_remote={}", "a".repeat(64)));
    assert_eq!(stranger.call("list_devices", json!({})).await.0, 401);
    stranger.cookie = None;

    // A wrong code does not pair, and five of them use the code up. The picture for a phone's
    // camera is there for every address, in the order they are listed.
    let shown = cell.door.start_pairing().await.unwrap();
    let pairing = shown.pairing.unwrap();
    let pictured: Vec<_> = pairing.links.iter().map(|link| link.url.clone()).collect();
    assert_eq!(pictured, shown.urls);
    assert!(pairing.links.iter().all(|l| l.qr_svg.starts_with("<svg")));
    let code = pairing.code;
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let (status, body) = stranger
        .post("/api/pair", json!({ "code": wrong, "name": "x" }))
        .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (403, Some("permissionDenied"))
    );
    assert!(stranger.cookie.is_none());
    cell.door.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_browser_is_an_operator_until_the_engineer_password() {
    let cell = cell().await;
    let mut phone = Browser::new(&cell);
    phone.pair(&cell, "Phone").await;

    let hello: Value =
        serde_json::from_str(&phone.get("/api/hello").await.text().await.unwrap()).unwrap();
    assert_eq!(hello["paired"], true);
    let access = phone.ok("access_status", json!({})).await;
    assert_eq!(
        access,
        json!({ "door": "remote", "role": "operator", "hasPassword": false, "device": "Phone" })
    );

    // An operator reads…
    assert!(phone.ok("list_devices", json!({})).await.is_array());
    assert!(phone.ok("project_info", json!({})).await.is_object());
    phone.ok("wait_until_ready", json!({})).await;
    // …and may stop everything, but does not program, move by hand or change settings.
    phone.ok("stop_all", json!({})).await;
    for (name, args) in [
        (
            "set_var",
            json!({ "name": "A", "value": { "type": "number", "value": 1 }, "persistent": false }),
        ),
        ("create_program", json!({ "name": "x", "source": "G28" })),
        ("send_command", json!({ "device": "robot0", "text": "G28" })),
        (
            "device_action",
            json!({ "device": "robot0", "action": { "type": "jog", "axis": "x", "distance": 10 } }),
        ),
        ("set_settings", json!({ "settings": {} })),
        ("remote_start_pairing", json!({})),
        ("remote_status", json!({})),
        (
            "access_set_password",
            json!({ "current": null, "next": "let me in" }),
        ),
    ] {
        assert_eq!(
            phone.refused(name, args).await,
            (403, "permissionDenied".into()),
            "{name}"
        );
    }
    // What belongs to the computer is refused for everyone.
    for name in [
        "install_update",
        "mcp_set_allow_control",
        "remote_set_enabled",
        "set_line_settings",
    ] {
        assert_eq!(
            phone.refused(name, json!({})).await,
            (422, "unsupported".into()),
            "{name}"
        );
    }
    assert_eq!(phone.refused("no_such_call", json!({})).await.0, 404);

    // Without a password nobody becomes an engineer through the door.
    assert_eq!(
        phone
            .refused("access_unlock", json!({ "password": "" }))
            .await
            .0,
        403
    );
    cell.engine
        .access_set_password(None, Some("open sesame"), manual())
        .unwrap();
    assert_eq!(
        phone
            .refused("access_unlock", json!({ "password": "open sesam" }))
            .await
            .0,
        403
    );
    let access = phone
        .ok("access_unlock", json!({ "password": "open sesame" }))
        .await;
    assert_eq!(access["role"], "engineer");
    assert_eq!(access["hasPassword"], true);

    // Now the engineer's calls work, as a remote person, not as an AI client: "Allow AI
    // control" is off and does not matter.
    assert!(!cell.engine.get_settings().mcp.allow_control);
    phone
        .ok(
            "set_var",
            json!({ "name": "A", "value": { "type": "number", "value": 7 }, "persistent": false }),
        )
        .await;
    assert_eq!(
        cell.engine.get_var("A").unwrap().value.as_number(),
        Some(7.0)
    );
    let made = phone
        .ok(
            "create_program",
            json!({ "name": "Made remotely", "source": "#B = 1" }),
        )
        .await;
    assert_eq!(made["name"], "Made remotely");
    // An engineer sees the door and pairs another browser.
    let status = phone.ok("remote_start_pairing", json!({})).await;
    let code = status["pairing"]["code"].as_str().unwrap().to_string();
    let mut tablet = Browser::new(&cell);
    let (ok, _) = tablet
        .post("/api/pair", json!({ "code": code, "name": "Tablet" }))
        .await;
    assert_eq!(ok, 200);
    // The tablet is an operator: one browser's password does not open another.
    assert_eq!(
        tablet.ok("access_status", json!({})).await["role"],
        "operator"
    );
    assert_eq!(
        phone.ok("remote_status", json!({})).await["devices"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Locking makes an operator again.
    assert_eq!(phone.ok("access_lock", json!({})).await["role"], "operator");
    assert_eq!(
        phone
            .refused("create_program", json!({ "name": "y" }))
            .await,
        (403, "permissionDenied".into())
    );

    // An unpaired browser is out at once.
    let tablet_id = cell
        .door
        .status()
        .await
        .devices
        .into_iter()
        .find(|d| d.name == "Tablet")
        .unwrap()
        .id;
    cell.door.remove_device(&tablet_id).await.unwrap();
    assert_eq!(tablet.call("list_devices", json!({})).await.0, 401);
    // And one that forgets itself too.
    assert_eq!(phone.post("/api/forget", json!({})).await.0, 200);
    assert!(phone.cookie.is_none());
    assert!(cell.door.status().await.devices.is_empty());
    cell.door.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_operator_on_a_phone_runs_and_stops_the_cell() {
    let cell = cell().await;
    // The engineer prepared the cell: one program that keeps running.
    let program = cell
        .engine
        .create_program(
            "Work",
            Some("#Made = 0\nWHILE 1\n#Made = #Made + 1\ndelay(20)\nENDWHILE".to_string()),
            manual(),
        )
        .unwrap();
    cell.engine
        .set_project_start_list(vec![program.id.clone()], manual())
        .unwrap();

    let mut phone = Browser::new(&cell);
    phone.pair(&cell, "Phone").await;

    let started = phone.ok("operator_run", json!({})).await;
    assert_eq!(started.as_array().unwrap().len(), 1);
    let running = || {
        cell.engine
            .list_workers()
            .into_iter()
            .any(|w| w.program == program.id && w.state.is_active())
    };
    assert!(running());
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        cell.engine
            .get_var("Made")
            .unwrap()
            .value
            .as_number()
            .unwrap()
            >= 1.0
    );

    phone.ok("operator_stop", json!({})).await;
    for _ in 0..100 {
        if !running() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!running());

    // The journal says which door it was. It is written just after the worker ends.
    let report = || cell.engine.production_report(0, now_ms() + 1000);
    for _ in 0..100 {
        if report().runs.iter().all(|run| run.ended_at.is_some()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let report = report();
    assert_eq!(report.runs.len(), 1);
    assert_eq!(report.runs[0].door, Door::Remote);
    assert_eq!(report.runs[0].ended_by, Some(Door::Remote));
    cell.door.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_browser_follows_the_events() {
    let cell = cell().await;
    let mut phone = Browser::new(&cell);
    phone.pair(&cell, "Phone").await;

    let mut stream = phone.get("/api/events").await;
    assert_eq!(stream.status(), 200);
    assert!(stream.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));
    let mut seen = String::new();
    let read_until = async |stream: &mut reqwest::Response, seen: &mut String, wanted: &str| {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !seen.contains(wanted) {
                let chunk = stream.chunk().await.unwrap().expect("the stream is open");
                seen.push_str(&String::from_utf8_lossy(&chunk));
            }
        })
        .await
        .unwrap_or_else(|_| panic!("\"{wanted}\" did not arrive; got: {seen}"));
    };
    // The stream says it is open, then carries what happens.
    read_until(&mut stream, &mut seen, "data: []").await;
    cell.engine
        .set_var("Seen", VarValue::Number(42.0), false, manual())
        .unwrap();
    read_until(&mut stream, &mut seen, "\"Seen\"").await;

    // Unpairing ends the stream.
    let id = cell.door.status().await.devices[0].id.clone();
    cell.door.remove_device(&id).await.unwrap();
    cell.engine
        .set_var("Later", VarValue::Number(1.0), false, manual())
        .unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        while let Ok(Some(chunk)) = stream.chunk().await {
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
    })
    .await;
    assert!(
        ended.is_ok(),
        "the stream of an unpaired browser should end"
    );
    assert!(!seen.contains("\"Later\""), "{seen}");
    cell.door.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_web_page_cannot_use_the_cookie() {
    let cell = cell().await;
    let mut phone = Browser::new(&cell);
    phone.pair(&cell, "Phone").await;
    let cookie = phone.cookie.clone().unwrap();
    let send = async |origin: &str| {
        phone
            .client
            .post(format!("{}/api/call", cell.base))
            .header("cookie", &cookie)
            .header("origin", origin)
            .body(json!({ "name": "stop_all" }).to_string())
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    };
    assert_eq!(send("http://evil.example").await, 403);
    assert_eq!(send(&cell.base).await, 200);
    cell.door.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_door_is_closed_until_it_is_switched_on_at_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        data.join("settings.json"),
        r#"{"safety":{"autoProbePorts":false}}"#,
    )
    .unwrap();
    let engine = Engine::with_dirs(data, dir.path().join("projects"))
        .await
        .unwrap();
    let door = RemoteController::new(engine.clone(), deltax_remote::no_assets(), None);
    let status = door.apply().await;
    assert!(
        !status.enabled && !status.running && status.urls.is_empty(),
        "{status:?}"
    );

    // A free port, found by asking for one and letting it go.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    assert_eq!(
        door.set_port(80).await.unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    door.set_port(port).await.unwrap();
    let status = door.set_enabled(true).await.unwrap();
    assert!(status.enabled && status.running, "{status:?}");
    assert_eq!(status.port, port);
    assert!(engine.get_settings().remote.enabled);
    let url = format!("http://127.0.0.1:{port}/api/hello");
    assert_eq!(http().get(&url).send().await.unwrap().status(), 200);
    // Without the interface's files the door says so instead of showing nothing.
    let page = http()
        .get(format!("http://127.0.0.1:{port}/"))
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), 503);

    let status = door.set_enabled(false).await.unwrap();
    assert!(!status.running);
    assert!(http().get(&url).send().await.is_err());

    // Saving the other settings does not open the door, and neither can a remote or AI
    // client.
    let mut settings = engine.get_settings();
    settings.remote.enabled = true;
    assert!(
        !engine
            .set_settings(settings, manual())
            .unwrap()
            .remote
            .enabled
    );
    for origin in [CommandOrigin::Api, CommandOrigin::Mcp] {
        let remote = RemoteSettings {
            enabled: true,
            port,
        };
        assert_eq!(
            engine.set_remote_settings(remote, origin).unwrap_err().code,
            ErrorCode::ConfirmRequired
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_browser_that_reconnects_gets_the_current_state_first() {
    let cell = cell().await;
    let mut phone = Browser::new(&cell);
    phone.pair(&cell, "Phone").await;

    // What `EventSource` does after the Wi-Fi dropped: it says how far it got.
    let mut stream = phone
        .client
        .get(format!("{}/api/events", phone.base))
        .header("cookie", phone.cookie.clone().unwrap())
        .header("last-event-id", "0")
        .send()
        .await
        .unwrap();
    assert_eq!(stream.status(), 200);
    let mut seen = String::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !seen.contains("\"kind\":\"project\"") {
            let chunk = stream.chunk().await.unwrap().expect("the stream is open");
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the current state did not arrive; got: {seen}"));
    assert!(seen.contains("\"kind\":\"cell\""), "{seen}");
    assert!(seen.starts_with("id:") || seen.contains("\nid:"), "{seen}");
}

#[tokio::test(flavor = "multi_thread")]
async fn elbot_home_is_one_confirmed_write_by_the_same_engineer_on_the_same_connection() {
    let cell = cell().await;
    let arm = cell
        .engine
        .start_demo(Some("elbot".into()), manual())
        .await
        .unwrap();
    let id = arm.config.id;
    let other = cell
        .engine
        .start_demo(Some("delta-x-3".into()), manual())
        .await
        .unwrap()
        .config
        .id;
    cell.engine
        .access_set_password(None, Some("test engineer"), manual())
        .unwrap();
    let mut phone = Browser::new(&cell);
    let mut tablet = Browser::new(&cell);
    let target = json!({"device": id});
    let unlock = json!({"password": "test engineer"});
    let review = "review_elbot_home";
    let save = "save_elbot_home";
    let confirm = |nonce: Value| json!({"device": id, "nonce": nonce, "confirmed": true});

    for browser in [&mut phone, &mut tablet] {
        browser.pair(&cell, "Engineer").await;
        for name in [review, save] {
            assert_eq!(browser.refused(name, target.clone()).await.0, 403);
        }
        browser.ok("access_unlock", unlock.clone()).await;
    }
    assert!(cell
        .engine
        .review_elbot_home(&id, CommandOrigin::Mcp)
        .is_err());
    assert_eq!(
        phone.refused(review, json!({"device":other})).await.1,
        "unsupported"
    );
    for name in ["send_command", "send_command_wait"] {
        for line in ["M209", "M84", "M502"] {
            assert_eq!(
                phone
                    .refused(name, json!({"device":id,"text":line}))
                    .await
                    .1,
                "confirmRequired"
            );
        }
    }

    let token = phone.ok(review, target.clone()).await;
    let args = confirm(token);
    assert_eq!(
        tablet.refused(save, args.clone()).await.1,
        "confirmRequired"
    );
    let mut wrong = args.clone();
    wrong["device"] = json!(other);
    assert_eq!(phone.refused(save, wrong).await.1, "confirmRequired");
    assert_eq!(phone.refused(save, args).await.1, "confirmRequired");
    for (key, value) in [("confirmed", json!(false)), ("text", json!("M502"))] {
        let mut args = confirm(phone.ok(review, target.clone()).await);
        args[key] = value;
        assert_eq!(phone.refused(save, args).await.1, "confirmRequired");
    }

    let args = confirm(phone.ok(review, target.clone()).await);
    phone.ok("access_lock", json!({})).await;
    phone.ok("access_unlock", unlock).await;
    assert_eq!(phone.refused(save, args).await.1, "confirmRequired");
    let args = confirm(phone.ok(review, target.clone()).await);
    cell.engine.disconnect_device(&id, manual()).await.unwrap();
    cell.engine.connect_device(&id, manual()).await.unwrap();
    assert_eq!(phone.refused(save, args).await.1, "confirmRequired");

    let args = confirm(phone.ok(review, target.clone()).await);
    phone
        .ok("send_command_wait", json!({"device":id,"text":"M85"}))
        .await;
    assert_eq!(phone.refused(save, args).await.1, "confirmRequired");

    let args = confirm(phone.ok(review, target.clone()).await);
    let record = phone.ok(save, args.clone()).await;
    assert_eq!(record["device"], id);
    assert_eq!(record["origin"]["type"], "api");
    assert_eq!(record["state"], "done");
    assert_eq!(record["text"], "M209");
    assert_eq!(record["replies"], json!(["OK"]));
    assert_eq!(phone.refused(save, args).await.1, "confirmRequired");

    let args = confirm(phone.ok(review, target.clone()).await);
    phone.ok("stop_all", json!({})).await;
    phone.refused(save, args).await;
    phone.refused(review, target).await;
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}

#[tokio::test]
async fn an_unconfirmed_home_review_expires_without_sending_a_command() {
    let cell = cell().await;
    let arm = cell
        .engine
        .start_demo(Some("elbot".into()), manual())
        .await
        .unwrap();
    let id = arm.config.id;
    let review = cell
        .engine
        .review_elbot_home(&id, CommandOrigin::Api)
        .unwrap();
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(31)).await;
    tokio::time::resume();
    let error = cell
        .engine
        .save_elbot_home(review, CommandOrigin::Api)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ConfirmRequired);
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_reviewed_drive_fault_can_be_reset_once_without_resuming() {
    use deltax_sim::{SimOptions, Simulator};
    let cell = cell().await;
    let sim = Simulator::spawn(
        "elbot",
        SimOptions {
            start_homed: false,
            time_scale: 10.0,
        },
    )
    .unwrap();
    let addr = sim.serve_tcp("127.0.0.1:0").await.unwrap();
    let id = cell
        .engine
        .quick_connect(
            LinkConfig::Tcp {
                host: addr.ip().to_string(),
                port: addr.port(),
            },
            Some("elbot".into()),
            manual(),
        )
        .await
        .unwrap()
        .config
        .id;
    let robot = || cell.engine.get_device(&id).unwrap().state.robot.unwrap();
    cell.engine
        .access_set_password(None, Some("test engineer"), manual())
        .unwrap();
    let mut phone = Browser::new(&cell);
    phone.pair(&cell, "Engineer").await;
    let review = "review_elbot_drive_reset";
    let reset = "reset_elbot_drive";
    for name in [review, reset] {
        assert_eq!(phone.refused(name, json!({"device":id})).await.0, 403);
    }
    phone
        .ok("access_unlock", json!({"password":"test engineer"}))
        .await;
    let stale = json!({"device":id,"fault":"wrong node"});
    assert_eq!(
        phone.refused(review, stale.clone()).await.1,
        "confirmRequired"
    );
    sim.set_input("fault", 6.0).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while cell.engine.cell_state().mode != CellMode::Faulted || !robot().stopped {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let fault = robot().drives.unwrap().fault.unwrap();
    assert!(fault.contains("NODE=6"), "{fault}");
    let request = json!({"device":id, "fault":fault});
    assert_eq!(
        phone.refused(review, request.clone()).await.1,
        "cellFaulted"
    );
    cell.engine.cell_reset_fault(true, manual()).unwrap();
    let wait_for_idle = |reported: String| {
        let engine = &cell.engine;
        let device = &id;
        async move {
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    match engine.review_elbot_drive_reset(device, &reported, CommandOrigin::Api) {
                        Ok(_) => break,
                        Err(e) if e.code == ErrorCode::Busy => {
                            tokio::time::sleep(Duration::from_millis(20)).await
                        }
                        Err(e) => panic!("unexpected review error {e:?}"),
                    }
                }
            })
            .await
            .unwrap();
        }
    };
    // The cell fault is visible before its asynchronous stop has settled.
    wait_for_idle(fault.clone()).await;
    assert_eq!(phone.refused(review, stale).await.1, "confirmRequired");
    assert_eq!(
        phone
            .refused("send_command_wait", json!({"device":id,"text":"M208"}))
            .await
            .1,
        "confirmRequired"
    );
    let confirm = |nonce: Value| json!({"device":id,"nonce":nonce,"confirmed":true});
    let args = confirm(phone.ok(review, request.clone()).await);
    assert_eq!(
        phone.refused("save_elbot_home", args.clone()).await.1,
        "confirmRequired"
    );
    assert_eq!(phone.refused(reset, args).await.1, "confirmRequired");
    for (key, value) in [("confirmed", json!(false)), ("text", json!("M209"))] {
        let mut args = confirm(phone.ok(review, request.clone()).await);
        args[key] = value;
        assert_eq!(phone.refused(reset, args).await.1, "confirmRequired");
    }
    let args = confirm(phone.ok(review, request.clone()).await);
    // After reconnect M463 reports the fault flag without the previous code.
    cell.engine.disconnect_device(&id, manual()).await.unwrap();
    cell.engine.connect_device(&id, manual()).await.unwrap();
    let current = robot().drives.unwrap().fault.unwrap();
    assert_eq!(current, "a drive reports a fault");
    if cell.engine.cell_state().fault.is_some() {
        cell.engine.cell_reset_fault(true, manual()).unwrap();
    }
    wait_for_idle(current.clone()).await;
    assert_eq!(phone.refused(reset, args).await.1, "confirmRequired");
    assert_eq!(phone.refused(review, request).await.1, "confirmRequired");
    let request = json!({"device":id,"fault":current});
    let args = confirm(phone.ok(review, request.clone()).await);
    let record = phone.ok(reset, args.clone()).await;
    assert_eq!(record["text"], "M208");
    assert_eq!(record["state"], "done");
    assert_eq!(record["replies"], json!(["DriveFault:ResetOK"]));
    assert_eq!(phone.refused(reset, args).await.1, "confirmRequired");
    assert_eq!(phone.refused(review, request).await.1, "confirmRequired");
    assert!(robot().drives.unwrap().fault.is_none());
    assert!(robot().stopped && !robot().moving);
    assert_ne!(robot().homed, HomeState::Homed);
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn elbot_output_mode_is_read_back_and_bound_to_one_confirmed_bank_change() {
    let cell = cell().await;
    let id = cell
        .engine
        .start_demo(Some("elbot".into()), manual())
        .await
        .unwrap()
        .config
        .id;
    let robot = || cell.engine.get_device(&id).unwrap().state.robot.unwrap();
    cell.engine
        .access_set_password(None, Some("test engineer"), manual())
        .unwrap();
    let mut browser = Browser::new(&cell);
    browser.pair(&cell, "Engineer").await;
    let review = "review_elbot_output_mode";
    let save = "set_elbot_output_mode";
    let query = "send_command_wait";
    let line = |text: &str| json!({"device":id,"text":text});
    let request = |mode: &str| json!({"device":id,"mode":mode});
    let confirm = |nonce: Value| json!({"device":id,"mode":"npn","nonce":nonce,"confirmed":true});
    for name in [review, save] {
        assert_eq!(browser.refused(name, request("npn")).await.0, 403);
    }
    browser
        .ok("access_unlock", json!({"password":"test engineer"}))
        .await;
    assert_eq!(
        browser.refused(query, line("M11 P2")).await.1,
        "confirmRequired"
    );
    assert_eq!(
        browser.refused(review, request("npn")).await.1,
        "confirmRequired"
    );
    let status = browser.ok(query, line("M12")).await;
    assert_eq!(status["state"], "done");
    assert_eq!(status["replies"][0], "DO MODE:1,1,1,1,1,1,1,1");
    assert_eq!(robot().output_mode, Some(ElbotOutputMode::Pnp));
    browser.refused(review, request("pnp")).await;
    browser.refused(review, request("other")).await;
    let args = confirm(browser.ok(review, request("npn")).await);
    browser.ok(query, line("M03 D1 W1")).await;
    browser.refused(save, args).await;
    browser.ok(query, line("M03 P0 W55")).await;
    browser.ok(query, line("M03 D1 W1 T1")).await;
    for (key, value) in [
        ("mode", json!("pnp")),
        ("confirmed", json!(false)),
        ("text", json!("M209")),
    ] {
        let mut args = confirm(browser.ok(review, request("npn")).await);
        args[key] = value;
        browser.refused(save, args).await;
    }
    let mut wrong = confirm(browser.ok(review, request("npn")).await);
    wrong.as_object_mut().unwrap().remove("mode");
    browser.refused("save_elbot_home", wrong).await;
    assert_eq!(robot().outputs[1].value, Some(1.0));
    let args = confirm(browser.ok(review, request("npn")).await);
    let record = browser.ok(save, args.clone()).await;
    assert_eq!(record["text"], "M11 P2");
    assert_eq!(record["replies"][0], "DO MODE ALL:2 SAFE_OFF:1");
    assert_eq!(record["state"], "done");
    assert_eq!(record["replies"][1], "Ok");
    assert_eq!(robot().output_mode, None);
    assert!(robot().outputs.iter().all(|p| p.value == Some(0.0)));
    assert_eq!(robot().flange_outputs[1].value, Some(1.0));
    browser.refused(save, args).await;
    let status = browser.ok(query, line("M12")).await;
    assert_eq!(status["replies"][0], "DO MODE:2,2,2,2,2,2,2,2");
    assert_eq!(status["state"], "done");
    assert_eq!(status["replies"][1], "Ok");
    assert_eq!(robot().output_mode, Some(ElbotOutputMode::Npn));
    let nonce = browser.ok(review, request("pnp")).await;
    let record = browser
        .ok(
            save,
            json!({"device":id,"mode":"pnp","nonce":nonce,"confirmed":true}),
        )
        .await;
    assert_eq!(record["text"], "M11 P1");
    browser.ok(query, line("M12")).await;
    assert_eq!(robot().output_mode, Some(ElbotOutputMode::Pnp));
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_granted_pairing_can_jog_an_elbot_as_operator() {
    let cell = cell().await;
    let mut pad = Browser::new(&cell);
    pad.pair(&cell, "Elbot Touch 1.83").await;
    let id = cell.door.status().await.devices[0].id.clone();
    let mut other = Browser::new(&cell);
    other.pair(&cell, "Elbot Touch 1.83").await;
    assert!(pad.ok("access_lock", json!({})).await["pendantJog"].is_null());
    right(&cell, &id, DeviceGrant::Jog, true).await;
    let access = pad.ok("access_lock", json!({})).await;
    assert_eq!(access["role"], "operator");
    assert_eq!(access["pendantJog"], true);
    assert!(other.ok("access_lock", json!({})).await["pendantJog"].is_null());
    let arm = cell
        .engine
        .start_demo(Some("elbot".into()), manual())
        .await
        .unwrap();
    let request = json!({"request": {"device":arm.config.id,"axis":"x","direction":1,"feed":1}});
    assert_eq!(other.refused("jog_start", request.clone()).await.0, 403);
    assert_eq!(other.refused("pendant_step", request.clone()).await.0, 403);
    assert_eq!(pad.refused("pendant_step", request.clone()).await.0, 403);
    // No Home or drive sample yet.
    assert_eq!(pad.refused("jog_start", request.clone()).await.0, 403);
    for name in [
        "send_command_wait",
        "save_elbot_home",
        "reset_elbot_drive",
        "set_var",
        "set_elbot_output_mode",
    ] {
        assert_eq!(pad.refused(name, json!({})).await.0, 403);
    }
    assert_eq!(
        pad.refused("device_action", json!({"action":{"type":"setOutput"}}))
            .await
            .0,
        403
    );
    assert_eq!(pad.refused("jog_pulse", json!({"lease":1})).await.0, 403);
    right(&cell, &id, DeviceGrant::Jog, false).await;
    assert!(pad.ok("access_lock", json!({})).await["pendantJog"].is_null());
    right(&cell, &id, DeviceGrant::Jog, true).await;
    cell.door.remove_device(&id).await.unwrap();
    assert_eq!(pad.call("access_lock", json!({})).await.0, 401);
    pad.pair(&cell, "Elbot Touch 1.83").await;
    assert!(pad.ok("access_lock", json!({})).await["pendantJog"].is_null());
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}

/// The rights of a pendant are given by an engineer, one device at a time, and end with the
/// pairing.
#[tokio::test(flavor = "multi_thread")]
async fn rights_are_given_and_taken_by_an_engineer() {
    let cell = cell().await;
    cell.engine
        .access_set_password(None, Some("test engineer"), manual())
        .unwrap();
    let mut pad = Browser::new(&cell);
    pad.pair(&cell, "Pendant").await;
    let id = cell.door.status().await.devices[0].id.clone();
    let all = json!(["programs", "jog", "outputs", "jog"]);
    let give = json!({ "id": id, "grants": all });
    assert_eq!(pad.refused("remote_set_grants", give.clone()).await.0, 403);

    let mut engineer = Browser::new(&cell);
    engineer.pair(&cell, "Laptop").await;
    engineer
        .ok("access_unlock", json!({"password":"test engineer"}))
        .await;
    let status = engineer.ok("remote_set_grants", give).await;
    assert_eq!(
        status["devices"][0]["grants"],
        json!(["jog", "outputs", "programs"])
    );
    // Without Jog there are no others, and another device must wait its turn.
    let laptop = cell.door.status().await.devices[1].id.clone();
    let both = json!({ "id": laptop, "grants": ["jog"] });
    let refused = engineer.refused("remote_set_grants", both.clone()).await;
    assert_eq!(refused.1, "conflict");
    engineer
        .ok(
            "remote_set_grants",
            json!({ "id": id, "grants": ["outputs"] }),
        )
        .await;
    assert!(cell.door.status().await.devices[0].grants.is_empty());
    engineer.ok("remote_set_grants", both).await;

    // Being an engineer gives no right: a pendant's call asks for its own.
    for name in [
        "pendant_output",
        "pendant_teach",
        "pendant_connect",
        "pendant_run",
    ] {
        assert_eq!(engineer.refused(name, json!({})).await.0, 403, "{name}");
    }
    // Gone with the pairing.
    cell.door.remove_device(&laptop).await.unwrap();
    engineer.pair(&cell, "Laptop").await;
    assert!(cell
        .door
        .status()
        .await
        .devices
        .iter()
        .all(|d| d.grants.is_empty()));
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}

/// Until now a pendant's rights were six files with its id. They are taken over once.
#[tokio::test(flavor = "multi_thread")]
async fn the_old_right_files_are_taken_over_once() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        data.join("remote.json"),
        r#"{"version":1,"devices":[
            {"id":"a1","name":"Pendant","token":"00","pairedAt":1},
            {"id":"b2","name":"Phone","token":"01","pairedAt":2}]}"#,
    )
    .unwrap();
    let file = |name: &str| data.join(format!("elbot-pendant{name}.id"));
    std::fs::write(file(""), "a1\n").unwrap();
    std::fs::write(file("-io"), "a1").unwrap();
    std::fs::write(file("-motors"), "b2").unwrap();
    let engine = Engine::with_dirs(data.clone(), dir.path().join("projects"))
        .await
        .unwrap();
    let door = || {
        RemoteController::new(
            engine.clone(),
            assets_from_dir(dir.path().to_path_buf()),
            Some(Headless { port: Some(0) }),
        )
    };
    let devices = door().status().await.devices;
    assert_eq!(
        devices[0].grants,
        vec![DeviceGrant::Jog, DeviceGrant::Outputs]
    );
    assert!(devices[1].grants.is_empty());
    assert!(!file("").exists() && !file("-io").exists() && !file("-motors").exists());
    // A file made later does nothing.
    std::fs::write(file("-link"), "a1").unwrap();
    let again = door().status().await.devices;
    assert_eq!(again[0].grants, devices[0].grants);
    engine.shutdown().await;
}

/// A detector's command is any program of the computer: a browser cannot allow one, engineer
/// or not. Neither can it try the operator PIN.
#[tokio::test(flavor = "multi_thread")]
async fn an_engineer_browser_cannot_allow_a_detector() {
    let cell = cell().await;
    cell.engine
        .access_set_password(None, Some("test engineer"), manual())
        .unwrap();
    let mut laptop = Browser::new(&cell);
    laptop.pair(&cell, "Laptop").await;
    laptop
        .ok("access_unlock", json!({"password":"test engineer"}))
        .await;
    for name in [
        "vision_allow_detector",
        "vision_create_detector",
        "check_operator_pin",
    ] {
        let refused = laptop.refused(name, json!({"job":"job1","pin":"1"})).await;
        assert_eq!(refused, (422, "unsupported".to_string()), "{name}");
    }
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}

/// One accepted call for each right of a pendant, on a simulated Elbot. What the controller's
/// own code sends is played in `pendant_controller` below, which needs its host build.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_right_of_a_pendant_lets_its_own_calls_through() {
    let cell = cell().await;
    let arm = cell
        .engine
        .start_demo(Some("elbot".into()), manual())
        .await
        .unwrap();
    let id = arm.config.id.clone();
    let robot = || cell.engine.get_device(&id).unwrap().state.robot.unwrap();
    let mut pad = Browser::new(&cell);
    pad.pair(&cell, "Pendant").await;
    let paired = cell.door.status().await.devices[0].id.clone();
    pad.ok(
        "device_action",
        json!({"device":id,"action":{"type":"home"}}),
    )
    .await;
    // Where it can step in every direction, with the drives read.
    cell.engine
        .device_action(
            &id,
            DeviceAction::MoveTo {
                target: PositionTarget {
                    x: Some(0.0),
                    y: Some(700.0),
                    z: Some(600.0),
                    v: Some(0.0),
                    ..Default::default()
                },
                relative: false,
                motion: Some(MotionParams {
                    feed: Some(300.0),
                    accel: Some(3000.0),
                    ..Default::default()
                }),
            },
            manual(),
        )
        .await
        .unwrap();
    cell.engine
        .send_command_wait(&id, "M463", manual(), None)
        .await
        .unwrap();
    let only = json!({"device":id});
    let endpoint =
        json!({"device":id,"project":cell.engine.project_info().path,"link":arm.config.link});

    // Jog: a step, and a hold that ends on release.
    let step = json!({"request":{"device":id,"axis":"x","direction":1,"feed":5}});
    assert_eq!(pad.refused("pendant_step", step.clone()).await.0, 403);
    right(&cell, &paired, DeviceGrant::Jog, true).await;
    let x = robot().position.unwrap().x;
    pad.ok("pendant_step", step.clone()).await;
    assert!((robot().position.unwrap().x - x - 1.0).abs() < 0.02);
    let lease = pad.ok("jog_start", step).await["id"].clone();
    pad.ok("jog_pulse", json!({"lease":lease})).await;
    pad.ok("jog_stop", json!({"lease":lease})).await;
    while robot().moving || cell.engine.get_device(&id).unwrap().queue.pending > 0 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Teach: the measured position, marked as this arm's.
    let p = robot().position.unwrap();
    let mut teach = endpoint.clone();
    teach["point"] = json!(1);
    teach["shown"] = json!([p.x, p.y, p.z, p.w, p.u, p.v]);
    assert_eq!(pad.refused("pendant_teach", teach.clone()).await.0, 403);
    right(&cell, &paired, DeviceGrant::Teach, true).await;
    pad.ok("pendant_teach", teach).await;
    let taught = cell.engine.get_var("P1").unwrap();
    assert_eq!(taught.taught_by.as_ref(), Some(&id));

    // Outputs: the type is read first, then one pin is switched.
    let output = json!({"device":id,"bank":0,"index":1,"on":true,"previous":-1,"mode":"pnp"});
    assert_eq!(pad.refused("pendant_output", output.clone()).await.0, 403);
    right(&cell, &paired, DeviceGrant::Outputs, true).await;
    pad.ok("pendant_read_mode", only.clone()).await;
    pad.ok("pendant_output", output).await;
    assert_eq!(robot().outputs[1].value, Some(1.0));

    // Programs: a saved one, tried first, then run from its beginning.
    let program = cell
        .engine
        .create_program("Lift", Some("G01 Z605 F50\nG01 Z600".into()), manual())
        .unwrap();
    let mut run = endpoint.clone();
    run["program"] = json!(program.id);
    run["title"] = json!(program.name);
    run["revision"] = json!(program.revision);
    assert_eq!(pad.refused("pendant_run", run.clone()).await.0, 403);
    right(&cell, &paired, DeviceGrant::Programs, true).await;
    assert_eq!(pad.ok("pendant_dry_run", run.clone()).await, json!(true));
    pad.ok("pendant_run", run).await;
    let ended = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let worker = cell.engine.list_workers().into_iter().next().unwrap();
            if !worker.state.is_active() && cell.engine.cell_state().running.is_empty() {
                return worker;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the program ends");
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);

    // Motors: released after a review, then held again.
    assert_eq!(
        pad.refused("pendant_review_release", only.clone()).await.0,
        403
    );
    right(&cell, &paired, DeviceGrant::Motors, true).await;
    let nonce = pad.ok("pendant_review_release", only.clone()).await;
    pad.ok(
        "pendant_release",
        json!({"device":id,"nonce":nonce,"supported":true,"confirmed":true}),
    )
    .await;
    assert_eq!(robot().motors_enabled, Some(false));
    pad.ok("pendant_hold_motors", only).await;
    assert_eq!(robot().motors_enabled, Some(true));

    // Link: closed and opened again.
    assert_eq!(
        pad.refused("pendant_disconnect", endpoint.clone()).await.0,
        403
    );
    right(&cell, &paired, DeviceGrant::Link, true).await;
    pad.ok("pendant_disconnect", endpoint.clone()).await;
    pad.ok("pendant_connect", endpoint).await;
    assert_eq!(
        cell.engine.get_device(&id).unwrap().connection,
        ConnectionState::Connected
    );
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}

// Run via tools/elbot-pendant/tests/check.sh with the ESP-IDF cJSON sources.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires the host build of the ESP32 controller"]
async fn pendant_controller() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let cell = cell().await;
    let arm = cell
        .engine
        .start_demo(Some("elbot".into()), manual())
        .await
        .unwrap();
    let id = arm.config.id;
    cell.engine
        .access_set_password(None, Some("test engineer"), manual())
        .unwrap();
    let mut remote = Browser::new(&cell);
    remote.pair(&cell, "Simulated pendant").await;
    remote
        .ok("access_unlock", json!({"password":"test engineer"}))
        .await;
    let mut pad = Browser::new(&cell);
    pad.pair(&cell, "Operator pendant").await;
    assert_eq!(pad.ok("access_lock", json!({})).await["role"], "operator");
    for enabled in [true, false] {
        pad.refused(
            "device_action",
            json!({"device":id,"action":{"type":"setMotors","enabled":enabled}}),
        )
        .await;
    }
    pad.ok(
        "device_action",
        json!({"device":id,"action":{"type":"home"}}),
    )
    .await;
    cell.engine
        .device_action(
            &id,
            DeviceAction::MoveTo {
                target: PositionTarget {
                    x: Some(0.0),
                    y: Some(700.0),
                    z: Some(600.0),
                    v: Some(0.0),
                    ..Default::default()
                },
                relative: false,
                motion: Some(MotionParams {
                    feed: Some(300.0),
                    accel: Some(3000.0),
                    ..Default::default()
                }),
            },
            manual(),
        )
        .await
        .unwrap();
    remote
        .ok("send_command_wait", json!({"device":id, "text":"M463"}))
        .await;
    remote
        .ok("send_command_wait", json!({"device":id, "text":"M12"}))
        .await;
    let paired = cell
        .door
        .status()
        .await
        .devices
        .into_iter()
        .find(|d| d.name == "Operator pendant")
        .unwrap();
    right(&cell, &paired.id, DeviceGrant::Jog, true).await;
    let access = pad.ok("access_lock", json!({})).await;
    assert_eq!(access["role"], "operator");
    assert_eq!(access["pendantJog"], true);
    assert!(access.get("pendantIo").is_none());
    let output = json!({"device":id,"bank":0,"index":1,"on":true,"previous":-1,"mode":"pnp"});
    assert_eq!(pad.refused("pendant_output", output.clone()).await.0, 403);
    pad.refused("pendant_read_mode", json!({"device":id})).await;
    right(&cell, &paired.id, DeviceGrant::Outputs, true).await;
    let access = pad.ok("access_lock", json!({})).await;
    assert_eq!(access["role"], "operator");
    assert_eq!(access["pendantIo"], true);
    assert!(access.get("pendantMotors").is_none());
    let target = json!({"device":id});
    pad.refused("pendant_review_release", target.clone()).await;
    pad.refused("pendant_hold_motors", target.clone()).await;
    right(&cell, &paired.id, DeviceGrant::Motors, true).await;
    let access = pad.ok("access_lock", json!({})).await;
    assert_eq!(access["role"], "operator");
    assert_eq!(access["pendantMotors"], true);
    pad.refused("pendant_hold_motors", target.clone()).await;
    pad.refused("send_command_wait", json!({"device":id,"text":"M84"}))
        .await;
    pad.refused(
        "device_action",
        json!({"device":id,"action":{"type":"setMotors","enabled":false}}),
    )
    .await;
    let mut other = Browser::new(&cell);
    other.pair(&cell, "Operator pendant").await;
    assert!(other
        .ok("access_lock", json!({}))
        .await
        .get("pendantMotors")
        .is_none());
    other
        .refused("pendant_review_release", target.clone())
        .await;
    pad.refused("pendant_review_release", json!({"device":id,"text":"M84"}))
        .await;
    pad.refused("pendant_review_release", json!({"device":"wrong"}))
        .await;
    other.refused("pendant_output", output.clone()).await;
    other
        .refused("pendant_read_mode", json!({"device":id}))
        .await;
    pad.refused("pendant_read_mode", json!({"device":id,"text":"M84"}))
        .await;
    pad.refused(
        "device_action",
        json!({"device":id,"action":{"type":"setOutput","index":1,"analog":false,"value":1}}),
    )
    .await;
    pad.refused("send_command_wait", json!({"device":id,"text":"M03 D1 W1"}))
        .await;
    for (key, value) in [
        ("index", json!(8)),
        ("bank", json!(2)),
        ("device", json!("different")),
        ("analog", json!(true)),
        ("mode", json!("npn")),
        ("previous", json!(1)),
        ("on", json!(2)),
        ("text", json!("M84")),
    ] {
        let mut bad = output.clone();
        bad[key] = value;
        pad.refused("pendant_output", bad).await;
    }
    pad.refused(
        "pendant_output",
        json!({"device":id,"bank":1,"index":2,"previous":-1,"on":true}),
    )
    .await;
    right(&cell, &paired.id, DeviceGrant::Outputs, false).await;
    pad.refused("pendant_output", output).await;
    right(&cell, &paired.id, DeviceGrant::Outputs, true).await;
    for (field, bad) in [
        ("device", json!("another")),
        ("feed", json!(21)),
        ("direction", json!(0)),
        ("joint", json!(7)),
        ("toolFrame", json!(true)),
    ] {
        let mut request = json!({"device":id,"axis":"x","direction":1,"feed":1});
        request[field] = bad;
        assert_eq!(
            pad.refused("jog_start", json!({"request":request})).await.0,
            403
        );
    }
    for request in [
        json!({"device":id,"axis":"w","direction":1,"feed":10}),
        json!({"device":id,"axis":"v","direction":1,"feed":20}),
        json!({"device":id,"axis":"x","joint":1,"direction":1,"feed":20}),
        json!({"device":id,"axis":"z","direction":-1,"feed":20,"toolFrame":true}),
    ] {
        assert_eq!(
            pad.refused("jog_start", json!({"request":request})).await.0,
            403
        );
    }
    let mut child = Command::new(std::env::var("DX_TEST_PENDANT").unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let endpoint =
        json!({"device":id,"project":cell.engine.project_info().path,"link":arm.config.link});
    let mut teach = endpoint.clone();
    let p = cell
        .engine
        .get_device(&id)
        .unwrap()
        .state
        .robot
        .unwrap()
        .position
        .unwrap();
    teach["point"] = json!(16);
    teach["shown"] = json!([p.x + 0.01, p.y, p.z, p.w, p.u, p.v]);
    pad.refused("pendant_teach", teach.clone()).await;
    pad.refused("pendant_disconnect", endpoint.clone()).await;
    right(&cell, &paired.id, DeviceGrant::Teach, true).await;
    pad.refused("pendant_disconnect", endpoint.clone()).await;
    right(&cell, &paired.id, DeviceGrant::Link, true).await;
    let access = pad.ok("access_lock", json!({})).await;
    assert_eq!(access["pendantTeach"], true);
    assert_eq!(access["pendantLink"], true);
    assert_eq!(access["role"], "operator");
    for name in ["connect_device", "disconnect_device", "set_var"] {
        assert_eq!(pad.refused(name, json!({"id":id})).await.0, 403);
    }
    other.refused("pendant_teach", teach.clone()).await;
    other.refused("pendant_disconnect", endpoint.clone()).await;
    for (key, value) in [
        ("point", json!(0)),
        ("point", json!(17)),
        ("shown", json!([p.x + 1., p.y, p.z, p.w, p.u, p.v])),
        ("value", json!("x")),
    ] {
        let mut bad = teach.clone();
        bad[key] = value;
        pad.refused("pendant_teach", bad).await;
    }
    for (key, value) in [
        ("device", json!("wrong")),
        ("project", json!("wrong")),
        ("link", json!({"type":"simulated","model":"wrong"})),
        ("extra", json!(true)),
    ] {
        let mut bad = endpoint.clone();
        bad[key] = value;
        pad.refused("pendant_disconnect", bad).await;
    }
    pad.ok("pendant_teach", teach.clone()).await;
    let saved = cell.engine.get_var("P16").unwrap();
    assert_eq!(saved.taught_by.as_deref(), json!(id).as_str());
    assert!(saved.persistent);
    assert_eq!(
        saved.value,
        VarValue::Point3(Point3 {
            x: p.x,
            y: p.y,
            z: p.z,
            w: p.w,
            u: p.u,
            v: p.v
        })
    );
    cell.engine
        .set_var(
            "P16",
            VarValue::Point3(Point3::at(1., 2., 3.)),
            true,
            manual(),
        )
        .unwrap();
    pad.ok("pendant_teach", teach.clone()).await;
    assert_eq!(cell.engine.get_var("P16").unwrap().value, saved.value);
    cell.engine
        .set_var("P15", VarValue::Number(3.), true, manual())
        .unwrap();
    let mut conflict = teach.clone();
    conflict["point"] = json!(15);
    pad.refused("pendant_teach", conflict).await;
    assert_eq!(
        cell.engine.get_var("P15").unwrap().value,
        VarValue::Number(3.)
    );
    right(&cell, &paired.id, DeviceGrant::Teach, false).await;
    pad.refused("pendant_teach", teach.clone()).await;
    right(&cell, &paired.id, DeviceGrant::Teach, true).await;
    assert!(pad
        .ok("access_lock", json!({}))
        .await
        .get("pendantPrograms")
        .is_none());
    right(&cell, &paired.id, DeviceGrant::Programs, true).await;
    let access = pad.ok("access_lock", json!({})).await;
    assert_eq!(access["role"], "operator");
    assert_eq!(access["pendantPrograms"], true);
    assert!(other
        .ok("access_lock", json!({}))
        .await
        .get("pendantPrograms")
        .is_none());
    for op in [
        "run_program",
        "finish_program",
        "dry_run",
        "create_program",
        "save_program",
    ] {
        assert_eq!(pad.refused(op, json!({})).await.0, 403);
    }
    let mut legacy_pulse = true;
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let req: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let name = req["name"].as_str().unwrap();
        assert!(matches!(
            name,
            "project_info"
                | "cell_state"
                | "list_devices"
                | "pendant_review_release"
                | "pendant_release"
                | "pendant_hold_motors"
                | "pendant_teach"
                | "pendant_connect"
                | "pendant_disconnect"
                | "pendant_run"
                | "pendant_finish"
                | "pendant_dry_run"
                | "gscript_validate"
                | "list_programs"
                | "list_vars"
                | "create_program"
                | "dry_run"
                | "log_query"
                | "pendant_read_mode"
                | "pendant_output"
                | "pendant_step"
                | "jog_start"
                | "jog_pulse"
                | "jog_stop"
                | "device_action"
                | "set_var"
        ));
        if matches!(name, "pendant_run" | "pendant_dry_run" | "pendant_finish") {
            let args = &req["args"];
            other.refused(name, args.clone()).await;
            right(&cell, &paired.id, DeviceGrant::Programs, false).await;
            pad.refused(name, args.clone()).await;
            right(&cell, &paired.id, DeviceGrant::Programs, true).await;
            for (key, value) in [
                ("project", json!("stale")),
                ("program", json!("other")),
                ("source", json!("G28")),
                ("fromLine", json!(3)),
                ("options", json!({})),
            ] {
                let mut bad = args.clone();
                bad[key] = value;
                pad.refused(name, bad).await;
            }
            if name != "pendant_finish" {
                for (key, value) in [
                    ("device", json!("other")),
                    ("title", json!("stale")),
                    ("revision", json!(99999)),
                ] {
                    let mut bad = args.clone();
                    bad[key] = value;
                    pad.refused(name, bad).await;
                }
                assert!(cell.engine.cell_state().running.is_empty());
            } else {
                assert_eq!(
                    cell.engine.cell_state().running,
                    vec![args["program"].as_str().unwrap()]
                );
            }
        }
        if name == "pendant_disconnect" {
            let robot = cell.engine.get_device(&id).unwrap().state.robot.unwrap();
            assert_eq!(robot.outputs[1].value, Some(0.0));
        }
        if name == "pendant_connect" {
            other.refused(name, endpoint.clone()).await;
            right(&cell, &paired.id, DeviceGrant::Link, false).await;
            pad.refused(name, endpoint.clone()).await;
            right(&cell, &paired.id, DeviceGrant::Link, true).await;
        }
        if name == "jog_pulse" && legacy_pulse {
            pad.refused("pendant_disconnect", endpoint.clone()).await;
            pad.refused("pendant_teach", teach.clone()).await;
            pad.refused("pendant_review_release", target.clone()).await;
            pad.refused("pendant_read_mode", json!({"device":id})).await;
            pad.refused(
                "pendant_output",
                json!({"device":id,"bank":0,"index":1,"previous":-1,"on":true,"mode":"pnp"}),
            )
            .await;
        }
        if name == "pendant_review_release" {
            remote.refused(name, target.clone()).await;
            let engineer = cell
                .door
                .status()
                .await
                .devices
                .into_iter()
                .find(|d| d.name == "Simulated pendant")
                .unwrap();
            // One device at a time holds rights.
            let held = cell
                .door
                .status()
                .await
                .devices
                .into_iter()
                .find(|d| d.id == paired.id)
                .unwrap()
                .grants;
            cell.door.set_grants(&paired.id, vec![]).await.unwrap();
            right(&cell, &engineer.id, DeviceGrant::Jog, true).await;
            let nonce = remote.ok(name, target.clone()).await;
            let mut check = json!({"nonce":nonce,"supported":false,"confirmed":true,"device":id});
            remote.refused("pendant_release", check.clone()).await;
            check["supported"] = json!(true);
            remote.refused("pendant_release", check).await;
            cell.door.set_grants(&engineer.id, vec![]).await.unwrap();
            cell.door.set_grants(&paired.id, held).await.unwrap();
            let release = "pendant_release";
            for field in ["supported", "confirmed", "extra", "lock", "revoke"] {
                let nonce = pad.ok(name, target.clone()).await;
                let valid = json!({"nonce":nonce,"supported":true,"confirmed":true,"device":id});
                let mut invalid = valid.clone();
                match field {
                    "lock" => {
                        pad.ok("access_lock", json!({})).await;
                    }
                    "revoke" => right(&cell, &paired.id, DeviceGrant::Motors, false).await,
                    _ => invalid[field] = json!(false),
                }
                pad.refused(release, invalid).await;
                right(&cell, &paired.id, DeviceGrant::Motors, true).await;
                pad.refused(release, valid).await;
            }
        }
        if name == "pendant_release" {
            other.refused(name, req["args"].clone()).await;
        }
        if name == "pendant_hold_motors" {
            other.refused(name, target.clone()).await;
            pad.refused(name, json!({"device":id,"enabled":false}))
                .await;
            pad.refused(name, json!({"device":"wrong"})).await;
            right(&cell, &paired.id, DeviceGrant::Motors, false).await;
            pad.refused(name, target.clone()).await;
            right(&cell, &paired.id, DeviceGrant::Motors, true).await;
        }
        let home = name == "device_action" && req["args"]["action"]["type"] == "home";
        let client = if matches!(
            name,
            "project_info"
                | "list_devices"
                | "cell_state"
                | "pendant_review_release"
                | "pendant_release"
                | "pendant_hold_motors"
                | "pendant_teach"
                | "pendant_connect"
                | "pendant_disconnect"
                | "pendant_run"
                | "pendant_finish"
                | "pendant_dry_run"
                | "jog_start"
                | "jog_stop"
                | "jog_pulse"
                | "pendant_read_mode"
                | "pendant_output"
                | "pendant_step"
        ) || home
        {
            &mut pad
        } else {
            &mut remote
        };
        let mut args = req["args"].clone();
        // Exercise the original null acknowledgement as well as live feedback.
        let legacy = name == "jog_pulse" && legacy_pulse;
        if legacy {
            legacy_pulse = false;
            assert_eq!(args["readout"], true);
            args.as_object_mut().unwrap().remove("readout");
        }
        let body = client.ok(name, args).await;
        if legacy {
            assert!(body.is_null());
        }
        writeln!(stdin, "{body}").unwrap();
    }
    assert!(child.wait().unwrap().success());
    assert_eq!(pad.ok("access_status", json!({})).await["role"], "operator");
    for key in ["P1", "P2", "P16"] {
        let point = cell.engine.get_var(key).unwrap();
        assert!(point.persistent && matches!(point.value, VarValue::Point3(_)));
    }
    let robot = cell.engine.get_device(&id).unwrap().state.robot.unwrap();
    assert!(!robot.moving);
    assert!(robot.homed == HomeState::Homed);
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}

#[tokio::test]
async fn only_an_engineer_can_rename_a_point_across_programs() {
    let cell = cell().await;
    let mut phone = Browser::new(&cell);
    phone.pair(&cell, "Teach").await;
    let point = Point3::at(1.0, 2.0, 3.0);
    cell.engine
        .set_var("D1", VarValue::Point3(point), true, manual())
        .unwrap();
    let stamp = cell.engine.get_var("D1").unwrap().updated_at;
    let meta = cell
        .engine
        .create_program("Rename", Some("MOVE #D1".into()), manual())
        .unwrap();
    let args = json!({"old":"D1","new":"Pick","updatedAt":stamp,"point":point});
    assert_eq!(phone.refused("rename_point", args.clone()).await.0, 403);
    cell.engine
        .access_set_password(None, Some("local-test-only"), manual())
        .unwrap();
    phone
        .ok("access_unlock", json!({"password":"local-test-only"}))
        .await;
    assert_eq!(phone.ok("rename_point", args).await, 1);
    assert_eq!(
        phone.ok("get_program", json!({"id":meta.id})).await["source"],
        "MOVE #Pick"
    );
    assert!(cell.engine.get_var("D1").is_err());
    assert_eq!(
        cell.engine.get_var("Pick").unwrap().value,
        VarValue::Point3(point)
    );
    cell.door.shutdown().await;
    cell.engine.shutdown().await;
}
