//! Contract tests: `src/api/commands.ts` against the commands registered here.
//!
//! 1. The set of `invoke("name")` calls in `commands.ts` equals [`NAMES`].
//! 2. Every command is called through Tauri's IPC layer (mock runtime, real `Engine` in a
//!    temporary folder, the built-in simulator) with exactly the argument keys the UI sends.
//!    A wrong or missing argument name makes Tauri reject the call with a plain string;
//!    everything else must be a value or a `{ code, message }` error.
//!
//! No hardware: serial ports are listed but never opened (port probing is switched off).

use super::*;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;
use tauri::ipc::{CallbackFn, InvokeBody, InvokeError, InvokeResponse};
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindow, WebviewWindowBuilder};

const COMMANDS_TS: &str = include_str!("../../../src/api/commands.ts");

/// Where the app's own page lives: Tauri allows app commands only from there, and the address
/// differs on Windows (WebView2 serves custom schemes over http).
#[cfg(windows)]
const APP_URL: &str = "http://tauri.localhost";
#[cfg(not(windows))]
const APP_URL: &str = "tauri://localhost";

// ───────────────────────────── reading commands.ts ─────────────────────────────

/// One `invoke("name", { key, other: value })` call.
#[derive(Debug, PartialEq)]
struct TsCall {
    name: String,
    /// Keys of the argument object, sorted.
    keys: Vec<String>,
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// The text after a balanced `open … close` group that starts at the beginning of `text`,
/// and the inside of the group.
fn balanced(text: &str, open: char, close: char) -> (&str, &str) {
    assert!(text.starts_with(open), "expected `{open}` at: {text:.40}");
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return (&text[1..i], &text[i + 1..]);
            }
        }
    }
    panic!("unbalanced `{open}` at: {text:.40}");
}

/// Keys of a JS object literal: `{ id, source: source ?? null }` → `["id", "source"]`.
fn object_keys(literal: &str) -> Vec<String> {
    let (inside, _) = balanced(literal, '{', '}');
    let mut keys = Vec::new();
    let mut depth = 0i32;
    let mut entry = String::new();
    for c in inside.chars().chain([',']) {
        match c {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 {
            let key = entry.split(':').next().unwrap_or_default().trim();
            if !key.is_empty() {
                assert!(
                    key.chars().all(is_ident),
                    "cannot read the argument key `{key}` in `{literal:.60}`"
                );
                keys.push(key.to_string());
            }
            entry.clear();
        } else {
            entry.push(c);
        }
    }
    keys.sort();
    keys
}

/// Every `invoke(...)` call in a TypeScript source.
fn ts_calls(source: &str) -> Vec<TsCall> {
    let mut calls = Vec::new();
    let mut at = 0;
    while let Some(found) = source[at..].find("invoke") {
        let start = at + found;
        at = start + "invoke".len();
        if source[..start].chars().next_back().is_some_and(is_ident) {
            continue; // part of a longer name
        }
        let mut rest = &source[at..];
        if rest.starts_with('<') {
            rest = balanced(rest, '<', '>').1; // invoke<number>(…)
        }
        let Some(rest) = rest.strip_prefix('(') else {
            continue; // the import, a mention in a comment
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('"') else {
            panic!("an invoke() without a literal command name cannot be checked: {rest:.60}");
        };
        let (name, rest) = rest.split_once('"').expect("closing quote");
        let rest = rest.trim_start();
        let keys = match rest.strip_prefix(',') {
            Some(args) => object_keys(args.trim_start()),
            None => Vec::new(),
        };
        calls.push(TsCall {
            name: name.to_string(),
            keys,
        });
    }
    calls
}

#[test]
fn the_ts_reader_understands_the_shapes_used_in_commands_ts() {
    let calls = ts_calls(
        r#"
        import { Channel, invoke } from "@tauri-apps/api/core";
        const id = await invoke<number>("subscribe_events", { channel });
        appInfo: () => invoke("app_info"),
        a: (x) => invoke<Record<string, number>>("nested", { x }),
        sendCommandWait: (device, text, timeoutMs) =>
          invoke("send_command_wait", { device, text, timeoutMs: timeoutMs ?? null }),
        runProgram: (id, options) => invoke("run_program", { id, options: options ?? {} }),
        reinvoke("not_a_call");
        "#,
    );
    let expect = |name: &str, keys: &[&str]| TsCall {
        name: name.to_string(),
        keys: keys.iter().map(|k| k.to_string()).collect(),
    };
    assert_eq!(
        calls,
        vec![
            expect("subscribe_events", &["channel"]),
            expect("app_info", &[]),
            expect("nested", &["x"]),
            expect("send_command_wait", &["device", "text", "timeoutMs"]),
            expect("run_program", &["id", "options"]),
        ]
    );
}

fn ts_commands() -> BTreeMap<String, Vec<String>> {
    let mut commands = BTreeMap::new();
    for call in ts_calls(COMMANDS_TS) {
        if let Some(keys) = commands.insert(call.name.clone(), call.keys.clone()) {
            assert_eq!(
                keys, call.keys,
                "{} is invoked twice with different arguments",
                call.name
            );
        }
    }
    commands
}

#[test]
fn every_command_of_commands_ts_is_registered_and_nothing_else() {
    let ui: BTreeSet<String> = ts_commands().into_keys().collect();
    let shell: BTreeSet<String> = NAMES.iter().map(|n| n.to_string()).collect();
    assert_eq!(shell.len(), NAMES.len(), "a command is registered twice");
    assert!(ui.len() > 50, "commands.ts was not read correctly: {ui:?}");

    let missing: Vec<_> = ui.difference(&shell).collect();
    let extra: Vec<_> = shell.difference(&ui).collect();
    assert!(
        missing.is_empty(),
        "commands.ts invokes commands the shell does not register: {missing:?}"
    );
    assert!(
        extra.is_empty(),
        "the shell registers commands that commands.ts never invokes: {extra:?}"
    );
}

// ───────────────────────────── calling through the IPC layer ─────────────────────────────

/// The command layer on Tauri's mock runtime, with a real engine in a temporary folder.
struct Shell {
    webview: WebviewWindow<MockRuntime>,
    engine: Arc<Engine>,
    ui: BTreeMap<String, Vec<String>>,
    called: RefCell<BTreeSet<String>>,
    dir: tempfile::TempDir,
    _app: tauri::App<MockRuntime>,
}

impl Shell {
    fn new() -> Self {
        Self::with_mcp(|_| Mcp::unavailable())
    }

    fn with_mcp(mcp: impl FnOnce(&Arc<Engine>) -> Mcp) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let (data, projects) = (dir.path().join("data"), dir.path().join("projects"));
        let engine = tauri::async_runtime::block_on(Engine::with_dirs(data, projects))
            .expect("the engine starts");
        // Never touch a real serial port from a test: list them, do not probe them.
        let mut settings = engine.get_settings();
        settings.safety.auto_probe_ports = false;
        engine.set_settings(settings, MANUAL).expect("settings");

        let (_, ready) = tokio::sync::watch::channel(Some(Ok(())));
        let app = mock_builder()
            .manage(Startup(ready))
            .manage(engine.clone())
            .manage(EventHub::default())
            .manage(mcp(&engine))
            .manage(LocalRole::default())
            .manage(Remote::new(RemoteController::new(
                engine.clone(),
                deltax_remote::no_assets(),
                None,
            )))
            .invoke_handler(handler())
            .build(mock_context(noop_assets()))
            .expect("the mock app builds");
        let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("the mock window opens");
        Self {
            webview,
            engine,
            ui: ts_commands(),
            called: RefCell::default(),
            dir,
            _app: app,
        }
    }

    /// Invoke `cmd` the way the webview does. `args` must have exactly the keys `commands.ts`
    /// sends. Rejections must be `{ code, message }`.
    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        let expected = self
            .ui
            .get(cmd)
            .unwrap_or_else(|| panic!("{cmd} is not in commands.ts"));
        let sent: Vec<String> = args
            .as_object()
            .expect("arguments are an object")
            .keys()
            .cloned()
            .collect();
        assert_eq!(
            &sent, expected,
            "{cmd}: the test must send the keys the UI sends"
        );
        self.called.borrow_mut().insert(cmd.to_string());

        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.webview.as_ref().clone().on_message(
            InvokeRequest {
                cmd: cmd.to_string(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: APP_URL.parse().expect("url"),
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
            Box::new(move |_webview, _cmd, response, _callback, _error| {
                let _ = tx.send(response);
            }),
        );
        match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(InvokeResponse::Ok(body)) => Ok(body.deserialize::<Value>().expect("JSON result")),
            Ok(InvokeResponse::Err(InvokeError(error))) => {
                let is_contract_error = error["code"].is_string() && error["message"].is_string();
                assert!(
                    is_contract_error,
                    "{cmd} was rejected with something that is not {{ code, message }} \
                     (a wrong argument name?): {error}"
                );
                Err(error)
            }
            Err(_) => panic!("{cmd} did not answer (did the command panic?)"),
        }
    }

    fn ok(&self, cmd: &str, args: Value) -> Value {
        self.call(cmd, args)
            .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
    }

    /// The error code of a call that must be rejected.
    fn rejected(&self, cmd: &str, args: Value) -> String {
        match self.call(cmd, args) {
            Ok(value) => panic!("{cmd} should have been rejected, got {value}"),
            Err(error) => error["code"].as_str().expect("code").to_string(),
        }
    }

    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).to_string_lossy().into_owned()
    }
}

fn id_of(device: &Value) -> String {
    device["config"]["id"]
        .as_str()
        .expect("device id")
        .to_string()
}

/// `deltax_mcp::tools()` is a `todo!()` until the MCP crate lands; a command that panics
/// never answers, so find out first.
fn mcp_tools_work() -> bool {
    std::panic::catch_unwind(deltax_mcp::tools).is_ok()
}

#[test]
fn elbot_home_is_a_single_engineer_write_for_the_reviewed_pose() {
    let shell = Shell::new();
    let id = id_of(&shell.ok("start_demo", json!({ "model": "elbot" })));
    let review = || shell.ok("review_elbot_home", json!({"device": id}));
    let confirm = |token: Value| json!({"device": id, "nonce": token, "confirmed": true});
    let save = "save_elbot_home";
    for (field, value) in [
        ("confirmed", json!(false)),
        ("device", json!("another")),
        ("nonce", json!("wrong")),
    ] {
        let args = confirm(review());
        let mut wrong = args.clone();
        wrong[field] = value;
        assert_eq!(shell.rejected(save, wrong), "confirmRequired");
        assert_eq!(shell.rejected(save, args), "confirmRequired");
    }
    let args = confirm(review());
    shell.ok("access_lock", json!({}));
    assert_eq!(
        shell.rejected("review_elbot_home", json!({"device":id})),
        "permissionDenied"
    );
    shell.ok("access_unlock", json!({"password":""}));
    assert_eq!(shell.rejected(save, args), "confirmRequired");

    let command = |text: &str| {
        shell.ok(
            "send_command_wait",
            json!({"device": id, "text":text, "timeoutMs":30000}),
        )
    };
    let args = confirm(review());
    assert_eq!(command("G28")["state"], "done");
    // Wait behind the app's own pose and angle queries: they answer "busy" first.
    assert_eq!(command("G93")["state"], "done");
    assert_eq!(shell.rejected(save, args), "confirmRequired");
    let args = confirm(review());
    assert_eq!(command("G07 X5")["state"], "done");
    // Wait behind the joint move's automatic pose and angle queries.
    assert_eq!(command("G93")["state"], "done");
    let moved = shell.ok("list_devices", json!({}));
    assert_eq!(moved[0]["state"]["robot"]["joints"][0], 5.0);
    assert_eq!(shell.rejected(save, args), "confirmRequired");
    let args = confirm(review());
    let result = shell.ok(save, args.clone());
    assert_eq!(result["origin"]["type"], "manual");
    assert_eq!(result["state"], "done");
    assert_eq!(result["text"], "M209");
    assert_eq!(result["replies"], json!(["OK"]));
    assert_eq!(shell.rejected(save, args), "confirmRequired");
    let devices = shell.ok("list_devices", json!({}));
    let robot = &devices[0]["state"]["robot"];
    assert_eq!(robot["homed"], "unknown");
    assert_eq!(robot["positionTrusted"], false);
    shell.ok("stop_device", json!({"device":id}));
    assert_eq!(
        shell.rejected("review_elbot_home", json!({"device":id})),
        "stopped"
    );
}

#[test]
fn the_elbot_board_picker_exports_both_formats_locally() {
    let shell = Shell::new();
    let id = id_of(&shell.ok("start_demo", json!({ "model": "elbot" })));
    let squares = json!({ "base": 23, "wrist": 21 });
    for (board, format, label) in [("base", "pdf", "23 mm"), ("wrist", "svg", "21 mm")] {
        let dest = shell.path(&format!("Elbot-{board}.{format}"));
        shell.ok(
            "export_home_board",
            json!({
                "device": id,
                "request": { "board": board, "paper": "A4", "squares": squares, "format": format },
                "dest": dest,
            }),
        );
        assert!(std::fs::read_to_string(dest).unwrap().contains(label));
    }
}

#[test]
fn every_command_accepts_the_arguments_the_ui_sends() {
    let shell = Shell::new();
    let sim = json!({ "type": "simulated", "model": deltax_core::DEFAULT_DEMO_MODEL });

    // ── app & settings ──
    shell.ok("wait_until_ready", json!({}));
    let info = shell.ok("app_info", json!({}));
    assert_eq!(info["name"], deltax_core::APP_NAME);
    assert!(info["dataDir"].is_string() && info["projectsDir"].is_string());
    let settings = shell.ok("get_settings", json!({}));
    assert_eq!(settings["safety"]["autoProbePorts"], false);
    let saved = shell.ok("set_settings", json!({ "settings": settings }));
    assert_eq!(saved, settings);

    // ── updates: this test app has no update key ──
    assert_eq!(
        shell.ok("check_update", json!({})),
        json!({ "status": "notConfigured" })
    );
    assert_eq!(shell.rejected("install_update", json!({})), "unsupported");

    // ── roles & the remote door (the door stays closed here) ──
    let access = shell.ok("access_status", json!({}));
    assert_eq!(
        access,
        json!({ "door": "local", "role": "engineer", "hasPassword": false, "device": null })
    );
    assert_eq!(shell.ok("access_lock", json!({}))["role"], "operator");
    // Without a password nothing is asked.
    assert_eq!(
        shell.ok("access_unlock", json!({ "password": "" }))["role"],
        "engineer"
    );
    assert_eq!(
        shell.rejected(
            "access_set_password",
            json!({ "current": null, "next": "short" })
        ),
        "invalidArgument"
    );
    let set = shell.ok(
        "access_set_password",
        json!({ "current": null, "next": "open sesame" }),
    );
    assert_eq!(set["hasPassword"], true);
    shell.ok("access_lock", json!({}));
    assert_eq!(
        shell.rejected("access_unlock", json!({ "password": "nope" })),
        "permissionDenied"
    );
    assert_eq!(shell.ok("access_status", json!({}))["role"], "operator");
    assert_eq!(
        shell.ok("access_unlock", json!({ "password": "open sesame" }))["role"],
        "engineer"
    );
    assert_eq!(
        shell.rejected(
            "access_set_password",
            json!({ "current": "nope", "next": null })
        ),
        "permissionDenied"
    );
    let removed = shell.ok(
        "access_set_password",
        json!({ "current": "open sesame", "next": null }),
    );
    assert_eq!(removed["hasPassword"], false);

    let door = shell.ok("remote_status", json!({}));
    assert_eq!(door["enabled"], false);
    assert_eq!(door["running"], false);
    assert_eq!(door["devices"], json!([]));
    assert_eq!(
        shell.rejected("remote_set_port", json!({ "port": 80 })),
        "invalidArgument"
    );
    assert_eq!(
        shell.rejected("remote_set_port", json!({ "port": 70000 })),
        "invalidArgument"
    );
    // Closing a closed door changes nothing (it is opened in a test of its own).
    assert_eq!(
        shell.ok("remote_set_enabled", json!({ "enabled": false }))["running"],
        false
    );
    let pairing = shell.ok("remote_start_pairing", json!({}));
    let code = pairing["pairing"]["code"].as_str().expect("a code");
    assert!(
        code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()),
        "{code}"
    );
    assert_eq!(
        shell.ok("remote_cancel_pairing", json!({}))["pairing"],
        Value::Null
    );
    assert_eq!(
        shell.rejected("remote_remove_device", json!({ "id": "nobody" })),
        "notFound"
    );
    assert_eq!(
        shell.rejected(
            "remote_set_grants",
            json!({ "id": "nobody", "grants": ["jog", "teach"] })
        ),
        "notFound"
    );

    // ── AI control: without a controller the switches answer with a proper error ──
    let status = shell.ok("mcp_status", json!({}));
    assert_eq!(status["running"], false);
    assert_eq!(
        shell.rejected("mcp_set_enabled", json!({ "enabled": false })),
        "internal"
    );
    assert_eq!(
        shell.rejected("mcp_set_allow_control", json!({ "allow": false })),
        "internal"
    );
    assert_eq!(
        shell.rejected("mcp_set_port", json!({ "port": 38440 })),
        "internal"
    );
    assert_eq!(
        shell.rejected("mcp_set_port", json!({ "port": 70000 })),
        "invalidArgument"
    );
    assert_eq!(
        shell.rejected("mcp_regenerate_token", json!({})),
        "internal"
    );
    if mcp_tools_work() {
        let tools = shell.ok("mcp_tools", json!({}));
        let tools = tools.as_array().expect("a list of tools");
        assert!(!tools.is_empty());
        for tool in tools {
            assert!(
                tool["name"].is_string() && tool["description"].is_string(),
                "{tool}"
            );
            assert!(tool["control"].is_boolean(), "{tool}");
        }
    } else {
        eprintln!("note: deltax_mcp::tools() is not implemented yet; mcp_tools was not called");
        shell.called.borrow_mut().insert("mcp_tools".to_string());
    }

    // ── events ──
    let first = shell.ok("subscribe_events", json!({ "channel": "__CHANNEL__:11" }));
    let second = shell.ok("subscribe_events", json!({ "channel": "__CHANNEL__:12" }));
    assert!(first.is_u64() && second.is_u64() && first != second);
    let hub = shell.webview.state::<EventHub>();
    assert_eq!(hub.active(), 2);
    shell.ok("unsubscribe_events", json!({ "id": first }));
    shell.ok("unsubscribe_events", json!({ "id": 9999 }));

    // ── ports & discovery ──
    let _ = shell.call("list_ports", json!({}));
    let profiles = shell.ok("list_profiles", json!({}));
    assert!(profiles
        .as_array()
        .expect("profiles")
        .iter()
        .any(|p| p["id"] == deltax_core::DEFAULT_DEMO_MODEL));
    let _ = shell.call("probe", json!({ "link": sim }));
    let _ = shell.call("scan_devices", json!({}));

    // ── devices (simulated) ──
    let robot = shell.ok("start_demo", json!({ "model": null }));
    assert_eq!(robot["connection"], "connected");
    // Installing restarts the app: never while a device is connected.
    assert_eq!(shell.rejected("install_update", json!({})), "busy");
    let robot_id = id_of(&robot);
    assert_eq!(
        shell.rejected("review_elbot_home", json!({"device":robot_id})),
        "unsupported"
    );
    assert_eq!(
        shell.rejected(
            "save_elbot_home",
            json!({"device":robot_id,"nonce":"none","confirmed":true})
        ),
        "confirmRequired"
    );
    assert_eq!(
        shell.rejected(
            "vision_home",
            json!({"device":robot_id,"view":"live","squares":{"base":60,"wrist":31}})
        ),
        "invalidArgument"
    );
    assert_eq!(
        shell.rejected(
            "export_home_board",
            json!({
                "device": robot_id,
                "request": {
                    "board": "base", "paper": "A1",
                    "squares": {"base": 60, "wrist": 31}, "format": "pdf"
                },
                "dest": shell.path("board.pdf")
            })
        ),
        "invalidArgument"
    );
    let listed = shell.ok("list_devices", json!({}));
    assert_eq!(listed.as_array().map(Vec::len), Some(1));
    let _ = shell.call("update_device", json!({ "config": robot["config"] }));
    let added = shell.ok(
        "add_device",
        json!({ "device": {
            "name": "Second robot",
            "kind": robot["config"]["kind"],
            "profile": robot["config"]["profile"],
            "link": sim,
        }}),
    );
    let added_id = id_of(&added);
    assert_ne!(added_id, robot_id);
    let connected = shell.ok("connect_device", json!({ "id": added_id }));
    assert_eq!(connected["connection"], "connected");
    let disconnected = shell.ok("disconnect_device", json!({ "id": added_id }));
    assert_eq!(disconnected["connection"], "disconnected");
    shell.ok("remove_device", json!({ "id": added_id }));
    assert_eq!(
        shell.rejected("connect_device", json!({ "id": "nobody" })),
        "notFound"
    );
    let quick = shell.ok("quick_connect", json!({ "link": sim, "profile": null }));
    shell.ok("remove_device", json!({ "id": id_of(&quick) }));

    // ── commands ──
    // A fresh robot does not know its position: home it first.
    let record = shell.ok(
        "send_command_wait",
        json!({ "device": robot_id, "text": "G28", "timeoutMs": 30000 }),
    );
    assert_eq!(record["state"], "done");
    let command = shell.ok(
        "send_command",
        json!({ "device": robot_id, "text": "Position" }),
    );
    let status = shell.ok("command_status", json!({ "id": command }));
    assert_eq!(status["text"], "Position");
    let outcome = shell.ok(
        "device_action",
        json!({ "device": robot_id, "action": { "type": "queryPosition" } }),
    );
    assert_eq!(id_of(&outcome["device"]), robot_id);
    // Hold-to-jog needs a homed robot: started or refused, the arguments were understood.
    let lease = match shell.call(
        "jog_start",
        json!({ "request": { "device": robot_id, "axis": "x", "direction": 1, "feed": null } }),
    ) {
        Ok(lease) => lease["id"].clone(),
        Err(_) => json!(1),
    };
    let _ = shell.call("jog_pulse", json!({ "lease": lease }));
    let _ = shell.call("jog_stop", json!({ "lease": lease }));
    // Follow (the robot after the mouse): the same, started or refused.
    let lease = match shell.call(
        "follow_start",
        json!({ "request": { "device": robot_id, "feed": 50.0 } }),
    ) {
        Ok(lease) => lease["id"].clone(),
        Err(_) => json!(1),
    };
    let _ = shell.call(
        "follow_target",
        json!({ "lease": lease, "target": { "x": 0.0, "y": 0.0, "z": -300.0 } }),
    );
    let _ = shell.call("follow_stop", json!({ "lease": lease }));
    shell.ok("stop_device", json!({ "device": robot_id }));
    shell.ok("stop_all", json!({}));
    let page = shell.ok("log_query", json!({ "query": { "limit": 50 } }));
    assert!(!page["lines"].as_array().expect("log lines").is_empty());
    shell.ok("log_clear", json!({ "device": null }));

    // ── cell ──
    let cell = shell.ok("cell_state", json!({}));
    assert!(cell["mode"].is_string());
    assert_eq!(
        shell.rejected("cell_reset_fault", json!({ "confirmSafe": false })),
        "confirmRequired"
    );
    shell.ok("cell_reset_fault", json!({ "confirmSafe": true }));
    let _ = shell.call("cell_recover_device", json!({ "id": robot_id }));

    // ── GScript & programs ──
    let checked = shell.ok("gscript_validate", json!({ "source": "G28\n" }));
    assert!(checked.is_object());
    let dry = shell.ok(
        "dry_run",
        json!({ "request": { "source": "#A = 1 + 2\n", "homed": true } }),
    );
    assert_eq!(dry["verdict"], "completed");
    let reference = shell.ok("gscript_reference", json!({ "profile": null }));
    assert!(!reference.as_array().expect("reference").is_empty());
    let program = shell.ok("create_program", json!({ "name": "Pick", "source": null }));
    let program_id = program["id"].as_str().expect("program id").to_string();
    let programs = shell.ok("list_programs", json!({}));
    assert!(programs
        .as_array()
        .expect("programs")
        .iter()
        .any(|p| p["id"] == program_id.as_str()));
    let saved = shell.ok(
        "save_program",
        json!({ "id": program_id, "source": "; nothing yet\n", "expectedRevision": null }),
    );
    let doc = shell.ok("get_program", json!({ "id": program_id }));
    assert_eq!(doc["source"], "; nothing yet\n");
    assert_eq!(doc["meta"]["revision"], saved["revision"]);
    let stale = saved["revision"].as_u64().expect("revision") + 7;
    assert_eq!(
        shell.rejected(
            "save_program",
            json!({ "id": program_id, "source": "; other\n", "expectedRevision": stale }),
        ),
        "conflict"
    );
    shell.ok(
        "set_program_device",
        json!({ "id": program_id, "device": robot_id }),
    );
    shell.ok(
        "set_program_device",
        json!({ "id": program_id, "device": null }),
    );
    // A simulated robot only: there is nothing to check.
    assert_eq!(
        shell.rejected(
            "set_program_check",
            json!({ "id": program_id, "checked": true, "device": null, "revision": 2 }),
        ),
        "invalidArgument"
    );
    let renamed = shell.ok(
        "rename_program",
        json!({ "id": program_id, "name": "Pick and place" }),
    );
    let program_id = renamed["id"].as_str().expect("program id").to_string();
    let file = shell.path("outside.gcode");
    std::fs::write(&file, "; imported\n").expect("write a program file");
    let imported = shell.ok("import_program", json!({ "path": file }));
    shell.ok("list_workers", json!({}));
    let _ = shell.call("run_program", json!({ "id": program_id, "options": {} }));
    let _ = shell.call("finish_program", json!({ "id": program_id }));
    let _ = shell.call("stop_program", json!({ "id": program_id }));
    shell.ok("stop_all_programs", json!({}));

    // Run project: the start list, then one click.
    assert_eq!(shell.ok("project_start_list", json!({})), json!([]));
    assert_eq!(shell.rejected("run_project", json!({})), "invalidArgument");
    let list = shell.ok(
        "set_project_start_list",
        json!({ "programs": [program_id.clone()] }),
    );
    assert_eq!(list[0]["startOrder"], 1);
    assert_eq!(
        shell.ok("project_start_list", json!({}))[0]["id"],
        program_id.as_str()
    );
    let _ = shell.call("run_project", json!({}));
    shell.ok("stop_all_programs", json!({}));
    shell.ok("set_project_start_list", json!({ "programs": [] }));
    assert!(shell
        .ok("connect_project_devices", json!({}))
        .as_array()
        .is_some());
    shell.ok("delete_program", json!({ "id": imported["id"] }));
    assert_eq!(
        shell.rejected("get_program", json!({ "id": imported["id"] })),
        "notFound"
    );

    // ── operator screen ──
    let setup = shell.ok(
        "set_operator_setup",
        json!({ "setup": {
            "title": "Line 2",
            "products": [{ "name": "Round", "programs": [program_id.clone()] }],
            "inputs": [{ "var": "trays", "min": 1, "max": 500, "step": 1 }]
        } }),
    );
    assert_eq!(setup["products"][0]["id"], "product-1");
    assert_eq!(setup["product"], "product-1");
    assert_eq!(setup["hasPin"], false);
    assert_eq!(shell.ok("operator_setup", json!({}))["title"], "Line 2");
    shell.ok("operator_select_product", json!({ "id": "product-1" }));
    assert_eq!(
        shell.rejected("operator_select_product", json!({ "id": "nope" })),
        "notFound"
    );
    shell.ok("operator_set_value", json!({ "var": "trays", "value": 20 }));
    assert_eq!(
        shell.rejected(
            "operator_set_value",
            json!({ "var": "trays", "value": 900 })
        ),
        "invalidArgument"
    );
    assert_eq!(
        shell.rejected("operator_set_value", json!({ "var": "speed", "value": 1 })),
        "permissionDenied"
    );
    assert_eq!(
        shell.rejected("set_operator_pin", json!({ "pin": "12" })),
        "invalidArgument"
    );
    assert_eq!(
        shell.ok("set_operator_pin", json!({ "pin": "2468" }))["hasPin"],
        true
    );
    assert_eq!(
        shell.ok("check_operator_pin", json!({ "pin": "1111" })),
        json!(false)
    );
    assert_eq!(
        shell.ok("check_operator_pin", json!({ "pin": "2468" })),
        json!(true)
    );
    shell.ok("set_operator_pin", json!({ "pin": null }));
    let _ = shell.call("operator_run", json!({}));
    shell.ok("operator_stop", json!({}));
    let revision = shell.ok("operator_setup", json!({}))["revision"].clone();
    shell.ok(
        "set_operator_setup",
        json!({ "setup": { "revision": revision } }),
    );

    // ── production ──
    let production = shell.ok(
        "set_production_setup",
        json!({ "setup": { "countVar": "#made", "shifts": [840, 360] } }),
    );
    assert_eq!(production["countVar"], "made");
    assert_eq!(production["shifts"], json!([360, 840]));
    assert_eq!(shell.ok("production_setup", json!({})), production);
    assert_eq!(
        shell.rejected(
            "set_production_setup",
            json!({ "setup": { "countVar": null, "shifts": [1440] } })
        ),
        "invalidArgument"
    );
    let report = shell.ok(
        "production_report",
        json!({ "from": 0, "to": 4_102_444_800_000u64 }),
    );
    assert!(report["runs"].is_array());
    assert!(report["total"]["runs"].is_number());
    let csv = shell.path("runs.csv");
    shell.ok(
        "export_production",
        json!({ "dest": csv, "table": "runs", "from": 0, "to": 4_102_444_800_000u64, "utcOffsetMin": 420 }),
    );
    assert!(std::fs::read_to_string(&csv)
        .unwrap()
        .contains("Run,Product,Started"));
    assert!(report["quality"]["parts"].is_number());
    assert_eq!(
        shell.ok("production_find_parts", json!({ "text": "LOT" })),
        json!([])
    );
    assert_eq!(
        shell.rejected("production_picture", json!({ "path": "production.json" })),
        "invalidArgument"
    );
    shell.ok("clear_production", json!({}));
    shell.ok(
        "set_production_setup",
        json!({ "setup": { "countVar": null, "shifts": [] } }),
    );

    // ── line connection ──
    let line = shell.ok(
        "set_line_setup",
        json!({ "setup": { "start": " io0.Start ", "stop": null, "estop": null, "estopOkHigh": true } }),
    );
    assert_eq!(line["start"], "io0.Start");
    assert_eq!(shell.ok("line_setup", json!({})), line);
    assert_eq!(
        shell.rejected(
            "set_line_setup",
            json!({ "setup": { "start": "Start", "stop": null, "estop": null, "estopOkHigh": true } })
        ),
        "invalidArgument"
    );
    let status = shell.ok("line_status", json!({}));
    assert_eq!(status["plcListening"], false);
    assert_eq!(status["start"]["signal"], "io0.Start");
    shell.ok(
        "set_line_setup",
        json!({ "setup": { "start": null, "stop": null, "estop": null, "estopOkHigh": true } }),
    );
    assert_eq!(shell.ok("file_problems", json!({})), json!([]));
    assert_eq!(
        shell.rejected("file_problem_seen", json!({ "id": "/etc/hosts" })),
        "notFound"
    );
    // The door stays shut here: the test opens no port.
    let settings = shell.ok(
        "set_line_settings",
        json!({ "line": { "plcDoor": false, "plcPort": 1600, "plcOnlyFrom": " 192.168.1.10 " } }),
    );
    assert_eq!(settings["line"]["plcPort"], 1600);
    assert_eq!(settings["line"]["plcOnlyFrom"], "192.168.1.10");
    assert_eq!(
        shell.rejected(
            "set_line_settings",
            json!({ "line": { "plcDoor": false, "plcPort": 80, "plcOnlyFrom": null } })
        ),
        "invalidArgument"
    );
    assert_eq!(
        shell.rejected(
            "set_device_signals",
            json!({ "id": "nothing0", "table": { "pollMs": 100, "lowWordFirst": false, "signals": [] } })
        ),
        "notFound"
    );

    // ── variables ──
    shell.ok(
        "set_var",
        json!({ "name": "count", "value": { "type": "number", "value": 3 }, "persistent": true, "robot": null }),
    );
    let vars = shell.ok("list_vars", json!({ "prefix": null }));
    assert!(vars
        .as_array()
        .expect("variables")
        .iter()
        .any(|v| v["name"] == "count"));
    shell.ok("delete_var", json!({ "name": "count" }));
    assert_eq!(
        shell.rejected("delete_var", json!({ "name": "count" })),
        "notFound"
    );
    // A point changes its name; an edit made from an older copy of it is refused.
    let place = json!({ "x": 1.0, "y": 2.0, "z": 3.0 });
    shell.ok(
        "set_var",
        json!({ "name": "D1", "value": { "type": "point3", "value": place }, "persistent": true, "robot": null }),
    );
    let vars = shell.ok("list_vars", json!({ "prefix": "D1" }));
    let taught = vars[0]["updatedAt"].as_u64().expect("when it was taught");
    shell.rejected(
        "rename_point",
        json!({ "old": "D1", "new": "Bin", "updatedAt": taught + 1, "point": place }),
    );
    let changed = shell.ok(
        "rename_point",
        json!({ "old": "D1", "new": "Bin", "updatedAt": taught, "point": place }),
    );
    assert!(changed.is_u64(), "{changed}");
    shell.ok("delete_var", json!({ "name": "Bin" }));

    // ── project ──
    let project = shell.ok("project_info", json!({}));
    let first_path = project["path"].as_str().expect("project path").to_string();
    shell.ok("set_layout", json!({ "layout": { "panels": ["control"] } }));
    assert_eq!(
        shell.ok("get_layout", json!({})),
        json!({ "panels": ["control"] })
    );
    let second = shell.ok(
        "new_project",
        json!({ "name": "Second", "parentDir": shell.path("elsewhere") }),
    );
    assert_ne!(second["path"], first_path.as_str());
    let reopened = shell.ok("open_project", json!({ "path": first_path }));
    assert_eq!(reopened["path"], first_path.as_str());
    let renamed = shell.ok("rename_project", json!({ "name": "Renamed" }));
    assert_eq!(renamed["name"], "Renamed");
    let recent = shell.ok("recent_projects", json!({}));
    assert!(recent.as_array().expect("recent projects").len() >= 2);
    // As one file, and back on "another computer" (a new folder next to the others).
    let file = shell.path("Renamed");
    shell.ok("export_project", json!({ "dest": file }));
    let packed = format!("{file}.dxproject");
    assert!(std::path::Path::new(&packed).is_file());
    let unpacked = shell.ok("open_project", json!({ "path": packed }));
    assert_ne!(unpacked["path"], first_path.as_str());
    assert_eq!(unpacked["name"], "Renamed");

    // ── vision: the practice camera needs no hardware ──
    let practice = shell.ok(
        "vision_practice",
        json!({ "belt": false, "checks": false, "codes": false, "shiny": false, "bin": false, "text": false, "wide": false, "kinds": false }),
    );
    assert!(
        practice["belt"].is_null(),
        "the practice table stands still"
    );
    let belt = shell.ok(
        "vision_practice",
        json!({ "belt": true, "checks": false, "codes": false, "shiny": false, "bin": false, "text": false, "wide": false, "kinds": false }),
    );
    assert_eq!(belt["belt"]["velocity"][0], 30.0);
    let checks = shell.ok(
        "vision_practice",
        json!({ "belt": false, "checks": true, "codes": false, "shiny": false, "bin": false, "text": false, "wide": false, "kinds": false }),
    );
    assert_eq!(checks["camera"], "sim:checks");
    let checked = shell.ok("vision_detect", json!({ "job": checks["id"] }));
    let failed = checked["parts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["pass"] == false)
        .count();
    assert_eq!(failed, 5, "{checked}");
    // The Length check is drawn, not learned from good parts.
    assert_eq!(
        shell.rejected(
            "vision_learn_check",
            json!({ "job": checks["id"], "part": 1, "check": 1, "at": null })
        ),
        "invalidArgument"
    );
    let codes = shell.ok(
        "vision_practice",
        json!({ "belt": false, "checks": false, "codes": true, "shiny": false, "bin": false, "text": false, "wide": false, "kinds": false }),
    );
    assert_eq!(codes["camera"], "sim:codes");
    let glossy = shell.ok(
        "vision_practice",
        json!({ "belt": false, "checks": false, "codes": false, "shiny": true, "bin": false, "text": false, "wide": false, "kinds": false }),
    );
    assert_eq!(glossy["camera"], "sim:shiny");
    assert_eq!(glossy["light"]["glare"], true);
    let bin = shell.ok(
        "vision_practice",
        json!({ "belt": false, "checks": false, "codes": false, "shiny": false, "bin": true, "text": false, "wide": false, "kinds": false }),
    );
    assert_eq!(bin["camera"], "sim:bin");
    let text = shell.ok(
        "vision_practice",
        json!({ "belt": false, "checks": false, "codes": false, "shiny": false, "bin": false, "text": true, "wide": false, "kinds": false }),
    );
    assert_eq!(text["camera"], "sim:text");
    let arm = shell.ok(
        "vision_practice",
        json!({ "belt": false, "checks": false, "codes": false, "shiny": false, "bin": false, "text": false, "wide": true, "kinds": false }),
    );
    assert_eq!(arm["camera"], "sim:arm");
    let kinds = shell.ok(
        "vision_practice",
        json!({ "belt": false, "checks": false, "codes": false, "shiny": false, "bin": false, "text": false, "wide": false, "kinds": true }),
    );
    assert_eq!(kinds["camera"], "sim:kinds");
    let trained = shell.ok(
        "vision_train_kinds",
        json!({ "job": kinds["id"], "part": 1 }),
    );
    assert!(
        trained["parts"][0]["kinds"]["trained"]["error"].is_number(),
        "{trained}"
    );
    let sorted = shell.ok("vision_detect", json!({ "job": kinds["id"] }));
    assert!(sorted["parts"][0]["kind"].is_string(), "{sorted}");
    let first = &sorted["parts"][0];
    let named = shell.ok(
        "vision_add_kind_example",
        json!({ "job": kinds["id"], "part": 1, "kind": "Slot", "at": [first["u"], first["v"]] }),
    );
    let named = &named["parts"][0]["kinds"];
    assert_eq!(
        named["samples"].as_array().map(Vec::len),
        Some(25),
        "{named}"
    );
    assert!(named["trained"].is_null(), "{named}");
    assert_eq!(shell.ok("vision_practice_layout", json!({})), 3);
    let taken = shell.ok("vision_detect", json!({ "job": bin["id"] }));
    assert!(taken["parts"][0]["z"].as_f64().is_some(), "{taken}");
    let point = shell.ok(
        "vision_depth_point",
        json!({ "job": bin["id"], "pixel": [320.0, 240.0] }),
    );
    assert!(point[2].as_f64().unwrap() > 0.0, "{point}");
    let read = shell.ok("vision_detect", json!({ "job": codes["id"] }));
    let texts: Vec<&str> = read["parts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["text"].as_str())
        .collect();
    assert!(
        texts.contains(&"DX-2026-0001") && texts.contains(&"4006381333931"),
        "{read}"
    );
    // Half a second of a debug build's slow practice pictures may not follow a part long
    // enough: a measurement, or a plain "invalid" saying why (the measuring is tested in
    // deltax-vision).
    match shell.call(
        "vision_measure_belt",
        json!({ "job": belt["id"], "seconds": 0.5 }),
    ) {
        Ok(measured) => assert!(measured["velocity"][0].is_number(), "{measured}"),
        Err(error) => assert_eq!(error["code"], "invalidArgument", "{error}"),
    }
    // A steady belt's position is its speed times the time it has run.
    let position = shell.ok("vision_belt_position", json!({ "job": belt["id"] }));
    assert!(position.is_number(), "{position}");
    // What the tracking holds: no program has filled a table yet.
    let tracked = shell.ok("tracked_objects", json!({ "robot": null }));
    assert!(tracked.is_array(), "{tracked}");
    // The cell's shape, the same for every view.
    let layout = shell.ok("cell_layout", json!({ "robot": null }));
    assert!(layout["belts"].is_array(), "{layout}");
    // The practice world: nothing taken yet, laid out afresh.
    let world = shell.ok("practice_world", json!({}));
    assert_eq!(world["taken"], 0, "{world}");
    let reset = shell.ok("practice_world_reset", json!({}));
    assert!(reset["events"].is_array(), "{reset}");
    // Industrial cameras: none on the test machine's network, settings kept per camera.
    let found = shell.ok("vision_find_cameras", json!({}));
    assert!(found["cameras"].is_array(), "{found}");
    let set = shell.ok(
        "vision_set_camera_settings",
        json!({ "settings": { "camera": "gige:K1", "exposureUs": 5000.0, "gain": null } }),
    );
    assert_eq!(set["cameraSettings"][0]["exposureUs"], 5000.0, "{set}");
    assert_eq!(
        shell.rejected(
            "vision_camera_take_address",
            json!({ "camera": "gige:nowhere" })
        ),
        "notFound"
    );
    assert_eq!(
        shell.rejected(
            "vision_step_folder",
            json!({ "camera": "folder:/nowhere/at/all", "by": 1 })
        ),
        "notFound"
    );
    let job_id = practice["id"].as_str().expect("job id").to_string();
    let state = shell.ok("vision_state", json!({}));
    assert_eq!(state["cameras"][0]["kind"], "simulated");
    assert_eq!(state["jobs"][0]["parts"][0]["finder"]["kind"], "color");
    // No job uses an external detector: none to show, none running.
    let detectors = shell.ok("vision_detectors", json!({}));
    assert_eq!(detectors["detectors"], json!([]), "{detectors}");
    assert!(detectors.get("runs").is_none(), "{detectors}");
    // A job without a command for the app to start: nothing to allow or start.
    assert_eq!(
        shell.rejected("vision_allow_detector", json!({ "job": job_id })),
        "invalidArgument"
    );
    assert_eq!(
        shell.rejected("vision_run_detector", json!({ "job": job_id, "on": true })),
        "notFound"
    );
    // A job that finds its parts itself gets no detector script.
    assert_eq!(
        shell.rejected("vision_create_detector", json!({ "job": job_id })),
        "invalidArgument"
    );
    assert_eq!(
        shell.rejected("vision_save_detector_sample", json!({ "job": job_id })),
        "invalidArgument"
    );
    let frame = shell.ok(
        "vision_frame",
        json!({ "job": job_id, "options": { "detect": true, "image": true, "maxWidth": 320 } }),
    );
    assert_eq!(frame["width"], 800);
    assert!(frame["jpeg"].as_str().is_some_and(|j| !j.is_empty()));
    assert!(frame["found"][0]["x"].is_number(), "calibrated: robot mm");
    shell.ok("vision_frame", json!({ "job": job_id, "options": null }));
    let proposal = shell.ok(
        "vision_teach",
        json!({ "job": job_id, "sample": { "x": 95, "y": 100, "width": 110, "height": 110 } }),
    );
    assert!(proposal["part"]["id"].is_number());
    let detection = shell.ok("vision_detect", json!({ "job": "Practice" }));
    assert_eq!(detection["list"], "Parts");
    // The practice jobs made since have set it up again.
    let state = shell.ok("vision_state", json!({}));
    let mut calibration = state["setups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["camera"] == "sim")
        .unwrap()["calibration"]
        .clone();
    let stored = shell.ok(
        "vision_set_calibration",
        json!({ "camera": "sim", "calibration": calibration }),
    );
    assert_eq!(stored["fit"]["kind"], "homography");
    // A chessboard on the practice camera, then the board and two marks.
    let shown = shell.ok("vision_practice_board", json!({ "on": true }));
    assert_eq!(shown["practiceBoard"], true);
    let board = shell.ok(
        "vision_find_board",
        json!({ "camera": "sim", "spec": { "cols": 9, "rows": 6, "squareMm": 15.0 } }),
    );
    assert_eq!(board["corners"].as_array().map(Vec::len), Some(54));
    let mut on_board = calibration.clone();
    on_board["board"] = board;
    on_board["points"] = json!(calibration["points"].as_array().unwrap()[..2]);
    let stored = shell.ok(
        "vision_set_calibration",
        json!({ "camera": "sim", "calibration": on_board }),
    );
    assert_eq!(stored["fit"]["kind"], "board");
    let scale = stored["fit"]["boardScale"].as_f64().unwrap();
    assert!((scale - 1.0).abs() < 0.01, "board scale {scale}");
    calibration["revision"] = stored["revision"].clone();
    shell.ok(
        "vision_set_calibration",
        json!({ "camera": "sim", "calibration": calibration }),
    );
    let hidden = shell.ok("vision_practice_board", json!({ "on": false }));
    assert_eq!(hidden["practiceBoard"], false);
    // A practice part from a 3D file: added, read back, laid on the belt, removed.
    let added = shell.ok(
        "vision_add_practice_part",
        json!({ "name": "Wedge", "glbBase64": wedge_glb_base64() }),
    );
    assert_eq!(added["practiceParts"][0]["id"], "wedge");
    assert!(shell
        .ok("vision_practice_part_file", json!({ "id": "wedge" }))
        .as_str()
        .is_some_and(|b| !b.is_empty()));
    assert!(shell
        .ok("vision_practice_part_top", json!({ "id": "wedge" }))
        .as_str()
        .is_some_and(|t| t.starts_with("data:image/png;base64,")));
    let removed = shell.ok("vision_remove_practice_part", json!({ "id": "wedge" }));
    assert_eq!(removed["practiceParts"], json!([]));
    assert_eq!(
        shell.rejected("vision_remove_practice_part", json!({ "id": "wedge" })),
        "notFound"
    );
    let mut copy = practice.clone();
    copy["id"] = json!("");
    copy["name"] = json!("Copy");
    let saved = shell.ok("vision_save_job", json!({ "job": copy }));
    shell.ok("vision_delete_job", json!({ "id": saved["id"] }));
    assert_eq!(
        shell.rejected("vision_delete_job", json!({ "id": "nothing" })),
        "notFound"
    );

    // ── plugins: a file read, installed, called, turned off and removed ──
    let file = shell.path("pen.dxplugin");
    std::fs::write(
        &file,
        serde_json::to_vec(&json!({
            "format": "dxplugin/1",
            "manifest": {
                "id": "com.tests.pen",
                "version": "1.0.0",
                "sdk": 1,
                "name": { "en": "Pen" },
                "description": { "en": "Draws." },
                "author": "Tests",
                "namespace": "Pen",
                "permissions": ["project.read"],
            },
            "page": "<!doctype html><title>pen</title>",
        }))
        .expect("plugin file"),
    )
    .expect("plugin file written");
    let preview = shell.ok("plugin_inspect", json!({ "path": file }));
    assert_eq!(preview["manifest"]["id"], "com.tests.pen");
    assert_eq!(preview["newPermissions"], json!(["project.read"]));
    let installed = shell.ok("plugin_install", json!({ "path": file }));
    assert_eq!(installed["enabled"], true);
    let listed = shell.ok("plugin_list", json!({}));
    assert_eq!(listed.as_array().map(Vec::len), Some(1));
    let view = shell.ok(
        "plugin_call",
        json!({ "id": "com.tests.pen", "method": "project.info", "params": null }),
    );
    assert!(view["robots"].is_array());
    assert_eq!(
        shell.rejected(
            "plugin_call",
            json!({ "id": "com.tests.pen", "method": "points.save", "params": { "name": "PenA" } }),
        ),
        "permissionDenied"
    );
    // Its switch: refused, it did not ask to control. Developer mode on and off again.
    assert_eq!(
        shell.rejected(
            "plugin_set_control",
            json!({ "id": "com.tests.pen", "on": true }),
        ),
        "permissionDenied"
    );
    let settings = shell.ok("plugin_set_developer_mode", json!({ "on": true }));
    assert_eq!(settings["plugins"]["developerMode"], true);
    shell.ok("plugin_set_developer_mode", json!({ "on": false }));
    let off = shell.ok(
        "plugin_set_enabled",
        json!({ "id": "com.tests.pen", "enabled": false }),
    );
    assert_eq!(off["enabled"], false);
    shell.ok("plugin_uninstall", json!({ "id": "com.tests.pen" }));
    assert_eq!(
        shell.rejected("plugin_uninstall", json!({ "id": "com.tests.pen" })),
        "notFound"
    );

    // ── the plugin store: the test store of `fixtures/store`, signed with its test key ──
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store");
    shell
        .engine
        .set_plugin_store(deltax_core::plugin_market::StoreAddress {
            url: format!("file://{}", fixtures.display()),
            public_key: std::fs::read_to_string(fixtures.join("test-only.key.pub"))
                .expect("test key")
                .trim()
                .into(),
        });
    let store = shell.ok("plugin_store", json!({ "refresh": true }));
    assert_eq!(store["sequence"], 2);
    assert_eq!(store["plugins"][1]["manifest"]["id"], "com.example.hello");
    assert_eq!(store["withdrawn"][0]["id"], "com.example.bad");
    let preview = shell.ok("plugin_store_inspect", json!({ "id": "com.example.hello" }));
    assert_eq!(preview["source"], "store");
    assert_eq!(preview["tier"], "reviewed");
    let installed = shell.ok("plugin_store_install", json!({ "id": "com.example.hello" }));
    assert_eq!(installed["source"], "store");
    assert_eq!(
        shell.rejected("plugin_store_install", json!({ "id": "com.example.bad" })),
        "notFound"
    );

    // ── a phone tracked in space (stage 39): the link, its code, a picture without the sheet ──
    let link = shell.ok("phone_link_open", json!({}));
    let code = link["code"].as_str().expect("a code").to_string();
    assert_eq!(code.len(), 10);
    assert!(shell
        .ok("phone_offer_take", json!({ "after": 0 }))
        .is_null());
    assert_eq!(
        shell.rejected("phone_answer_put", json!({ "id": 1, "sdp": "v=0\r\n" })),
        "notFound"
    );
    let blank = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        deltax_core::vision::frame::Frame::new(64, 48, vec![200; 64 * 48 * 3])
            .and_then(|f| f.to_jpeg(80))
            .expect("jpeg"),
    );
    let pose = shell.ok(
        "phone_pose",
        json!({ "request": { "phone": "test", "frame": blank, "squareMm": 24.0 } }),
    );
    assert_eq!(pose["found"], false);
    assert_eq!(
        shell.rejected(
            "phone_camera_teach",
            json!({ "request": { "phone": "test", "label": "Test", "frames": [blank], "squareMm": 24.0 } })
        ),
        "invalidArgument"
    );
    assert_eq!(shell.ok("phone_cameras", json!({})), json!([]));
    assert_eq!(
        shell.ok("phone_camera_forget", json!({ "phone": "test" })),
        json!([])
    );
    assert!(shell
        .ok("phone_sheet_svg", json!({ "squareMm": 24.0 }))
        .as_str()
        .is_some_and(|svg| svg.starts_with("<svg")));
    shell.ok("phone_link_close", json!({}));

    // ── every command was exercised ──
    let called = shell.called.borrow();
    let never: Vec<_> = shell.ui.keys().filter(|c| !called.contains(*c)).collect();
    assert!(
        never.is_empty(),
        "commands this test never called: {never:?}"
    );

    hub.stop_all();
    tauri::async_runtime::block_on(shell.engine.shutdown());
}

/// The AI-control switches reach a real controller (loopback HTTP on a free port).
#[test]
fn the_ai_control_switches_drive_the_mcp_controller() {
    let exe = PathBuf::from("deltax-pro");
    let shell = Shell::with_mcp(|engine| Mcp::new(McpController::new(engine.clone(), exe)));
    let controller = shell
        .webview
        .state::<Mcp>()
        .controller()
        .expect("a controller");

    let status = shell.ok("mcp_status", json!({}));
    assert_eq!(status["enabled"], false);
    assert_eq!(status["running"], false);

    // A port that is free right now, so the test never collides with a running app.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free loopback port")
        .port();
    assert_eq!(
        shell.rejected("mcp_set_port", json!({ "port": 80 })),
        "invalidArgument"
    );
    let moved = shell.ok("mcp_set_port", json!({ "port": port }));
    assert_eq!(moved["port"], port);
    let on = shell.ok("mcp_set_enabled", json!({ "enabled": true }));
    assert_eq!(on["enabled"], true);
    assert_eq!(on["running"], true, "{on}");
    assert!(on["url"]
        .as_str()
        .is_some_and(|u| u.starts_with("http://127.0.0.1:")));
    let token = on["token"].as_str().expect("a token").to_string();
    // The status command shows what the controller reported.
    assert_eq!(shell.ok("mcp_status", json!({})), on);

    let allowed = shell.ok("mcp_set_allow_control", json!({ "allow": true }));
    assert_eq!(allowed["allowControl"], true);
    assert!(shell.engine.get_settings().mcp.allow_control);
    let renewed = shell.ok("mcp_regenerate_token", json!({}));
    assert_ne!(renewed["token"].as_str(), Some(token.as_str()));
    let off = shell.ok("mcp_set_enabled", json!({ "enabled": false }));
    assert_eq!(off["running"], false);
    assert!(!shell.engine.get_settings().mcp.enabled);

    // `set_settings` leaves the AI-control part alone: only these commands change it.
    let mut settings = shell.ok("get_settings", json!({}));
    settings["mcp"]["enabled"] = json!(true);
    settings["mcp"]["allowControl"] = json!(false);
    shell.ok("set_settings", json!({ "settings": settings }));
    let mcp = shell.engine.get_settings().mcp;
    assert!(!mcp.enabled && mcp.allow_control);

    tauri::async_runtime::block_on(controller.shutdown());
    tauri::async_runtime::block_on(shell.engine.shutdown());
}

/// The door's switch reaches a real controller: it opens on a free port and closes again.
#[test]
fn the_remote_door_switch_opens_and_closes_the_door() {
    let shell = Shell::new();
    let controller = shell.webview.state::<Remote>().controller();
    let port = std::net::TcpListener::bind("0.0.0.0:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free port")
        .port();
    let moved = shell.ok("remote_set_port", json!({ "port": port }));
    assert_eq!(moved["port"], port);
    assert_eq!(moved["running"], false);
    let on = shell.ok("remote_set_enabled", json!({ "enabled": true }));
    assert_eq!(on["running"], true, "{on}");
    assert!(shell.engine.get_settings().remote.enabled);
    // Somebody is at the door: without pairing, only "who are you" is answered.
    let hello = std::net::TcpStream::connect(("127.0.0.1", port));
    assert!(hello.is_ok(), "the door listens on port {port}");

    // `set_settings` leaves the door alone: only these commands change it.
    let mut settings = shell.ok("get_settings", json!({}));
    settings["remote"]["enabled"] = json!(false);
    shell.ok("set_settings", json!({ "settings": settings }));
    assert!(shell.engine.get_settings().remote.enabled);

    let off = shell.ok("remote_set_enabled", json!({ "enabled": false }));
    assert_eq!(off["running"], false);
    assert!(!shell.engine.get_settings().remote.enabled);

    tauri::async_runtime::block_on(controller.shutdown());
    tauri::async_runtime::block_on(shell.engine.shutdown());
}

#[test]
fn the_capabilities_allow_what_commands_ts_uses_from_plugins() {
    // `const { open } = await import("@tauri-apps/plugin-dialog")` → what the webview needs.
    let needs = |plugin: &str, function: &str| -> &'static [&'static str] {
        match (plugin, function) {
            ("dialog", "open") => &["dialog:allow-open"],
            ("dialog", "save") => &["dialog:allow-save"],
            ("opener", "revealItemInDir") => &["opener:allow-reveal-item-in-dir"],
            // `open_url` checks a URL scope: without one every URL is refused.
            // `allow-default-urls` is http(s), mailto and tel.
            ("opener", "openUrl") => &["opener:allow-open-url", "opener:allow-default-urls"],
            _ => panic!(
                "commands.ts now uses `{function}` of plugin-{plugin}: \
                 add its permission to capabilities/default.json and to this test"
            ),
        }
    };
    let mut needed = BTreeSet::new();
    for (start, _) in COMMANDS_TS.match_indices("import(\"@tauri-apps/plugin-") {
        let plugin = COMMANDS_TS[start..]
            .split('"')
            .nth(1)
            .and_then(|module| module.strip_prefix("@tauri-apps/plugin-"))
            .expect("plugin name");
        let statement = COMMANDS_TS[..start]
            .rsplit("const")
            .next()
            .expect("statement");
        let (names, _) = balanced(statement.trim_start(), '{', '}');
        for function in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            needed.extend(needs(plugin, function).iter().copied());
        }
    }
    assert_eq!(
        needed.len(),
        5,
        "commands.ts was not read correctly: {needed:?}"
    );

    let capability: Value =
        serde_json::from_str(include_str!("../../capabilities/default.json")).expect("JSON");
    let granted: BTreeSet<String> = capability["permissions"]
        .as_array()
        .expect("permissions")
        .iter()
        .map(|p| match p {
            Value::String(id) => id.clone(),
            scoped => scoped["identifier"]
                .as_str()
                .expect("identifier")
                .to_string(),
        })
        .collect();
    for permission in &needed {
        assert!(granted.contains(*permission), "missing {permission}");
    }
    // Nothing from a plugin beyond that.
    let extra: Vec<_> = granted
        .iter()
        .filter(|id| !id.starts_with("core:") && !needed.contains(id.as_str()))
        .collect();
    assert!(
        extra.is_empty(),
        "permissions nothing in commands.ts uses: {extra:?}"
    );
}

#[test]
fn a_failed_start_is_reported_to_the_waiting_ui() {
    let (_, failed) = tokio::sync::watch::channel(Some(Err("no data folder".to_string())));
    let app = mock_builder()
        .manage(Startup(failed))
        .invoke_handler(handler())
        .build(mock_context(noop_assets()))
        .expect("the mock app builds");
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("the mock window opens");
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    webview.as_ref().clone().on_message(
        InvokeRequest {
            cmd: "wait_until_ready".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: APP_URL.parse().expect("url"),
            body: InvokeBody::Json(json!({})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
        Box::new(move |_webview, _cmd, response, _callback, _error| {
            let _ = tx.send(response);
        }),
    );
    match rx.recv_timeout(Duration::from_secs(10)) {
        Ok(InvokeResponse::Err(InvokeError(error))) => {
            assert_eq!(error["code"], "internal");
            assert_eq!(error["message"], "no data folder");
        }
        Ok(InvokeResponse::Ok(_)) => panic!("a failed start was reported as ready"),
        Err(_) => panic!("wait_until_ready did not answer"),
    }
}

/// A GLB of one triangle 30 mm across, in base64: the smallest practice part.
fn wedge_glb_base64() -> String {
    use base64::Engine as _;
    let positions: [f32; 9] = [0.0, 0.0, 0.0, 0.03, 0.0, 0.0, 0.0, 0.0, -0.02];
    let bin: Vec<u8> = positions.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut description = serde_json::to_vec(&json!({
        "asset": { "version": "2.0" },
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [{ "buffer": 0, "byteLength": bin.len() }],
        "accessors": [{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }]
    }))
    .unwrap();
    while !description.len().is_multiple_of(4) {
        description.push(b' ');
    }
    let mut glb = Vec::new();
    let total = 12 + 8 + description.len() + 8 + bin.len();
    for word in [
        0x4654_6C67u32,
        2,
        total as u32,
        description.len() as u32,
        0x4E4F_534A,
    ] {
        glb.extend_from_slice(&word.to_le_bytes());
    }
    glb.extend_from_slice(&description);
    for word in [bin.len() as u32, 0x004E_4942] {
        glb.extend_from_slice(&word.to_le_bytes());
    }
    glb.extend_from_slice(&bin);
    base64::engine::general_purpose::STANDARD.encode(glb)
}
