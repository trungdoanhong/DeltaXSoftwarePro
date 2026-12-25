//! Delta X Print end to end: the programs the plugin writes, saved through its own call and
//! run on the simulated robots they were written for.
//!
//! - `print-clay-xs.gscript`: a clay vase on a Delta X S, the auger on axis W, a spiral.
//! - `print-cream-x3.gscript`: a cream star on a Delta X 3, a valve on output D0, level layers.
//! - `print-pla-x2.gscript`: a plastic box on a Delta X 2, its printer head and hot end.
//!
//! The plugin's tests keep them equal to what it writes (`plugins/print/src/print.test.ts`).

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Simulated time runs this much faster than real time.
const FAST: f64 = 200.0;
const PRINT: &str = "com.deltaxrobot.print";

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/../../fixtures/plugins/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).expect("fixture")
}

/// Simulated robots, fast.
struct FastSims(Mutex<Vec<Simulator>>);

#[async_trait]
impl LinkOpener for FastSims {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        let LinkConfig::Simulated { model } = config else {
            return Err(Error::unsupported("only simulators here"));
        };
        let sim = Simulator::spawn(
            model,
            SimOptions {
                time_scale: FAST,
                start_homed: false,
            },
        )?;
        let link = sim.connect();
        self.0.lock().unwrap().push(sim);
        Ok(link)
    }
}

fn number(engine: &Engine, name: &str) -> Option<f64> {
    engine.get_var(name).ok()?.value.as_number()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.02
}

/// What a `#Name = value` line at the top of the program sets.
fn header(source: &str, name: &str) -> f64 {
    let start = format!("#Print_{name} = ");
    let line = source
        .lines()
        .find(|l| l.starts_with(&start))
        .unwrap_or_else(|| panic!("no {start}"));
    line[start.len()..]
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

/// How far the extruder axis turns in all: the sum of what each layer adds to #E0.
fn extruded(source: &str) -> f64 {
    source
        .lines()
        .filter_map(|l| l.strip_prefix("#Print_E0 = #Print_E0 + "))
        .map(|l| l.split(' ').next().unwrap().parse::<f64>().unwrap())
        .sum()
}

struct Run {
    engine: Arc<Engine>,
    robot: String,
    _dir: tempfile::TempDir,
}

/// The program saved through the plugin and run on a simulated `model`; `before` are lines
/// sent to the robot first (what its owner sets up once).
async fn run(model: &str, source: &str, before: &[&str]) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        Arc::new(FastSims(Mutex::new(Vec::new()))),
    )
    .await
    .unwrap();
    let robot = engine
        .start_demo(Some(model.to_string()), manual())
        .await
        .unwrap();
    // The programs were written for this robot: they run unchecked only on a simulated one.
    assert_eq!(robot.config.id, "robot0");
    for line in before {
        engine
            .send_command_wait(&robot.config.id, line, manual(), None)
            .await
            .unwrap_or_else(|e| panic!("`{line}`: {e:?}"));
    }

    let file = dir.path().join("print.dxplugin");
    std::fs::write(
        &file,
        serde_json::to_vec(&json!({
            "format": PLUGIN_FILE_FORMAT,
            "manifest": {
                "id": PRINT,
                "version": "0.1.0",
                "sdk": PLUGIN_SDK,
                "name": { "en": "Delta X Print" },
                "description": { "en": "Prints." },
                "author": "Delta X",
                "namespace": "Print",
                "permissions": ["project.read", "programs.write"],
            },
            "page": "<!doctype html><title>print</title>",
        }))
        .unwrap(),
    )
    .unwrap();
    engine
        .plugin_install(&file.to_string_lossy(), manual())
        .unwrap();

    let plain = engine.gscript_validate(source);
    assert!(plain.diagnostics.is_empty(), "{:?}", plain.diagnostics);
    let saved: Value = engine
        .plugin_call(
            PRINT,
            "programs.save",
            json!({ "name": "Print", "source": source, "device": robot.config.id }),
            manual(),
        )
        .await
        .unwrap();
    let id = saved["id"].as_str().expect("program id").to_string();
    engine
        .run_program(
            &id,
            RunOptions {
                default_device: None,
                from_line: None,
            },
            manual(),
        )
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
    loop {
        let w = engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == id)
            .expect("worker");
        if !w.state.is_active() && w.finished_at.is_some() {
            assert_eq!(w.state, WorkerState::Completed, "{:?}", w.error);
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the print did not end"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Run {
        engine,
        robot: robot.config.id,
        _dir: dir,
    }
}

fn position(run: &Run) -> Position {
    let robot = run
        .engine
        .get_device(&run.robot)
        .unwrap()
        .state
        .robot
        .unwrap();
    assert_eq!(robot.homed, HomeState::Homed);
    robot.position.unwrap()
}

/// Every layer done, and the tool left above the part, `clearance` over its top.
fn ended(run: &Run, source: &str, top: f64, z_max: f64) {
    let layers = header(source, "Layers");
    assert_eq!(number(&run.engine, "Print_Layer"), Some(layers));
    let p = position(run);
    let want = (header(source, "BedZ") + top + header(source, "Clearance")).min(z_max);
    assert!(near(p.z, want), "{p:?}, want Z {want}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_clay_vase_spirals_up_on_the_simulated_delta_x_s_with_its_auger_on_w() {
    let source = fixture("print-clay-xs.gscript");
    // The owner enables W once, its end stop off; the robot keeps it.
    let run = run("delta-x-s-d400", &source, &["M60 D1 E0"]).await;
    ended(&run, &source, 12.3, -568.0);
    // The auger turned as far as the program says, and nothing pulled it back.
    let e = extruded(&source);
    assert!(e > 20.0, "{e}");
    assert!(near(number(&run.engine, "Print_E0").unwrap(), e));
    let w = position(&run).w.expect("W");
    assert!(near(w, e), "W {w}, want {e}");
    run.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cream_star_is_piped_through_a_valve_on_the_simulated_delta_x_3() {
    let source = fixture("print-cream-x3.gscript");
    assert!(source.contains("\nM03 D0\n") && source.contains("\nM05 D0\n"));
    let run = run("delta-x-3", &source, &[]).await;
    ended(&run, &source, 9.5, -300.0);
    run.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plastic_box_is_printed_by_the_printer_head_of_the_simulated_delta_x_2() {
    let source = fixture("print-pla-x2.gscript");
    let prepare = source.find("M360 E4").unwrap();
    assert!(prepare < source.find("G28").unwrap());
    let run = run("delta-x-2", &source, &[]).await;
    ended(&run, &source, 0.85, -235.0);
    // The filament went in as far as the program says, less the last pull back.
    let e = extruded(&source);
    assert!(near(number(&run.engine, "Print_E0").unwrap(), e));
    let w = position(&run).w.expect("W");
    assert!(
        near(w, e - header(&source, "Retract")),
        "W {w}, want {e} - 1"
    );
    run.engine.shutdown().await;
}
