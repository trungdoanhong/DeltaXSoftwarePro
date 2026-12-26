//! The worker pool against scripted fakes: acknowledgements, routing, how device and cell
//! faults end a worker, Stop in every kind of wait, several workers at once, and the
//! `begin_auto` / `end_auto` bookkeeping. Timers run on tokio's paused clock, so the tests
//! are fast and deterministic; the two tests that need real time say so.

mod common;

use common::*;
use deltax_contract::*;
use deltax_gscript::RunRequest;
use std::time::Duration;
use tokio::time::Instant;

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

/// Let ready tasks run until every listed worker ended, without advancing the clock.
/// For programs that never sleep: a paused clock only moves when every task is idle.
async fn spin_until_done(rig: &Rig, programs: &[&str]) {
    for _ in 0..100_000 {
        let done = programs.iter().all(|program| {
            rig.pool
                .get(program)
                .is_some_and(|worker| !worker.state.is_active())
        });
        if done {
            settle().await;
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the workers did not end: {:?}", rig.pool.list());
}

fn error_of(info: &WorkerInfo) -> Diagnostic {
    info.error
        .clone()
        .unwrap_or_else(|| panic!("{} ended {:?} without an error", info.program, info.state))
}

fn error_outputs(rig: &Rig, program: &str) -> Vec<WorkerOutput> {
    rig.outputs(program)
        .into_iter()
        .filter(|output| output.level == OutputLevel::Error)
        .collect()
}

const FOREVER_LOOP: &str = "#Spins = 0\nWHILE 1\n#Spins = #Spins + 1\nENDWHILE\n#After = 1\n";

// ───────────────────────────── Acknowledgements ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn device_lines_wait_for_their_acknowledgement_in_order() {
    let rig = Rig::new();
    rig.gateway.on("", "", Reply::after_ms(50));
    let started = Instant::now();
    let info = rig
        .run_ok(
            "acks",
            "robot0 G01 X10\nrobot0 G01 X20\nconveyor0 M311 50\nrobot0 G01 X0\n",
        )
        .await;
    // Four commands of 50 ms each, one after the other.
    assert!(started.elapsed() >= ms(200), "{:?}", started.elapsed());
    assert!(started.elapsed() < ms(260), "{:?}", started.elapsed());
    assert_eq!(
        rig.gateway.log(),
        vec![
            "> robot0:G01 X10",
            "< robot0:G01 X10",
            "> robot0:G01 X20",
            "< robot0:G01 X20",
            "> conveyor0:M311 50",
            "< conveyor0:M311 50",
            "> robot0:G01 X0",
            "< robot0:G01 X0",
        ]
    );
    assert!(!rig.gateway.overlapped());
    assert_eq!(rig.gateway.pending(), 0);
    for request in rig.gateway.requests() {
        assert_eq!(
            request.origin,
            CommandOrigin::Script {
                program: "acks".to_string()
            }
        );
    }

    use WorkerState::*;
    assert_eq!(
        rig.states("acks"),
        vec![
            Validating,
            Running,
            WaitingForDevice,
            Running,
            WaitingForDevice,
            Running,
            WaitingForDevice,
            Running,
            WaitingForDevice,
            Running,
            Completed
        ]
    );
    assert_eq!(info.line, Some(4));
    assert_eq!(info.revision, Some(1));
    assert!(info.started_at.is_some() && info.finished_at.is_some());
    // The last event is the final state, and it is the snapshot the pool keeps.
    assert_eq!(rig.worker_events("acks").last(), Some(&info));
    assert_eq!(rig.cell.begins(), vec!["acks"]);
    assert_eq!(rig.cell.ends(), vec!["acks"]);
    // A program that ran to its end stops nothing.
    assert!(rig.gateway.stops().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_reply_is_available_to_the_next_line() {
    let rig = Rig::new();
    rig.gateway.on(
        "device0",
        "M7",
        Reply::After(ms(30), vec!["42.5".to_string(), "Ok".to_string()]),
    );
    rig.run_ok(
        "reply",
        "M98 Psend(device0, \"M7\", #Reading, 500)\n#Next = #Reading + 1\n",
    )
    .await;
    assert_eq!(rig.num("Reading"), 42.5);
    assert_eq!(rig.num("Next"), 43.5);
    assert_eq!(rig.num("Response"), 42.5);
    // What the script assigns is kept with the project; the raw reply is not.
    assert!(rig.vars.entry("Reading").expect("Reading").persistent);
    assert!(rig.vars.entry("Next").expect("Next").persistent);
    assert!(!rig.vars.entry("Response").expect("Response").persistent);
}

// ───────────────────────────── Routing ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn device_prefixes_and_m_codes_route_commands() {
    let rig = Rig::new();
    let source = "G01 X1\n\
                  M310 1\n\
                  M320\n\
                  M317\n\
                  robot1 G01 X2\n\
                  G01 X3\n\
                  conveyor2 M311 100\n\
                  M311 0\n\
                  SELECT robot0\n\
                  G01 X4\n\
                  slider1 M321 X50\n\
                  M322\n\
                  encoder3 M317\n\
                  M316 1\n\
                  device5 M42 P1\n\
                  M98 Psend(robot2, \"G01 X5\", #Reply, 1000)\n";
    rig.run_ok("route", source).await;
    assert_eq!(
        rig.sent(),
        vec![
            // Without a prefix: the default robot, or the family the M-code belongs to.
            "robot0:G01 X1",
            "conveyor0:M310 1",
            "slider0:M320",
            "encoder0:M317",
            // A prefix addresses one device and makes it the target of the plain lines
            // after it.
            "robot1:G01 X2",
            "robot1:G01 X3",
            "conveyor2:M311 100",
            "conveyor2:M311 0",
            "robot0:G01 X4",
            "slider1:M321 X50",
            "slider1:M322",
            "encoder3:M317",
            "encoder3:M316 1",
            "device5:M42 P1",
            "robot2:G01 X5",
        ]
    );
}

/// The same rule in the browser (`src/api/gscriptRoute.ts`), held to it by this file.
#[tokio::test(start_paused = true)]
async fn the_shared_routes_are_the_ones_the_core_takes() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/gscript/routes.json"
    );
    let cases: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    for (n, case) in cases.as_array().unwrap().iter().enumerate() {
        let lines = case["lines"].as_array().unwrap();
        let source: Vec<&str> = lines.iter().map(|l| l[0].as_str().unwrap()).collect();
        let id = format!("routes{n}");
        let rig = Rig::new();
        let request = RunRequest {
            default_device: case["device"].as_str().map(str::to_string),
            ..Rig::request(&id, &source.join("\n"))
        };
        rig.pool.start(request).expect("start");
        let info = rig.wait_done(&id).await;
        assert_eq!(info.state, WorkerState::Completed, "{:?}", info.error);
        let sent: Vec<String> = rig
            .sent()
            .iter()
            .map(|s| s.split(':').next().unwrap().to_string())
            .collect();
        let wanted: Vec<&str> = lines.iter().filter_map(|l| l[1].as_str()).collect();
        assert_eq!(sent, wanted, "{}", case["about"]);
    }
}

/// A prefixed line works like `SELECT` followed by the line, as it did in the earlier
/// Delta X Software: the plain lines after it go to the same device until another prefix or
/// `SELECT` changes it. M-codes of a family still go to that family's device.
#[tokio::test(start_paused = true)]
async fn a_device_prefix_stays_the_target_of_later_plain_lines() {
    let rig = Rig::new();
    let request = RunRequest {
        default_device: Some("robot0".to_string()),
        ..Rig::request(
            "prefix",
            "#Pos = 120\n\
             conveyor0 M312 [#Pos]\n\
             G01 X10\n\
             M311 0\n\
             SELECT robot0\n\
             G01 X20\n\
             conveyor0 M311 50\n\
             robot0 G01 X30\n\
             G01 X40\n",
        )
    };
    rig.pool.start(request).expect("start");
    let info = rig.wait_done("prefix").await;
    assert_eq!(info.state, WorkerState::Completed, "{:?}", info.error);
    assert_eq!(
        rig.sent(),
        vec![
            "conveyor0:M312 120",
            // The prefix above made the conveyor the target of plain G-code.
            "conveyor0:G01 X10",
            "conveyor0:M311 0",
            "robot0:G01 X20",
            "conveyor0:M311 50",
            "robot0:G01 X30",
            "robot0:G01 X40",
        ]
    );
}

/// `[expression]` in a device line is written as a short plain decimal: at most 3
/// decimals, never an exponent, never `-0`. Stored variables keep their full value.
#[tokio::test(start_paused = true)]
async fn sync_works_out_the_belt_velocity_and_releases_the_robot() {
    let rig = Rig::new();
    let source = "#Belt.V = 120\n\
                  #Belt.A = 90\n\
                  SYNC robot0 (#Belt.V * #cos(#Belt.A), #Belt.V * #sin(#Belt.A), 0)\n\
                  G01 X10 F50\n\
                  SYNC robot0 OFF\n\
                  SYNC robot0 (0, 200, 0)\n\
                  G01 X0\n";
    rig.run_ok("sync", source).await;
    assert_eq!(
        rig.sent(),
        vec![
            "robot0:SYNC (0, 120, 0)",
            "robot0:G01 X10 F50",
            "robot0:SYNC OFF",
            // Plain numbers go as written (spaces dropped, as in Delta X Software 2).
            "robot0:SYNC (0,200,0)",
            "robot0:G01 X0",
            // Still following when the program ends: released.
            "robot0:SYNC OFF",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn bracket_values_in_device_lines_are_short_decimals() {
    let rig = Rig::new();
    let source = "#Noise = 0 - 0.0000000000000066\n\
                  #Long = 12.34567\n\
                  #Tiny = 0 - 0.0004\n\
                  #Small = 0.00000000000000000001\n\
                  G01 Y[#Noise]\n\
                  G01 X[#Long] Y[#Tiny] Z[#Small]\n\
                  #cx = 0\n#cy = 0\n#rr = 27\n#t = 360\n#Draw = 40\n\
                  G01 X[#cx + #rr * #cos(#t)] Y[#cy + #rr * #sin(#t)] F[#Draw]\n\
                  conveyor0 M311 [#Long * 2]\n";
    rig.run_ok("short", source).await;
    assert_eq!(
        rig.sent(),
        vec![
            "robot0:G01 Y0",
            "robot0:G01 X12.346 Y0 Z0",
            "robot0:G01 X27 Y0 F40",
            "conveyor0:M311 24.691",
        ]
    );
    assert_eq!(rig.num("Long"), 12.34567);
    assert!(rig.num("Noise") < 0.0);
}

#[tokio::test(start_paused = true)]
async fn the_default_device_of_a_run_receives_plain_lines() {
    let rig = Rig::new();
    let request = RunRequest {
        default_device: Some("robot2".to_string()),
        ..Rig::request("default", "G01 X1\nM311 5\nrobot0 G01 X2\nG01 X3\n")
    };
    rig.pool.start(request).expect("start");
    let info = rig.wait_done("default").await;
    assert_eq!(info.state, WorkerState::Completed);
    assert_eq!(
        rig.sent(),
        vec![
            "robot2:G01 X1",
            "conveyor0:M311 5",
            "robot0:G01 X2",
            "robot0:G01 X3"
        ]
    );
}

/// `SYNC` without a robot goes to the robot the run's moves go to, whatever its number.
#[tokio::test(start_paused = true)]
async fn sync_without_a_robot_follows_with_the_robot_of_the_run() {
    let rig = Rig::new();
    let request = RunRequest {
        default_device: Some("robot1".to_string()),
        ..Rig::request(
            "plain",
            "#Belt.Y = 20\nSYNC (0, #Belt.Y, 0)\nG01 X10 F40\nSYNC OFF\nSYNC (5, 0, 0)\nG01 X0\n",
        )
    };
    rig.pool.start(request).expect("start");
    let info = rig.wait_done("plain").await;
    assert_eq!(info.state, WorkerState::Completed, "{:?}", info.error);
    assert_eq!(
        rig.sent(),
        vec![
            "robot1:SYNC (0, 20, 0)",
            "robot1:G01 X10 F40",
            "robot1:SYNC OFF",
            "robot1:SYNC (5,0,0)",
            "robot1:G01 X0",
            "robot1:SYNC OFF",
        ]
    );
}

/// `SYNC … AT t`: the moment the coordinates are for (a picture's capture time) goes along,
/// worked out from the program's values.
#[tokio::test(start_paused = true)]
async fn sync_at_sends_the_moment_the_object_lay_there() {
    let rig = Rig::new();
    let source = "#P.Time = 12.5\n#Belt.Y = 30\n\
                  SYNC (0, #Belt.Y, 0) AT #P.Time + 0.25\n\
                  G01 X10 F40\n\
                  SYNC robot0 (0, 30, 0) at [#P.Time]\n\
                  SYNC OFF\n";
    rig.run_ok("at", source).await;
    assert_eq!(
        rig.sent(),
        vec![
            "robot0:SYNC (0, 30, 0) AT 12.7500",
            "robot0:G01 X10 F40",
            "robot0:SYNC (0,30,0) AT 12.5000",
            "robot0:SYNC OFF",
        ]
    );
}

// ───────────────────────────── Device errors ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn a_device_timeout_faults_the_worker_and_the_cell() {
    for code in [ErrorCode::Timeout, ErrorCode::Disconnected] {
        let rig = Rig::new();
        rig.gateway.on(
            "robot0",
            "G01 X20",
            Reply::FailAfter(
                ms(500),
                code,
                format!("no answer from the robot ({code:?})"),
            ),
        );
        let info = rig
            .run(
                "timeout",
                "robot0 G01 X10\nrobot0 G01 X20\n#After = 1\nrobot0 G01 X30\n",
            )
            .await;
        assert_eq!(info.state, WorkerState::Faulted, "{code:?}");
        let error = error_of(&info);
        assert_eq!(error.code, "GSR1004");
        assert_eq!(error.severity, Severity::Error);
        assert_eq!(error.line, 2);
        assert_eq!(info.line, Some(2));
        assert!(!error.message.starts_with("Line "), "{}", error.message);
        assert!(error.message.contains("no answer from the robot"));
        assert!(error.message.contains("robot0") && error.message.contains("G01 X20"));
        // Nothing after the failing line ran.
        assert!(!rig.has("After"));
        assert_eq!(rig.sent(), vec!["robot0:G01 X10", "robot0:G01 X20"]);

        // The fault started in this program's command: the cell is told, once.
        let raised = rig.cell.raised();
        assert_eq!(raised.len(), 1, "{raised:?}");
        assert_eq!(raised[0].code, code);
        assert_eq!(raised[0].device.as_deref(), Some("robot0"));
        assert_eq!(raised[0].program.as_deref(), Some("timeout"));
        assert!(
            raised[0].message.starts_with("Line 2: "),
            "{}",
            raised[0].message
        );
        assert!(raised[0].message.contains("no answer from the robot"));
        assert_eq!(rig.cell.state().mode, CellMode::Faulted);
        assert!(rig.cell.balanced());
        // Stopping the devices of a faulted cell is the supervisor's job.
        assert!(rig.gateway.stops().is_empty());

        let errors = error_outputs(&rig, "timeout");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].line, Some(2));
        assert_eq!(errors[0].text, error.message);
        assert_eq!(rig.states("timeout").last(), Some(&WorkerState::Faulted));
    }
}

#[tokio::test(start_paused = true)]
async fn a_fault_the_cell_already_knows_is_not_raised_again() {
    let rig = Rig::new();
    // The device layer faulted the cell itself before it answered the command.
    let cell = rig.cell.clone();
    rig.gateway.hook(move |request| {
        if request.text.contains("X20") {
            cell.fault_silently("robot0 stopped answering");
        }
    });
    rig.gateway
        .on("robot0", "G01 X20", Reply::fail(ErrorCode::Timeout));
    let info = rig
        .run("known", "robot0 G01 X10\nrobot0 G01 X20\n#After = 1\n")
        .await;
    assert_eq!(info.state, WorkerState::Faulted);
    assert_eq!(error_of(&info).code, "GSR1004");
    assert_eq!(error_of(&info).line, 2);
    assert!(rig.cell.raised().is_empty());
    assert!(!rig.has("After"));
    assert!(rig.cell.balanced());
}

#[tokio::test(start_paused = true)]
async fn a_command_refused_by_a_faulted_cell_faults_the_worker() {
    for code in [ErrorCode::CellFaulted, ErrorCode::Quarantined] {
        let rig = Rig::new();
        rig.gateway.on(
            "robot0",
            "G01 X20",
            Reply::Fail(code, format!("refused: {code:?}")),
        );
        let info = rig
            .run("refused", "robot0 G01 X10\nrobot0 G01 X20\n#After = 1\n")
            .await;
        assert_eq!(info.state, WorkerState::Faulted, "{code:?}");
        let error = error_of(&info);
        assert_eq!(error.code, "GSR1004");
        assert_eq!(error.line, 2);
        assert!(error.message.contains("refused"), "{}", error.message);
        // The cell is faulted already, by someone else.
        assert!(rig.cell.raised().is_empty());
        assert!(!rig.has("After"));
        assert!(rig.cell.balanced());
    }
}

#[tokio::test(start_paused = true)]
async fn a_rejected_command_fails_the_program_without_faulting_the_cell() {
    let codes = [
        ErrorCode::DeviceRejected,
        ErrorCode::CellAuto,
        ErrorCode::NotHomed,
        ErrorCode::OutOfWorkspace,
        ErrorCode::NotConnected,
        ErrorCode::NotFound,
        ErrorCode::Busy,
        ErrorCode::InvalidArgument,
        ErrorCode::Unsupported,
    ];
    for code in codes {
        let rig = Rig::new();
        rig.gateway.on(
            "robot0",
            "G01 X20",
            Reply::Fail(code, format!("not possible ({code:?})")),
        );
        let info = rig
            .run(
                "rejected",
                "robot0 G01 X10\n\nrobot0 G01 X20\n#After = 1\nrobot0 G01 X30\n",
            )
            .await;
        assert_eq!(info.state, WorkerState::Failed, "{code:?}");
        let error = error_of(&info);
        assert_eq!(error.code, "GSR1003", "{code:?}");
        assert_eq!(error.severity, Severity::Error);
        assert_eq!(error.line, 3);
        assert_eq!(info.line, Some(3));
        assert!(!error.message.starts_with("Line "), "{}", error.message);
        assert!(error.message.contains("not possible"), "{}", error.message);
        assert!(error.message.contains("robot0") && error.message.contains("G01 X20"));
        assert!(!rig.has("After"));
        assert_eq!(rig.sent(), vec!["robot0:G01 X10", "robot0:G01 X20"]);
        // The cell did not fault: other programs keep running.
        assert!(rig.cell.raised().is_empty());
        assert_eq!(rig.cell.state().mode, CellMode::Ready);
        assert!(rig.cell.balanced());
        assert_eq!(error_outputs(&rig, "rejected").len(), 1);

        // The next program starts normally.
        rig.run_ok("rejected", "robot0 G01 X0\n").await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_failing_program_stops_what_it_left_running() {
    let rig = Rig::new();
    rig.gateway.add_belt("conveyor0");
    // The conveyor was started and acknowledged; then the script fails.
    let info = rig
        .run("left_running", "conveyor0 M311 100\n#Bad = 1 / 0\n")
        .await;
    assert_eq!(info.state, WorkerState::Failed);
    assert_eq!(error_of(&info).code, "GSR1002");
    assert_eq!(error_of(&info).line, 2);
    assert_eq!(rig.gateway.stops(), vec!["conveyor0"]);
    assert!(rig.cell.raised().is_empty());

    // An acknowledged robot point move is over: nothing is left to stop.
    let rig = Rig::new();
    let info = rig
        .run("left_running", "robot0 G01 X10\n#Bad = 1 / 0\n")
        .await;
    assert_eq!(info.state, WorkerState::Failed);
    assert!(rig.gateway.stops().is_empty());
}

/// Whatever ends a program before its last line, the belt it started stops, once; the idle
/// robot, and a belt it never touched, are left alone.
#[tokio::test(start_paused = true)]
async fn every_early_end_stops_what_the_program_started() {
    let rig = || {
        let broken = FakeExtension::new(&["visionError"], |_, _| {
            Err(Error::invalid("the job is not known"))
        });
        let crash = FakeExtension::new(&["crash"], |_, _| panic!("expected by this test"));
        let rig = Rig::with(vec![broken, crash]);
        rig.gateway.add_belt("conveyor0");
        rig.gateway.add_belt("conveyor1");
        rig.gateway.update_device("conveyor1", |d| {
            d.state.conveyor.as_mut().unwrap().running = true
        });
        rig.gateway.add_device("robot0", DeviceKind::Robot);
        rig
    };
    // The robot is commanded after the belt, as in every program that picks from one.
    let begin = "conveyor0 M311 50\nrobot0 G01 X10\n";
    for (what, end) in [
        ("a script error", "#Bad = 1 / 0\n"),
        ("a Vision error", "M98 PvisionError(1)\n"),
        ("a refused command", "robot0 G01 X999\n"),
        ("a crash", "M98 Pcrash(1)\n"),
    ] {
        let rig = rig();
        rig.gateway
            .on("robot0", "X999", Reply::fail(ErrorCode::OutOfWorkspace));
        let info = rig.run("early", &format!("{begin}{end}")).await;
        assert_eq!(info.state, WorkerState::Failed, "{what}");
        assert_eq!(rig.gateway.stops(), vec!["conveyor0"], "{what}");
        assert!(rig.cell.balanced(), "{what}");
    }
    for finish in [false, true] {
        let rig = rig();
        rig.start("early", &format!("{begin}M98 Pdelay(60000)\n"))
            .expect("start");
        rig.wait_state("early", WorkerState::WaitingForTimer).await;
        if finish {
            rig.pool.finish_program("early").expect("finish");
            rig.wait_done("early").await;
        } else {
            rig.pool.stop("early").await.expect("stop");
        }
        assert_eq!(rig.gateway.stops(), vec!["conveyor0"], "finish: {finish}");
    }
    // A Stop inside a move stops the robot and the belt.
    let one = rig();
    one.gateway.on("robot0", "X20", Reply::Hang);
    one.start("early", &format!("{begin}robot0 G01 X20\n"))
        .expect("start");
    one.wait_state("early", WorkerState::WaitingForDevice).await;
    one.pool.stop("early").await.expect("stop");
    let mut stops = one.gateway.stops();
    stops.sort();
    assert_eq!(stops, vec!["conveyor0", "robot0"]);

    // A line the app does not know may go on after its answer: that robot is stopped, also
    // when a known move followed it.
    let one = rig();
    one.run("early", "robot0 Spin 5\nrobot0 G01 X1\n#Bad = 1 / 0\n")
        .await;
    assert_eq!(one.gateway.stops(), vec!["robot0"]);

    // The last line was reached: the belt runs on. After a fault the cell stops everything.
    let one = rig();
    one.run_ok("early", "conveyor0 M311 50\n").await;
    assert!(one.gateway.stops().is_empty());
}

// ───────────────────────────── Stop ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn stop_during_a_device_wait() {
    let rig = Rig::new();
    rig.gateway.on("robot0", "G01 X20", Reply::Hang);
    rig.start(
        "stop_device",
        "robot0 G01 X10\nrobot0 G01 X20\n#After = 1\n",
    )
    .expect("start");
    let waiting = rig
        .wait_state("stop_device", WorkerState::WaitingForDevice)
        .await;
    assert_eq!(waiting.line, Some(2));

    let started = Instant::now();
    let stopped = rig.pool.stop("stop_device").await.expect("stop");
    assert!(started.elapsed() < ms(100), "{:?}", started.elapsed());
    assert_eq!(stopped.state, WorkerState::Idle);
    assert_eq!(stopped.error, None);
    assert_eq!(stopped.line, Some(2));
    assert!(stopped.finished_at.is_some());
    // The device that was working is stopped too, and its command is over.
    assert_eq!(rig.gateway.stops(), vec!["robot0"]);
    assert_eq!(rig.gateway.pending(), 0);
    assert!(!rig.has("After"));
    assert!(rig.cell.raised().is_empty());
    assert!(rig.cell.balanced());

    use WorkerState::*;
    assert_eq!(
        rig.states("stop_device"),
        vec![
            Validating,
            Running,
            WaitingForDevice,
            Running,
            WaitingForDevice,
            Stopping,
            Idle
        ]
    );
    assert!(error_outputs(&rig, "stop_device").is_empty());
    assert!(rig
        .outputs("stop_device")
        .iter()
        .any(|output| output.level == OutputLevel::Info && output.text == "Program stopped."));
}

#[tokio::test(start_paused = true)]
async fn stop_during_a_status_query_does_not_stop_the_robot() {
    let rig = Rig::new();
    rig.gateway.on("robot0", "Position", Reply::Hang);
    rig.start(
        "stop_query",
        "M98 Psend(robot0, \"Position\", #Where, 60000)\n#After = 1\n",
    )
    .expect("start");
    rig.wait_state("stop_query", WorkerState::WaitingForDevice)
        .await;
    let started = Instant::now();
    let stopped = rig.pool.stop("stop_query").await.expect("stop");
    // The query is given a moment to end, then the program ends without it.
    assert!(started.elapsed() <= ms(400), "{:?}", started.elapsed());
    assert_eq!(stopped.state, WorkerState::Idle);
    assert_eq!(stopped.error, None);
    assert!(rig.gateway.stops().is_empty());
    assert!(!rig.has("After") && !rig.has("Where"));
    assert!(rig.cell.balanced());
}

#[tokio::test(start_paused = true)]
async fn stop_during_a_timer() {
    let rig = Rig::new();
    rig.start("stop_timer", "#Before = 1\nM98 Pdelay(60000)\n#After = 1\n")
        .expect("start");
    rig.wait_state("stop_timer", WorkerState::WaitingForTimer)
        .await;
    let started = Instant::now();
    let stopped = rig.pool.stop("stop_timer").await.expect("stop");
    assert!(started.elapsed() < ms(50), "{:?}", started.elapsed());
    assert_eq!(stopped.state, WorkerState::Idle);
    assert_eq!(stopped.error, None);
    assert_eq!(stopped.line, Some(2));
    assert_eq!(rig.num("Before"), 1.0);
    assert!(!rig.has("After"));
    assert!(rig.gateway.stops().is_empty());
    assert!(rig.cell.balanced());
    use WorkerState::*;
    assert_eq!(
        rig.states("stop_timer"),
        vec![Validating, Running, WaitingForTimer, Stopping, Idle]
    );
}

#[tokio::test(start_paused = true)]
async fn stop_during_a_condition_wait() {
    let rig = Rig::new();
    rig.start(
        "stop_condition",
        "M98 PwaitUntil(#Ready == 1, 60000, 20, \"never ready\")\n#After = 1\n",
    )
    .expect("start");
    rig.wait_state("stop_condition", WorkerState::WaitingForCondition)
        .await;
    tokio::time::sleep(ms(70)).await;
    let started = Instant::now();
    let stopped = rig.pool.stop("stop_condition").await.expect("stop");
    assert!(started.elapsed() < ms(50), "{:?}", started.elapsed());
    assert_eq!(stopped.state, WorkerState::Idle);
    assert_eq!(stopped.error, None);
    assert!(!rig.has("After"));
    assert!(rig.cell.balanced());
}

#[tokio::test(start_paused = true)]
async fn stop_during_a_pure_loop() {
    let rig = Rig::new();
    rig.start("stop_loop", FOREVER_LOOP).expect("start");
    settle().await;
    let running = rig.pool.get("stop_loop").expect("worker");
    assert_eq!(running.state, WorkerState::Running);
    let before = rig.num("Spins");
    assert!(before > 0.0);

    // The loop never sleeps, so the paused clock cannot move: the stop needs no timer.
    let started = Instant::now();
    let stopped = rig.pool.stop("stop_loop").await.expect("stop");
    assert_eq!(started.elapsed(), Duration::ZERO);
    assert_eq!(stopped.state, WorkerState::Idle);
    assert_eq!(stopped.error, None);
    assert!(!rig.has("After"));
    let after = rig.num("Spins");
    settle().await;
    assert_eq!(
        rig.num("Spins"),
        after,
        "the loop kept running after the stop"
    );
    assert!(rig.cell.balanced());
    use WorkerState::*;
    assert_eq!(
        rig.states("stop_loop"),
        vec![Validating, Running, Stopping, Idle]
    );
}

#[tokio::test(start_paused = true)]
async fn stop_all_ends_every_worker() {
    let rig = Rig::new();
    rig.gateway.on("robot0", "G01 X10", Reply::Hang);
    rig.start("a_device", "robot0 G01 X10\n").expect("start");
    rig.start("b_timer", "M98 Pdelay(60000)\n").expect("start");
    rig.start("c_condition", "M98 PwaitUntil(#Never == 1, 60000, 20)\n")
        .expect("start");
    rig.wait_state("a_device", WorkerState::WaitingForDevice)
        .await;
    rig.wait_state("b_timer", WorkerState::WaitingForTimer)
        .await;
    rig.wait_state("c_condition", WorkerState::WaitingForCondition)
        .await;
    rig.start("d_loop", FOREVER_LOOP).expect("start");
    settle().await;
    assert_eq!(rig.cell.state().running.len(), 4);

    rig.pool.stop_all().await;
    let workers = rig.pool.list();
    assert_eq!(
        workers
            .iter()
            .map(|w| w.program.as_str())
            .collect::<Vec<_>>(),
        vec!["a_device", "b_timer", "c_condition", "d_loop"]
    );
    for worker in &workers {
        assert_eq!(worker.state, WorkerState::Idle, "{}", worker.program);
        assert_eq!(worker.error, None);
    }
    assert_eq!(rig.gateway.stops(), vec!["robot0"]);
    assert!(rig.cell.raised().is_empty());
    assert!(rig.cell.balanced());
    assert_eq!(rig.cell.state().mode, CellMode::Ready);
}

#[tokio::test(start_paused = true)]
async fn stop_and_forget_of_workers_that_are_not_running() {
    let rig = Rig::new();
    let error = rig.pool.stop("nobody").await.expect_err("unknown");
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(rig.pool.get("nobody"), None);
    assert!(rig.pool.list().is_empty());

    // Stopping a program that already ended changes nothing.
    let done = rig.run_ok("done", "#A = 1\n").await;
    let stopped = rig.pool.stop("done").await.expect("stop");
    assert_eq!(stopped, done);
    assert_eq!(rig.states("done").last(), Some(&WorkerState::Completed));
    assert!(!rig.states("done").contains(&WorkerState::Stopping));

    // A running worker cannot be forgotten; a finished one can.
    rig.start("busy", "M98 Pdelay(1000)\n").expect("start");
    rig.pool.forget("busy");
    assert!(rig.pool.get("busy").is_some());
    rig.pool.forget("done");
    assert_eq!(rig.pool.get("done"), None);
    assert_eq!(
        rig.pool
            .list()
            .iter()
            .map(|w| w.program.clone())
            .collect::<Vec<_>>(),
        vec!["busy"]
    );
    assert_eq!(
        rig.pool.stop("done").await.expect_err("forgotten").code,
        ErrorCode::NotFound
    );
    rig.pool.stop_all().await;
    rig.pool.forget("busy");
    assert!(rig.pool.list().is_empty());
    assert!(rig.cell.balanced());
}

// ─────────────── A cancelled device command is a stop (operator Stop) ───────────────

#[tokio::test(start_paused = true)]
async fn a_cancelled_device_command_ends_the_worker_as_stopped() {
    // The device layer cancels the command; the worker never sees a stop request.
    let rig = Rig::new();
    rig.gateway.on("robot0", "G01 X10", Reply::Hang);
    rig.start("cancelled", "robot0 G01 X10\n#After = 1\nrobot0 G01 X20\n")
        .expect("start");
    rig.wait_state("cancelled", WorkerState::WaitingForDevice)
        .await;
    rig.gateway.stop_all(CommandOrigin::Manual).await;
    let info = rig.wait_done("cancelled").await;
    assert_eq!(info.state, WorkerState::Idle);
    assert_eq!(info.error, None);
    assert_eq!(info.line, Some(1));
    assert!(rig.cell.raised().is_empty());
    assert_eq!(rig.cell.state().mode, CellMode::Ready);
    assert!(!rig.has("After"));
    assert_eq!(rig.sent(), vec!["robot0:G01 X10"]);
    assert!(error_outputs(&rig, "cancelled").is_empty());
    assert!(rig.cell.balanced());
    // The worker did not stop anything itself: the device layer already had.
    assert_eq!(rig.gateway.stops(), vec!["*"]);
}

#[tokio::test(start_paused = true)]
async fn operator_stop_reaching_devices_and_workers_together_is_a_clean_stop() {
    // The engine stops devices and workers concurrently; either may be first.
    for devices_first in [true, false] {
        let rig = Rig::new();
        rig.gateway.on("", "G01", Reply::Hang);
        rig.start("left", "robot0 G01 X10\n#After = 1\n")
            .expect("start");
        rig.start("right", "robot1 G01 X10\n#After = 1\n")
            .expect("start");
        rig.start("timer", "M98 Pdelay(60000)\n#After = 1\n")
            .expect("start");
        rig.wait_sent(2).await;
        rig.wait_state("timer", WorkerState::WaitingForTimer).await;

        let started = Instant::now();
        if devices_first {
            tokio::join!(
                rig.gateway.stop_all(CommandOrigin::Manual),
                rig.pool.stop_all()
            );
        } else {
            tokio::join!(
                rig.pool.stop_all(),
                rig.gateway.stop_all(CommandOrigin::Manual)
            );
        }
        assert!(started.elapsed() < ms(400), "{:?}", started.elapsed());
        for program in ["left", "right", "timer"] {
            let info = rig.pool.get(program).expect("worker");
            assert_eq!(info.state, WorkerState::Idle, "{program}");
            assert_eq!(info.error, None, "{program}");
            assert!(error_outputs(&rig, program).is_empty());
        }
        assert!(rig.cell.raised().is_empty());
        assert!(!rig.has("After"));
        assert!(rig.cell.balanced());
        assert_eq!(rig.cell.state().mode, CellMode::Ready);
    }
}

#[tokio::test(start_paused = true)]
async fn a_stop_request_arriving_after_the_cancellation_is_still_a_stop() {
    let rig = Rig::new();
    rig.gateway.on("robot0", "G01 X10", Reply::Hang);
    rig.start("late_stop", "robot0 G01 X10\n#After = 1\n")
        .expect("start");
    rig.wait_state("late_stop", WorkerState::WaitingForDevice)
        .await;
    rig.gateway.stop_all(CommandOrigin::Manual).await;
    tokio::time::sleep(ms(20)).await;
    let stopped = rig.pool.stop("late_stop").await.expect("stop");
    assert_eq!(stopped.state, WorkerState::Idle);
    assert_eq!(stopped.error, None);
    assert!(rig.cell.raised().is_empty());
    assert!(!rig.has("After"));
    assert!(rig.cell.balanced());
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_extension_call_is_a_stop() {
    let extension = FakeExtension::new(&["slowcheck"], |_, _| {
        Err(Error::new(ErrorCode::Cancelled, "cancelled by a stop"))
    });
    let rig = Rig::with(vec![extension]);
    let info = rig
        .run("cancelled_call", "M98 Pslowcheck(1)\n#After = 1\n")
        .await;
    assert_eq!(info.state, WorkerState::Idle);
    assert_eq!(info.error, None);
    assert!(rig.cell.raised().is_empty());
    assert!(!rig.has("After"));
    assert!(rig.cell.balanced());
}

#[tokio::test(start_paused = true)]
async fn a_command_cancelled_because_the_cell_faulted_ends_faulted() {
    // The cell is already faulted when the cancellation arrives.
    let rig = Rig::new();
    rig.gateway.on("robot0", "G01 X10", Reply::Hang);
    rig.start("swept", "robot0 G01 X10\n#After = 1\n")
        .expect("start");
    rig.wait_state("swept", WorkerState::WaitingForDevice).await;
    rig.cell.fault_silently("robot9 timed out");
    rig.gateway.stop_all(CommandOrigin::System).await;
    let info = rig.wait_done("swept").await;
    assert_eq!(info.state, WorkerState::Faulted);
    let error = error_of(&info);
    assert_eq!(error.code, "GSR1005");
    assert_eq!(error.line, 1);
    assert!(
        error.message.contains("robot9 timed out"),
        "{}",
        error.message
    );
    assert!(rig.cell.raised().is_empty());
    assert!(!rig.has("After"));
    assert!(rig.cell.balanced());

    // The cancellation arrives a moment before the cell shows its fault.
    let rig = Rig::new();
    rig.gateway.on("robot0", "G01 X10", Reply::Hang);
    rig.start("swept", "robot0 G01 X10\n#After = 1\n")
        .expect("start");
    rig.wait_state("swept", WorkerState::WaitingForDevice).await;
    rig.gateway.stop_all(CommandOrigin::System).await;
    tokio::time::sleep(ms(10)).await;
    rig.cell.fault_from_outside("robot9 timed out");
    let info = rig.wait_done("swept").await;
    assert_eq!(info.state, WorkerState::Faulted);
    assert_eq!(error_of(&info).code, "GSR1005");
    assert!(rig.cell.raised().is_empty());
    assert!(rig.cell.balanced());
}

// ─────────────── A cell fault raised by someone else ends every worker ───────────────

/// `(name, source, state the worker waits in)`.
const WAITS: [(&str, &str, WorkerState); 3] = [
    (
        "in_timer",
        "#Before = 1\nM98 Pdelay(60000)\n#After = 1\n",
        WorkerState::WaitingForTimer,
    ),
    (
        "in_condition",
        "#Before = 1\nM98 PwaitUntil(#Never == 1, 60000, 500)\n#After = 1\n",
        WorkerState::WaitingForCondition,
    ),
    (
        "in_device",
        "#Before = 1\nrobot0 G01 X10\n#After = 1\n",
        WorkerState::WaitingForDevice,
    ),
];

fn assert_ended_by_cell_fault(rig: &Rig, info: &WorkerInfo, line: u32) {
    assert_eq!(info.state, WorkerState::Faulted, "{}", info.program);
    let error = error_of(info);
    assert_eq!(error.code, "GSR1005", "{}", info.program);
    assert_eq!(error.severity, Severity::Error);
    assert_eq!(error.line, line, "{}", info.program);
    assert!(
        error.message.contains("robot9 timed out"),
        "{}",
        error.message
    );
    // The fault is the cell's own: the worker does not raise it a second time, and it
    // leaves stopping the devices to the supervisor.
    assert!(rig.cell.raised().is_empty());
    assert!(rig.gateway.stops().is_empty());
    assert!(!rig.has("After"));
    assert!(rig.cell.balanced());
    assert_eq!(
        rig.states(&info.program).last(),
        Some(&WorkerState::Faulted)
    );
    assert_eq!(error_outputs(rig, &info.program).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_cell_fault_ends_a_waiting_worker() {
    for (program, source, waiting) in WAITS {
        let rig = Rig::new();
        rig.gateway.on("robot0", "G01 X10", Reply::Hang);
        rig.start(program, source).expect("start");
        rig.wait_state(program, waiting).await;
        tokio::time::sleep(ms(130)).await;

        let started = Instant::now();
        rig.cell.fault_from_outside("robot9 timed out");
        let info = rig.wait_done(program).await;
        assert!(
            started.elapsed() <= ms(200),
            "{program}: {:?}",
            started.elapsed()
        );
        assert_ended_by_cell_fault(&rig, &info, 2);
    }
}

#[tokio::test(start_paused = true)]
async fn a_cell_fault_without_an_event_is_noticed_by_asking() {
    for (program, source, waiting) in WAITS {
        let rig = Rig::new();
        rig.gateway.on("robot0", "G01 X10", Reply::Hang);
        rig.start(program, source).expect("start");
        rig.wait_state(program, waiting).await;
        tokio::time::sleep(ms(130)).await;

        let started = Instant::now();
        rig.cell.fault_silently("robot9 timed out");
        let info = rig.wait_done(program).await;
        assert!(
            started.elapsed() <= ms(200),
            "{program}: {:?}",
            started.elapsed()
        );
        assert_ended_by_cell_fault(&rig, &info, 2);
    }
}

#[tokio::test(start_paused = true)]
async fn a_cell_fault_ends_a_pure_loop() {
    for silent in [false, true] {
        let rig = Rig::new();
        rig.start("spinning", FOREVER_LOOP).expect("start");
        settle().await;
        assert_eq!(
            rig.pool.get("spinning").expect("worker").state,
            WorkerState::Running
        );

        let started = Instant::now();
        if silent {
            rig.cell.fault_silently("robot9 timed out");
        } else {
            rig.cell.fault_from_outside("robot9 timed out");
        }
        // No timer is involved: the loop asks at its next yield point.
        spin_until_done(&rig, &["spinning"]).await;
        assert_eq!(started.elapsed(), Duration::ZERO);
        let info = rig.pool.get("spinning").expect("worker");
        assert_eq!(info.state, WorkerState::Faulted, "silent: {silent}");
        assert_eq!(error_of(&info).code, "GSR1005");
        assert!(rig.cell.raised().is_empty());
        assert!(!rig.has("After"));
        assert!(rig.cell.balanced());
        let spins = rig.num("Spins");
        settle().await;
        assert_eq!(rig.num("Spins"), spins);
    }
}

#[tokio::test(start_paused = true)]
async fn one_device_timeout_ends_every_worker_and_is_raised_once() {
    let rig = Rig::new();
    rig.gateway
        .on("robot0", "G01 X10", Reply::fail(ErrorCode::Timeout));
    rig.gateway.on("robot1", "G01", Reply::Hang);
    rig.start("b_timer", "M98 Pdelay(60000)\n#After = 1\n")
        .expect("start");
    rig.start("c_device", "robot1 G01 X5\n#After = 1\n")
        .expect("start");
    rig.wait_state("b_timer", WorkerState::WaitingForTimer)
        .await;
    rig.wait_state("c_device", WorkerState::WaitingForDevice)
        .await;
    rig.start("d_loop", FOREVER_LOOP).expect("start");
    settle().await;

    // This program's own command times out.
    rig.start("a_culprit", "robot0 G01 X10\n#After = 1\n")
        .expect("start");
    spin_until_done(&rig, &["a_culprit", "b_timer", "d_loop"]).await;
    let c_device = rig.wait_done("c_device").await;

    let culprit = rig.pool.get("a_culprit").expect("worker");
    assert_eq!(culprit.state, WorkerState::Faulted);
    assert_eq!(error_of(&culprit).code, "GSR1004");
    for info in [
        rig.pool.get("b_timer").expect("worker"),
        c_device,
        rig.pool.get("d_loop").expect("worker"),
    ] {
        assert_eq!(info.state, WorkerState::Faulted, "{}", info.program);
        assert_eq!(error_of(&info).code, "GSR1005", "{}", info.program);
    }
    let raised = rig.cell.raised();
    assert_eq!(raised.len(), 1, "{raised:?}");
    assert_eq!(raised[0].program.as_deref(), Some("a_culprit"));
    assert_eq!(raised[0].device.as_deref(), Some("robot0"));
    assert!(!rig.has("After"));
    assert!(rig.cell.balanced());
    assert_eq!(rig.cell.begins().len(), 4);

    // Nothing starts while the cell is faulted; after a reset everything does again.
    let refused = rig.start("a_culprit", "#Again = 1\n").expect_err("faulted");
    assert_eq!(refused.code, ErrorCode::CellFaulted);
    assert!(!rig.has("Again"));
    rig.cell.reset();
    rig.run_ok("a_culprit", "#Again = 1\n").await;
    assert_eq!(rig.num("Again"), 1.0);
    assert!(rig.cell.balanced());
}

#[tokio::test(start_paused = true)]
async fn an_old_fault_announcement_does_not_end_a_new_program() {
    let rig = Rig::new();
    // Fault, reset and start with no pause in between: the pool reads the announcement of
    // the fault only after the new program is running.
    rig.cell.fault_from_outside("robot9 timed out");
    rig.cell.reset();
    rig.start("fresh", "M98 Pdelay(50)\n#Done = 1\n")
        .expect("start");
    let info = rig.wait_done("fresh").await;
    assert_eq!(info.state, WorkerState::Completed, "{:?}", info.error);
    assert_eq!(rig.num("Done"), 1.0);
    assert!(rig.cell.balanced());
}

// ───────────────────────────── Several workers ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn two_programs_run_at_once_and_share_variables() {
    let rig = Rig::new();
    rig.gateway.on("", "G01", Reply::after_ms(10));
    let producer = "#Shared.Count = 0\n\
                    FOR #i = 1 TO 5\n\
                    robot0 G01 X[#i]\n\
                    #Shared.Count = #i\n\
                    M98 Pdelay(10)\n\
                    ENDFOR\n\
                    #Shared.Done = 1\n";
    let consumer = "M98 PwaitUntil(#Shared.Count >= 2, 5000, 5)\n\
                    #Seen.Early = #Shared.Count\n\
                    robot1 G01 Y[#Seen.Early]\n\
                    M98 PwaitUntil(#Shared.Done == 1, 5000, 5)\n\
                    #Seen.Late = #Shared.Count\n\
                    robot1 G01 Y[#Seen.Late]\n";
    rig.start("producer", producer).expect("start producer");
    rig.start("consumer", consumer).expect("start consumer");
    rig.wait_state("consumer", WorkerState::WaitingForCondition)
        .await;

    // Both are running, and the cell knows both.
    let workers = rig.pool.list();
    assert_eq!(
        workers
            .iter()
            .map(|w| w.program.as_str())
            .collect::<Vec<_>>(),
        vec!["consumer", "producer"]
    );
    assert!(workers.iter().all(|w| w.state.is_active()));
    let mut running = rig.cell.state().running;
    running.sort();
    assert_eq!(running, vec!["consumer", "producer"]);
    assert_eq!(rig.cell.state().mode, CellMode::AutoRunning);

    let producer_info = rig.wait_done("producer").await;
    let consumer_info = rig.wait_done("consumer").await;
    assert_eq!(producer_info.state, WorkerState::Completed);
    assert_eq!(consumer_info.state, WorkerState::Completed);
    assert_eq!(rig.num("Seen.Early"), 2.0);
    assert_eq!(rig.num("Seen.Late"), 5.0);

    // Every command carries the program it came from, and each device saw its own program
    // in order.
    let requests = rig.gateway.requests();
    let of = |program: &str| -> Vec<String> {
        requests
            .iter()
            .filter(|request| {
                request.origin
                    == CommandOrigin::Script {
                        program: program.to_string(),
                    }
            })
            .map(|request| format!("{}:{}", request.device, request.text))
            .collect()
    };
    assert_eq!(
        of("producer"),
        vec![
            "robot0:G01 X1",
            "robot0:G01 X2",
            "robot0:G01 X3",
            "robot0:G01 X4",
            "robot0:G01 X5"
        ]
    );
    assert_eq!(of("consumer"), vec!["robot1:G01 Y2", "robot1:G01 Y5"]);
    assert_eq!(requests.len(), 7);
    assert!(!rig.gateway.overlapped());
    assert!(rig.cell.balanced());
    assert_eq!(rig.cell.begins().len(), 2);
    assert_eq!(rig.cell.state().mode, CellMode::Ready);
}

#[tokio::test(start_paused = true)]
async fn one_failing_program_does_not_end_the_others() {
    let rig = Rig::new();
    rig.gateway
        .on("robot1", "G01 X99", Reply::fail(ErrorCode::DeviceRejected));
    rig.start(
        "steady",
        "FOR #i = 1 TO 4\nM98 Pdelay(20)\nENDFOR\n#Steady.Done = 1\n",
    )
    .expect("start");
    let failed = rig.run("clumsy", "robot1 G01 X99\n").await;
    assert_eq!(failed.state, WorkerState::Failed);
    assert!(rig.pool.get("steady").expect("worker").state.is_active());
    let steady = rig.wait_done("steady").await;
    assert_eq!(steady.state, WorkerState::Completed);
    assert_eq!(rig.num("Steady.Done"), 1.0);
    assert!(rig.cell.raised().is_empty());
    assert!(rig.cell.balanced());
}

#[tokio::test(start_paused = true)]
async fn starting_a_running_program_is_refused_as_busy() {
    let rig = Rig::new();
    rig.set_num("Runs", 0.0);
    rig.start("once", "M98 Pdelay(100)\n#Runs = #Runs + 1\n")
        .expect("start");
    rig.wait_state("once", WorkerState::WaitingForTimer).await;
    let error = rig
        .start("once", "#Runs = 100\n")
        .expect_err("already running");
    assert_eq!(error.code, ErrorCode::Busy);
    assert!(error.message.contains("GSR1001"), "{}", error.message);
    // The running worker is untouched.
    assert_eq!(
        rig.pool.get("once").expect("worker").state,
        WorkerState::WaitingForTimer
    );
    let info = rig.wait_done("once").await;
    assert_eq!(info.state, WorkerState::Completed);
    assert_eq!(rig.num("Runs"), 1.0);
    assert_eq!(rig.cell.begins(), vec!["once"]);
    assert!(rig.cell.balanced());

    // Once it ended, the same program starts again.
    rig.run_ok("once", "M98 Pdelay(100)\n#Runs = #Runs + 1\n")
        .await;
    assert_eq!(rig.num("Runs"), 2.0);
    assert_eq!(rig.cell.begins().len(), 2);
    assert!(rig.cell.balanced());
}

// ───────────────────────────── Start ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn an_invalid_program_is_refused_before_the_cell_is_asked() {
    let rig = Rig::new();
    let source = "robot0 G01 X10\nIF #A == 1\n#B = 2\n";
    let analysis = deltax_gscript::analyze(source);
    assert!(!analysis.ok);
    let first = analysis
        .diagnostics
        .iter()
        .find(|d| d.severity == Severity::Error)
        .cloned()
        .expect("a blocking diagnostic");
    assert!(first.code.starts_with("GS1"), "{first:?}");

    let error = rig.start("invalid", source).expect_err("invalid");
    assert_eq!(error.code, ErrorCode::ScriptInvalid);
    assert!(error.message.contains(&first.message), "{}", error.message);

    let events = rig.worker_events("invalid");
    assert_eq!(
        events.iter().map(|w| w.state).collect::<Vec<_>>(),
        vec![WorkerState::Validating, WorkerState::Failed]
    );
    let last = events.last().expect("final event");
    assert_eq!(last.error.as_ref(), Some(&first));
    assert_eq!(last.line, Some(first.line));
    assert!(last.finished_at.is_some());
    assert_eq!(rig.pool.get("invalid").as_ref(), Some(last));
    let errors = error_outputs(&rig, "invalid");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].line, Some(first.line));

    // Nothing ran, nothing was sent, and the cell was never asked.
    assert!(rig.sent().is_empty());
    assert!(rig.cell.begins().is_empty());
    assert!(rig.cell.ends().is_empty());
    assert_eq!(rig.cell.state().mode, CellMode::Ready);

    // Warnings alone do not block a program.
    let warned = "IF 0\nM98 PclearObjects(0)\nENDIF\n#Done = 1\n";
    let analysis = deltax_gscript::analyze(warned);
    assert!(analysis.ok, "{:?}", analysis.diagnostics);
    assert!(analysis
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Warning));
    rig.run_ok("invalid", warned).await;
    assert_eq!(rig.num("Done"), 1.0);
}

#[tokio::test(start_paused = true)]
async fn a_refused_begin_auto_is_reported_and_nothing_runs() {
    let rig = Rig::new();
    rig.cell.refuse_begin(Some(Error::new(
        ErrorCode::Conflict,
        "the cell is recovering",
    )));
    let error = rig
        .start("refused", "robot0 G01 X10\n#After = 1\n")
        .expect_err("refused");
    assert_eq!(
        error,
        Error::new(ErrorCode::Conflict, "the cell is recovering")
    );
    let info = rig.pool.get("refused").expect("worker");
    assert_eq!(info.state, WorkerState::Failed);
    let diagnostic = error_of(&info);
    assert_eq!(diagnostic.code, "GSR1007");
    assert!(diagnostic.message.contains("the cell is recovering"));
    assert_eq!(
        rig.states("refused"),
        vec![WorkerState::Validating, WorkerState::Failed]
    );
    assert!(rig.sent().is_empty());
    assert!(!rig.has("After"));
    // `begin_auto` did not succeed, so there is nothing to end.
    assert!(rig.cell.begins().is_empty());
    assert!(rig.cell.ends().is_empty());

    // A faulted cell refuses with its own error code.
    rig.cell.refuse_begin(None);
    rig.cell.fault_silently("robot9 timed out");
    let error = rig.start("refused", "#After = 1\n").expect_err("faulted");
    assert_eq!(error.code, ErrorCode::CellFaulted);
    assert!(rig.cell.ends().is_empty());

    rig.cell.reset();
    rig.run_ok("refused", "#After = 1\n").await;
    assert!(rig.cell.balanced());
}

#[tokio::test(start_paused = true)]
async fn from_line_starts_there_with_a_fresh_scope() {
    let rig = Rig::new();
    let source = "FUNCTION Twice(x)\n\
                  RETURN #x * 2\n\
                  ENDFUNCTION\n\
                  #A = 1\n\
                  robot0 G01 X1\n\
                  #B = #Twice(4)\n\
                  robot0 G01 X2\n";
    let request = RunRequest {
        from_line: Some(6),
        ..Rig::request("from_line", source)
    };
    rig.pool.start(request).expect("start");
    let info = rig.wait_done("from_line").await;
    assert_eq!(info.state, WorkerState::Completed, "{:?}", info.error);
    // Lines before the start line did not run; definitions are still known.
    assert!(!rig.has("A"));
    assert_eq!(rig.num("B"), 8.0);
    assert_eq!(rig.sent(), vec!["robot0:G01 X2"]);
    assert_eq!(info.line, Some(7));
    let lines: Vec<u32> = rig
        .worker_events("from_line")
        .iter()
        .filter_map(|w| w.line)
        .collect();
    assert!(lines.iter().all(|line| *line >= 6), "{lines:?}");

    // The whole program still has to be valid.
    let request = RunRequest {
        from_line: Some(2),
        ..Rig::request("from_line", "IF 1\n#A = 1\n")
    };
    assert_eq!(
        rig.pool.start(request).expect_err("invalid").code,
        ErrorCode::ScriptInvalid
    );
    assert!(rig.cell.balanced());
}

// ───────────────────────────── Output and variables ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn script_output_is_published_with_its_line() {
    let rig = Rig::new();
    let info = rig
        .run(
            "talk",
            "#Name = \"belt\"\nM98 PlogMessage(\"hello\")\n\nM98 PlogMessage(#Name)\n#Bad = 1 / 0\n",
        )
        .await;
    assert_eq!(info.state, WorkerState::Failed);
    let outputs = rig.outputs("talk");
    let brief: Vec<(OutputLevel, Option<u32>, &str)> = outputs
        .iter()
        .map(|o| (o.level, o.line, o.text.as_str()))
        .collect();
    let error = error_of(&info);
    assert_eq!(error.code, "GSR1002");
    assert_eq!(error.line, 5);
    assert_eq!(
        brief,
        vec![
            (OutputLevel::Print, Some(2), "hello"),
            (OutputLevel::Print, Some(4), "belt"),
            (OutputLevel::Error, Some(5), error.message.as_str()),
        ]
    );
    assert!(outputs.iter().all(|o| o.program == "talk" && o.ts > 0));
    assert_eq!(rig.prints("talk"), vec!["hello", "belt"]);
}

#[tokio::test(start_paused = true)]
async fn named_moves_use_complete_tool_angles_only_on_the_selected_absolute_elbot() {
    let rig = Rig::new();
    for (id, profile, absolute) in [
        ("robot0", "elbot", true),
        ("robot1", "elbot", false),
        ("robot2", "delta", true),
    ] {
        rig.gateway.add_device(id, DeviceKind::Robot);
        rig.gateway.update_device(id, |info| {
            info.config.profile = profile.into();
            info.state.robot = Some(RobotState {
                absolute,
                ..RobotState::default()
            });
        });
    }
    let mut p = Point3::at(1.0, 2.0, 3.0);
    rig.vars.set("Flat", VarValue::Point3(p), true).unwrap();
    p.w = Some(-150.25);
    p.u = Some(0.0);
    rig.vars.set("Partial", VarValue::Point3(p), true).unwrap();
    p.v = Some(88.75);
    rig.vars.set("Pose", VarValue::Point3(p), true).unwrap();
    rig.run_ok(
        "poses",
        "#Speed = 75\nMOVE #Pose F[#Speed]\nMOVETO #Pose\nMOVE #Flat\nMOVE #Partial\n\
         SELECT robot1\nMOVE #Pose\nSELECT robot2\nMOVE #Pose\n",
    )
    .await;
    assert_eq!(
        rig.sent(),
        vec![
            "robot0:G01 X1.000 Y2.000 Z3.000 W-150.250 U0.000 V88.750 F75.000",
            "robot0:G01 X1.000 Y2.000 Z3.000 W-150.250 U0.000 V88.750",
            "robot0:G01 X1.000 Y2.000 Z3.000",
            "robot0:G01 X1.000 Y2.000 Z3.000",
            "robot1:G01 X1.000 Y2.000 Z3.000",
            "robot2:G01 X1.000 Y2.000 Z3.000",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn live_device_state_reads_as_variables() {
    let rig = Rig::new();
    rig.gateway.add_device("robot0", DeviceKind::Robot);
    rig.gateway.add_device("conveyor0", DeviceKind::Conveyor);
    rig.gateway.update_device("robot0", |info| {
        info.state.robot = Some(RobotState {
            homed: HomeState::Homed,
            position: Some(Position {
                x: 12.5,
                y: -30.0,
                z: -280.0,
                ..Position::default()
            }),
            ..RobotState::default()
        });
    });
    rig.gateway.update_device("conveyor0", |info| {
        info.state.conveyor = Some(ConveyorState {
            speed: Some(85.0),
            running: true,
            ..ConveyorState::default()
        });
    });
    // A device the gateway has no live data for falls back to stored variables.
    rig.set_num("robot1.X", 7.0);
    rig.run_ok(
        "state",
        "#Seen.X = #robot0.X\n\
         #Seen.Sum = #robot0.Y + #robot0.Z\n\
         #Seen.Speed = #conveyor0.Speed\n\
         #Seen.Other = #robot1.X\n\
         IF #robot0.Homed == 1\n\
         #Seen.Homed = 1\n\
         ENDIF\n\
         robot0 G01 X[#robot0.X + 1]\n",
    )
    .await;
    assert_eq!(rig.num("Seen.X"), 12.5);
    assert_eq!(rig.num("Seen.Sum"), -310.0);
    assert_eq!(rig.num("Seen.Speed"), 85.0);
    assert_eq!(rig.num("Seen.Other"), 7.0);
    assert_eq!(rig.num("Seen.Homed"), 1.0);
    assert_eq!(rig.sent(), vec!["robot0:G01 X13.5"]);

    // The state is read when the line runs, not when the program starts.
    rig.start(
        "state",
        "M98 PwaitUntil(#robot0.X > 100, 5000, 10)\n#Seen.Moved = #robot0.X\n",
    )
    .expect("start");
    rig.wait_state("state", WorkerState::WaitingForCondition)
        .await;
    rig.gateway.update_device("robot0", |info| {
        if let Some(position) = info.state.robot.as_mut().and_then(|r| r.position.as_mut()) {
            position.x = 150.0;
        }
    });
    let info = rig.wait_done("state").await;
    assert_eq!(info.state, WorkerState::Completed, "{:?}", info.error);
    assert_eq!(rig.num("Seen.Moved"), 150.0);
}

// ───────────────────────────── Language guarantees ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn switch_does_not_fall_through() {
    let rig = Rig::new();
    let source = "#Hits = 0\n\
                  FOR #i = 1 TO 4\n\
                  SWITCH #i\n\
                  CASE 1\n\
                  #Hits = #Hits + 1\n\
                  CASE 2\n\
                  #Hits = #Hits + 10\n\
                  CASE 3\n\
                  #Hits = #Hits + 100\n\
                  DEFAULT\n\
                  #Hits = #Hits + 1000\n\
                  ENDSWITCH\n\
                  ENDFOR\n";
    rig.run_ok("switch", source).await;
    // Each value ran exactly its own branch.
    assert_eq!(rig.num("Hits"), 1111.0);
}

#[tokio::test(start_paused = true)]
async fn loop_control_does_not_cross_a_function() {
    for control in ["BREAK", "CONTINUE"] {
        let rig = Rig::new();
        let source = format!(
            "FUNCTION Escape()\n{control}\nRETURN 1\nENDFUNCTION\n\
             #Rounds = 0\nWHILE #Rounds < 3\n#Rounds = #Rounds + 1\n#R = #Escape()\nENDWHILE\n\
             #After = 1\n"
        );
        // Whether it is caught before the run or in it, the caller's loop is never left
        // or restarted from inside the function.
        let info = rig.run("escape", &source).await;
        assert_eq!(info.state, WorkerState::Failed, "{control}");
        let error = error_of(&info);
        assert!(
            error.message.contains("inside FOR or WHILE"),
            "{control}: {}",
            error.message
        );
        assert!(!rig.has("After"), "{control}");
        assert!(rig.cell.balanced());
    }
}

const REACHABLE: &str = "FUNCTION Reachable(x, y)\n\
                         RETURN #x * #x + #y * #y <= 400 * 400\n\
                         ENDFUNCTION\n\
                         #X = 100\n\
                         #Y = 50\n";

/// The forms the checker accepts run, and give the function's value.
#[tokio::test(start_paused = true)]
async fn functions_run_in_every_form_the_checker_accepts() {
    let rig = Rig::new();
    let source = format!(
        "{REACHABLE}\
         Reachable(#X, #Y)\n\
         #Ok = #Reachable(#X, #Y)\n\
         #Far = Reachable(500, 0)\n\
         IF #Ok THEN #Inline = #Reachable(1, 2)\n\
         assert(#Ok, \"out of reach\")\n\
         IF #Ok THEN robot0 G01 X[#X] Y[#Y]\n"
    );
    assert!(deltax_gscript::analyze(&source).ok);
    rig.run_ok("reach", &source).await;
    assert_eq!(rig.num("Ok"), 1.0);
    assert_eq!(rig.num("Far"), 0.0);
    assert_eq!(rig.num("Inline"), 1.0);
    assert_eq!(rig.sent(), vec!["robot0:G01 X100 Y50"]);
}

/// A function used inside an expression cannot run, so the program is refused before it
/// starts, at the line and column of the call: the checker and the start agree.
#[tokio::test(start_paused = true)]
async fn a_function_inside_an_expression_is_refused_where_it_is_written() {
    let rows = [
        ("assert(Reachable(#X, #Y), \"out of reach\")", 8),
        ("assert(#Reachable(#X, #Y), \"out of reach\")", 8),
        ("IF #Reachable(#X, #Y) THEN robot0 G01 X[#X]", 4),
        ("robot0 G01 X[#X] Z[-300 + Reachable(#X, #Y)]", 27),
    ];
    for (line, column) in rows {
        let rig = Rig::new();
        let source = format!("{REACHABLE}{line}\n");
        let analysis = deltax_gscript::analyze(&source);
        assert!(!analysis.ok, "{line}");
        let found = analysis
            .diagnostics
            .iter()
            .find(|d| d.code == "GS1412")
            .unwrap_or_else(|| panic!("{line}: {:?}", analysis.diagnostics));
        assert_eq!((found.line, found.column), (6, column), "{line}");
        assert!(
            found.message.contains("#Result = #Reachable(...)"),
            "{}",
            found.message
        );

        let error = rig.start("reach", &source).expect_err(line);
        assert_eq!(error.code, ErrorCode::ScriptInvalid, "{line}");
        assert!(error.message.contains(&found.message), "{}", error.message);
        assert!(rig.sent().is_empty(), "{line}");
        assert!(rig.cell.begins().is_empty(), "{line}");
    }
}

#[tokio::test(start_paused = true)]
async fn arithmetic_errors_end_the_program_at_their_line() {
    let rows = [
        ("#A = 1 / 0", "GSR1002"),
        ("#A = 5 % 0", "GSR1002"),
        ("#A = sqrt(-1)", "GSR1002"),
        ("robot0 G01 X[1 / 0]", "GSR1002"),
    ];
    for (line, code) in rows {
        let rig = Rig::new();
        let info = rig
            .run("math", &format!("#Before = 1\n{line}\n#After = 1\n"))
            .await;
        assert_eq!(info.state, WorkerState::Failed, "{line}: {:?}", info.error);
        let error = error_of(&info);
        assert_eq!(error.code, code, "{line}");
        assert_eq!(error.line, 2, "{line}");
        assert_eq!(rig.num("Before"), 1.0);
        assert!(!rig.has("After"), "{line}");
        // Nothing reaches a device from a line that could not be evaluated.
        assert!(rig.sent().is_empty(), "{line}");
        assert!(rig.cell.raised().is_empty());
        assert!(rig.cell.balanced());
    }
}

/// The deepest lines the language allows run on a thread with the stack of an ordinary
/// worker thread (2 MiB), also in an unoptimised build; anything deeper is refused instead
/// of overflowing the stack.
#[test]
fn the_deepest_allowed_lines_fit_a_worker_thread_stack() {
    let chain = "IF 1 THEN ".repeat(8);
    let nested = |depth: usize| format!("{}1{}", "abs(".repeat(depth), ")".repeat(depth));
    let rows: Vec<(String, WorkerState, &str)> = vec![
        (
            format!("{chain}#A = {}\n", nested(60)),
            WorkerState::Completed,
            "",
        ),
        (
            format!("{chain}robot0 G01 X[{}]\n", nested(60)),
            WorkerState::Completed,
            "",
        ),
        (
            format!("{chain}M98 PwaitUntil({} == 1, 100, 5)\n", nested(60)),
            WorkerState::Completed,
            "",
        ),
        (
            format!("#A = {}\n", nested(5_000)),
            WorkerState::Failed,
            "nested too deeply",
        ),
        (
            format!("#A = {}1\n", "-".repeat(5_000)),
            WorkerState::Failed,
            "nested too deeply",
        ),
        (
            format!("{}#A = 1\n", "IF 1 THEN ".repeat(5_000)),
            WorkerState::Failed,
            "chained more than 8 times",
        ),
        // Runaway recursion ends at the call depth limit, with a short call stack.
        (
            "FUNCTION Down(n)\nLOCAL #r = 0\n#r = #Down(#n + 1)\nRETURN #r\nENDFUNCTION\n\
             #R = #Down(0)\n"
                .to_string(),
            WorkerState::Failed,
            "depth exceeds the limit of 200",
        ),
    ];
    let outcomes = std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .start_paused(true)
                .build()
                .expect("runtime");
            runtime.block_on(async move {
                let mut outcomes = Vec::new();
                for (source, state, message) in rows {
                    let rig = Rig::new();
                    let info = rig.run("deep", &source).await;
                    assert!(rig.cell.balanced());
                    outcomes.push((info, state, message));
                }
                outcomes
            })
        })
        .expect("thread")
        .join()
        .expect("no panic");
    for (info, state, message) in outcomes {
        assert_eq!(info.state, state, "{:?}", info.error);
        match info.error {
            Some(error) => {
                assert!(error.message.contains(message), "{}", error.message);
                assert!(error.message.len() < 600, "{}", error.message);
            }
            None => assert!(message.is_empty()),
        }
    }
}

// ───────────────────────────── Extensions ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn extension_errors_follow_the_device_error_rules() {
    let rows = [
        (
            ErrorCode::InvalidArgument,
            WorkerState::Failed,
            "GSR1002",
            0,
        ),
        (ErrorCode::NotFound, WorkerState::Failed, "GSR1002", 0),
        // A camera that sends no picture ends its program only: the cell stays up.
        (ErrorCode::Timeout, WorkerState::Failed, "GSR1002", 0),
        (ErrorCode::Disconnected, WorkerState::Failed, "GSR1002", 0),
        (ErrorCode::CellFaulted, WorkerState::Faulted, "GSR1004", 0),
        (ErrorCode::Quarantined, WorkerState::Faulted, "GSR1004", 0),
    ];
    for (code, state, diagnostic, raised) in rows {
        let extension = FakeExtension::new(&["slowcheck"], move |_, _| {
            Err(Error::new(code, format!("camera said {code:?}")))
        });
        let rig = Rig::with(vec![extension]);
        let info = rig
            .run("feature", "#Before = 1\nM98 Pslowcheck(1)\n#After = 1\n")
            .await;
        assert_eq!(info.state, state, "{code:?}");
        let error = error_of(&info);
        assert_eq!(error.code, diagnostic, "{code:?}");
        assert_eq!(error.line, 2);
        assert!(error.message.contains("camera said"), "{}", error.message);
        assert_eq!(rig.cell.raised().len(), raised, "{code:?}");
        assert!(!rig.has("After"));
        assert!(rig.cell.balanced());
    }
}

#[tokio::test(start_paused = true)]
async fn a_slow_extension_call_can_be_stopped_and_is_ended_by_a_cell_fault() {
    let extension = FakeExtension::slow(&["slowcheck"], ms(60_000), |_, _| Ok(VarValue::Null));
    let rig = Rig::with(vec![extension.clone()]);
    rig.start("slow", "M98 Pslowcheck(1)\n#After = 1\n")
        .expect("start");
    rig.wait_state("slow", WorkerState::WaitingForDevice).await;
    let started = Instant::now();
    let stopped = rig.pool.stop("slow").await.expect("stop");
    assert!(started.elapsed() < ms(50), "{:?}", started.elapsed());
    assert_eq!(stopped.state, WorkerState::Idle);
    assert_eq!(stopped.error, None);

    rig.start("slow", "M98 Pslowcheck(1)\n#After = 1\n")
        .expect("start");
    rig.wait_state("slow", WorkerState::WaitingForDevice).await;
    let started = Instant::now();
    rig.cell.fault_from_outside("robot9 timed out");
    let info = rig.wait_done("slow").await;
    assert!(started.elapsed() <= ms(200), "{:?}", started.elapsed());
    assert_eq!(info.state, WorkerState::Faulted);
    assert_eq!(error_of(&info).code, "GSR1005");
    assert!(rig.cell.raised().is_empty());
    assert!(!rig.has("After"));
    assert_eq!(extension.calls().len(), 2);
    assert!(rig.cell.balanced());
}

#[tokio::test(start_paused = true)]
async fn a_panic_inside_the_interpreter_cannot_leak_the_cell() {
    let extension = FakeExtension::new(&["brokencall"], |_, _| -> Result<VarValue> {
        panic!("a bug in an extension (expected by this test)")
    });
    let rig = Rig::with(vec![extension]);
    let info = rig
        .run("panics", "#Before = 1\nM98 Pbrokencall(1)\n#After = 1\n")
        .await;
    assert_eq!(info.state, WorkerState::Failed);
    let error = error_of(&info);
    assert_eq!(error.code, "GSR1099");
    assert_eq!(error.line, 2);
    assert!(!rig.has("After"));
    assert_eq!(rig.cell.begins(), vec!["panics"]);
    assert_eq!(rig.cell.ends(), vec!["panics"]);
    assert!(rig.cell.raised().is_empty());
    assert_eq!(error_outputs(&rig, "panics").len(), 1);

    // The pool keeps working.
    rig.run_ok("panics", "#Recovered = 1\n").await;
    assert_eq!(rig.num("Recovered"), 1.0);
    assert!(rig.cell.balanced());
}

// ───────────────────────────── Real time ─────────────────────────────

/// Real clock: a loop that runs hundreds of thousands of lines publishes its line at a
/// limited rate, and still stops at once.
#[tokio::test]
async fn line_events_are_coalesced() {
    let rig = Rig::new();
    let started = std::time::Instant::now();
    rig.start("fast_loop", FOREVER_LOOP).expect("start");
    tokio::time::sleep(ms(240)).await;
    let stopping = std::time::Instant::now();
    let stopped = rig.pool.stop("fast_loop").await.expect("stop");
    let stop_took = stopping.elapsed();
    let ran_for = started.elapsed();
    assert_eq!(stopped.state, WorkerState::Idle);
    assert!(stop_took < ms(1000), "the stop took {stop_took:?}");

    let events = rig.worker_events("fast_loop");
    let running: Vec<&WorkerInfo> = events
        .iter()
        .filter(|w| w.state == WorkerState::Running)
        .collect();
    // At most one line event per 33 ms, plus the state change itself.
    let limit = (ran_for.as_millis() / 33) as usize + 2;
    assert!(
        running.len() <= limit,
        "{} line events in {ran_for:?}",
        running.len()
    );
    assert!(running.len() >= 2, "only {} line events", running.len());
    // The first of them is the state change, before any line ran.
    assert!(running.iter().skip(1).all(|w| w.line.is_some()));
    assert!(rig.num("Spins") > 1000.0);
    // The states themselves are never dropped.
    use WorkerState::*;
    assert_eq!(
        rig.states("fast_loop"),
        vec![Validating, Running, Stopping, Idle]
    );
    assert!(rig.cell.balanced());
}

/// Real clock, real threads: a worker stuck in a call that cannot be interrupted is given
/// up after the stop limit, and the cell is released when the call finally returns.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_worker_that_cannot_be_interrupted_is_abandoned_within_the_stop_limit() {
    let extension = FakeExtension::new(&["blockcall"], |_, _| {
        std::thread::sleep(ms(3000));
        Ok(VarValue::Null)
    });
    let rig = Rig::with(vec![extension.clone()]);
    rig.start("stuck", "#Before = 1\nM98 Pblockcall(1)\n#After = 1\n")
        .expect("start");
    while extension.calls().is_empty() {
        tokio::time::sleep(ms(5)).await;
    }

    let started = std::time::Instant::now();
    let stopped = rig.pool.stop("stuck").await.expect("stop");
    let took = started.elapsed();
    assert!(took >= ms(1900), "the stop returned after {took:?}");
    assert!(took < ms(2900), "the stop returned after {took:?}");
    assert_eq!(stopped.state, WorkerState::Failed);
    let error = error_of(&stopped);
    assert_eq!(error.code, "GSR1006");
    assert_eq!(error.line, 2);
    assert!(error.message.contains("abandoned"), "{}", error.message);

    // The call returns later: the cell is released then, and the report does not change.
    for _ in 0..400 {
        if rig.cell.balanced() {
            break;
        }
        tokio::time::sleep(ms(10)).await;
    }
    assert!(rig.cell.balanced());
    assert_eq!(rig.cell.ends(), vec!["stuck"]);
    assert_eq!(rig.pool.get("stuck"), Some(stopped));
    assert!(!rig.has("After"));
    assert_eq!(
        rig.states("stuck").last(),
        Some(&WorkerState::Failed),
        "{:?}",
        rig.states("stuck")
    );

    // The pool is usable again.
    rig.run_ok("stuck", "#Recovered = 1\n").await;
    assert_eq!(rig.num("Recovered"), 1.0);
}

// ───────────────────────────── Robustness ─────────────────────────────

/// Small deterministic generator: no dependency, the same programs on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.roll(items.len())]
    }
}

const EXPRESSIONS: &[&str] = &[
    "1",
    "0",
    "-2.5",
    "#A",
    "#B + 1",
    "#A * #B",
    "1 / 0",
    "7 % 0",
    "#Undefined",
    "\"text\"",
    "sqrt(-1)",
    "(1 + 2) * 3",
    "#P.X",
    "#P",
    "abs(#A)",
    "#A == 1",
    "#A != #B",
    "#A && 0",
    "#A || 1",
    "!#A",
    "-#A",
    "1e308 * 10",
    "min(1)",
    "max(1, 2, 3)",
    "atan2(1, 0)",
    "round(#A / 3)",
    "pow(2, 2000)",
    "log(0)",
    "#F1(1)",
    "#T.Found",
    "#List.0.X",
    "#robot0.X",
    "\"a\" == \"a\"",
    "#A < 3",
];

const SIMPLE: &[&str] = &[
    "#A = @",
    "#B = @",
    "#A = #A + 1",
    "#P = (10, 20, 30)",
    "#P = \"1,2,3\"",
    "#P.X = @",
    "#List.0.X = @",
    "#R = #F1(@)",
    "#R = #F2(@, @)",
    "F1(@)",
    "LABEL L1",
    "JUMP L1",
    "N10 #A = @",
    "GOTO 10",
    "M98 P2000",
    "M99",
    "BREAK",
    "CONTINUE",
    "RETURN @",
    "RETURN",
    "LOCAL #L = @",
    "M98 Pdelay(@)",
    "M98 Pdelay(5)",
    "M98 PwaitUntil(@, 40, 5)",
    "M98 PwaitUntil(#A > 2, 30, 5, \"too slow\")",
    "M98 Passert(@, \"expected\")",
    "M98 PlogMessage(@)",
    "logMessage(\"hello\")",
    "M98 Psend(robot0, \"G28\", #R, 100)",
    "M98 Psend(device0, #Cmd)",
    "M98 PsyncDelay(robot0, 10)",
    "M98 PclearObjects(0)",
    "M98 PclaimObject(0, #T, #O, 0, 1, 0, 1)",
    "M98 PcompleteObject(0, #T.UID, #O)",
    "M98 PcaptureAndDetect(0)",
    "M98 PupdateTracking",
    "M98 PsyncConveyor",
    "#G = #GetObjectInArea(0, X_MIN=-1, X_MAX=1)",
    "#M = #Matrix.Map(1, 2)",
    "#C = #cloudPointGetCount()",
    "robot0 G01 X[@]",
    "G01 X1 Y[#A] F[@]",
    "G01 X1",
    "G28",
    "conveyor0 M311 [#A]",
    "M311 50",
    "SELECT robot1",
    "SELECT conveyor1",
    "SYNC robot0 (1, 2, 3)",
    "SYNC robot0 #P",
    "MOVE #P",
    "MOVE #P Z-10 F100",
    "G04 P10",
    "IF @ THEN BREAK",
    "IF @ THEN CONTINUE",
    "IF @ THEN JUMP L1",
    "IF @ THEN M99",
    "IF @ THEN RETURN 1",
    "IF @ THEN #A = @",
    "IF @ THEN IF @ THEN robot0 G01 X[@]",
    "IF @ THEN M98 Pdelay(3)",
    "; a comment",
    "",
];

fn fill(template: &str, dice: &mut Dice) -> String {
    let mut out = String::new();
    for ch in template.chars() {
        if ch == '@' {
            out.push_str(dice.pick(EXPRESSIONS));
        } else {
            out.push(ch);
        }
    }
    out
}

/// A program with balanced blocks; statements inside are random.
fn block(dice: &mut Dice, depth: usize, lines: &mut Vec<String>) {
    let count = 1 + dice.roll(4);
    for _ in 0..count {
        let kind = if depth >= 3 { 0 } else { dice.roll(10) };
        match kind {
            5 => {
                lines.push(fill("IF @", dice));
                block(dice, depth + 1, lines);
                if dice.roll(2) == 0 {
                    lines.push(fill("ELIF @", dice));
                    block(dice, depth + 1, lines);
                }
                if dice.roll(2) == 0 {
                    lines.push("ELSE".to_string());
                    block(dice, depth + 1, lines);
                }
                lines.push("ENDIF".to_string());
            }
            6 => {
                let header = dice.pick(&[
                    "FOR #i = 1 TO 3",
                    "FOR #i = @ TO @",
                    "FOR #i = 3 TO 1 STEP -1",
                    "FOR #i = 1 TO 5 STEP @",
                    "FOR EACH #It IN #List",
                ]);
                lines.push(fill(header, dice));
                block(dice, depth + 1, lines);
                lines.push("ENDFOR".to_string());
            }
            7 => {
                let header = dice.pick(&["WHILE @", "WHILE #A < 3", "WHILE 1", "WHILE"]);
                lines.push(fill(header, dice));
                block(dice, depth + 1, lines);
                lines.push("ENDWHILE".to_string());
            }
            8 => {
                lines.push(fill("SWITCH @", dice));
                for case in ["CASE 1", "CASE \"text\"", "CASE 0"] {
                    if dice.roll(3) > 0 {
                        lines.push(case.to_string());
                        block(dice, depth + 1, lines);
                    }
                }
                if dice.roll(2) == 0 {
                    lines.push("DEFAULT".to_string());
                    block(dice, depth + 1, lines);
                }
                lines.push("ENDSWITCH".to_string());
            }
            _ => lines.push(fill(dice.pick(SIMPLE), dice)),
        }
    }
}

fn random_program(dice: &mut Dice) -> String {
    let mut lines = Vec::new();
    if dice.roll(3) > 0 {
        lines.push("FUNCTION F1(a)".to_string());
        block(dice, 1, &mut lines);
        lines.push("ENDFUNCTION".to_string());
    }
    if dice.roll(3) == 0 {
        lines.push("FUNCTION F2(a, b)".to_string());
        block(dice, 2, &mut lines);
        lines.push("RETURN #a + #b".to_string());
        lines.push("ENDFUNCTION".to_string());
    }
    block(dice, 0, &mut lines);
    if dice.roll(3) == 0 {
        lines.push("GOTO 9000".to_string());
        lines.push("O2000".to_string());
        block(dice, 2, &mut lines);
        lines.push("M99".to_string());
        lines.push("N9000 #Done = 1".to_string());
    }
    lines.join("\n") + "\n"
}

/// Whatever a program that passes validation does, the interpreter ends it in an orderly
/// way: completed, failed with a runtime diagnostic, or stopped. Never an internal error,
/// and the cell is always released.
#[tokio::test(start_paused = true)]
async fn random_valid_programs_never_break_the_interpreter() {
    let features = [
        "updatetracking",
        "captureanddetect",
        "claimobject",
        "completeobject",
        "clearobjects",
        "getobjectinarea",
        "cloudpointgetcount",
    ];
    let mut dice = Dice(0x2545_F491_4F6C_DD1D);
    let mut ran = 0;
    let mut outcomes = std::collections::BTreeMap::<String, u32>::new();
    for round in 0..2000 {
        let source = random_program(&mut dice);
        if !deltax_gscript::analyze(&source).ok {
            continue;
        }
        let answers = std::sync::atomic::AtomicU64::new(round);
        let extension = FakeExtension::new(&features, move |name, _| {
            let turn = answers.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(match (name, turn % 4) {
                (_, 0) => VarValue::Null,
                ("claimobject" | "getobjectinarea", _) => VarValue::Map(
                    [
                        ("Found".to_string(), VarValue::Number(1.0)),
                        ("UID".to_string(), VarValue::Number(7.0)),
                        ("X".to_string(), VarValue::Number(12.0)),
                    ]
                    .into_iter()
                    .collect(),
                ),
                (_, 1) => VarValue::Number(3.0),
                (_, 2) => VarValue::Text("text".to_string()),
                _ => VarValue::Bool(true),
            })
        });
        let rig = Rig::with(vec![extension]);
        rig.set_num("A", (round % 5) as f64);
        rig.set_num("B", 2.0);
        // What the analyzer accepts, the pool starts.
        if let Err(error) = rig.start("fuzz", &source) {
            panic!("{error:?}\n{source}");
        }
        ran += 1;
        // Drive the clock by hand: a program that never sleeps keeps it from moving.
        for _ in 0..12 {
            settle().await;
            if !rig.pool.get("fuzz").expect("worker").state.is_active() {
                break;
            }
            tokio::time::advance(ms(25)).await;
        }
        let info = rig.pool.stop("fuzz").await.expect("stop");
        settle().await;
        assert!(!info.state.is_active(), "{info:?}\n{source}");
        assert_ne!(info.state, WorkerState::Faulted, "{info:?}\n{source}");
        match &info.error {
            Some(error) => {
                assert_eq!(info.state, WorkerState::Failed, "{source}");
                assert!(
                    error.code == "GSR1002" || error.code == "GSR1003",
                    "{error:?}\n{source}"
                );
                assert!(error.line >= 1 && error.line as usize <= source.lines().count());
            }
            None => assert!(
                matches!(info.state, WorkerState::Completed | WorkerState::Idle),
                "{info:?}\n{source}"
            ),
        }
        assert!(rig.cell.balanced(), "{source}");
        assert!(rig.cell.raised().is_empty(), "{source}");
        assert_eq!(rig.gateway.pending(), 0, "{source}");
        *outcomes.entry(format!("{:?}", info.state)).or_default() += 1;
    }
    // The generator is only useful while it produces programs of every kind.
    assert!(ran > 200, "only {ran} programs passed validation");
    for (state, at_least) in [("Completed", 50), ("Failed", 50), ("Idle", 3)] {
        assert!(
            outcomes.get(state).copied().unwrap_or(0) >= at_least,
            "{outcomes:?}"
        );
    }
}

// ───────────────────────────── Speed limit ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn a_move_slowed_by_the_speed_limit_is_reported_once() {
    let rig = Rig::new();
    // The device layer holds every move to 50 mm/s, as the speed limit does.
    rig.gateway.rewrite(|line| match line.find(" F") {
        Some(at) if line.starts_with("G01") => format!("{} F50", &line[..at]),
        _ => line.to_string(),
    });
    rig.run_ok(
        "capped",
        "#Speed = 800\nrobot0 G01 Z-300 F[#Speed]\nrobot0 G01 X10 F[#Speed]\nrobot0 G01 X0 F20\n",
    )
    .await;
    let warnings: Vec<WorkerOutput> = rig
        .outputs("capped")
        .into_iter()
        .filter(|output| output.level == OutputLevel::Warning)
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].line, Some(2));
    assert!(
        warnings[0]
            .text
            .starts_with("Speed limit: F800 was sent as F50."),
        "{}",
        warnings[0].text
    );
}

#[tokio::test(start_paused = true)]
async fn moves_sent_as_asked_say_nothing_about_the_speed() {
    let rig = Rig::new();
    rig.run_ok("free", "robot0 G01 Z-300 F800\nrobot0 G01 X10\n")
        .await;
    assert!(rig
        .outputs("free")
        .iter()
        .all(|output| output.level != OutputLevel::Warning));
}

// ───────────────────────────── Unset variables in G-code ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn a_point_not_taught_is_named_in_the_error_and_nothing_is_sent() {
    let rig = Rig::new();
    rig.gateway.on("", "", Reply::after_ms(1));
    let error = rig
        .run_failed(
            "untaught",
            "#Z = -300\nrobot0 G01 X[#Park.X] Y[#Park.Y] Z[#Z]\n",
        )
        .await;
    assert!(
        error.contains("#Park.X has no value") && error.contains("Taught points"),
        "{error}"
    );
    // Copied through another variable first: still the point that is missing.
    let error = rig
        .run_failed("untaught_copy", "#BX = #Bin1.X\nrobot0 G01 X[#BX]\n")
        .await;
    assert!(error.contains("#Bin1.X has no value"), "{error}");
    // A part read from a list that had none: not a point to teach.
    let error = rig
        .run_failed(
            "no_part",
            "#Items.P.Found = 0\nrobot0 G01 X[#Items.P.X] Y[#Items.P.Y]\n",
        )
        .await;
    assert!(
        error.contains("no part was found for Items.P") && !error.contains("Taught points"),
        "{error}"
    );
    // A plain variable never set.
    let error = rig.run_failed("unset", "robot0 G01 X[#Speedy]\n").await;
    assert!(error.contains("#Speedy has no value"), "{error}");
    // Text that is not a number stays the usual error.
    let error = rig
        .run_failed("text", "#Word = \"abc\"\nrobot0 G01 X[#Word]\n")
        .await;
    assert!(error.contains("requires a finite number"), "{error}");
    assert!(rig.gateway.log().is_empty(), "{:?}", rig.gateway.log());
}

/// A list of points as the app's Tray / pallet tool stores it.
fn tray(points: &[(f64, f64, f64)]) -> VarValue {
    VarValue::List(
        points
            .iter()
            .map(|&(x, y, z)| VarValue::Point3(Point3::at(x, y, z)))
            .collect(),
    )
}

#[tokio::test(start_paused = true)]
async fn an_item_of_a_list_is_read_by_a_counter() {
    let rig = Rig::new();
    rig.gateway.on("", "", Reply::after_ms(1));
    rig.vars
        .set(
            "Tray",
            tray(&[(0.0, 0.0, -380.0), (20.0, 0.0, -380.0), (40.0, 5.5, -381.0)]),
            true,
        )
        .expect("list stored");
    let source = "FOR #N = 0 TO (#Tray.Count - 1)\n\
                  robot0 G01 X[#Tray.#N.X] Y[#Tray.#N.Y] Z[#Tray.#N.Z + 10]\n\
                  ENDFOR\n\
                  #Pick = 2\n\
                  #Got = #Tray.#Pick.Y\n\
                  IF #Tray.#Pick.X > 30 THEN #Far = 1\n\
                  #Sum = #Tray.#Pick.X + #Tray.0.X + #Tray.#Pick.Z\n";
    assert_eq!(deltax_gscript::analyze(source).diagnostics, vec![]);
    rig.run_ok("indexed", source).await;
    assert_eq!(
        rig.sent(),
        vec![
            "robot0:G01 X0 Y0 Z-370",
            "robot0:G01 X20 Y0 Z-370",
            "robot0:G01 X40 Y5.5 Z-371",
        ]
    );
    assert_eq!(rig.num("Got"), 5.5);
    assert_eq!(rig.num("Far"), 1.0);
    assert_eq!(rig.num("Sum"), 40.0 - 381.0);
}

#[tokio::test(start_paused = true)]
async fn an_item_past_the_end_of_a_list_is_named_in_the_error() {
    let rig = Rig::new();
    rig.gateway.on("", "", Reply::after_ms(1));
    rig.vars
        .set(
            "Tray",
            tray(&[(0.0, 0.0, -380.0), (20.0, 0.0, -380.0)]),
            true,
        )
        .expect("list stored");
    let error = rig
        .run_failed("past", "#N = 2\nrobot0 G01 X[#Tray.#N.X]\n")
        .await;
    assert!(
        error.contains("#Tray.2.X has no value") && error.contains("2 items, numbered 0 to 1"),
        "{error}"
    );
    // A counter that is not a whole number, or not set at all, finds nothing either.
    let error = rig
        .run_failed("half", "#N = 0.5\nrobot0 G01 X[#Tray.#N.X]\n")
        .await;
    assert!(error.contains("#Tray.N.X has no value"), "{error}");
    let error = rig.run_failed("unset", "robot0 G01 X[#Tray.#K.X]\n").await;
    assert!(error.contains("#Tray.K.X has no value"), "{error}");
    assert!(rig.gateway.log().is_empty(), "{:?}", rig.gateway.log());
}

#[tokio::test(start_paused = true)]
async fn for_each_walks_a_list_of_points() {
    let rig = Rig::new();
    rig.gateway.on("", "", Reply::after_ms(1));
    rig.vars
        .set(
            "Tray",
            tray(&[
                (0.0, 0.0, -380.0),
                (20.0, 0.0, -380.0),
                (20.0, 20.0, -380.0),
            ]),
            true,
        )
        .expect("list stored");
    let source = "#Lift = 20\n\
                  FOR EACH #Place IN #Tray\n\
                  robot0 G01 X[#Place_current_X] Y[#Place_current_Y] Z[#Place_current_Z + #Lift]\n\
                  robot0 G01 Z[#Place_current_Z]\n\
                  ENDFOR\n";
    rig.run_ok("each", source).await;
    assert_eq!(
        rig.sent(),
        vec![
            "robot0:G01 X0 Y0 Z-360",
            "robot0:G01 Z-380",
            "robot0:G01 X20 Y0 Z-360",
            "robot0:G01 Z-380",
            "robot0:G01 X20 Y20 Z-360",
            "robot0:G01 Z-380",
        ]
    );
    assert_eq!(rig.num("Place"), 2.0);
}

#[tokio::test(start_paused = true)]
async fn finish_waits_for_a_robot_move_without_abandoning_it_or_sending_more() {
    for command in ["G01 X20", "G07 X1", "G90", "G04 P200", "G02 X5 Y0 I5 J0"] {
        let rig = Rig::new();
        rig.gateway.on("robot0", command, Reply::after_ms(5000));
        rig.start("end", &format!("robot0 {command}\nrobot0 G01 X30\n"))
            .unwrap();
        rig.wait_sent(1).await;
        rig.pool.finish_program("end").unwrap();
        rig.pool.finish_program("end").unwrap();
        tokio::time::advance(ms(3000)).await;
        assert_eq!(rig.pool.get("end").unwrap().state, WorkerState::Stopping);
        assert_eq!(rig.gateway.pending(), 1);
        tokio::time::advance(ms(2100)).await;
        assert_eq!(rig.wait_done("end").await.state, WorkerState::Idle);
        assert_eq!(rig.sent().len(), 1);
        assert_eq!(rig.gateway.pending(), 0);
        assert!(rig.gateway.stops().is_empty());
        assert!(rig.cell.balanced());
    }
}

#[tokio::test(start_paused = true)]
async fn stop_all_and_cell_fault_override_finish() {
    for fault in [false, true] {
        let rig = Rig::new();
        rig.gateway.on("robot0", "G01 X20", Reply::Hang);
        rig.start("end", "robot0 G01 X20\nrobot0 G01 X30").unwrap();
        rig.wait_sent(1).await;
        rig.pool.finish_program("end").unwrap();
        settle().await;
        if fault {
            rig.cell.fault_from_outside("cell fault");
            assert_eq!(rig.wait_done("end").await.state, WorkerState::Faulted);
        } else {
            rig.pool.stop_all().await;
            assert_eq!(rig.wait_done("end").await.state, WorkerState::Idle);
            assert_eq!(rig.gateway.stops(), vec!["robot0"]);
        }
        assert_eq!(rig.sent().len(), 1);
    }
}
