//! Kinds through the engine: a program reads the kind of each look-alike part the practice
//! camera finds, and counts every kind the practice laid out. No hardware.

use deltax_core::*;
use std::time::Duration;

const SORT: &str = r#"
detect("Kinds practice", "Discs")
#Rings = 0
#Named = 0
FOR #i = 0 TO (#VisionLists.Discs.Count - 1)
    readDetection("Discs", #i, "P")
    IF #VisionItems.P.Kind == "Ring"
        #Rings = #Rings + 1
    ENDIF
    IF #VisionItems.P.KindScore > 0.5
        #Named = #Named + 1
    ENDIF
ENDFOR
#Seen = #VisionLists.Discs.Count
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_reads_the_kind_of_each_part() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts");
    let job = engine
        .vision_practice_kinds(CommandOrigin::Manual)
        .expect("practice job");
    assert_eq!(job.name, vision::KINDS_PRACTICE_JOB);
    let checked = engine.gscript_validate(SORT);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let program = engine
        .create_program("Sort", Some(SORT.into()), CommandOrigin::Manual)
        .unwrap();
    engine
        .run_program(&program.id, RunOptions::default(), CommandOrigin::Manual)
        .expect("program starts");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let worker = loop {
        if let Some(w) = engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && w.finished_at.is_some())
        {
            break w;
        }
        assert!(tokio::time::Instant::now() < deadline, "never ended");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(worker.state, WorkerState::Completed, "{:?}", worker.error);
    let number = |name: &str| engine.get_var(name).unwrap().value.as_number().unwrap();
    let seen = number("Seen");
    // The practice lays out two discs of each kind, and every part listed has its kind.
    assert!(number("Rings") >= 1.0, "rings {}", number("Rings"));
    assert_eq!(number("Named"), seen);
    assert!(seen >= 10.0, "seen {seen}");
    engine.shutdown().await;
}
