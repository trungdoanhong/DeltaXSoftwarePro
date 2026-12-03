//! Picking from a moving belt, measured: the app's example program takes pictures of the
//! practice belt,
//! waits for each new part to ride into reach and follows it down with `SYNC … AT` the
//! moment of the picture. Every millisecond the simulated robot's tool is compared with
//! where the parts really are; at the bottom of each pick it must be over one.
//!
//! The engine, the vision job, the robot protocol and the simulator are the real ones; time
//! is tokio's paused clock, which the simulator and the belt both run on.

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

/// Largest distance (mm) between the tool and the part it picks, at the bottom.
const TOLERANCE_MM: f64 = 0.3;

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

/// The app's own example program ("Pick from a moving belt"), as a user gets it.
fn belt_example(language: &str) -> String {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/gscript/app-examples/"
    );
    std::fs::read_to_string(format!("{dir}visionBelt.{language}.gscript"))
        .unwrap_or_else(|e| panic!("example visionBelt.{language}: {e}"))
}

fn number(engine: &Engine, name: &str) -> f64 {
    engine
        .get_var(name)
        .unwrap_or_else(|_| panic!("variable {name} exists"))
        .value
        .as_number()
        .unwrap_or_else(|| panic!("variable {name} is a number"))
}

#[tokio::test(start_paused = true)]
async fn a_program_picks_parts_off_a_moving_belt() {
    let dir = tempfile::tempdir().expect("temp dir");
    let sims = Arc::new(KeepSims(Mutex::new(Vec::new())));
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        sims.clone(),
    )
    .await
    .expect("engine starts");
    for language in ["en", "vi"] {
        let checked = engine.gscript_validate(&belt_example(language));
        assert!(
            checked.diagnostics.is_empty(),
            "{language}: {:?}",
            checked.diagnostics
        );
    }
    let source = belt_example("en").replace("#Checked = 0", "#Checked = 1");

    let job = engine
        .vision_practice(true, CommandOrigin::Manual)
        .expect("belt practice job");
    assert!(job.belt.is_some());
    let robot = engine
        .start_demo(Some("delta-x-3".into()), CommandOrigin::Manual)
        .await
        .expect("robot connects");
    let sim = sims.0.lock().unwrap()[0].clone();

    let samples = Arc::new(Mutex::new(Vec::<(Instant, [f64; 3])>::new()));
    let done = Arc::new(AtomicBool::new(false));
    let sampler = {
        let (samples, done, sim) = (samples.clone(), done.clone(), sim.clone());
        tokio::spawn(async move {
            while !done.load(Ordering::Relaxed) {
                let snap = sim.snapshot();
                let p = &snap["position"];
                let at = |k: &str| p[k].as_f64().unwrap_or(f64::NAN);
                samples
                    .lock()
                    .unwrap()
                    .push((Instant::now(), [at("x"), at("y"), at("z")]));
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    };

    let program = engine
        .create_program("Belt", Some(source), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: Some(robot.config.id.clone()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("program starts");
    let deadline = Instant::now() + Duration::from_secs(120);
    // Paused time only moves while everything waits: a program that never waits would
    // keep this test going for ever in real time.
    let real_deadline = std::time::Instant::now() + Duration::from_secs(90);
    let ended = loop {
        let finished = engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && !w.state.is_active() && w.finished_at.is_some());
        if let Some(worker) = finished {
            break worker;
        }
        assert!(Instant::now() < deadline, "the program never ended");
        assert!(
            std::time::Instant::now() < real_deadline,
            "the program never ended (real time)"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    done.store(true, Ordering::Relaxed);
    sampler.await.expect("sampler");
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    assert_eq!(number(&engine, "Picked"), 6.0);
    let part_z = number(&engine, "PartZ");

    // Every stay at the bottom is one pick, over one part, never the same part twice.
    let samples = samples.lock().unwrap().clone();
    let mut picks: Vec<u64> = Vec::new();
    let mut worst: f64 = 0.0;
    let mut low = false;
    for (at, p) in &samples {
        let bottom = p[2] <= part_z + 0.05;
        if bottom {
            let (index, distance) = engine
                .practice_belt_parts(*at)
                .iter()
                .map(|part| (part.index, (part.item.x - p[0]).hypot(part.item.y - p[1])))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .expect("parts on the belt");
            worst = worst.max(distance);
            if !low {
                picks.push(index);
            }
        }
        low = bottom;
    }
    assert_eq!(picks.len(), 6, "{picks:?}");
    let mut once = picks.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(
        once.len(),
        picks.len(),
        "a part was picked twice: {picks:?}"
    );
    assert!(
        worst < TOLERANCE_MM,
        "the tool was {worst:.3} mm from the part at the bottom"
    );
    println!("belt picks {picks:?}, worst {worst:.3} mm");
    engine.shutdown().await;
}
