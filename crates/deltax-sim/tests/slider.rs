//! Slider X: the five commands of `docs/reference/devices/slider-x.md`. The page documents
//! no replies and no timing; the simulator answers `Ok` (README decision) and takes the
//! travel time from the distance, the speed and the acceleration.

mod common;

use common::*;
use deltax_contract::ErrorCode;
use std::time::Duration;
use tokio::time::Instant;

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Seconds for `dist` mm at speed `v` and acceleration `a`, starting and ending at rest.
fn travel(dist: f64, v: f64, a: f64) -> f64 {
    if v * v / a <= dist {
        2.0 * v / a + (dist - v * v / a) / v
    } else {
        2.0 * (dist / a).sqrt()
    }
}

#[tokio::test(start_paused = true)]
async fn page_examples_in_order() {
    let (simulator, mut host) = start("slider-x", false);
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["kind"], "slider");
    assert_eq!(snapshot["homed"], false);
    assert_eq!(snapshot["position"], 0.0);

    // Already at the home position: answered at once.
    assert!(host.timed("M320", "Ok").await <= ms(1));
    assert_eq!(simulator.snapshot()["homed"], true);
    host.exchange("M321 60", "Ok").await;
    assert_eq!(simulator.snapshot()["speed"], 60.0);
    // `Ok` when the slider arrives.
    let begin = Instant::now();
    host.send("M322 150").await;
    tokio::time::sleep(ms(1000)).await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["moving"], true);
    assert_eq!(snapshot["target"], 150.0);
    // 0.12 s of ramp (3.6 mm), then 60 mm/s.
    assert_close(number(&snapshot, "/position"), 3.6 + 0.88 * 60.0, 1e-6);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), travel(150.0, 60.0, 500.0), TICK);
    assert_eq!(simulator.snapshot()["position"], 150.0);

    // The motor releases; the position is kept.
    host.exchange("M323", "Ok").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["motorEnabled"], false);
    assert_eq!(snapshot["position"], 150.0);
    host.exchange("M324 500", "Ok").await;
    assert_eq!(simulator.snapshot()["acceleration"], 500.0);
    // Homing runs at the default speed, not at the `M321` speed.
    let homing = host.timed("M320", "Ok").await;
    assert_secs(homing, travel(150.0, 50.0, 500.0), TICK);
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["position"], 0.0);
    assert_eq!(snapshot["motorEnabled"], true);
    assert_eq!(snapshot["slider"]["commands"], 6);
}

#[tokio::test(start_paused = true)]
async fn values_are_limited_to_the_specification() {
    let (simulator, mut host) = start("slider-x", true);
    assert_eq!(simulator.snapshot()["homed"], true);
    // Specification: 80 mm/s, 900 mm/s², 300 mm of travel.
    host.exchange("M321 200", "Ok").await;
    host.exchange("M324 5000", "Ok").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["speed"], 80.0);
    assert_eq!(snapshot["acceleration"], 900.0);
    assert_secs(
        host.timed("M322 500", "Ok").await,
        travel(300.0, 80.0, 900.0),
        TICK,
    );
    assert_eq!(simulator.snapshot()["position"], 300.0);
    host.exchange("M322 -20", "Ok").await;
    assert_eq!(simulator.snapshot()["position"], 0.0);
    // A short move never reaches the speed.
    assert_secs(
        host.timed("M322 4", "Ok").await,
        travel(4.0, 80.0, 900.0),
        TICK,
    );
    // Values that make no sense change nothing but are answered.
    for line in ["M321 0", "M321 -5", "M321", "M324 0", "M324 abc", "M322"] {
        host.exchange(line, "Ok").await;
    }
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["speed"], 80.0);
    assert_eq!(snapshot["acceleration"], 900.0);
    assert_eq!(snapshot["position"], 4.0);
}

#[tokio::test(start_paused = true)]
async fn commands_wait_for_the_move_in_progress() {
    let (simulator, mut host) = start("slider-x", false);
    let begin = Instant::now();
    for line in ["M322 100", "M321 25", "M322 50"] {
        host.send(line).await;
    }
    tokio::time::sleep(ms(1)).await;
    assert_eq!(simulator.snapshot()["queueLength"], 3);
    let first = travel(100.0, 50.0, 500.0);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), first, TICK);
    host.expect("Ok").await;
    assert_secs(begin.elapsed(), first, TICK);
    host.expect("Ok").await;
    assert_secs(
        begin.elapsed(),
        first + travel(50.0, 25.0, 500.0),
        2.0 * TICK,
    );
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["position"], 50.0);
    assert_eq!(snapshot["queueLength"], 0);

    // The page's examples carry comments and extra spaces.
    host.exchange("M320    ;slider homing", "Ok").await;
    host.exchange("M322 150  ;set slider position is 150mm", "Ok")
        .await;
    assert_eq!(simulator.snapshot()["position"], 150.0);
    host.exchange("M321 60\r", "Ok").await;

    // Fifty commands can wait behind a move; more are lost.
    host.send("M322 0").await;
    for _ in 0..52 {
        host.send("M321 40").await;
    }
    for _ in 0..51 {
        host.expect("Ok").await;
    }
    host.expect_silence(ms(5000)).await;
    assert_eq!(simulator.snapshot()["slider"]["ignored"], 2);
}

#[tokio::test(start_paused = true)]
async fn nothing_else_is_answered() {
    let (simulator, mut host) = start("slider-x", false);
    for line in [
        "IsDelta",
        "IsXConveyor",
        "M319",
        "M325",
        "G28",
        "m320",
        "Position",
        "hello",
    ] {
        host.expect_no_reply(line, ms(200)).await;
    }
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["slider"]["ignored"], 8);
    assert_eq!(snapshot["slider"]["commands"], 0);
    let error = simulator.set_input("I0", 1.0).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
}
