//! Elbot ARC controller (`ARC:`): an output on while a joint buffer path plays, as the arm's
//! firmware runs it, under paused time.

mod common;

use common::*;
use std::time::Duration;
use tokio::time::Instant;

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Every word `ARC:ARM` needs: job 5, controller output D2, no ArcOK input, heartbeat
/// `l` ms, start delay `s` ms, end delay `e` ms.
fn arm(l: u64, s: u64, e: u64) -> String {
    format!("ARC:ARM J5 T0 D2 Q0 I0 U0 V1 R0 A2000 B30 L{l} S{s} E{e}")
}

fn output(simulator: &deltax_sim::Simulator, pointer: &str) -> bool {
    simulator
        .snapshot()
        .pointer(pointer)
        .and_then(|v| v.as_bool())
        .unwrap()
}

/// The next line and when it came, in ms since `t0`.
async fn timed_line(host: &mut Host, t0: Instant) -> (String, u64) {
    let line = host.line().await;
    (line, t0.elapsed().as_millis() as u64)
}

#[tokio::test(start_paused = true)]
async fn a_run_switches_the_output_on_before_the_path_and_off_after_it() {
    let (simulator, mut host) = start("elbot", false);
    upload(&mut host, 0, 50.0, "J5 K0 C0", &smooth(51, 0.0, 10.0)).await;
    host.exchange(&arm(1500, 200, 100), "ARC:ARMED J5").await;
    host.exchange("ARC:STATE", "ARC:STATE SARMED J5 OC2 ARCOK0 OUT0 RNONE")
        .await;
    // The armed job's bank plays only through ARC:RUN.
    host.exchange(
        "G120 P0",
        "Unknown:Arc-managed exec buffer requires ARC:RUN",
    )
    .await;
    // A heartbeat is never answered.
    host.expect_no_reply("ARC:HB J5", ms(300)).await;

    let t0 = Instant::now();
    host.exchange("ARC:RUN J5 P0 H50", "ARC:IGNITING J5").await;
    assert!(output(&simulator, "/outputs/digital/2"));
    assert_eq!(simulator.snapshot()["arc"]["state"], "IGNITING");
    let mut lines = Vec::new();
    for _ in 0..6 {
        lines.push(timed_line(&mut host, t0).await);
        if lines.last().unwrap().0 == "EBUF:FINISHED P0" {
            // Still on until the end delay has passed.
            assert!(output(&simulator, "/outputs/digital/2"));
        }
    }
    let expected = [
        ("EBUF:STARTED P0", 200),
        ("ARC:ACTIVE J5", 200),
        ("EBUF:PATHDONE P0", 1200),
        ("ARC:ENDING J5", 1200),
        ("EBUF:FINISHED P0", 1200),
        ("ARC:DONE J5", 1300),
    ];
    for ((line, at), (want, want_at)) in lines.iter().zip(expected) {
        assert_eq!(line, want);
        assert!(
            at.abs_diff(want_at) <= 1,
            "{line} at {at} ms, not {want_at}"
        );
    }
    assert!(!output(&simulator, "/outputs/digital/2"));
    host.expect_silence(ms(3000)).await;
    host.exchange("ARC:STATE", "ARC:STATE SOFF J0 OC2 ARCOK0 OUT0 RNONE")
        .await;
    host.exchange("Angle", "10.000,3.333,0.000,0.000,0.000,0.000")
        .await;
    // Done: the bank is an ordinary one again.
    host.exchange("ARC:CLEAR", "Unknown:Arc controller has no latched fault")
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_missed_heartbeat_faults_and_stops_the_path() {
    let (simulator, mut host) = start("elbot", false);
    upload(&mut host, 0, 50.0, "J5 K0 C0", &smooth(151, 0.0, 30.0)).await;
    host.exchange(&arm(500, 0, 0), "ARC:ARMED J5").await;
    let t0 = Instant::now();
    host.exchange("ARC:RUN J5 P0 H50", "ARC:IGNITING J5").await;
    host.expect("EBUF:STARTED P0").await;
    host.expect("ARC:ACTIVE J5").await;
    tokio::time::sleep(ms(400)).await;
    host.send("ARC:HB J5").await;
    // The last heartbeat came at 400 ms: more than 500 ms later the controller faults.
    let (line, at) = timed_line(&mut host, t0).await;
    assert_eq!(line, "ARC:FAULT J5 RHEARTBEAT_TIMEOUT");
    assert_eq!(at, 901);
    assert!(!output(&simulator, "/outputs/digital/2"));
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["moving"], false);
    let q = angles(&host.ask("Angle").await);
    assert!(q[0] > 1.0 && q[0] < 29.0, "{q:?}");
    // The path never finishes; the arm is held and the banks are gone.
    host.expect_silence(ms(5000)).await;
    host.exchange("G90", "Delta:Robot is stopped or paused!")
        .await;
    host.exchange(
        "ARC:STATE",
        "ARC:STATE SFAULT J5 OC2 ARCOK0 OUT0 RHEARTBEAT_TIMEOUT",
    )
    .await;
    // A STOP leaves the fault latched.
    host.exchange("ARC:STOP J5", "ARC:STOPPED J5 RHEARTBEAT_TIMEOUT")
        .await;
    host.expect_no_reply("ARC:HB J5", ms(100)).await;
    // As on the arm, a refusal replaces the reason STATE shows, even while latched.
    host.exchange(&arm(500, 0, 0), "Unknown:Arc controller is not OFF")
        .await;
    host.exchange(
        "ARC:STATE",
        "ARC:STATE SFAULT J5 OC2 ARCOK0 OUT0 RArc controller is not OFF",
    )
    .await;
    host.exchange("ARC:CLEAR", "ARC:CLEARED J5").await;
    host.exchange("ARC:STATE", "ARC:STATE SOFF J0 OC2 ARCOK0 OUT0 RNONE")
        .await;
}

#[tokio::test(start_paused = true)]
async fn the_heartbeat_counts_from_arm_and_a_fault_there_does_not_stop_the_arm() {
    let (_simulator, mut host) = start("elbot", false);
    upload(&mut host, 0, 50.0, "J5 K0 C0", &smooth(51, 0.0, 10.0)).await;
    let t0 = Instant::now();
    host.exchange(&arm(1500, 0, 0), "ARC:ARMED J5").await;
    let (line, at) = timed_line(&mut host, t0).await;
    assert_eq!(line, "ARC:FAULT J5 RHEARTBEAT_TIMEOUT");
    assert_eq!(at, 1501);
    host.exchange("ARC:RUN J5 P0 H50", "Unknown:Arc controller is not ARMED")
        .await;
    // Not stopped: an ordinary move still runs.
    host.exchange("G07 X1", "Ok").await;
    host.exchange("ARC:CLEAR", "ARC:CLEARED J5").await;
}

#[tokio::test(start_paused = true)]
async fn a_stopped_arm_faults_the_run_before_the_output_goes_on() {
    let (simulator, mut host) = start("elbot", false);
    host.exchange(&arm(1500, 0, 0), "ARC:ARMED J5").await;
    assert_eq!(
        host.ask_lines("Motion:Stop", 2).await,
        ["Motion:Stopping", "Motion:Stopped"]
    );
    // (A stop purges the joint buffer: upload after it.)
    upload(&mut host, 0, 50.0, "J5 K0 C0", &smooth(51, 0.0, 10.0)).await;
    // Armed, the controller does not watch the arm; RUN does.
    host.exchange("ARC:STATE", "ARC:STATE SARMED J5 OC2 ARCOK0 OUT0 RNONE")
        .await;
    assert_eq!(
        host.ask_lines("ARC:RUN J5 P0 H50", 2).await,
        ["ARC:FAULT J5 RMOTION_STOPPED", "Unknown:MOTION_STOPPED"]
    );
    assert!(!output(&simulator, "/outputs/digital/2"));
    host.exchange("ARC:CLEAR", "ARC:CLEARED J5").await;
    // CLEAR with nothing latched, and a STOP of an armed controller.
    host.exchange("ARC:CLEAR", "Unknown:Arc controller has no latched fault")
        .await;
    host.exchange("Motion:Resume", "Motion:Resumed").await;
    host.exchange(&arm(1500, 0, 0), "ARC:ARMED J5").await;
    host.exchange(
        "ARC:STOP J6",
        "Unknown:Arc stop owner or job does not match",
    )
    .await;
    host.exchange("ARC:STOP", "ARC:STOPPED J5 RHOST_STOP").await;
    host.exchange("ARC:STATE", "ARC:STATE SOFF J0 OC2 ARCOK0 OUT0 RHOST_STOP")
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_stop_while_burning_turns_the_output_off_and_holds_the_arm() {
    let (simulator, mut host) = start("elbot", false);
    upload(&mut host, 0, 50.0, "J5 K0 C0", &smooth(151, 0.0, 30.0)).await;
    host.exchange(&arm(1500, 0, 0), "ARC:ARMED J5").await;
    host.exchange("ARC:RUN J5 P0 H50", "ARC:IGNITING J5").await;
    host.expect("EBUF:STARTED P0").await;
    host.expect("ARC:ACTIVE J5").await;
    tokio::time::sleep(ms(500)).await;
    host.exchange("ARC:STOP J5", "ARC:STOPPED J5 RHOST_STOP")
        .await;
    assert!(!output(&simulator, "/outputs/digital/2"));
    assert_eq!(simulator.snapshot()["moving"], false);
    host.expect_silence(ms(4000)).await;
    host.exchange("G90", "Delta:Robot is stopped or paused!")
        .await;
}

#[tokio::test(start_paused = true)]
async fn the_tool_output_forced_off_while_igniting_is_a_fault() {
    let (simulator, mut host) = start("elbot", false);
    upload(&mut host, 0, 50.0, "J5 K0 C0", &smooth(51, 0.0, 10.0)).await;
    host.exchange(
        "ARC:ARM J5 T1 D1 Q0 I0 U0 V1 R0 A2000 B30 L1500 S1000 E0",
        "ARC:ARMED J5",
    )
    .await;
    host.exchange(
        "M03 D1 W1 T1",
        "Unknown:Arc-managed output requires ARC:RUN",
    )
    .await;
    assert!(!output(&simulator, "/outputs/flange/1"));
    host.exchange("ARC:RUN J5 P0 H50", "ARC:IGNITING J5").await;
    assert!(output(&simulator, "/outputs/flange/1"));
    host.exchange("ARC:STATE", "ARC:STATE SIGNITING J5 OT1 ARCOK0 OUT1 RNONE")
        .await;
    assert_eq!(
        host.ask_lines("M05 T1 D1", 2).await,
        ["ARC:FAULT J5 RARC_OUTPUT_FORCED_OFF", "Ok"]
    );
    assert!(!output(&simulator, "/outputs/flange/1"));
    // Motion never starts.
    host.expect_silence(ms(2000)).await;
}

#[tokio::test(start_paused = true)]
async fn the_arc_ok_input_gates_the_start_and_watches_the_path() {
    let (simulator, mut host) = start("elbot", false);
    upload(&mut host, 0, 50.0, "J5 K0 C0", &smooth(101, 0.0, 10.0)).await;
    let with_input = "ARC:ARM J5 T0 D0 Q1 I3 U0 V1 R0 A500 B30 L3000 S0 E0";

    // Active before ignition: stuck.
    simulator.set_input("I3", 1.0).unwrap();
    host.exchange(with_input, "ARC:ARMED J5").await;
    assert_eq!(
        host.ask_lines("ARC:RUN J5 P0 H50", 2).await,
        ["ARC:FAULT J5 RARC_OK_STUCK", "Unknown:ARC_OK_STUCK"]
    );
    host.exchange("ARC:CLEAR", "ARC:CLEARED J5").await;

    // Never active: the ignition times out after A ms.
    simulator.set_input("I3", 0.0).unwrap();
    host.exchange(with_input, "ARC:ARMED J5").await;
    let t0 = Instant::now();
    host.exchange("ARC:RUN J5 P0 H50", "ARC:IGNITING J5").await;
    let (line, at) = timed_line(&mut host, t0).await;
    assert_eq!((line.as_str(), at), ("ARC:FAULT J5 RARC_OK_TIMEOUT", 500));
    host.exchange("ARC:CLEAR", "ARC:CLEARED J5").await;
    host.exchange("Motion:Resume", "Motion:Resumed").await;
    // The timeout's stop purged the banks.
    upload(&mut host, 0, 50.0, "J5 K0 C0", &smooth(101, 0.0, 10.0)).await;

    // Active for B ms after ignition: ARCOK, then the path; lost for B ms: a fault.
    host.exchange(with_input, "ARC:ARMED J5").await;
    let t0 = Instant::now();
    host.exchange("ARC:RUN J5 P0 H50", "ARC:IGNITING J5").await;
    tokio::time::sleep(ms(100)).await;
    simulator.set_input("I3", 1.0).unwrap();
    for (want, want_at) in [
        ("ARC:ARCOK J5", 130),
        ("EBUF:STARTED P0", 130),
        ("ARC:ACTIVE J5", 130),
    ] {
        let (line, at) = timed_line(&mut host, t0).await;
        assert_eq!((line.as_str(), at), (want, want_at));
    }
    tokio::time::sleep_until(t0 + ms(1000)).await;
    simulator.set_input("I3", 0.0).unwrap();
    let (line, at) = timed_line(&mut host, t0).await;
    assert_eq!((line.as_str(), at), ("ARC:FAULT J5 RARC_OK_LOST", 1030));
    assert!(!output(&simulator, "/outputs/digital/0"));
}

#[tokio::test(start_paused = true)]
async fn bad_parameters_get_the_firmware_errors() {
    let (_simulator, mut host) = start("elbot", false);
    let words = |change: &str| {
        let mut line = "ARC:ARM J5 T0 D2 Q0 I0 U0 V1 R0 A2000 B30 L1500 S0 E0".to_string();
        for word in change.split_whitespace() {
            let key = &word[..1];
            let at = line.find(&format!(" {key}")).unwrap() + 1;
            let end = line[at..].find(' ').map_or(line.len(), |n| at + n);
            line.replace_range(at..end, word);
        }
        line
    };
    let invalid = "Unknown:ARC ARM parameters are invalid";
    for (line, reply) in [
        ("ARC:ARM J5 D2".to_string(), invalid),
        (words("J0"), invalid),
        (words("T2"), invalid),
        (words("D256"), invalid),
        (words("A70000"), invalid),
        (
            words("A99"),
            "Unknown:Arc ignition timeout must be 100..10000 ms",
        ),
        (
            words("A10001"),
            "Unknown:Arc ignition timeout must be 100..10000 ms",
        ),
        (
            words("L499"),
            "Unknown:Arc heartbeat timeout must be 500..3000 ms",
        ),
        (
            words("L3001"),
            "Unknown:Arc heartbeat timeout must be 500..3000 ms",
        ),
        (
            words("S60001"),
            "Unknown:Arc start/end delay must be 0..60000 ms",
        ),
        (
            words("E60001"),
            "Unknown:Arc start/end delay must be 0..60000 ms",
        ),
        (words("B1001"), "Unknown:ArcOK debounce must be 0..1000 ms"),
        (words("D8"), "Unknown:Arc output is out of range"),
        (words("T1 D2"), "Unknown:Arc output is out of range"),
        (words("Q1 I10"), "Unknown:ArcOK input is out of range"),
        (words("Q1 U1 I2"), "Unknown:ArcOK input is out of range"),
        (
            "ARC:RUN J5 P0 H50".to_string(),
            "Unknown:Arc controller is not ARMED",
        ),
        (
            "ARC:RUN J5 P2 H50".to_string(),
            "Unknown:ARC RUN parameters are invalid",
        ),
        (
            "ARC:RUN J5 P0".to_string(),
            "Unknown:ARC RUN parameters are invalid",
        ),
        (
            "ARC:RUN P0 H50".to_string(),
            "Unknown:ARC RUN parameters are invalid",
        ),
        (
            "ARC:RUN J5 P0 H50 Q2".to_string(),
            "Unknown:ARC RUN parameters are invalid",
        ),
        ("ARC:NOPE".to_string(), "Unknown:ARC command!"),
        ("ARC:".to_string(), "Unknown:ARC command!"),
    ] {
        host.exchange(&line, reply).await;
    }
    // The last refusal is what STATE shows.
    host.exchange(
        "ARC:STATUS",
        "ARC:STATE SOFF J0 OC0 ARCOK0 OUT0 RArc controller is not ARMED",
    )
    .await;
    // Limits themselves are fine.
    host.exchange(&words("A100 L500 S60000 E60000"), "ARC:ARMED J5")
        .await;
    host.exchange(
        "ARC:RUN J6 P0 H50",
        "Unknown:Arc owner or job does not match",
    )
    .await;
    host.exchange(
        "ARC:RUN J5 P0 H50",
        "Unknown:Arc first EBUF bank is not ready",
    )
    .await;
    upload(&mut host, 1, 50.0, "J5 K1 C0", &smooth(51, 0.0, 10.0)).await;
    host.exchange(
        "ARC:RUN J5 P1 H50",
        "Unknown:Arc first EBUF bank is not ready",
    )
    .await;
    upload(&mut host, 0, 50.0, "J5 K0 C0", &smooth(51, 0.0, 10.0)).await;
    host.exchange(
        "ARC:RUN J5 P0 H50 Q1",
        "Unknown:Arc queued EBUF bank is not contiguous",
    )
    .await;
    // Another link does not own it.
    let mut other = Host::new(_simulator.connect());
    other
        .exchange(
            "ARC:RUN J5 P0 H50",
            "Unknown:Arc owner or job does not match",
        )
        .await;
}
