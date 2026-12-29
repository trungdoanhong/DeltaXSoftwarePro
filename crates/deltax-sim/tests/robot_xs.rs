//! Delta X S V5 (D400, D600, D800): scripted sessions from
//! `docs/reference/devices/robot-xs-v5.md`, run under paused time.

mod common;

use common::*;
use std::time::Duration;
use tokio::time::Instant;

const GCODE_WRONG: &str = "Unknown:Gcode wrong!";
const RS485: &str = "Unknown: This function cannot be used on RS485!";
// Assumed texts (see ASSUMPTIONS.md).
const NOT_HOMED: &str = "Unknown:Robot is not homed!";
const OUTSIDE: &str = "Unknown:DesiredPoint is outside the moving area!";
const NOT_SIMULATED: &str = "Unknown:Not available in the simulator (no arm geometry)";

const D400: &str = "delta-x-s-d400";
const D600: &str = "delta-x-s-d600";
const D800: &str = "delta-x-s-d800";

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Seconds for `dist` mm at speed `f`, acceleration `a`, begin speed `vs` and end speed `ve`
/// (trapezoid, or a triangle when the move is too short to reach `f`).
fn move_secs(dist: f64, f: f64, a: f64, vs: f64, ve: f64) -> f64 {
    let dist = dist.abs();
    let ramps = (2.0 * f * f - vs * vs - ve * ve) / (2.0 * a);
    if ramps <= dist {
        (f - vs) / a + (f - ve) / a + (dist - ramps) / f
    } else {
        let vp = ((2.0 * a * dist + vs * vs + ve * ve) / 2.0).sqrt();
        (vp - vs) / a + (vp - ve) / a
    }
}

/// A move at the power-on motion values (F1500 A15000 S100 E100).
fn default_secs(dist: f64) -> f64 {
    move_secs(dist, 1500.0, 15_000.0, 100.0, 100.0)
}

// ───────────────────────── identity and homing ─────────────────────────

#[tokio::test(start_paused = true)]
async fn old_secondary_links_lose_g93_but_position_keeps_the_wrist() {
    for firmware in ["legacy", "legacy-no-ethernet"] {
        let model = format!("{D800}?axes=4&firmware={firmware}");
        let (sim, mut host) = start(&model, true);
        host.exchange("G01 W45", "Ok").await;
        host.expect_no_reply("G93", ms(500)).await;
        host.exchange("Position", "0.00,0.00,-718.00,45.00").await;
        host.exchange("Emergency:Stop", "Delta:Stop").await;
        host.expect_no_reply("G01 W90", ms(500)).await;
        assert_eq!(sim.snapshot()["queueLength"], 1);
        if firmware == "legacy-no-ethernet" {
            host.exchange("Robot:QueueClear", "Unknown:Gcode!").await;
            assert_eq!(sim.snapshot()["queueLength"], 1);
            host.exchange("Queue:Clear", "Ok").await;
        } else {
            host.exchange("Robot:QueueClear", "Ok").await;
        }
        assert_eq!(sim.snapshot()["queueLength"], 0);
        host.exchange("Emergency:Resume", "Delta:Resume").await;
        host.expect_silence(ms(500)).await;
        host.exchange("Position", "0.00,0.00,-718.00,45.00").await;
    }
}

#[tokio::test(start_paused = true)]
async fn every_size_answers_the_handshake_and_names_itself() {
    for (model, size) in [(D400, "D400"), (D600, "D600"), (D800, "D800")] {
        let (_simulator, mut host) = start(model, false);
        host.exchange("IsDelta", "YesDelta").await;
        assert_eq!(
            host.ask_lines("Infor", 4).await,
            [
                "@IMWI Technology",
                "Main_board_version: V2.0",
                "Firmware_version: V0.99",
                &format!("Model: DELTA_XS_V5_{size}"),
            ]
        );
        host.exchange("IMEI", "0004-0000-0000-0012").await;
        // `Disconnect` has no documented reply.
        host.expect_no_reply("Disconnect", ms(500)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_first_move_sequence_of_the_guide() {
    let (simulator, mut host) = start(D800, false);
    host.exchange("IsDelta", "YesDelta").await;
    // Powered on at the home pose, but not homed: moves are refused.
    host.exchange("HTs", "000").await;
    host.exchange("G01 X0 Y0 Z-750", NOT_HOMED).await;
    assert_eq!(simulator.snapshot()["homed"], false);

    // Homing from the home pose takes only the settling time.
    assert_secs(host.timed("G28", "Ok").await, 0.5, TICK);
    assert_eq!(simulator.snapshot()["homed"], true);
    host.exchange("HTs", "111").await;
    host.exchange("Position", "0.00,0.00,-718.00").await;
    host.exchange("G93", "0.00,0.00,-718.00").await;
    host.exchange("G90", "Ok").await;

    let down = move_secs(32.0, 100.0, 1000.0, 0.0, 0.0);
    assert_secs(
        host.timed("G01 X0 Y0 Z-750 F100 A1000 J10000 S0 E0", "Ok")
            .await,
        down,
        TICK,
    );
    // The motion words stay for the next moves.
    let step = move_secs(10.0, 100.0, 1000.0, 0.0, 0.0);
    assert_secs(host.timed("G01 X10", "Ok").await, step, TICK);
    assert_secs(host.timed("G01 X0", "Ok").await, step, TICK);
    host.exchange("HTs", "000").await;
    host.exchange("G93", "0.00,0.00,-750.00").await;

    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/position/x"), 0.0, 1e-9);
    assert_close(number(&snapshot, "/position/z"), -750.0, 1e-9);
    assert_eq!(snapshot["kind"], "robot");
    assert_eq!(snapshot["queueLength"], 0);
}

#[tokio::test(start_paused = true)]
async fn homing_time_grows_with_the_distance_to_home() {
    let (_simulator, mut host) = start(D400, true);
    host.exchange("G01 X0 Y0 Z-658", "Ok").await;
    // 100 mm back up at 100 mm/s, plus 0.5 s.
    assert_secs(host.timed("G28", "Ok").await, 1.5, TICK);
    host.exchange("G93", "0.00,0.00,-558.00").await;
}

#[tokio::test(start_paused = true)]
async fn position_can_be_lettered() {
    let (_simulator, mut host) = start("delta-x-s-d600?position=lettered", true);
    host.exchange("Position", "X0 Y0 Z-608").await;
    // `G93` keeps its own form.
    host.exchange("G93", "0.00,0.00,-608.00").await;
    assert!(
        deltax_sim::Simulator::spawn("delta-x-s-d600?position=fancy", options(1.0, false)).is_err()
    );
    assert!(deltax_sim::Simulator::spawn("delta-x-s-d600?m501=load", options(1.0, false)).is_err());
}

// ───────────────────────── moves ─────────────────────────

#[tokio::test(start_paused = true)]
async fn moves_queue_and_each_answers_when_it_ends() {
    let (simulator, mut host) = start(D600, true);
    let start = Instant::now();
    host.send("G01 Z-650").await;
    host.send("G01 X100").await;
    host.send("G01 X0 Y100").await;
    let first = default_secs(42.0);
    let second = default_secs(100.0);
    let third = default_secs(100.0 * 2f64.sqrt());
    host.expect("Ok").await;
    assert_secs(start.elapsed(), first, TICK);
    host.expect("Ok").await;
    assert_secs(start.elapsed(), first + second, 2.0 * TICK);
    host.expect("Ok").await;
    assert_secs(start.elapsed(), first + second + third, 3.0 * TICK);
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/position/y"), 100.0, 1e-9);
    assert_eq!(snapshot["robot"]["movesCompleted"], 3);
}

#[tokio::test(start_paused = true)]
async fn motion_settings_are_modal_and_capped_by_the_specification() {
    let (simulator, mut host) = start(D800, true);
    host.exchange("M220", "F:1500.00 A:15000.00 J:550000.00 S:100.00 E:100.00")
        .await;
    // `M210` sets every word without moving; `M203 J`, `M204 A`, `M205 S` one at a time.
    host.exchange("M210 F2000 A4000 J800000 S30 E30", "Ok")
        .await;
    host.exchange("M203 J1200000", "Ok").await;
    host.exchange("M205 S40", "Ok").await;
    host.exchange(
        "M220 I0",
        "F:2000.00 A:4000.00 J:1200000.00 S:40.00 E:40.00",
    )
    .await;
    // Site: the required word missing.
    host.exchange("M203", GCODE_WRONG).await;
    host.exchange("M203 S500", GCODE_WRONG).await;
    host.exchange("M204", GCODE_WRONG).await;
    host.exchange("M205", GCODE_WRONG).await;
    host.exchange("M204 A5000", "Ok").await;
    assert_eq!(simulator.snapshot()["motion"]["a"], 5000.0);

    // 3 m/s and 50 m/s² at most, whatever is asked.
    host.exchange("G01 F9000 A90000 S0 E0", "Ok").await;
    let fast = move_secs(200.0, 3000.0, 50_000.0, 0.0, 0.0);
    assert_secs(host.timed("G01 Z-918", "Ok").await, fast, TICK);
    // A word out of range refuses the line and changes nothing.
    host.exchange("G01 X10 F0", GCODE_WRONG).await;
    host.exchange("G01 X10 S-1", GCODE_WRONG).await;
    assert_eq!(simulator.snapshot()["motion"]["f"], 9000.0);
    host.exchange("G93", "0.00,0.00,-918.00").await;
}

#[tokio::test(start_paused = true)]
async fn relative_moves_and_the_working_origin() {
    let (_simulator, mut host) = start(D800, true);
    host.exchange("G91", "Ok").await;
    host.exchange("G01 Z-50", "Ok").await;
    host.exchange("G01 X20 Y-10", "Ok").await;
    host.exchange("G93", "20.00,-10.00,-768.00").await;
    host.exchange("G90", "Ok").await;
    // Site example; absolute moves are then measured from the origin.
    host.exchange("M206 X20 Y-10 Z-750 W0 U0 V0", "Ok").await;
    host.exchange("G01 X0 Y0 Z0", "Ok").await;
    host.exchange("G93", "20.00,-10.00,-750.00").await;
    host.exchange("PositionOffset", "0.00,0.00,0.00").await;
    // The origin must lie inside the workspace.
    host.exchange("M206 X0 Y0 Z-500", OUTSIDE).await;
}

#[tokio::test(start_paused = true)]
async fn arcs_turn_clockwise_with_g2_and_counter_clockwise_with_g3() {
    let (simulator, mut host) = start(D800, true);
    host.exchange("G01 X50 Y0 Z-750", "Ok").await;
    // Site example: from X50 Y0, a quarter turn clockwise around X0 Y0.
    host.send("G02 X0 Y-50 I-50 J0 F200").await;
    let quarter = std::f64::consts::FRAC_PI_2 * 50.0;
    let secs = move_secs(quarter, 200.0, 15_000.0, 100.0, 100.0);
    tokio::time::sleep(Duration::from_secs_f64(secs / 2.0)).await;
    let snapshot = simulator.snapshot();
    // Half way: at -45°, below the X axis (timers round to 1 ms, 0.2 mm at 200 mm/s).
    assert_close(number(&snapshot, "/position/x"), 35.36, 0.3);
    assert_close(number(&snapshot, "/position/y"), -35.36, 0.3);
    assert_close(number(&snapshot, "/position/z"), -750.0, 1e-9);
    host.expect("Ok").await;
    host.exchange("G93", "0.00,-50.00,-750.00").await;

    // And back counter-clockwise.
    host.send("G03 X50 Y0 I0 J50").await;
    tokio::time::sleep(Duration::from_secs_f64(secs / 2.0)).await;
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/position/x"), 35.36, 0.3);
    assert_close(number(&snapshot, "/position/y"), -35.36, 0.3);
    host.expect("Ok").await;
    host.exchange("G93", "50.00,0.00,-750.00").await;

    // I and J are both required, and the end must lie on the circle.
    host.exchange("G02 X0 Y-50 I-50", GCODE_WRONG).await;
    host.exchange("G02 X0 Y-80 I-50 J0", GCODE_WRONG).await;
    // A full circle at the edge of the volume leaves it.
    host.exchange("G02 I-300 J0", OUTSIDE).await;
}

#[tokio::test(start_paused = true)]
async fn joint_moves_and_angles_are_not_simulated() {
    let (_simulator, mut host) = start(D400, true);
    host.exchange("G6 X20 Y0 Z0 F200", NOT_SIMULATED).await;
    host.exchange("Angle", NOT_SIMULATED).await;
}

#[tokio::test(start_paused = true)]
async fn moves_outside_the_working_volume_are_refused() {
    // D400: Ø400 down to Z-735, narrowing to Ø320 at Z-751; home Z-558.
    let (simulator, mut host) = start(D400, true);
    host.exchange("G01 X0 Y0 Z-752", OUTSIDE).await;
    host.exchange("G01 X0 Y0 Z-550", OUTSIDE).await;
    host.exchange("G01 X201 Y0 Z-600", OUTSIDE).await;
    host.exchange("G01 X142 Y142 Z-600", OUTSIDE).await;
    host.exchange("G01 X199 Y0 Z-600", "Ok").await;
    // In the narrowing part: 175 mm at Z-745.
    host.exchange("G01 X180 Y0 Z-745", OUTSIDE).await;
    host.exchange("G01 X170 Y0 Z-745", "Ok").await;
    host.exchange("G01 X0 Y0 Z-751", "Ok").await;
    assert_eq!(simulator.snapshot()["robot"]["errors"], 5);

    // `M207` raises the floor; below the volume it is refused, above home it is off.
    host.exchange("G01 Z-650", "Ok").await;
    host.exchange("M207 Z-700", "Ok").await;
    host.exchange("G01 Z-720", OUTSIDE).await;
    host.exchange("G01 Z-700", "Ok").await;
    host.exchange("M207 Z-800", GCODE_WRONG).await;
    host.exchange("M207 Z-500", "Ok").await;
    host.exchange("G01 Z-740", "Ok").await;
    host.exchange("M207 Z-700", "Ok").await;
    host.exchange("M207", "Ok").await;
    host.exchange("G01 Z-745", "Ok").await;

    // Other sizes reach further.
    let (_simulator, mut host) = start(D800, true);
    host.exchange("G01 X0 Y0 Z-968", "Ok").await;
    host.exchange("G01 X0 Y0 Z-969", OUTSIDE).await;
    host.exchange("G01 X399 Y0 Z-750", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn malformed_lines_and_overflows() {
    let (simulator, mut host) = start(D600, true);
    host.exchange("G01 X10 X20", GCODE_WRONG).await;
    host.exchange("G01 Q5", GCODE_WRONG).await;
    host.exchange("G01X10", GCODE_WRONG).await;
    host.exchange("M999", GCODE_WRONG).await;
    host.exchange("G28 X0", GCODE_WRONG).await;
    // Text that is not a command is ignored.
    host.expect_no_reply("Hello", ms(200)).await;
    // A line longer than 80 characters is lost.
    let long = format!("G01 X0 {}", "F100 ".repeat(20));
    host.expect_no_reply(&long, ms(200)).await;
    assert_eq!(simulator.snapshot()["robot"]["overlongLines"], 1);

    // 50 lines fit in the queue; the 51st is dropped without a reply.
    host.send("G4 P1000").await;
    for _ in 0..49 {
        host.send("G90").await;
    }
    host.send("G91").await;
    for _ in 0..50 {
        host.expect("Ok").await;
    }
    host.expect_silence(ms(500)).await;
    assert_eq!(simulator.snapshot()["robot"]["queueOverflows"], 1);
    assert_eq!(simulator.snapshot()["absolute"], true);
}

// ───────────────────────── outputs and inputs ─────────────────────────

#[tokio::test(start_paused = true)]
async fn digital_and_pwm_outputs() {
    let (simulator, mut host) = start(D400, false);
    let outputs = |simulator: &deltax_sim::Simulator| simulator.snapshot()["outputs"].clone();
    host.exchange("M03 D0 W1", "Ok").await;
    assert_eq!(outputs(&simulator)["digital"][0], true);
    host.exchange("M03 D1 D2 W1", "Ok").await;
    host.exchange("M03 D0 W0", "Ok").await;
    let o = outputs(&simulator);
    assert_eq!(o["digital"][0], false);
    assert_eq!(o["digital"][1], true);
    assert_eq!(o["digital"][2], true);
    host.exchange("M03 P3 W128", "Ok").await;
    host.exchange("M04 P4 W32768", "Ok").await;
    let o = outputs(&simulator);
    assert_close(number(&o, "/duty/3"), 128.0 / 255.0, 1e-9);
    assert_close(number(&o, "/duty/4"), 32768.0 / 65535.0, 1e-9);
    assert_eq!(o["digital"][3], true);
    host.exchange("M05 D2 D1 P4", "Ok").await;
    let o = outputs(&simulator);
    assert_eq!(o["digital"][1], false);
    assert_eq!(o["digital"][2], false);
    assert_eq!(o["digital"][3], true);
    assert_eq!(o["digital"][4], false);

    // W is always required; a bare M05 selects nothing; pins are 0-7.
    host.exchange("M03 D0", GCODE_WRONG).await;
    host.exchange("M03 D8 W1", GCODE_WRONG).await;
    host.exchange("M03 D0 W2", GCODE_WRONG).await;
    host.exchange("M03 P0 W256", GCODE_WRONG).await;
    host.exchange("M05", GCODE_WRONG).await;
    host.exchange("M05 P8", GCODE_WRONG).await;
    assert_eq!(outputs(&simulator)["digital"][3], true);
}

#[tokio::test(start_paused = true)]
async fn reading_inputs_and_input_reports() {
    let (simulator, mut host) = start(D800, false);
    simulator.set_input("I0", 1.0).unwrap();
    simulator.set_input("A1", 2478.0).unwrap();
    // Site example.
    assert_eq!(
        host.ask_lines("M07 I0 I3 A1", 3).await,
        ["I0 V1", "I3 V0", "A1 V2478"]
    );
    host.expect_silence(ms(200)).await;
    host.exchange("M07 I5", "I5 V0").await;
    host.exchange("M07", GCODE_WRONG).await;
    host.exchange("M07 I6", GCODE_WRONG).await;
    host.exchange("M07 A2", GCODE_WRONG).await;

    // Digital reports on change.
    host.exchange("M08 I3 B1 P0", "Ok").await;
    simulator.set_input("I3", 1.0).unwrap();
    host.expect("I3 V1").await;
    simulator.set_input("I3", 1.0).unwrap(); // no change, no report
    simulator.set_input("I3", 0.0).unwrap();
    host.expect("I3 V0").await;
    host.exchange("M08 I3 B0", "Ok").await;
    simulator.set_input("I3", 1.0).unwrap();
    host.expect_silence(ms(200)).await;

    // Analog reports every C microseconds.
    let start = Instant::now();
    host.exchange("M08 A1 C500000 P0", "Ok").await;
    host.expect("A1 V2478").await;
    assert_secs(start.elapsed(), 0.5, TICK);
    simulator.set_input("A1", 99999.0).unwrap();
    host.expect("A1 V4095").await;
    assert_secs(start.elapsed(), 1.0, TICK);
    host.exchange("M08 A1 C0", "Ok").await;
    host.expect_silence(ms(1000)).await;

    // RS485 (half duplex) and Ethernet are not accepted.
    host.exchange("M08 I3 P2", RS485).await;
    host.exchange("M08 I3 P4", GCODE_WRONG).await;

    // Inputs that serve the emergency stop send no reports.
    host.exchange("M600 A4 B5", "Ok").await;
    host.exchange("M08 I4", "Ok").await;
    simulator.set_input("I4", 1.0).unwrap();
    host.expect_silence(ms(200)).await;

    assert!(simulator.set_input("I6", 1.0).is_err());
    assert!(simulator.set_input("A2", 1.0).is_err());
    assert!(simulator.set_input("belt", 1.0).is_err());
}

// ───────────────────────── stop, resume, queue clear ─────────────────────────

#[tokio::test(start_paused = true)]
async fn stop_then_queue_clear_then_resume() {
    let (simulator, mut host) = start(D800, true);
    host.exchange("G01 F100 A1000 S0 E0", "Ok").await;
    host.send("G01 Z-918").await;
    host.send("G01 X100").await;
    host.send("G01 X0").await;
    tokio::time::sleep(ms(1000)).await;
    let stop = host.timed("Emergency:Stop", "Delta:Stop").await;
    assert!(stop < ms(5));
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["state"], "Stop");
    assert_eq!(snapshot["moving"], false);
    // The interrupted move is dropped; the two waiting ones stay.
    assert_eq!(snapshot["queueLength"], 2);
    let z = number(&snapshot, "/position/z");
    assert!(z < -718.0 && z > -918.0, "stopped part way, at {z}");
    // While stopped, G-code waits without a reply.
    host.expect_no_reply("G93", ms(500)).await;
    assert_eq!(simulator.snapshot()["queueLength"], 3);

    // The recovery order of the guide.
    host.exchange("Robot:QueueClear", "Ok").await;
    assert_eq!(simulator.snapshot()["queueLength"], 0);
    host.exchange("Emergency:Resume", "Delta:Resume").await;
    host.expect_silence(ms(500)).await;
    host.exchange("G28", "Ok").await;
    host.exchange("G90", "Ok").await;
    host.exchange("Position", "0.00,0.00,-718.00").await;
    assert_eq!(simulator.snapshot()["robot"]["queueCleared"], 3);
}

#[tokio::test(start_paused = true)]
async fn resume_without_queue_clear_runs_what_was_waiting() {
    let (simulator, mut host) = start(D600, true);
    host.send("G01 Z-700").await;
    host.send("G01 X50").await;
    tokio::time::sleep(ms(20)).await;
    host.exchange("Emergency:Pause", "Delta:Pause").await;
    assert_eq!(simulator.snapshot()["state"], "Pause");
    host.exchange("Emergency:Resume", "Delta:Resume").await;
    // `G01 X50` runs from where the robot stopped; the paused move is not finished.
    host.expect("Ok").await;
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/position/x"), 50.0, 1e-9);
    assert!(number(&snapshot, "/position/z") > -700.0);

    // A queue clear while a move runs leaves that move running.
    host.send("G01 X-50").await;
    host.send("G01 X0").await;
    host.exchange("Robot:QueueClear", "Ok").await;
    host.expect("Ok").await;
    host.expect_silence(ms(1000)).await;
    assert_close(number(&simulator.snapshot(), "/position/x"), -50.0, 1e-9);
}

#[tokio::test(start_paused = true)]
async fn reset_restarts_the_controller() {
    let (simulator, mut host) = start(D400, true);
    host.exchange("M03 D0 W1", "Ok").await;
    host.exchange("Emergency:Reset", "Delta:Reset").await;
    host.expect_no_reply("IsDelta", ms(1000)).await;
    tokio::time::sleep(ms(1000)).await;
    host.exchange("IsDelta", "YesDelta").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["homed"], false);
    assert_eq!(snapshot["outputs"]["digital"][0], false);
    assert_eq!(snapshot["robot"]["linesLostWhileBooting"], 1);
}

// ───────────────────────── settings and extra axes ─────────────────────────

#[tokio::test(start_paused = true)]
async fn extra_axes_are_enabled_and_reported() {
    let (simulator, mut host) = start(D800, true);
    host.exchange("G01 W90", GCODE_WRONG).await;
    host.exchange("M220 I1", GCODE_WRONG).await;
    host.exchange(
        "M60 D1 E1 I0 S15 R5 U8.333 P178 Q0 H45 A4000 J900000 F2000",
        "Ok",
    )
    .await;
    host.exchange("G93", "0.00,0.00,-718.00,45.00").await;
    host.exchange("G01 W90", "Ok").await;
    host.exchange("G93", "0.00,0.00,-718.00,90.00").await;
    host.exchange("G01 W180", OUTSIDE).await;
    host.exchange(
        "M220 I1",
        "WF:2000.00 WA:4000.00 WJ:800000.00 WS:30.00 WE:30.00",
    )
    .await;
    host.exchange("M211 F1000", "Ok").await;
    host.exchange(
        "M220 I1",
        "WF:1000.00 WA:4000.00 WJ:800000.00 WS:30.00 WE:30.00",
    )
    .await;
    assert_eq!(simulator.snapshot()["position"]["w"], 90.0);
    assert_eq!(simulator.snapshot()["axesEnabled"]["w"], true);
}

#[tokio::test(start_paused = true)]
async fn ports_network_and_saved_settings() {
    let (_simulator, mut host) = start(D600, false);
    host.exchange("M42 A1 B115200", "Ok").await;
    host.exchange("M41 A1", "Ok").await;
    assert_eq!(
        host.ask_lines("M49", 4).await,
        [
            "USB:1 BAUD:115200",
            "RS232:0 BAUD:115200",
            "RS485:1 BAUD:115200",
            "USB1:1 BAUD:115200"
        ]
    );
    host.exchange("M53 A10 B0 C0 D7", "Ok").await;
    host.exchange("M57", "IP:10.0.0.7").await;
    host.exchange("M53 A10 B0 C0", GCODE_WRONG).await;
    host.exchange("M52 A2 B23 C34 D45 E56 F67", "Ok").await;
    host.exchange("M51 B8080", "Ok").await;
    host.exchange("M50 A1", "Ok").await;
    host.exchange("M100 A1 B200 C2", RS485).await;

    // M500 saves, M502 reloads, M501 restores the factory values.
    host.exchange("M204 A9000", "Ok").await;
    host.exchange("M500", "Ok").await;
    host.exchange("M204 A100", "Ok").await;
    host.exchange("M502", "Ok").await;
    host.exchange("M220", "F:1500.00 A:9000.00 J:550000.00 S:100.00 E:100.00")
        .await;
    host.exchange("M501", "Ok").await;
    host.exchange("M220", "F:1500.00 A:15000.00 J:550000.00 S:100.00 E:100.00")
        .await;
    host.exchange("M57", "IP:192.168.1.98").await;
}

#[tokio::test(start_paused = true)]
async fn position_reports_while_moving() {
    let (_simulator, mut host) = start(D800, true);
    host.exchange("M100 A1 B200 C0", "Ok").await;
    host.expect_silence(ms(1000)).await;
    host.exchange("G01 F100 A100000 S100 E100", "Ok").await;
    host.send("G01 Z-768").await;
    let start = Instant::now();
    for expected in ["-738.00", "-758.00"] {
        let line = host.line().await;
        assert_eq!(line, format!("Position:0.00,0.00,{expected}"));
    }
    // The final position, then the reply.
    host.expect("Position:0.00,0.00,-768.00").await;
    host.expect("Ok").await;
    assert_secs(start.elapsed(), 0.5, 0.01);
    host.expect_silence(ms(1000)).await;
    host.exchange("M100 A2 B500", "Ok").await;
    host.expect("Position:0.00,0.00,-768.00").await;
    host.exchange("M100 A0", "Ok").await;
    host.expect_silence(ms(1000)).await;
}
