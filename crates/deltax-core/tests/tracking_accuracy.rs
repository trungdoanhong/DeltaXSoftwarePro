//! Conveyor tracking, measured: a robot simulator draws a shape on an object that a belt
//! carries, and every millisecond the tool position is turned into object coordinates and
//! compared with the shape. The device manager, the robot protocol and the simulator are
//! the real ones; time is tokio's paused clock, which the simulator runs on too.

use async_trait::async_trait;
use deltax_contract::*;
use deltax_device::DeviceManager;
use deltax_protocol::ProfileRegistry;
use deltax_sim::{SimOptions, Simulator};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;

/// Largest distance from the shape the tool may have, in object coordinates, mm.
const TOLERANCE_MM: f64 = 0.3;

struct SimLinks(Simulator);

#[async_trait]
impl LinkOpener for SimLinks {
    async fn open(&self, _config: &LinkConfig) -> Result<OpenLink> {
        Ok(self.0.connect())
    }
}

struct Cell {
    manager: Arc<DeviceManager>,
    sim: Simulator,
    id: String,
}

async fn cell(model: &str) -> Cell {
    let sim = Simulator::spawn(model, SimOptions::default()).expect("simulator starts");
    let manager = DeviceManager::new(
        Bus::new(),
        Arc::new(SimLinks(sim.clone())),
        Arc::new(ProfileRegistry::builtin()),
    );
    let info = manager
        .add(NewDevice {
            name: None,
            kind: DeviceKind::Robot,
            profile: model.to_string(),
            link: LinkConfig::Simulated {
                model: model.to_string(),
            },
        })
        .expect("device added");
    let id = info.config.id.clone();
    manager.connect(&id).await.expect("connects");
    manager
        .act(&id, DeviceAction::Home, CommandOrigin::Manual)
        .await
        .expect("homes");
    Cell { manager, sim, id }
}

impl Cell {
    async fn send(&self, line: &str) {
        self.manager
            .execute(CommandRequest {
                device: self.id.clone(),
                text: line.to_string(),
                origin: CommandOrigin::Manual,
                timeout_ms: None,
            })
            .await
            .unwrap_or_else(|e| panic!("{line}: {e:?}"));
    }

    fn tool(&self) -> ([f64; 3], bool) {
        let snap = self.sim.snapshot();
        let p = &snap["position"];
        let at = |k: &str| p[k].as_f64().expect("position");
        (
            [at("x"), at("y"), at("z")],
            snap["moving"].as_bool().unwrap_or(false),
        )
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// Distance from `p` to the polyline through `points`.
fn distance_to(points: &[[f64; 3]], p: [f64; 3]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let ab = sub(b, a);
            let t = (dot(sub(p, a), ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
            length(sub(
                p,
                [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t],
            ))
        })
        .fold(f64::INFINITY, f64::min)
}

/// Points on an arc from `from` around `center` to `to`, turning counter-clockwise or not.
fn arc(from: [f64; 3], center: [f64; 2], to: [f64; 3], ccw: bool) -> Vec<[f64; 3]> {
    use std::f64::consts::TAU;
    let r = (from[0] - center[0]).hypot(from[1] - center[1]);
    let a0 = (from[1] - center[1]).atan2(from[0] - center[0]);
    let a1 = (to[1] - center[1]).atan2(to[0] - center[0]);
    let turn = if ccw {
        (a1 - a0).rem_euclid(TAU)
    } else {
        -(a0 - a1).rem_euclid(TAU)
    };
    (0..=720)
        .map(|k| {
            let a = a0 + turn * k as f64 / 720.0;
            [center[0] + r * a.cos(), center[1] + r * a.sin(), from[2]]
        })
        .collect()
}

struct Measured {
    worst: f64,
    samples: usize,
}

/// Draw on an object the belt carries at `belt` mm/s and measure how far the tool strays
/// from the shape, seen from the object.
async fn draw_on_belt(model: &str, z: f64, g2_ccw: bool, belt: [f64; 3]) -> Measured {
    let cell = cell(model).await;
    let samples = Arc::new(Mutex::new(Vec::<(Instant, [f64; 3], bool)>::new()));
    let done = Arc::new(AtomicBool::new(false));
    let sampler = {
        let (samples, done, sim) = (samples.clone(), done.clone(), cell.sim.clone());
        tokio::spawn(async move {
            while !done.load(Ordering::Relaxed) {
                let snap = sim.snapshot();
                let p = &snap["position"];
                let at = |k: &str| p[k].as_f64().unwrap_or(f64::NAN);
                let moving = snap["moving"].as_bool().unwrap_or(false);
                samples
                    .lock()
                    .push((Instant::now(), [at("x"), at("y"), at("z")], moving));
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    };

    let anchor = Instant::now();
    cell.send(&format!("SYNC ({}, {}, {})", belt[0], belt[1], belt[2]))
        .await;
    let start = [-60.0, -20.0, z];
    cell.send(&format!("G01 X-60 Y-20 Z{z} F80")).await;
    cell.send("G01 X-30 Y-20").await;
    cell.send("G01 X-30 Y10").await;
    cell.send("G04 P150").await;
    cell.send("G02 X-10 Y10 I10 J0").await;
    cell.send("G01 X-10 Y-20").await;
    cell.send("G01 X-40 Y-35 F120").await;
    let sent = Instant::now();
    // Until the last move is over.
    loop {
        tokio::time::sleep(Duration::from_millis(5)).await;
        if !cell.tool().1 {
            break;
        }
    }
    let end = Instant::now();
    cell.send("SYNC OFF").await;
    done.store(true, Ordering::Relaxed);
    sampler.await.expect("sampler");
    assert!(end > sent);

    let mut shape = vec![start, [-30.0, -20.0, z], [-30.0, 10.0, z]];
    shape.extend(arc(
        [-30.0, 10.0, z],
        [-20.0, 10.0],
        [-10.0, 10.0, z],
        g2_ccw,
    ));
    shape.extend([[-10.0, -20.0, z], [-40.0, -35.0, z]]);
    let on_object = |t: Instant, p: [f64; 3]| {
        let s = (t - anchor).as_secs_f64();
        [p[0] - belt[0] * s, p[1] - belt[1] * s, p[2] - belt[2] * s]
    };

    let samples = samples.lock().clone();
    // The moment the last move ended (the loop above only looks every 5 ms): after that
    // the robot stands still while the object rides on.
    let end = samples
        .iter()
        .rev()
        .find(|(t, _, moving)| *moving && *t <= end)
        .map_or(end, |(t, _, _)| *t);
    if let Ok(dir) = std::env::var("TRACKING_DUMP") {
        let log = cell.manager.log_query(&LogQuery {
            device: Some(cell.id.clone()),
            after_seq: None,
            before_seq: None,
            limit: 5000,
            contains: None,
        });
        let mut text = String::new();
        for line in &log.lines {
            text.push_str(&format!("{line:?}\n"));
        }
        text.push_str("\n t_ms   world_x world_y world_z  obj_x obj_y obj_z  moving  dist\n");
        for (t, p, moving) in &samples {
            let o = on_object(*t, *p);
            text.push_str(&format!(
                "{:7.1} {:8.3} {:8.3} {:8.3} {:8.3} {:8.3} {:8.3} {} {:.3}\n",
                (*t - anchor).as_secs_f64() * 1000.0,
                p[0],
                p[1],
                p[2],
                o[0],
                o[1],
                o[2],
                moving,
                distance_to(&shape, o)
            ));
        }
        std::fs::write(format!("{dir}/{model}.txt"), text).expect("dump");
    }
    // From the moment the tool reaches the start of the shape until the robot stops.
    let first = samples
        .iter()
        .position(|(t, p, _)| length(sub(on_object(*t, *p), start)) < 0.1)
        .expect("the tool reaches the start of the shape");
    let mut worst: f64 = 0.0;
    let mut counted = 0;
    for (t, p, _) in &samples[first..] {
        if *t > end {
            break;
        }
        let d = distance_to(&shape, on_object(*t, *p));
        worst = worst.max(d);
        counted += 1;
    }
    let last = samples
        .iter()
        .rev()
        .find(|(t, _, _)| *t <= end)
        .expect("samples");
    let finish = length(sub(on_object(last.0, last.1), [-40.0, -35.0, z]));
    assert!(
        finish < TOLERANCE_MM,
        "{model}: ends {finish:.3} mm from the end"
    );
    assert!(counted > 1000, "{model}: only {counted} samples");
    Measured {
        worst,
        samples: counted,
    }
}

#[tokio::test(start_paused = true)]
async fn delta_x2_draws_on_a_moving_object() {
    // Delta X 2: G2 clockwise, as its site says (the simulator does the same).
    let m = draw_on_belt("delta-x-2", -280.0, false, [40.0, 0.0, 0.0]).await;
    println!(
        "delta-x-2: worst {:.3} mm over {} samples",
        m.worst, m.samples
    );
    assert!(m.worst < TOLERANCE_MM, "worst {:.3} mm", m.worst);
}

#[tokio::test(start_paused = true)]
async fn delta_x3_draws_on_a_moving_object() {
    // Delta X 3: G2 counter-clockwise.
    let m = draw_on_belt("delta-x-3", -350.0, true, [40.0, 15.0, 0.0]).await;
    println!(
        "delta-x-3: worst {:.3} mm over {} samples",
        m.worst, m.samples
    );
    assert!(m.worst < TOLERANCE_MM, "worst {:.3} mm", m.worst);
}
