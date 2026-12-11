//! A practice belt sensor: a light barrier set on a simulated I/O module's input, beside a
//! belt the simulated X Conveyor runs. Nothing drives the input but the practice world: the
//! barrier goes dark each time a practice carton passes, from the belt's own travel, and a
//! program that waits for the sensor is told where the belt was then.

use deltax_core::*;
use std::sync::Arc;
use std::time::Duration;

async fn open_engine(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts")
}

async fn send(engine: &Engine, device: &str, line: &str) {
    engine
        .send_command_wait(device, line, CommandOrigin::Manual, None)
        .await
        .unwrap_or_else(|e| panic!("{device} `{line}`: {e:?}"));
}

async fn finished(engine: &Engine, program: &str) -> WorkerInfo {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    loop {
        let done = engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program && !w.state.is_active() && w.finished_at.is_some());
        if let Some(worker) = done {
            return worker;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "program never ended"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A carton every 200 mm of belt, 120 mm long.
const EVERY: f64 = 200.0;
const LENGTH: f64 = 120.0;
const SPEED: f64 = 100.0;

/// Waits for four cartons and keeps where the belt was for each.
const WAIT_FOUR: &str = r#"
waitSensor("Cartons", #S0, 10000)
waitSensor("Cartons", #S1, 10000)
waitSensor("Cartons", #S2, 10000)
waitSensor("Cartons", #S3, 10000)
"#;

fn field(engine: &Engine, var: &str, key: &str) -> f64 {
    let entry = engine.get_var(var).expect("variable kept");
    let VarValue::Map(map) = entry.value else {
        panic!("{var} is not a map: {:?}", entry.value);
    };
    map.get(key)
        .and_then(VarValue::as_number)
        .unwrap_or_else(|| panic!("{var}.{key} missing: {map:?}"))
}

// On the real clock: the simulated I/O module is read off the runtime, which a paused test
// clock would let run hundreds of milliseconds ahead between two reads.
/// How late a switch may be told, mm of belt: one read of the PLC every 20 ms (2 mm at
/// 100 mm/s) and a tick of the practice world. A busy machine (the whole test suite at once)
/// does take a whole read.
const LATE_MM: f64 = 2.5;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_practice_light_barrier_sees_each_carton_where_the_belt_brings_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    let io = engine
        .start_demo(Some("modbus-io".into()), CommandOrigin::Manual)
        .await
        .expect("I/O module connects")
        .config
        .id;
    engine
        .set_device_signals(
            &io,
            SignalTable {
                poll_ms: 20,
                low_word_first: false,
                signals: vec![SignalDef {
                    name: "Box".into(),
                    area: SignalArea::DiscreteInput,
                    // Not wired back from an output: only the practice world sets it.
                    address: 7,
                    data: SignalData::U16,
                    scale: None,
                }],
            },
            CommandOrigin::Manual,
        )
        .await
        .expect("signals saved");
    let conveyor = engine
        .start_demo(Some("x-conveyor".into()), CommandOrigin::Manual)
        .await
        .expect("conveyor connects")
        .config
        .id;
    engine
        .vision_save_job(
            VisionJob {
                name: "Cartons".into(),
                belt: Some(Belt {
                    velocity: [SPEED, 0.0],
                    conveyor: Some(conveyor.clone()),
                    encoder_scale: 1.0,
                    sensor: Some(BeltSensor {
                        signal: format!("{io}.Box"),
                        falling: false,
                        practice: Some(SensorPractice {
                            every_mm: EVERY,
                            length_mm: LENGTH,
                        }),
                    }),
                    ..Belt::default()
                }),
                output: JobOutput {
                    list: "Cartons".into(),
                    ..JobOutput::default()
                },
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("cartons job made");

    // The belt stands: no carton passes.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let program = engine
        .create_program("Wait", Some(WAIT_FOUR.to_string()), CommandOrigin::Manual)
        .expect("program saved");
    for line in ["M310 2", &format!("M311 {SPEED}")] {
        send(&engine, &conveyor, line).await;
    }
    engine
        .run_program(&program.id, RunOptions::default(), CommandOrigin::Manual)
        .expect("program starts");
    let worker = finished(&engine, &program.id).await;
    send(&engine, &conveyor, "M311 0").await;
    assert!(
        worker.error.is_none(),
        "the program failed: {:?}",
        worker.error
    );

    // The first carton is told too, though the module had sent nothing before it.
    assert!(
        field(&engine, "S0", "Travel") < EVERY + LATE_MM,
        "the first carton was missed: {}",
        field(&engine, "S0", "Travel")
    );
    let travels: Vec<f64> = (0..4)
        .map(|i| {
            let name = format!("S{i}");
            assert_eq!(field(&engine, &name, "Found"), 1.0, "{name}");
            field(&engine, &name, "Travel")
        })
        .collect();
    // Each carton reaches the barrier a whole pitch after the one before, within what a PLC
    // read every 20 ms leaves.
    for pair in travels.windows(2) {
        let pitch = pair[1] - pair[0];
        assert!(
            (pitch - EVERY).abs() < LATE_MM,
            "cartons {:.2} mm apart, not {EVERY}: {travels:?}",
            pitch
        );
    }
    // And at the carton's front: travel a whole number of pitches.
    for travel in &travels {
        let off = travel
            .rem_euclid(EVERY)
            .min(EVERY - travel.rem_euclid(EVERY));
        assert!(
            off < LATE_MM,
            "a carton seen {off:.2} mm off its front: {travels:?}"
        );
    }
}
