//! End-to-end tests: the real `Engine` driving the protocol-faithful simulators over real
//! loopback TCP links. No hardware, no serial ports.
//!
//! These are the tests that tell us the pieces written by different people fit together:
//! link ↔ protocol ↔ broker ↔ cell ↔ script runtime ↔ project store.

use deltax_core::*;
use deltax_sim::{Fault, SimOptions, Simulator};
use std::sync::Arc;
use std::time::Duration;

/// Simulated time runs this much faster than real time.
const FAST: f64 = 40.0;

struct Bench {
    engine: Arc<Engine>,
    dir: tempfile::TempDir,
}

impl Bench {
    async fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let engine = open_engine(&dir).await;
        Self { engine, dir }
    }

    /// Timeouts short enough to test faults without waiting.
    fn short_timeouts(&self) {
        let mut settings = self.engine.get_settings();
        settings.safety.command_timeout_ms = 400;
        settings.safety.motion_timeout_ms = 1_500;
        self.engine
            .set_settings(settings, CommandOrigin::Manual)
            .expect("settings");
    }
}

async fn open_engine(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts")
}

/// Start a simulated device and serve it on a loopback TCP port.
async fn serve(model: &str) -> (Simulator, LinkConfig) {
    let sim = Simulator::spawn(
        model,
        SimOptions {
            time_scale: FAST,
            start_homed: false,
        },
    )
    .expect("simulator starts");
    let addr = sim.serve_tcp("127.0.0.1:0").await.expect("tcp served");
    let link = LinkConfig::Tcp {
        host: addr.ip().to_string(),
        port: addr.port(),
    };
    (sim, link)
}

async fn connect_robot(engine: &Engine, link: LinkConfig) -> DeviceInfo {
    let info = engine
        .quick_connect(link, None, CommandOrigin::Manual)
        .await
        .expect("robot connects");
    assert_eq!(info.connection, ConnectionState::Connected);
    info
}

/// Connect with the model picked, as the operator does for a robot that cannot be told
/// apart by its answers (a Delta X 2 stays silent on `Infor`).
async fn connect_model(engine: &Engine, link: LinkConfig, model: &str) -> DeviceInfo {
    let info = engine
        .quick_connect(link, Some(model.to_string()), CommandOrigin::Manual)
        .await
        .expect("robot connects");
    assert_eq!(info.connection, ConnectionState::Connected);
    info
}

async fn home(engine: &Engine, device: &str) -> DeviceInfo {
    engine
        .device_action(device, DeviceAction::Home, CommandOrigin::Manual)
        .await
        .expect("homing works")
        .device
}

fn robot(info: &DeviceInfo) -> &RobotState {
    info.state.robot.as_ref().expect("robot state")
}

fn is_homed(info: &DeviceInfo) -> bool {
    robot(info).homed == HomeState::Homed
}

fn position(info: &DeviceInfo) -> Position {
    robot(info).position.expect("position known")
}

fn encoder_position(info: &DeviceInfo) -> f64 {
    info.state
        .encoder
        .as_ref()
        .expect("encoder state")
        .position
        .expect("encoder position known")
}

fn code<T: std::fmt::Debug>(result: Result<T>) -> ErrorCode {
    result.expect_err("call should have been refused").code
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.02
}

/// Poll until `check` returns a value (state reached), failing after `secs`.
async fn eventually<T>(what: &str, secs: u64, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for: {what}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn worker_finished(engine: &Engine, program: &str) -> WorkerInfo {
    eventually("program to finish", 30, || {
        engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program && !w.state.is_active() && w.finished_at.is_some())
    })
    .await
}

fn number(engine: &Engine, name: &str) -> f64 {
    engine
        .get_var(name)
        .unwrap_or_else(|_| panic!("variable {name} exists"))
        .value
        .as_number()
        .unwrap_or_else(|| panic!("variable {name} is a number"))
}

// ───────────────────────────── connect and control ─────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn detects_connects_homes_and_moves_a_delta_x_3() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (_sim, link) = serve("delta-x-3").await;

    // What the start screen does: ask the port what it is.
    let probe = engine.probe(link.clone()).await.expect("probe answers");
    assert_eq!(probe.kind, DeviceKind::Robot);
    assert_eq!(probe.profile.as_deref(), Some("delta-x-3"));

    // Two clicks: Connect.
    let info = connect_robot(engine, link.clone()).await;
    let id = info.config.id.clone();
    assert_eq!(info.config.kind, DeviceKind::Robot);
    assert_eq!(info.config.profile, "delta-x-3");
    assert!(info.identity.is_some(), "identity was read");
    assert!(!is_homed(&info), "a fresh robot is not homed");
    assert_eq!(engine.list_devices().len(), 1);

    // Connecting the same endpoint again reuses the device instead of adding a twin.
    let again = engine
        .quick_connect(link, None, CommandOrigin::Manual)
        .await
        .expect("reconnect");
    assert_eq!(again.config.id, id);
    assert_eq!(engine.list_devices().len(), 1);

    // Safety rule: no motion before homing.
    let refused = engine
        .device_action(
            &id,
            DeviceAction::Jog {
                axis: Axis::Z,
                distance: -5.0,
                feed: None,
            },
            CommandOrigin::Manual,
        )
        .await;
    assert_eq!(code(refused), ErrorCode::NotHomed);

    let homed = home(engine, &id).await;
    assert!(is_homed(&homed));
    assert!(robot(&homed).position_trusted);
    let start = position(&homed);

    // Relative step, then an absolute move that keeps Z.
    let stepped = engine
        .device_action(
            &id,
            DeviceAction::Jog {
                axis: Axis::Z,
                distance: -20.0,
                feed: None,
            },
            CommandOrigin::Manual,
        )
        .await
        .expect("jog works")
        .device;
    assert!(near(position(&stepped).z, start.z - 20.0));

    let moved = engine
        .device_action(
            &id,
            DeviceAction::MoveTo {
                target: PositionTarget {
                    x: Some(15.0),
                    y: Some(-10.0),
                    ..PositionTarget::default()
                },
                relative: false,
                motion: None,
            },
            CommandOrigin::Manual,
        )
        .await
        .expect("move works");
    assert!(moved.commands.iter().all(|c| c.state == CommandState::Done));
    let after = engine
        .device_action(&id, DeviceAction::QueryPosition, CommandOrigin::Manual)
        .await
        .expect("position query")
        .device;
    let p = position(&after);
    assert!(near(p.x, 15.0) && near(p.y, -10.0) && near(p.z, start.z - 20.0));

    // The console path: a raw line, awaited.
    let record = engine
        .send_command_wait(&id, "Position", CommandOrigin::Manual, None)
        .await
        .expect("raw query");
    assert_eq!(record.state, CommandState::Done);
    assert!(!record.replies.is_empty(), "the reply line is captured");

    // A far-away target is refused by the app, not sent.
    let outside = engine
        .device_action(
            &id,
            DeviceAction::MoveTo {
                target: PositionTarget {
                    x: Some(5_000.0),
                    ..PositionTarget::default()
                },
                relative: false,
                motion: None,
            },
            CommandOrigin::Manual,
        )
        .await;
    assert_eq!(code(outside), ErrorCode::OutOfWorkspace);

    // Everything on the wire is in the device log.
    let log = engine.log_query(LogQuery {
        device: Some(id.clone()),
        limit: 1_000,
        ..LogQuery::default()
    });
    assert!(log.lines.iter().any(|l| l.dir == LogDir::Tx));
    assert!(log.lines.iter().any(|l| l.dir == LogDir::Rx));
    assert!(log
        .lines
        .iter()
        .any(|l| l.dir == LogDir::Tx && l.text.starts_with("G28")));

    let off = engine
        .disconnect_device(&id, CommandOrigin::Manual)
        .await
        .expect("disconnect");
    assert_eq!(off.connection, ConnectionState::Disconnected);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn try_the_simulator_needs_no_setup() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let demo = engine
        .start_demo(None, CommandOrigin::Manual)
        .await
        .expect("demo starts");
    assert_eq!(demo.connection, ConnectionState::Connected);
    assert_eq!(demo.config.profile, DEFAULT_DEMO_MODEL);
    assert!(matches!(demo.config.link, LinkConfig::Simulated { .. }));

    // Every profile the app ships can be simulated, or says so.
    for profile in engine.list_profiles().into_iter().filter(|p| p.simulated) {
        let info = engine
            .start_demo(Some(profile.id.clone()), CommandOrigin::Manual)
            .await
            .unwrap_or_else(|e| panic!("demo of {} failed: {e}", profile.id));
        assert_eq!(
            info.connection,
            ConnectionState::Connected,
            "{}",
            profile.id
        );
        assert_eq!(info.config.kind, profile.kind, "{}", profile.id);
    }
    engine.shutdown().await;
}

// ───────────────────────────── the examples the app offers ─────────────────────────────

/// A program the UI offers in an empty project. The UI's own tests keep these files equal
/// to what it inserts (`src/panels/program/examples.test.ts`).
fn app_example(name: &str) -> String {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/gscript/app-examples/"
    );
    std::fs::read_to_string(format!("{dir}{name}"))
        .unwrap_or_else(|e| panic!("example {name}: {e}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_examples_offered_in_the_app_are_valid_and_run() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    for name in [
        "count.en.gscript",
        "count.vi.gscript",
        "pick.en.gscript",
        "pick.vi.gscript",
        "smooth.en.gscript",
        "smooth.vi.gscript",
        "glue.en.gscript",
        "glue.vi.gscript",
        "vision.en.gscript",
        "vision.vi.gscript",
    ] {
        let checked = engine.gscript_validate(&app_example(name));
        assert!(
            checked.diagnostics.is_empty(),
            "{name}: {:?}",
            checked.diagnostics
        );
    }

    // The counting loop needs no device.
    let count = engine
        .create_program(
            "Count",
            Some(app_example("count.en.gscript")),
            CommandOrigin::Manual,
        )
        .expect("program saved");
    engine
        .run_program(&count.id, RunOptions::default(), CommandOrigin::Manual)
        .expect("count starts");
    let ended = worker_finished(engine, &count.id).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    assert_eq!(number(engine, "Tray.Count"), 12.0);

    // Pick and place, as inserted: it stops at its own check before anything moves.
    let (_sim, link) = serve("delta-x-3").await;
    let id = connect_robot(engine, link).await.config.id;
    let source = app_example("pick.en.gscript");
    let pick = engine
        .create_program("Pick", Some(source.clone()), CommandOrigin::Manual)
        .expect("program saved");
    let on_robot = RunOptions {
        default_device: Some(id.clone()),
        from_line: None,
    };
    engine
        .run_program(&pick.id, on_robot.clone(), CommandOrigin::Manual)
        .expect("pick starts");
    let ended = worker_finished(engine, &pick.id).await;
    assert_eq!(ended.state, WorkerState::Failed, "{:?}", ended.error);
    assert!(!is_homed(&engine.get_device(&id).expect("device")));
    assert_eq!(engine.cell_state().mode, CellMode::Ready);

    // Once the user has confirmed the positions it homes, picks and places on a Delta X 3.
    assert!(source.contains("#Checked = 0"));
    engine
        .save_program(
            &pick.id,
            &source.replace("#Checked = 0", "#Checked = 1"),
            None,
            CommandOrigin::Manual,
        )
        .expect("program saved");
    engine
        .run_program(&pick.id, on_robot, CommandOrigin::Manual)
        .expect("pick starts again");
    let ended = worker_finished(engine, &pick.id).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    let end = position(&engine.get_device(&id).expect("device"));
    assert!(
        near(end.x, 60.0) && near(end.y, 0.0) && near(end.z, -344.0),
        "{end:?}"
    );

    // The smooth-path example, once checked, runs its wave there and back and ends where it began.
    let source = app_example("smooth.en.gscript").replace("#Checked = 0", "#Checked = 1");
    let smooth = engine
        .create_program("Smooth", Some(source), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .run_program(
            &smooth.id,
            RunOptions {
                default_device: Some(id.clone()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("smooth starts");
    let ended = worker_finished(engine, &smooth.id).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    let end = position(&engine.get_device(&id).expect("device"));
    assert!(
        near(end.x, 60.0) && near(end.y, 0.0) && near(end.z, -344.0),
        "{end:?}"
    );

    // Glue on a moving belt, once checked: it follows the belt, glues the rectangle on the
    // part and lets the robot go again.
    let source = app_example("glue.en.gscript").replace("#Checked = 0", "#Checked = 1");
    let glue = engine
        .create_program("Glue", Some(source), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .run_program(
            &glue.id,
            RunOptions {
                default_device: Some(id.clone()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("glue starts");
    let ended = worker_finished(engine, &glue.id).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    let robot = engine.get_device(&id).expect("device");
    assert!(robot
        .state
        .robot
        .as_ref()
        .is_some_and(|r| r.tracking.is_none()));
    // Where the part's first corner went: down the belt (+Y) from where it was, at the safe
    // height. SYNC OFF came while the lift was still queued, so the robot slowed down along
    // its way instead of stopping dead: it ends a little past the last point.
    let end = position(&robot);
    assert!(
        near(end.x, -15.0) && end.y > -60.0 + 20.0 && (end.z + 344.0).abs() < 1.0,
        "{end:?}"
    );

    // Pick what the camera sees, once checked: it asks the practice job of Vision and
    // brings each of the 11 parts on its table to the place spot.
    engine
        .vision_practice(false, CommandOrigin::Manual)
        .expect("practice job");
    let source = app_example("vision.en.gscript").replace("#Checked = 0", "#Checked = 1");
    let vision = engine
        .create_program("Vision", Some(source), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .run_program(
            &vision.id,
            RunOptions {
                default_device: Some(id.clone()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("vision starts");
    let ended = worker_finished(engine, &vision.id).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    assert_eq!(number(engine, "Count"), 11.0);
    let end = position(&engine.get_device(&id).expect("device"));
    assert!(
        near(end.x, 0.0) && near(end.y, -100.0) && near(end.z, -344.0),
        "{end:?}"
    );
    engine.shutdown().await;
}

// ───────────────────────────── faults ─────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lost_reply_quarantines_the_device_until_the_operator_recovers_it() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    bench.short_timeouts();
    let (sim, link) = serve("delta-x-3").await;
    let id = connect_robot(engine, link).await.config.id;
    home(engine, &id).await;

    // The robot swallows the next acknowledgement.
    sim.inject(Fault::DropAcks { count: 1 });
    let lost = engine
        .send_command_wait(&id, "G90", CommandOrigin::Manual, None)
        .await;
    assert_eq!(code(lost), ErrorCode::Timeout);

    let cell = engine.cell_state();
    assert_eq!(cell.mode, CellMode::Faulted);
    assert_eq!(
        cell.fault.as_ref().and_then(|f| f.device.clone()),
        Some(id.clone())
    );
    assert!(cell.quarantined.contains(&id));
    assert!(engine.get_device(&id).expect("device").queue.quarantined);

    // Nothing more goes to that device, not even a query.
    let refused = engine
        .send_command_wait(&id, "Position", CommandOrigin::Manual, None)
        .await;
    assert_eq!(code(refused), ErrorCode::Quarantined);
    sim.inject(Fault::Clear);

    // Only the operator can reset, only after confirming, only once the device is back.
    assert_eq!(
        code(engine.cell_reset_fault(true, CommandOrigin::Mcp)),
        ErrorCode::ConfirmRequired
    );
    assert_eq!(
        code(engine.cell_reset_fault(false, CommandOrigin::Manual)),
        ErrorCode::ConfirmRequired
    );
    assert_eq!(
        code(engine.cell_reset_fault(true, CommandOrigin::Manual)),
        ErrorCode::Quarantined
    );

    let back = engine
        .cell_recover_device(&id, CommandOrigin::Manual)
        .await
        .expect("reconnect");
    assert_eq!(back.connection, ConnectionState::Connected);
    assert!(!back.queue.quarantined);
    assert_eq!(engine.cell_state().mode, CellMode::Faulted);

    let ready = engine
        .cell_reset_fault(true, CommandOrigin::Manual)
        .expect("reset");
    assert_eq!(ready.mode, CellMode::Ready);
    assert!(ready.fault.is_none());

    // And the robot is usable again.
    assert!(is_homed(&home(engine, &id).await));
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rejected_command_fails_without_a_fault() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (sim, link) = serve("delta-x-3").await;
    let id = connect_robot(engine, link).await.config.id;
    home(engine, &id).await;

    sim.inject(Fault::RejectNext {
        line: "Error: test rejection".into(),
    });
    let rejected = engine
        .send_command_wait(&id, "G90", CommandOrigin::Manual, None)
        .await;
    assert_eq!(code(rejected), ErrorCode::DeviceRejected);
    assert_eq!(engine.cell_state().mode, CellMode::Ready);
    assert!(!engine.get_device(&id).expect("device").queue.quarantined);

    // The next command is unaffected.
    engine
        .send_command_wait(&id, "G90", CommandOrigin::Manual, None)
        .await
        .expect("next command works");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unplugged_device_is_noticed_and_can_be_reconnected() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (sim, link) = serve("delta-x-3").await;
    let id = connect_robot(engine, link).await.config.id;

    sim.inject(Fault::Disconnect);
    eventually("the lost link to show", 5, || {
        let d = engine.get_device(&id).ok()?;
        (d.connection == ConnectionState::Lost).then_some(())
    })
    .await;
    // Nothing was running: no fault, but the device takes no commands.
    assert_eq!(engine.cell_state().mode, CellMode::Ready);
    let refused = engine
        .send_command_wait(&id, "Position", CommandOrigin::Manual, None)
        .await;
    assert!(matches!(
        code(refused),
        ErrorCode::NotConnected | ErrorCode::Quarantined
    ));

    sim.inject(Fault::Clear);
    let back = engine
        .connect_device(&id, CommandOrigin::Manual)
        .await
        .expect("reconnect");
    assert_eq!(back.connection, ConnectionState::Connected);
    assert!(!back.queue.quarantined);
    engine.shutdown().await;
}

// ───────────────────────────── AI access ─────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ai_is_read_only_until_the_operator_allows_control() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (_sim, link) = serve("delta-x-3").await;
    let id = connect_robot(engine, link).await.config.id;

    assert!(!engine.get_settings().mcp.allow_control, "off by default");
    assert_eq!(
        code(engine.send_command(&id, "G28", CommandOrigin::Mcp)),
        ErrorCode::ControlDisabled
    );
    let refused = engine
        .device_action(&id, DeviceAction::Home, CommandOrigin::Mcp)
        .await;
    assert_eq!(code(refused), ErrorCode::ControlDisabled);
    // Every engine call that changes something checks the caller, not only the MCP server.
    let ai = || CommandOrigin::Mcp;
    assert_eq!(
        code(engine.start_demo(None, ai()).await),
        ErrorCode::ControlDisabled
    );
    assert_eq!(
        code(engine.disconnect_device(&id, ai()).await),
        ErrorCode::ControlDisabled
    );
    assert_eq!(
        code(engine.create_program("ai", Some("G28".into()), ai())),
        ErrorCode::ControlDisabled
    );
    assert_eq!(
        code(engine.set_var("#Ai", VarValue::Number(1.0), false, ai())),
        ErrorCode::ControlDisabled
    );
    assert_eq!(
        code(engine.new_project("ai", None, ai()).await),
        ErrorCode::ControlDisabled
    );
    assert_eq!(
        code(engine.set_settings(engine.get_settings(), ai())),
        ErrorCode::ControlDisabled
    );
    assert_eq!(engine.list_devices().len(), 1, "nothing was added");
    assert!(engine.list_programs().iter().all(|p| p.name != "ai"));
    // Reading and stopping are always possible.
    assert!(engine.get_device(&id).is_ok());
    engine.stop_all(CommandOrigin::Mcp).await;

    // AI can never change its own access.
    let mut grab = engine.get_settings().mcp;
    grab.allow_control = true;
    assert_eq!(
        code(engine.set_mcp_settings(grab.clone(), ai())),
        ErrorCode::ConfirmRequired
    );
    assert_eq!(
        code(engine.allow_control_for_this_run(ai())),
        ErrorCode::ConfirmRequired
    );
    assert!(!engine.control_allowed());

    // Saving settings can never widen AI access…
    let mut sneaky = engine.get_settings();
    sneaky.mcp.allow_control = true;
    let saved = engine
        .set_settings(sneaky, CommandOrigin::Manual)
        .expect("settings");
    assert!(!saved.mcp.allow_control);

    // …only the operator's dedicated switch can.
    let mut mcp = engine.get_settings().mcp;
    mcp.allow_control = true;
    engine
        .set_mcp_settings(mcp, CommandOrigin::Manual)
        .expect("operator allows control");
    let outcome = engine
        .device_action(&id, DeviceAction::Home, CommandOrigin::Mcp)
        .await
        .expect("AI may home now");
    assert!(is_homed(&outcome.device));

    // Even then AI cannot reset a fault, nor rewrite what the robot stores, nor take
    // its own access away from the operator.
    assert_eq!(
        code(engine.cell_reset_fault(true, CommandOrigin::Mcp)),
        ErrorCode::ConfirmRequired
    );
    assert_eq!(
        code(engine.send_command(&id, "M500", CommandOrigin::Mcp)),
        ErrorCode::ConfirmRequired
    );
    assert_eq!(
        code(
            engine
                .send_command_wait(&id, "M53 10 0 0 1", CommandOrigin::Mcp, None)
                .await
        ),
        ErrorCode::ConfirmRequired
    );
    assert_eq!(
        code(engine.set_mcp_settings(grab, ai())),
        ErrorCode::ConfirmRequired
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_cannot_rewrite_what_the_robot_stores() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (_sim, link) = serve("delta-x-3").await;
    let id = connect_robot(engine, link).await.config.id;
    let program = engine
        .create_program("store", Some("M500\n".into()), CommandOrigin::Manual)
        .expect("program");
    engine
        .set_program_device(&program.id, Some(id.clone()), CommandOrigin::Manual)
        .expect("device");
    engine
        .run_program(&program.id, RunOptions::default(), CommandOrigin::Manual)
        .expect("starts");
    let ended = worker_finished(engine, &program.id).await;
    assert_eq!(ended.state, WorkerState::Failed, "{ended:?}");
    let sent = engine.log_query(LogQuery {
        device: Some(id.clone()),
        contains: Some("M500".into()),
        ..LogQuery::default()
    });
    assert!(
        !sent.lines.iter().any(|line| line.dir == LogDir::Tx),
        "M500 reached the robot: {sent:?}"
    );
    // The operator's console still can.
    engine
        .send_command_wait(&id, "M500", CommandOrigin::Manual, None)
        .await
        .expect("the operator may save settings");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn allowing_control_for_one_run_is_never_saved() {
    let dir = tempfile::tempdir().expect("temp dir");
    {
        let engine = open_engine(&dir).await;
        engine
            .allow_control_for_this_run(CommandOrigin::Manual)
            .expect("operator");
        assert!(engine.control_allowed());
        assert!(!engine.get_settings().mcp.allow_control);
        engine
            .start_demo(None, CommandOrigin::Mcp)
            .await
            .expect("AI may act during this run");
        engine.shutdown().await;
    }
    let engine = open_engine(&dir).await;
    assert!(!engine.control_allowed(), "a new run starts read-only");
    engine.shutdown().await;
}

// ───────────────────────────── programs ─────────────────────────────

const PICK_PROGRAM: &str = "\
; moves the robot, counts, then waits for the test to release it
#Test.Done = 0
#Test.Sum = 0
G28
G91
FOR #Test.i = 1 TO 3 STEP 1
    G01 Z-5
    #Test.Sum = #Test.Sum + #Test.i
ENDFOR
G90
WHILE #Test.Go == 0
    G04 P20
ENDWHILE
#Test.Done = 1
";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_drives_the_robot_and_locks_out_manual_motion() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (_sim, link) = serve("delta-x-3").await;
    let id = connect_robot(engine, link).await.config.id;
    engine
        .set_var(
            "Test.Go",
            VarValue::Number(0.0),
            false,
            CommandOrigin::Manual,
        )
        .expect("variable");

    let check = engine.gscript_validate(PICK_PROGRAM);
    assert!(check.ok, "program is valid: {:?}", check.diagnostics);
    let program = engine
        .create_program(
            "Pick test",
            Some(PICK_PROGRAM.to_string()),
            CommandOrigin::Manual,
        )
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: Some(id.clone()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("program starts");

    // It reaches the wait loop with the moves done.
    eventually("the moves to finish", 30, || {
        (engine.get_var("Test.Sum").ok()?.value.as_number()? == 6.0).then_some(())
    })
    .await;
    let cell = engine.cell_state();
    assert_eq!(cell.mode, CellMode::AutoRunning);
    assert_eq!(cell.running, vec![program.id.clone()]);

    // While a program runs: no manual motion, queries still fine, no second start.
    let manual = engine
        .device_action(
            &id,
            DeviceAction::Jog {
                axis: Axis::X,
                distance: 1.0,
                feed: None,
            },
            CommandOrigin::Manual,
        )
        .await;
    assert_eq!(code(manual), ErrorCode::CellAuto);
    engine
        .send_command_wait(&id, "Position", CommandOrigin::Manual, None)
        .await
        .expect("queries are allowed in Auto");
    assert_eq!(
        code(engine.run_program(&program.id, RunOptions::default(), CommandOrigin::Manual)),
        ErrorCode::Busy
    );
    assert_eq!(
        code(engine.delete_program(&program.id, CommandOrigin::Manual)),
        ErrorCode::Busy,
        "a running program cannot be deleted"
    );

    // Release it.
    engine
        .set_var(
            "Test.Go",
            VarValue::Number(1.0),
            false,
            CommandOrigin::Manual,
        )
        .expect("variable");
    let done = worker_finished(engine, &program.id).await;
    assert_eq!(done.state, WorkerState::Completed, "{:?}", done.error);
    assert_eq!(number(engine, "Test.Done"), 1.0);

    let cell = engine.cell_state();
    assert_eq!(cell.mode, CellMode::Ready);
    assert!(cell.running.is_empty());

    // The robot is where the program left it, and manual control is back.
    let info = engine
        .device_action(&id, DeviceAction::QueryPosition, CommandOrigin::Manual)
        .await
        .expect("query")
        .device;
    assert!(is_homed(&info));
    let z_after_program = position(&info).z;
    let jogged = engine
        .device_action(
            &id,
            DeviceAction::Jog {
                axis: Axis::Z,
                distance: 5.0,
                feed: None,
            },
            CommandOrigin::Manual,
        )
        .await
        .expect("manual jog after the program")
        .device;
    assert!(near(position(&jogged).z, z_after_program + 5.0));
    engine.shutdown().await;
}

const ENDLESS_PROGRAM: &str = "\
G28
G91
WHILE 1
    G01 Z-2
    G01 Z2
ENDWHILE
";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_ends_programs_without_a_fault() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (_sim, link) = serve("delta-x-3").await;
    let id = connect_robot(engine, link).await.config.id;
    let program = engine
        .create_program(
            "Endless",
            Some(ENDLESS_PROGRAM.to_string()),
            CommandOrigin::Manual,
        )
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: Some(id.clone()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("program starts");
    eventually("the loop to be running", 30, || {
        let w = engine.list_workers().into_iter().next()?;
        (w.line.unwrap_or(0) >= 4).then_some(())
    })
    .await;

    // The STOP button.
    tokio::time::timeout(
        Duration::from_secs(3),
        engine.stop_all(CommandOrigin::Manual),
    )
    .await
    .expect("stop is bounded");
    let ended = worker_finished(engine, &program.id).await;
    assert_eq!(ended.state, WorkerState::Idle, "{:?}", ended.error);
    eventually("the cell to be ready again", 3, || {
        (engine.cell_state().mode == CellMode::Ready).then_some(())
    })
    .await;
    assert!(engine.cell_state().fault.is_none());
    assert!(!engine.get_device(&id).expect("device").queue.quarantined);

    // Usable right away.
    assert!(is_homed(&home(engine, &id).await));
    engine.shutdown().await;
}

/// The simulated robot's own view of its stop latch (not the app's).
fn device_is_stopped(sim: &Simulator) -> bool {
    sim.snapshot()["stopped"].as_bool().expect("robot snapshot")
}

async fn stopped_robot(engine: &Engine, id: &str) -> DeviceInfo {
    eventually("the app to know the robot is stopped", 3, || {
        let info = engine.get_device(id).ok()?;
        robot(&info).stopped.then_some(info)
    })
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn after_a_stop_the_robot_takes_only_questions_until_it_is_homed() {
    for model in ["delta-x-3", "delta-x-2"] {
        let bench = Bench::new().await;
        let engine = &bench.engine;
        bench.short_timeouts();
        let (sim, link) = serve(model).await;
        let id = connect_model(engine, link, model).await.config.id;
        assert!(!robot(&engine.get_device(&id).expect("device")).stopped);
        home(engine, &id).await;

        engine
            .stop_device(&id, CommandOrigin::Manual)
            .await
            .expect("stop");
        stopped_robot(engine, &id).await;
        assert!(device_is_stopped(&sim), "{model}");

        // Anything the robot would queue is refused at once: it never reaches the wire, so
        // there is no timeout, no fault and nothing left behind to run later.
        for line in ["G01 X5", "M03", "G28"] {
            let started = std::time::Instant::now();
            let refused = engine
                .send_command_wait(&id, line, CommandOrigin::Manual, None)
                .await;
            assert_eq!(code(refused), ErrorCode::Stopped, "{model}: {line}");
            assert!(
                started.elapsed() < Duration::from_millis(200),
                "{model}: {line} was not refused at once"
            );
        }
        let jog = engine
            .device_action(
                &id,
                DeviceAction::Jog {
                    axis: Axis::X,
                    distance: 1.0,
                    feed: None,
                },
                CommandOrigin::Manual,
            )
            .await;
        assert_eq!(code(jog), ErrorCode::Stopped, "{model}");
        assert_eq!(engine.cell_state().mode, CellMode::Ready, "{model}");
        assert!(!engine.get_device(&id).expect("device").queue.quarantined);

        // A program does not get past its first device line either, and that is not a fault.
        let program = engine
            .create_program("Move", Some("G01 X5\n".to_string()), CommandOrigin::Manual)
            .expect("program saved");
        engine
            .run_program(
                &program.id,
                RunOptions {
                    default_device: Some(id.clone()),
                    from_line: None,
                },
                CommandOrigin::Manual,
            )
            .expect("program starts");
        let ended = worker_finished(engine, &program.id).await;
        assert_eq!(
            ended.state,
            WorkerState::Failed,
            "{model}: {:?}",
            ended.error
        );
        eventually("the cell to be ready again", 3, || {
            (engine.cell_state().mode == CellMode::Ready).then_some(())
        })
        .await;
        assert!(engine.cell_state().fault.is_none(), "{model}");

        // Questions are still answered, and the robot is still stopped.
        engine
            .send_command_wait(&id, "DeltaState", CommandOrigin::Manual, None)
            .await
            .expect("a question is answered");
        assert!(device_is_stopped(&sim), "{model}");
        assert!(robot(&engine.get_device(&id).expect("device")).stopped);

        // Home is what resumes it.
        let homed = home(engine, &id).await;
        assert!(is_homed(&homed), "{model}");
        assert!(!robot(&homed).stopped, "{model}");
        assert!(!device_is_stopped(&sim), "{model}");
        engine
            .device_action(
                &id,
                DeviceAction::Jog {
                    axis: Axis::Z,
                    distance: -5.0,
                    feed: None,
                },
                CommandOrigin::Manual,
            )
            .await
            .unwrap_or_else(|e| panic!("{model}: jog after home: {e:?}"));

        // A program that homes first does what Home does: stopped again, it runs at once.
        engine
            .stop_device(&id, CommandOrigin::Manual)
            .await
            .expect("stop");
        stopped_robot(engine, &id).await;
        let program = engine
            .create_program(
                "Home then move",
                Some("G28\nG91\nG01 Z-5\nG90\n".to_string()),
                CommandOrigin::Manual,
            )
            .expect("program saved");
        engine
            .run_program(
                &program.id,
                RunOptions {
                    default_device: Some(id.clone()),
                    from_line: None,
                },
                CommandOrigin::Manual,
            )
            .expect("program starts");
        let ended = worker_finished(engine, &program.id).await;
        assert_eq!(
            ended.state,
            WorkerState::Completed,
            "{model}: {:?}",
            ended.error
        );
        let after = engine.get_device(&id).expect("device");
        assert!(is_homed(&after), "{model}");
        assert!(!robot(&after).stopped, "{model}");
        assert!(!device_is_stopped(&sim), "{model}");
        assert!(engine.cell_state().fault.is_none(), "{model}");
        engine.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn connecting_never_resumes_a_stopped_robot() {
    for model in ["delta-x-3", "delta-x-2"] {
        let bench = Bench::new().await;
        let engine = &bench.engine;
        bench.short_timeouts();
        let (sim, link) = serve(model).await;
        let id = connect_model(engine, link, model).await.config.id;
        home(engine, &id).await;
        engine
            .stop_device(&id, CommandOrigin::Manual)
            .await
            .expect("stop");
        stopped_robot(engine, &id).await;

        // Unplug the app, not the robot: the robot keeps its stop.
        engine
            .disconnect_device(&id, CommandOrigin::Manual)
            .await
            .expect("disconnect");
        let back = engine
            .connect_device(&id, CommandOrigin::Manual)
            .await
            .expect("reconnect");
        assert_eq!(back.connection, ConnectionState::Connected, "{model}");
        assert!(
            device_is_stopped(&sim),
            "{model}: connecting resumed the robot"
        );
        assert!(
            robot(&back).stopped,
            "{model}: the app did not learn the robot is stopped"
        );
        let refused = engine
            .send_command_wait(&id, "G01 X5", CommandOrigin::Manual, None)
            .await;
        assert_eq!(code(refused), ErrorCode::Stopped, "{model}");

        // The operator homes it; from then on it moves again.
        let homed = home(engine, &id).await;
        assert!(is_homed(&homed) && !robot(&homed).stopped, "{model}");
        assert!(!device_is_stopped(&sim), "{model}");
        engine.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_device_fault_ends_the_program_as_faulted() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    bench.short_timeouts();
    let (sim, link) = serve("delta-x-3").await;
    let id = connect_robot(engine, link).await.config.id;
    let program = engine
        .create_program(
            "Endless",
            Some(ENDLESS_PROGRAM.to_string()),
            CommandOrigin::Manual,
        )
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: Some(id.clone()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("program starts");
    eventually("the loop to be running", 30, || {
        let w = engine.list_workers().into_iter().next()?;
        (w.line.unwrap_or(0) >= 4).then_some(())
    })
    .await;

    sim.inject(Fault::DropAcks { count: 1 });
    let ended = worker_finished(engine, &program.id).await;
    assert_eq!(ended.state, WorkerState::Faulted);
    assert!(ended.error.is_some(), "the worker says why it stopped");
    let cell = engine.cell_state();
    assert_eq!(cell.mode, CellMode::Faulted);
    assert!(cell.running.is_empty());
    // A faulted cell starts nothing.
    assert_eq!(
        code(engine.run_program(&program.id, RunOptions::default(), CommandOrigin::Manual)),
        ErrorCode::CellFaulted
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_invalid_program_never_starts() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let source = "IF #A > 1\n    G01 X10\n";
    let check = engine.gscript_validate(source);
    assert!(!check.ok);
    assert!(check
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Error && d.code.starts_with("GS1")));
    let program = engine
        .create_program("Broken", Some(source.to_string()), CommandOrigin::Manual)
        .expect("saved anyway: it is the user's text");
    assert_eq!(
        code(engine.run_program(&program.id, RunOptions::default(), CommandOrigin::Manual)),
        ErrorCode::ScriptInvalid
    );
    assert_eq!(engine.cell_state().mode, CellMode::Ready);
    engine.shutdown().await;
}

// ───────────────────────────── other devices ─────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn conveyor_and_encoder_share_one_board() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (_sim, link) = serve("x-conveyor").await;

    let conveyor = engine
        .quick_connect(
            link.clone(),
            Some("x-conveyor".into()),
            CommandOrigin::Manual,
        )
        .await
        .expect("conveyor connects");
    assert_eq!(conveyor.config.kind, DeviceKind::Conveyor);
    let encoder = engine
        .add_device(
            NewDevice {
                name: None,
                kind: DeviceKind::Encoder,
                profile: "x-encoder".into(),
                link,
            },
            CommandOrigin::Manual,
        )
        .expect("encoder added");
    let encoder = engine
        .connect_device(&encoder.config.id, CommandOrigin::Manual)
        .await
        .expect("encoder connects");
    assert_eq!(encoder.connection, ConnectionState::Connected);
    let (belt, enc) = (conveyor.config.id, encoder.config.id);

    let before = engine
        .device_action(&enc, DeviceAction::EncoderRead, CommandOrigin::Manual)
        .await
        .expect("encoder read")
        .device;
    let start = encoder_position(&before);

    engine
        .device_action(
            &belt,
            DeviceAction::ConveyorSetMode {
                mode: ConveyorMode::Velocity,
            },
            CommandOrigin::Manual,
        )
        .await
        .expect("mode");
    let running = engine
        .device_action(
            &belt,
            DeviceAction::ConveyorRun { speed: 100.0 },
            CommandOrigin::Manual,
        )
        .await
        .expect("run")
        .device;
    let state = running.state.conveyor.as_ref().expect("conveyor state");
    assert_eq!(state.mode, ConveyorMode::Velocity);
    tokio::time::sleep(Duration::from_millis(200)).await;
    engine
        .device_action(
            &belt,
            DeviceAction::ConveyorRun { speed: 0.0 },
            CommandOrigin::Manual,
        )
        .await
        .expect("stop belt");

    let after = engine
        .device_action(&enc, DeviceAction::EncoderRead, CommandOrigin::Manual)
        .await
        .expect("encoder read")
        .device;
    let end = encoder_position(&after);
    assert!(
        (end - start).abs() > 1.0,
        "the encoder followed the belt: {start} → {end}"
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slider_is_added_by_hand_and_moves() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (_sim, link) = serve("slider-x").await;

    // No documented handshake: probing finds nothing, the user picks the model.
    assert_eq!(
        code(
            engine
                .quick_connect(link.clone(), None, CommandOrigin::Manual)
                .await
        ),
        ErrorCode::NotRecognized
    );
    assert!(engine.list_devices().is_empty(), "nothing was left behind");

    let slider = engine
        .quick_connect(link, Some("slider-x".into()), CommandOrigin::Manual)
        .await
        .expect("slider connects");
    let id = slider.config.id;
    engine
        .device_action(&id, DeviceAction::SliderHome, CommandOrigin::Manual)
        .await
        .expect("home");
    let moved = engine
        .device_action(
            &id,
            DeviceAction::SliderMoveTo {
                position: 120.0,
                speed: None,
                accel: None,
            },
            CommandOrigin::Manual,
        )
        .await
        .expect("move")
        .device;
    let state = moved.state.slider.as_ref().expect("slider state");
    assert!(near(state.position.expect("position known"), 120.0));
    engine.shutdown().await;
}

// ───────────────────────────── user data ─────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn everything_the_user_made_survives_a_restart() {
    let bench = Bench::new().await;
    let link = LinkConfig::Tcp {
        host: "192.168.1.100".into(),
        port: 8844,
    };
    let (program_id, device_id, layout) = {
        let engine = &bench.engine;
        let program = engine
            .create_program("Sorting", Some("G28\n".into()), CommandOrigin::Manual)
            .expect("program");
        let saved = engine
            .save_program(
                &program.id,
                "G28\nG01 Z-300\n",
                Some(program.revision),
                CommandOrigin::Manual,
            )
            .expect("save");
        assert_eq!(saved.revision, program.revision + 1);
        // A stale editor cannot overwrite newer text.
        assert_eq!(
            code(engine.save_program(
                &program.id,
                "old",
                Some(program.revision),
                CommandOrigin::Manual
            )),
            ErrorCode::Conflict
        );
        engine
            .set_var(
                "Pick.Height",
                VarValue::Number(-310.5),
                true,
                CommandOrigin::Manual,
            )
            .expect("persistent variable");
        engine
            .set_var(
                "Run.Counter",
                VarValue::Number(7.0),
                false,
                CommandOrigin::Manual,
            )
            .expect("runtime variable");
        let device = engine
            .add_device(
                NewDevice {
                    name: Some("Line robot".into()),
                    kind: DeviceKind::Robot,
                    profile: "delta-x-3".into(),
                    link: link.clone(),
                },
                CommandOrigin::Manual,
            )
            .expect("device");
        let layout = serde_json::json!({ "panels": ["control", "program"], "v": 1 });
        engine.set_layout(layout.clone()).expect("layout");
        let mut settings = engine.get_settings();
        settings.language = Language::Vi;
        engine
            .set_settings(settings, CommandOrigin::Manual)
            .expect("settings");
        // No explicit save anywhere: closing the app is enough.
        engine.shutdown().await;
        (program.id, device.config.id, layout)
    };

    let engine = open_engine(&bench.dir).await;
    let doc = engine.get_program(&program_id).expect("program is back");
    assert_eq!(doc.source, "G28\nG01 Z-300\n");
    assert_eq!(
        engine.get_var("Pick.Height").expect("variable").value,
        VarValue::Number(-310.5)
    );
    assert!(
        engine.get_var("Run.Counter").is_err(),
        "runtime variables are not saved"
    );
    let device = engine.get_device(&device_id).expect("device is back");
    assert_eq!(device.config.name, "Line robot");
    assert_eq!(device.config.link, link);
    assert_eq!(device.connection, ConnectionState::Disconnected);
    assert_eq!(engine.get_layout(), Some(layout));
    assert_eq!(engine.get_settings().language, Language::Vi);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn projects_keep_their_own_devices_and_programs() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let first = engine.project_info();
    engine
        .create_program("In first", Some("G28\n".into()), CommandOrigin::Manual)
        .expect("program");
    engine
        .start_demo(None, CommandOrigin::Manual)
        .await
        .expect("demo device");
    assert_eq!(engine.list_devices().len(), 1);

    let second = engine
        .new_project("Second cell", None, CommandOrigin::Manual)
        .await
        .expect("new project");
    assert_ne!(second.path, first.path);
    assert!(engine.list_programs().is_empty());
    assert!(
        engine.list_devices().is_empty(),
        "devices belong to a project"
    );

    let reopened = engine
        .open_project(&first.path, CommandOrigin::Manual)
        .await
        .expect("open the first again");
    assert_eq!(reopened.path, first.path);
    assert_eq!(engine.list_programs().len(), 1);
    let devices = engine.list_devices();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].connection, ConnectionState::Disconnected);
    assert!(engine.recent_projects().len() >= 2);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_robot_that_does_not_say_its_model_is_never_guessed() {
    // A real Delta X 2 answers `YesDelta` like a Delta X 3 but stays silent on `Infor`.
    // Another model could do the same, and a wrong guess means wrong workspace limits.
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (_sim, link) = serve("delta-x-2").await;
    let error = engine
        .quick_connect(link.clone(), None, CommandOrigin::Manual)
        .await
        .expect_err("the operator picks the model");
    assert_eq!(error.code, ErrorCode::NotRecognized);
    let info = connect_model(engine, link, "delta-x-2").await;
    assert_eq!(info.config.profile, "delta-x-2");
}

/// The lines a Home sent, in order.
fn sent(result: &ActionOutcome) -> Vec<&str> {
    result.commands.iter().map(|c| c.text.as_str()).collect()
}

/// Presses STOP and waits until the app holds the robot stopped and the cell is ready.
async fn press_stop(engine: &Engine, id: &str) {
    tokio::time::timeout(
        Duration::from_secs(3),
        engine.stop_all(CommandOrigin::Manual),
    )
    .await
    .expect("stop is bounded");
    stopped_robot(engine, id).await;
    eventually("the cell to be ready again", 3, || {
        (engine.cell_state().mode == CellMode::Ready).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_delta_x_2_homes_although_it_ignores_emergency_lines() {
    // Delta X 2 firmware before February 2024 has no `Emergency:…` commands and says nothing
    // to them (a real robot, 2026-12-03). A plain Home is only `G28`, `G90`, `Position`; Home
    // after a STOP starts with `Emergency:Resume`, whose silence must not fault the cell and
    // marks the robot as one the app's STOP cannot halt.
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (_sim, link) = serve("delta-x-2?emergency=ignore").await;
    let id = connect_model(engine, link, "delta-x-2").await.config.id;

    let homed = engine
        .device_action(&id, DeviceAction::Home, CommandOrigin::Manual)
        .await
        .expect("homing works");
    assert_eq!(sent(&homed), ["G28", "G90", "Position"]);
    assert!(is_homed(&homed.device));
    assert!(
        !robot(&homed.device).stop_ignored,
        "nothing told the app yet"
    );

    press_stop(engine, &id).await;
    let homed = engine
        .device_action(&id, DeviceAction::Home, CommandOrigin::Manual)
        .await
        .expect("homing after a stop works");
    assert!(homed.commands.iter().all(|c| c.state == CommandState::Done));
    let resume = &homed.commands[0];
    assert_eq!(resume.text, "Emergency:Resume");
    assert!(resume.replies.is_empty(), "{:?}", resume.replies);
    let info = homed.device;
    assert!(is_homed(&info));
    assert!(robot(&info).stop_ignored);
    assert!(!robot(&info).stopped);
    assert_eq!(engine.cell_state().mode, CellMode::Ready);
    assert!(engine.cell_state().fault.is_none());

    // The robot works as usual afterwards, and the app keeps what it learnt.
    let moved = engine
        .device_action(
            &id,
            DeviceAction::MoveTo {
                target: PositionTarget {
                    x: Some(10.0),
                    z: Some(-300.0),
                    ..PositionTarget::default()
                },
                relative: false,
                motion: None,
            },
            CommandOrigin::Manual,
        )
        .await
        .expect("move works");
    assert!(moved.commands.iter().all(|c| c.state == CommandState::Done));
    assert!(near(position(&moved.device).x, 10.0));
    assert!(near(position(&moved.device).z, -300.0));
    let again = engine
        .device_action(&id, DeviceAction::Home, CommandOrigin::Manual)
        .await
        .expect("homing again works");
    assert_eq!(sent(&again), ["G28", "G90", "Position"]);
    assert!(robot(&again.device).stop_ignored);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_current_delta_x_2_resumes_only_after_a_stop() {
    let bench = Bench::new().await;
    let engine = &bench.engine;
    let (_sim, link) = serve("delta-x-2").await;
    let id = connect_model(engine, link, "delta-x-2").await.config.id;
    let homed = engine
        .device_action(&id, DeviceAction::Home, CommandOrigin::Manual)
        .await
        .expect("homing works");
    assert_eq!(sent(&homed), ["G28", "G90", "Position"]);

    press_stop(engine, &id).await;
    let homed = engine
        .device_action(&id, DeviceAction::Home, CommandOrigin::Manual)
        .await
        .expect("homing after a stop works");
    assert_eq!(homed.commands[0].text, "Emergency:Resume");
    assert_eq!(homed.commands[0].replies, ["Delta:Resume"]);
    assert!(is_homed(&homed.device));
    assert!(!robot(&homed.device).stopped);
    assert!(!robot(&homed.device).stop_ignored);
}
