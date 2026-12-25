//! Stage 15: a program writes each part down with `logPart` during a run, and the production
//! journal keeps them: pass and fail with the reasons, the codes read, the pictures of failed
//! parts, and the spread of each value. A program started from the editor writes nothing.

use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::Arc;
use std::time::Duration;

async fn open_engine(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts")
}

async fn fast_robot(engine: &Engine) -> (Simulator, String) {
    let sim = Simulator::spawn(
        "delta-x-3",
        SimOptions {
            time_scale: 40.0,
            start_homed: false,
        },
    )
    .expect("simulator starts");
    let addr = sim.serve_tcp("127.0.0.1:0").await.expect("tcp served");
    let link = LinkConfig::Tcp {
        host: addr.ip().to_string(),
        port: addr.port(),
    };
    let info = engine
        .quick_connect(link, Some("delta-x-3".into()), CommandOrigin::Manual)
        .await
        .expect("robot connects");
    (sim, info.config.id)
}

async fn idle(engine: &Engine) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let busy = engine.list_workers().iter().any(|w| w.state.is_active());
        if !busy
            && !engine
                .production_report(0, u64::MAX)
                .runs
                .iter()
                .any(|r| r.ended_at.is_none())
        {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the run never ended"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Look at the plates and the labels, write every one down.
const INSPECT: &str = r#"
G28
detect("Checks practice")
FOR #i = 0 TO (#VisionLists.Plates.Count - 1)
    readDetection("Plates", #i, "P")
    logPart("P")
ENDFOR
detect("Codes practice")
FOR #i = 0 TO (#VisionLists.Codes.Count - 1)
    readDetection("Codes", #i, "C")
    logPart("C")
ENDFOR
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_writes_down_every_part_with_its_reasons_codes_pictures_and_spread() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    assert!(engine.gscript_validate(INSPECT).diagnostics.is_empty());
    let mut plates = engine
        .vision_practice_checks(CommandOrigin::Manual)
        .expect("checks practice");
    plates.output.keep_failed = true;
    engine
        .vision_save_job(plates.clone(), CommandOrigin::Manual)
        .expect("keeps failed pictures");
    engine
        .vision_practice_codes(CommandOrigin::Manual)
        .expect("codes practice");
    let (_sim, robot) = fast_robot(&engine).await;
    let program = engine
        .create_program("inspect", Some(INSPECT.into()), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .set_program_device(&program.id, Some(robot.clone()), CommandOrigin::Manual)
        .expect("device set");

    // From the editor: a test, nothing written down.
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: Some(robot.clone()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("starts");
    idle(&engine).await;
    assert!(engine.production_report(0, u64::MAX).parts.is_empty());

    // A run of the cell writes all 18 down.
    engine
        .set_project_start_list(vec![program.id.clone()], CommandOrigin::Manual)
        .expect("start list");
    engine
        .run_project(CommandOrigin::Manual)
        .await
        .expect("runs");
    idle(&engine).await;
    let report = engine.production_report(0, u64::MAX);
    let run = &report.runs[0];
    assert_eq!(run.parts, 18, "{:?}", run);
    assert_eq!(run.failed, 5);
    let q = &report.quality;
    assert_eq!((q.parts, q.passed, q.failed, q.codes), (18, 4, 5, 9));
    // The reasons count each failed check of each part (a bad plate may fail more than one).
    for reason in &q.reasons {
        let parts = report
            .parts
            .iter()
            .filter(|p| p.job == reason.job && p.failed.contains(&reason.check))
            .count() as u64;
        assert_eq!(reason.count, parts, "{reason:?}");
    }
    assert!(q.reasons.iter().all(|r| r.job == "Checks practice"));
    assert!(
        q.reasons.windows(2).all(|w| w[0].count >= w[1].count),
        "most first"
    );

    // Every failed plate has its picture, a JPEG in the project.
    let project = std::path::PathBuf::from(engine.project_info().path);
    let failed: Vec<&ProductionPart> = report
        .parts
        .iter()
        .filter(|p| p.pass == Some(false))
        .collect();
    assert_eq!(failed.len(), 5);
    for part in &failed {
        let picture = part.picture.as_ref().expect("a picture");
        let bytes = std::fs::read(project.join(picture)).expect("the picture is there");
        assert_eq!(&bytes[..2], &[0xFF, 0xD8], "a JPEG");
        assert!(!part.failed.is_empty());
    }
    assert!(report
        .parts
        .iter()
        .filter(|p| p.pass == Some(true))
        .all(|p| p.picture.is_none()));

    // A label found again by its text.
    let found = engine.production_find_parts("4471");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].text.as_deref(), Some("LOT 4471-B"));
    assert_eq!(found[0].code.as_deref(), Some("DataMatrix"));
    assert_eq!(found[0].run, run.id);

    // The spread of the plates' length, as by hand.
    let length = q
        .stats
        .iter()
        .find(|s| s.check == "Length")
        .expect("the length is measured");
    let values: Vec<f64> = report
        .parts
        .iter()
        .rev()
        .filter_map(|p| {
            p.values
                .iter()
                .find(|v| v.name == "Length")
                .map(|v| v.value)
        })
        .collect();
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let sd = (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
    assert_eq!(length.count, values.len() as u64);
    assert!((length.mean - mean).abs() < 1e-9 && (length.spread - sd).abs() < 1e-9);
    let (low, high) = (
        length.low.expect("a low limit"),
        length.high.expect("a high limit"),
    );
    let by_hand = ((high - mean) / (3.0 * sd)).min((mean - low) / (3.0 * sd));
    assert!((length.cpk.expect("a Cpk") - by_hand).abs() < 1e-9);
    println!(
        "18 parts, 5 failed ({} reasons), length {:.3} ± {:.3} mm, Cpk {:.2}",
        q.reasons.len(),
        mean,
        sd,
        by_hand
    );

    // The parts table exports.
    let csv = dir.path().join("parts.csv");
    engine
        .export_production(
            csv.to_str().unwrap(),
            ProductionTable::Parts,
            0,
            u64::MAX,
            0,
            CommandOrigin::Manual,
        )
        .expect("exports");
    let text = std::fs::read_to_string(&csv).expect("csv");
    assert_eq!(text.lines().count(), 19, "a header and 18 parts");
    assert!(text.contains("LOT 4471-B"));
    // The picture is read back; a path outside its folder is refused.
    let jpeg = engine
        .production_picture(failed[0].picture.as_deref().unwrap())
        .expect("the picture");
    assert!(jpeg.starts_with("data:image/jpeg;base64,/9j/"));
    assert!(engine.production_picture("production.json").is_err());
    assert!(engine
        .production_picture(".failed-parts/../production.json")
        .is_err());
    engine.shutdown().await;
}
