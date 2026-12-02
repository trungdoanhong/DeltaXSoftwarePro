//! Delta X 3 (firmware 1.08): scripted sessions taken from `docs/reference/devices/robot-x3.md`
//! and `robot-useful-commands.md`, run under paused time so reply timing is exact.

mod common;

use common::*;
use std::time::Duration;
use tokio::time::Instant;

const NOT_HOMED: &str = "Error:XYZ position is unknown; home with G28";
const NOT_HOMED_MOVE: &str = "Error:XYZ position is unknown; home with G28 before moving.";
const INVALID: &str = "Error:Invalid G-code parameter.";
/// Home pose of the simulated arm (forward kinematics of its three home angles).
const HOME: &str = "-0.26,0.82,-303.66";

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// A homed robot at X0 Y0 Z-360 with the slow, exact test profile of the Termite guide
/// (F100 A1000, start and end speed 0): 10 mm takes 0.2 s, every further 10 mm 0.1 s.
async fn ready() -> (deltax_sim::Simulator, Host) {
    let (simulator, mut host) = start("delta-x-3", true);
    host.exchange("G01 X0 Y0 Z-360", "Ok").await;
    host.exchange("M210 F100 A1000 J10000 S0 E0", "Ok").await;
    (simulator, host)
}

#[tokio::test(start_paused = true)]
async fn termite_guide_session() {
    let (simulator, mut host) = start("delta-x-3", false);
    assert_eq!(host.description(), "simulator delta-x-3");
    host.exchange("IsDelta", "YesDelta").await;
    assert_eq!(
        host.ask_lines("Infor", 4).await,
        [
            "@Delta X Robotics",
            "Main_board_version: V1.02",
            "Firmware_version: 1.08",
            "Model: DELTA_X_3",
        ]
    );
    // Homing from the parked pose (arms level): 35.09° at 16°/s, 10° back-off, 10° at 8°/s.
    let homing = host.timed("G28", "Ok").await;
    assert_secs(homing, 35.092 / 16.0 + 10.0 / 16.0 + 10.0 / 8.0, TICK);
    host.exchange("Position", HOME).await;
    host.exchange("G90", "Ok").await;
    // 56.35 mm at 100 mm/s with 0.1 s ramps (5 mm each) at both ends.
    let first = host
        .timed("G01 X0 Y0 Z-360 F100 A1000 J10000 S0 E0", "Ok")
        .await;
    let distance = (0.26f64.powi(2) + 0.82f64.powi(2) + (360.0f64 - 303.66).powi(2)).sqrt();
    assert_secs(first, 0.2 + (distance - 10.0) / 100.0, 0.002);
    assert_secs(host.timed("G01 X10", "Ok").await, 0.2, TICK);
    host.exchange("Position", "10.00,0.00,-360.00").await;
    assert_secs(host.timed("G01 X0", "Ok").await, 0.2, TICK);
    host.exchange("Position", "0.00,0.00,-360.00").await;
    host.exchange("G93", "0.00,0.00,-360.00").await;
    // Data replies are not followed by the completion text.
    host.expect_silence(ms(500)).await;
    assert_eq!(simulator.snapshot()["robot"]["movesCompleted"], 3);
}

#[tokio::test(start_paused = true)]
async fn xyz_is_refused_until_homed() {
    let (simulator, mut host) = start("delta-x-3", false);
    for query in ["Position", "PositionOffset", "Angle", "G93"] {
        host.exchange(query, NOT_HOMED).await;
    }
    for motion in ["G01 X0 Y0 Z-360", "G02 X0 Y50 I-50 J0", "G6 X10 Y10 Z10"] {
        host.exchange(motion, NOT_HOMED_MOVE).await;
    }
    // Site: lines that only set parameters or move W/U do not need homing.
    host.exchange("G01 F1500 A15000 J550000 S50 E50", "Ok")
        .await;
    host.exchange("G01 W90 U45", "Ok").await;
    host.exchange("M220", "F:1500 A:15000 J:550000 S:50 E:50")
        .await;
    host.exchange("HTs", "000").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["homed"], false);
    assert_eq!(snapshot["position"]["w"], 90.0);
    assert_eq!(snapshot["position"]["u"], 45.0);
    assert_eq!(snapshot["robot"]["errors"], 7);
}

#[tokio::test(start_paused = true)]
async fn homing_takes_time_and_sets_the_home_pose() {
    let (simulator, mut host) = start("delta-x-3", false);
    let begin = Instant::now();
    host.send("G28").await;
    tokio::time::sleep(ms(1000)).await;
    host.exchange("DeltaState", "Running").await;
    // The reference is unknown while the arm is still looking for its switches.
    host.exchange("Position", NOT_HOMED).await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["homing"], true);
    assert_eq!(snapshot["homed"], false);
    assert_eq!(snapshot["queueLength"], 1);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 4.068, TICK);

    host.exchange("DeltaState", "Free").await;
    host.exchange("HTs", "111").await;
    host.exchange("Position", HOME).await;
    host.exchange("Angle", "-34.44,-34.89,-35.09").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["homed"], true);
    assert_eq!(snapshot["homing"], false);
    assert_close(number(&snapshot, "/position/z"), -303.66, 0.01);
    // Site: W and U go to their configured home angles.
    assert_eq!(snapshot["position"]["w"], 90.0);
    assert_eq!(snapshot["position"]["u"], 90.0);

    // Homing again from the home pose only backs off and approaches again.
    assert_secs(
        host.timed("G28", "Ok").await,
        10.0 / 16.0 + 10.0 / 8.0,
        TICK,
    );
    // Leaving the switches clears the sensor bits.
    host.exchange("G01 X0 Y0 Z-360", "Ok").await;
    host.exchange("HTs", "000").await;
}

#[tokio::test(start_paused = true)]
async fn absolute_and_relative_moves_end_at_the_right_position() {
    let (simulator, mut host) = start("delta-x-3", true);
    host.exchange("G01 X20 Y-10 Z-350", "Ok").await;
    host.exchange("Position", "20.00,-10.00,-350.00").await;
    // Missing axes keep their value.
    host.exchange("G01 Z-360", "Ok").await;
    host.exchange("Position", "20.00,-10.00,-360.00").await;
    host.exchange("G91", "Ok").await;
    host.exchange("G01 X5 Z-10", "Ok").await;
    host.exchange("Position", "25.00,-10.00,-370.00").await;
    host.exchange("G01 Y10", "Ok").await;
    host.exchange("G01 Y10", "Ok").await;
    host.exchange("Position", "25.00,10.00,-370.00").await;
    assert_eq!(simulator.snapshot()["absolute"], false);
    host.exchange("G90", "Ok").await;
    host.exchange("G01 X-31.5 Y43.25", "Ok").await;
    host.exchange("Position", "-31.50,43.25,-370.00").await;
    host.exchange("G93", "-31.50,43.25,-370.00").await;
    // W and U follow G90/G91 too.
    host.exchange("G01 W100 U45", "Ok").await;
    host.exchange("G91", "Ok").await;
    host.exchange("G01 W-30", "Ok").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["position"]["w"], 70.0);
    assert_eq!(snapshot["position"]["u"], 45.0);
}

#[tokio::test(start_paused = true)]
async fn working_origin_shifts_absolute_targets() {
    let (_simulator, mut host) = start("delta-x-3", true);
    // Site example: this base point becomes X0 Y0 Z0.
    host.exchange("M206 X20 Y-10 Z-360", "Ok").await;
    host.exchange("G01 X0 Y0 Z0", "Ok").await;
    host.exchange("Position", "20.00,-10.00,-360.00").await;
    host.exchange("G93", "20.00,-10.00,-360.00").await;
    host.exchange("PositionOffset", "0.00,0.00,0.00").await;
    host.exchange("G01 X5 Y5 Z-10", "Ok").await;
    host.exchange("Position", "25.00,-5.00,-370.00").await;
    host.exchange("PositionOffset", "5.00,5.00,-10.00").await;
    // Back to base coordinates.
    host.exchange("M206 X0 Y0 Z0", "Ok").await;
    host.exchange("PositionOffset", "25.00,-5.00,-370.00").await;
    host.exchange("G01 X0 Y0 Z-360", "Ok").await;
    host.exchange("Position", "0.00,0.00,-360.00").await;
}

#[tokio::test(start_paused = true)]
async fn stop_interrupts_the_move_and_resume_runs_the_queue() {
    let (simulator, mut host) = ready().await;
    host.send("G01 X100").await; // 1.1 s
    host.send("G01 X0").await; // waits in the queue
    tokio::time::sleep(ms(500)).await;
    host.exchange("DeltaState", "Running").await;

    let stop = host.timed("Emergency:Stop", "Delta:Stop").await;
    assert!(stop < ms(1), "the stop reply is immediate, took {stop:?}");
    // 0.1 s ramp (5 mm) + 0.4 s at 100 mm/s.
    host.exchange("Position", "45.00,0.00,-360.00").await;
    host.exchange("DeltaState", "Stop").await;
    // No `Ok` for the interrupted move, and the queued move stays where it is.
    host.expect_silence(ms(5000)).await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["stopped"], true);
    assert_eq!(snapshot["moving"], false);
    assert_eq!(snapshot["queueLength"], 1);
    // New G-code is held as well.
    host.expect_no_reply("G90", ms(1000)).await;
    assert_eq!(simulator.snapshot()["queueLength"], 2);

    // Resume answers with the completion text, then the queue runs: the interrupted move is
    // gone, `G01 X0` (0.55 s from X45) and `G90` are still there.
    let begin = Instant::now();
    host.exchange("Emergency:Resume", "Ok").await;
    assert!(begin.elapsed() < ms(1));
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 0.55, TICK);
    host.expect("Ok").await;
    host.exchange("Position", "0.00,0.00,-360.00").await;
    host.exchange("DeltaState", "Free").await;
}

#[tokio::test(start_paused = true)]
async fn pause_also_interrupts_and_cannot_continue_the_path() {
    let (_simulator, mut host) = ready().await;
    host.send("G01 X100").await;
    tokio::time::sleep(ms(600)).await;
    host.exchange("Emergency:Pause", "Delta:Pause").await;
    host.exchange("Position", "55.00,0.00,-360.00").await;
    host.exchange("Emergency:Resume", "Ok").await;
    // The path is not continued: the robot stays where it stopped.
    host.expect_silence(ms(3000)).await;
    host.exchange("Position", "55.00,0.00,-360.00").await;
    // Spelling matters.
    host.exchange("Emergency:stop", "Unknown:Gcode!").await;
}

#[tokio::test(start_paused = true)]
async fn several_moves_queue_and_answer_in_order() {
    let (simulator, mut host) = ready().await;
    let begin = Instant::now();
    for line in ["G01 X10", "G01 X30", "G4 P250", "G01 X0", "G93"] {
        host.send(line).await;
    }
    tokio::time::sleep(ms(1)).await;
    assert_eq!(simulator.snapshot()["queueLength"], 5);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 0.2, TICK);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 0.5, TICK);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 0.75, TICK);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 1.15, TICK);
    // The queued query is answered in turn, with the position it finds then.
    host.expect("0.00,0.00,-360.00").await;
    assert_secs(begin.elapsed(), 1.15, TICK);
    assert_eq!(simulator.snapshot()["queueLength"], 0);
}

#[tokio::test(start_paused = true)]
async fn the_queue_holds_fifty_commands_and_drops_the_rest_silently() {
    let (simulator, mut host) = ready().await;
    host.send("G4 P10000").await;
    for _ in 0..60 {
        host.send("G90").await;
    }
    tokio::time::sleep(ms(1)).await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["queueLength"], 50);
    assert_eq!(snapshot["robot"]["queueOverflows"], 11);
    // Text commands do not use the queue.
    host.exchange("IsDelta", "YesDelta").await;
    host.exchange("DeltaState", "Wait").await;
    for _ in 0..50 {
        host.expect("Ok").await;
    }
    host.expect_silence(ms(2000)).await;
}

#[tokio::test(start_paused = true)]
async fn lines_longer_than_eighty_characters_are_lost() {
    let (simulator, mut host) = start("delta-x-3", true);
    let exactly_80 = format!("{:<80}", "G01 X0 Y0 Z-360");
    let too_long = format!("{:<81}", "G01 X10 Y0 Z-360");
    assert_eq!((exactly_80.len(), too_long.len()), (80, 81));
    host.exchange(&exactly_80, "Ok").await;
    host.expect_no_reply(&too_long, ms(2000)).await;
    host.exchange("Position", "0.00,0.00,-360.00").await;
    assert_eq!(simulator.snapshot()["robot"]["overlongLines"], 1);
}

#[tokio::test(start_paused = true)]
async fn motion_parameters_are_checked_limited_and_reported() {
    let (_simulator, mut host) = ready().await;
    // Out-of-range or malformed words are refused and change nothing.
    for bad in [
        "G01 X10 F0",
        "G01 X10 F20001",
        "G01 X10 A0",
        "G01 X10 A50001",
        "G01 X10 J10000001",
        "G01 X10 S-1",
        "G01 X10 E20001",
        "G01 X10 F12.5",
        "G01 X10 F100 F200",
        "G01 X10 Q5",
        "G01 X1e1",
        "G01 X10 ;comment",
        "M204 A0",
        "M203 S0",
        "M205",
        "G4",
        "G4 P-1",
        "G28 X0",
    ] {
        host.exchange(bad, INVALID).await;
    }
    host.exchange("M220", "F:100 A:1000 J:10000 S:0 E:0").await;
    host.exchange("Position", "0.00,0.00,-360.00").await;

    // Site: S and E are limited to max(F - 2, 0). With F10 A1 they become 8 mm/s, so 10 mm
    // peak at sqrt(74) mm/s and take 2 * (sqrt(74) - 8) s; unlimited they would take 1 s.
    let limited = host.timed("G01 X10 F10 A1 S100 E100", "Ok").await;
    assert_secs(limited, 2.0 * (74f64.sqrt() - 8.0), TICK);
    // The stored values are not changed by the limit.
    host.exchange("M220 I0", "F:10 A:1 J:10000 S:100 E:100")
        .await;

    // A move the planner has to slow down reports the values it used before its `Ok`.
    host.exchange("G01 X150 F1000 A10000 S100 E100", "Ok").await;
    host.send("G01 X-150 F5000 A50000").await;
    host.expect("Replace F3000.000 A29980.013 J4642.936 S77.434 E77.434")
        .await;
    host.expect("Ok").await;
    host.exchange("M220", "F:5000 A:50000 J:10000 S:100 E:100")
        .await;
    host.exchange("Position", "-150.00,0.00,-360.00").await;
    // An ordinary move sends no notice.
    host.exchange("G01 X0 F100 A1000", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn motion_setting_commands_are_modal() {
    let (_simulator, mut host) = start("delta-x-3", true);
    // Firmware review: compiled defaults.
    host.exchange("M220", "F:1000 A:10000 J:350000 S:100 E:100")
        .await;
    host.exchange("M203 S550000", "Ok").await;
    host.exchange("M204 A15000", "Ok").await;
    host.exchange("M205 S50", "Ok").await;
    host.exchange("G01 F1500", "Ok").await;
    host.exchange("M220 I0", "F:1500 A:15000 J:550000 S:50 E:50")
        .await;
    host.exchange("M210 F200 A2000 J20000 S1 E2", "Ok").await;
    host.exchange("M220", "F:200 A:2000 J:20000 S:1 E:2").await;
    // Site examples for the axis and gripper sections.
    host.exchange("M220 I1", "WP:180.00 WQ:0.00 WH:90.00 WA:500 WB:2500")
        .await;
    host.exchange("M60 P270 Q10 H100 A600 B2400", "Ok").await;
    host.exchange("M220 I1", "WP:270.00 WQ:10.00 WH:100.00 WA:600 WB:2400")
        .await;
    host.exchange("M61 P180 Q0 H90 A500 B2500", "Ok").await;
    host.exchange("M220 I2", "UP:180.00 UQ:0.00 UH:90.00 UA:500 UB:2500")
        .await;
    host.exchange("M62 P100 Q0 H50", "Ok").await;
    host.exchange("M220 I3", "GP:100.00 GQ:0.00 GH:50.00").await;
    // 0 <= Q < P <= 360 and Q <= H <= P.
    host.exchange("M60 P10 Q20", INVALID).await;
    host.exchange("M60 H300", INVALID).await;
    host.exchange("M60 A10", INVALID).await;
    host.exchange("M220 I4", INVALID).await;
    // The W limits are enforced on moves.
    host.exchange("G01 W5", "Unknown:Axis W is outside the moving area!")
        .await;
    host.exchange("G01 U181", "Unknown:Axis U is outside the moving area!")
        .await;
    host.exchange("M361 P0.5", "Ok").await;
    host.exchange("M361 P0.05", INVALID).await;
    host.exchange("M207 Z-420", "Ok").await;
    host.exchange("M207", INVALID).await;
}

#[tokio::test(start_paused = true)]
async fn unknown_commands_and_unreachable_targets_are_reported() {
    let (simulator, mut host) = start("delta-x-3", true);
    for unknown in ["G99", "M999", "M400 A1 B2 C3", "M420", "Hello:World"] {
        host.exchange(unknown, "Unknown:Gcode!").await;
    }
    // Plain text that is not a command, and lower-case G-code, get no answer at all.
    for silent in ["hello", "g28", "isdelta", "Disconnect"] {
        host.expect_no_reply(silent, ms(500)).await;
    }
    host.exchange("G01 X0 Y0 Z-360", "Ok").await;
    for (target, error) in [
        (
            "G01 Z-519",
            "Unknown:DesiredPoint.Z is lower than the moving area!",
        ),
        (
            "G01 Z-303",
            "Unknown:DesiredPoint.Z is upper than the moving area!",
        ),
        (
            "G01 X171",
            "Unknown:DesiredPoint.XY is outside the moving area!",
        ),
        ("G01 X170 Z-500", "Error:Invalid XYZ target kinematics."),
        ("G02 X0 Y60 I-50 J0", "Unknown:Incorrect move point!"),
        ("G02 X0 Y50 I-50", "Unknown:Gcode!"),
    ] {
        host.exchange(target, error).await;
        host.exchange("Position", "0.00,0.00,-360.00").await;
    }
    // A target the joints cannot reach is answered with two lines.
    assert_eq!(
        host.ask_lines("G01 X160 Y0 Z-305", 2).await,
        [
            "Unknown:DesiredPoint is outside the moving area!",
            "Unknown:DesiredAngle is outside the moving area!",
        ]
    );
    // Legacy length check: the number after `&` is the length of the command before it.
    host.exchange("G93 &3", "0.00,0.00,-360.00").await;
    host.exchange("G93 &4", "Unknown:LostGcode!").await;
    // The robot is still fine.
    host.exchange("G01 X10", "Ok").await;
    assert_eq!(simulator.snapshot()["state"], "Free");
}

#[tokio::test(start_paused = true)]
async fn arcs_follow_the_documented_direction() {
    let (simulator, mut host) = ready().await;
    host.exchange("G01 X50", "Ok").await;
    // Site example: from X50 Y0, 90° counter-clockwise around X0 Y0. A quarter of a 50 mm
    // circle is 78.54 mm: 0.2 s of ramps (10 mm) and the rest at 100 mm/s.
    let quarter = 0.2 + (std::f64::consts::FRAC_PI_2 * 50.0 - 10.0) / 100.0;
    let begin = Instant::now();
    host.send("G02 X0 Y50 I-50 J0").await;
    tokio::time::sleep(Duration::from_secs_f64(quarter / 2.0)).await;
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/position/x"), 35.355, 0.05);
    assert_close(number(&snapshot, "/position/y"), 35.355, 0.05);
    assert_close(number(&snapshot, "/position/z"), -360.0, 1e-9);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), quarter, TICK);
    host.exchange("Position", "0.00,50.00,-360.00").await;
    // And 90° clockwise back.
    assert_secs(host.timed("G03 X50 Y0 I0 J-50", "Ok").await, quarter, TICK);
    host.exchange("Position", "50.00,0.00,-360.00").await;
    // The other direction between the same points is the long way round.
    let long_way = host.timed("G03 X0 Y50 I-50 J0", "Ok").await;
    assert_secs(
        long_way,
        0.2 + (1.5 * std::f64::consts::PI * 50.0 - 10.0) / 100.0,
        TICK,
    );
    // No end point: a full circle back to the start.
    let circle = host.timed("G02 I0 J-50", "Ok").await;
    assert_secs(
        circle,
        0.2 + (std::f64::consts::TAU * 50.0 - 10.0) / 100.0,
        TICK,
    );
    host.exchange("Position", "0.00,50.00,-360.00").await;
    // I and J are relative to the start also in relative mode; the end point follows G91.
    host.exchange("G91", "Ok").await;
    host.exchange("G02 X-50 Y-50 I0 J-50", "Ok").await;
    host.exchange("Position", "-50.00,0.00,-360.00").await;
}

#[tokio::test(start_paused = true)]
async fn dwell_and_joint_moves() {
    let (_simulator, mut host) = ready().await;
    assert_secs(host.timed("G04 P500", "Ok").await, 0.5, TICK);
    assert_secs(host.timed("G4 P0", "Ok").await, 0.0, TICK);
    // Site: all joints at 10° is about Z-382.37, all at 0° about Z-360.46.
    host.exchange("G6 X10 Y10 Z10", "Ok").await;
    host.exchange("Position", "0.00,0.00,-382.37").await;
    host.exchange("Angle", "10.00,10.00,10.00").await;
    host.exchange("G6 X0 Y0 Z0", "Ok").await;
    host.exchange("Position", "0.00,0.00,-360.46").await;
    host.exchange("G91", "Ok").await;
    host.exchange("G6 X2.46 Y2.46 Z2.46", "Ok").await;
    host.exchange("Angle", "2.46,2.46,2.46").await;
    host.exchange(
        "G6 X-60",
        "Unknown:DesiredPoint is outside the moving area!",
    )
    .await;
    host.expect("Unknown:DesiredAngle is outside the moving area!")
        .await;
}

#[tokio::test(start_paused = true)]
async fn outputs_and_end_effector() {
    let (simulator, mut host) = start("delta-x-3", false);
    let outputs = |simulator: &deltax_sim::Simulator| simulator.snapshot()["outputs"].clone();
    host.exchange("M03 D0", "Ok").await;
    host.exchange("M04 D2 D3", "Ok").await;
    assert_eq!(
        outputs(&simulator)["digital"],
        serde_json::json!([true, false, true, true])
    );
    host.exchange("M05 D0", "Ok").await;
    host.exchange("M06 D3", "Ok").await;
    assert_eq!(
        outputs(&simulator)["digital"],
        serde_json::json!([false, false, true, false])
    );
    host.exchange("M03 P0 W128", "Ok").await;
    host.exchange("M04 P1 W32768", "Ok").await;
    assert_eq!(outputs(&simulator)["pwm"], serde_json::json!([128, 32768]));
    host.exchange("M05 P0", "Ok").await;
    assert_eq!(outputs(&simulator)["pwm"], serde_json::json!([0, 32768]));
    // Vacuum on and off through D4 and the bare M05.
    host.exchange("M360 E0", "Ok").await;
    host.exchange("M03 D4", "Ok").await;
    assert_eq!(outputs(&simulator)["tool"], true);
    host.exchange("M05", "Ok").await;
    assert_eq!(outputs(&simulator)["tool"], false);
    // Gripper to 50 %, then open.
    host.exchange("M360 E1", "Ok").await;
    host.exchange("M03 S50", "Ok").await;
    assert_eq!(outputs(&simulator)["toolValue"], 50.0);
    assert_eq!(simulator.snapshot()["endEffector"], 1);
    host.exchange("M05", "Ok").await;
    assert_eq!(outputs(&simulator)["tool"], false);
    for bad in [
        "M03",
        "M03 D5",
        "M03 D0 P0 W10",
        "M03 P0",
        "M03 P0 W256",
        "M04 P1 W65536",
        "M03 P2 W1",
        "M03 S101",
        "M03 W10",
        "M05 D5",
        "M06",
        "M360 E3",
    ] {
        host.exchange(bad, INVALID).await;
    }
}

#[tokio::test(start_paused = true)]
async fn inputs_and_automatic_reports() {
    let (simulator, mut host) = start("delta-x-3", false);
    simulator.set_input("I0", 1.0).unwrap();
    simulator.set_input("A1", 512.0).unwrap();
    // Site examples: several inputs on one line, one data line each, no `Ok`.
    assert_eq!(host.ask_lines("M07 I0 I3", 2).await, ["I0 V1", "I3 V0"]);
    host.exchange("M07 A1", "A1 V512").await;
    host.expect_silence(ms(200)).await;
    host.exchange("M07", INVALID).await;
    host.exchange("M07 I4", INVALID).await;

    // Digital inputs report on change once enabled.
    simulator.set_input("I3", 1.0).unwrap();
    host.expect_silence(ms(200)).await;
    host.exchange("M08 I3 B1", "Ok").await;
    simulator.set_input("I3", 0.0).unwrap();
    host.expect("I3 V0").await;
    simulator.set_input("I3", 0.0).unwrap(); // no change, no report
    simulator.set_input("I3", 1.0).unwrap();
    host.expect("I3 V1").await;
    host.exchange("M08 I3 B0", "Ok").await;
    simulator.set_input("I3", 0.0).unwrap();
    host.expect_silence(ms(200)).await;

    // Analog inputs report on a timer: C5000 is every 500 ms.
    let begin = Instant::now();
    host.exchange("M08 A1 C5000", "Ok").await;
    for tick in 1..=3 {
        host.expect("A1 V512").await;
        assert_secs(begin.elapsed(), 0.5 * f64::from(tick), TICK);
    }
    simulator.set_input("A1", 100.0).unwrap();
    host.expect("A1 V100").await;
    host.exchange("M9 A1", "Ok").await;
    host.expect_silence(ms(2000)).await;
    // C200 is every 20 ms; C50 or less switches the reports off.
    let begin = Instant::now();
    host.exchange("M08 A0 C200", "Ok").await;
    host.expect("A0 V0").await;
    host.expect("A0 V0").await;
    assert_secs(begin.elapsed(), 0.04, TICK);
    host.exchange("M08 A0 C50", "Ok").await;
    host.expect_silence(ms(1000)).await;
    host.exchange("M08 I0", INVALID).await;
    host.exchange("M08 A0", INVALID).await;
    assert!(simulator.set_input("I9", 1.0).is_err());
}

#[tokio::test(start_paused = true)]
async fn ethernet_and_port_settings() {
    let (_simulator, mut host) = start("delta-x-3", false);
    // Firmware review: Ethernet is enabled at 192.168.0.100:8844 from the factory.
    host.exchange("M57", "IP:192.168.0.100").await;
    // The site's example configuration and its exact M58 line.
    host.exchange("M50 A1", "Ok").await;
    host.exchange("M51 B8844", "Ok").await;
    host.exchange("M52 A2 B23 C34 D45 E56 F67", "Ok").await;
    host.exchange("M53 A192 B168 C1 D100", "Ok").await;
    host.exchange("M54 A192 B168 C1 D1", "Ok").await;
    host.exchange("M55 A192 B168 C1 D1", "Ok").await;
    host.exchange("M56 A255 B255 C255 D0", "Ok").await;
    host.exchange("M57", "IP:192.168.1.100").await;
    host.exchange(
        "M58",
        "Ethernet:On;Ip:192.168.1.100;Port:8844;Mac:2-23-34-45-56-67;Dns:192.168.1.1;\
         Gateway:192.168.1.1;Subnet:255.255.255.0",
    )
    .await;
    host.exchange("M43 A1 B115200", "Ok").await;
    host.exchange("M44 A0 B115200", "Ok").await;
    for bad in [
        "M43 A1",
        "M43 A1 B1199",
        "M44 A2 B9600",
        "M50",
        "M51 B0",
        "M51 B65536",
        "M52 A2 B23 C34 D45 E56",
        "M53 A192 B168 C1",
        "M53 A192 B168 C1 D256",
    ] {
        host.exchange(bad, INVALID).await;
    }
    host.exchange("M50 A0", "Ok").await;
    host.exchange("M57", "Unknown:ETHERNET not open!").await;
    host.exchange("M58", "Ethernet:Off").await;
}

#[tokio::test(start_paused = true)]
async fn feedback_text_is_configurable_and_saved() {
    let (_simulator, mut host) = start("delta-x-3", true);
    host.exchange("FEEDBACK:done", "done").await;
    host.exchange("G90", "done").await;
    host.exchange("G01 X0 Y0 Z-360", "done").await;
    host.exchange("Emergency:Resume", "done").await;
    host.exchange(
        "FEEDBACK:",
        "Error:FEEDBACK must contain 1..24 printable characters.",
    )
    .await;
    host.exchange(
        "FEEDBACK:1234567890123456789012345",
        "Error:FEEDBACK must contain 1..24 printable characters.",
    )
    .await;
    // Only while idle.
    host.send("G4 P1000").await;
    host.exchange(
        "FEEDBACK:Ok",
        "Error:EEPROM write requires idle motion; retry after motion completes.",
    )
    .await;
    host.expect("done").await;
    // Saved at once: it survives a restart.
    host.exchange("Emergency:Reset", "Delta:Reset").await;
    host.expect("Init Success!").await;
    host.exchange("G90", "done").await;
    host.exchange("FEEDBACK:Ok", "Ok").await;
    host.exchange("G90", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn reset_restarts_the_controller() {
    let (simulator, mut host) = ready().await;
    host.exchange("M204 A2000", "Ok").await; // not saved
    host.exchange("M53 A10 B0 C0 D5", "Ok").await; // saved at once
    host.exchange("M206 X1 Y2 Z3", "Ok").await;
    host.send("G01 X100").await;
    host.send("G01 X0").await;
    tokio::time::sleep(ms(300)).await;

    let begin = Instant::now();
    host.exchange("Emergency:Reset", "Delta:Reset").await;
    assert!(begin.elapsed() < ms(1));
    assert_eq!(simulator.snapshot()["rebooting"], true);
    // The controller is deaf while it restarts.
    tokio::time::sleep(ms(500)).await;
    host.expect_no_reply("IsDelta", ms(500)).await;
    host.expect("Init Success!").await;
    assert_secs(begin.elapsed(), 1.6, TICK);

    // Queue gone, reference gone, unsaved settings gone, saved settings kept.
    host.expect_silence(ms(3000)).await;
    host.exchange("IsDelta", "YesDelta").await;
    host.exchange("Position", NOT_HOMED).await;
    host.exchange("M220", "F:1000 A:10000 J:350000 S:100 E:100")
        .await;
    host.exchange("M57", "IP:10.0.0.5").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["rebooting"], false);
    assert_eq!(snapshot["homed"], false);
    assert_eq!(snapshot["queueLength"], 0);
    assert_eq!(snapshot["origin"]["enabled"], false);
    assert_eq!(snapshot["robot"]["linesLostWhileBooting"], 1);
    // The guide's recovery order works.
    host.exchange("G28", "Ok").await;
    host.exchange("G90", "Ok").await;
    host.exchange("Position", HOME).await;
}

#[tokio::test(start_paused = true)]
async fn settings_storage_follows_the_site() {
    let (simulator, mut host) = start("delta-x-3", true);
    host.exchange("M210 F1500 A15000 J550000 S50 E50", "Ok")
        .await;
    host.exchange("M206 X5 Y5 Z-300", "Ok").await;
    host.exchange("M500", "Ok").await;
    host.exchange("M204 A20000", "Ok").await;
    // Site: M502 loads the saved settings; it also clears the origin and the XYZ reference.
    host.exchange("M502", "Ok").await;
    host.exchange("M220", "F:1500 A:15000 J:550000 S:50 E:50")
        .await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["homed"], false);
    assert_eq!(snapshot["origin"]["enabled"], false);
    host.exchange("G01 X0 Y0 Z-360", NOT_HOMED_MOVE).await;
    // What M500 saved is what a restart loads.
    host.exchange("Emergency:Reset", "Delta:Reset").await;
    host.expect("Init Success!").await;
    host.exchange("M220", "F:1500 A:15000 J:550000 S:50 E:50")
        .await;
    // Site: M501 resets to defaults and saves them.
    host.exchange("G28", "Ok").await;
    host.exchange("M501", "Ok").await;
    host.exchange("M220", "F:1000 A:10000 J:350000 S:100 E:100")
        .await;
    assert_eq!(simulator.snapshot()["homed"], false);
    host.exchange("M502", "Ok").await;
    host.exchange("M220", "F:1000 A:10000 J:350000 S:100 E:100")
        .await;
}

#[tokio::test(start_paused = true)]
async fn m501_and_m502_can_be_swapped_for_the_other_reading() {
    let (_simulator, mut host) = start("delta-x-3?m501=load", true);
    host.exchange("M204 A20000", "Ok").await;
    host.exchange("M500", "Ok").await;
    host.exchange("M204 A30000", "Ok").await;
    host.exchange("M501", "Ok").await; // loads
    host.exchange("M220", "F:1000 A:20000 J:350000 S:100 E:100")
        .await;
    host.exchange("M502", "Ok").await; // factory
    host.exchange("M220", "F:1000 A:10000 J:350000 S:100 E:100")
        .await;
}

#[tokio::test(start_paused = true)]
async fn motors_off_clears_the_reference() {
    let (simulator, mut host) = start("delta-x-3", true);
    host.exchange("Position", HOME).await;
    host.exchange("M84", "Ok").await;
    assert_eq!(simulator.snapshot()["motorsEnabled"], false);
    host.exchange("Position", NOT_HOMED).await;
    host.exchange("M85", "Ok").await;
    host.exchange("G01 X0 Y0 Z-360", NOT_HOMED_MOVE).await;
    host.exchange("G28", "Ok").await;
    host.exchange("G01 X0 Y0 Z-360", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn identity_and_legacy_queries() {
    let (_simulator, mut host) = start("delta-x-3", false);
    host.exchange("IMEI", "IMEI:0002-0000-0001").await;
    host.exchange("ROBOTMODEL", "MODEL:DELTA_X_3").await;
    host.exchange("FirmwareVersion", "FirmwareVersion:1.08")
        .await;
    host.exchange("Date", "Date:15/7/2026").await;
    host.exchange("Storage", "Storage:External EEPROM").await;
    host.exchange("Address", "Address: 0").await;
    host.exchange("Address:7", "Address: 7").await;
    host.exchange("Address", "Address: 7").await;
    host.exchange("Address:256", "Unknown:Gcode!").await;
    host.exchange("DeltaState", "Free").await;
    // CR-LF from the host is accepted (the link strips the line feed, the device the CR).
    host.exchange("IsDelta\r", "YesDelta").await;
}

#[tokio::test(start_paused = true)]
async fn time_scale_speeds_everything_up() {
    let simulator = deltax_sim::Simulator::spawn("delta-x-3", options(20.0, false)).unwrap();
    let mut host = Host::new(simulator.connect());
    // 4.068 s of homing in a twentieth of the time.
    assert_secs(host.timed("G28", "Ok").await, 4.068 / 20.0, TICK);
    host.exchange("M210 F100 A1000 J10000 S0 E0", "Ok").await;
    host.exchange("G01 X0 Y0 Z-360", "Ok").await;
    assert_secs(host.timed("G01 X100", "Ok").await, 1.1 / 20.0, TICK);
    assert_secs(host.timed("G4 P1000", "Ok").await, 0.05, TICK);
    assert_eq!(simulator.snapshot()["timeScale"], 20.0);
}
