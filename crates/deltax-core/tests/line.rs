//! The line connection, as a cell on a line has it: a PLC that the cell reads and writes by
//! signal names, the PLC door through which that PLC runs and stops the cell, buttons on an
//! input, a watched emergency stop and a barcode reader.
//!
//! The PLC is a real Modbus TCP server on loopback (a register bank the test changes like a
//! PLC program would) and a real Modbus TCP client that presses Run and Stop; the robots are
//! the simulators. No hardware.

use deltax_core::*;
use deltax_link::modbus::codec::{Request, Response};
use deltax_link::modbus::server::{ModbusServer, ServerOptions};
use deltax_link::modbus::sim::MemoryBank;
use deltax_link::modbus::TcpClient;
use deltax_sim::{SimOptions, Simulator};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const FAST: f64 = 40.0;

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

async fn open_engine(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts")
}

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

/// A simulated robot on a loopback TCP port, connected.
async fn robot(engine: &Engine, model: &str) -> (Simulator, DeviceId) {
    let sim = Simulator::spawn(
        model,
        SimOptions {
            time_scale: FAST,
            start_homed: false,
        },
    )
    .expect("simulator starts");
    let addr = sim.serve_tcp("127.0.0.1:0").await.expect("tcp served");
    let info = engine
        .quick_connect(
            LinkConfig::Tcp {
                host: addr.ip().to_string(),
                port: addr.port(),
            },
            Some(model.to_string()),
            manual(),
        )
        .await
        .expect("robot connects");
    (sim, info.config.id)
}

fn signal(name: &str, area: SignalArea, address: u16) -> SignalDef {
    SignalDef {
        name: name.into(),
        area,
        address,
        data: SignalData::U16,
        scale: None,
    }
}

/// The PLC of the line: a Modbus TCP server the test owns.
struct Plc {
    bank: Arc<MemoryBank>,
    server: ModbusServer,
}

impl Plc {
    async fn start() -> Self {
        let bank = Arc::new(MemoryBank::new(64));
        let server = ModbusServer::bind(0, bank.clone(), ServerOptions::default())
            .await
            .expect("PLC listens");
        Self { bank, server }
    }

    /// Add the PLC to the project as `io0` with `signals`, and connect it.
    async fn join(&self, engine: &Engine, signals: Vec<SignalDef>) -> DeviceId {
        let added = engine
            .add_device(
                NewDevice {
                    name: Some("Line PLC".into()),
                    kind: DeviceKind::Io,
                    profile: "modbus-io".into(),
                    link: LinkConfig::ModbusTcp {
                        host: "127.0.0.1".into(),
                        port: self.server.port(),
                        unit: 1,
                    },
                },
                manual(),
            )
            .expect("PLC added");
        let id = added.config.id;
        engine
            .set_device_signals(
                &id,
                SignalTable {
                    poll_ms: 20,
                    low_word_first: false,
                    signals,
                },
                manual(),
            )
            .await
            .expect("signal table saved");
        let info = engine
            .connect_device(&id, manual())
            .await
            .expect("PLC connects");
        assert_eq!(info.connection, ConnectionState::Connected);
        id
    }
}

/// The PLC's side of the PLC door: a Modbus client, as a PLC program would talk.
struct Door {
    client: Option<TcpClient>,
}

impl Door {
    async fn open(port: u16) -> Self {
        let client = tokio::task::spawn_blocking(move || TcpClient::connect("127.0.0.1", port, 1))
            .await
            .unwrap()
            .expect("the PLC door answers");
        Self {
            client: Some(client),
        }
    }

    async fn ask(&mut self, request: Request) -> Result<Response> {
        let mut client = self.client.take().expect("one request at a time");
        let (client, answer) = tokio::task::spawn_blocking(move || {
            let answer = client.request(&request);
            (client, answer)
        })
        .await
        .unwrap();
        self.client = Some(client);
        answer
    }

    async fn coil(&mut self, address: u16, on: bool) {
        self.ask(Request::WriteCoil { address, on })
            .await
            .expect("coil written");
    }

    /// Press and release, as a PLC pulses a command bit.
    async fn pulse(&mut self, address: u16) {
        self.coil(address, true).await;
        self.coil(address, false).await;
    }

    async fn bits(&mut self, address: u16, count: u16) -> Vec<bool> {
        match self
            .ask(Request::ReadDiscreteInputs { address, count })
            .await
            .expect("bits read")
        {
            Response::Bits(bits) => bits,
            other => panic!("{other:?}"),
        }
    }

    async fn words(&mut self, address: u16, count: u16) -> Vec<u16> {
        match self
            .ask(Request::ReadInputRegisters { address, count })
            .await
            .expect("words read")
        {
            Response::Words(words) => words,
            other => panic!("{other:?}"),
        }
    }

    async fn state(&mut self) -> u16 {
        self.words(plc::WORD_STATE, 1).await[0]
    }

    async fn until_state(&mut self, wanted: u16) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            let state = self.state().await;
            if state == wanted {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "the PLC door still says state {state}, not {wanted}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

/// Open the PLC door on a free port, as the operator does in Settings.
async fn open_door(engine: &Engine) -> u16 {
    let port = {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        probe.local_addr().unwrap().port()
    };
    let saved = engine
        .set_line_settings(
            LineSettings {
                plc_door: true,
                plc_port: port,
                plc_only_from: None,
            },
            manual(),
        )
        .await
        .expect("door opens");
    assert!(saved.line.plc_door);
    let status = engine.line_status();
    assert!(status.plc_listening, "{:?}", status.plc_error);
    status.plc_port
}

/// The cell's program: for every part the PLC announces, pick it, count it and say so.
/// The count goes out before Picked: each signal write is answered before the next line
/// runs, so a PLC that reads the count when it sees Picked reads the new count.
const PICK_ON_SIGNAL: &str = "\
G28
WHILE 1
    waitUntil(#io0.PartReady == 1, 60000)
    G01 X0 Y0 Z-360
    G01 X0 Y0 Z-340
    #made = #made + 1
    io0 Made=[#made]
    io0 Picked=1
    waitUntil(#io0.PartReady == 0, 60000)
    io0 Picked=0
ENDWHILE
";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plc_runs_and_stops_the_cell_and_a_program_picks_on_its_signal() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (_sim, robot0) = robot(&engine, "delta-x-3").await;
    let line_plc = Plc::start().await;
    let io0 = line_plc
        .join(
            &engine,
            vec![
                signal("PartReady", SignalArea::DiscreteInput, 0),
                signal("Picked", SignalArea::Coil, 0),
                signal("Made", SignalArea::HoldingRegister, 0),
            ],
        )
        .await;
    assert_eq!(io0, "io0");

    let check = engine.gscript_validate(PICK_ON_SIGNAL);
    assert!(check.ok, "{:?}", check.diagnostics);
    let program = engine
        .create_program("Pick on signal", Some(PICK_ON_SIGNAL.into()), manual())
        .unwrap();
    engine
        .set_program_device(&program.id, Some(robot0.clone()), manual())
        .unwrap();
    engine
        .set_project_start_list(vec![program.id.clone()], manual())
        .unwrap();
    engine
        .set_var("made", VarValue::Number(0.0), true, manual())
        .unwrap();
    engine
        .set_production_setup(
            ProductionSetup {
                count_var: Some("made".into()),
                shifts: vec![],
            },
            manual(),
        )
        .unwrap();

    // The door is shut until the operator opens it: nobody answers on its port.
    assert!(!engine.get_settings().line.plc_door);
    assert!(!engine.line_status().plc_listening);
    // Only the operator opens it.
    let ai = engine
        .set_line_settings(
            LineSettings {
                plc_door: true,
                ..LineSettings::default()
            },
            CommandOrigin::Mcp,
        )
        .await
        .expect_err("AI cannot open the door");
    assert_eq!(ai.code, ErrorCode::ConfirmRequired);
    // Nor do the general settings.
    let mut settings = engine.get_settings();
    settings.line.plc_door = true;
    let saved = engine.set_settings(settings, manual()).unwrap();
    assert!(!saved.line.plc_door, "set_settings never opens the door");

    let port = open_door(&engine).await;
    let mut door = Door::open(port).await;
    eventually("the door to show its client", 5, || {
        (engine.line_status().plc_clients.len() == 1).then_some(())
    })
    .await;

    // Ready, nothing running, the robot not homed yet.
    assert_eq!(door.state().await, plc::STATE_READY);
    let bits = door.bits(0, 5).await;
    assert_eq!(bits, [true, false, false, true, false], "ready, needs home");

    // The PLC presses Run.
    door.pulse(plc::COIL_RUN).await;
    door.until_state(plc::STATE_RUNNING).await;
    assert_eq!(engine.cell_state().running, vec![program.id.clone()]);

    // The program waits for the PLC's signal; the robot homes meanwhile and stays put.
    eventually("the program to wait for a part", 30, || {
        engine
            .list_workers()
            .into_iter()
            .find(|w| w.state == WorkerState::WaitingForCondition)
    })
    .await;
    assert!(!line_plc.bank.coil(0), "nothing picked yet");

    // Three parts, announced by the PLC one after the other.
    for part in 1..=3u16 {
        line_plc.bank.set_discrete(0, true);
        eventually("the cell to say it picked", 30, || {
            // A program that stopped will never pick: fail with the reason, not a timeout.
            let workers = engine.list_workers();
            assert!(
                workers.iter().all(|w| w.state.is_active()),
                "the program stopped: {workers:?} {:?}",
                engine.cell_state()
            );
            line_plc.bank.coil(0).then_some(())
        })
        .await;
        assert_eq!(line_plc.bank.holding(0), part, "the PLC reads the count");
        line_plc.bank.set_discrete(0, false);
        eventually("the cell to take Picked back", 30, || {
            (!line_plc.bank.coil(0)).then_some(())
        })
        .await;
    }
    // The PLC reads the count through the door too: 32 bits, high word first.
    eventually("the count on the door", 5, || {
        (engine.get_var("made").ok()?.value.as_number()? == 3.0).then_some(())
    })
    .await;
    assert_eq!(door.words(plc::WORD_COUNT, 2).await, [0, 3]);
    assert!(!door.bits(plc::BIT_NEEDS_HOME, 1).await[0], "homed by now");

    // A second Run while it runs is refused, and written down.
    door.pulse(plc::COIL_RUN).await;
    eventually("the refusal to be written down", 5, || {
        engine
            .line_status()
            .commands
            .first()
            .filter(|c| c.what == "run" && c.error.is_some())
            .cloned()
    })
    .await;

    // The PLC presses Stop: the program ends, the cell is ready again, no fault.
    door.pulse(plc::COIL_STOP).await;
    door.until_state(plc::STATE_READY).await;
    assert!(engine.list_workers().iter().all(|w| !w.state.is_active()));
    assert_eq!(engine.cell_state().fault, None);

    // The journal knows who ran and who stopped the cell, and what was made. It gets the
    // end of the run a moment after the cell is ready again.
    let report = eventually("the end of the run in the journal", 30, || {
        let report = engine.production_report(0, u64::MAX);
        report.runs.first()?.ended_at.is_some().then_some(report)
    })
    .await;
    assert_eq!(report.runs.len(), 1);
    assert_eq!(report.runs[0].door, deltax_core::Door::Plc);
    assert_eq!(report.runs[0].ended_by, Some(deltax_core::Door::Plc));
    assert_eq!(report.runs[0].count, Some(3.0));

    // Free bits and words are variables of the project, both ways.
    door.coil(plc::FREE_FIRST + 2, true).await;
    door.ask(Request::WriteRegister {
        address: plc::FREE_FIRST,
        value: 250,
    })
    .await
    .unwrap();
    assert_eq!(
        engine.get_var("PLC.In2").unwrap().value,
        VarValue::Number(1.0)
    );
    assert_eq!(
        engine.get_var("PLC.InWord0").unwrap().value,
        VarValue::Number(250.0)
    );
    engine
        .set_var("PLC.Out1", VarValue::Number(1.0), false, manual())
        .unwrap();
    engine
        .set_var("PLC.OutWord3", VarValue::Number(-2.0), false, manual())
        .unwrap();
    assert_eq!(
        door.bits(plc::FREE_FIRST, 3).await,
        [false, true, false],
        "#PLC.Out1"
    );
    assert_eq!(door.words(plc::FREE_FIRST + 3, 1).await, [0xFFFE]);
    // Outside the map: the PLC is told so.
    assert!(door
        .ask(Request::ReadCoils {
            address: plc::SIZE,
            count: 1
        })
        .await
        .is_err());

    // Closing the door drops the PLC.
    engine
        .set_line_settings(LineSettings::default(), manual())
        .await
        .unwrap();
    assert!(!engine.line_status().plc_listening);
    assert!(door
        .ask(Request::ReadCoils {
            address: 0,
            count: 1
        })
        .await
        .is_err());
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_plc_chooses_the_product_and_homes_the_robots() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (_sim, robot0) = robot(&engine, "delta-x-3").await;
    let mut programs = Vec::new();
    for name in ["Box A", "Box B"] {
        let program = engine
            .create_program(name, Some("#last = 1\nG04 P50\n".into()), manual())
            .unwrap();
        engine
            .set_program_device(&program.id, Some(robot0.clone()), manual())
            .unwrap();
        programs.push(program);
    }
    engine
        .set_operator_setup(
            OperatorSetup {
                products: programs
                    .iter()
                    .map(|p| OperatorProduct {
                        id: String::new(),
                        name: p.name.clone(),
                        programs: vec![p.id.clone()],
                        ..OperatorProduct::default()
                    })
                    .collect(),
                ..OperatorSetup::default()
            },
            manual(),
        )
        .unwrap();
    let mut door = Door::open(open_door(&engine).await).await;

    // Product 2, by its number on the operator screen.
    door.ask(Request::WriteRegister {
        address: plc::WORD_PRODUCT,
        value: 2,
    })
    .await
    .unwrap();
    eventually("product 2 to be chosen", 5, || {
        let setup = engine.operator_setup();
        (setup.product == Some(setup.products[1].id.clone())).then_some(())
    })
    .await;
    assert_eq!(door.words(plc::WORD_PRODUCT_NOW, 1).await, [2]);
    // A product the project does not have is refused and written down.
    door.ask(Request::WriteRegister {
        address: plc::WORD_PRODUCT,
        value: 9,
    })
    .await
    .unwrap();
    eventually("the refusal", 5, || {
        engine
            .line_status()
            .commands
            .first()
            .filter(|c| c.what == "product 9" && c.error.is_some())
            .cloned()
    })
    .await;

    // Home through the door, as after a stop.
    assert!(door.bits(plc::BIT_NEEDS_HOME, 1).await[0]);
    door.pulse(plc::COIL_HOME).await;
    eventually("the robot to be homed", 30, || {
        let info = engine.get_device(&robot0).ok()?;
        (info.state.robot?.homed == HomeState::Homed).then_some(())
    })
    .await;
    assert!(!door.bits(plc::BIT_NEEDS_HOME, 1).await[0]);

    // Run makes the chosen product.
    door.pulse(plc::COIL_RUN).await;
    eventually("Box B to have run", 30, || {
        let report = engine.production_report(0, u64::MAX);
        report
            .runs
            .first()
            .filter(|r| r.ended_at.is_some())
            .map(|r| r.name.clone())
    })
    .await;
    let report = engine.production_report(0, u64::MAX);
    assert_eq!(report.runs[0].name, "Box B");
    assert_eq!(report.runs[0].door, deltax_core::Door::Plc);

    // Ready says what Run would answer: not with the robot of the program gone.
    for _ in 0..200 {
        if door.bits(plc::BIT_READY, 1).await[0] {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(door.bits(plc::BIT_READY, 1).await[0]);
    engine.disconnect_device(&robot0, manual()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(!door.bits(plc::BIT_READY, 1).await[0]);
    assert_eq!(door.words(plc::WORD_STATE, 1).await, [0]);
    let refused = engine.operator_run(manual()).await.unwrap_err();
    assert!(refused.message.contains("is not connected"), "{refused}");
    engine.connect_device(&robot0, manual()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(door.bits(plc::BIT_READY, 1).await[0]);
    engine.shutdown().await;
}

const ENDLESS: &str = "\
G28
WHILE 1
    G01 X0 Y0 Z-360
    G01 X0 Y0 Z-340
ENDWHILE
";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn buttons_on_an_input_run_and_stop_the_cell_and_the_emergency_stop_is_watched() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (_sim, robot0) = robot(&engine, "delta-x-3").await;
    let panel = Plc::start().await;
    // A normally closed emergency-stop contact: 1 while everything is fine.
    panel.bank.set_discrete(2, true);
    panel
        .join(
            &engine,
            vec![
                signal("Start", SignalArea::DiscreteInput, 0),
                signal("Stop", SignalArea::DiscreteInput, 1),
                signal("EStopOk", SignalArea::DiscreteInput, 2),
            ],
        )
        .await;
    let program = engine
        .create_program("Endless", Some(ENDLESS.into()), manual())
        .unwrap();
    engine
        .set_program_device(&program.id, Some(robot0.clone()), manual())
        .unwrap();
    engine
        .set_project_start_list(vec![program.id.clone()], manual())
        .unwrap();

    // Only someone at the app sets the buttons up.
    let setup = LineSetup {
        start: Some("io0.Start".into()),
        stop: Some("io0.Stop".into()),
        estop: Some("io0.EStopOk".into()),
        estop_ok_high: true,
    };
    let ai = engine
        .set_line_setup(setup.clone(), CommandOrigin::Mcp)
        .expect_err("AI");
    assert_eq!(ai.code, ErrorCode::ConfirmRequired);
    engine.set_line_setup(setup.clone(), manual()).unwrap();
    eventually("the inputs to be read", 5, || {
        let status = engine.line_status();
        (status.start?.value == Some(0.0) && status.estop?.value == Some(1.0)).then_some(())
    })
    .await;
    assert!(engine.cell_state().interlock.is_none());

    // Start button.
    panel.bank.set_discrete(0, true);
    eventually("the cell to run", 30, || {
        (engine.cell_state().mode == CellMode::AutoRunning).then_some(())
    })
    .await;
    panel.bank.set_discrete(0, false);
    // The signals cannot change under a running cell.
    let busy = engine
        .set_line_setup(LineSetup::default(), manual())
        .expect_err("running");
    assert_eq!(busy.code, ErrorCode::Busy);

    // Stop button: the program ends without a fault.
    panel.bank.set_discrete(1, true);
    eventually("the cell to stop", 30, || {
        (engine.cell_state().mode == CellMode::Ready).then_some(())
    })
    .await;
    panel.bank.set_discrete(1, false);
    assert_eq!(engine.cell_state().fault, None);
    // The journal gets the end of the run a moment after the cell is ready again.
    let report = eventually("the end of the run in the journal", 30, || {
        let report = engine.production_report(0, u64::MAX);
        report.runs[0].ended_by.is_some().then_some(report)
    })
    .await;
    assert_eq!(report.runs[0].door, deltax_core::Door::Button);
    assert_eq!(report.runs[0].ended_by, Some(deltax_core::Door::Button));

    // Run again (the robot was stopped mid-move: home first), then hit the emergency stop.
    engine
        .device_action(&robot0, DeviceAction::Home, manual())
        .await
        .unwrap();
    eventually("Stop to be read as released", 5, || {
        (engine.line_status().stop?.value == Some(0.0)).then_some(())
    })
    .await;
    panel.bank.set_discrete(0, true);
    eventually("the cell to run again", 30, || {
        (engine.cell_state().mode == CellMode::AutoRunning).then_some(())
    })
    .await;
    panel.bank.set_discrete(0, false);
    panel.bank.set_discrete(2, false);
    let fault = eventually("the emergency stop to fault the cell", 10, || {
        engine.cell_state().fault
    })
    .await;
    assert_eq!(fault.code, ErrorCode::EmergencyStop);
    assert!(fault.message.contains("io0.EStopOk"), "{}", fault.message);
    eventually("every program to end", 10, || {
        engine
            .list_workers()
            .iter()
            .all(|w| !w.state.is_active())
            .then_some(())
    })
    .await;
    assert!(engine.cell_state().interlock.is_some());

    // While it is pressed: no reset, no run — from any door.
    let reset = engine
        .cell_reset_fault(true, manual())
        .expect_err("still pressed");
    assert_eq!(reset.code, ErrorCode::EmergencyStop);
    // Released: the operator resets, and the cell runs again.
    panel.bank.set_discrete(2, true);
    eventually("the release to be read", 5, || {
        (engine.cell_state().interlock.is_none()).then_some(())
    })
    .await;
    assert_eq!(
        engine.cell_state().mode,
        CellMode::Faulted,
        "release is not a reset"
    );
    engine.cell_reset_fault(true, manual()).unwrap();

    // The signal cannot be read (the panel is unplugged): idle, that is no fault, but
    // nothing may run.
    engine.disconnect_device("io0", manual()).await.unwrap();
    eventually("the emergency stop to be unreadable", 5, || {
        engine.cell_state().interlock.is_some().then_some(())
    })
    .await;
    assert_eq!(engine.cell_state().fault, None);
    let refused = engine
        .run_program(&program.id, RunOptions::default(), manual())
        .expect_err("unreadable emergency stop");
    assert_eq!(refused.code, ErrorCode::EmergencyStop);
    assert!(
        refused.message.contains("not connected"),
        "{}",
        refused.message
    );

    // The setup is the project's: it is there after a restart.
    engine.shutdown().await;
    drop(engine);
    let engine = open_engine(&dir).await;
    assert_eq!(engine.line_setup(), setup);
    engine.shutdown().await;
}

/// Everything that could start something, by hand, by a program and from the operator screen.
async fn everything_is_refused(engine: &Engine, robot: &str, belt: &str, program: &str) {
    let mut refused: Vec<(&str, Option<Error>)> = Vec::new();
    let home = engine
        .device_action(robot, DeviceAction::Home, manual())
        .await
        .err();
    refused.push(("Home", home));
    for (device, text) in [(robot, "G28"), (robot, "M03"), (belt, "M311 100")] {
        let sent = engine.send_command_wait(device, text, manual(), None).await;
        refused.push((text, sent.err()));
    }
    let browser = engine
        .send_command_wait(robot, "G28", CommandOrigin::Api, None)
        .await;
    refused.push(("a browser", browser.err()));
    let jog = JogHoldRequest {
        device: robot.into(),
        axis: Axis::X,
        direction: 1,
        feed: None,
        joint: None,
        tool_frame: false,
    };
    refused.push(("jog", engine.jog_start(jog, manual()).await.err()));
    let run = engine.run_program(program, RunOptions::default(), manual());
    refused.push(("a program", run.err()));
    let run = engine.operator_run(manual()).await;
    refused.push(("Run", run.err()));
    for (what, error) in refused {
        let error = error.unwrap_or_else(|| panic!("{what} was accepted"));
        assert_eq!(error.code, ErrorCode::EmergencyStop, "{what}: {error}");
    }
    // Questions and STOP work.
    let ask = engine
        .send_command_wait(robot, "Position", manual(), None)
        .await;
    assert!(
        !ask.is_err_and(|e| e.is(ErrorCode::EmergencyStop)),
        "a question"
    );
    engine.stop_device(robot, manual()).await.expect("STOP");
}

/// An I/O module with a normally closed emergency stop, a robot and a belt.
async fn watched_cell(engine: &Arc<Engine>, pressed: bool) -> (Plc, Vec<Simulator>, [String; 3]) {
    let (robot_sim, robot0) = robot(engine, "delta-x-3").await;
    let (belt_sim, belt) = robot(engine, "x-conveyor").await;
    let panel = Plc::start().await;
    panel.bank.set_discrete(2, !pressed);
    let program = engine
        .create_program("Go", Some("G28\n".into()), manual())
        .unwrap();
    engine
        .set_project_start_list(vec![program.id.clone()], manual())
        .unwrap();
    engine
        .set_line_setup(
            LineSetup {
                estop: Some("io0.EStopOk".into()),
                ..LineSetup::default()
            },
            manual(),
        )
        .unwrap();
    (panel, vec![robot_sim, belt_sim], [robot0, belt, program.id])
}

fn lock(engine: &Engine) -> Option<InterlockReason> {
    engine.cell_state().interlock.map(|lock| lock.reason)
}

fn estop_signal() -> Vec<SignalDef> {
    vec![signal("EStopOk", SignalArea::DiscreteInput, 2)]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_button_pressed_before_the_app_reads_it_stops_every_door() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (panel, _sims, [robot0, belt, program]) = watched_cell(&engine, true).await;

    // The module is not there yet: locked at once, no fault to reset.
    assert_eq!(lock(&engine), Some(InterlockReason::EstopUnreadable));
    assert_eq!(engine.cell_state().fault, None);
    everything_is_refused(&engine, &robot0, &belt, &program).await;

    // It connects with the button pressed: a fault, as when it is pressed later.
    panel.join(&engine, estop_signal()).await;
    let fault = eventually("the fault", 5, || engine.cell_state().fault).await;
    assert_eq!(fault.code, ErrorCode::EmergencyStop);
    // The fault is visible before STOP is dispatched. Wait for each simulator's
    // stop line, then for its broker to finish a query after the settle window.
    // Test each motion request exactly once and require EmergencyStop, never Busy.
    for (id, stop, query) in [
        (robot0.as_str(), "Emergency:Stop", "DeltaState"),
        (belt.as_str(), "M315 P", "M315"),
    ] {
        eventually("the interlock to send STOP", 5, || {
            engine
                .log_query(LogQuery {
                    device: Some(id.into()),
                    ..LogQuery::default()
                })
                .lines
                .iter()
                .any(|line| {
                    line.dir == LogDir::Tx
                        && line.origin == Some(CommandOrigin::System)
                        && line.text == stop
                })
                .then_some(())
        })
        .await;
        let command = eventually("STOP to settle", 5, || {
            match engine.send_command(id, query, manual()) {
                Ok(command) => Some(command),
                Err(error) if error.is(ErrorCode::Busy) => None,
                Err(error) => panic!("{query}: {error}"),
            }
        })
        .await;
        let result = eventually("the query to finish", 5, || {
            let state = engine.command_status(command).unwrap().state;
            state.is_final().then_some(state)
        })
        .await;
        assert_eq!(
            result,
            CommandState::Done,
            "{query}: {:?}",
            engine.command_status(command)
        );
    }
    everything_is_refused(&engine, &robot0, &belt, &program).await;

    panel.bank.set_discrete(2, true);
    eventually("the release", 5, || lock(&engine).is_none().then_some(())).await;
    assert_eq!(engine.cell_state().mode, CellMode::Faulted);
    engine.cell_reset_fault(true, manual()).unwrap();
    engine
        .device_action(&robot0, DeviceAction::Home, manual())
        .await
        .expect("Home works again");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn losing_the_signal_stops_a_belt_started_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (panel, _sims, [_, belt, _]) = watched_cell(&engine, false).await;
    panel.join(&engine, estop_signal()).await;
    eventually("the signal", 5, || lock(&engine).is_none().then_some(())).await;

    engine
        .device_action(&belt, DeviceAction::ConveyorRun { speed: 50.0 }, manual())
        .await
        .unwrap();
    let runs = |engine: &Engine| {
        let state = engine.get_device(&belt).unwrap().state;
        state.conveyor.unwrap().running
    };
    assert!(runs(&engine));
    engine.disconnect_device("io0", manual()).await.unwrap();
    let fault = eventually("the fault", 5, || engine.cell_state().fault).await;
    assert_eq!(fault.code, ErrorCode::EmergencyStop);
    eventually("the belt to stop", 5, || (!runs(&engine)).then_some(())).await;
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_damaged_line_setup_locks_the_cell_until_it_is_saved_again() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let first = engine.project_info().path;
    engine.new_project("Other", None, manual()).await.unwrap();
    assert_eq!(lock(&engine), None);
    std::fs::write(std::path::Path::new(&first).join("line.json"), "{ \"est").unwrap();

    engine.open_project(&first, manual()).await.unwrap();
    assert_eq!(lock(&engine), Some(InterlockReason::LineSetupUnreadable));
    let (_sim, robot0) = robot(&engine, "delta-x-3").await;
    let home = engine
        .device_action(&robot0, DeviceAction::Home, manual())
        .await
        .expect_err("locked");
    assert_eq!(home.code, ErrorCode::EmergencyStop);
    engine
        .set_line_setup(LineSetup::default(), manual())
        .unwrap();
    assert_eq!(lock(&engine), None);
    engine
        .device_action(&robot0, DeviceAction::Home, manual())
        .await
        .expect("saved: unlocked");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_run_starts_is_never_guessed_and_stop_always_finds_it() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (_sim, robot0) = robot(&engine, "delta-x-3").await;
    let make = |name: &str, text: &str| {
        let program = engine
            .create_program(name, Some(text.into()), manual())
            .unwrap();
        engine
            .set_program_device(&program.id, Some(robot0.clone()), manual())
            .unwrap()
            .id
    };
    let endless = make("Endless", ENDLESS);
    let short = make("Short", "#done = 1\n");
    let product = |name: &str, programs: &[&String]| OperatorProduct {
        name: name.into(),
        programs: programs.iter().map(|p| p.to_string()).collect(),
        ..OperatorProduct::default()
    };
    let setup = engine
        .set_operator_setup(
            OperatorSetup {
                products: vec![product("A", &[&endless, &short]), product("B", &[&short])],
                ..OperatorSetup::default()
            },
            manual(),
        )
        .unwrap();
    // A renamed program is still the product's; one a product starts cannot vanish.
    let short = engine.rename_program(&short, "Count", manual()).unwrap().id;
    assert_eq!(
        engine.operator_setup().products[1].programs,
        std::slice::from_ref(&short)
    );
    let gone = engine.delete_program(&short, manual()).unwrap_err();
    assert_eq!(gone.code, ErrorCode::Conflict);

    // While it runs, the programs of the chosen product keep their place.
    engine.operator_run(manual()).await.unwrap();
    let mut without = engine.operator_setup();
    without.products[0].programs = vec![short.clone()];
    let busy = engine.set_operator_setup(without, manual()).unwrap_err();
    assert_eq!(busy.code, ErrorCode::Busy);
    engine.operator_stop(manual()).await.unwrap();
    assert!(engine.list_workers().iter().all(|w| !w.state.is_active()));

    // A window with an old copy does not bring the old product back.
    let old = engine.operator_setup();
    engine
        .operator_select_product(&setup.products[1].id, manual())
        .unwrap();
    let saved = engine.set_operator_setup(old, manual()).unwrap();
    assert_eq!(saved.product, Some(setup.products[1].id.clone()));

    // The id of a deleted product is never given again.
    let mut one = engine.operator_setup();
    one.products.pop();
    let mut one = engine.set_operator_setup(one, manual()).unwrap();
    one.products.push(product("C", &[&short]));
    let saved = engine.set_operator_setup(one, manual()).unwrap();
    assert!(!setup.products.iter().any(|p| p.id == saved.products[1].id));

    // A damaged setup: Run is refused, not started with something else; saving ends it.
    let path = engine.project_info().path;
    let file = std::path::Path::new(&path).join("operator.json");
    engine
        .set_project_start_list(vec![short.clone()], manual())
        .unwrap();
    engine.new_project("Other", None, manual()).await.unwrap();
    std::fs::write(file, "{ \"prod").unwrap();
    engine.open_project(&path, manual()).await.unwrap();
    let refused = engine.operator_run(manual()).await.unwrap_err();
    assert!(refused.message.contains("not known"), "{refused}");
    assert!(engine
        .set_operator_pin(Some("1234".into()), manual())
        .is_err());
    engine.operator_stop(manual()).await.expect("Stop works");
    engine
        .set_operator_setup(OperatorSetup::default(), manual())
        .unwrap();
    let run = engine.operator_run(manual()).await.map_err(|e| e.message);
    assert!(!run.is_err_and(|e| e.contains("not known")));
    engine.shutdown().await;
}

/// A damaged file and one that cannot be saved are said, not only logged.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn damaged_and_unsaved_files_are_on_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let path = engine.project_info().path;
    let project = std::path::PathBuf::from(&path);
    assert!(engine.file_problems().is_empty());

    engine.new_project("Other", None, manual()).await.unwrap();
    std::fs::write(project.join("vision.json"), "{ cut").unwrap();
    engine.open_project(&path, manual()).await.unwrap();
    let damaged = engine.file_problems();
    assert_eq!(damaged.len(), 1, "{damaged:?}");
    assert_eq!(damaged[0].file, "vision.json");
    assert!(engine.file_problem_seen("/etc/hosts", manual()).is_err());
    assert!(engine
        .file_problem_seen(&damaged[0].id, CommandOrigin::Mcp)
        .is_err());
    engine.file_problem_seen(&damaged[0].id, manual()).unwrap();
    assert!(engine.file_problems().is_empty());

    // Something is in the way of the file: said while it lasts, saved once it is gone.
    let file = project.join("variables.json");
    let _ = std::fs::remove_file(&file);
    std::fs::create_dir_all(file.join("in the way")).unwrap();
    engine
        .set_var("kept", VarValue::Number(7.0), true, manual())
        .unwrap();
    eventually("the failed save to be told", 10, || {
        engine
            .file_problems()
            .into_iter()
            .find(|p| matches!(p.state, FileState::NotSaved { .. }))
    })
    .await;
    std::fs::remove_dir_all(&file).unwrap();
    eventually("the save to be tried again", 15, || {
        engine.file_problems().is_empty().then_some(())
    })
    .await;
    assert!(std::fs::read_to_string(&file).unwrap().contains("kept"));
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_robot_input_is_a_start_button_when_the_robot_reports_it() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (sim, robot0) = robot(&engine, "delta-x-3").await;
    let program = engine
        .create_program("Short", Some("#ran = 1\nG04 P300\n".into()), manual())
        .unwrap();
    engine
        .set_program_device(&program.id, Some(robot0.clone()), manual())
        .unwrap();
    engine
        .set_project_start_list(vec![program.id.clone()], manual())
        .unwrap();
    engine
        .set_line_setup(
            LineSetup {
                start: Some("robot0.I2".into()),
                ..LineSetup::default()
            },
            manual(),
        )
        .unwrap();
    // The app asks the robot to report the input and reads it once.
    eventually("I2 to be read", 10, || {
        (engine.line_status().start?.value == Some(0.0)).then_some(())
    })
    .await;
    sim.set_input("I2", 1.0).unwrap();
    eventually("the program to have run", 30, || {
        engine.get_var("ran").ok().map(|_| ())
    })
    .await;
    assert_eq!(
        engine.production_report(0, u64::MAX).runs[0].door,
        deltax_core::Door::Button
    );
    // A program reads the input by name too.
    sim.set_input("I2", 0.0).unwrap();
    eventually("I2 to be released", 10, || {
        (engine.line_status().start?.value == Some(0.0)).then_some(())
    })
    .await;
    engine.shutdown().await;

    // A robot without that input says so instead of looking like a dead button.
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let (_sim, _robot) = robot(&engine, "delta-x-2").await;
    engine
        .set_line_setup(
            LineSetup {
                start: Some("robot0.I0".into()),
                ..LineSetup::default()
            },
            manual(),
        )
        .unwrap();
    let problem = eventually("the problem to be told", 10, || {
        engine.line_status().start?.problem
    })
    .await;
    assert!(problem.contains("has no input I0"), "{problem}");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_reads_a_barcode_reader_and_the_simulated_io_module() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;

    // A barcode reader on the network: it only talks, one code a line, ended by CR alone.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (codes, mut next) = tokio::sync::mpsc::unbounded_channel::<&'static str>();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        while let Some(code) = next.recv().await {
            socket.write_all(code.as_bytes()).await.unwrap();
        }
    });
    let reader = engine
        .add_device(
            NewDevice {
                name: Some("Barcode reader".into()),
                kind: DeviceKind::Generic,
                profile: "generic".into(),
                link: LinkConfig::Tcp {
                    host: "127.0.0.1".into(),
                    port,
                },
            },
            manual(),
        )
        .unwrap();
    assert_eq!(reader.config.id, "device0");
    engine.connect_device("device0", manual()).await.unwrap();

    // "Try the simulator" has an I/O module: every output is wired back to its input.
    let io = engine
        .start_demo(Some("modbus-io".into()), manual())
        .await
        .expect("simulated I/O module");
    assert_eq!(io.config.id, "io0");
    engine
        .set_device_signals(
            "io0",
            SignalTable {
                poll_ms: 20,
                low_word_first: false,
                signals: vec![
                    signal("Lamp", SignalArea::Coil, 3),
                    signal("LampOn", SignalArea::DiscreteInput, 3),
                    SignalDef {
                        scale: Some(0.1),
                        ..signal("Speed", SignalArea::HoldingRegister, 5)
                    },
                    SignalDef {
                        scale: Some(0.1),
                        ..signal("SpeedNow", SignalArea::InputRegister, 5)
                    },
                ],
            },
            manual(),
        )
        .await
        .expect("the table is saved and the module reconnected");
    assert_eq!(
        engine.get_device("io0").unwrap().connection,
        ConnectionState::Connected
    );

    let source = "\
#n = #device0.Count
io0 Lamp=1
io0 Speed=12.5
waitUntil(#io0.LampOn == 1, 5000)
waitUntil(#io0.SpeedNow == 12.5, 5000)
#lamp = #io0.LampOn
waitUntil(#device0.Count > #n, 10000)
#code = #device0.Text
waitUntil(#device0.Count > #n + 1, 10000)
#weight = #device0.Value
";
    let check = engine.gscript_validate(source);
    assert!(check.ok, "{:?}", check.diagnostics);
    let program = engine
        .create_program("Read", Some(source.into()), manual())
        .unwrap();
    engine
        .run_program(&program.id, RunOptions::default(), manual())
        .unwrap();
    eventually("the program to wait for a code", 10, || {
        engine.get_var("lamp").ok().map(|_| ())
    })
    .await;
    codes.send("8935001234567\r").unwrap();
    eventually("the code to be read", 10, || {
        engine.get_var("code").ok().map(|_| ())
    })
    .await;
    // A scale writes a number inside a line.
    codes.send("ST,GS,+  12.50 kg\r\n").unwrap();
    let done = eventually("the program to finish", 10, || {
        engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && !w.state.is_active())
    })
    .await;
    assert_eq!(done.state, WorkerState::Completed, "{:?}", done.error);
    assert_eq!(
        engine.get_var("code").unwrap().value,
        VarValue::Number(8935001234567.0),
        "a code of digits is a number, as every value a program reads"
    );
    assert_eq!(
        engine.get_var("weight").unwrap().value,
        VarValue::Number(12.5)
    );
    assert_eq!(engine.get_var("lamp").unwrap().value, VarValue::Number(1.0));

    // A read-only signal cannot be written, and an unknown one is named.
    let read_only = engine
        .device_action(
            "io0",
            DeviceAction::WriteSignal {
                name: "LampOn".into(),
                value: 1.0,
            },
            manual(),
        )
        .await
        .expect_err("an input");
    assert_eq!(read_only.code, ErrorCode::Unsupported);
    assert!(
        read_only.message.contains("read only"),
        "{}",
        read_only.message
    );
    // Only a PLC or I/O module has a table.
    let wrong = engine
        .set_device_signals("device0", SignalTable::default(), manual())
        .await
        .expect_err("a barcode reader has no signals");
    assert_eq!(wrong.code, ErrorCode::Unsupported);
    engine.shutdown().await;
}
