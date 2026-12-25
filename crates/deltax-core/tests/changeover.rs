//! Product changeover: each product names the Vision job its programs use, and a program
//! asks for the job by its role. Changing the product (by the operator, by a PLC through the
//! PLC door, or by a program that read a code) changes what the camera looks for without
//! editing the program. The camera is the practice camera; no hardware.

use deltax_core::*;
use deltax_link::modbus::codec::Request;
use deltax_link::modbus::TcpClient;
use std::sync::Arc;
use std::time::Duration;

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

async fn open_engine(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts")
}

async fn eventually<T>(what: &str, secs: u64, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for: {what}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn text(engine: &Engine, name: &str) -> String {
    match engine.get_var(name).map(|v| v.value) {
        Ok(VarValue::Text(text)) => text,
        other => panic!("{name} is {other:?}"),
    }
}

/// The finished runs of the journal, oldest first: product name and how each ended.
fn runs(engine: &Engine) -> Vec<(String, Option<RunEnd>)> {
    let mut runs = engine.production_report(0, u64::MAX).runs;
    runs.sort_by_key(|r| r.id);
    runs.into_iter().map(|r| (r.name, r.end)).collect()
}

/// One program for every product: it asks for the camera by its role, never by a job.
const LOOK: &str = r#"
detect("Parts camera", "Parts")
readDetection("Parts", 0, "P")
#Kind = #VisionItems.P.Label
#Seen = #VisionLists.Parts.Count
"#;

/// The same, after reading the product from the code on the tray's label.
const READ_THEN_LOOK: &str = r#"
detect("Tray code", "Codes")
FOR #i = 0 TO (#VisionLists.Codes.Count - 1)
    readDetection("Codes", #i, "C")
    selectProduct(#VisionItems.C.Text)
ENDFOR
detect("Parts camera", "Parts")
readDetection("Parts", 0, "P")
#Kind = #VisionItems.P.Label
waitUntil(#Release == 1, 60000)
"#;

/// Two jobs on the practice camera, each looking for one kind of part only.
fn two_jobs(engine: &Engine) -> [(VisionJob, String); 2] {
    let practice = engine
        .vision_practice(false, manual())
        .expect("practice job");
    assert!(practice.parts.len() >= 2);
    [0, 1].map(|keep| {
        let mut job = practice.clone();
        job.id = String::new();
        job.name = format!("Only {}", practice.parts[keep].name);
        for (i, part) in job.parts.iter_mut().enumerate() {
            part.enabled = i == keep;
        }
        let saved = engine.vision_save_job(job, manual()).expect("job saved");
        (saved, practice.parts[keep].name.clone())
    })
}

fn product(name: &str, code: &str, program: &str, jobs: &[(&str, &str)]) -> OperatorProduct {
    OperatorProduct {
        name: name.into(),
        code: code.into(),
        programs: vec![program.to_string()],
        jobs: jobs
            .iter()
            .map(|(role, job)| ProductJob {
                role: role.to_string(),
                job: job.to_string(),
            })
            .collect(),
        ..OperatorProduct::default()
    }
}

/// Run the cell from the operator screen and wait for its run to end.
async fn run_once(engine: &Engine) {
    let before = runs(engine).len();
    engine.operator_run(manual()).await.expect("the cell runs");
    eventually("the run to end", 30, || {
        let all = runs(engine);
        (all.len() > before && all.last().is_some_and(|r| r.1.is_some())).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_product_looks_for_its_own_parts_whoever_changes_it() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let [(first, first_kind), (second, second_kind)] = two_jobs(&engine);
    assert_ne!(first_kind, second_kind);
    let look = engine
        .create_program("Look", Some(LOOK.into()), manual())
        .unwrap();
    let setup = OperatorSetup {
        products: vec![
            product("Round", "R-1", &look.id, &[("Parts camera", &first.id)]),
            product("Square", "S-2", &look.id, &[("Parts camera", &second.id)]),
        ],
        ..OperatorSetup::default()
    };
    // Every product names a job for every role, and only jobs that exist.
    let mut missing = setup.clone();
    missing.products[1].jobs.clear();
    let refused = engine
        .set_operator_setup(missing, manual())
        .expect_err("a role without a job");
    assert!(refused.message.contains("Parts camera"), "{refused:?}");
    let mut gone = setup.clone();
    gone.products[1].jobs[0].job = "no-such-job".into();
    engine
        .set_operator_setup(gone, manual())
        .expect_err("a job that is not there");
    let setup = engine.set_operator_setup(setup, manual()).unwrap();
    assert_eq!(setup.product.as_deref(), Some("product-1"));

    // The operator: the first product, then the second; the same program each time.
    run_once(&engine).await;
    assert_eq!(text(&engine, "Kind"), first_kind);
    engine
        .operator_select_product("product-2", manual())
        .unwrap();
    run_once(&engine).await;
    assert_eq!(text(&engine, "Kind"), second_kind);

    // A PLC: product 1 by its number through the PLC door.
    let port = {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        probe.local_addr().unwrap().port()
    };
    engine
        .set_line_settings(
            LineSettings {
                plc_door: true,
                plc_port: port,
                plc_only_from: None,
            },
            manual(),
        )
        .await
        .expect("door opens");
    let port = engine.line_status().plc_port;
    let plc = tokio::task::spawn_blocking(move || {
        let mut client = TcpClient::connect("127.0.0.1", port, 1).expect("the PLC door answers");
        client.request(&Request::WriteRegister {
            address: plc::WORD_PRODUCT,
            value: 1,
        })
    });
    plc.await.unwrap().expect("product written");
    eventually("the PLC's product to be chosen", 5, || {
        (engine.operator_setup().product.as_deref() == Some("product-1")).then_some(())
    })
    .await;
    run_once(&engine).await;
    assert_eq!(text(&engine, "Kind"), first_kind);
    assert_eq!(
        runs(&engine)
            .iter()
            .map(|r| r.0.as_str())
            .collect::<Vec<_>>(),
        ["Round", "Square", "Round"]
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_code_on_the_tray_changes_the_product_while_the_cell_runs() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let [(first, first_kind), (second, second_kind)] = two_jobs(&engine);
    // The tray's label: the codes practice camera, looking only round the lot's Data Matrix.
    let mut codes = engine.vision_practice_codes(manual()).expect("codes job");
    let seen = engine.vision_detect(&codes.name).await.expect("codes read");
    let lot = seen
        .parts
        .iter()
        .find(|p| p.text.as_deref() == Some("LOT 4471-B"))
        .expect("the lot code");
    codes.id = String::new();
    codes.name = "Tray label".into();
    codes.region = Some(VisionRegion {
        x: lot.u - 60.0,
        y: lot.v - 60.0,
        width: 120.0,
        height: 120.0,
    });
    let codes = engine.vision_save_job(codes, manual()).unwrap();
    let alone = engine.vision_detect("Tray label").await.unwrap();
    assert_eq!(alone.parts.len(), 1, "{:?}", alone.parts);
    let program = engine
        .create_program("Read then look", Some(READ_THEN_LOOK.into()), manual())
        .unwrap();
    let checked = engine.gscript_validate(READ_THEN_LOOK);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let other = engine
        .create_program("Other", Some(LOOK.into()), manual())
        .unwrap();
    let make = |name: &str, code: &str, program: &str, parts: &str| {
        product(
            name,
            code,
            program,
            &[("Parts camera", parts), ("Tray code", &codes.id)],
        )
    };
    engine
        .set_operator_setup(
            OperatorSetup {
                products: vec![
                    make("Round", "R-1", &program.id, &first.id),
                    // The practice tray's Data Matrix says "LOT 4471-B".
                    make("Square", "LOT 4471-B", &program.id, &second.id),
                    make("Other line", "", &other.id, &first.id),
                ],
                ..OperatorSetup::default()
            },
            manual(),
        )
        .unwrap();
    engine
        .set_var("Release", VarValue::Number(0.0), false, manual())
        .unwrap();

    // The cell runs "Round"; the program reads the tray's code and changes to "Square".
    engine.operator_run(manual()).await.expect("the cell runs");
    eventually("the product to change", 30, || {
        if let Some(w) = engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && w.state == WorkerState::Failed)
        {
            panic!("the program failed: {:?}", w.error);
        }
        (engine.operator_setup().product.as_deref() == Some("product-2")).then_some(())
    })
    .await;
    eventually("the parts of the new product", 30, || {
        engine
            .get_var("Kind")
            .ok()
            .filter(|v| v.value == VarValue::Text(second_kind.clone()))
    })
    .await;
    assert_ne!(first_kind, second_kind);
    // While it runs, a product that runs other programs is refused.
    let busy = engine
        .operator_select_product("product-3", manual())
        .expect_err("other programs");
    assert_eq!(busy.code, ErrorCode::Busy);
    // The journal: "Round" ended as a changeover, "Square" goes on.
    eventually("the changeover in the journal", 5, || {
        let all = runs(&engine);
        (all == [
            ("Round".to_string(), Some(RunEnd::Changeover)),
            ("Square".to_string(), None),
        ])
        .then_some(())
    })
    .await;
    engine
        .set_var("Release", VarValue::Number(1.0), false, manual())
        .unwrap();
    eventually("the run to end", 30, || {
        (runs(&engine).last() == Some(&("Square".to_string(), Some(RunEnd::Finished))))
            .then_some(())
    })
    .await;

    // A code no product has stops the program, which says why.
    let mut setup = engine.operator_setup();
    setup.products[1].code = "S-2".into();
    engine.set_operator_setup(setup, manual()).unwrap();
    engine
        .operator_select_product("product-1", manual())
        .unwrap();
    engine.operator_run(manual()).await.expect("the cell runs");
    let failed = eventually("the program to fail", 30, || {
        engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program.id && w.state == WorkerState::Failed)
    })
    .await;
    let error = failed.error.expect("why");
    assert!(error.message.contains("LOT 4471-B"), "{error:?}");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_old_copy_of_the_setup_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open_engine(&dir).await;
    let look = engine
        .create_program("Look", Some("PRINT 1\n".into()), manual())
        .unwrap();
    let setup = OperatorSetup {
        products: vec![
            product("Round", "", &look.id, &[]),
            product("Square", "", &look.id, &[]),
        ],
        ..OperatorSetup::default()
    };
    let first = engine.set_operator_setup(setup, manual()).unwrap();
    // Choosing a product is not a change of the setup: an open dialog can still be saved,
    // and does not bring the old product back.
    engine
        .operator_select_product("product-2", manual())
        .unwrap();
    let mut titled = first.clone();
    titled.title = "Line 1".into();
    let second = engine.set_operator_setup(titled, manual()).unwrap();
    assert_eq!(second.product.as_deref(), Some("product-2"));
    assert!(second.revision > first.revision);

    let mut old = first;
    old.title = "Line 2".into();
    let refused = engine.set_operator_setup(old, manual()).unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(engine.operator_setup(), second);
    // Saved again without a change: nobody else's copy gets old.
    assert_eq!(
        engine.set_operator_setup(second.clone(), manual()).unwrap(),
        second
    );
    // A renamed program changes the setup too.
    engine.rename_program(&look.id, "Search", manual()).unwrap();
    let renamed = engine.operator_setup();
    assert_eq!(
        renamed.revision > second.revision,
        renamed.products != second.products
    );
    engine.shutdown().await;
}
