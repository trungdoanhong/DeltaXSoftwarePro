//! The in-app HTTP server, end to end: the controller starts it on a temp data dir, an rmcp
//! client drives a simulated robot through it. No hardware, no serial port.

mod common;

use common::*;
use serde_json::{json, Value};
use std::time::Duration;

const INIT: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#;

/// A small program: arithmetic, a variable, a message, one move.
const PROGRAM: &str = "\
#Mcp.Sum = 0
FOR #Mcp.i = 1 TO 3
    #Mcp.Sum = #Mcp.Sum + #Mcp.i
ENDFOR
G01 X0 Y0 Z-360
logMessage(\"sum computed\")
";

async fn post(url: &str, headers: &[(&str, &str)]) -> u16 {
    tls_provider();
    let mut request = reqwest::Client::new()
        .post(url)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(INIT);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    request.send().await.expect("request").status().as_u16()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ai_drives_a_simulated_robot_only_as_far_as_the_operator_allows() {
    let app = App::new().await;
    let status = app.start().await;
    assert!(!status.allow_control, "AI control is off by default");
    let url = status.url.clone().unwrap();
    let token = status.token.clone().unwrap();
    assert!(
        url.starts_with("http://127.0.0.1:") && url.ends_with("/mcp"),
        "{url}"
    );
    assert_eq!(app.engine.mcp_status(), status, "the status is published");
    let config: Value = serde_json::from_str(status.client_config.as_deref().unwrap()).unwrap();
    assert_eq!(config["mcpServers"]["delta-x"]["args"], json!(["mcp"]));

    // The discovery file says where the server is.
    let discovery: Value =
        serde_json::from_str(&std::fs::read_to_string(app.data_dir().join("mcp.json")).unwrap())
            .unwrap();
    assert_eq!(discovery["url"], json!(url));
    assert_eq!(discovery["token"], json!(token));
    assert_eq!(discovery["pid"], json!(std::process::id()));

    let client = connect(&url, &token).await;
    let info = client.peer_info().unwrap();
    assert_eq!(info.server_info.as_ref().unwrap().name, "delta-x");
    assert!(info.instructions.as_deref().unwrap().contains("get_status"));
    let listed: Vec<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    let mut expected: Vec<String> = deltax_mcp::tools().into_iter().map(|t| t.name).collect();
    expected.sort();
    assert_eq!(listed, expected);

    // ── control off: looking works, changing does not, stopping does ──
    let overview = call(&client, "get_status", json!({})).await;
    assert_eq!(overview["aiControl"]["allowed"], false);
    assert_eq!(overview["app"]["mode"], "app");
    for (tool, args) in [
        ("list_profiles", json!({})),
        ("list_devices", json!({})),
        ("get_cell", json!({})),
        ("get_project", json!({})),
        ("list_programs", json!({})),
        ("list_variables", json!({})),
        ("read_log", json!({})),
        (
            "gscript_reference",
            json!({"profile": "delta-x-3", "query": "G28"}),
        ),
        ("gscript_validate", json!({"source": "G28\nG01 Z-350\n"})),
    ] {
        call(&client, tool, args).await;
    }
    // A dry run changes nothing in the app: it needs no permission.
    let tried = call(&client, "dry_run", json!({"source": "#A = 1 + 2\n"})).await;
    assert_eq!(tried["verdict"], "completed", "{tried}");
    assert_eq!(tried["variables"][0]["name"], "A", "{tried}");
    assert_eq!(tried["variables"][0]["after"]["value"], 3.0, "{tried}");
    let refused = call_err(&client, "start_demo", json!({}), "controlDisabled").await;
    assert!(refused.contains("Settings → AI control"), "{refused}");
    call_err(
        &client,
        "create_program",
        json!({"name": "x", "source": "G28"}),
        "controlDisabled",
    )
    .await;
    call(&client, "stop_all", json!({})).await;

    // ── the operator allows control: the connected client sees it at once ──
    let status = app.controller.set_allow_control(true).await.unwrap();
    assert!(status.allow_control && status.running);
    assert_eq!(status.url.as_deref(), Some(url.as_str()), "no restart");

    let demo = call(&client, "start_demo", json!({})).await;
    let robot = demo["config"]["id"].as_str().unwrap().to_string();
    assert_eq!(demo["connection"], "connected");

    call_err(
        &client,
        "move_to",
        json!({"device": robot, "x": 0, "y": 0, "z": -360}),
        "notHomed",
    )
    .await;
    let homed = call(&client, "home", json!({"device": robot})).await;
    assert_eq!(homed["device"]["homed"], true, "{homed}");
    let moved = call(
        &client,
        "move_to",
        json!({"device": robot, "x": 10, "y": -5, "z": -360}),
    )
    .await;
    let position = &moved["device"]["position"];
    assert!(
        (position["x"].as_f64().unwrap() - 10.0).abs() < 0.01,
        "{moved}"
    );
    let jogged = call(
        &client,
        "jog",
        json!({"device": robot, "axis": "z", "distance": -5}),
    )
    .await;
    assert!((jogged["device"]["position"]["z"].as_f64().unwrap() + 365.0).abs() < 0.01);
    // The twin starts where the robot stands, and the robot stays there.
    let tried = call(
        &client,
        "dry_run",
        json!({"source": "G01 X30 Y0 Z-370 F100\nM03 D4\nM05\n", "path": true}),
    )
    .await;
    assert_eq!(tried["verdict"], "completed", "{tried}");
    let travel = &tried["devices"][0]["robot"];
    assert!(
        (travel["start"]["x"].as_f64().unwrap() - 10.0).abs() < 0.05,
        "{tried}"
    );
    assert!(
        (travel["end"]["x"].as_f64().unwrap() - 30.0).abs() < 0.05,
        "{tried}"
    );
    assert_eq!(travel["toolOn"], 1, "{tried}");
    assert!(travel["path"].as_array().unwrap().len() > 2, "{tried}");
    let here = call(&client, "get_device", json!({"device": robot})).await;
    assert!(
        (here["state"]["robot"]["position"]["x"]
            .as_f64()
            .unwrap_or(f64::NAN)
            - 10.0)
            .abs()
            < 0.01
            || (here["position"]["x"].as_f64().unwrap_or(f64::NAN) - 10.0).abs() < 0.01,
        "{here}"
    );
    call_err(
        &client,
        "move_to",
        json!({"device": robot, "x": 500, "z": -360}),
        "outOfWorkspace",
    )
    .await;

    let sent = call(
        &client,
        "send_command",
        json!({"device": robot, "command": "Position"}),
    )
    .await;
    assert_eq!(sent["state"], "done");
    assert_eq!(sent["origin"], "mcp");
    assert!(!sent["replies"].as_array().unwrap().is_empty(), "{sent}");
    call_err(
        &client,
        "send_command",
        json!({"device": robot, "command": "M500"}),
        "confirmRequired",
    )
    .await;

    let log = call(
        &client,
        "read_log",
        json!({"device": robot, "contains": "Position"}),
    )
    .await;
    let lines = log["lines"].as_array().unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l["dir"] == "tx" && l["origin"] == "mcp" && l["text"] == "Position"),
        "{log}"
    );
    let cursor = call(&client, "read_log", json!({})).await["nextAfterSeq"].clone();
    let newer = call(&client, "read_log", json!({"after_seq": cursor})).await;
    assert!(newer["lines"].as_array().unwrap().is_empty(), "{newer}");

    // ── after a stop the robot takes only questions until it is homed ──
    call(&client, "stop_device", json!({"device": robot})).await;
    let latched = call_err(
        &client,
        "move_to",
        json!({"device": robot, "x": 0, "y": 0, "z": -360}),
        "stopped",
    )
    .await;
    assert!(latched.contains("home"), "{latched}");

    // stop_device works with control off too; home does not.
    app.controller.set_allow_control(false).await.unwrap();
    call(&client, "stop_device", json!({"device": robot})).await;
    call_err(&client, "home", json!({"device": robot}), "controlDisabled").await;
    app.controller.set_allow_control(true).await.unwrap();
    call(&client, "home", json!({"device": robot})).await;

    // ── programs ──
    let created = call(
        &client,
        "create_program",
        json!({"name": "Mcp test", "source": PROGRAM, "device": robot}),
    )
    .await;
    assert_eq!(created["valid"], true, "{created}");
    let program = created["id"].as_str().unwrap().to_string();
    let verdict = call(
        &client,
        "run_program_and_wait",
        json!({"program": program, "timeout_ms": 60000}),
    )
    .await;
    assert_eq!(verdict["state"], "completed", "{verdict}");
    assert_eq!(verdict["finished"], true);
    assert!(
        verdict["output"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["text"] == "sum computed"),
        "{verdict}"
    );
    let sum = call(&client, "get_variable", json!({"name": "#Mcp.Sum"})).await;
    assert_eq!(sum["value"], json!(6.0));
    let waited = call(&client, "wait_for_program", json!({"program": program})).await;
    assert_eq!(waited["state"], "completed");

    call(
        &client,
        "set_variable",
        json!({"name": "Mcp.Flag", "value": true}),
    )
    .await;
    let flag = call(&client, "get_variable", json!({"name": "Mcp.Flag"})).await;
    assert_eq!(flag["type"], "bool");
    assert_eq!(flag["value"], true);
    call(&client, "delete_variable", json!({"name": "Mcp.Flag"})).await;
    call_err(
        &client,
        "get_variable",
        json!({"name": "Mcp.Flag"}),
        "notFound",
    )
    .await;

    let broken = call(
        &client,
        "create_program",
        json!({"name": "Broken", "source": "FOR #i = 1 TO\n"}),
    )
    .await;
    assert_eq!(broken["valid"], false, "{broken}");
    call_err(
        &client,
        "run_program_and_wait",
        json!({"program": broken["id"]}),
        "scriptInvalid",
    )
    .await;

    // Arguments that do not fit are tool errors; an unknown tool is a protocol error.
    call_err(
        &client,
        "home",
        json!({"device": robot, "speed": 9000}),
        "invalidArgument",
    )
    .await;
    let unknown = client
        .call_tool(rmcp::model::CallToolRequestParams::new("reset_fault"))
        .await;
    assert!(unknown.is_err());

    // ── every call was shown to the operator ──
    let activity = app.activity_through("reset_fault").await;
    let find = |tool: &str| {
        activity
            .iter()
            .filter(|a| a.tool == tool)
            .collect::<Vec<_>>()
    };
    let status_calls = find("get_status");
    assert!(status_calls[0].ok && !status_calls[0].control);
    let demo_calls = find("start_demo");
    assert!(!demo_calls[0].ok && demo_calls[0].control);
    assert!(demo_calls[0].summary.contains("controlDisabled"));
    assert!(demo_calls[1].ok);
    assert!(find("stop_all")[0].ok);
    assert!(activity
        .iter()
        .any(|a| a.summary == format!("send_command {robot} \"Position\"") && a.ok));
    assert!(find("reset_fault").iter().all(|a| !a.ok));
    assert!(find("home")
        .iter()
        .any(|a| !a.ok && a.summary.contains("invalidArgument")));

    // ── off: the server stops and the discovery file goes ──
    drop(client);
    let status = app.controller.set_enabled(false).await.unwrap();
    assert!(!status.running && status.url.is_none() && status.token.is_none());
    assert!(status.client_config.is_none());
    assert!(!app.data_dir().join("mcp.json").exists());
    app.controller.shutdown().await;
    app.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_need_the_token_and_a_local_origin() {
    let app = App::new().await;
    let status = app.start().await;
    let url = status.url.unwrap();
    let token = status.token.unwrap();
    let bearer = format!("Bearer {token}");

    assert_eq!(post(&url, &[]).await, 401, "no token");
    assert_eq!(post(&url, &[("authorization", "Bearer wrong")]).await, 401);
    assert_eq!(
        post(&url, &[("authorization", &token)]).await,
        401,
        "no scheme"
    );
    let longer = format!("{bearer}x");
    assert_eq!(post(&url, &[("authorization", &longer)]).await, 401);
    assert_eq!(
        post(
            &url,
            &[
                ("authorization", &bearer),
                ("origin", "http://evil.example")
            ]
        )
        .await,
        403
    );
    assert_eq!(
        post(
            &url,
            &[
                ("authorization", &bearer),
                ("host", "rebind.evil.example:38440")
            ]
        )
        .await,
        403
    );
    assert_eq!(
        post(
            &url,
            &[
                ("authorization", &bearer),
                ("origin", "http://localhost:1420")
            ]
        )
        .await,
        200
    );
    assert_eq!(post(&url, &[("authorization", &bearer)]).await, 200);
    app.controller.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_busy_port_is_reported_and_a_new_token_locks_old_clients_out() {
    let app = App::new().await;
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let busy = taken.local_addr().unwrap().port();

    app.controller.set_port(busy).await.unwrap();
    let status = app.controller.set_enabled(true).await.unwrap();
    assert!(status.enabled && !status.running, "{status:?}");
    assert!(status.url.is_none() && status.token.is_none());
    let error = status.last_error.clone().unwrap();
    assert!(
        error.contains(&busy.to_string()) && error.contains("in use"),
        "{error}"
    );
    assert_eq!(app.engine.mcp_status(), status);
    assert!(!app.data_dir().join("mcp.json").exists());
    // `apply` at startup behaves the same and does not panic.
    assert!(!app.controller.apply().await.running);

    // Another port: it runs, the error is gone.
    let port = free_port();
    let status = app.controller.set_port(port).await.unwrap();
    assert!(status.running && status.last_error.is_none(), "{status:?}");
    assert_eq!(status.port, port);
    let old_token = status.token.clone().unwrap();
    let url = status.url.clone().unwrap();
    // The token survives a restart of the server.
    app.controller.set_enabled(false).await.unwrap();
    let status = app.controller.set_enabled(true).await.unwrap();
    assert_eq!(status.token.as_deref(), Some(old_token.as_str()));
    let url = status.url.clone().unwrap_or(url);

    let status = app.controller.regenerate_token().await.unwrap();
    let new_token = status.token.clone().unwrap();
    assert_ne!(new_token, old_token);
    assert!(status.running);
    let url_now = status.url.clone().unwrap();
    assert_eq!(
        post(
            &url_now,
            &[("authorization", &format!("Bearer {old_token}"))]
        )
        .await,
        401
    );
    assert_eq!(
        post(
            &url_now,
            &[("authorization", &format!("Bearer {new_token}"))]
        )
        .await,
        200
    );
    let discovery: Value =
        serde_json::from_str(&std::fs::read_to_string(app.data_dir().join("mcp.json")).unwrap())
            .unwrap();
    assert_eq!(discovery["token"], json!(new_token));
    let _ = url;

    // The token file is private.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(app.data_dir().join("mcp-token"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    app.controller.shutdown().await;
    assert!(!app.data_dir().join("mcp.json").exists());
    assert!(!app.engine.mcp_status().running);
    // The port is free again.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let port = url_now
        .trim_start_matches("http://127.0.0.1:")
        .trim_end_matches("/mcp")
        .parse::<u16>()
        .unwrap();
    assert!(tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .is_ok());
    drop(taken);
}
