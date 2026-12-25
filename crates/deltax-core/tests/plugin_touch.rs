//! A touch script end to end: the program Delta X Touch writes for two devices in a jig,
//! on a screen that is a little tilted, saved through the plugin's own call and run on the
//! simulated Delta X 3.
//!
//! `fixtures/plugins/touch-script.gscript` is that program; the plugin's tests keep it
//! equal to what it writes (`plugins/touch/src/touch.test.ts`).

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Simulated time runs this much faster than real time.
const FAST: f64 = 40.0;
const TOUCH: &str = "com.deltaxrobot.touch";

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

fn fixture() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/plugins/touch-script.gscript"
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delta_x_touch_runs_its_script_on_two_devices_of_the_simulated_robot() {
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

    let file = dir.path().join("touch.dxplugin");
    std::fs::write(
        &file,
        serde_json::to_vec(&json!({
            "format": PLUGIN_FILE_FORMAT,
            "manifest": {
                "id": TOUCH,
                "version": "0.1.0",
                "sdk": PLUGIN_SDK,
                "name": { "en": "Delta X Touch" },
                "description": { "en": "Touches." },
                "author": "Delta X",
                "namespace": "Touch",
                "permissions": ["project.read", "points.write", "programs.write"],
            },
            "page": "<!doctype html><title>touch</title>",
        }))
        .unwrap(),
    )
    .unwrap();
    engine
        .plugin_install(&file.to_string_lossy(), manual())
        .unwrap();

    // What it writes, with counters where the pen goes down: how often, how low, and how
    // far to the right (the second device is 80 mm that way).
    let written = fixture();
    assert!(written.contains("#Touch_TrayCols = 2"));
    let down = "FUNCTION Down()\n    G01 Z[#Touch_TZ - #Touch_Press] F[#Touch_TouchSpeed]\n";
    assert!(written.contains(down));
    let source = written
        .replacen(
            "\nassert(#Checked",
            "\n#Downs = 0\n#Lowest = 0\n#Rightmost = 0\nassert(#Checked",
            1,
        )
        .replacen(
            down,
            &format!(
                "{down}    #Downs = #Downs + 1\n    #Lowest = #min(#Lowest, #robot0.Z)\n    \
                 #Rightmost = #max(#Rightmost, #robot0.X)\n"
            ),
            1,
        );

    let saved: Value = engine
        .plugin_call(
            TOUCH,
            "programs.save",
            json!({ "name": "Touch script", "source": source, "device": robot.config.id }),
            manual(),
        )
        .await
        .unwrap();
    let id = saved["id"].as_str().expect("program id").to_string();
    let stored = engine.get_program(&id).unwrap();
    assert!(stored
        .source
        .starts_with("; Made by the plugin com.deltaxrobot.touch."));
    let checked = engine.gscript_validate(&stored.source);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    // The program as the plugin wrote it passes the same check.
    let plain = engine.gscript_validate(&written);
    assert!(plain.diagnostics.is_empty(), "{:?}", plain.diagnostics);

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
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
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
            "the script did not end"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // One run touches 12 times (a tap, a double tap, a long press, a swipe, a drag, four
    // keys, a tap twice), on each of the two devices.
    assert_eq!(number(&engine, "Downs"), Some(24.0));
    // The lowest touch is the key `a` of the first device, pixel (113, 1860): the screen
    // there is at -400 + 113/1080 - 1860/2400 = -400.67, and the pen pushes 0.3 mm in.
    let lowest = number(&engine, "Lowest").unwrap();
    assert!(near(lowest, -400.97), "{lowest}");
    // The farthest right the pen goes down is the key `i` of the second device, pixel
    // (807, 1700), 80 mm to the right of the first device's.
    let rightmost = number(&engine, "Rightmost").unwrap();
    assert!(
        near(rightmost, -35.0 + 70.0 * 807.0 / 1080.0 + 80.0),
        "{rightmost}"
    );
    // It ends above the last touch, pixel (100, 100) of the second device, at the travel height.
    let end = engine
        .get_device(&robot.config.id)
        .unwrap()
        .state
        .robot
        .unwrap();
    let p = end.position.unwrap();
    assert!(
        near(p.x, -35.0 + 70.0 * 100.0 / 1080.0 + 80.0)
            && near(p.y, 75.0 - 150.0 * 100.0 / 2400.0)
            && near(p.z, -373.5),
        "{p:?}"
    );
    assert_eq!(end.homed, HomeState::Homed);
    engine.shutdown().await;
}
