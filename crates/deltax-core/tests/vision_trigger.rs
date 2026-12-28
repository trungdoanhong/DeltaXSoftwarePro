//! Pictures on a trigger, measured on the practice belt at three speeds: a program follows
//! the belt with `captureAndDetect` while the camera takes its pictures when a sensor fires
//! (the practice belt's simulated sensor across the middle of the picture), or every so many
//! millimetres of belt travel from the conveyor's encoder. Every part that passes is listed,
//! and listed once: a part is told from the others by where it lies across the belt.
//!
//! The engine, the vision job, the tracking table and the conveyor simulator are the real
//! ones; time is tokio's paused clock, which the simulator and the belt both run on.

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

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

const FOLLOW: &str = r#"#Loops = 0
WHILE #Loops < 1000000
captureAndDetect("Belt practice")
#Loops = #Loops + 1
ENDWHILE
"#;

/// Where part `i` of the practice belt lies across it (robot Y): they come in a round of 8.
fn engine_y(i: u64) -> f64 {
    [-30.0, 25.0, -5.0, 40.0, 10.0, -40.0, 35.0, -20.0][(i % 8) as usize]
}

/// Where the practice belt's sensor is, robot X (the middle of the picture), mm.
const SENSOR_X: f64 = 6.0;

struct Followed {
    /// Every part that passed the sensor while the program followed the belt.
    passed: BTreeSet<u64>,
    /// The numbers (UIDs) the table gave each part.
    listed: BTreeMap<u64, BTreeSet<u64>>,
    /// Pictures taken in.
    pictures: f64,
    /// Belt travel while the program followed it, mm.
    travel: f64,
}

/// Run the belt at `speed` and follow it for `parts` parts with pictures taken `pictures`.
async fn follow(pictures: PictureTrigger, speed: f64, parts: f64) -> Followed {
    let dir = tempfile::tempdir().expect("temp dir");
    let sims = Arc::new(KeepSims(Mutex::new(Vec::new())));
    let engine = Engine::with_links(dir.path().join("data"), dir.path().join("projects"), sims)
        .await
        .expect("engine starts");
    let mut job = engine
        .vision_practice(true, CommandOrigin::Manual)
        .expect("belt practice job");
    let conveyor = engine
        .start_demo(Some("x-conveyor".into()), CommandOrigin::Manual)
        .await
        .expect("conveyor connects");
    for action in [
        DeviceAction::ConveyorSetMode {
            mode: ConveyorMode::Velocity,
        },
        DeviceAction::ConveyorRun { speed },
    ] {
        engine
            .device_action(&conveyor.config.id, action, CommandOrigin::Manual)
            .await
            .expect("the belt runs");
    }
    job.belt = Some(Belt {
        velocity: [30.0, 0.0],
        encoder: Some(conveyor.config.id.clone()),
        encoder_scale: 1.0,
        conveyor: None,
        picture_delay_ms: 0.0,
        pictures,
        width: None,
        drawn: None,
        sensor: None,
    });
    engine
        .vision_save_job(job, CommandOrigin::Manual)
        .expect("job saved");
    // Let the belt come up to speed before the program starts.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let program = engine
        .create_program("Follow", Some(FOLLOW.into()), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: None,
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("program starts");

    let ys = |at: Instant| -> Vec<(u64, f64, f64)> {
        engine
            .practice_belt_parts(at)
            .iter()
            .map(|p| (p.index, p.item.x, p.item.y))
            .collect()
    };
    let started = Instant::now();
    let start_run: Vec<_> = ys(started);
    let until = started + Duration::from_secs_f64(parts * 75.0 / speed);
    let real_deadline = std::time::Instant::now() + Duration::from_secs(90);
    let mut passed = BTreeSet::new();
    let mut listed: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    let mut before: BTreeMap<u64, f64> = start_run.iter().map(|p| (p.0, p.1)).collect();
    while Instant::now() < until {
        assert!(
            std::time::Instant::now() < real_deadline,
            "too slow in real time"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
        let now = ys(Instant::now());
        for &(index, x, _) in &now {
            if before.get(&index).is_some_and(|&b| b < SENSOR_X) && x >= SENSOR_X {
                passed.insert(index);
            }
            before.insert(index, x);
        }
        // Each part on the list, told by where it lies across the belt.
        let Ok(list) = engine.get_var("BeltParts") else {
            continue;
        };
        let VarValue::Map(list) = list.value else {
            continue;
        };
        for (key, row) in &list {
            if key.parse::<usize>().is_err() {
                continue;
            }
            let VarValue::Map(row) = row else { continue };
            let get = |k: &str| row.get(k).and_then(VarValue::as_number).unwrap_or(f64::NAN);
            let (uid, x, y) = (get("UID") as u64, get("X"), get("Y"));
            // A part stays listed a while after it left the picture: where every part is
            // follows from any one on the belt, 75 mm apart.
            let Some(&(i0, x0, _)) = now.first() else {
                continue;
            };
            let index = (0..i0 + 8)
                .find(|&i| {
                    let xi = x0 + (i0 as f64 - i as f64) * 75.0;
                    let yi = engine_y(i);
                    (yi - y).abs() < 2.0 && (xi - x).abs() < 150.0
                })
                .unwrap_or_else(|| {
                    panic!("listed part {uid} at {x:.1}, {y:.1} is on no part of the belt: {now:?}")
                });
            listed.entry(index).or_default().insert(uid);
        }
    }
    let pictures_in = engine
        .get_var("Tracking.0")
        .ok()
        .and_then(|t| match t.value {
            VarValue::Map(m) => m.get("FramesCommitted").and_then(VarValue::as_number),
            _ => None,
        })
        .unwrap_or(f64::NAN);
    engine.stop_all_programs().await;
    let worker = engine
        .list_workers()
        .into_iter()
        .find(|w| w.program == program.id)
        .expect("the program ran");
    assert!(worker.error.is_none(), "{:?}", worker.error);
    engine.shutdown().await;
    let travel = speed * (until - started).as_secs_f64();
    Followed {
        passed,
        listed,
        pictures: pictures_in,
        travel,
    }
}

fn check(name: &str, speed: f64, f: &Followed) {
    println!(
        "{name} at {speed} mm/s: {} parts passed, {} listed, {} pictures over {:.0} mm",
        f.passed.len(),
        f.listed.len(),
        f.pictures,
        f.travel
    );
    assert!(f.passed.len() >= 6, "{name}: too few parts passed");
    for index in &f.passed {
        let uids = f.listed.get(index);
        assert!(
            uids.is_some(),
            "{name} at {speed} mm/s: part {index} passed but was never listed"
        );
        assert_eq!(
            uids.unwrap().len(),
            1,
            "{name} at {speed} mm/s: part {index} was listed as {uids:?}"
        );
    }
    // No number for two parts.
    let mut all: Vec<u64> = f.listed.values().flatten().copied().collect();
    let count = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(
        all.len(),
        count,
        "{name}: one number for two parts {:?}",
        f.listed
    );
}

#[tokio::test(start_paused = true)]
async fn a_sensor_takes_one_picture_of_each_part_and_lists_it_once() {
    let trigger = PictureTrigger::Line {
        line: 0,
        falling: false,
        strobe: Some(1),
    };
    for speed in [20.0, 60.0, 150.0] {
        let f = follow(trigger, speed, 10.0).await;
        check("sensor", speed, &f);
        // One picture each time a part passes the sensor.
        let passed = f.passed.len() as f64;
        assert!(
            (f.pictures - passed).abs() <= 1.0,
            "{} pictures for {passed} parts",
            f.pictures
        );
    }
}

#[tokio::test(start_paused = true)]
async fn pictures_every_so_many_mm_of_belt_list_each_part_once() {
    for speed in [20.0, 60.0, 150.0] {
        let f = follow(PictureTrigger::Travel { mm: 40.0 }, speed, 10.0).await;
        check("every 40 mm", speed, &f);
        // Every 40 mm, and at least once a second on a slow belt.
        let expected = (f.travel / 40.0).max(f.travel / speed);
        assert!(
            (f.pictures - expected).abs() <= expected * 0.1 + 2.0,
            "{} pictures over {:.0} mm",
            f.pictures,
            f.travel
        );
    }
}

/// A picture the encoder cannot place (no report near the moment it was taken: on a real
/// cell, the computer was held up and the reports came in late) is left out and counted, and
/// the program goes on with the next one. Here the camera's delay is set longer than the
/// reports reach back at first, so the first pictures cannot be placed and later ones can.
#[tokio::test(start_paused = true)]
async fn a_picture_the_encoder_cannot_place_is_left_out_and_the_program_goes_on() {
    let dir = tempfile::tempdir().expect("temp dir");
    let sims = Arc::new(KeepSims(Mutex::new(Vec::new())));
    let engine = Engine::with_links(dir.path().join("data"), dir.path().join("projects"), sims)
        .await
        .expect("engine starts");
    let mut job = engine
        .vision_practice(true, CommandOrigin::Manual)
        .expect("belt practice job");
    let conveyor = engine
        .start_demo(Some("x-conveyor".into()), CommandOrigin::Manual)
        .await
        .expect("conveyor connects");
    for action in [
        DeviceAction::ConveyorSetMode {
            mode: ConveyorMode::Velocity,
        },
        DeviceAction::ConveyorRun { speed: 30.0 },
    ] {
        engine
            .device_action(&conveyor.config.id, action, CommandOrigin::Manual)
            .await
            .expect("the belt runs");
    }
    job.belt = Some(Belt {
        velocity: [30.0, 0.0],
        encoder: Some(conveyor.config.id.clone()),
        encoder_scale: 1.0,
        conveyor: None,
        picture_delay_ms: 2500.0,
        pictures: PictureTrigger::Asked,
        width: None,
        drawn: None,
        sensor: None,
    });
    engine
        .vision_save_job(job, CommandOrigin::Manual)
        .expect("job saved");
    let source = r#"#Loops = 0
WHILE #Loops < 100
captureAndDetect("Belt practice")
delay(50)
#Loops = #Loops + 1
ENDWHILE
"#;
    let program = engine
        .create_program("Late", Some(source.into()), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: None,
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("program starts");
    let deadline = Instant::now() + Duration::from_secs(60);
    let real_deadline = std::time::Instant::now() + Duration::from_secs(90);
    let worker = loop {
        let done = engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && !w.state.is_active() && w.finished_at.is_some());
        if let Some(worker) = done {
            break worker;
        }
        assert!(Instant::now() < deadline, "the program never ended");
        assert!(
            std::time::Instant::now() < real_deadline,
            "too slow in real time"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    let tracking = |field: &str| {
        engine
            .get_var("Tracking.0")
            .ok()
            .and_then(|t| match t.value {
                VarValue::Map(m) => m.get(field).and_then(VarValue::as_number),
                _ => None,
            })
            .unwrap_or(f64::NAN)
    };
    let (skipped, taken) = (tracking("FramesSkipped"), tracking("FramesCommitted"));
    println!("{skipped} pictures left out, {taken} taken in");
    assert!(skipped >= 1.0, "{skipped} pictures left out");
    assert!(taken >= 10.0, "{taken} pictures taken in");
    engine.shutdown().await;
}
