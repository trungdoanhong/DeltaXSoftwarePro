//! The app without a window: `deltax-pro serve`, for a computer without a screen (a
//! Raspberry Pi in the cell). The remote door is then the interface, and it is always open:
//! a browser on the same network pairs with a code and gets the operator screen.
//!
//! Also the three helpers such a computer needs at its command line:
//! `deltax-pro remote pair` (a new pairing code) and `deltax-pro remote password` (the
//! engineer password, which the interface only lets an engineer change) and `deltax-pro remote
//! detectors` (allow the commands that start external detectors: any program, so only here).

use crate::{logging, start_services, MCP_SHUTDOWN_TIMEOUT, SHUTDOWN_TIMEOUT};
use deltax_core::access::AccessStore;
use deltax_core::vision::launch;
use deltax_core::{CommandOrigin, Engine};
use deltax_mcp::McpController;
use deltax_remote::{Headless, RemoteController};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

/// How often `serve` looks for detector commands that were allowed meanwhile.
const DETECTOR_LOOK: std::time::Duration = std::time::Duration::from_secs(5);

/// `deltax-pro --help`.
pub const USAGE: &str = "\
Delta X Software Pro

  deltax-pro                      Open the app.
  deltax-pro serve [options]      Run without a window: the interface is opened in a
                                  browser on the same network (http://<this computer>:8787).
      --port <number>             Listen on this port instead of the saved one.
      --project <path>            Open this project folder or .dxproject file first.
      --data-dir <folder>         Keep settings and projects in this folder.
      --ui <folder>               Serve the interface from this folder (a development build).
  deltax-pro remote pair          Show a new pairing code for a browser.
  deltax-pro remote password      Set, change or remove the engineer password.
  deltax-pro remote detectors     Show the detector commands that wait, and allow them.
      --data-dir <folder>         The folder `serve` was started with, if any.
  deltax-pro mcp                  The bridge AI assistants start (see Settings → AI control).
  deltax-pro --version";

#[derive(Default, Debug, PartialEq)]
struct Options {
    port: Option<u16>,
    project: Option<String>,
    data_dir: Option<PathBuf>,
    ui: Option<PathBuf>,
}

fn parse(args: impl Iterator<Item = String>, allowed: &[&str]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args;
    while let Some(name) = args.next() {
        if !allowed.contains(&name.as_str()) {
            return Err(format!("Unknown option: {name}"));
        }
        let value = args
            .next()
            .ok_or_else(|| format!("{name} needs a value."))?;
        match name.as_str() {
            "--port" => {
                let port = value
                    .parse::<u16>()
                    .ok()
                    .filter(|port| *port >= 1024)
                    .ok_or_else(|| format!("--port must be 1024 to 65535, got {value}."))?;
                options.port = Some(port);
            }
            "--project" => options.project = Some(value),
            "--data-dir" => options.data_dir = Some(PathBuf::from(value)),
            "--ui" => options.ui = Some(PathBuf::from(value)),
            _ => unreachable!("checked against `allowed`"),
        }
    }
    Ok(options)
}

fn data_dir(options: &Options) -> Result<PathBuf, String> {
    options
        .data_dir
        .clone()
        .or_else(deltax_core::default_data_dir)
        .ok_or_else(|| "This computer has no settings folder; pass --data-dir <folder>.".into())
}

/// The interface built into this program.
fn embedded_assets() -> deltax_remote::Assets {
    let context = crate::context();
    Arc::new(move |path: &str| {
        let key = tauri::utils::assets::AssetKey::from(path);
        let bytes = context.assets().get(&key)?;
        Some(deltax_remote::Asset {
            bytes: bytes.into_owned(),
            mime: deltax_remote::mime_of(path).to_string(),
        })
    })
}

fn interface_files(ui: Option<PathBuf>) -> deltax_remote::Assets {
    if let Some(dir) = ui {
        return deltax_remote::assets_from_dir(dir);
    }
    let embedded = embedded_assets();
    if embedded("index.html").is_some() {
        return embedded;
    }
    // A development build carries no interface: use the one built beside the sources.
    let built = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dist");
    if cfg!(debug_assertions) && built.join("index.html").is_file() {
        return deltax_remote::assets_from_dir(built);
    }
    embedded
}

/// `deltax-pro serve`: returns the process exit code.
pub fn serve(args: impl Iterator<Item = String>) -> i32 {
    let options = match parse(args, &["--port", "--project", "--data-dir", "--ui"]) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return 2;
        }
    };
    logging::init();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("Delta X Software Pro could not start: {e}");
            return 1;
        }
    };
    match runtime.block_on(run(options)) {
        Ok(()) => 0,
        Err(e) => {
            tracing::error!(error = %e, "serve stopped");
            eprintln!("Delta X Software Pro could not start: {e}");
            1
        }
    }
}

async fn run(options: Options) -> Result<(), String> {
    let data_dir = data_dir(&options)?;
    let engine = match &options.data_dir {
        // An own folder holds everything, the projects too.
        Some(dir) => Engine::with_dirs(dir.clone(), dir.join("projects")).await,
        None => Engine::new(data_dir.clone()).await,
    }
    .map_err(|e| e.to_string())?;
    start_services(&engine);
    let info = engine.app_info();
    tracing::info!(data_dir = %data_dir.display(), version = %info.version, "engine ready (no window)");
    println!(
        "Delta X Software Pro {} is running without a window.",
        info.version
    );

    if let Some(path) = &options.project {
        match engine.open_project(path, CommandOrigin::Manual).await {
            Ok(project) => println!("Project: {} ({})", project.name, project.path),
            Err(e) => {
                engine.shutdown().await;
                return Err(format!("The project {path} could not be opened: {e}"));
            }
        }
    } else {
        let project = engine.project_info();
        println!("Project: {} ({})", project.name, project.path);
    }

    let assets = interface_files(options.ui.clone());
    if assets("index.html").is_none() {
        println!(
            "Warning: the interface's files were not found. Start with --ui <folder of the built interface>."
        );
    }
    let door = RemoteController::new(
        engine.clone(),
        assets,
        Some(Headless { port: options.port }),
    );
    let status = door.apply().await;
    if !status.running {
        let reason = status
            .last_error
            .unwrap_or_else(|| "The remote door did not open.".into());
        engine.shutdown().await;
        return Err(reason);
    }
    println!("Open it in a browser on the same network:");
    for url in &status.urls {
        println!("  {url}");
    }
    if status.devices.is_empty() {
        match door.start_pairing().await {
            Ok(status) => {
                if let Some(pairing) = status.pairing {
                    println!(
                        "Pairing code: {} (valid for {} minutes; a new one: deltax-pro remote pair)",
                        pairing.code,
                        deltax_remote::PAIRING_TTL_MS / 60_000
                    );
                }
            }
            Err(e) => println!("No pairing code could be made: {e}"),
        }
    } else {
        println!(
            "{} paired browser(s). To pair another: deltax-pro remote pair",
            status.devices.len()
        );
    }
    if !engine.access_has_password() {
        println!(
            "No engineer password is set: a paired browser gets the operator screen only. \
             Set one with: deltax-pro remote password"
        );
    }

    // AI control as it was left in the settings (off unless someone switched it on).
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("deltax-pro"));
    let mcp = McpController::new(engine.clone(), exe);
    mcp.apply().await;

    // Nobody is here to press Connect: connect what the project marks auto-connect.
    let connected = engine
        .connect_project_devices(CommandOrigin::Manual)
        .await
        .map_err(|e| e.to_string())?;
    for outcome in connected {
        match outcome.error {
            None => println!(
                "Connected: {}{}",
                outcome.device,
                outcome
                    .port
                    .map(|port| format!(" on {port}"))
                    .unwrap_or_default()
            ),
            Some(e) => println!("Not connected: {} ({})", outcome.device, e.message),
        }
    }
    let detectors = tokio::spawn(watch_detectors(
        engine.clone(),
        data_dir.join(deltax_core::DETECTOR_APPROVALS),
    ));
    println!("Press Ctrl+C to stop.");
    let _ = std::io::stdout().flush();

    wait_for_stop().await;
    println!("Stopping…");
    detectors.abort();
    tracing::info!("shutting down (no window)");
    if tokio::time::timeout(MCP_SHUTDOWN_TIMEOUT, async {
        door.shutdown().await;
        mcp.shutdown().await;
    })
    .await
    .is_err()
    {
        tracing::warn!("the doors did not close in {MCP_SHUTDOWN_TIMEOUT:?}");
    }
    if tokio::time::timeout(SHUTDOWN_TIMEOUT, engine.shutdown())
        .await
        .is_err()
    {
        tracing::warn!("the engine did not stop in {SHUTDOWN_TIMEOUT:?}");
        // Devices may still be busy; the work is saved regardless.
        if let Err(e) = engine.flush() {
            tracing::error!(error = %e, "saving the project on exit failed");
        }
    }
    Ok(())
}

/// Ctrl+C, or the stop signal a service manager sends.
async fn wait_for_stop() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = terminate.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// `deltax-pro remote pair|password|detectors`: returns the process exit code.
pub fn remote_cli(args: impl Iterator<Item = String>) -> i32 {
    let mut args = args;
    let action = args.next();
    let options = match parse(args, &["--data-dir"]) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return 2;
        }
    };
    let data_dir = match data_dir(&options) {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let outcome = match action.as_deref() {
        Some("pair") => pair(&data_dir),
        Some("password") => password(&data_dir),
        Some("detectors") => detectors(&data_dir),
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    match outcome {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn pair(data_dir: &std::path::Path) -> Result<(), String> {
    if !data_dir.is_dir() {
        return Err(format!(
            "{} does not exist: start the app first (deltax-pro serve).",
            data_dir.display()
        ));
    }
    let pairing = deltax_remote::pairing_code_for(data_dir).map_err(|e| e.to_string())?;
    println!(
        "Pairing code: {} — type it into the browser within {} minutes.",
        pairing.code,
        deltax_remote::PAIRING_TTL_MS / 60_000
    );
    Ok(())
}

/// Show each detector command the app waits with, and allow those the person agrees to.
fn detectors(data_dir: &std::path::Path) -> Result<(), String> {
    let approvals = data_dir.join(deltax_core::DETECTOR_APPROVALS);
    let waiting = launch::waiting(&approvals);
    if waiting.is_empty() {
        println!("No detector is waiting for permission.");
        return Ok(());
    }
    for request in waiting {
        println!("Project: {}", request.project);
        println!("Vision job: {}", request.job_name);
        println!("Command: {}", request.command_line);
        println!("Folder: {}", request.folder);
        for (name, value) in &request.env {
            println!("  {name}={value}");
        }
        let answer = ask("Allow it on this computer? It can do anything your account can. [y/N] ")?;
        if matches!(answer.trim(), "y" | "Y" | "yes") {
            launch::allow_waiting(&approvals, &request).map_err(|e| e.message)?;
            println!("Allowed. The app starts it within a few seconds.");
        } else {
            println!("Not allowed.");
        }
    }
    Ok(())
}

/// Print the detector commands that wait, and keep looking for what
/// `deltax-pro remote detectors` allows: no window asks here.
async fn watch_detectors(engine: Arc<Engine>, approvals: PathBuf) {
    let mut told = Vec::new();
    loop {
        let (engine, file) = (engine.clone(), approvals.clone());
        let looked = tokio::task::spawn_blocking(move || {
            engine.vision_detectors();
            launch::waiting(&file)
        });
        let Ok(waiting) = looked.await else { return };
        for request in waiting.iter().filter(|r| !told.contains(*r)) {
            println!(
                "The Vision job {} waits to start a detector: {}\nTo allow it: deltax-pro remote detectors",
                request.job_name, request.command_line
            );
        }
        told = waiting;
        tokio::time::sleep(DETECTOR_LOOK).await;
    }
}

fn ask(question: &str) -> Result<String, String> {
    print!("{question}");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

fn password(data_dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let store = AccessStore::load(data_dir);
    println!("What you type is shown on the screen.");
    let current = if store.has_password() {
        Some(ask("Current engineer password: ")?)
    } else {
        None
    };
    let next = ask(&format!(
        "New engineer password ({} to {} characters; empty removes it): ",
        deltax_core::access::PASSWORD_CHARS.start(),
        deltax_core::access::PASSWORD_CHARS.end()
    ))?;
    let next = (!next.is_empty()).then_some(next);
    store
        .set(current.as_deref(), next.as_deref())
        .map_err(|e| e.message)?;
    println!(
        "{}",
        if next.is_some() {
            "The engineer password is set."
        } else {
            "The engineer password is removed."
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both ways to start the app start the same services beside the engine.
    #[test]
    fn a_window_or_none_the_same_services_run() {
        let shell = include_str!("lib.rs");
        let serve = include_str!("headless.rs");
        let serve = &serve[..serve.rfind("#[cfg(test)]").unwrap()];
        assert_eq!(shell.matches("start_services(&engine);").count(), 1);
        assert_eq!(serve.matches("start_services(&engine);").count(), 1);
        for service in ["awake::watch(", "plugin_store_check("] {
            assert_eq!(shell.matches(service).count(), 1, "{service}");
            assert_eq!(serve.matches(service).count(), 0, "{service}");
        }
    }

    fn args(text: &str) -> impl Iterator<Item = String> + '_ {
        text.split_whitespace().map(str::to_string)
    }

    const SERVE: &[&str] = &["--port", "--project", "--data-dir", "--ui"];

    #[test]
    fn the_options_of_serve_are_read() {
        assert_eq!(parse(args(""), SERVE), Ok(Options::default()));
        let options = parse(args("--port 9000 --data-dir /srv/dx --ui dist"), SERVE).unwrap();
        assert_eq!(options.port, Some(9000));
        assert_eq!(options.data_dir, Some(PathBuf::from("/srv/dx")));
        assert_eq!(options.ui, Some(PathBuf::from("dist")));
        assert_eq!(
            parse(args("--project /home/pi/Cell"), SERVE)
                .unwrap()
                .project,
            Some("/home/pi/Cell".to_string())
        );
    }

    #[test]
    fn wrong_options_are_refused_with_the_reason() {
        assert!(parse(args("--port 80"), SERVE)
            .unwrap_err()
            .contains("1024"));
        assert!(parse(args("--port"), SERVE)
            .unwrap_err()
            .contains("needs a value"));
        assert!(parse(args("--open"), SERVE)
            .unwrap_err()
            .contains("Unknown option"));
        // `remote pair` and its like take the data folder only.
        assert!(parse(args("--port 9000"), &["--data-dir"]).is_err());
    }

    #[test]
    fn no_waiting_detector_asks_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(detectors(dir.path()).is_ok());
    }

    #[test]
    fn a_pairing_code_needs_the_apps_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(pair(&dir.path().join("missing")).is_err());
        assert!(pair(dir.path()).is_ok());
    }
}
