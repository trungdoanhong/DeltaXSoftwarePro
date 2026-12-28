//! `detect` on a camera that takes its pictures when its input line fires: each `detect`
//! takes the newest picture the line fired since the one before, waiting for it, so a
//! program that loops on `detect` gets one picture per part that passes the sensor (the
//! practice belt's simulated sensor across the middle of the picture), and lists every part
//! once. The same with HDR, each fired picture merged from three exposures taken at that
//! moment. Belt run by a simulated X Conveyor; time is tokio's paused clock. No hardware.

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

/// Eight `detect`s in a row: the time between two pictures, the shortest and the longest,
/// and how many parts were listed.
const LOOP: &str = r#"
detect("Belt practice", "Seen")
#Last = #VisionLists.Seen.Time
#LastFrame = #VisionLists.Seen.FrameId
#Shortest = 1000
#Longest = 0
#Listed = 0
#Same = 0
#N = 0
WHILE #N < 8
    detect("Belt practice", "Seen")
    #Gap = #VisionLists.Seen.Time - #Last
    IF #Gap < #Shortest
        #Shortest = #Gap
    ENDIF
    IF #Gap > #Longest
        #Longest = #Gap
    ENDIF
    IF #VisionLists.Seen.FrameId == #LastFrame
        #Same = #Same + 1
    ENDIF
    #Last = #VisionLists.Seen.Time
    #LastFrame = #VisionLists.Seen.FrameId
    #Listed = #Listed + #VisionLists.Seen.Count
    #N = #N + 1
ENDWHILE
"#;

struct Looped {
    shortest: f64,
    longest: f64,
    listed: f64,
    same: f64,
}

async fn detect_in_a_loop(speed: f64, hdr: bool) -> Looped {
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
        pictures: PictureTrigger::Line {
            line: 0,
            falling: false,
            strobe: None,
        },
        width: None,
        drawn: None,
        sensor: None,
    });
    engine
        .vision_save_job(job, CommandOrigin::Manual)
        .expect("job saved");
    if hdr {
        engine
            .vision_set_camera_settings(
                CameraSettings {
                    camera: vision::SIM_BELT_CAMERA.into(),
                    exposure_us: None,
                    gain: None,
                    hdr: true,
                    sim_place: None,
                    sim_parts: None,
                    sim_speed: None,
                },
                CommandOrigin::Manual,
            )
            .expect("HDR on");
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    let program = engine
        .create_program("Loop", Some(LOOP.into()), CommandOrigin::Manual)
        .expect("program saved");
    let checked = engine.gscript_validate(LOOP);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    engine
        .run_program(&program.id, RunOptions::default(), CommandOrigin::Manual)
        .expect("program starts");
    let real_deadline = std::time::Instant::now() + Duration::from_secs(90);
    let worker = loop {
        if let Some(w) = engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && w.finished_at.is_some())
        {
            break w;
        }
        assert!(
            std::time::Instant::now() < real_deadline,
            "too slow in real time"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    let number = |name: &str| {
        engine
            .get_var(name)
            .unwrap_or_else(|_| panic!("{name}"))
            .value
            .as_number()
            .unwrap()
    };
    let looped = Looped {
        shortest: number("Shortest"),
        longest: number("Longest"),
        listed: number("Listed"),
        same: number("Same"),
    };
    engine.shutdown().await;
    looped
}

#[tokio::test(start_paused = true)]
async fn each_detect_takes_the_next_picture_the_sensor_fired() {
    for (speed, hdr) in [(30.0, false), (90.0, false), (60.0, true)] {
        let looped = detect_in_a_loop(speed, hdr).await;
        // A part passes the sensor every 75 mm of belt.
        let spacing = 75.0 / speed;
        println!(
            "{speed} mm/s{}: pictures {:.3} to {:.3} s apart (parts {spacing:.3} s apart), {} parts listed",
            if hdr { ", HDR" } else { "" },
            looped.shortest,
            looped.longest,
            looped.listed
        );
        assert_eq!(looped.same, 0.0, "a picture given twice");
        assert!(
            (looped.shortest - spacing).abs() <= 0.01 && (looped.longest - spacing).abs() <= 0.01,
            "at {speed} mm/s pictures {:.3} to {:.3} s apart, not {spacing:.3}",
            looped.shortest,
            looped.longest
        );
        // Each picture brings the part that just came in at the left edge: a new one each
        // time once the first picture listed those already on the belt. With HDR a white part
        // on the dark belt turns grey and is not found as taught without it (parts are taught
        // with HDR on): the two white blocks of the round are missed.
        let least = if hdr { 6.0 } else { 8.0 };
        assert!(
            looped.listed >= least,
            "{} parts listed in 8 pictures",
            looped.listed
        );
    }
}
