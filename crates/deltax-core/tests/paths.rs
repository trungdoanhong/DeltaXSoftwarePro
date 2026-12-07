//! The path tools end to end: what the app's "Tray / pallet" and "Draw from SVG / DXF"
//! write, run by the real `Engine` on the simulated Delta X 3.
//!
//! The files in `fixtures/paths/` are the tools' own output for the sample drawings there;
//! the UI's tests keep them equal to what it writes (`src/features/paths/drawing.test.ts`).

use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::Arc;
use std::time::Duration;

/// Simulated time runs this much faster than real time.
const FAST: f64 = 40.0;

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

fn fixture(name: &str) -> String {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/paths/");
    std::fs::read_to_string(format!("{dir}{name}")).unwrap_or_else(|e| panic!("{name}: {e}"))
}

struct Bench {
    engine: Arc<Engine>,
    robot: String,
    _sim: Simulator,
    _dir: tempfile::TempDir,
}

/// An engine with a simulated Delta X 3 connected over loopback TCP, not homed yet.
async fn bench() -> Bench {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts");
    let sim = Simulator::spawn(
        "delta-x-3",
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
    let info = engine
        .quick_connect(link, None, manual())
        .await
        .expect("robot connects");
    assert_eq!(info.connection, ConnectionState::Connected);
    Bench {
        engine,
        robot: info.config.id,
        _sim: sim,
        _dir: dir,
    }
}

impl Bench {
    fn state(&self) -> RobotState {
        self.engine
            .get_device(&self.robot)
            .expect("device")
            .state
            .robot
            .expect("robot state")
    }

    fn position(&self) -> Position {
        self.state().position.expect("position known")
    }

    fn number(&self, name: &str) -> f64 {
        self.engine
            .get_var(name)
            .unwrap_or_else(|_| panic!("variable {name} exists"))
            .value
            .as_number()
            .unwrap_or_else(|| panic!("variable {name} is a number"))
    }

    /// Save `source` as a program, run it on the robot and wait for its end.
    async fn run(&self, name: &str, source: &str) -> WorkerInfo {
        let checked = self.engine.gscript_validate(source);
        assert!(
            checked.diagnostics.is_empty(),
            "{name}: {:?}",
            checked.diagnostics
        );
        let program = self
            .engine
            .create_program(name, Some(source.to_string()), manual())
            .expect("program saved");
        self.engine
            .run_program(
                &program.id,
                RunOptions {
                    default_device: Some(self.robot.clone()),
                    from_line: None,
                },
                manual(),
            )
            .expect("program starts");
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let done = self.engine.list_workers().into_iter().find(|w| {
                w.program == program.id && !w.state.is_active() && w.finished_at.is_some()
            });
            if let Some(worker) = done {
                return worker;
            }
            assert!(tokio::time::Instant::now() < deadline, "{name} did not end");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.02
}

/// The X and Y of the last point a drawing program draws.
fn last_point(source: &str) -> (f64, f64) {
    let line = source
        .lines()
        .rev()
        .find(|line| line.starts_with("G01 X"))
        .expect("a drawing has moves");
    let mut words = line.split_whitespace().skip(1);
    let x = words.next().and_then(|w| w.strip_prefix('X')).expect("X");
    let y = words.next().and_then(|w| w.strip_prefix('Y')).expect("Y");
    (x.parse().expect("X number"), y.parse().expect("Y number"))
}

fn checked(source: &str) -> String {
    assert!(source.contains("\n#Checked = 0\n"));
    source.replacen("#Checked = 0", "#Checked = 1", 1)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_4_by_6_tray_made_by_the_app_is_visited_place_by_place() {
    let bench = bench().await;
    // The list as the app stores it: 24 points, back and forth, from three corners.
    let places: VarValue = serde_json::from_str(&fixture("tray.json")).expect("list of points");
    let VarValue::List(items) = &places else {
        panic!("the tray is a list");
    };
    assert_eq!(items.len(), 24);
    bench
        .engine
        .set_var("Tray", places.clone(), true, manual())
        .expect("list stored");

    // As written it stops at its own check before anything moves.
    let source = fixture("tray.gscript");
    let ended = bench.run("Tray as written", &source).await;
    assert_eq!(ended.state, WorkerState::Failed, "{:?}", ended.error);
    assert_ne!(bench.state().homed, HomeState::Homed);

    // Checked: it homes and goes to all 24 places. A counter stands where the user's own
    // pick or place lines go.
    let counting = checked(&source)
        .replacen("#Checked = 1", "#Checked = 1\n#Visited = 0\n#Lowest = 0", 1)
        .replace(
            "    ; the tool is at the place: pick or put the part here",
            "    #Visited = #Visited + 1\n    #Lowest = #min(#Lowest, #robot0.Z)",
        );
    assert!(counting.contains("#Visited = #Visited + 1"));
    let ended = bench.run("Tray", &counting).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    assert_eq!(bench.number("Visited"), 24.0);
    assert_eq!(bench.number("Place"), 23.0);
    // It went down to the places, and ends lifted above the last one: back and forth, the
    // fourth row ends at its first column.
    assert!(
        near(bench.number("Lowest"), -380.0),
        "{}",
        bench.number("Lowest")
    );
    let end = bench.position();
    assert!(
        near(end.x, -50.0) && near(end.y, -30.0) && near(end.z, -360.0),
        "{end:?}"
    );

    // One place by its number: place 5 is the end of the first row.
    let ended = bench
        .run(
            "One place",
            "#N = 5\nG01 X[#Tray.#N.X] Y[#Tray.#N.Y] Z[#Tray.#N.Z + 20] F100\n#Count = #Tray.Count\n",
        )
        .await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    assert_eq!(bench.number("Count"), 24.0);
    let end = bench.position();
    assert!(
        near(end.x, 50.0) && near(end.y, 30.0) && near(end.z, -360.0),
        "{end:?}"
    );

    // Past the end of the list nothing moves and the error says how long the list is.
    let ended = bench
        .run("Past the end", "#N = 24\nG01 X[#Tray.#N.X] F100\n")
        .await;
    assert_eq!(ended.state, WorkerState::Failed);
    let message = ended.error.expect("error").message;
    assert!(message.contains("24 items, numbered 0 to 23"), "{message}");
    assert!(near(bench.position().x, 50.0));
    bench.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn drawings_made_by_the_app_are_drawn_on_the_simulated_robot() {
    let bench = bench().await;

    // The SVG logo, as written: stopped by its own check, the robot is not even homed.
    let source = fixture("logo.gscript");
    let ended = bench.run("Logo as written", &source).await;
    assert_eq!(ended.state, WorkerState::Failed, "{:?}", ended.error);
    assert_ne!(bench.state().homed, HomeState::Homed);

    // Checked: every stroke is drawn; it ends lifted above the last point.
    let ended = bench.run("Logo", &checked(&source)).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    let (x, y) = last_point(&source);
    let end = bench.position();
    assert!(
        near(end.x, x) && near(end.y, y) && near(end.z, -377.0),
        "{end:?}"
    );
    assert_eq!(bench.engine.cell_state().mode, CellMode::Ready);

    // The DXF plate, with Vietnamese comments.
    let source = fixture("plate.gscript");
    let ended = bench.run("Plate", &checked(&source)).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    let (x, y) = last_point(&source);
    let end = bench.position();
    assert!(
        near(end.x, x) && near(end.y, y) && near(end.z, -377.0),
        "{end:?}"
    );
    bench.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_drawing_on_a_moving_belt_follows_it_and_lets_go() {
    let bench = bench().await;
    let source = fixture("logo-glue-belt.gscript");
    let ended = bench.run("Glue on the belt", &checked(&source)).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    let state = bench.state();
    assert!(state.tracking.is_none(), "{:?}", state.tracking);
    // The part was carried along +Y while it was drawn on: the robot ends that far down
    // the belt from where the last point is written, at the travel height.
    let (x, y) = last_point(&source);
    let end = bench.position();
    assert!(
        near(end.x, x) && end.y > y + 20.0 && near(end.z, -377.0),
        "{end:?} against X{x} Y{y}"
    );
    bench.engine.shutdown().await;
}
