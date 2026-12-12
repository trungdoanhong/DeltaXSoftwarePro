//! Elbot joint buffer (`EBUF:`, `G120`): uploads, checks and playback, as the arm's firmware
//! does them, under paused time.

mod common;

use common::*;
use deltax_sim::Simulator;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::Instant;

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Send one block whose answer is not `BLOCKOK`.
async fn bad_block(host: &mut Host, line: &str, bytes: &[u8], expected: &str) {
    host.send(line).await;
    host.send_bytes(bytes).await;
    host.expect(expected).await;
}

#[tokio::test(start_paused = true)]
async fn a_two_sample_path_uploads_plays_and_finishes_without_ok() {
    let (simulator, mut host) = start("elbot", false);
    let samples = [[0.0; 6], [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]];
    let bytes = encode(&samples);
    assert_eq!(bytes.len(), 64);

    host.exchange(
        "EBUF:BEGIN P0 N2 H50",
        "EBUF:READY P0 N2 H50.000 MAX6000 J0 K0 C0",
    )
    .await;
    host.exchange(
        "EBUF:STATUS",
        "EBUF:STATUS P0 READY=0 UPLOAD=1 RUN=0 REC=0/2 H=50.000 J=0 K=0 CONT=0 \
         P1 READY=0 UPLOAD=0 RUN=0 REC=0/0 H=50.000 J=0 K=0 CONT=0",
    )
    .await;
    host.send(&format!("EBUF:BLOCK P0 I0 N2 C{:04X}", crc(&bytes)))
        .await;
    host.send_bytes(&bytes).await;
    host.expect("EBUF:BLOCKOK P0 I0 N2 REC2").await;
    host.exchange("EBUF:END P0", "EBUF:DONE P0 N2").await;
    host.exchange(
        "EBUF:STATUS",
        "EBUF:STATUS P0 READY=1 UPLOAD=0 RUN=0 REC=2/2 H=50.000 J=0 K=0 CONT=0 \
         P1 READY=0 UPLOAD=0 RUN=0 REC=0/0 H=50.000 J=0 K=0 CONT=0",
    )
    .await;

    let started = Instant::now();
    host.exchange("G120 P0 H50.000", "EBUF:STARTED P0").await;
    assert_eq!(simulator.snapshot()["ebuf"]["banks"][0]["running"], true);
    host.expect("EBUF:PATHDONE P0").await;
    host.expect("EBUF:FINISHED P0").await;
    // One sample interval at 50 Hz.
    assert_secs(started.elapsed(), 0.020, TICK);
    host.expect_silence(ms(500)).await;
    host.exchange("Angle", "1.000,0.000,0.000,0.000,0.000,0.000")
        .await;
    // The bank stays ready and plays again from where it starts, not from here.
    host.exchange(
        "G120 P0",
        "Unknown:Exec buffer start does not match robot state!",
    )
    .await;
    host.exchange("EBUF:CLEAR P0", "EBUF:CLEARED P0").await;
    host.exchange("G120 P0", "Unknown:Exec buffer not ready!")
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_long_path_plays_in_time_and_rests_at_its_last_sample() {
    let (simulator, mut host) = start("elbot", false);
    let hz = 100.0;
    let samples = smooth(300, 0.0, 30.0);
    // Three blocks: 128 + 128 + 44.
    upload(&mut host, 1, hz, "", &samples).await;

    let started = Instant::now();
    host.exchange("G120 P1 H100", "EBUF:STARTED P1").await;
    // At sample k's time the arm is at sample k; between two samples it is between them.
    for k in [50_usize, 150, 250] {
        tokio::time::sleep_until(started + Duration::from_secs_f64(k as f64 / hz)).await;
        let q = angles(&host.ask("Angle").await);
        assert_close(q[0], f32_deg(samples[k][0]), 0.002);
        assert_close(q[1], f32_deg(samples[k][1]), 0.002);
        let snapshot = simulator.snapshot();
        assert_eq!(snapshot["moving"], true);
        assert_close(
            number(&snapshot, "/joints/0"),
            f32_deg(samples[k][0]),
            0.002,
        );

        tokio::time::sleep_until(started + Duration::from_secs_f64((k as f64 + 0.5) / hz)).await;
        let q = angles(&host.ask("Angle").await);
        assert!(
            q[0] > samples[k][0] && q[0] < samples[k + 1][0],
            "{} between {} and {}",
            q[0],
            samples[k][0],
            samples[k + 1][0]
        );
    }
    host.expect("EBUF:PATHDONE P1").await;
    host.expect("EBUF:FINISHED P1").await;
    assert_secs(started.elapsed(), 2.99, TICK);

    let last = samples[299];
    let q = angles(&host.ask("Angle").await);
    assert_close(q[0], f32_deg(last[0]), 0.0005);
    assert_close(q[1], f32_deg(last[1]), 0.0005);
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["moving"], false);
    assert_close(number(&snapshot, "/joints/0"), f32_deg(last[0]), 1e-9);

    // The position is the forward kinematics of the last sample: the same as a joint move
    // there on another arm.
    let position = host.ask("Position").await;
    let (_other, mut other) = start("elbot", false);
    other
        .exchange(
            &format!(
                "G07 X{} Y{} Z0 W0 U0 R0",
                f32_deg(last[0]),
                f32_deg(last[1])
            ),
            "Ok",
        )
        .await;
    other.exchange("Position", &position).await;
    let x = number(&snapshot, "/position/x");
    let other_x: f64 = position.split(',').next().unwrap().parse().unwrap();
    assert_close(x, other_x, 0.001);
}

#[tokio::test(start_paused = true)]
async fn blocks_are_checked_before_they_are_kept() {
    let (_simulator, mut host) = start("elbot", false);
    let samples = smooth(200, 0.0, 10.0);
    host.exchange(
        "EBUF:BEGIN P0 N200 H50 S1 T1 J0 K0 C0",
        "EBUF:READY P0 N200 H50.000 MAX6000 J0 K0 C0",
    )
    .await;

    // A wrong checksum.
    let first = encode(&samples[..128]);
    let wrong = crc(&first) ^ 0x0001;
    bad_block(
        &mut host,
        &format!("EBUF:BLOCK P0 I0 N128 C{wrong:04X}"),
        &first,
        "Unknown:Exec binary CRC!",
    )
    .await;
    // Out of order: samples 128.. before 0..
    let second = encode(&samples[128..]);
    bad_block(
        &mut host,
        &format!("EBUF:BLOCK P0 I128 N72 C{:04X}", crc(&second)),
        &second,
        "Unknown:Exec block rejected!",
    )
    .await;
    // Nothing was kept; END is refused until every sample came.
    host.exchange("EBUF:END P0", "Unknown:Exec buffer incomplete!")
        .await;
    host.exchange(
        "EBUF:BEGIN P0 N200 H50",
        "EBUF:READY P0 N200 H50.000 MAX6000 J0 K0 C0",
    )
    .await;
    let status = host.ask("EBUF:STATUS").await;
    assert!(
        status.starts_with("EBUF:STATUS P0 READY=0 UPLOAD=1 RUN=0 REC=0/200 "),
        "{status}"
    );

    // In order, the same bytes are taken.
    host.send(&format!("EBUF:BLOCK P0 I0 N128 C{:04X}", crc(&first)))
        .await;
    host.send_bytes(&first).await;
    host.expect("EBUF:BLOCKOK P0 I0 N128 REC128").await;
    // Bytes may come in pieces.
    host.send(&format!("EBUF:BLOCK P0 I128 N72 C{:04x}", crc(&second)))
        .await;
    host.send_bytes(&second[..100]).await;
    host.send_bytes(&second[100..]).await;
    host.expect("EBUF:BLOCKOK P0 I128 N72 REC200").await;
    // Past the announced count.
    host.exchange(
        "EBUF:BLOCK P0 I200 N1 C0000",
        "Unknown:Exec upload state invalid!",
    )
    .await;
    host.exchange("EBUF:END P0", "EBUF:DONE P0 N200").await;
}

#[tokio::test(start_paused = true)]
async fn samples_outside_the_joint_limits_or_too_fast_for_the_wrist_are_refused() {
    let (_simulator, mut host) = start("elbot", false);
    // J2 reaches 140°; its limit is 135°.
    let outside = [[0.0; 6], [0.0, 140.0, 0.0, 0.0, 0.0, 0.0]];
    let bytes = encode(&outside);
    host.ask("EBUF:BEGIN P0 N2 H50").await;
    bad_block(
        &mut host,
        &format!("EBUF:BLOCK P0 I0 N2 C{:04X}", crc(&bytes)),
        &bytes,
        "Unknown:Exec block rejected!",
    )
    .await;
    // Reserved fields must be zero.
    let mut flagged = encode(&[[0.0; 6], [0.0; 6]]);
    flagged[30] = 1;
    bad_block(
        &mut host,
        &format!("EBUF:BLOCK P0 I0 N2 C{:04X}", crc(&flagged)),
        &flagged,
        "Unknown:Exec block rejected!",
    )
    .await;
    // Joint 4 is always held to 250°/s, even with joint dynamics off: 10° in 20 ms is not.
    let wrist = [[0.0; 6], [0.0, 0.0, 0.0, 10.0, 0.0, 0.0]];
    let bytes = encode(&wrist);
    host.ask("EBUF:BEGIN P1 N2 H50").await;
    host.send(&format!("EBUF:BLOCK P1 I0 N2 C{:04X}", crc(&bytes)))
        .await;
    host.send_bytes(&bytes).await;
    host.expect("EBUF:BLOCKOK P1 I0 N2 REC2").await;
    host.exchange("EBUF:END P1", "Unknown:Exec buffer incomplete!")
        .await;
    // The same turn of joint 1 is fine (its limits are off by default).
    upload(
        &mut host,
        1,
        50.0,
        "",
        &[[0.0; 6], [10.0, 0.0, 0.0, 0.0, 0.0, 0.0]],
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn commands_with_bad_values_get_the_firmware_errors() {
    let (_simulator, mut host) = start("elbot", false);
    for (line, reply) in [
        (
            "EBUF:BEGIN P2 N10",
            "Unknown:EBUF BEGIN expects P0/1 and valid N",
        ),
        (
            "EBUF:BEGIN P0 N1",
            "Unknown:EBUF BEGIN expects P0/1 and valid N",
        ),
        (
            "EBUF:BEGIN P0 N6001",
            "Unknown:EBUF BEGIN expects P0/1 and valid N",
        ),
        (
            "EBUF:BEGIN P0 N10 S2",
            "Unknown:EBUF BEGIN S/T must be 0 or 1",
        ),
        (
            "EBUF:BEGIN P0 N10 K70000",
            "Unknown:EBUF BEGIN J/K/C values are invalid",
        ),
        // 500 Hz is the fastest (one 2 ms drive cycle per sample).
        (
            "EBUF:BEGIN P0 N10 H600",
            "Unknown:Exec buffer begin failed!",
        ),
        ("EBUF:BEGIN P0 N10 H0", "Unknown:Exec buffer begin failed!"),
        ("EBUF:BLOCK P0 I0 N2", "Unknown:EBUF BLOCK expects P/I/N/C"),
        (
            "EBUF:BLOCK P0 I0 N129 C0",
            "Unknown:EBUF BLOCK expects P/I/N/C",
        ),
        (
            "EBUF:BLOCK P0 I0 N2 C0",
            "Unknown:Exec upload state invalid!",
        ),
        ("EBUF:END P3", "Unknown:EBUF END expects P0/1"),
        ("EBUF:END P0", "Unknown:Exec buffer incomplete!"),
        ("EBUF:QUEUE P1", "Unknown:Exec buffer queue rejected!"),
        ("EBUF:QUEUE", "Unknown:EBUF QUEUE expects P0/1"),
        ("EBUF:CLEAR P2", "Unknown:EBUF CLEAR expects P0/1"),
        ("EBUF:CLEAR", "EBUF:CLEARED ALL"),
        ("EBUF:NOPE", "Unknown:EBUF command!"),
        ("EBUF:", "Unknown:EBUF command!"),
        ("G120", "Unknown:Exec bank P must be 0 or 1"),
        ("G120 P2", "Unknown:Exec bank P must be 0 or 1"),
        ("G120 P0 H0", "Unknown:Exec servoHz H must be > 0"),
        ("G120 P0", "Unknown:Exec buffer not ready!"),
    ] {
        host.exchange(line, reply).await;
    }
    host.exchange(
        "EBUF:BEGIN P0 N10 H500",
        "EBUF:READY P0 N10 H500.000 MAX6000 J0 K0 C0",
    )
    .await;
    host.exchange(
        "ebuf:begin p1 n6000 h25 j7 k3 c1",
        "EBUF:READY P1 N6000 H25.000 MAX6000 J7 K3 C1",
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn g120_refuses_a_path_that_does_not_start_where_the_arm_is() {
    let (_simulator, mut host) = start("elbot", false);
    upload(
        &mut host,
        0,
        50.0,
        "",
        &[
            [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ],
    )
    .await;
    host.exchange(
        "G120 P0",
        "Unknown:Exec buffer start does not match robot state!",
    )
    .await;
    // Within 0.5° is close enough: the arm starts at the first sample.
    host.exchange("G07 X0.6", "Ok").await;
    host.exchange("G120 P0", "EBUF:STARTED P0").await;
    host.expect("EBUF:PATHDONE P0").await;
    host.expect("EBUF:FINISHED P0").await;
    host.exchange("Angle", "2.000,0.000,0.000,0.000,0.000,0.000")
        .await;
    // A rate other than the bank's is refused.
    host.exchange(
        "G120 P0 H60",
        "Unknown:Exec buffer start does not match robot state!",
    )
    .await;
    host.exchange("G07 X1", "Ok").await;
    host.exchange(
        "G120 P0 H60",
        "Unknown:Exec buffer exceeds enabled joint dynamics limits!",
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn queued_lines_wait_while_a_bank_plays_and_questions_do_not() {
    let (_simulator, mut host) = start("elbot", false);
    upload(&mut host, 0, 50.0, "", &smooth(51, 0.0, 10.0)).await;
    let started = Instant::now();
    host.exchange("G120 P0", "EBUF:STARTED P0").await;
    host.send("G90").await;
    // Questions and EBUF lines are answered at once.
    let status = host.ask("EBUF:STATUS").await;
    assert!(
        status.starts_with("EBUF:STATUS P0 READY=1 UPLOAD=0 RUN=1 "),
        "{status}"
    );
    host.exchange("EBUF:CLEAR P0", "Unknown:Exec buffer is running!")
        .await;
    host.exchange("EBUF:CLEAR", "Unknown:Exec buffer is running!")
        .await;
    assert!(started.elapsed() < ms(10));
    host.expect("EBUF:PATHDONE P0").await;
    host.expect("EBUF:FINISHED P0").await;
    assert_secs(started.elapsed(), 1.0, TICK);
    // `G90` ran after it.
    host.expect("Ok").await;
}

#[tokio::test(start_paused = true)]
async fn a_stop_during_playback_holds_the_arm_where_it_is() {
    let (simulator, mut host) = start("elbot", false);
    upload(&mut host, 0, 100.0, "", &smooth(301, 0.0, 30.0)).await;
    let started = Instant::now();
    host.exchange("G120 P0", "EBUF:STARTED P0").await;
    tokio::time::sleep_until(started + ms(1000)).await;
    let here = angles(&host.ask("Angle").await);
    assert_eq!(
        host.ask_lines("Motion:Stop", 2).await,
        ["Motion:Stopping", "Motion:Stopped"]
    );
    // No PATHDONE or FINISHED ever comes; the arm stays where it was.
    host.expect_silence(ms(5000)).await;
    let q = angles(&host.ask("Angle").await);
    assert_close(q[0], here[0], 0.001);
    assert!(q[0] > 3.0 && q[0] < 27.0, "{q:?}");
    assert_eq!(simulator.snapshot()["moving"], false);
    // The stop purged both banks.
    let status = host.ask("EBUF:STATUS").await;
    assert!(
        status.starts_with("EBUF:STATUS P0 READY=0 UPLOAD=0 RUN=0 REC=0/0 "),
        "{status}"
    );
    host.exchange("G120 P0", "Delta:Robot is stopped or paused!")
        .await;
    host.exchange("Motion:Resume", "Motion:Resumed").await;
    host.exchange("G120 P0", "Unknown:Exec buffer not ready!")
        .await;
}

#[tokio::test(start_paused = true)]
async fn an_emergency_stop_during_playback_purges_the_banks() {
    let (_simulator, mut host) = start("elbot", false);
    upload(&mut host, 0, 50.0, "", &smooth(101, 0.0, 10.0)).await;
    host.exchange("G120 P0", "EBUF:STARTED P0").await;
    tokio::time::sleep(ms(500)).await;
    host.exchange("Emergency:Stop", "Delta:Stop").await;
    host.expect_silence(ms(3000)).await;
    let q = angles(&host.ask("Angle").await);
    assert!(q[0] > 1.0 && q[0] < 9.0, "{q:?}");
    let status = host.ask("EBUF:STATUS").await;
    assert!(status.contains("P0 READY=0 UPLOAD=0 RUN=0"), "{status}");
}

#[tokio::test(start_paused = true)]
async fn a_queued_bank_continues_the_path_without_a_stop() {
    let (_simulator, mut host) = start("elbot", false);
    let first = smooth(51, 0.0, 10.0);
    let second: Vec<[f64; 6]> = smooth(101, 10.0, 20.0);
    upload(&mut host, 0, 50.0, "S1 T0 J5 K0 C1", &first).await;
    upload(&mut host, 1, 50.0, "S0 T1 J5 K1 C0", &second).await;

    let started = Instant::now();
    host.exchange("G120 P0 H50", "EBUF:STARTED P0").await;
    // Bank 0 cannot follow itself.
    host.exchange("EBUF:QUEUE P0", "Unknown:Exec buffer queue rejected!")
        .await;
    host.exchange("EBUF:QUEUE P1 H50.000", "EBUF:QUEUED P1")
        .await;
    host.exchange("EBUF:QUEUE P1", "Unknown:Exec buffer queue rejected!")
        .await;
    host.expect("EBUF:SWITCH P1 F0").await;
    assert_secs(started.elapsed(), 1.0, TICK);
    let q = angles(&host.ask("Angle").await);
    assert_close(q[0], 10.0, 0.01);
    host.expect("EBUF:PATHDONE P1").await;
    host.expect("EBUF:FINISHED P1").await;
    assert_secs(started.elapsed(), 3.0, TICK);
    let q = angles(&host.ask("Angle").await);
    assert_close(q[0], 20.0, 0.0005);
}

#[tokio::test(start_paused = true)]
async fn a_queue_must_belong_to_the_job_and_meet_its_end() {
    let (_simulator, mut host) = start("elbot", false);
    upload(&mut host, 0, 50.0, "J5 K0 C1", &smooth(51, 0.0, 10.0)).await;
    // The wrong chunk of the job.
    upload(&mut host, 1, 50.0, "J5 K2 C0", &smooth(51, 10.0, 20.0)).await;
    host.exchange("G120 P0", "EBUF:STARTED P0").await;
    host.exchange("EBUF:QUEUE P1", "Unknown:Exec buffer queue rejected!")
        .await;
    // Nothing follows a part that expects one: the arm stops at its end, held.
    host.expect("EBUF:UNDERRUN P0").await;
    host.exchange("Angle", "10.000,3.333,0.000,0.000,0.000,0.000")
        .await;
    host.exchange("G90", "Delta:Robot is stopped or paused!")
        .await;
    host.exchange("Motion:Resume", "Motion:Resumed").await;

    // A next part that starts 1° away from the end is refused.
    upload(&mut host, 0, 50.0, "J6 K0 C1", &smooth(51, 10.0, 20.0)).await;
    upload(&mut host, 1, 50.0, "J6 K1 C0", &smooth(51, 21.0, 30.0)).await;
    host.exchange("G120 P0", "EBUF:STARTED P0").await;
    host.exchange("EBUF:QUEUE P1", "Unknown:Exec buffer queue rejected!")
        .await;
    host.expect("EBUF:UNDERRUN P0").await;
}

#[tokio::test(start_paused = true)]
async fn a_block_whose_bytes_never_come_times_out() {
    let (_simulator, mut host) = start("elbot", false);
    host.ask("EBUF:BEGIN P0 N2").await;
    let started = Instant::now();
    host.send("EBUF:BLOCK P0 I0 N2 C1234").await;
    host.expect("Unknown:Exec binary timeout!").await;
    assert_secs(started.elapsed(), 1.001, TICK);
    // A second BLOCK while one is in transfer is refused; a stop drops the transfer.
    host.send("EBUF:BLOCK P0 I0 N2 C1234").await;
    host.exchange(
        "EBUF:BLOCK P0 I0 N2 C1234",
        "Unknown:Exec binary already active!",
    )
    .await;
    assert_eq!(
        host.ask_lines("Motion:Stop", 3).await,
        ["Motion:UploadAborted", "Motion:Stopping", "Motion:Stopped"]
    );
}

async fn tcp_line(reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>) -> String {
    let mut text = String::new();
    tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut text))
        .await
        .expect("no line")
        .expect("read");
    text.trim_end().to_string()
}

/// On TCP the block's bytes follow its line in the same byte stream, newlines and all.
#[tokio::test]
async fn binary_blocks_arrive_inline_over_tcp() {
    let simulator = Simulator::spawn("elbot", options(50.0, false)).unwrap();
    let addr = simulator.serve_tcp("127.0.0.1:0").await.unwrap();
    let stream = TcpStream::connect(addr).await.unwrap();
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);

    writer.write_all(b"EBUF:BEGIN P0 N2 H50\n").await.unwrap();
    assert_eq!(
        tcp_line(&mut reader).await,
        "EBUF:READY P0 N2 H50.000 MAX6000 J0 K0 C0"
    );
    let mut bytes = encode(&[[0.0; 6], [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]]);
    // A speed whose bytes are all `\n`.
    bytes[56..60].copy_from_slice(&[b'\n'; 4]);
    let mut packet = format!("EBUF:BLOCK P0 I0 N2 C{:04X}\r\n", crc(&bytes)).into_bytes();
    packet.extend_from_slice(&bytes);
    packet.extend_from_slice(b"EBUF:END P0\nG120 P0\n");
    writer.write_all(&packet).await.unwrap();
    assert_eq!(tcp_line(&mut reader).await, "EBUF:BLOCKOK P0 I0 N2 REC2");
    assert_eq!(tcp_line(&mut reader).await, "EBUF:DONE P0 N2");
    assert_eq!(tcp_line(&mut reader).await, "EBUF:STARTED P0");
    assert_eq!(tcp_line(&mut reader).await, "EBUF:PATHDONE P0");
    assert_eq!(tcp_line(&mut reader).await, "EBUF:FINISHED P0");
    writer.write_all(b"Angle\n").await.unwrap();
    assert_eq!(
        tcp_line(&mut reader).await,
        "1.000,0.000,0.000,0.000,0.000,0.000"
    );
}
