//! Follow (the robot after the mouse) on the Delta X 2 and Delta X 3 simulators: the robot
//! keeps up with a dragged target at an even speed, without speed steps, stops on the
//! target, stops soon when the pulses stop, and its working motion values are put back.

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

/// A height both robots reach across their whole radius.
const Z: f64 = -400.0;

/// A homed robot at rest at X −60 Y 0 Z −400 that has run one move at 100 mm/s. A Delta X 2
/// has its start speed set to 30 mm/s, so the app knows it.
async fn robot(model: &str) -> (tempfile::TempDir, Arc<Engine>, Simulator, String) {
    robot_with(model, true).await
}

async fn robot_with(
    model: &str,
    known_edge: bool,
) -> (tempfile::TempDir, Arc<Engine>, Simulator, String) {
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
        .start_demo(Some(model.into()), CommandOrigin::Manual)
        .await
        .unwrap();
    let id = robot.config.id.clone();
    engine
        .device_action(&id, DeviceAction::Home, CommandOrigin::Manual)
        .await
        .unwrap();
    let mut lines = vec![format!("G01 Z{Z} F100"), "G01 X-60 Y0".to_string()];
    if model == "delta-x-2" && known_edge {
        lines.push("M205 S30".into());
    }
    for line in lines {
        engine
            .send_command_wait(&id, &line, CommandOrigin::Manual, None)
            .await
            .unwrap();
    }
    let sim = sims.0.lock().unwrap()[0].clone();
    tokio::time::sleep(Duration::from_secs(1)).await;
    (dir, engine, sim, id)
}

fn xyz(sim: &Simulator) -> [f64; 3] {
    let p = &sim.snapshot()["position"];
    [
        p["x"].as_f64().unwrap(),
        p["y"].as_f64().unwrap(),
        p["z"].as_f64().unwrap(),
    ]
}

fn sim_motion(sim: &Simulator) -> (f64, f64) {
    let m = &sim.snapshot()["motion"];
    (m["f"].as_f64().unwrap(), m["s"].as_f64().unwrap())
}

fn commands(sim: &Simulator) -> u64 {
    sim.snapshot()["robot"]["commandsExecuted"]
        .as_u64()
        .unwrap()
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn target(x: f64, y: f64) -> FollowTarget {
    FollowTarget {
        x,
        y,
        z: Z,
        turn: None,
    }
}

/// Speeds (mm/s) over successive 50 ms windows of positions sampled every 10 ms.
fn speeds(samples: &[[f64; 3]]) -> Vec<f64> {
    samples
        .chunks(5)
        .zip(samples.chunks(5).skip(1))
        .map(|(a, b)| dist(a[0], b[0]) / 0.05)
        .collect()
}

/// The mouse drags the target from X −60 to X 60 at 60 mm/s (targets 50 times a second),
/// waits, and lets go.
#[tokio::test(start_paused = true)]
async fn the_robot_follows_a_dragged_target_evenly_and_stops_on_it() {
    for model in ["delta-x-2", "delta-x-3"] {
        let (_dir, engine, sim, id) = robot(model).await;
        sim.inject(Fault::DelayReplies { ms: 5 });
        let before = sim_motion(&sim);
        let c0 = commands(&sim);
        let lease = engine
            .follow_start(
                FollowRequest {
                    device: id.clone(),
                    feed: Some(100.0),
                },
                CommandOrigin::Manual,
            )
            .await
            .unwrap();
        let mut samples = Vec::new();
        let mut lag: f64 = 0.0;
        // 2 s of drag, then 1 s still (the same target, as the app pulses).
        for tick in 0..300 {
            let t = f64::from(tick) * 0.01;
            let x = (-60.0 + 60.0 * t).min(60.0);
            if tick % 2 == 0 {
                engine.follow_target(lease.id, target(x, 0.0)).unwrap();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
            let at = xyz(&sim);
            if (0.5..2.0).contains(&t) {
                lag = lag.max(x - at[0]);
            }
            samples.push(at);
        }
        let on_target = xyz(&sim);
        engine.follow_stop(lease.id).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let rest = xyz(&sim);
        let v = speeds(&samples);
        // While the drag runs (0.5 s … 2 s) the robot moves at the drag's speed: no dips.
        let steady = &v[10..38];
        let slowest = steady.iter().cloned().fold(f64::MAX, f64::min);
        let fastest = steady.iter().cloned().fold(0.0, f64::max);
        // From one 50 ms window to the next the speed changes by at most a·Δt-ish.
        let step = v
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f64::max);
        let used = commands(&sim) - c0;
        println!(
            "{model}: steady {slowest:.1}…{fastest:.1} mm/s, largest speed step {step:.1} mm/s per 50 ms, lag {lag:.1} mm, at {:.2} → rest {:.2}, {used} commands",
            on_target[0], rest[0]
        );
        assert!(
            slowest > 50.0 && fastest < 72.0,
            "{slowest:.1}…{fastest:.1}"
        );
        assert!(step < 35.0, "speed step {step:.1} mm/s");
        assert!(lag < 15.0, "{lag:.1} mm behind");
        assert!(dist(on_target, [60.0, 0.0, Z]) < 0.01, "{on_target:?}");
        assert!(dist(rest, on_target) < 0.01, "moved after release");
        // About 10 segments a second, one line each, plus the setup and the restore.
        assert!(used <= 30 + 6, "{used} commands");
        // The working speed (and the X2's start speed) are back.
        assert_eq!(sim_motion(&sim), before, "motion values restored");
        let info = engine
            .list_devices()
            .into_iter()
            .find(|d| d.config.id == id)
            .unwrap();
        assert_eq!(info.state.robot.unwrap().motion.feed, Some(100.0));
    }
}

/// Let go while moving fast: the robot brakes gently (no stop from full speed) and comes to
/// rest within a short distance.
#[tokio::test(start_paused = true)]
async fn letting_go_brakes_gently() {
    let (_dir, engine, sim, id) = robot("delta-x-3").await;
    let lease = engine
        .follow_start(
            FollowRequest {
                device: id.clone(),
                feed: Some(100.0),
            },
            CommandOrigin::Manual,
        )
        .await
        .unwrap();
    let mut samples = Vec::new();
    for tick in 0..80 {
        if tick % 2 == 0 {
            engine.follow_target(lease.id, target(150.0, 0.0)).unwrap();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        samples.push(xyz(&sim));
    }
    let released = xyz(&sim);
    let stop = {
        let engine = engine.clone();
        tokio::spawn(async move { engine.follow_stop(lease.id).await })
    };
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        samples.push(xyz(&sim));
    }
    stop.await.unwrap().unwrap();
    let v = speeds(&samples);
    let step = v
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f64::max);
    let rest = xyz(&sim);
    println!(
        "released at {:.1} mm/s, ran {:.1} mm, largest step {step:.1}",
        v[15],
        rest[0] - released[0]
    );
    assert!(v[15] > 90.0, "was at full speed");
    // v²/2a = 12.5 mm, plus the segment on the wire.
    assert!(rest[0] - released[0] < 25.0);
    assert!(step < 35.0, "speed step {step:.1}");
}

/// The app stops pulsing (a frozen window): the robot stops within a segment of the
/// heartbeat, and the lease is gone.
#[tokio::test(start_paused = true)]
async fn the_follow_stops_when_the_targets_stop() {
    let (_dir, engine, sim, id) = robot("delta-x-2").await;
    let lease = engine
        .follow_start(
            FollowRequest {
                device: id.clone(),
                feed: Some(50.0),
            },
            CommandOrigin::Manual,
        )
        .await
        .unwrap();
    engine.follow_target(lease.id, target(150.0, 0.0)).unwrap();
    tokio::time::sleep(Duration::from_millis(450)).await;
    let at_deadline = xyz(&sim);
    tokio::time::sleep(Duration::from_millis(1_000)).await;
    let rest = xyz(&sim);
    println!(
        "ran {:.1} mm after the last pulse was due",
        rest[0] - at_deadline[0]
    );
    assert!(rest[0] < 100.0, "it did not run to the target");
    assert!(rest[0] - at_deadline[0] < 8.0);
    assert_eq!(
        engine
            .follow_target(lease.id, target(0.0, 0.0))
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    // Targets beyond the reach are pulled in instead of refused (at this height the arms
    // reach less than the 160 mm radius).
    let lease = engine
        .follow_start(
            FollowRequest {
                device: id.clone(),
                feed: Some(100.0),
            },
            CommandOrigin::Manual,
        )
        .await
        .unwrap();
    for _ in 0..150 {
        engine.follow_target(lease.id, target(400.0, 0.0)).unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    engine.follow_stop(lease.id).await.unwrap();
    let edge = xyz(&sim);
    println!("stopped at the edge of the reach: X {:.2}", edge[0]);
    assert!(edge[0] > 140.0 && edge[0] <= 160.0, "{edge:?}");
    // One step farther out is refused: it is the edge.
    let err = engine
        .send_command_wait(
            &id,
            &format!("G01 X{:.2}", edge[0] + 1.0),
            CommandOrigin::Manual,
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::OutOfWorkspace);
}

/// A Delta X 2 runs a follow at its top speed as start speed (no slowing at every joint),
/// and gets its own back afterwards: the one it had, or when the app did not know it, the
/// one a typed move would use (the cautious 20 mm/s), never the follow's high value.
#[tokio::test(start_paused = true)]
async fn the_x2_start_speed_is_raised_for_the_run_and_put_back() {
    for known in [true, false] {
        let (_dir, engine, sim, id) = robot_with("delta-x-2", known).await;
        let lease = engine
            .follow_start(
                FollowRequest {
                    device: id.clone(),
                    feed: Some(80.0),
                },
                CommandOrigin::Manual,
            )
            .await
            .unwrap();
        for _ in 0..50 {
            engine.follow_target(lease.id, target(0.0, 0.0)).unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(
            sim_motion(&sim).1,
            80.0,
            "the follow runs on at its top speed"
        );
        engine.follow_stop(lease.id).await.unwrap();
        let expected = if known { 30.0 } else { 20.0 };
        assert_eq!(
            sim_motion(&sim).1,
            expected,
            "start speed back (known: {known})"
        );
    }
}
