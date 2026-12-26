//! Elbot (six-axis arm): scripted sessions from `docs/reference/devices/robot-elbot.md`, run
//! under paused time.

mod common;

use common::*;
use std::time::Duration;

const HOME: &str = "+000.000,+855.000,+875.000,-090.000,+000.000,+000.000";
const STOPPED: &str = "Delta:Robot is stopped or paused!";
const OUTSIDE: &str = "Unknown:DesiredPoint is outside the moving area!";
const RESUME_FAILED: &str = "Unknown:Emergency resume failed; robot remains stopped";

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn flag(state: &str, key: &str) -> bool {
    state.contains(&format!(" {key}=1"))
}

#[tokio::test(start_paused = true)]
async fn dry_run_detects_a_fast_wrist_at_the_start_and_accepts_the_ready_approach() {
    let sim = deltax_sim::Simulator::spawn_for_dry_run("elbot", Default::default()).unwrap();
    let mut host = Host::new(sim.connect());
    // Close to a straight wrist, the first few mm need a large turn of J4.
    host.exchange("G07 X0.35 Y-0.04 Z0.09 W-0.13 U-0.39 R0.18 F20", "Ok")
        .await;
    let before = host.ask("Position").await;
    let line = "G01 X-719 Y-291 Z937 W-162 U-3.84 V-178 F400";
    let error = host.ask(line).await;
    assert!(
        error.contains("J4") && error.contains("250.00 deg/s"),
        "{error}"
    );
    assert_eq!(host.ask("Position").await, before);
    host.exchange("G07 X0 Y0 Z0 W0 U-90 R0 F20", "Ok").await;
    host.exchange(line, "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn dry_run_checks_joint_moves_before_clamping_and_respects_short_ramps() {
    let sim = deltax_sim::Simulator::spawn_for_dry_run("elbot", Default::default()).unwrap();
    let mut host = Host::new(sim.connect());
    host.exchange("G07 X1 F300 A100", "Ok").await;
    let error = host.ask("G07 X150 F300 A4000").await;
    assert!(
        error.contains("J1") && error.contains("180.00 deg/s"),
        "{error}"
    );
    host.exchange("G07 R150 F300 A4000", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn it_answers_the_handshake_and_names_itself() {
    let (_simulator, mut host) = start("elbot", false);
    host.exchange("IsElbot", "YesElbot").await;
    assert_eq!(
        host.ask_lines("Infor", 4).await,
        [
            "@Delta X Robotics",
            "Main_board_version: V2.0",
            "Firmware_version: 1.00",
            "Model: ELBOT-V1",
        ]
    );
    host.exchange("FirmwareVersion", "FirmwareVersion:1.00")
        .await;
    host.exchange("ROBOTMODEL", "MODEL:ELBOT-V1").await;
    host.exchange("IsDelta", "Unknown:Gcode!").await;
}

#[tokio::test(start_paused = true)]
async fn power_on_at_the_home_angles_with_the_drives_on() {
    let (_simulator, mut host) = start("elbot", false);
    host.exchange("Position", HOME).await;
    host.exchange("G93", HOME).await;
    host.exchange("Angle", "0.000,0.000,0.000,0.000,0.000,0.000")
        .await;
    let state = host.ask("M463").await;
    assert!(
        state.starts_with("MotorState:axes=6 status_words=[0x1637"),
        "{state}"
    );
    for key in [
        "fault",
        "maintenance_disabled",
        "estop_latched",
        "robot_stop",
    ] {
        assert!(!flag(&state, key), "{key}: {state}");
    }
    // Home from the home angles takes no time.
    host.exchange("G28", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn a_linear_move_goes_where_it_was_sent_and_ends_with_ok() {
    let (simulator, mut host) = start("elbot", false);
    host.exchange("G90", "Ok").await;
    host.exchange("M210 F200 A2000 J100000 S0 E0", "Ok").await;
    let took = host.timed("G01 X100 Y700 Z600 W-90 U0 V0", "Ok").await;
    assert!(took.as_secs_f64() > 1.0, "{took:?}");
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/position/x"), 100.0, 0.01);
    assert_close(number(&snapshot, "/position/y"), 700.0, 0.01);
    assert_close(number(&snapshot, "/position/z"), 600.0, 0.01);
    assert_close(number(&snapshot, "/position/w"), -90.0, 0.01);
    host.exchange(
        "Position",
        "+100.000,+700.000,+600.000,-090.000,+000.000,+000.000",
    )
    .await;
    // Turning the tool only.
    host.exchange("G91", "Ok").await;
    host.exchange("G01 V30", "Ok").await;
    assert_close(number(&simulator.snapshot(), "/position/v"), 30.0, 0.01);
    host.exchange("G90", "Ok").await;
    // Out of reach: refused, nothing moves.
    host.exchange("G01 X0 Y2000", OUTSIDE).await;
    assert_close(number(&simulator.snapshot(), "/position/y"), 700.0, 0.01);
    host.exchange(
        "G01 F0",
        "Unknown:Motion parameters require finite F/A/J > 0 and 0 <= Vs/Ve <= F",
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn an_arc_goes_far_round_the_base() {
    // From the pick side of the arm to the far side of a pallet: 155° round the base, the
    // tool kept pointing down. The end cannot be solved straight from where the arm starts.
    let (simulator, mut host) = start("elbot", false);
    host.exchange("G90", "Ok").await;
    host.exchange("M210 F300 A2000 J100000 S0 E0", "Ok").await;
    host.exchange("G07 X0 Y0 Z0 W0 U-90 R0", "Ok").await;
    host.exchange("G01 X700 Y-250 Z650 W180 U0 V0", "Ok").await;
    host.exchange("G03 X-525.595 Y525.595 I-700 J250 W180 U0 V0", "Ok")
        .await;
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/position/x"), -525.595, 0.01);
    assert_close(number(&snapshot, "/position/y"), 525.595, 0.01);
    assert_close(number(&snapshot, "/position/z"), 650.0, 0.01);
    // Still refused: an end out of reach.
    host.exchange("G03 X-2000 Y0 I-1000 J0", OUTSIDE).await;
}

#[tokio::test(start_paused = true)]
async fn a_joint_move_and_home() {
    let (simulator, mut host) = start("elbot", false);
    host.exchange("G07 X30 Y10 Z-5 W0 U20 R45 F60", "Ok").await;
    host.exchange("Angle", "30.000,10.000,-5.000,0.000,20.000,45.000")
        .await;
    // A joint beyond its limit.
    host.exchange("G07 Z120", OUTSIDE).await;
    host.exchange("G28", "Ok").await;
    host.exchange("Position", HOME).await;
    assert_eq!(simulator.snapshot()["moving"], false);
}

#[tokio::test(start_paused = true)]
async fn stop_latches_until_resume() {
    let (_simulator, mut host) = start("elbot", false);
    host.send("G01 Y600").await;
    tokio::time::sleep(ms(100)).await;
    host.exchange("Emergency:Stop", "Delta:Stop").await;
    // The move's Ok never comes; G codes are refused; M463 still answers.
    host.exchange("G01 Y700", STOPPED).await;
    let state = host.ask("M463").await;
    assert!(flag(&state, "estop_latched"), "{state}");
    // M85 does not get round the latch.
    host.exchange("M85", "DriveEnable:FAIL").await;
    host.exchange("Emergency:Resume", "Delta:Resume").await;
    host.exchange("Emergency:Resume", RESUME_FAILED).await;
    host.exchange("G01 Y700", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn motors_off_holds_the_arm_until_m85() {
    let (_simulator, mut host) = start("elbot", false);
    host.exchange("M84", "Ok").await;
    let state = host.ask("M463").await;
    assert!(flag(&state, "maintenance_disabled"), "{state}");
    assert!(state.contains("[0x1640"), "{state}");
    host.exchange("G01 Y700", STOPPED).await;
    // Not a latch: Emergency:Resume has nothing to leave.
    host.exchange("Emergency:Resume", RESUME_FAILED).await;
    host.exchange("M85", "Ok").await;
    host.exchange("G01 Y700", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn a_drive_fault_holds_the_robot_until_m208() {
    let (simulator, mut host) = start("elbot", false);
    host.exchange("M208", "DriveFault:None").await;
    host.send("G01 Y500").await;
    tokio::time::sleep(ms(100)).await;
    simulator.set_input("fault", 3.0).expect("fault");
    host.expect("DriveFault:CODE=0x2310 NODE=3 SW=0x1608").await;
    host.exchange("G01 Y700", STOPPED).await;
    host.exchange("Emergency:Resume", RESUME_FAILED).await;
    let state = host.ask("M463").await;
    assert!(flag(&state, "fault"), "{state}");
    host.exchange("M208", "DriveFault:ResetOK").await;
    host.exchange("G01 Y700", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn the_emergency_stop_button_latches() {
    let (simulator, mut host) = start("elbot", false);
    simulator.set_input("estop", 1.0).expect("press");
    host.expect("Delta:EStop Pressing!").await;
    host.exchange("G01 Y700", "Delta:EStop Pressing!").await;
    host.exchange("Emergency:Resume", RESUME_FAILED).await;
    simulator.set_input("estop", 0.0).expect("release");
    host.exchange("Emergency:Resume", "Delta:Resume").await;
    host.exchange("G01 Y700", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn outputs_and_inputs() {
    let (simulator, mut host) = start("elbot", false);
    host.exchange("M03 D0 W1", "Ok").await;
    host.exchange("M03 D1 T1", "Ok").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["outputs"]["tool"], true);
    assert_eq!(snapshot["outputs"]["flange"][1], true);
    host.exchange("M05 D0", "Ok").await;
    simulator.set_input("I7", 1.0).expect("input");
    simulator.set_input("A2", 1000.0).expect("input");
    assert_eq!(host.ask_lines("M07 I7 A2", 2).await, ["I7 V1", "A2 V1000"]);
    assert!(simulator.set_input("I10", 1.0).is_err());
    simulator.set_input("T1", 1.0).unwrap();
    assert_eq!(
        host.ask_lines("M07 I1 I0 T1", 2).await,
        ["TI0 V0", "TI1 V1"]
    );
    host.exchange("M03 D2 W1 T1", "Unknown:Gcode!").await;
    host.exchange("M03 P1 W256", "Unknown:Invalid output level")
        .await;
    host.exchange("M04 P1 W32768", "Ok").await;
    assert_eq!(simulator.snapshot()["outputs"]["dac"][1], 2047);
    host.exchange("M05 P1", "Ok").await;
    assert_eq!(simulator.snapshot()["outputs"]["dac"][1], 0);
    host.exchange("M08 I1 B1 T1", "Ok").await;
    simulator.set_input("T1", 0.0).unwrap();
    host.expect("TI1 V0").await;
}

#[tokio::test(start_paused = true)]
async fn the_jog_runs_while_the_heartbeat_comes() {
    let (simulator, mut host) = start("elbot", false);
    // Away from the straight wrist of the home pose, where a tool jog cannot keep its turn.
    host.exchange("G01 X0 Y700 Z600 F200", "Ok").await;
    host.exchange("Jog:STATE", "Jog:State IDLE").await;
    host.exchange("Jog:START T1 F0 X50", "Jog:Started").await;
    for _ in 0..10 {
        tokio::time::sleep(ms(100)).await;
        host.send("Jog:HEARTBEAT").await;
    }
    host.exchange("Jog:STATE", "Jog:State ACTIVE").await;
    assert_eq!(simulator.snapshot()["moving"], true);
    host.send("Jog:STOP").await;
    host.expect("Jog:Stopping").await;
    host.expect("Jog:Stopped USER").await;
    // About a second at 50 mm/s along X; nothing else changed.
    let snapshot = simulator.snapshot();
    let x = number(&snapshot, "/position/x");
    assert!((45.0..=56.0).contains(&x), "{x}");
    assert_close(number(&snapshot, "/position/y"), 700.0, 0.05);
    assert_close(number(&snapshot, "/position/w"), -90.0, 0.05);
    host.exchange("Jog:STOP", "Jog:Stopped IDLE").await;

    // No heartbeat: it stops by itself.
    host.exchange("Jog:START T1 F0 Z-20", "Jog:Started").await;
    host.expect("Jog:Stopping").await;
    host.expect("Jog:Stopped DEADMAN").await;
    let z = number(&simulator.snapshot(), "/position/z");
    assert!((591.0..600.0).contains(&z), "{z}");

    // A joint jog: J1 at −30°/s for 0.3 s.
    let before = number(&simulator.snapshot(), "/joints/0");
    host.exchange("Jog:START T0 N0 Q-30", "Jog:Started").await;
    tokio::time::sleep(ms(300)).await;
    host.exchange("Jog:STOP", "Jog:Stopping").await;
    host.expect("Jog:Stopped USER").await;
    let j1: f64 = host
        .ask("Angle")
        .await
        .split(',')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!((8.0..=10.0).contains(&(before - j1)), "{before} → {j1}");
}

#[tokio::test(start_paused = true)]
async fn a_jog_is_refused_when_the_arm_cannot_move() {
    let (simulator, mut host) = start("elbot", false);
    host.exchange("Jog:START T1 F0 X500", "Jog:Rejected INVALID")
        .await;
    host.exchange("Jog:START T2", "Jog:Rejected INVALID").await;
    host.exchange("Emergency:Stop", "Delta:Stop").await;
    host.exchange("Jog:START T1 F0 X10", "Jog:Rejected ROBOT_STOP")
        .await;
    host.exchange("Emergency:Resume", "Delta:Resume").await;
    host.exchange("M84", "Ok").await;
    host.exchange("Jog:START T1 F0 X10", "Jog:Rejected DRIVE_NOT_READY")
        .await;
    host.exchange("M85", "Ok").await;
    // The emergency stop button ends a running jog.
    host.exchange("Jog:START T1 F0 X10", "Jog:Started").await;
    simulator.set_input("estop", 1.0).unwrap();
    host.expect("Delta:EStop Pressing!").await;
    host.exchange("Jog:STATE", "Jog:State IDLE").await;
    host.exchange("Jog:START T1 F0 X10", "Jog:Rejected ESTOP")
        .await;
}
