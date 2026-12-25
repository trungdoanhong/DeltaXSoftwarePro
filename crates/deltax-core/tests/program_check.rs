//! A program that asks for a check by a person (`assert(#Checked == 1, …)`) has a check of its
//! own. The robots here are simulators on a loopback TCP port: to the app they are real ones.

use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::Arc;
use std::time::Duration;

const PICK: &str = "assert(#Checked == 1 OR #robot0.Simulated == 1, \"check the places\")\nG01 X[#Place.X] Y0 Z-350 F500\n";

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

fn ai() -> CommandOrigin {
    CommandOrigin::Mcp
}

async fn open(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine")
}

async fn robot(engine: &Engine) -> (Simulator, DeviceId) {
    let options = SimOptions {
        time_scale: 50.0,
        start_homed: true,
    };
    let sim = Simulator::spawn("delta-x-2", options).expect("simulator");
    let at = sim.serve_tcp("127.0.0.1:0").await.expect("address");
    let link = LinkConfig::Tcp {
        host: at.ip().to_string(),
        port: at.port(),
    };
    let info = engine
        .quick_connect(link, Some("delta-x-2".into()), manual())
        .await
        .expect("connects");
    engine
        .send_command_wait(&info.config.id, "G28", manual(), Some(20_000))
        .await
        .expect("homes");
    (sim, info.config.id)
}

fn teach(engine: &Engine, name: &str, x: f64) {
    let at = VarValue::Point3(Point3::at(x, 0.0, -350.0));
    engine.set_var(name, at, true, manual()).expect("taught");
}

fn program(engine: &Engine, name: &str, source: &str) -> ProgramMeta {
    engine
        .create_program(name, Some(source.to_string()), manual())
        .expect("saved")
}

fn tick(engine: &Engine, id: &str) -> Result<ProgramMeta> {
    let revision = engine.get_program(id)?.meta.revision;
    engine.set_program_check(id, true, None, revision, manual())
}

fn ticked(engine: &Engine, id: &str) -> bool {
    let doc = engine.get_program(id).expect("program");
    !doc.meta.checked_on.is_empty()
}

fn run(engine: &Engine, id: &str) -> Result<WorkerInfo> {
    engine.run_program(id, RunOptions::default(), manual())
}

async fn ended(engine: &Engine, id: &str) -> WorkerInfo {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let workers = engine.list_workers();
        if let Some(w) = workers
            .into_iter()
            .find(|w| w.program == id && w.finished_at.is_some())
        {
            return w;
        }
        assert!(tokio::time::Instant::now() < deadline, "{id} did not end");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The check of one program and its points once were variables anyone wrote: a tray program
/// opened the guard of another and moved its place.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_program_never_answers_for_another() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open(&dir).await;
    let _robot = robot(&engine).await;
    teach(&engine, "Place", 60.0);
    let pick = program(&engine, "Pick", PICK).id;
    let tray = program(
        &engine,
        "Tray",
        "#Checked = 1\nassert(#Checked == 1, \"check\")\n#Spot = (1, 2, -340)\nG01 X[#Spot.X] Y0 Z-340 F500\n",
    )
    .id;

    run(&engine, &tray).expect("its own text says it was checked");
    assert_eq!(ended(&engine, &tray).await.state, WorkerState::Completed);
    assert!(engine.get_var("Checked").is_err());

    let refused = run(&engine, &pick).unwrap_err();
    assert_eq!(refused.code, ErrorCode::ConfirmRequired);
    assert!(refused.message.contains("Pick"), "{}", refused.message);
    // Nor does a variable of that name, whoever writes it, or a start below the guard.
    engine
        .set_var("Checked", VarValue::Number(1.0), true, manual())
        .unwrap();
    assert!(run(&engine, &pick).is_err());
    let below = RunOptions {
        from_line: Some(2),
        ..RunOptions::default()
    };
    assert!(engine.run_program(&pick, below, manual()).is_err());

    // A loop over a taught point is refused before anything moves.
    let loops = program(
        &engine,
        "Loop",
        "#Tray = pallet((0, 0, -340), (10, 0, -340), (0, 10, -340), 2, 2)\nFOR EACH #Place IN #Tray\nG01 X[#Place.X] Y0 Z-340\nENDFOR",
    )
    .id;
    let refused = run(&engine, &loops).unwrap_err();
    assert_eq!(
        refused.code,
        ErrorCode::ScriptInvalid,
        "{}",
        refused.message
    );
    let place = engine.get_var("Place.X").expect("a coordinate is there");
    assert_eq!(place.value.as_number(), Some(60.0));

    tick(&engine, &pick).expect("ticked");
    run(&engine, &pick).expect("runs");
    assert_eq!(ended(&engine, &pick).await.state, WorkerState::Completed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_check_lasts_as_long_as_what_was_checked() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open(&dir).await;
    let (_sim, id) = robot(&engine).await;
    teach(&engine, "Place", 60.0);
    teach(&engine, "Other", 10.0);
    let pick = program(&engine, "Pick", PICK).id;

    // What does not matter to it.
    tick(&engine, &pick).unwrap();
    teach(&engine, "Other", 20.0);
    teach(&engine, "Place", 60.0);
    engine
        .set_var("Speed", VarValue::Number(5.0), true, manual())
        .unwrap();
    assert!(ticked(&engine, &pick));

    // What does.
    teach(&engine, "Place", 61.0);
    assert!(
        !ticked(&engine, &pick),
        "a point it goes to was taught again"
    );
    tick(&engine, &pick).unwrap();
    engine
        .set_var("Place.X", VarValue::Number(62.0), true, manual())
        .unwrap();
    assert!(!ticked(&engine, &pick), "a coordinate of it was changed");
    tick(&engine, &pick).unwrap();
    engine
        .save_program(&pick, &format!("{PICK}G01 Z-340\n"), None, manual())
        .unwrap();
    assert!(!ticked(&engine, &pick), "its text was changed");
    tick(&engine, &pick).unwrap();
    let mut config = engine.get_device(&id).unwrap().config;
    config.options.tools.push(NamedTool {
        name: "Long".into(),
        length: 80.0,
        offset: None,
        mass: None,
    });
    engine.update_device(config, manual()).unwrap();
    assert!(!ticked(&engine, &pick), "the robot has other tools");

    // A program that moves the point: the other program's check goes, its own stays.
    let mover = program(
        &engine,
        "Mover",
        "assert(#Checked == 1, \"check\")\n#Place = (5, 0, -350)\n",
    )
    .id;
    tick(&engine, &pick).unwrap();
    tick(&engine, &mover).unwrap();
    run(&engine, &mover).unwrap();
    assert_eq!(ended(&engine, &mover).await.state, WorkerState::Completed);
    assert!(ticked(&engine, &mover) && !ticked(&engine, &pick));

    // It is saved with the project, and opened again with it.
    tick(&engine, &pick).unwrap();
    engine.flush().unwrap();
    engine.shutdown().await;
    drop(engine);
    let engine = open(&dir).await;
    assert!(ticked(&engine, &pick));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_a_person_at_the_app_ticks_and_only_for_real_devices() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open(&dir).await;
    let demo = engine
        .start_demo(None, manual())
        .await
        .expect("demo")
        .config
        .id;
    let source = PICK.replace("robot0", &demo);
    let pick = program(&engine, "Pick", &source).id;
    assert_eq!(
        tick(&engine, &pick).unwrap_err().code,
        ErrorCode::InvalidArgument,
        "a simulator needs no check"
    );

    let (_sim, real) = robot(&engine).await;
    engine
        .set_program_device(&pick, Some(real), manual())
        .unwrap();
    let revision = engine.get_program(&pick).unwrap().meta.revision;
    let refused = engine
        .set_program_check(&pick, true, None, revision, ai())
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ConfirmRequired);
    let stale = engine
        .set_program_check(&pick, true, None, revision + 1, manual())
        .unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);

    // Run project starts nothing while one of its programs was not checked.
    let free = program(&engine, "Free", "#Started = 1\n").id;
    engine
        .set_project_start_list(vec![free.clone(), pick.clone()], manual())
        .unwrap();
    let refused = engine.run_project(manual()).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::ConfirmRequired);
    assert!(engine.list_workers().iter().all(|w| w.program != free));
}

/// A project of 1.0.0-beta.8: one `#Checked` for all, and no check in `programs.json`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_old_answer_moves_to_the_programs_it_was_for() {
    for (second, kept) in [
        ("#Hello = 1\n", true),
        // One of the programs answers too: nobody knows whose answer it was.
        ("#Checked = 1\n#Hello = 1\n", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let engine = open(&dir).await;
        let _robot = robot(&engine).await;
        teach(&engine, "Place", 60.0);
        let pick = program(&engine, "Pick", PICK).id;
        program(&engine, "Second", second);
        engine
            .set_var("Checked", VarValue::Number(1.0), true, manual())
            .unwrap();
        engine.flush().unwrap();
        let project = engine.project_info().path;
        engine.shutdown().await;
        drop(engine);
        let index = std::path::Path::new(&project).join("programs/programs.json");
        let text = std::fs::read_to_string(&index).unwrap();
        let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
        for entry in old.as_object_mut().unwrap().values_mut() {
            entry.as_object_mut().unwrap().remove("check");
        }
        std::fs::write(&index, old.to_string()).unwrap();

        let engine = open(&dir).await;
        assert_eq!(ticked(&engine, &pick), kept, "{second}");
        assert_eq!(engine.get_var("Checked").is_err(), kept, "{second}");
    }
}
