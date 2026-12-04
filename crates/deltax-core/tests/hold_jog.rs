//! Hold-to-jog on the Delta X 2 simulator: the robot moves gently and evenly while the
//! button is held, and stops right after it is released.

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{Fault, SimOptions, Simulator};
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

/// A homed Delta X 2 at rest at X −60 Y 0 Z −280 that has run one move at 100 mm/s, so
/// its working speed is known to be 100.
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
    for line in ["G28", "G01 Z-280 F100", "G01 X-60 Y0"] {
        engine
            .send_command_wait(&id, line, CommandOrigin::Manual, None)
            .await
            .unwrap();
    }
    let sim = sims.0.lock().unwrap()[0].clone();
    // The last move is answered before the robot has come to rest.
    tokio::time::sleep(Duration::from_secs(1)).await;
    (dir, engine, sim, id)
}

fn x_of(sim: &Simulator) -> f64 {
    sim.snapshot()["position"]["x"].as_f64().unwrap()
}

fn commands(sim: &Simulator) -> u64 {
    sim.snapshot()["robot"]["commandsExecuted"]
        .as_u64()
        .unwrap()
}

struct Held {
    /// Mean speed over the last second of the hold (mm/s).
    speed: f64,
    /// Slowest speed over any 100 ms of that second (mm/s): how even the motion is.
    slowest: f64,
    /// How far the robot went after the button was let go (mm).
    after_release: f64,
    /// Commands the robot executed during the hold.
    commands: u64,
    /// Travelled during the hold (mm).
    travelled: f64,
}

/// Hold +X for `hold_ms` at `feed`, pulsing every 150 ms as the app does, then release.
async fn hold(engine: &Arc<Engine>, sim: &Simulator, id: &str, feed: f64, hold_ms: u64) -> Held {
    let x0 = x_of(sim);
    let c0 = commands(sim);
    let lease = engine
        .jog_start(
            JogHoldRequest {
                device: id.to_string(),
                axis: Axis::X,
                direction: 1,
                feed: Some(feed),
            },
            CommandOrigin::Manual,
        )
        .await
        .unwrap();
    let mut samples = Vec::new();
    let mut t = 0;
    while t < hold_ms {
        tokio::time::sleep(Duration::from_millis(10)).await;
        t += 10;
        samples.push(x_of(sim));
        if t % 150 == 0 {
            engine.jog_pulse(lease.id).unwrap();
        }
    }
    let released_at = x_of(sim);
    engine.jog_stop(lease.id).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let last_second = &samples[samples.len() - 100..];
    let speed = (last_second[99] - last_second[0]) / 0.99;
    let slowest = last_second
        .windows(11)
        .map(|w| (w[10] - w[0]) / 0.1)
        .fold(f64::MAX, f64::min);
    Held {
        speed,
        slowest,
        after_release: x_of(sim) - released_at,
        commands: commands(sim) - c0,
        travelled: released_at - x0,
    }
}

fn working_feed(engine: &Engine, id: &str) -> Option<f64> {
    let info = engine
        .list_devices()
        .into_iter()
        .find(|d| d.config.id == id)
        .unwrap();
    info.state.robot.and_then(|r| r.motion.feed)
}

/// At the hold speed (20 mm/s), with replies 10 ms late as over a USB serial link: the
/// robot keeps an even speed, gets about one line per segment, stops within a segment of
/// the release, and its working speed is the one it had before the hold.
#[tokio::test(start_paused = true)]
async fn a_hold_moves_evenly_and_stops_soon() {
    for delay in [0, 10] {
        let (_dir, engine, sim, id) = robot().await;
        assert_eq!(working_feed(&engine, &id), Some(100.0));
        sim.inject(Fault::DelayReplies { ms: delay });
        let h = hold(&engine, &sim, &id, 20.0, 2_000).await;
        println!(
            "replies +{delay} ms: {:.1} mm/s, slowest 100 ms {:.1} mm/s, {:.1} mm after release, {} commands for {:.1} mm",
            h.speed, h.slowest, h.after_release, h.commands, h.travelled
        );
        assert!((h.speed - 20.0).abs() < 1.0, "speed {:.2}", h.speed);
        assert!(h.slowest > 18.0, "slowest 100 ms {:.2} mm/s", h.slowest);
        // The segment on the wire finishes: up to 2 mm, a little more with late replies.
        assert!(
            h.after_release <= 2.5,
            "{:.2} mm after release",
            h.after_release
        );
        // 2 mm segments, one line each, plus the speed put back at the end.
        assert!(
            (h.commands as f64) <= (h.travelled + h.after_release) / 2.0 + 3.0,
            "{} commands for {:.1} mm",
            h.commands,
            h.travelled
        );
        assert_eq!(
            working_feed(&engine, &id),
            Some(100.0),
            "the working speed is back"
        );
        // A line without its own speed runs at the working speed again: about 40 mm back
        // take under 0.7 s at 100 mm/s (at 20 mm/s it would take 2 s).
        let from = x_of(&sim);
        engine
            .send_command_wait(&id, "G01 X-60", CommandOrigin::Manual, None)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert!(
            (x_of(&sim) + 60.0).abs() < 0.01,
            "from X {from:.1}, at X {:.1} after 0.7 s",
            x_of(&sim)
        );
    }
}
