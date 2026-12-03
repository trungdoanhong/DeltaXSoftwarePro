//! Delta X 2: scripted sessions from `docs/reference/devices/robot-x2.md`,
//! `robot-useful-commands.md` and the timing review, run under paused time.

mod common;

use common::*;
use deltax_contract::ErrorCode;
use deltax_sim::Simulator;
use std::time::Duration;
use tokio::time::Instant;

const OUTSIDE: &str = "Unknown:DesiredPoint is outside the moving area!";

/// The sessions below are scripted from the maker's site, which shows `Position` lettered
/// and an `Infor` answer. A real Delta X 2 on USB does neither (the simulator's defaults
/// follow it; see `what_a_real_delta_x_2_answers`).
const SITE: &str = "delta-x-2?position=lettered&infor=reply";

fn site(options: &str) -> String {
    format!("{SITE}&{options}")
}

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Seconds a Delta X 2 needs for `dist` mm at speed `f`, acceleration `a` and begin/end
/// speed `edge` (trapezoid, or a triangle when the move is too short to reach `f`).
fn move_secs(dist: f64, f: f64, a: f64, edge: f64) -> f64 {
    let dist = dist.abs();
    let ramps = (f * f - edge * edge) / a;
    if ramps <= dist {
        2.0 * (f - edge) / a + (dist - ramps) / f
    } else {
        2.0 * ((a * dist + edge * edge).sqrt() - edge) / a
    }
}

/// The reply of a move comes this long before the move ends.
const EARLY: f64 = 0.05;

#[tokio::test(start_paused = true)]
async fn arduino_tutorial_sequence() {
    let (simulator, mut host) = start(SITE, false);
    host.exchange("IsDelta", "YesDelta").await;
    let home_z = number(&simulator.snapshot(), "/position/z");
    assert_close(home_z, -238.0, 0.01);

    // Initialisation list of the tutorial.
    assert_secs(host.timed("G28", "Ok").await, 0.6, TICK);
    // M203 is ignored by the firmware: the moves keep the default 600 mm/s.
    host.exchange("M203 S500", "Ok").await;
    host.exchange("M204 A5000", "Ok").await;
    host.exchange("M205 S40", "Ok").await;
    host.exchange("M360 E0", "Ok").await;
    let down = move_secs(-300.0 - home_z, 600.0, 5000.0, 40.0);
    assert_secs(
        host.timed("G01 X0 Y0 Z-300", "Ok").await,
        down - EARLY,
        TICK,
    );

    // Drawing list. The robot is still finishing the previous move for 50 ms, so `M03` is
    // answered when that move really ends.
    assert_secs(host.timed("M03", "Ok").await, EARLY, TICK);
    assert_eq!(simulator.snapshot()["outputs"]["tool"], true);
    let approach = move_secs((50f64 * 50.0 + 20.0 * 20.0).sqrt(), 600.0, 5000.0, 40.0);
    assert_secs(
        host.timed("G01 X50 Y0 Z-320", "Ok").await,
        approach - EARLY,
        TICK,
    );
    // A half turn of radius 50 mm; it starts 50 ms after it was sent.
    let half_turn = move_secs(std::f64::consts::PI * 50.0, 600.0, 5000.0, 40.0);
    assert_secs(
        host.timed("G02 X-50 Y0 I-50 J0", "Ok").await,
        half_turn,
        TICK,
    );
    assert_secs(host.timed("M05", "Ok").await, EARLY, TICK);
    assert_eq!(simulator.snapshot()["outputs"]["tool"], false);
    host.exchange("Position", "X-50 Y0 Z-320 W0").await;
    host.exchange("G01 X0 Y0 Z-300", "Ok").await;
    tokio::time::sleep(ms(60)).await;
    host.exchange("Position", "X0 Y0 Z-300 W0").await;
    assert_eq!(simulator.snapshot()["robot"]["movesCompleted"], 4);
}

#[tokio::test(start_paused = true)]
async fn queries_use_the_lettered_form() {
    let (simulator, mut host) = start(SITE, false);
    // No homing is needed: the robot takes its power-on pose for the home pose.
    host.exchange("Position", "X0 Y0 Z-238 W0").await;
    host.exchange("PositionOffset", "X0 Y0 Z-238").await;
    host.exchange("Angle", "X-33.47 Y-33.47 Z-33.47").await;
    host.exchange("G93", "0.00,0.00,-238.00").await;
    host.exchange("IMEI", "0004-0000-0000-0012").await;
    host.exchange("HTs", "000").await;
    host.exchange("DeltaState", "Free").await;
    assert_eq!(
        host.ask_lines("Infor", 4).await,
        [
            "@Delta X Robotics",
            "Main_board_version: V1.0",
            "Firmware_version: 1.0",
            "Model: DELTA_X_2",
        ]
    );
    assert_eq!(simulator.snapshot()["homed"], false);
    host.exchange("G28", "Ok").await;
    host.exchange("HTs", "111").await;
    assert_eq!(simulator.snapshot()["homed"], true);

    host.exchange("M504 E0", "Ok").await; // replies at the end of a move from here on
    host.exchange("G01 X30.4 Y90 Z-300", "Ok").await;
    host.exchange("Position", "X30.4 Y90 Z-300 W0").await;
    host.exchange("G01 W90", "Ok").await;
    host.exchange("Position", "X30.4 Y90 Z-300 W90").await;
    host.exchange("G6 X0 Y0 Z0", "Ok").await;
    host.exchange("Angle", "X0 Y0 Z0").await;
    // Site example: `M206 X20 Y-10 Z30`.
    host.exchange("M206 X20 Y-10 Z30", "Ok").await;
    host.exchange("G01 X0 Y0 Z-330", "Ok").await;
    host.exchange("Position", "X20 Y-10 Z-300 W90").await;
    host.exchange("PositionOffset", "X0 Y0 Z-330").await;
    host.exchange("G93", "20.00,-10.00,-300.00").await;
    // Data replies are not followed by `Ok`.
    host.expect_silence(ms(500)).await;
}

#[tokio::test(start_paused = true)]
async fn ok_comes_early_unless_m504_e0() {
    let (simulator, mut host) = start(SITE, false);
    let home_z = number(&simulator.snapshot(), "/position/z");
    let down = move_secs(-300.0 - home_z, 600.0, 7000.0, 40.0);
    let begin = Instant::now();
    host.exchange("G01 Z-300", "Ok").await;
    assert_secs(begin.elapsed(), down - EARLY, TICK);
    // Between the reply and the end of the move the robot reports `Almostdone` and is not
    // at the target yet; a queued command runs when the move has really ended.
    host.exchange("DeltaState", "Almostdone").await;
    assert_eq!(simulator.snapshot()["moving"], true);
    host.exchange("G93", "0.00,0.00,-300.00").await;
    assert_secs(begin.elapsed(), down, TICK);
    host.exchange("DeltaState", "Free").await;

    // A move shorter than 50 ms is answered as soon as it starts.
    let short = host.timed("G01 X1", "Ok").await;
    assert!(short < ms(1), "took {short:?}");
    host.exchange("DeltaState", "Almostdone").await;
    tokio::time::sleep(ms(50)).await;
    host.exchange("DeltaState", "Free").await;

    // `M504 E0` moves the reply to the end of the move, `M504 E1` back.
    let across = move_secs(100.0, 600.0, 7000.0, 40.0);
    host.exchange("M504 E0", "Ok").await;
    assert_secs(host.timed("G01 X101", "Ok").await, across, TICK);
    host.exchange("Position", "X101 Y0 Z-300 W0").await;
    host.exchange("M504 E1", "Ok").await;
    assert_secs(host.timed("G01 X1", "Ok").await, across - EARLY, TICK);
    // While it moves the state is `Running`, during a dwell `Wait`.
    tokio::time::sleep(ms(100)).await;
    host.send("G01 X101").await;
    tokio::time::sleep(ms(20)).await;
    host.exchange("DeltaState", "Running").await;
    host.expect("Ok").await;
    host.send("G4 P500").await;
    tokio::time::sleep(ms(100)).await;
    host.exchange("DeltaState", "Wait").await;
    host.expect("Ok").await;
}

#[tokio::test(start_paused = true)]
async fn only_f_belongs_to_a_move() {
    let (simulator, mut host) = start(SITE, true);
    let motion = |simulator: &Simulator| simulator.snapshot()["motion"].clone();
    // Timing review: defaults A7000 and begin/end speed 40.
    assert_eq!(motion(&simulator)["a"], 7000.0);
    assert_eq!(motion(&simulator)["s"], 40.0);
    // A, J and E on a move line are ignored; F is sticky.
    host.exchange("G01 Z-300 F200 A1 J5 E7", "Ok").await;
    assert_eq!(motion(&simulator)["f"], 200.0);
    assert_eq!(motion(&simulator)["a"], 7000.0);
    host.exchange("G01 F450", "Ok").await;
    assert_eq!(motion(&simulator)["f"], 450.0);
    // M203 is answered and changes nothing: the firmware's handler is empty.
    host.exchange("M203 S100", "Ok").await;
    assert_eq!(motion(&simulator)["f"], 450.0);
    // The speed is limited to 900 mm/s, the acceleration to 30000 mm/s².
    host.exchange("G01 F5000", "Ok").await;
    assert_eq!(motion(&simulator)["f"], 900.0);
    host.exchange("M204 A50000", "Ok").await;
    assert_eq!(motion(&simulator)["a"], 30000.0);
    host.exchange("M205 S25", "Ok").await;
    assert_eq!(motion(&simulator)["s"], 25.0);
    assert_eq!(motion(&simulator)["e"], 25.0);

    // `S` on a move line switches the tool on and is answered at once.
    tokio::time::sleep(ms(100)).await;
    host.exchange("G01 F100", "Ok").await;
    let begin = Instant::now();
    host.exchange("G01 X50 S128", "Ok").await;
    assert!(begin.elapsed() < ms(1));
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["outputs"]["tool"], true);
    assert_eq!(snapshot["outputs"]["toolValue"], 128.0);
    assert_eq!(snapshot["moving"], true);
    // No second `Ok` for that move; the next command is answered when it has ended.
    host.exchange("G93", "50.00,0.00,-300.00").await;
    assert_secs(begin.elapsed(), move_secs(50.0, 100.0, 30000.0, 25.0), TICK);
    host.expect_silence(ms(500)).await;
    // Site: a bare `M03` equals `M03 S255`.
    host.exchange("M05", "Ok").await;
    host.exchange("M03", "Ok").await;
    assert_eq!(simulator.snapshot()["outputs"]["toolValue"], 255.0);
    host.exchange("M04 S10", "Ok").await;
    assert_eq!(simulator.snapshot()["outputs"]["toolValue"], 10.0);
}

#[tokio::test(start_paused = true)]
async fn queueing_relative_moves_and_dwell() {
    let (simulator, mut host) = start(&site("ok=end"), true);
    host.exchange("G01 F100", "Ok").await;
    host.exchange("M204 A1000", "Ok").await;
    host.exchange("M205 S0", "Ok").await;
    host.exchange("G01 X0 Y0 Z-300", "Ok").await;
    // Same exact profile as the Delta X 3 tests: 10 mm in 0.2 s, 0.1 s per further 10 mm.
    let begin = Instant::now();
    for line in [
        "G91",
        "G01 X10",
        "G01 X20 Y0",
        "G4 P250",
        "G90",
        "G01 X0",
        "G93",
    ] {
        host.send(line).await;
    }
    tokio::time::sleep(ms(1)).await;
    assert_eq!(simulator.snapshot()["queueLength"], 6);
    host.expect("Ok").await; // G91
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 0.2, TICK);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 0.5, TICK);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 0.75, TICK);
    host.expect("Ok").await; // G90
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 1.15, TICK);
    host.expect("0.00,0.00,-300.00").await;
    // A dwell without a time is not answered.
    host.expect_no_reply("G4", ms(1000)).await;
    // Moves shorter than 0.2 mm do not move (timing review) and are answered at once.
    host.exchange("G01 X0.1", "Ok").await;
    host.exchange("Position", "X0 Y0 Z-300 W0").await;
}

#[tokio::test(start_paused = true)]
async fn arcs_and_splines() {
    let (_simulator, mut host) = start(&site("ok=end"), true);
    host.exchange("G01 F100", "Ok").await;
    host.exchange("M204 A1000", "Ok").await;
    host.exchange("M205 S0", "Ok").await;
    host.exchange("G01 X50 Y0 Z-320", "Ok").await;
    let arc = |turn: f64| 0.2 + (turn * std::f64::consts::TAU * 50.0 - 10.0) / 100.0;
    // Site: G2 is clockwise on this robot, so X50 Y0 → X0 Y50 around the origin is the
    // long way round, and G3 back the long way too.
    assert_secs(
        host.timed("G02 X0 Y50 I-50 J0", "Ok").await,
        arc(0.75),
        TICK,
    );
    host.exchange("Position", "X0 Y50 Z-320 W0").await;
    assert_secs(
        host.timed("G03 X50 Y0 I0 J-50", "Ok").await,
        arc(0.75),
        TICK,
    );
    // Counter-clockwise is the short way from X50 Y0 to X0 Y50.
    assert_secs(
        host.timed("G03 X0 Y50 I-50 J0", "Ok").await,
        arc(0.25),
        TICK,
    );
    // Site examples.
    host.exchange("G01 X50 Y0", "Ok").await;
    assert_secs(
        host.timed("G02 X-50 Y0 I-50 J0", "Ok").await,
        arc(0.5),
        TICK,
    );
    assert_secs(host.timed("G03 X50 Y0 I50 J0", "Ok").await, arc(0.5), TICK);
    host.exchange("Position", "X50 Y0 Z-320 W0").await;
    // A spline needs P and Q; it ends on its X/Y.
    host.exchange("G5 I0 J3 P0 Q-3 X1 Y1", "Ok").await;
    host.exchange("Position", "X1 Y1 Z-320 W0").await;
    host.exchange("G5 X5 Y5", "Unknown:Gcode!").await;

    // The legacy reading of the direction can be selected.
    let (_simulator, mut host) = start(&site("ok=end&g2=ccw"), true);
    host.exchange("G01 F100", "Ok").await;
    host.exchange("M204 A1000", "Ok").await;
    host.exchange("M205 S0", "Ok").await;
    host.exchange("G01 X50 Y0 Z-320", "Ok").await;
    assert_secs(
        host.timed("G02 X0 Y50 I-50 J0", "Ok").await,
        arc(0.25),
        TICK,
    );
}

#[tokio::test(start_paused = true)]
async fn emergency_commands() {
    let (simulator, mut host) = start(SITE, true);
    host.exchange("G01 F100", "Ok").await;
    host.exchange("G01 Z-300", "Ok").await;
    tokio::time::sleep(ms(100)).await;
    host.send("G01 X100").await;
    host.send("G01 X0").await; // queued behind it
    tokio::time::sleep(ms(300)).await;
    host.exchange("Emergency:Stop", "Delta:Stop").await;
    host.exchange("DeltaState", "Stop").await;
    let stopped_at = number(&simulator.snapshot(), "/position/x");
    assert!(
        stopped_at > 5.0 && stopped_at < 60.0,
        "stopped at {stopped_at}"
    );
    // While stopped, G-code is answered with the state and is not queued.
    host.exchange("G01 X50", "Delta:Stop").await;
    host.exchange("G28", "Delta:Stop").await;
    host.expect_silence(ms(2000)).await;
    assert_eq!(simulator.snapshot()["queueLength"], 1);
    // Resume lets what was already queued run.
    host.exchange("Emergency:Resume", "Delta:Resume").await;
    host.expect("Ok").await;
    tokio::time::sleep(ms(100)).await;
    host.exchange("Position", "X0 Y0 Z-300 W0").await;

    host.exchange("Emergency:Pause", "Delta:Pause").await;
    host.exchange("DeltaState", "Pause").await;
    host.exchange("G01 X50", "Delta:Pause").await;
    host.exchange("Emergency:Resume", "Delta:Resume").await;
    host.exchange("DeltaState", "Free").await;
    host.exchange("Emergency:Explode", "Unknown:Gcode!").await;

    // Reset: settings in RAM are lost and the saved ones are not loaded on their own.
    host.exchange("M204 A5000", "Ok").await;
    host.exchange("M500", "Ok").await;
    host.exchange("FEEDBACK:done", "Ok").await; // used from the next restart
    host.exchange("G90", "Ok").await;
    host.exchange("Emergency:Reset", "Delta:Reset").await;
    host.expect_no_reply("IsDelta", ms(1000)).await;
    tokio::time::sleep(ms(700)).await;
    host.exchange("IsDelta", "YesDelta").await;
    assert_eq!(simulator.snapshot()["motion"]["a"], 7000.0);
    host.exchange("G90", "done").await;
    // Site: M501 loads the saved settings, M502 goes back to factory defaults.
    host.exchange("M501", "done").await;
    assert_eq!(simulator.snapshot()["motion"]["a"], 5000.0);
    host.exchange("M502", "done").await;
    assert_eq!(simulator.snapshot()["motion"]["a"], 7000.0);
}

#[tokio::test(start_paused = true)]
async fn errors_are_reported_in_the_unknown_style() {
    let (simulator, mut host) = start(SITE, true);
    for unknown in ["G99", "M999", "G01 X1e3", "G01 x10", "G01 X10 ;comment"] {
        host.exchange(unknown, "Unknown:Gcode!").await;
    }
    for target in ["G01 Z-500", "G01 X200", "G01 X0 Y0 Z-100", "G6 X95 Y95 Z95"] {
        host.exchange(target, OUTSIDE).await;
    }
    // Rejected targets change nothing.
    host.exchange("Position", "X0 Y0 Z-238 W0").await;
    host.exchange("M360 E9", "Unknown:There is no End_Effector!")
        .await;
    host.exchange("M360 E2", "Ok").await;
    assert_eq!(simulator.snapshot()["endEffector"], 2);
    // Site: after `M402 Z-245` the tool cannot go above Z-245.
    host.exchange("M504 E0", "Ok").await;
    host.exchange("G01 Z-300", "Ok").await;
    host.exchange("M402 Z-245", "Ok").await;
    host.exchange("G01 Z-240", OUTSIDE).await;
    host.exchange("G01 Z-245", "Ok").await;
    // Text that is not a command is ignored, with or without a colon.
    for silent in ["hello", "Hello:World", "ROBOTMODEL", "g28"] {
        host.expect_no_reply(silent, ms(500)).await;
    }
    // Commands for a device on the external UART are passed on, not answered.
    host.exchange("M331 R1", "Ok").await;
    host.expect_no_reply("M310 1", ms(500)).await;
    host.expect_no_reply("M322 150", ms(500)).await;
    host.exchange("M361 P0.3", "Ok").await;
    host.exchange("M362 P0.4", "Ok").await;
    host.exchange("M84", "Ok").await;
    host.exchange("M7 I0", "I0 V0").await;
}

#[tokio::test(start_paused = true)]
async fn temperature_and_wifi() {
    let (_simulator, mut host) = start(SITE, false);
    host.exchange("M105", "T:25").await;
    host.exchange("M104 S195", "Ok").await;
    // Site example.
    host.exchange("M105", "T:195").await;
    host.exchange("TempState", "T:195").await;
    host.exchange("M109 S180.5", "Ok").await;
    host.exchange("Temp", "T:180.5").await;
    // Site example exchange.
    host.exchange("SSID:IMWI wifi", "Ok").await;
    host.exchange("PSWD:onlyuknow", "Ok").await;
    host.expect("IP:192.168.233.1").await;
    host.exchange("IP", "IP:192.168.233.1").await;
}

#[tokio::test(start_paused = true)]
async fn what_a_real_delta_x_2_answers() {
    // Observed on a Delta X 2 on USB (2026-12-03), before homing: `Position` as plain
    // numbers, no answer to `Infor`. These are the simulator's defaults.
    let (_simulator, mut host) = start("delta-x-2", false);
    host.exchange("IsDelta", "YesDelta").await;
    host.expect_no_reply("Infor", ms(1000)).await;
    host.exchange("Position", "0.00,0.00,-238.00").await;
}

#[tokio::test(start_paused = true)]
async fn open_conflicts_are_selectable() {
    // README conflict: `Position` lettered, as the site shows it.
    let (_simulator, mut host) = start("delta-x-2?position=lettered", false);
    host.exchange("Position", "X0 Y0 Z-238 W0").await;
    host.exchange("Angle", "X-33.47 Y-33.47 Z-33.47").await;
    // README conflict 8: an X2 firmware that answers `Infor`.
    let (_simulator, mut host) = start("delta-x-2?infor=reply", false);
    host.exchange("IsDelta", "YesDelta").await;
    assert_eq!(host.ask_lines("Infor", 4).await.len(), 4);
    // Firmware before February 2024 (a real robot, 2026-12-03): no Emergency commands, no
    // answer to them, and so no software stop; G-codes still run.
    let (_simulator, mut host) = start("delta-x-2?emergency=ignore", false);
    host.expect_no_reply("Emergency:Resume", ms(500)).await;
    host.expect_no_reply("Emergency:Stop", ms(500)).await;
    host.exchange("DeltaState", "Free").await;
    host.exchange("G90", "Ok").await;
    // README conflict 1: M501 = factory reset, M502 = load (firmware review).
    let (simulator, mut host) = start("delta-x-2?m501=factory", false);
    host.exchange("M204 A5000", "Ok").await;
    host.exchange("M500", "Ok").await;
    host.exchange("M501", "Ok").await;
    assert_eq!(simulator.snapshot()["motion"]["a"], 7000.0);
    host.exchange("M502", "Ok").await;
    assert_eq!(simulator.snapshot()["motion"]["a"], 5000.0);

    for (model, code) in [
        ("delta-x-2?speed=fast", ErrorCode::InvalidArgument),
        ("delta-x-2?position", ErrorCode::InvalidArgument),
        ("delta-x-2?position=maybe", ErrorCode::InvalidArgument),
        ("delta-x-2?emergency=maybe", ErrorCode::InvalidArgument),
        ("x-conveyor?position=comma", ErrorCode::InvalidArgument),
        ("slider-x?ok=end", ErrorCode::InvalidArgument),
        ("delta-x-9", ErrorCode::NotFound),
    ] {
        let error = Simulator::spawn(model, options(1.0, false))
            .err()
            .unwrap_or_else(|| panic!("{model} should be refused"));
        assert_eq!(error.code, code, "{model}: {error}");
    }
}
