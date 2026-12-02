//! Plays the desktop app for manual tests of the stdio proxy (`<app> mcp`): an engine on a
//! data dir with its AI control server on, as the app runs it. Never use it on the app's own
//! data dir while the app is open.
//!
//! ```text
//! cargo run -p deltax-mcp --example app_stand_in -- --data-dir /tmp/dx [--allow-control]
//! ```
//!
//! It prints the server status as one JSON line, then follows a control file
//! `<data-dir>/stand-in.ctl` (checked every 200 ms) whose content is one of: `allow`, `deny`
//! (AI control), `on`, `off` (the server), `quit`. Without the file it runs until killed.

use deltax_core::Engine;
use deltax_mcp::McpController;
use std::path::PathBuf;
use std::time::Duration;

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let mut data_dir = None;
    let mut allow = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => data_dir = args.next().map(PathBuf::from),
            "--allow-control" => allow = true,
            other => {
                eprintln!("unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let Some(dir) = data_dir else {
        eprintln!("--data-dir <dir> is required (a test folder, never the app's own)");
        std::process::exit(2);
    };
    let engine = Engine::with_dirs(dir.clone(), dir.join("projects"))
        .await
        .expect("engine starts");
    let exe = std::env::current_exe().unwrap_or_default();
    let controller = McpController::new(engine.clone(), exe);
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .expect("free port")
        .port();
    controller.set_port(port).await.expect("port");
    controller.set_allow_control(allow).await.expect("allow");
    let status = controller.set_enabled(true).await.expect("enabled");
    println!("{}", serde_json::to_string(&status).unwrap());

    let mut activity = engine.subscribe();
    tokio::spawn(async move {
        while let Ok(event) = activity.recv().await {
            if let deltax_core::CoreEvent::McpActivity { activity } = event {
                eprintln!(
                    "activity: {} ok={} control={} {}",
                    activity.tool, activity.ok, activity.control, activity.summary
                );
            }
        }
    });

    let control = dir.join("stand-in.ctl");
    loop {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let Ok(command) = std::fs::read_to_string(&control) else {
            continue;
        };
        let _ = std::fs::remove_file(&control);
        let status = match command.trim() {
            "allow" => controller.set_allow_control(true).await,
            "deny" => controller.set_allow_control(false).await,
            "on" => controller.set_enabled(true).await,
            "off" => controller.set_enabled(false).await,
            "quit" => break,
            other => {
                eprintln!("unknown command {other:?}");
                continue;
            }
        };
        match status {
            Ok(status) => println!("{}", serde_json::to_string(&status).unwrap()),
            Err(e) => eprintln!("error: {e}"),
        }
    }
    controller.shutdown().await;
    engine.shutdown().await;
}
