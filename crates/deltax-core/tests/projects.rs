//! Projects as a user with several robot cells has them: each cell is a project, its
//! devices connect by themselves when it opens, **Run project** starts its programs, and the
//! project goes to another computer as one file.
//!
//! The serial ports are a bench of simulators behind USB adapters: the test plugs them in,
//! moves them to other sockets and renames them, as another computer would.

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CH340: (u16, u16) = (0x1a86, 0x7523);

/// What is plugged in: port name, its adapter, and the device model behind it.
#[derive(Default)]
struct Bench {
    plugged: Mutex<Vec<(PortInfo, String)>>,
    opened: Mutex<Vec<Simulator>>,
}

impl Bench {
    fn plug(&self, port: &str, adapter: (u16, u16), serial: Option<&str>, model: &str) {
        self.plugged.lock().unwrap().push((
            PortInfo {
                name: port.into(),
                label: port.into(),
                kind: PortKind::Usb,
                vid: Some(adapter.0),
                pid: Some(adapter.1),
                serial_number: serial.map(str::to_string),
                manufacturer: None,
                product: Some("USB Serial".into()),
            },
            model.into(),
        ));
    }

    fn unplug_all(&self) {
        self.plugged.lock().unwrap().clear();
    }
}

#[async_trait]
impl LinkOpener for Bench {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        let model = match config {
            LinkConfig::Serial { port, .. } => self
                .plugged
                .lock()
                .unwrap()
                .iter()
                .find(|(p, _)| p.name == *port)
                .map(|(_, model)| model.clone())
                .ok_or_else(|| {
                    Error::new(ErrorCode::NotFound, format!("{port} is not plugged in"))
                })?,
            LinkConfig::Simulated { model } => model.clone(),
            LinkConfig::Tcp { .. }
            | LinkConfig::ModbusTcp { .. }
            | LinkConfig::ModbusRtu { .. } => return Err(Error::unsupported("no network here")),
        };
        let sim = Simulator::spawn(&model, SimOptions::default())?;
        let link = sim.connect();
        self.opened.lock().unwrap().push(sim);
        Ok(link)
    }

    fn list_ports(&self) -> Result<Vec<PortInfo>> {
        Ok(self
            .plugged
            .lock()
            .unwrap()
            .iter()
            .map(|(p, _)| p.clone())
            .collect())
    }
}

async fn engine(root: &std::path::Path, bench: Arc<Bench>) -> Arc<Engine> {
    Engine::with_links(root.join("data"), root.join("projects"), bench)
        .await
        .expect("engine starts")
}

fn device(engine: &Engine, name: &str) -> DeviceInfo {
    engine
        .list_devices()
        .into_iter()
        .find(|d| d.config.name == name)
        .unwrap_or_else(|| panic!("no device {name}"))
}

fn port_of(info: &DeviceInfo) -> String {
    match &info.config.link {
        LinkConfig::Serial { port, .. } => port.clone(),
        other => panic!("{other:?}"),
    }
}

/// The user's belt cell: a Delta X 2 and a conveyor, both behind CH340 adapters (no serial
/// numbers), connected once from the start screen and set to connect by themselves.
async fn belt_cell(engine: &Engine, bench: &Bench) {
    bench.plug("/dev/cu.usbserial-1140", CH340, None, "delta-x-2");
    bench.plug("/dev/cu.usbserial-1130", CH340, None, "x-conveyor");
    // The simulated Delta X 2 does not say its model: the user picks it, as on the start
    // screen.
    for (port, model) in [
        ("/dev/cu.usbserial-1140", "delta-x-2"),
        ("/dev/cu.usbserial-1130", "x-conveyor"),
    ] {
        let info = engine
            .quick_connect(
                LinkConfig::Serial {
                    port: port.into(),
                    baud: 115_200,
                },
                Some(model.into()),
                CommandOrigin::Manual,
            )
            .await
            .expect("connects");
        let mut config = info.config.clone();
        config.auto_connect = true;
        engine
            .update_device(config, CommandOrigin::Manual)
            .expect("auto-connect on");
    }
}

#[tokio::test(start_paused = true)]
async fn a_cell_left_for_another_project_connects_again_when_it_is_reopened_even_on_other_ports() {
    let dir = tempfile::tempdir().unwrap();
    let bench = Arc::new(Bench::default());
    let engine = engine(dir.path(), bench.clone()).await;
    belt_cell(&engine, &bench).await;
    let robot = device(&engine, "Delta X 2");
    assert_eq!(
        robot.config.usb,
        Some(UsbIdentity {
            vid: CH340.0,
            pid: CH340.1,
            serial_number: None
        }),
        "the adapter is remembered on the first connection"
    );
    let belt_project = engine.project_info().path;

    // Another cell, another project: the belt cell's devices disconnect.
    engine
        .new_project("Glue cell", None, CommandOrigin::Manual)
        .await
        .expect("new project");
    assert!(engine.list_devices().is_empty());
    assert!(engine
        .connect_project_devices(CommandOrigin::Manual)
        .await
        .unwrap()
        .is_empty());

    // Back to the belt cell, with the cables in other sockets: the robot is now where the
    // conveyor was, the conveyor on a new port.
    bench.unplug_all();
    bench.plug("/dev/cu.usbserial-1130", CH340, None, "delta-x-2");
    bench.plug("/dev/cu.usbserial-1110", CH340, None, "x-conveyor");
    engine
        .open_project(&belt_project, CommandOrigin::Manual)
        .await
        .expect("reopened");
    assert!(engine
        .list_devices()
        .iter()
        .all(|d| d.connection == ConnectionState::Disconnected));
    let report = engine
        .connect_project_devices(CommandOrigin::Manual)
        .await
        .unwrap();
    println!("{report:#?}");
    assert!(report.iter().all(|r| r.error.is_none()), "{report:#?}");
    let robot = device(&engine, "Delta X 2");
    let belt = device(&engine, "X Conveyor");
    assert_eq!(robot.connection, ConnectionState::Connected);
    assert_eq!(belt.connection, ConnectionState::Connected);
    assert_eq!(port_of(&robot), "/dev/cu.usbserial-1130");
    assert_eq!(port_of(&belt), "/dev/cu.usbserial-1110");
    let moved: Vec<_> = report.iter().map(|r| r.moved_from.clone()).collect();
    assert_eq!(
        moved,
        [
            Some("/dev/cu.usbserial-1140".to_string()),
            Some("/dev/cu.usbserial-1130".to_string())
        ]
    );

    // Connecting again changes nothing.
    let again = engine
        .connect_project_devices(CommandOrigin::Manual)
        .await
        .unwrap();
    assert!(again
        .iter()
        .all(|r| r.error.is_none() && r.moved_from.is_none()));
    engine.shutdown().await;

    // The new ports were saved: the next start finds them where they are.
    let engine = engine_again(dir.path(), bench.clone()).await;
    let robot = device(&engine, "Delta X 2");
    assert_eq!(port_of(&robot), "/dev/cu.usbserial-1130");
    let report = engine
        .connect_project_devices(CommandOrigin::Manual)
        .await
        .unwrap();
    assert!(report
        .iter()
        .all(|r| r.error.is_none() && r.moved_from.is_none()));
    engine.shutdown().await;
}

async fn engine_again(root: &std::path::Path, bench: Arc<Bench>) -> Arc<Engine> {
    engine(root, bench).await
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_not_there_is_reported_and_the_others_connect() {
    let dir = tempfile::tempdir().unwrap();
    let bench = Arc::new(Bench::default());
    let engine = engine(dir.path(), bench.clone()).await;
    belt_cell(&engine, &bench).await;
    let path = engine.project_info().path;
    engine
        .new_project("Other", None, CommandOrigin::Manual)
        .await
        .unwrap();

    bench.unplug_all();
    bench.plug("/dev/cu.usbserial-1140", CH340, None, "delta-x-2");
    engine
        .open_project(&path, CommandOrigin::Manual)
        .await
        .unwrap();
    let report = engine
        .connect_project_devices(CommandOrigin::Manual)
        .await
        .unwrap();
    assert!(report[0].error.is_none(), "{report:#?}");
    let missing = report[1].error.as_ref().expect("the conveyor is missing");
    assert_eq!(missing.code, ErrorCode::NotFound);
    assert!(
        missing.message.contains("X Conveyor"),
        "{}",
        missing.message
    );
    assert_eq!(
        device(&engine, "X Conveyor").connection,
        ConnectionState::Disconnected
    );
    engine.shutdown().await;
}

/// "Check new ports automatically" is off: a port that is not known to be the device's is not
/// opened, and the message says why the device was not looked for there.
#[tokio::test(start_paused = true)]
async fn with_the_port_check_off_only_known_ports_are_opened() {
    let dir = tempfile::tempdir().unwrap();
    let bench = Arc::new(Bench::default());
    let engine = engine(dir.path(), bench.clone()).await;
    belt_cell(&engine, &bench).await;
    let path = engine.project_info().path;
    engine
        .new_project("Other", None, CommandOrigin::Manual)
        .await
        .unwrap();
    let mut settings = engine.get_settings();
    settings.safety.auto_probe_ports = false;
    engine
        .set_settings(settings, CommandOrigin::Manual)
        .unwrap();

    // The conveyor is on another socket; its adapter has no serial number.
    bench.unplug_all();
    bench.plug("/dev/cu.usbserial-1140", CH340, None, "delta-x-2");
    bench.plug("/dev/cu.usbserial-9", CH340, None, "x-conveyor");
    engine
        .open_project(&path, CommandOrigin::Manual)
        .await
        .unwrap();
    let report = engine
        .connect_project_devices(CommandOrigin::Manual)
        .await
        .unwrap();
    assert!(report[0].error.is_none(), "{report:#?}");
    let missing = report[1].error.as_ref().expect("not looked for elsewhere");
    assert_eq!(missing.code, ErrorCode::NotFound);
    assert!(missing.message.contains("by hand"), "{}", missing.message);
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn two_identical_robots_that_both_moved_are_left_to_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let bench = Arc::new(Bench::default());
    let engine = engine(dir.path(), bench.clone()).await;
    bench.plug("A", CH340, None, "delta-x-2");
    bench.plug("B", CH340, None, "delta-x-2");
    for port in ["A", "B"] {
        let info = engine
            .quick_connect(
                LinkConfig::Serial {
                    port: port.into(),
                    baud: 115_200,
                },
                Some("delta-x-2".into()),
                CommandOrigin::Manual,
            )
            .await
            .unwrap();
        let mut config = info.config;
        config.auto_connect = true;
        engine.update_device(config, CommandOrigin::Manual).unwrap();
    }
    let path = engine.project_info().path;
    engine
        .new_project("Other", None, CommandOrigin::Manual)
        .await
        .unwrap();
    bench.unplug_all();
    bench.plug("C", CH340, None, "delta-x-2");
    bench.plug("D", CH340, None, "delta-x-2");
    engine
        .open_project(&path, CommandOrigin::Manual)
        .await
        .unwrap();
    let report = engine
        .connect_project_devices(CommandOrigin::Manual)
        .await
        .unwrap();
    for line in &report {
        let error = line.error.as_ref().expect("not guessed");
        assert_eq!(error.code, ErrorCode::Conflict, "{error:?}");
        assert!(error.message.contains("C or D"), "{}", error.message);
    }
    assert!(engine
        .list_devices()
        .iter()
        .all(|d| d.connection == ConnectionState::Disconnected));
    engine.shutdown().await;
}

const LOOK: &str = "LABEL LOOK\ndelay(50)\nJUMP LOOK\n";
const PICK: &str = "G28\nLABEL WAIT\ndelay(50)\nJUMP WAIT\n";

#[tokio::test(start_paused = true)]
async fn run_project_starts_the_cell_programs_in_order_each_on_its_device() {
    let dir = tempfile::tempdir().unwrap();
    let bench = Arc::new(Bench::default());
    let engine = engine(dir.path(), bench.clone()).await;
    belt_cell(&engine, &bench).await;
    let robot = device(&engine, "Delta X 2").config.id;
    let belt = device(&engine, "X Conveyor").config.id;
    let manual = || CommandOrigin::Manual;
    let look = engine
        .create_program("Chụp băng tải", Some(LOOK.into()), manual())
        .unwrap();
    let pick = engine
        .create_program("Gắp và phân loại", Some(PICK.into()), manual())
        .unwrap();
    engine
        .create_program("Thử", Some("G28\n".into()), manual())
        .unwrap();

    let nothing = engine.run_project(manual()).await.expect_err("no list yet");
    assert_eq!(nothing.code, ErrorCode::InvalidArgument);

    engine
        .set_program_device(&look.id, Some(belt.clone()), manual())
        .unwrap();
    engine
        .set_program_device(&pick.id, Some(robot.clone()), manual())
        .unwrap();
    let list = engine
        .set_project_start_list(vec![look.id.clone(), pick.id.clone()], manual())
        .unwrap();
    assert_eq!(
        list.iter().map(|p| p.start_order).collect::<Vec<_>>(),
        [Some(1), Some(2)]
    );

    // A device not connected: nothing starts, and the message names it.
    engine.disconnect_device(&robot, manual()).await.unwrap();
    let refused = engine.run_project(manual()).await.expect_err("robot off");
    assert_eq!(refused.code, ErrorCode::NotConnected);
    assert!(
        refused.message.contains("Delta X 2 is not connected"),
        "{}",
        refused.message
    );
    assert!(engine.list_workers().iter().all(|w| !w.state.is_active()));

    engine.connect_device(&robot, manual()).await.unwrap();
    let started = engine.run_project(manual()).await.expect("runs");
    assert_eq!(
        started
            .iter()
            .map(|w| w.program.clone())
            .collect::<Vec<_>>(),
        [look.id.clone(), pick.id.clone()]
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    let active: Vec<String> = engine
        .list_workers()
        .into_iter()
        .filter(|w| w.state.is_active())
        .map(|w| w.program)
        .collect();
    assert!(
        active.contains(&look.id) && active.contains(&pick.id),
        "{active:?}"
    );
    assert!(!active.contains(&"thu".to_string()), "{active:?}");

    // Pressed again while they run: refused, nothing doubled.
    let busy = engine.run_project(manual()).await.expect_err("running");
    assert_eq!(busy.code, ErrorCode::Busy);

    // STOP ends them all.
    engine.stop_all_programs().await;
    assert!(engine.list_workers().iter().all(|w| !w.state.is_active()));

    // The list is kept with the programs: a rename keeps its place, a removal leaves it.
    let renamed = engine.rename_program(&pick.id, "Gắp", manual()).unwrap();
    assert_eq!(renamed.start_order, Some(2));
    engine.delete_program(&look.id, manual()).unwrap();
    let list = engine.project_start_list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, renamed.id);
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_operator_screen_runs_the_chosen_product_and_changes_only_allowed_values() {
    let dir = tempfile::tempdir().unwrap();
    let bench = Arc::new(Bench::default());
    let engine = engine(dir.path(), bench.clone()).await;
    belt_cell(&engine, &bench).await;
    let robot = device(&engine, "Delta X 2").config.id;
    let manual = || CommandOrigin::Manual;
    let round = engine
        .create_program("Bánh tròn", Some(PICK.into()), manual())
        .unwrap();
    let square = engine
        .create_program("Bánh vuông", Some(PICK.into()), manual())
        .unwrap();
    for id in [&round.id, &square.id] {
        engine
            .set_program_device(id, Some(robot.clone()), manual())
            .unwrap();
    }

    // Without products, Run starts the start list, like Run project.
    let none = engine
        .operator_run(manual())
        .await
        .expect_err("nothing set");
    assert_eq!(none.code, ErrorCode::InvalidArgument);

    let product = |name: &str, program: &str| OperatorProduct {
        id: String::new(),
        name: name.into(),
        programs: vec![program.to_string()],
        ..OperatorProduct::default()
    };
    let setup = engine
        .set_operator_setup(
            OperatorSetup {
                title: "Line 2".into(),
                products: vec![product("Round", &round.id), product("Square", &square.id)],
                inputs: vec![OperatorInput {
                    var: "trays".into(),
                    label: "Trays to make".into(),
                    unit: String::new(),
                    min: 1.0,
                    max: 500.0,
                    step: Some(1.0),
                }],
                ..Default::default()
            },
            manual(),
        )
        .unwrap();
    assert_eq!(setup.product.as_deref(), Some("product-1"));

    // Only the app: AI and remote clients are refused, even with AI control on.
    let ai = engine
        .set_operator_setup(setup.clone(), CommandOrigin::Mcp)
        .expect_err("AI");
    assert_eq!(ai.code, ErrorCode::ConfirmRequired);
    assert!(engine.operator_run(CommandOrigin::Mcp).await.is_err());

    engine
        .operator_select_product("product-2", manual())
        .unwrap();
    let started = engine.operator_run(manual()).await.expect("runs");
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].program, square.id);
    tokio::time::sleep(Duration::from_millis(300)).await;

    // While it runs, the product cannot change and Run does not start it twice.
    let busy = engine
        .operator_select_product("product-1", manual())
        .expect_err("running");
    assert_eq!(busy.code, ErrorCode::Busy);
    let twice = engine.operator_run(manual()).await.expect_err("running");
    assert_eq!(twice.code, ErrorCode::Busy);

    // Stop ends the product's programs (a robot stopped while it moves must be homed again
    // before the next Run: the screen asks for Home then).
    engine.operator_stop(manual()).await.unwrap();
    assert!(engine.list_workers().iter().all(|w| !w.state.is_active()));

    // Values: only the allowed one, within its limits; it is saved with the project.
    engine.operator_set_value("trays", 200.0, manual()).unwrap();
    assert_eq!(
        engine.get_var("trays").unwrap().value,
        VarValue::Number(200.0)
    );
    assert!(engine.get_var("trays").unwrap().persistent);
    let high = engine
        .operator_set_value("trays", 900.0, manual())
        .expect_err("too high");
    assert_eq!(high.code, ErrorCode::InvalidArgument);
    let other = engine
        .operator_set_value("speed", 5.0, manual())
        .expect_err("not allowed");
    assert_eq!(other.code, ErrorCode::PermissionDenied);

    // The PIN guards leaving the screen; it is never in the setup the UI reads.
    assert!(engine.check_operator_pin("anything"));
    let pinned = engine
        .set_operator_pin(Some("2468".into()), manual())
        .unwrap();
    assert!(pinned.has_pin);
    assert!(!engine.check_operator_pin("1111"));
    assert!(engine.check_operator_pin("2468"));
    engine.shutdown().await;
}

/// Makes two parts and ends.
const MAKE_TWO: &str = "G28\n#made = #made + 1\ndelay(50)\n#made = #made + 1\n";
/// Makes parts until it is stopped.
const MAKE_ON: &str =
    "G28\nG01 Z-280\nLABEL NEXT\nG01 X10\nG01 X-10\n#made = #made + 1\nJUMP NEXT\n";

async fn eventually<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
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

#[tokio::test(start_paused = true)]
async fn the_production_journal_keeps_runs_counts_and_faults_over_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let bench = Arc::new(Bench::default());
    let engine = engine(dir.path(), bench.clone()).await;
    belt_cell(&engine, &bench).await;
    let robot = device(&engine, "Delta X 2").config.id;
    let manual = || CommandOrigin::Manual;
    let all = |engine: &Engine| engine.production_report(0, u64::MAX);
    let ended = |engine: &Engine, runs: usize| {
        let report = engine.production_report(0, u64::MAX);
        (report.runs.len() == runs && report.runs[0].end.is_some()).then_some(report)
    };

    let round = engine
        .create_program("Round", Some(MAKE_TWO.into()), manual())
        .unwrap();
    let square = engine
        .create_program("Square", Some(MAKE_ON.into()), manual())
        .unwrap();
    for id in [&round.id, &square.id] {
        engine
            .set_program_device(id, Some(robot.clone()), manual())
            .unwrap();
    }
    engine
        .set_var("made", VarValue::Number(7.0), true, manual())
        .unwrap();
    // AI may not change what is counted while AI control is off.
    let ai = engine
        .set_production_setup(ProductionSetup::default(), CommandOrigin::Mcp)
        .expect_err("AI control is off");
    assert_eq!(ai.code, ErrorCode::ControlDisabled);
    let setup = engine
        .set_production_setup(
            ProductionSetup {
                count_var: Some("#made".into()),
                shifts: vec![14 * 60, 6 * 60],
            },
            manual(),
        )
        .unwrap();
    assert_eq!(setup.count_var.as_deref(), Some("made"));
    let product = |name: &str, program: &str| OperatorProduct {
        id: String::new(),
        name: name.into(),
        programs: vec![program.to_string()],
        ..OperatorProduct::default()
    };
    engine
        .set_operator_setup(
            OperatorSetup {
                products: vec![
                    product("Round cakes", &round.id),
                    product("Square cakes", &square.id),
                ],
                ..Default::default()
            },
            manual(),
        )
        .unwrap();

    // A single program started from the editor is a test, not production.
    engine
        .run_program(&round.id, RunOptions::default(), manual())
        .unwrap();
    eventually("the test run to end", || {
        engine
            .list_workers()
            .iter()
            .all(|w| !w.state.is_active())
            .then_some(())
    })
    .await;
    assert!(all(&engine).runs.is_empty());

    // 1. The operator makes round cakes: the program makes two and ends.
    engine.operator_run(manual()).await.expect("runs");
    let report = eventually("the first run to end", || ended(&engine, 1)).await;
    let first = &report.runs[0];
    assert_eq!(first.name, "Round cakes");
    assert_eq!(first.product.as_deref(), Some("product-1"));
    assert_eq!(first.door, Door::Operator);
    assert_eq!(first.end, Some(RunEnd::Finished));
    assert_eq!(first.count, Some(2.0));
    assert_eq!(first.programs, vec![round.id.clone()]);

    // 2. Run project from the workbench, halted with STOP.
    engine
        .set_project_start_list(vec![square.id.clone()], manual())
        .unwrap();
    engine.run_project(manual()).await.expect("runs");
    eventually("a part to be made", || {
        (all(&engine).runs[0].count? >= 1.0).then_some(())
    })
    .await;
    assert_eq!(all(&engine).runs[0].end, None);
    let clear = engine.clear_production(manual()).expect_err("running");
    assert_eq!(clear.code, ErrorCode::Busy);
    engine.stop_all(manual()).await;
    let report = eventually("the second run to end", || ended(&engine, 2)).await;
    let second = &report.runs[0];
    assert_eq!(second.product, None);
    assert_eq!(second.door, Door::App);
    assert_eq!(second.end, Some(RunEnd::Halted));
    assert_eq!(second.ended_by, Some(Door::App));
    let made_second = second.count.expect("counted");
    assert!(made_second >= 1.0);

    // 3. The operator makes square cakes; the robot stops answering.
    engine
        .device_action(&robot, DeviceAction::Home, manual())
        .await
        .expect("homes after STOP");
    engine
        .operator_select_product("product-2", manual())
        .unwrap();
    engine.operator_run(manual()).await.expect("runs");
    eventually("a part to be made", || {
        (all(&engine).runs[0].count? >= 1.0).then_some(())
    })
    .await;
    for sim in bench.opened.lock().unwrap().iter() {
        sim.inject(deltax_sim::Fault::DropAcks { count: 1 });
    }
    let report = eventually("the third run to end", || ended(&engine, 3)).await;
    let third = &report.runs[0];
    assert_eq!(third.name, "Square cakes");
    assert_eq!(third.end, Some(RunEnd::Fault));
    assert!(third.message.is_some());
    let fault = eventually("the fault to be written", || {
        all(&engine).faults.first().cloned()
    })
    .await;
    assert_eq!(fault.run, Some(third.id));
    assert_eq!(fault.reset_at, None);
    for sim in bench.opened.lock().unwrap().iter() {
        sim.inject(deltax_sim::Fault::Clear);
    }
    for id in engine.cell_state().quarantined {
        engine
            .cell_recover_device(&id, manual())
            .await
            .expect("recovers");
    }
    engine.cell_reset_fault(true, manual()).expect("reset");
    let before = eventually("the reset to be written", || {
        let report = all(&engine);
        report.faults[0].reset_at.is_some().then_some(report)
    })
    .await;

    // The numbers: three runs, two products and the start list, one fault.
    assert_eq!(before.total.runs, 3);
    assert_eq!(before.total.faults, 1);
    let made_third = before.runs[0].count.expect("counted");
    assert_eq!(before.total.count, Some(2.0 + made_second + made_third));
    let names: Vec<_> = before.products.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["Round cakes", "", "Square cakes"]);
    assert_eq!(before.products[2].faults, 1);
    assert_eq!(before.products[0].count, Some(2.0));

    // The export has one line per run, with the same numbers.
    let csv = dir.path().join("runs");
    engine
        .export_production(
            csv.to_str().unwrap(),
            ProductionTable::Runs,
            0,
            u64::MAX,
            7 * 60,
            CommandOrigin::Manual,
        )
        .unwrap();
    let text = std::fs::read_to_string(csv.with_extension("csv")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4);
    assert!(lines[1].starts_with("1,Round cakes,"));
    assert!(lines[1].contains(",2,2,finished,operator screen,,"));
    assert!(lines[2].contains(",STOP,workbench,workbench,"));
    assert!(lines[3].starts_with("3,Square cakes,"));
    assert!(lines[3].contains(",fault,operator screen,,"));

    // Nothing is lost when the app closes and opens again.
    engine.shutdown().await;
    drop(engine);
    let engine = engine_again(dir.path(), bench.clone()).await;
    let after = all(&engine);
    assert_eq!(after.runs, before.runs);
    assert_eq!(after.faults, before.faults);
    assert_eq!(after.total.count, before.total.count);
    assert_eq!(engine.production_setup(), setup);

    // A project file carries the setup to another cell, not this cell's history.
    let file = dir.path().join("cell.dxproject");
    engine
        .export_project(file.to_str().unwrap(), CommandOrigin::Manual)
        .unwrap();
    engine
        .open_project(file.to_str().unwrap(), manual())
        .await
        .expect("opens the copy");
    assert_eq!(engine.production_setup(), setup);
    assert!(all(&engine).runs.is_empty());

    // Clearing starts the history over; only someone at the app can.
    engine
        .run_project(manual())
        .await
        .expect_err("not connected");
    let ai = engine.clear_production(CommandOrigin::Mcp).expect_err("AI");
    assert_eq!(ai.code, ErrorCode::ConfirmRequired);
    engine.clear_production(manual()).unwrap();
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_project_file_opens_on_another_computer_with_its_programs_and_devices() {
    let here = tempfile::tempdir().unwrap();
    let bench = Arc::new(Bench::default());
    let engine = engine(here.path(), bench.clone()).await;
    engine
        .new_project("Belt cell", None, CommandOrigin::Manual)
        .await
        .unwrap();
    belt_cell(&engine, &bench).await;
    let pick = engine
        .create_program("Gắp", Some(PICK.into()), CommandOrigin::Manual)
        .unwrap();
    let robot = device(&engine, "Delta X 2").config.id;
    engine
        .set_program_device(&pick.id, Some(robot), CommandOrigin::Manual)
        .unwrap();
    engine
        .set_project_start_list(vec![pick.id.clone()], CommandOrigin::Manual)
        .unwrap();
    let file = here.path().join("Belt cell");
    engine
        .export_project(file.to_str().unwrap(), CommandOrigin::Manual)
        .expect("exported");
    let file = here.path().join("Belt cell.dxproject");
    assert!(file.is_file());
    engine.shutdown().await;

    // Another computer: Windows port names, the same adapters.
    let there = tempfile::tempdir().unwrap();
    let bench = Arc::new(Bench::default());
    bench.plug("COM3", CH340, None, "x-conveyor");
    bench.plug("COM7", CH340, None, "delta-x-2");
    let engine = engine_again(there.path(), bench.clone()).await;
    let info = engine
        .open_project(file.to_str().unwrap(), CommandOrigin::Manual)
        .await
        .expect("opens the file");
    assert_eq!(info.name, "Belt cell");
    assert!(info
        .path
        .starts_with(there.path().join("projects").to_str().unwrap()));
    let report = engine
        .connect_project_devices(CommandOrigin::Manual)
        .await
        .unwrap();
    assert!(report.iter().all(|r| r.error.is_none()), "{report:#?}");
    assert_eq!(port_of(&device(&engine, "Delta X 2")), "COM7");
    assert_eq!(port_of(&device(&engine, "X Conveyor")), "COM3");
    let source = engine.get_program(&pick.id).unwrap().source;
    assert_eq!(source, PICK);
    assert_eq!(engine.project_start_list()[0].id, pick.id);
    engine
        .run_project(CommandOrigin::Manual)
        .await
        .expect("runs there");
    engine.stop_all_programs().await;
    engine.shutdown().await;
}
