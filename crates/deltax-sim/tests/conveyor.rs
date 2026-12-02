//! X Conveyor / X Encoder board (firmware 2.1.1): scripted sessions from
//! `docs/reference/devices/conveyor-encoder-x.md`, run under paused time.

mod common;

use common::*;
use deltax_contract::ErrorCode;
use deltax_sim::Simulator;
use std::time::Duration;
use tokio::time::Instant;

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

async fn sleep_ms(millis: u64) {
    tokio::time::sleep(ms(millis)).await;
}

const RESET_NET: [&str; 6] = [
    "E_port:8844",
    "E_ip:0.0.0.0",
    "E_dns:0.0.0.0",
    "E_gateway:0.0.0.0",
    "E_subnet:0.0.0.0",
    "E_mac:222.173.190.239.254.50",
];

fn snapshot_bools(simulator: &Simulator, field: &str) -> Vec<bool> {
    simulator.snapshot()[field]
        .as_array()
        .unwrap_or_else(|| panic!("{field} is not a list"))
        .iter()
        .map(|v| v.as_bool().expect("bool"))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn both_model_ids_are_the_same_board() {
    for model in ["x-conveyor", "x-encoder"] {
        let (simulator, mut host) = start(model, false);
        host.exchange("IsXConveyor", "YesXConveyor").await;
        host.exchange("IsXEncoder", "YesXEncoder").await;
        host.exchange("FirmwareVersion", "FirmwareVersion:2.1.1")
            .await;
        host.exchange("Date", "FirmwareDate:27/10/2026").await;
        host.exchange("MainboardVersion", "MainboardVersion:2.1")
            .await;
        host.exchange("Address", "Address:1").await;
        host.exchange("Address:65535", "Ok").await;
        host.exchange("Address", "Address:65535").await;
        host.expect_no_reply("Address:65536", ms(500)).await;
        // Queries are not followed by `Ok`.
        host.expect_silence(ms(500)).await;
        let snapshot = simulator.snapshot();
        assert_eq!(snapshot["kind"], "conveyor");
        assert_eq!(snapshot["profile"], model);
        assert_eq!(snapshot["model"], model);
        assert_eq!(snapshot["address"], 65535);
    }
}

#[tokio::test(start_paused = true)]
async fn documented_example_session() {
    let (simulator, mut host) = start("x-conveyor", false);
    host.exchange("IsXConveyor", "YesXConveyor").await;
    host.exchange("M310 1", "Ok").await;
    host.exchange("M313 300", "Ok").await;
    // `Ok` is sent when the move ends: 123 mm at 500 mm/s² never reach 300 mm/s.
    let travel = host.timed("M312 123", "Ok").await;
    assert_secs(travel, 2.0 * (123f64 / 500.0).sqrt(), TICK);
    // Not in velocity mode: answered, nothing happens.
    host.exchange("M311 200", "Ok").await;
    assert_eq!(simulator.snapshot()["targetVelocity"], 0.0);
    // Only in mode 0: answered, pins unchanged.
    host.exchange("M314 P2 V1", "Ok").await;
    assert_eq!(simulator.snapshot()["pins"]["en"], false);
    host.exchange("M315", "M:1 S:31.83 R:0").await;
    host.exchange("M315 S31.83", "Ok").await;

    host.exchange("M317 R", "Ok").await;
    host.exchange("M312 128.32", "Ok").await;
    host.exchange("M317", "P0:5.32").await;

    host.exchange("M316 1", "Ok").await;
    host.exchange("M318 R1", "Ok").await;
    let begin = Instant::now();
    host.exchange("M317 T500", "Ok").await;
    host.exchange("M318", "M:1 C:2 S:10.24 R:1 T:500").await;
    host.expect("P0:0.00").await;
    assert_secs(begin.elapsed(), 0.5, TICK);
    host.expect("P0:0.00").await;
    assert_secs(begin.elapsed(), 1.0, TICK);
    host.exchange("M317 T0", "Ok").await;
    host.expect_silence(ms(2000)).await;

    host.exchange("M316 2", "Ok").await;
    simulator.set_input("encoderB", 1.0).unwrap();
    host.exchange("M319 V1", "I1 V1").await;

    host.exchange("M395 18 52 86 120 171 5", "Ok").await;
    host.exchange("M391 192 168 0 2", "Ok").await;
    host.exchange("M392 192 168 0 1", "Ok").await;
    host.exchange("M393 192 168 0 1", "Ok").await;
    host.exchange("M394 255 255 255 0", "Ok").await;
    assert_eq!(
        host.ask_lines("M397", 6).await,
        [
            "E_port:8844",
            "E_ip:192.168.0.2",
            "E_dns:192.168.0.1",
            "E_gateway:192.168.0.1",
            "E_subnet:255.255.255.0",
            "E_mac:18.52.86.120.171.5",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn documented_io_examples() {
    let (simulator, mut host) = start("x-conveyor", false);
    host.exchange("M333 P0 F0", "Ok").await;
    host.exchange("M330 P0 V1", "Ok").await;
    assert_eq!(
        snapshot_bools(&simulator, "outputs"),
        [true, false, false, false]
    );
    simulator.set_input("I0", 1.0).unwrap();
    host.exchange("M331 V0", "I0 V1").await;
    host.exchange("M332 I0 F1 V50", "Ok").await;
    host.exchange("M332 I0", "I0 F1 V50.00").await;
    host.exchange("M333 P1 F2 V50", "Ok").await;
    host.exchange("M333 P1", "O1 F2 V50.00").await;
    host.exchange("M330 P1 V1", "Unknown:Output has function!")
        .await;
    assert_eq!(host.ask_lines("M399", 6).await, RESET_NET);
    host.exchange("Reset", "XConveyor Reset").await;
    host.expect_silence(ms(2000)).await;
}

#[tokio::test(start_paused = true)]
async fn mode_0_drives_the_motor_pins() {
    let (simulator, mut host) = start("x-conveyor", false);
    assert_eq!(simulator.snapshot()["mode"], 0);
    host.exchange("M315", "M:0 S:31.83 R:0").await;
    host.exchange("M314 P2 V1", "Ok").await;
    host.exchange("M314 P0 V1", "Ok").await;
    host.exchange("M314 P1 V1", "Ok").await;
    host.exchange("M314 P1 V0", "Ok").await;
    assert_eq!(
        simulator.snapshot()["pins"],
        serde_json::json!({ "pul": true, "dir": false, "en": true })
    );
    // The order must be P then V, and there are three pins.
    host.expect_no_reply("M314 V0 P2", ms(500)).await;
    host.expect_no_reply("M314 P3 V1", ms(500)).await;
    // Motion commands do nothing here: `M311` is still answered, `M312` is not.
    host.exchange("M311 100", "Ok").await;
    host.expect_no_reply("M312 50", ms(1000)).await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["moving"], false);
    assert_eq!(snapshot["position"], 0.0);
}

#[tokio::test(start_paused = true)]
async fn mode_1_moves_to_positions() {
    let (simulator, mut host) = start("x-conveyor", false);
    host.exchange("M310 1", "Ok").await;
    // Defaults: 50 mm/s (site) and 500 mm/s²: 100 mm take 0.1 s + 1.9 s + 0.1 s.
    let begin = Instant::now();
    host.send("M312 100").await;
    sleep_ms(1000).await;
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/position"), 47.5, 1e-6);
    assert_close(number(&snapshot, "/velocity"), 50.0, 1e-6);
    assert_eq!(snapshot["moving"], true);
    assert_eq!(snapshot["moveTarget"], 100.0);
    assert_eq!(snapshot["positionReached"], false);
    // Position moves are not queued: a second one is ignored without a reply.
    host.expect_no_reply("M312 200", ms(500)).await;
    // `M311` never interrupts a position move; `M313` applies to later moves.
    host.exchange("M311 80", "Ok").await;
    host.exchange("M313 10", "Ok").await;
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), 2.1, TICK);
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["position"], 100.0);
    assert_eq!(snapshot["positionReached"], true);
    assert_eq!(snapshot["moving"], false);

    // Already there: `Ok` at once. Re-sending the active mode does not move the origin.
    assert!(host.timed("M312 100", "Ok").await < ms(1));
    host.exchange("M310 1", "Ok").await;
    assert_eq!(simulator.snapshot()["position"], 100.0);
    // 10 mm at 10 mm/s: 0.02 s + 0.98 s + 0.02 s.
    assert_secs(host.timed("M312 110", "Ok").await, 1.02, TICK);

    // `M315 P` stops a move at once and keeps the position reached so far.
    host.send("M312 0").await;
    sleep_ms(1000).await;
    host.exchange("M315 P", "Ok").await;
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/position"), 100.1, 0.02);
    assert_eq!(snapshot["moving"], false);
    assert_eq!(snapshot["positionReached"], false);
    host.expect_silence(ms(15_000)).await;
    // Site: the next `M312` works directly.
    host.exchange("M312 105", "Ok").await;
    assert_eq!(simulator.snapshot()["position"], 105.0);

    // The absolute value is used and limited to 20000 pulses/s.
    host.exchange("M313 -300", "Ok").await;
    assert_eq!(simulator.snapshot()["motor"]["positionSpeed"], 300.0);
    host.exchange("M313 5000", "Ok").await;
    let limit = 20_000.0 / 31.83;
    assert_close(
        number(&simulator.snapshot(), "/motor/positionSpeed"),
        limit,
        1e-9,
    );
    assert_close(
        number(&simulator.snapshot(), "/motor/speedLimit"),
        limit,
        1e-9,
    );
    host.expect_no_reply("M313 0", ms(500)).await;

    // A change to a different mode resets the motor position.
    host.exchange("M310 2", "Ok").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["position"], 0.0);
    assert_eq!(snapshot["positionReached"], false);
    // Not in position mode any more.
    host.expect_no_reply("M312 5", ms(1000)).await;
}

#[tokio::test(start_paused = true)]
async fn mode_2_runs_at_a_speed() {
    let (simulator, mut host) = start("x-conveyor", false);
    host.exchange("M310 2", "Ok").await;
    // `Ok` acknowledges the request, not that the speed is reached.
    assert!(host.timed("M311 100", "Ok").await < ms(1));
    let state = |simulator: &Simulator| {
        let snapshot = simulator.snapshot();
        (
            number(&snapshot, "/position"),
            number(&snapshot, "/velocity"),
        )
    };
    let check = |simulator: &Simulator, position: f64, velocity: f64| {
        let (p, v) = state(simulator);
        assert_close(p, position, 1e-6);
        assert_close(v, velocity, 1e-6);
    };
    // 500 mm/s²: 100 mm/s after 0.2 s and 10 mm.
    sleep_ms(100).await;
    check(&simulator, 2.5, 50.0);
    sleep_ms(100).await;
    check(&simulator, 10.0, 100.0);
    sleep_ms(1000).await;
    check(&simulator, 110.0, 100.0);
    assert_eq!(simulator.snapshot()["targetVelocity"], 100.0);
    assert_eq!(simulator.snapshot()["moving"], true);
    // The encoder on the belt has seen the same distance.
    host.exchange("M317", "P0:110.00").await;

    // A reversal slows down to zero first.
    host.exchange("M311 -100", "Ok").await;
    sleep_ms(200).await;
    check(&simulator, 120.0, 0.0);
    sleep_ms(200).await;
    check(&simulator, 110.0, -100.0);
    // Zero requests a stop.
    host.exchange("M311 0", "Ok").await;
    sleep_ms(100).await;
    assert_eq!(simulator.snapshot()["moving"], true);
    sleep_ms(100).await;
    check(&simulator, 100.0, 0.0);
    assert_eq!(simulator.snapshot()["moving"], false);
    host.exchange("M317", "P0:100.00").await;

    // The speed is limited to 20000 pulses/s.
    host.exchange("M311 10000", "Ok").await;
    assert_close(
        number(&simulator.snapshot(), "/targetVelocity"),
        20_000.0 / 31.83,
        1e-9,
    );
    host.exchange("M311 -10000", "Ok").await;
    assert_close(
        number(&simulator.snapshot(), "/targetVelocity"),
        -20_000.0 / 31.83,
        1e-9,
    );
    // Acceleration 0 means no ramp.
    host.exchange("M315 A0", "Ok").await;
    host.exchange("M311 50", "Ok").await;
    assert_eq!(simulator.snapshot()["velocity"], 50.0);
    host.expect_no_reply("M315 A-1", ms(100)).await;
    // More pulses per mm lower the limit.
    host.exchange("M315 S400", "Ok").await;
    host.exchange("M311 80", "Ok").await;
    assert_eq!(simulator.snapshot()["targetVelocity"], 50.0);
}

#[tokio::test(start_paused = true)]
async fn mode_3_is_driven_by_the_inputs() {
    let (simulator, mut host) = start("x-conveyor", false);
    let set = |name: &str, level: bool| {
        simulator
            .set_input(name, f64::from(u8::from(level)))
            .unwrap()
    };
    let target = || number(&simulator.snapshot(), "/targetVelocity");
    host.exchange("M310 3", "Ok").await;
    host.exchange("M332 I0 F1 V50", "Ok").await;
    host.exchange("M332 I1 F2 V20", "Ok").await;
    host.exchange("M332 I2 F3 V-30", "Ok").await;
    host.exchange("M332 I3 F4", "Ok").await;
    assert_eq!(
        host.ask_lines("M332", 4).await,
        [
            "I0 F1 V50.00",
            "I1 F2 V20.00",
            "I2 F3 V-30.00",
            "I3 F4 V0.00"
        ]
    );

    // F1 fires once the input has been 1 for 25 ms.
    set("I0", true);
    sleep_ms(20).await;
    assert_eq!(target(), 0.0);
    sleep_ms(10).await;
    assert_eq!(target(), 50.0);
    set("I0", false);
    // A shorter pulse does nothing.
    set("I0", true);
    sleep_ms(10).await;
    set("I0", false);
    sleep_ms(50).await;
    assert_eq!(target(), 50.0);
    set("I0", true);
    sleep_ms(30).await;
    set("I0", false);
    assert_eq!(target(), 100.0);
    // F2 lowers the target.
    set("I1", true);
    sleep_ms(30).await;
    set("I1", false);
    assert_eq!(target(), 80.0);
    // F3 (relative move) is only accepted when stopped.
    set("I2", true);
    sleep_ms(30).await;
    set("I2", false);
    assert_eq!(simulator.snapshot()["moveTarget"], serde_json::Value::Null);
    // F4 requests zero speed.
    set("I3", true);
    sleep_ms(30).await;
    set("I3", false);
    assert_eq!(target(), 0.0);
    assert_eq!(simulator.snapshot()["moving"], true);
    sleep_ms(300).await;
    assert_eq!(simulator.snapshot()["moving"], false);

    // Stopped: F3 moves 30 mm backwards at the `M313` speed, without any `Ok`.
    let from = number(&simulator.snapshot(), "/position");
    set("I2", true);
    sleep_ms(30).await;
    set("I2", false);
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/moveTarget"), from - 30.0, 1e-9);
    assert_eq!(snapshot["moving"], true);
    // F1 is ignored during a position move.
    set("I0", true);
    sleep_ms(30).await;
    set("I0", false);
    assert_eq!(target(), 0.0);
    sleep_ms(700).await;
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/position"), from - 30.0, 1e-9);
    assert_eq!(snapshot["positionReached"], true);
    assert_eq!(snapshot["moving"], false);
    // F4 stops a position move at once.
    set("I2", true);
    sleep_ms(30).await;
    set("I2", false);
    assert_eq!(simulator.snapshot()["moving"], true);
    set("I3", true);
    sleep_ms(30).await;
    set("I3", false);
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["moving"], false);
    assert_eq!(snapshot["moveTarget"], serde_json::Value::Null);
    host.expect_silence(ms(2000)).await;

    // `M311` also acts in this mode.
    host.exchange("M311 40", "Ok").await;
    assert_eq!(target(), 40.0);
    // In any other mode the functions do nothing.
    host.exchange("M310 2", "Ok").await;
    set("I0", true);
    sleep_ms(30).await;
    set("I0", false);
    assert_eq!(target(), 0.0);
}

#[tokio::test(start_paused = true)]
async fn encoder_position_follows_the_belt() {
    let (simulator, mut host) = start("x-conveyor", false);
    host.exchange("M310 2", "Ok").await;
    host.exchange("M311 100", "Ok").await;
    // 10 mm while speeding up for 0.2 s, then 100 mm/s.
    sleep_ms(2200).await;
    host.exchange("M317", "P0:210.00").await;
    // `M317 R` zeroes the encoder only, not the motor position.
    host.exchange("M317 R", "Ok").await;
    host.exchange("M317", "P0:0.00").await;
    sleep_ms(1000).await;
    host.exchange("M317", "P0:100.00").await;
    let snapshot = simulator.snapshot();
    assert_close(number(&snapshot, "/encoder/position"), 100.0, 1e-6);
    assert_close(number(&snapshot, "/belt/travel"), 310.0, 1e-6);
    assert_close(number(&snapshot, "/position"), 310.0, 1e-6);

    // Reversing the encoder flips the sign; every `M318` setting clears the counters.
    host.exchange("M318 R1", "Ok").await;
    host.exchange("M317", "P0:0.00").await;
    sleep_ms(500).await;
    host.exchange("M317", "P0:-50.00").await;
    // Reversing the motor runs the belt the other way.
    host.exchange("M315 R1", "Ok").await;
    host.exchange("M317 R", "Ok").await;
    sleep_ms(500).await;
    host.exchange("M317", "P0:50.00").await;
    host.exchange("M315 R0", "Ok").await;
    host.exchange("M318 R0", "Ok").await;

    // Mode 1: the change since the previous report.
    host.exchange("M316 1", "Ok").await;
    sleep_ms(500).await;
    host.exchange("M317", "P0:50.00").await;
    sleep_ms(250).await;
    host.exchange("M317", "P0:25.00").await;
    host.exchange("M317", "P0:0.00").await;
    // Mode 0 again: absolute since the mode was set.
    sleep_ms(250).await;
    host.exchange("M316 0", "Ok").await;
    host.exchange("M317", "P0:0.00").await;
    sleep_ms(100).await;
    host.exchange("M317", "P0:10.00").await;
    // Scale and pulses/mm are stored and reported; the counters are cleared.
    host.exchange("M318 C4", "Ok").await;
    host.exchange("M317", "P0:0.00").await;
    host.exchange("M318 S20.48", "Ok").await;
    host.exchange("M318", "M:0 C:4 S:20.48 R:0 T:0").await;
    host.expect_no_reply("M318 C3", ms(100)).await;
    host.expect_no_reply("M318 S0", ms(100)).await;
    // A position move is followed as well.
    host.exchange("M310 1", "Ok").await;
    host.exchange("M317 R", "Ok").await;
    host.exchange("M312 -12.34", "Ok").await;
    host.exchange("M317", "P0:-12.34").await;
}

#[tokio::test(start_paused = true)]
async fn automatic_position_reports_keep_their_period() {
    let (simulator, mut host) = start("x-conveyor", false);
    let mut other = Host::new(simulator.connect());
    host.exchange("M310 2", "Ok").await;
    host.exchange("M315 A0", "Ok").await;
    host.exchange("M311 100", "Ok").await;
    host.exchange("M317 R", "Ok").await;
    let begin = Instant::now();
    host.exchange("M317 T100", "Ok").await;
    for n in 1..=5u32 {
        host.expect(&format!("P0:{}.00", 10 * n)).await;
        assert_secs(begin.elapsed(), 0.1 * f64::from(n), TICK);
    }
    assert_eq!(simulator.snapshot()["encoder"]["reportPeriodMs"], 100);
    // Reports can arrive between a command and its reply; here the reply is first.
    host.exchange("M318", "M:0 C:2 S:10.24 R:0 T:100").await;
    // 50 ms is the shortest period.
    host.exchange("M317 T50", "Ok").await;
    host.expect("P0:55.00").await;
    host.expect("P0:60.00").await;
    assert_secs(begin.elapsed(), 0.6, TICK);
    // Anything shorter stops the reports.
    host.exchange("M317 T49", "Ok").await;
    host.expect_silence(ms(1000)).await;
    host.exchange("M318", "M:0 C:2 S:10.24 R:0 T:0").await;

    // Relative mode: every report carries the distance since the previous one.
    host.exchange("M316 1", "Ok").await;
    let begin = Instant::now();
    host.exchange("M317 T200", "Ok").await;
    for n in 1..=4u32 {
        host.expect("P0:20.00").await;
        assert_secs(begin.elapsed(), 0.2 * f64::from(n), TICK);
    }
    host.exchange("M317 T0", "Ok").await;
    host.expect_silence(ms(1000)).await;
    // The reports went to the connection that asked for them only.
    other.exchange("IsXEncoder", "YesXEncoder").await;
    other.expect_silence(ms(100)).await;
    host.expect_no_reply("M317 T70000", ms(500)).await;
}

#[tokio::test(start_paused = true)]
async fn the_encoder_persona_measures_a_belt_it_does_not_drive() {
    let (simulator, mut host) = start("x-encoder", false);
    host.exchange("IsXEncoder", "YesXEncoder").await;
    simulator.set_input("belt", 120.0).unwrap();
    sleep_ms(1000).await;
    host.exchange("M317", "P0:120.00").await;
    // Its own motor output does not move that belt.
    host.exchange("M310 2", "Ok").await;
    host.exchange("M311 100", "Ok").await;
    sleep_ms(1000).await;
    host.exchange("M317", "P0:240.00").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["belt"]["externalSpeed"], 120.0);
    assert_close(number(&snapshot, "/position"), 90.0, 1e-6);
    simulator.set_input("belt", -60.0).unwrap();
    host.exchange("M317 R", "Ok").await;
    sleep_ms(500).await;
    host.exchange("M317", "P0:-30.00").await;
    host.exchange("M317 T250", "Ok").await;
    host.expect("P0:-45.00").await;
    host.expect("P0:-60.00").await;
    host.exchange("M317 T0", "Ok").await;

    for (name, value) in [("belt", f64::NAN), ("I4", 1.0), ("speed", 1.0)] {
        let error = simulator.set_input(name, value).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{name}");
    }

    // On the conveyor persona an external speed adds to what the motor does.
    let (simulator, mut host) = start("x-conveyor", false);
    host.exchange("M310 2", "Ok").await;
    host.exchange("M315 A0", "Ok").await;
    host.exchange("M311 100", "Ok").await;
    simulator.set_input("belt", 20.0).unwrap();
    sleep_ms(1000).await;
    host.exchange("M317", "P0:120.00").await;
}

#[tokio::test(start_paused = true)]
async fn encoder_channels_can_be_read_as_inputs() {
    let (simulator, mut host) = start("x-encoder", false);
    // Needs `M316 2`.
    host.expect_no_reply("M319 V0", ms(500)).await;
    host.exchange("M316 2", "Ok").await;
    host.exchange("M319 V0", "I0 V0").await;
    simulator.set_input("encoderA", 1.0).unwrap();
    host.expect_silence(ms(100)).await;
    host.exchange("M319 V0", "I0 V1").await;
    host.exchange("M319 T1", "Ok").await;
    simulator.set_input("encoderB", 1.0).unwrap();
    host.expect("I1 V1").await;
    simulator.set_input("encoderB", 0.0).unwrap();
    host.expect("I1 V0").await;
    // Channel A was not enabled.
    simulator.set_input("encoderA", 0.0).unwrap();
    host.expect_silence(ms(100)).await;
    host.exchange("M319 S1", "Ok").await;
    simulator.set_input("encoderB", 1.0).unwrap();
    host.expect_silence(ms(100)).await;
    host.expect_no_reply("M319 V2", ms(100)).await;
    assert_eq!(
        simulator.snapshot()["encoder"]["channels"],
        serde_json::json!([false, true])
    );
    // The position reads zero while the channels are inputs.
    simulator.set_input("belt", 100.0).unwrap();
    sleep_ms(500).await;
    host.exchange("M317", "P0:0.00").await;
}

#[tokio::test(start_paused = true)]
async fn dedicated_inputs_and_outputs() {
    let (simulator, mut host) = start("x-conveyor", false);
    let outputs = || snapshot_bools(&simulator, "outputs");
    host.exchange("M331 V2", "I2 V0").await;
    host.exchange("M331 T2", "Ok").await;
    simulator.set_input("I2", 1.0).unwrap();
    host.expect("I2 V1").await;
    simulator.set_input("I2", 0.0).unwrap();
    host.expect("I2 V0").await;
    // Only changes are reported, and only for the enabled input.
    simulator.set_input("I2", 0.0).unwrap();
    simulator.set_input("I1", 1.0).unwrap();
    host.expect_silence(ms(100)).await;
    host.exchange("M331 S2", "Ok").await;
    simulator.set_input("I2", 1.0).unwrap();
    host.expect_silence(ms(100)).await;
    host.exchange("M331 V2", "I2 V1").await;
    assert_eq!(
        snapshot_bools(&simulator, "inputs"),
        [false, true, true, false]
    );
    host.expect_no_reply("M331 V4", ms(100)).await;

    assert_eq!(
        host.ask_lines("M332", 4).await,
        ["I0 F0 V0.00", "I1 F0 V0.00", "I2 F0 V0.00", "I3 F0 V0.00"]
    );
    assert_eq!(
        host.ask_lines("M333", 4).await,
        ["O0 F0 V0.00", "O1 F0 V0.00", "O2 F0 V0.00", "O3 F0 V0.00"]
    );
    // Pin, function and value in any order.
    host.exchange("M332 V5 I1 F2", "Ok").await;
    host.exchange("M332 I1", "I1 F2 V5.00").await;
    host.exchange("M332 I1 F0", "Ok").await;
    host.expect_no_reply("M332 I1 F5", ms(100)).await;
    host.expect_no_reply("M333 P1 F3", ms(100)).await;

    // F0: manual outputs.
    host.exchange("M330 P3 V1", "Ok").await;
    assert_eq!(outputs(), [false, false, false, true]);
    host.exchange("M330 P3 V0", "Ok").await;
    host.expect_no_reply("M330 V1 P3", ms(100)).await;
    host.expect_no_reply("M330 P4 V1", ms(100)).await;

    // F1: on while the position-reached flag is set.
    host.exchange("M333 P0 F1", "Ok").await;
    host.exchange("M330 P0 V1", "Unknown:Output has function!")
        .await;
    host.exchange("M310 1", "Ok").await;
    assert!(!outputs()[0]);
    host.exchange("M312 10", "Ok").await;
    assert!(outputs()[0]);
    host.send("M312 20").await;
    sleep_ms(100).await;
    assert!(!outputs()[0]);
    host.expect("Ok").await;
    assert!(outputs()[0]);
    host.exchange("M310 2", "Ok").await;
    assert!(!outputs()[0]);

    // F2 V0: a nonzero requested speed has been reached. F2 with a signed threshold.
    host.exchange("M333 V0 F2 P1", "Ok").await;
    host.exchange("M333 P2 F2 V50", "Ok").await;
    host.exchange("M333 P3 F2 V-50", "Ok").await;
    assert_eq!(outputs(), [false, false, false, false]);
    host.exchange("M311 100", "Ok").await;
    sleep_ms(50).await; // 25 mm/s
    assert_eq!(outputs(), [false, false, false, false]);
    sleep_ms(100).await; // 75 mm/s
    assert_eq!(outputs(), [false, false, true, false]);
    sleep_ms(100).await; // 100 mm/s
    assert_eq!(outputs(), [false, true, true, false]);
    host.exchange("M311 -100", "Ok").await;
    sleep_ms(350).await; // -75 mm/s
    assert_eq!(outputs(), [false, false, false, true]);
    sleep_ms(100).await;
    assert_eq!(outputs(), [false, true, false, true]);
    host.exchange("M311 0", "Ok").await;
    sleep_ms(300).await;
    assert_eq!(outputs(), [false, false, false, false]);
    // Back to manual.
    host.exchange("M333 P1 F0", "Ok").await;
    host.exchange("M330 P1 V1", "Ok").await;
    assert_eq!(outputs(), [false, true, false, false]);
}

#[tokio::test(start_paused = true)]
async fn ethernet_settings() {
    let (simulator, mut host) = start("x-conveyor", false);
    assert_eq!(host.ask_lines("M397", 6).await, RESET_NET);
    assert_eq!(host.ask_lines("M398", 6).await, RESET_NET);
    assert_eq!(host.ask_lines("IP", 6).await, RESET_NET);
    for setting in [
        "M390 9000",
        "M391 192 168 0 2",
        "M392 192 168 0 1",
        "M393 192 168 0 1",
        "M394 255 255 255 0",
        "M395 18 52 86 120 171 5",
    ] {
        host.exchange(setting, "Ok").await;
    }
    let configured = [
        "E_port:9000",
        "E_ip:192.168.0.2",
        "E_dns:192.168.0.1",
        "E_gateway:192.168.0.1",
        "E_subnet:255.255.255.0",
        "E_mac:18.52.86.120.171.5",
    ];
    assert_eq!(host.ask_lines("M397", 6).await, configured);
    // Live values: port and MAC are the configured ones, the addresses still the old ones.
    assert_eq!(
        host.ask_lines("M398", 6).await,
        [
            "E_port:9000",
            "E_ip:0.0.0.0",
            "E_dns:0.0.0.0",
            "E_gateway:0.0.0.0",
            "E_subnet:0.0.0.0",
            "E_mac:18.52.86.120.171.5",
        ]
    );
    // `M396` saves and initialises, whatever the enable flag says.
    assert_eq!(simulator.snapshot()["ethernet"]["enabled"], false);
    host.exchange("M396", "Ok").await;
    assert_eq!(host.ask_lines("M398", 6).await, configured);
    assert_eq!(host.ask_lines("IP", 6).await, configured);
    assert_eq!(simulator.snapshot()["ethernet"]["enabled"], false);

    // A change that is not saved is lost by a restart.
    host.exchange("M391 10 0 0 5", "Ok").await;
    host.exchange("Reset", "XConveyor Reset").await;
    sleep_ms(700).await;
    assert_eq!(host.ask_lines("M397", 6).await, configured);
    // Ethernet is not enabled, so nothing was initialised at start-up.
    assert_eq!(host.ask_lines("M398", 6).await[1], "E_ip:0.0.0.0");
    // `M389 1` saves the flag and the configuration and initialises now.
    host.exchange("M391 10 0 0 5", "Ok").await;
    host.exchange("M389 1", "Ok").await;
    assert_eq!(simulator.snapshot()["ethernet"]["enabled"], true);
    assert_eq!(host.ask_lines("M398", 6).await[1], "E_ip:10.0.0.5");
    host.exchange("Reset", "XConveyor Reset").await;
    sleep_ms(700).await;
    assert_eq!(host.ask_lines("M398", 6).await[1], "E_ip:10.0.0.5");
    host.exchange("M389 0", "Ok").await;
    assert_eq!(simulator.snapshot()["ethernet"]["enabled"], false);

    // `M399` restores, saves and answers with the reset values; the flag is untouched.
    host.exchange("M389 1", "Ok").await;
    assert_eq!(host.ask_lines("M399", 6).await, RESET_NET);
    assert_eq!(host.ask_lines("M397", 6).await, RESET_NET);
    let ethernet = simulator.snapshot()["ethernet"].clone();
    assert_eq!(ethernet["enabled"], true);
    assert_eq!(ethernet["saved"], serde_json::json!(RESET_NET));

    for bad in [
        "M391 192 168 0",
        "M391 192 168 0 256",
        "M390 70000",
        "M390",
        "M395 1 2 3 4 5",
        "M389 2",
    ] {
        host.expect_no_reply(bad, ms(100)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn reset_restarts_and_keeps_the_configuration() {
    let (simulator, mut host) = start("x-conveyor", false);
    host.exchange("M310 2", "Ok").await;
    host.exchange("M315 A0", "Ok").await;
    host.exchange("M313 75", "Ok").await;
    host.exchange("M315 B12", "Ok").await;
    host.exchange("M331 T0", "Ok").await;
    host.exchange("M311 100", "Ok").await;
    host.exchange("M317 T100", "Ok").await;
    host.expect("P0:10.00").await;
    host.expect("P0:20.00").await;
    sleep_ms(50).await;
    assert_eq!(simulator.snapshot()["velocity"], 100.0);

    // Case-sensitive.
    host.send("reset").await;
    host.send("RESET").await;
    host.expect("P0:30.00").await;
    // No `Ok`; the board is deaf while it restarts.
    host.exchange("Reset", "XConveyor Reset").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["restarting"], true);
    assert_eq!(snapshot["moving"], false);
    host.expect_no_reply("IsXConveyor", ms(500)).await;
    assert_eq!(
        simulator.snapshot()["conveyor"]["linesLostWhileRestarting"],
        1
    );
    sleep_ms(150).await;
    host.exchange("IsXConveyor", "YesXConveyor").await;

    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["restarting"], false);
    // Saved settings are kept.
    assert_eq!(snapshot["mode"], 2);
    assert_eq!(snapshot["motor"]["acceleration"], 0.0);
    assert_eq!(snapshot["motor"]["positionSpeed"], 75.0);
    // What lives in RAM is gone.
    assert_eq!(snapshot["motor"]["buttonStartSpeed"], 0.0);
    assert_eq!(snapshot["position"], 0.0);
    assert_eq!(snapshot["velocity"], 0.0);
    assert_eq!(snapshot["targetVelocity"], 0.0);
    assert_eq!(snapshot["encoder"]["reportPeriodMs"], 0);
    assert_eq!(snapshot["encoder"]["position"], 0.0);
    simulator.set_input("I0", 1.0).unwrap();
    host.expect_silence(ms(1000)).await;

    // A reset in the middle of a position move: its `Ok` never comes.
    host.exchange("M310 1", "Ok").await;
    host.send("M312 500").await;
    sleep_ms(500).await;
    host.exchange("Reset", "XConveyor Reset").await;
    host.expect_silence(ms(20_000)).await;
    host.exchange("M315", "M:1 S:31.83 R:0").await;
    assert_eq!(simulator.snapshot()["position"], 0.0);
}

#[tokio::test(start_paused = true)]
async fn errors_case_and_first_option_rules() {
    let (simulator, mut host) = start("x-conveyor", false);
    for unknown in ["M999", "M31", "M0", "M400", "M320"] {
        host.exchange(unknown, "Unknown:Gcode!").await;
    }
    // 128 printable characters are still a line; one more is too long.
    host.expect_no_reply(&"X".repeat(128), ms(100)).await;
    host.exchange(&"X".repeat(129), "Unknown:UART line too long!")
        .await;
    let long_command = format!("M310 1 {}", "0".repeat(122));
    host.exchange(&long_command, "Unknown:UART line too long!")
        .await;
    assert_eq!(simulator.snapshot()["mode"], 0);
    host.exchange("IsXConveyor", "YesXConveyor").await;

    // Names and letters are case-sensitive; what is not a command is not answered.
    for silent in [
        "isxconveyor",
        "ISXCONVEYOR",
        "m310 1",
        "M315 s40",
        "M317 t100",
        "G28",
        "G01 X10",
        "hello",
        "IsDelta",
    ] {
        host.expect_no_reply(silent, ms(100)).await;
    }
    // Known commands with unusable arguments are ignored.
    for ignored in [
        "M310",
        "M310 4",
        "M310 x",
        "M310 1.5",
        "M311",
        "M311 fast",
        "M316 4",
        "M317 X",
        "M317 T-5",
        "M315 Q1",
        "M315 R2",
        "M315 S0",
    ] {
        host.expect_no_reply(ignored, ms(100)).await;
    }
    host.exchange("M315", "M:0 S:31.83 R:0").await;

    // Only the first option of `M315`, `M317`, `M318`, `M319` and `M331` is used.
    host.exchange("M315 S40 R1", "Ok").await;
    host.exchange("M315", "M:0 S:40.00 R:0").await;
    host.exchange("M315 R1 S50", "Ok").await;
    host.exchange("M315", "M:0 S:40.00 R:1").await;
    host.exchange("M318 C4 S5 R1", "Ok").await;
    host.exchange("M318", "M:0 C:4 S:10.24 R:0 T:0").await;
    host.exchange("M317 T0 R", "Ok").await;
    host.exchange("M331 T1 T2", "Ok").await;
    simulator.set_input("I2", 1.0).unwrap();
    host.expect_silence(ms(100)).await;
    simulator.set_input("I1", 1.0).unwrap();
    host.expect("I1 V1").await;
    // `E` is stored only.
    host.exchange("M315 E1", "Ok").await;
    assert_eq!(simulator.snapshot()["motor"]["runWithEncoder"], true);

    // CR-LF from the host is accepted.
    host.exchange("IsXEncoder\r", "YesXEncoder").await;
    host.exchange("M310 1\r", "Ok").await;
    assert_eq!(simulator.snapshot()["mode"], 1);

    let counters = simulator.snapshot()["conveyor"].clone();
    assert_eq!(counters["errors"], 5);
    assert_eq!(counters["overlongLines"], 2);
    assert_eq!(counters["ignored"], 22);
}
