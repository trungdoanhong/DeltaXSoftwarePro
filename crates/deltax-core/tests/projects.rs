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
            LinkConfig::Tcp { .. } => return Err(Error::unsupported("no network here")),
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
    assert!(engine.connect_project_devices().await.is_empty());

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
    let report = engine.connect_project_devices().await;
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
    let again = engine.connect_project_devices().await;
    assert!(again
        .iter()
        .all(|r| r.error.is_none() && r.moved_from.is_none()));
    engine.shutdown().await;

    // The new ports were saved: the next start finds them where they are.
    let engine = engine_again(dir.path(), bench.clone()).await;
    let robot = device(&engine, "Delta X 2");
    assert_eq!(port_of(&robot), "/dev/cu.usbserial-1130");
    let report = engine.connect_project_devices().await;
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
    let report = engine.connect_project_devices().await;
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
    let report = engine.connect_project_devices().await;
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
        .export_project(file.to_str().unwrap())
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
    let report = engine.connect_project_devices().await;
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
