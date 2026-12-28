//! Vision through the engine: a program takes a picture with `detect`, reads the parts and
//! moves a simulated robot to each of them. The camera is the practice scene, whose parts
//! have known robot positions.

use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::sync::Arc;
use std::time::Duration;

/// Simulated time runs this much faster than real time.
const FAST: f64 = 40.0;

async fn open_engine(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts")
}

async fn fast_robot(engine: &Engine, model: &str) -> (Simulator, String) {
    let sim = Simulator::spawn(
        model,
        SimOptions {
            time_scale: FAST,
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
        .quick_connect(link, Some(model.to_string()), CommandOrigin::Manual)
        .await
        .expect("robot connects");
    (sim, info.config.id)
}

async fn finished(engine: &Engine, program: &str) -> WorkerInfo {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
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

fn number(engine: &Engine, name: &str) -> f64 {
    engine
        .get_var(name)
        .unwrap_or_else(|_| panic!("variable {name} exists"))
        .value
        .as_number()
        .unwrap_or_else(|| panic!("variable {name} is a number"))
}

/// A field of the list a `detect` left behind (one structured variable).
fn list_field(engine: &Engine, list: &str, field: &str) -> f64 {
    match engine
        .get_var(&format!("VisionLists.{list}"))
        .expect("the list exists")
        .value
    {
        VarValue::Map(map) => map
            .get(field)
            .and_then(|v| v.as_number())
            .unwrap_or_else(|| panic!("{list}.{field} is a number")),
        other => panic!("VisionLists.{list} is {other:?}"),
    }
}

const PICK_ALL: &str = r#"
#SafeZ = -340
#PartZ = -380
G28
G01 Z[#SafeZ] F400
detect("Practice", "Parts")
#Count = #VisionLists.Parts.Count
#Picked = 0
FOR #i = 0 TO (#Count - 1)
    readDetection("Parts", #i, "P")
    IF #VisionItems.P.Found == 1
        G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]
        G01 Z[#PartZ]
        G01 Z[#SafeZ]
        #Picked = #Picked + 1
        #Last.X = #VisionItems.P.X
        #Last.Y = #VisionItems.P.Y
    ENDIF
ENDFOR
readDetection("Parts", 99, "None")
#Beyond = #VisionItems.None.Found
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_goes_to_every_part_the_camera_sees() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    let checked = engine.gscript_validate(PICK_ALL);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    assert!(engine
        .gscript_reference(None)
        .iter()
        .any(|item| item.name == "detect"));

    let job = engine
        .vision_practice(false, CommandOrigin::Manual)
        .expect("practice job");
    assert_eq!(job.name, "Practice");
    let seen = engine.vision_detect("Practice").await.expect("a detection");
    assert_eq!(seen.parts.len(), 11);

    for model in ["delta-x-3", "delta-x-2"] {
        let (_sim, id) = fast_robot(&engine, model).await;
        let program = engine
            .create_program(model, Some(PICK_ALL.to_string()), CommandOrigin::Manual)
            .expect("program saved");
        let mut source = PICK_ALL.to_string();
        if model == "delta-x-2" {
            source = source
                .replace("#SafeZ = -340", "#SafeZ = -270")
                .replace("#PartZ = -380", "#PartZ = -295");
            engine
                .save_program(&program.id, &source, None, CommandOrigin::Manual)
                .expect("program changed");
        }
        engine
            .run_program(
                &program.id,
                RunOptions {
                    default_device: Some(id.clone()),
                    from_line: None,
                },
                CommandOrigin::Manual,
            )
            .expect("program starts");
        let ended = finished(&engine, &program.id).await;
        assert_eq!(
            ended.state,
            WorkerState::Completed,
            "{model}: {:?}",
            ended.error
        );
        assert_eq!(number(&engine, "Count"), 11.0, "{model}");
        assert_eq!(number(&engine, "Picked"), 11.0, "{model}");
        assert_eq!(number(&engine, "Beyond"), 0.0, "{model}");
        assert_eq!(list_field(&engine, "Parts", "Ambiguous"), 1.0);
        // The robot stands over the last part, at the safe height.
        let robot = engine.get_device(&id).expect("device");
        let at = robot
            .state
            .robot
            .expect("robot")
            .position
            .expect("position");
        let (x, y) = (number(&engine, "Last.X"), number(&engine, "Last.Y"));
        assert!(
            (at.x - x).abs() < 0.02 && (at.y - y).abs() < 0.02,
            "{model}: at {at:?}, last part {x}, {y}"
        );
        // That last part is the farthest one, and it is a real part of the scene.
        assert!(x.hypot(y) > 70.0, "{model}: {x}, {y}");
        engine
            .remove_device(&id, CommandOrigin::Manual)
            .await
            .expect("robot removed");
    }
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn detect_stops_the_program_when_it_has_no_robot_positions() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    // A job on the practice camera that nobody calibrated.
    engine
        .vision_save_job(
            VisionJob {
                name: "Raw".into(),
                camera: Some("sim".into()),
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("job saved");
    let source = "#Before = 1\ndetect(\"Raw\", \"Parts\")\n#After = 1\n";
    let program = engine
        .create_program("Raw", Some(source.to_string()), CommandOrigin::Manual)
        .expect("program saved");
    engine
        .run_program(&program.id, RunOptions::default(), CommandOrigin::Manual)
        .expect("program starts");
    let ended = finished(&engine, &program.id).await;
    assert_eq!(ended.state, WorkerState::Failed, "{ended:?}");
    let message = ended.error.expect("an error").message;
    assert!(message.contains("not calibrated"), "{message}");
    assert!(engine.get_var("After").is_err(), "the program went on");
    assert_eq!(list_field(&engine, "Parts", "Count"), 0.0);
    // A job that does not exist stops it too.
    let missing = engine
        .create_program(
            "Missing",
            Some("detect(\"Nowhere\")\n".to_string()),
            CommandOrigin::Manual,
        )
        .expect("program saved");
    engine
        .run_program(&missing.id, RunOptions::default(), CommandOrigin::Manual)
        .expect("program starts");
    let ended = finished(&engine, &missing.id).await;
    assert_eq!(ended.state, WorkerState::Failed);
    assert_eq!(engine.cell_state().mode, CellMode::Ready, "no cell fault");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_detect_on_a_folder_of_pictures_takes_the_next_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    let pictures = dir.path().join("pictures");
    std::fs::create_dir(&pictures).expect("folder made");
    // Three tiny pictures (1×1 pixel BMPs).
    let bmp: &[u8] = &[
        0x42, 0x4D, 0x3A, 0, 0, 0, 0, 0, 0, 0, 0x36, 0, 0, 0, 0x28, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0,
        0, 1, 0, 0x18, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0x13, 0x0B, 0, 0, 0x13, 0x0B, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0x80, 0x80, 0x80, 0,
    ];
    for name in ["1.bmp", "2.bmp", "3.bmp"] {
        std::fs::write(pictures.join(name), bmp).expect("picture written");
    }
    let camera = format!("folder:{}", pictures.display());
    engine
        .vision_save_job(
            VisionJob {
                name: "Shots".into(),
                camera: Some(camera.clone()),
                ..VisionJob::default()
            },
            CommandOrigin::Manual,
        )
        .expect("job saved");
    let place = |engine: &Engine| {
        engine
            .vision_state()
            .cameras
            .into_iter()
            .find(|c| c.id == camera)
            .and_then(|c| c.folder)
            .expect("the folder is listed")
            .at
    };
    assert_eq!(place(&engine), 0);
    // Nobody calibrated the folder, so each run stops at its detect; the folder still
    // moves on to the next picture for the next look.
    let program = engine
        .create_program(
            "Look",
            Some("detect(\"Shots\", \"Parts\")\n".to_string()),
            CommandOrigin::Manual,
        )
        .expect("program saved");
    for expected in [1, 2, 0] {
        engine
            .run_program(&program.id, RunOptions::default(), CommandOrigin::Manual)
            .expect("program starts");
        finished(&engine, &program.id).await;
        assert_eq!(place(&engine), expected);
    }
    // The panel turns it too; the AI only with control allowed.
    let back = engine
        .vision_step_folder(&camera, -1, CommandOrigin::Manual)
        .expect("turned");
    let shown = back.cameras.iter().find(|c| c.id == camera).unwrap();
    assert_eq!(shown.folder.as_ref().map(|p| p.at), Some(2));
    assert!(engine
        .vision_step_folder(&camera, 1, CommandOrigin::Mcp)
        .is_err());
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vision_follows_the_project_and_ai_needs_permission_to_change_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    engine
        .vision_practice(false, CommandOrigin::Manual)
        .expect("practice job");
    assert_eq!(engine.vision_state().jobs.len(), 1);
    assert_eq!(engine.vision_state().setups.len(), 1);
    let first = engine.project_info().path;

    // An AI client may look, not change.
    let ai = CommandOrigin::Mcp;
    let refused = engine.vision_delete_job("job-1", ai).expect_err("refused");
    assert_eq!(refused.code, ErrorCode::ControlDisabled);

    engine
        .new_project("Second", None, CommandOrigin::Manual)
        .await
        .expect("second project");
    assert!(
        engine.vision_state().jobs.is_empty(),
        "a new project has no jobs"
    );
    engine
        .open_project(&first, CommandOrigin::Manual)
        .await
        .expect("first project again");
    let state = engine.vision_state();
    assert_eq!(state.jobs.len(), 1);
    assert!(state.setups[0].calibration.fit.is_some());

    // The picture of a job, and a sample taught on it.
    let frame = engine
        .vision_frame("job-1", FrameOptions::default())
        .await
        .expect("a picture");
    assert_eq!((frame.width, frame.height), (800, 600));
    assert!(frame.calibrated && frame.found.len() >= 11);
    let disc = &frame.found[0];
    let proposal = engine
        .vision_teach(
            "job-1",
            TeachBox {
                x: disc.u - 55.0,
                y: disc.v - 55.0,
                width: 110.0,
                height: 110.0,
                ..Default::default()
            },
        )
        .await
        .expect("a proposal");
    assert!(proposal.found >= 1);
    engine.shutdown().await;
}

const SORT_CHECKED: &str = r#"
#SafeZ = -340
#PartZ = -380
G28
detect("Checks practice")
#Good = 0
#Rejected = 0
FOR #i = 0 TO (#VisionLists.Plates.Count - 1)
    readDetection("Plates", #i, "P")
    G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y] Z[#SafeZ]
    IF #VisionItems.P.Pass == 1
        #Good = #Good + 1
    ELSE
        #Rejected = #Rejected + 1
        #Why = #VisionItems.P.Failed
    ENDIF
    #Length = #VisionItems.P.Checks.Length
ENDFOR
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_sorts_the_plates_that_fail_their_checks() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    let checked = engine.gscript_validate(SORT_CHECKED);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    engine
        .vision_practice_checks(CommandOrigin::Manual)
        .expect("checks practice job");
    let (_sim, id) = fast_robot(&engine, "delta-x-3").await;
    let program = engine
        .create_program(
            "sort",
            Some(SORT_CHECKED.to_string()),
            CommandOrigin::Manual,
        )
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: Some(id.clone()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("program starts");
    let ended = finished(&engine, &program.id).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    assert_eq!(number(&engine, "Good"), 4.0);
    assert_eq!(number(&engine, "Rejected"), 5.0);
    let length = number(&engine, "Length");
    assert!((35.0..41.0).contains(&length), "{length}");
    let why = engine.get_var("Why").expect("a reason").value;
    assert!(
        matches!(&why, VarValue::Text(t) if !t.is_empty()),
        "{why:?}"
    );
    engine.shutdown().await;
}

const SORT_BY_CODE: &str = r#"
#SafeZ = -340
G28
detect("Codes practice")
#Square = 0
#Lot = 0
FOR #i = 0 TO (#VisionLists.Codes.Count - 1)
    readDetection("Codes", #i, "P")
    G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y] Z[#SafeZ]
    IF #VisionItems.P.Code == "QR"
        #Square = #Square + 1
    ENDIF
    IF #VisionItems.P.Text == "LOT 4471-B"
        #Lot = #VisionItems.P.X
    ENDIF
ENDFOR
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_sorts_parts_by_the_codes_printed_on_them() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    let checked = engine.gscript_validate(SORT_BY_CODE);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    engine
        .vision_practice_codes(CommandOrigin::Manual)
        .expect("codes practice job");
    let (_sim, id) = fast_robot(&engine, "delta-x-3").await;
    let program = engine
        .create_program(
            "codes",
            Some(SORT_BY_CODE.to_string()),
            CommandOrigin::Manual,
        )
        .expect("program saved");
    engine
        .run_program(
            &program.id,
            RunOptions {
                default_device: Some(id.clone()),
                from_line: None,
            },
            CommandOrigin::Manual,
        )
        .expect("program starts");
    let ended = finished(&engine, &program.id).await;
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    // Three QR codes on the practice labels; the Data Matrix "LOT 4471-B" lies at X 62.
    assert_eq!(number(&engine, "Square"), 3.0);
    assert!((number(&engine, "Lot") - 62.0).abs() < 0.5);
    engine.shutdown().await;
}

const PICK_FROM_BIN: &str = r#"
#Safe = -330
G28
G01 Z[#Safe] F400
detect("Bin practice", "Bin")
readDetection("Bin", 0, "P")
#Found = #VisionItems.P.Found
IF #Found == 1
    G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]
    G01 Z[#VisionItems.P.Z + 20]
    G01 Z[#VisionItems.P.Z]
    #Took.X = #VisionItems.P.X
    #Took.Y = #VisionItems.P.Y
    #Took.Z = #VisionItems.P.Z
    G01 Z[#Safe]
ENDIF
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_empties_the_practice_bin_without_touching_its_walls() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    let checked = engine.gscript_validate(PICK_FROM_BIN);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let job = engine
        .vision_practice_bin(CommandOrigin::Manual)
        .expect("bin practice job");
    let bin = job.bin.expect("a bin");
    let count = engine.practice_pile().boxes.len();
    let (_sim, id) = fast_robot(&engine, "delta-x-3").await;
    let program = engine
        .create_program(
            "bin",
            Some(PICK_FROM_BIN.to_string()),
            CommandOrigin::Manual,
        )
        .expect("program saved");
    let keep = bin.tool_radius + bin.clearance;
    for n in 0..=count {
        let pile = engine.practice_pile();
        engine
            .run_program(
                &program.id,
                RunOptions {
                    default_device: Some(id.clone()),
                    from_line: None,
                },
                CommandOrigin::Manual,
            )
            .expect("program starts");
        let ended = finished(&engine, &program.id).await;
        assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
        if n == count {
            assert_eq!(number(&engine, "Found"), 0.0, "the bin is empty");
            break;
        }
        assert_eq!(number(&engine, "Found"), 1.0, "a box to take after {n}");
        let (x, y, z) = (
            number(&engine, "Took.X"),
            number(&engine, "Took.Y"),
            number(&engine, "Took.Z"),
        );
        // The robot went down onto a box nothing lay on, clear of the walls.
        let on_top = pile.uncovered();
        let (b, off) = on_top
            .iter()
            .map(|b| (b, (b.x - x).hypot(b.y - y)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("a box on top");
        assert!(
            off < 1.0 && (z - b.z).abs() < 0.5,
            "pick {n}: {off:.2} mm, Z {z:.2} for {b:?}"
        );
        assert!(
            (x - bin.x).abs() <= bin.length / 2.0 - keep + 0.5
                && (y - bin.y).abs() <= bin.width / 2.0 - keep + 0.5,
            "pick {n} at {x:.1}, {y:.1} is too close to a wall"
        );
        let at = engine
            .get_device(&id)
            .expect("device")
            .state
            .robot
            .expect("robot")
            .position
            .expect("position");
        assert!((at.x - x).abs() < 0.05 && (at.y - y).abs() < 0.05 && (at.z + 330.0).abs() < 0.05);
        engine.practice_bin_take(x, y).expect("a box taken");
    }
    assert!(engine.practice_pile().boxes.is_empty());
    engine.shutdown().await;
}

/// Where a belt is drawn is for the eye only: it may change while a program runs, and the
/// program's output says nothing of it. Which way the belt runs may not.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_belt_is_drawn_elsewhere_while_a_program_runs() {
    let manual = || CommandOrigin::Manual;
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    let job = engine.vision_practice(true, manual()).unwrap();
    let text = "waitUntil(#Release == 1, 60000)\n";
    let program = engine
        .create_program("Line", Some(text.into()), manual())
        .unwrap();
    engine
        .run_program(&program.id, RunOptions::default(), manual())
        .unwrap();
    let mut events = engine.subscribe();

    let mut turned = job.clone();
    turned.belt.as_mut().unwrap().velocity = [0.0, 30.0];
    let refused = engine.vision_save_job(turned, manual()).unwrap_err();
    assert_eq!(refused.code, ErrorCode::CellAuto);

    let drawn = deltax_contract::BeltDrawing {
        shift: 12.0,
        from: Some(-300.0),
        to: None,
    };
    let mut moved = job.clone();
    moved.belt.as_mut().unwrap().drawn = Some(drawn);
    let mut saved = engine.vision_save_job(moved, manual()).unwrap();
    assert_eq!(saved.belt.as_ref().unwrap().drawn, Some(drawn));
    // The first the program's output says is of the change after it.
    saved.parts[0].tolerance = 0.12;
    let told = saved.revision;
    let tuned = engine.vision_save_job(saved, manual()).unwrap();
    assert!(tuned.revision > told);
    let mut lines = 0;
    while let Ok(Ok(event)) = tokio::time::timeout(Duration::from_millis(500), events.recv()).await
    {
        if let CoreEvent::WorkerOutput { output } = event {
            lines += usize::from(output.text.contains("was changed while"));
        }
    }
    assert_eq!(lines, 1);

    engine
        .set_var("Release", VarValue::Number(1.0), false, manual())
        .unwrap();
    finished(&engine, &program.id).await;
    engine.shutdown().await;
}

/// Where a part is picked must not move under a robot on its way there; a line still
/// adjusts how its parts are found and checked while it runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn while_a_program_runs_a_job_is_only_tuned() {
    let manual = || CommandOrigin::Manual;
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = open_engine(&dir).await;
    let job = engine.vision_practice(false, manual()).unwrap();
    let calibration = engine.vision_state().setups[0].calibration.clone();
    let program = engine
        .create_program(
            "Line",
            Some("waitUntil(#Release == 1, 60000)\n".into()),
            manual(),
        )
        .unwrap();
    let mut events = engine.subscribe();
    engine
        .run_program(&program.id, RunOptions::default(), manual())
        .unwrap();

    let mut moved = job.clone();
    moved.camera = Some("sim:belt".into());
    let refused = engine.vision_save_job(moved, manual()).unwrap_err();
    assert_eq!(refused.code, ErrorCode::CellAuto);
    assert!(refused.message.contains("“Line”"), "{}", refused.message);
    let mut shifted = calibration.clone();
    shifted.points[0].robot[0] += 5.0;
    let camera = job.camera.clone().unwrap();
    let waits = [
        engine
            .vision_set_calibration(&camera, shifted, manual())
            .unwrap_err(),
        engine.vision_delete_job(&job.id, manual()).unwrap_err(),
        engine.vision_practice(false, manual()).unwrap_err(),
        engine
            .vision_train_kinds(&job.id, job.parts[0].id, manual())
            .await
            .unwrap_err(),
    ];
    for refused in waits {
        assert_eq!(refused.code, ErrorCode::CellAuto, "{}", refused.message);
    }
    assert_eq!(engine.vision_state().jobs, std::slice::from_ref(&job));
    assert_eq!(engine.vision_state().setups[0].calibration, calibration);

    let mut tuned = job.clone();
    tuned.parts[0].tolerance = 0.12;
    let tuned = engine.vision_save_job(tuned, manual()).unwrap();
    // Every window hears of it, and the program's output says so.
    let (mut announced, mut told) = (false, false);
    while !(announced && told) {
        let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .expect("both are said");
        match event.unwrap() {
            CoreEvent::Vision {} => announced = true,
            CoreEvent::WorkerOutput { output } => told |= output.text.contains(&tuned.name),
            _ => {}
        }
    }

    engine
        .set_var("Release", VarValue::Number(1.0), false, manual())
        .unwrap();
    finished(&engine, &program.id).await;
    engine.vision_delete_job(&job.id, manual()).unwrap();
    engine.shutdown().await;
}
