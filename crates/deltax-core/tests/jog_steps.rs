//! Step jogs pressed faster than the robot moves, on the Delta X 2 simulator.
//!
//! A step is `G91`, the move, `G90`. It used to be worked out from the state the robot was
//! in when the button was pressed: a press that came while the step before was moving saw
//! a robot in relative mode, left out its `G91 … G90`, and ran after the `G90` as an
//! absolute move (`G01 X10` went *to* X 10, often backwards). Five presses of +10 mm ended
//! at X 10, 30 or 40 instead of 20, depending on the pace.

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct KeepSims(Mutex<Vec<Simulator>>);

#[async_trait]
impl LinkOpener for KeepSims {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        let LinkConfig::Simulated { model } = config else {
            return Err(Error::unsupported("only simulators here"));
        };
        let sim = Simulator::spawn(model, SimOptions::default())?;
        let link = sim.connect();
        self.0.lock().unwrap().push(sim);
        Ok(link)
    }
}

/// A homed Delta X 2 at X −30 Y 0 Z −280, where X can go both ways.
async fn robot() -> (tempfile::TempDir, Arc<Engine>, Simulator, String) {
    let dir = tempfile::tempdir().unwrap();
    let sims = Arc::new(KeepSims(Mutex::new(Vec::new())));
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        sims.clone(),
    )
    .await
    .unwrap();
    let robot = engine
        .start_demo(Some("delta-x-2".into()), CommandOrigin::Manual)
        .await
        .unwrap();
    let id = robot.config.id.clone();
    for line in ["G28", "G01 Z-280 F100", "G01 X-30 Y0"] {
        engine
            .send_command_wait(&id, line, CommandOrigin::Manual, None)
            .await
            .unwrap();
    }
    let sim = sims.0.lock().unwrap()[0].clone();
    (dir, engine, sim, id)
}

fn x_of(sim: &Simulator) -> f64 {
    sim.snapshot()["position"]["x"].as_f64().unwrap()
}

/// Press +X 10 mm `presses` times, `gap_ms` apart, without waiting for the robot.
fn press(
    engine: &Arc<Engine>,
    id: &str,
    presses: usize,
    gap_ms: u64,
) -> tokio::task::JoinHandle<Vec<Result<ActionOutcome>>> {
    let (engine, id) = (engine.clone(), id.to_string());
    tokio::spawn(async move {
        let mut tasks = Vec::new();
        for _ in 0..presses {
            let (engine, id) = (engine.clone(), id.clone());
            tasks.push(tokio::spawn(async move {
                let step = DeviceAction::Jog {
                    axis: Axis::X,
                    distance: 10.0,
                    feed: None,
                };
                engine.device_action(&id, step, CommandOrigin::Manual).await
            }));
            tokio::time::sleep(Duration::from_millis(gap_ms)).await;
        }
        let mut results = Vec::new();
        for task in tasks {
            results.push(task.await.unwrap());
        }
        results
    })
}

#[tokio::test(start_paused = true)]
async fn quick_steps_each_go_one_step_further() {
    for gap_ms in [0, 5, 10, 20, 30, 50, 80, 120, 200, 400] {
        let (_dir, engine, sim, id) = robot().await;
        let results = press(&engine, &id, 5, gap_ms).await.unwrap();
        for result in results {
            let lines: Vec<String> = result
                .unwrap_or_else(|e| panic!("gap {gap_ms} ms: a step failed: {e:?}"))
                .commands
                .into_iter()
                .map(|c| c.text)
                .collect();
            // Every step is relative, whatever the pace of the presses.
            assert_eq!(lines.first().map(String::as_str), Some("G91"), "{lines:?}");
            assert_eq!(lines.last().map(String::as_str), Some("G90"), "{lines:?}");
            assert!(lines.contains(&"G01 X10 F100".to_string()), "{lines:?}");
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        let x = x_of(&sim);
        assert!(
            (x - 20.0).abs() < 0.01,
            "gap {gap_ms} ms: five steps of +10 from X -30 ended at X {x}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn steps_still_waiting_do_not_run_after_a_stop() {
    let (_dir, engine, sim, id) = robot().await;
    let presses = press(&engine, &id, 5, 0);
    // The first step is moving, the others wait for their turn.
    tokio::time::sleep(Duration::from_millis(60)).await;
    engine
        .stop_device(&id, CommandOrigin::Manual)
        .await
        .unwrap();
    let stopped_at = x_of(&sim);
    let results = presses.await.unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        (x_of(&sim) - stopped_at).abs() < 0.01,
        "the robot moved after the stop: X {stopped_at} then {}",
        x_of(&sim)
    );
    assert!(
        stopped_at < -20.0 + 0.01,
        "at most one step ran: X {stopped_at}"
    );
    // The steps that were waiting are refused, none ran.
    for result in &results[1..] {
        assert!(result.is_err(), "{result:?}");
    }
}
