//! A plugin's drawing end to end: the program Delta X Art writes for two pens on a tilted
//! sheet, saved through the plugin's own call and run on the simulated Delta X 3.
//!
//! `fixtures/plugins/art-two-pens.gscript` is the app's drawing program for an Art pattern;
//! the UI's tests keep it equal to what it writes (`src/features/plugins/bridge.test.ts`).

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Simulated time runs this much faster than real time.
const FAST: f64 = 40.0;
const ART: &str = "com.deltaxrobot.art";

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

fn fixture() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/plugins/art-two-pens.gscript"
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

/// The heights the program puts the pen down at: `#DrawZ` plus each point's tilt.
fn pen_downs(source: &str) -> Vec<f64> {
    let draw_z: f64 = source
        .lines()
        .find_map(|l| l.strip_prefix("#Draw_DrawZ = "))
        .and_then(|rest| rest.split_whitespace().next())
        .expect("#DrawZ")
        .parse()
        .expect("a number");
    source
        .lines()
        .filter_map(|l| {
            l.strip_prefix("G01 Z[#Draw_DrawZ")?
                .strip_suffix("] F[#Draw_DrawF]")
        })
        .map(|rest| {
            let rest = rest.replace(' ', "");
            if rest.is_empty() {
                draw_z
            } else {
                draw_z + rest.parse::<f64>().expect("a tilt")
            }
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delta_x_art_draws_two_pens_on_the_simulated_robot() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        Arc::new(FastSims(Mutex::new(Vec::new()))),
    )
    .await
    .unwrap();
    let robot = engine.start_demo(None, manual()).await.unwrap();
    // The program was written for this robot: it runs unchecked only on a simulated one.
    assert_eq!(robot.config.id, "robot0");

    let file = dir.path().join("art.dxplugin");
    std::fs::write(
        &file,
        serde_json::to_vec(&json!({
            "format": PLUGIN_FILE_FORMAT,
            "manifest": {
                "id": ART,
                "version": "0.1.0",
                "sdk": PLUGIN_SDK,
                "name": { "en": "Delta X Art" },
                "description": { "en": "Draws." },
                "author": "Delta X",
                "namespace": "Art",
                "permissions": ["project.read", "programs.write"],
            },
            "page": "<!doctype html><title>art</title>",
        }))
        .unwrap(),
    )
    .unwrap();
    engine
        .plugin_install(&file.to_string_lossy(), manual())
        .unwrap();

    // What it writes, with two counters where the pen goes down.
    let written = fixture();
    let downs = pen_downs(&written);
    assert_eq!(downs.len(), 48);
    let lowest = downs.iter().copied().fold(f64::INFINITY, f64::min);
    let source = written
        .replacen("\nassert(", "\n#Downs = 0\n#Lowest = 0\nassert(", 1)
        .lines()
        .flat_map(|l| {
            let mut out = vec![l.to_string()];
            if l.ends_with("F[#Draw_DrawF]") {
                out.push("#Downs = #Downs + 1".into());
                out.push("#Lowest = #min(#Lowest, #robot0.Z)".into());
            }
            out
        })
        .collect::<Vec<_>>()
        .join("\n");

    let saved: Value = engine
        .plugin_call(
            ART,
            "programs.save",
            json!({ "name": "Art", "source": source, "device": robot.config.id }),
            manual(),
        )
        .await
        .unwrap();
    let id = saved["id"].as_str().expect("program id").to_string();
    let stored = engine.get_program(&id).unwrap();
    assert!(stored
        .source
        .starts_with("; Made by the plugin com.deltaxrobot.art."));
    let checked = engine.gscript_validate(&stored.source);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);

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
    let worker = || {
        engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == id)
            .expect("worker")
    };

    // The first pen draws, then the robot waits over the near left corner of the sheet.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while number(&engine, "Draw_PenReady") != Some(0.0) {
        assert!(worker().state.is_active(), "{:?}", worker().error);
        assert!(tokio::time::Instant::now() < deadline, "no pen change");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(worker().state.is_active(), "it waits for the pen");
    let first = number(&engine, "Downs").unwrap();
    assert!(first > 0.0 && first < 48.0, "{first}");
    let at = engine
        .get_device(&robot.config.id)
        .unwrap()
        .state
        .robot
        .unwrap();
    let p = at.position.unwrap();
    assert!(
        near(p.x, -40.0) && near(p.y, -30.0) && near(p.z, -391.0),
        "{p:?}"
    );
    assert_eq!(at.homed, HomeState::Homed);

    // The person puts in the second pen and says so.
    engine
        .set_var("Draw_PenReady", VarValue::Number(1.0), false, manual())
        .unwrap();
    loop {
        let w = worker();
        if !w.state.is_active() && w.finished_at.is_some() {
            assert_eq!(w.state, WorkerState::Completed, "{:?}", w.error);
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the drawing did not end"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(number(&engine, "Downs"), Some(48.0));
    // The pen went down to the sheet, where the sheet is lowest, and no further.
    let reached = number(&engine, "Lowest").unwrap();
    assert!(near(reached, lowest), "{reached} against {lowest}");
    let end = engine
        .get_device(&robot.config.id)
        .unwrap()
        .state
        .robot
        .unwrap()
        .position
        .unwrap();
    assert!(near(end.z, -391.0), "{end:?}");
    engine.shutdown().await;
}
