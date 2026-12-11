//! The `Simulator` API itself: models, links, faults, snapshot, lifetime, TCP and
//! pseudo-terminal transports.
//!
//! Tests that only use in-memory links run under paused time. Tests that use a real socket
//! or pseudo-terminal run in real time with a high `time_scale`.

mod common;

use common::*;
use deltax_contract::ErrorCode;
use deltax_sim::{open_link, Fault, SimOptions, Simulator};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::Instant;

const X3_HOME: &str = "-0.26,0.82,-303.66";

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

// ───────────────────────── models and options ─────────────────────────

#[tokio::test(start_paused = true)]
async fn models_are_the_documented_ids() {
    assert_eq!(
        Simulator::models(),
        [
            "delta-x-3",
            "delta-x-2",
            "delta-x-s-d400",
            "delta-x-s-d600",
            "delta-x-s-d800",
            "x-conveyor",
            "x-encoder",
            "slider-x",
            "elbot"
        ]
    );
    for model in Simulator::models() {
        let simulator = Simulator::spawn(model, SimOptions::default()).expect(model);
        let snapshot = simulator.snapshot();
        assert_eq!(snapshot["model"], model);
        for field in [
            "kind",
            "homed",
            "position",
            "queueLength",
            "running",
            "links",
            "deviceTimeMs",
            "timeScale",
            "faults",
            "counters",
        ] {
            assert!(snapshot.get(field).is_some(), "{model} has no {field}");
        }
        assert_eq!(snapshot["running"], true);
        assert_eq!(snapshot["links"], 0);
        assert_eq!(snapshot["timeScale"], 1.0);
    }
    assert_eq!(
        SimOptions::default(),
        SimOptions {
            time_scale: 1.0,
            start_homed: false
        }
    );
}

#[tokio::test(start_paused = true)]
async fn spawn_refuses_what_it_cannot_simulate() {
    for model in ["delta-x-1", "", "Delta-X-3", "conveyor"] {
        let error = Simulator::spawn(model, SimOptions::default())
            .err()
            .expect("unknown model");
        assert_eq!(error.code, ErrorCode::NotFound, "{model:?}");
        assert_eq!(
            open_link(model, SimOptions::default())
                .err()
                .map(|e| e.code),
            Some(ErrorCode::NotFound)
        );
    }
    for time_scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let error = Simulator::spawn("delta-x-3", options(time_scale, false))
            .err()
            .expect("bad time scale");
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{time_scale}");
    }
}

#[test]
fn spawn_needs_a_runtime() {
    let error = Simulator::spawn("delta-x-3", SimOptions::default())
        .err()
        .expect("no runtime");
    assert_eq!(error.code, ErrorCode::Internal);
}

// ───────────────────────── snapshot ─────────────────────────

#[tokio::test(start_paused = true)]
async fn snapshot_shows_the_state_of_every_kind() {
    // Robot.
    let (simulator, mut host) = start("delta-x-3", false);
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["kind"], "robot");
    assert_eq!(snapshot["profile"], "delta-x-3");
    assert_eq!(snapshot["homed"], false);
    assert_eq!(snapshot["state"], "Free");
    assert_eq!(snapshot["links"], 1);
    assert_eq!(snapshot["queueLength"], 0);
    host.exchange("G28", "Ok").await;
    host.exchange("M03 D4", "Ok").await;
    host.exchange("G01 X10 Y20 Z-350 F100", "Ok").await;
    host.send("G01 X-100").await;
    host.send("G4 P100").await;
    tokio::time::sleep(ms(200)).await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["homed"], true);
    assert_eq!(snapshot["moving"], true);
    assert_eq!(snapshot["state"], "Running");
    assert_eq!(snapshot["queueLength"], 2);
    assert_eq!(snapshot["target"]["x"], -100.0);
    assert_eq!(snapshot["motion"]["f"], 100.0);
    assert_eq!(snapshot["outputs"]["tool"], true);
    assert_eq!(snapshot["absolute"], true);
    let x = number(&snapshot, "/position/x");
    assert!(x < 10.0 && x > -100.0, "x = {x}");
    assert_eq!(snapshot["position"]["y"], 20.0);
    assert_eq!(snapshot["position"]["z"], -350.0);
    host.expect("Ok").await;
    host.expect("Ok").await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["position"]["x"], -100.0);
    assert_eq!(snapshot["moving"], false);
    assert_eq!(snapshot["robot"]["movesCompleted"], 2);
    // 5 lines in, 5 lines out.
    assert_eq!(snapshot["counters"]["linesReceived"], 5);
    assert_eq!(snapshot["counters"]["linesSent"], 5);

    // `start_homed` skips the homing.
    let (simulator, mut host) = start("delta-x-3", true);
    assert_eq!(simulator.snapshot()["homed"], true);
    host.exchange("Position", X3_HOME).await;

    // The other kinds are covered in their own files; here only what tells them apart.
    for (model, kind) in [
        ("delta-x-2", "robot"),
        ("x-conveyor", "conveyor"),
        ("x-encoder", "conveyor"),
        ("slider-x", "slider"),
        ("elbot", "robot"),
    ] {
        let (simulator, _host) = start(model, false);
        let snapshot = simulator.snapshot();
        assert_eq!(snapshot["kind"], kind);
        assert_eq!(snapshot["profile"], model);
        assert_eq!(snapshot["links"], 1);
    }
}

#[tokio::test(start_paused = true)]
async fn device_time_follows_the_time_scale() {
    let simulator = Simulator::spawn("slider-x", options(20.0, false)).unwrap();
    let mut host = Host::new(simulator.connect());
    tokio::time::sleep(ms(100)).await;
    assert_close(number(&simulator.snapshot(), "/deviceTimeMs"), 2000.0, 1.0);
    assert_eq!(simulator.snapshot()["timeScale"], 20.0);
    // 2.1 s of travel in a twentieth of the time.
    assert_secs(host.timed("M322 100", "Ok").await, 2.1 / 20.0, TICK);
    // Slower than real time works as well.
    let simulator = Simulator::spawn("slider-x", options(0.5, false)).unwrap();
    let mut host = Host::new(simulator.connect());
    assert_secs(host.timed("M322 100", "Ok").await, 4.2, TICK);
}

// ───────────────────────── links ─────────────────────────

#[tokio::test(start_paused = true)]
async fn replies_go_to_the_host_that_asked() {
    let (simulator, mut first) = start("delta-x-3", true);
    let mut second = Host::new(simulator.connect());
    assert_eq!(first.description(), "simulator delta-x-3");
    assert_eq!(simulator.snapshot()["links"], 2);
    first.exchange("IsDelta", "YesDelta").await;
    second.expect_silence(ms(100)).await;
    // A move sent by one host is answered to that host, also when the other one talks.
    first.exchange("M210 F100 A1000 J10000 S0 E0", "Ok").await;
    first.send("G01 X0 Y0 Z-360").await;
    second.exchange("Position", X3_HOME).await;
    second.exchange("DeltaState", "Running").await;
    first.expect("Ok").await;
    second.exchange("Position", "0.00,0.00,-360.00").await;
    second.expect_silence(ms(100)).await;
    first.expect_silence(ms(100)).await;

    // A host that closes its link is forgotten; the others carry on.
    second.close().await;
    assert_eq!(second.closed().await, None);
    tokio::time::sleep(ms(300)).await;
    assert_eq!(simulator.snapshot()["links"], 1);
    assert!(second.try_send("IsDelta").await.is_err());
    first.exchange("IsDelta", "YesDelta").await;
}

#[tokio::test(start_paused = true)]
async fn open_link_is_a_device_of_its_own() {
    let mut first = Host::new(open_link("delta-x-3", SimOptions::default()).unwrap());
    let mut second = Host::new(open_link("delta-x-3", SimOptions::default()).unwrap());
    assert_eq!(first.description(), "simulator delta-x-3");
    // The device lives on although nobody holds a `Simulator` handle.
    first.exchange("IsDelta", "YesDelta").await;
    assert_secs(first.timed("G28", "Ok").await, 4.068, TICK);
    first.exchange("Position", X3_HOME).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    first.exchange("Position", X3_HOME).await;
    // Two links are two devices: the second one has not been homed.
    second
        .exchange("Position", "Error:XYZ position is unknown; home with G28")
        .await;
    // Closing the link ends that device; a new link is a new, un-homed device.
    first.close().await;
    assert_eq!(first.closed().await, None);
    assert_eq!(
        first.try_send("IsDelta").await.unwrap_err().code,
        ErrorCode::Disconnected
    );
    let mut third = Host::new(open_link("delta-x-3", options(1.0, true)).unwrap());
    third.exchange("Position", X3_HOME).await;
    second.exchange("IsDelta", "YesDelta").await;
}

#[tokio::test(start_paused = true)]
async fn the_device_lives_as_long_as_a_handle_or_a_link() {
    let simulator = Simulator::spawn("slider-x", SimOptions::default()).unwrap();
    let clone = simulator.clone();
    let mut host = Host::new(simulator.connect());
    drop(simulator);
    host.exchange("M321 60", "Ok").await;
    assert_eq!(clone.snapshot()["running"], true);
    // Only a handle left: still running, and a new host can attach.
    host.close().await;
    tokio::time::sleep(ms(500)).await;
    let snapshot = clone.snapshot();
    assert_eq!(snapshot["running"], true);
    assert_eq!(snapshot["links"], 0);
    assert_eq!(snapshot["speed"], 60.0);
    let mut host = Host::new(clone.connect());
    host.exchange("M321 70", "Ok").await;
    // Only a link left: still running.
    drop(clone);
    tokio::time::sleep(ms(500)).await;
    host.exchange("M321 80", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn shutdown_closes_everything() {
    let (simulator, mut host) = start("delta-x-3", true);
    let mut other = Host::new(simulator.connect());
    host.send("G01 X0 Y0 Z-360").await;
    tokio::time::sleep(ms(10)).await;
    simulator.shutdown();
    for link in [&mut host, &mut other] {
        let reason = link
            .closed()
            .await
            .expect("dropped, not closed by the host");
        assert_eq!(reason.code, ErrorCode::Disconnected);
        assert!(link.try_send("IsDelta").await.is_err());
    }
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["running"], false);
    assert_eq!(snapshot["links"], 0);
    // Nothing can attach any more.
    let mut late = Host::new(simulator.connect());
    assert_eq!(
        late.closed().await.map(|e| e.code),
        Some(ErrorCode::Disconnected)
    );
    assert_eq!(
        simulator.serve_tcp("127.0.0.1:0").await.unwrap_err().code,
        ErrorCode::NotConnected
    );
    assert_eq!(
        simulator.set_input("I0", 1.0).unwrap_err().code,
        ErrorCode::NotConnected
    );
    #[cfg(unix)]
    assert_eq!(
        simulator.serve_pty().unwrap_err().code,
        ErrorCode::NotConnected
    );
    // Faults and a second shutdown are harmless.
    simulator.inject(Fault::Disconnect);
    simulator.inject(Fault::SpuriousLine { text: "Ok".into() });
    simulator.shutdown();
}

// ───────────────────────── faults ─────────────────────────

#[tokio::test(start_paused = true)]
async fn fault_drop_acks_swallows_whole_replies() {
    let (simulator, mut host) = start("delta-x-3", true);
    host.exchange("M210 F100 A1000 J10000 S0 E0", "Ok").await;
    simulator.inject(Fault::DropAcks { count: 3 });
    assert_eq!(simulator.snapshot()["faults"]["dropAcks"], 3);
    // A one-line reply, a four-line reply and the `Ok` of a move.
    host.send("IsDelta").await;
    host.send("Infor").await;
    host.send("G01 X0 Y0 Z-360").await;
    host.expect_silence(ms(5000)).await;
    // The commands themselves ran.
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["position"]["z"], -360.0);
    assert_eq!(snapshot["faults"]["dropAcks"], 0);
    assert_eq!(snapshot["counters"]["repliesDropped"], 6);
    // The fault has run out.
    host.exchange("IsDelta", "YesDelta").await;
    host.exchange("G01 X10", "Ok").await;

    // Lines nobody asked for are not "acks": automatic reports still arrive.
    let (simulator, mut host) = start("x-conveyor", false);
    host.exchange("M310 2", "Ok").await;
    host.exchange("M315 A0", "Ok").await;
    host.exchange("M311 100", "Ok").await;
    simulator.inject(Fault::DropAcks { count: 1 });
    host.send("M317 T100").await;
    host.expect("P0:10.00").await;
    host.expect("P0:20.00").await;
    host.exchange("M317 T0", "Ok").await;
}

#[tokio::test(start_paused = true)]
async fn fault_delay_replies_is_real_time_and_keeps_the_order() {
    // The delay is real time: it does not shrink with the time scale.
    let simulator = Simulator::spawn("delta-x-3", options(10.0, true)).unwrap();
    let mut host = Host::new(simulator.connect());
    simulator.inject(Fault::DelayReplies { ms: 300 });
    assert_eq!(simulator.snapshot()["faults"]["delayRepliesMs"], 300);
    assert_secs(host.timed("IsDelta", "YesDelta").await, 0.3, TICK);
    // Every line of a reply is delayed, in order.
    let begin = Instant::now();
    let lines = host.ask_lines("Infor", 4).await;
    assert_eq!(lines[0], "@Delta X Robotics");
    assert_secs(begin.elapsed(), 0.3, TICK);
    // A move: 1 s of travel at ten times the speed, then the delay.
    host.exchange("M210 F100 A1000 J10000 S0 E0", "Ok").await;
    host.exchange("G01 X0 Y0 Z-360", "Ok").await;
    assert_secs(host.timed("G01 X90", "Ok").await, 0.1 + 0.3, TICK);
    host.exchange("Position", "90.00,0.00,-360.00").await;
    // Unprompted lines are delayed as well.
    let begin = Instant::now();
    simulator.inject(Fault::SpuriousLine {
        text: "noise".into(),
    });
    host.expect("noise").await;
    assert_secs(begin.elapsed(), 0.3, TICK);

    // Shortening the delay never lets a line overtake an earlier one.
    host.send("IsDelta").await;
    tokio::time::sleep(ms(100)).await;
    simulator.inject(Fault::DelayReplies { ms: 0 });
    let begin = Instant::now();
    host.send("DeltaState").await;
    host.expect("YesDelta").await;
    assert_secs(begin.elapsed(), 0.2, TICK);
    host.expect("Free").await;
    assert_secs(begin.elapsed(), 0.2, TICK);
    // And the delay is over.
    assert!(host.timed("IsDelta", "YesDelta").await <= ms(1));
}

#[tokio::test(start_paused = true)]
async fn fault_disconnect_pulls_the_cable() {
    let (simulator, mut host) = start("delta-x-3", true);
    let mut other = Host::new(simulator.connect());
    host.exchange("M210 F100 A1000 J10000 S0 E0", "Ok").await;
    host.send("G01 X0 Y0 Z-360").await;
    tokio::time::sleep(ms(100)).await;
    simulator.inject(Fault::Disconnect);
    for link in [&mut host, &mut other] {
        let reason = link.closed().await.expect("a dropped link has a reason");
        assert_eq!(reason.code, ErrorCode::Disconnected);
        assert_eq!(
            link.try_send("IsDelta").await.unwrap_err().code,
            ErrorCode::Disconnected
        );
    }
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["links"], 0);
    assert_eq!(snapshot["running"], true);
    assert_eq!(snapshot["moving"], true);
    // The device was not reset: the move finishes and a new link finds it where it is.
    tokio::time::sleep(ms(2000)).await;
    let mut again = Host::new(simulator.connect());
    again.exchange("Position", "0.00,0.00,-360.00").await;
    again.exchange("DeltaState", "Free").await;
    assert_eq!(simulator.snapshot()["links"], 1);
    // The `Ok` of the interrupted exchange is not kept for the next host.
    again.expect_silence(ms(1000)).await;
}

#[tokio::test(start_paused = true)]
async fn fault_spurious_line_reaches_every_link() {
    let (simulator, mut host) = start("x-conveyor", false);
    let mut other = Host::new(simulator.connect());
    simulator.inject(Fault::SpuriousLine { text: "Ok".into() });
    host.expect("Ok").await;
    other.expect("Ok").await;
    simulator.inject(Fault::SpuriousLine {
        text: "Init Success!".into(),
    });
    host.expect("Init Success!").await;
    other.expect("Init Success!").await;
    // The device itself saw nothing.
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["counters"]["linesReceived"], 0);
    assert_eq!(snapshot["counters"]["linesSent"], 4);
    assert_eq!(snapshot["conveyor"]["commands"], 0);
    host.exchange("IsXConveyor", "YesXConveyor").await;
    // With nobody attached the line is lost.
    host.close().await;
    other.close().await;
    tokio::time::sleep(ms(500)).await;
    simulator.inject(Fault::SpuriousLine {
        text: "lost".into(),
    });
    assert_eq!(simulator.snapshot()["counters"]["linesUndeliverable"], 1);
}

#[tokio::test(start_paused = true)]
async fn fault_reject_next_answers_without_executing() {
    let (simulator, mut host) = start("delta-x-3", false);
    simulator.inject(Fault::RejectNext {
        line: "Unknown:Gcode!".into(),
    });
    assert_eq!(
        simulator.snapshot()["faults"]["rejectNext"],
        "Unknown:Gcode!"
    );
    // The error comes at once and the robot does not home.
    assert!(host.timed("G28", "Unknown:Gcode!").await <= ms(1));
    host.expect_silence(ms(10_000)).await;
    let snapshot = simulator.snapshot();
    assert_eq!(snapshot["homed"], false);
    assert_eq!(snapshot["counters"]["commandsRejected"], 1);
    assert_eq!(snapshot["robot"]["commandsExecuted"], 0);
    assert_eq!(snapshot["faults"]["rejectNext"], serde_json::Value::Null);
    // Only that one command.
    host.exchange("G28", "Ok").await;
    assert_eq!(simulator.snapshot()["homed"], true);
    // The latest line wins when two are injected.
    simulator.inject(Fault::RejectNext {
        line: "first".into(),
    });
    simulator.inject(Fault::RejectNext {
        line: "Error:Invalid G-code parameter.".into(),
    });
    host.exchange("IsDelta", "Error:Invalid G-code parameter.")
        .await;
    host.exchange("IsDelta", "YesDelta").await;
}

#[tokio::test(start_paused = true)]
async fn fault_clear_goes_back_to_normal() {
    let (simulator, mut host) = start("delta-x-2", false);
    simulator.inject(Fault::DropAcks { count: 5 });
    simulator.inject(Fault::DelayReplies { ms: 1000 });
    simulator.inject(Fault::RejectNext {
        line: "Unknown:Gcode!".into(),
    });
    simulator.inject(Fault::Clear);
    let faults = simulator.snapshot()["faults"].clone();
    assert_eq!(
        faults,
        serde_json::json!({ "dropAcks": 0, "delayRepliesMs": 0, "rejectNext": null })
    );
    assert!(host.timed("IsDelta", "YesDelta").await <= ms(1));
    // Faults combine: a rejected command whose error line is dropped, late.
    simulator.inject(Fault::RejectNext {
        line: "Unknown:Gcode!".into(),
    });
    simulator.inject(Fault::DropAcks { count: 1 });
    simulator.inject(Fault::DelayReplies { ms: 200 });
    host.send("G28").await;
    assert_secs(host.timed("IsDelta", "YesDelta").await, 0.2, TICK);
    assert_eq!(simulator.snapshot()["homed"], false);
    simulator.inject(Fault::Clear);
    host.expect_silence(ms(1000)).await;
}

// ───────────────────────── TCP (real time) ─────────────────────────

/// Longest a real-time test waits for a line.
const REAL_PATIENCE: Duration = Duration::from_secs(10);

struct TcpHost {
    reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    writer: tokio::net::tcp::OwnedWriteHalf,
}

impl TcpHost {
    async fn connect(addr: std::net::SocketAddr) -> TcpHost {
        let stream = TcpStream::connect(addr).await.expect("connect");
        let (reader, writer) = stream.into_split();
        TcpHost {
            reader: BufReader::new(reader),
            writer,
        }
    }

    async fn write(&mut self, bytes: &str) {
        self.writer
            .write_all(bytes.as_bytes())
            .await
            .expect("write");
    }

    /// The next line exactly as it came, terminator included.
    async fn raw_line(&mut self) -> String {
        let mut line = String::new();
        let read = tokio::time::timeout(REAL_PATIENCE, self.reader.read_line(&mut line))
            .await
            .expect("no line from the simulator")
            .expect("read");
        assert!(read > 0, "the simulator closed the connection");
        line
    }

    async fn exchange(&mut self, command: &str, expected: &str) {
        self.write(&format!("{command}\n")).await;
        assert_eq!(
            self.raw_line().await,
            format!("{expected}\r\n"),
            "{command}"
        );
    }

    async fn silent_for(&mut self, period: Duration) {
        let mut line = String::new();
        let read = tokio::time::timeout(period, self.reader.read_line(&mut line)).await;
        assert!(read.is_err(), "expected silence, got {line:?}");
    }
}

#[tokio::test]
async fn tcp_round_trip_on_loopback() {
    let simulator = Simulator::spawn("delta-x-3", options(50.0, false)).unwrap();
    let addr = simulator.serve_tcp("127.0.0.1:0").await.unwrap();
    assert!(addr.ip().is_loopback());
    assert_ne!(addr.port(), 0);

    let mut host = TcpHost::connect(addr).await;
    host.exchange("IsDelta", "YesDelta").await;
    host.exchange("Position", "Error:XYZ position is unknown; home with G28")
        .await;
    // CR-LF from the host, and a command split over two packets.
    host.write("G28\r\n").await;
    assert_eq!(host.raw_line().await, "Ok\r\n");
    host.write("Posi").await;
    tokio::time::sleep(ms(20)).await;
    host.write("tion\n").await;
    assert_eq!(host.raw_line().await, format!("{X3_HOME}\r\n"));
    // Several commands in one packet are answered in order.
    host.write("IsDelta\nDeltaState\nIMEI\n").await;
    assert_eq!(host.raw_line().await, "YesDelta\r\n");
    assert_eq!(host.raw_line().await, "Free\r\n");
    assert_eq!(host.raw_line().await, "IMEI:0002-0000-0001\r\n");

    // A second client and an in-memory host share the device; replies go to the asker.
    let mut second = TcpHost::connect(addr).await;
    let mut memory = Host::new(simulator.connect());
    second.exchange("Position", X3_HOME).await;
    memory.exchange("IsDelta", "YesDelta").await;
    assert_eq!(simulator.snapshot()["links"], 3);
    host.silent_for(ms(100)).await;

    // A client that leaves is forgotten.
    drop(second);
    let deadline = Instant::now() + REAL_PATIENCE;
    while simulator.snapshot()["links"] != 2 {
        assert!(
            Instant::now() < deadline,
            "the closed client is still listed"
        );
        tokio::time::sleep(ms(10)).await;
    }
    host.exchange("IsDelta", "YesDelta").await;

    // `Fault::Disconnect` closes the connection; the port keeps accepting.
    simulator.inject(Fault::Disconnect);
    let mut rest = String::new();
    let read = tokio::time::timeout(REAL_PATIENCE, host.reader.read_line(&mut rest))
        .await
        .expect("the connection stays open")
        .unwrap_or(0);
    assert_eq!(read, 0, "got {rest:?}");
    let mut again = TcpHost::connect(addr).await;
    again.exchange("Position", X3_HOME).await;

    // After shutdown nobody listens.
    simulator.shutdown();
    let deadline = Instant::now() + REAL_PATIENCE;
    while TcpStream::connect(addr).await.is_ok() {
        assert!(Instant::now() < deadline, "the port is still open");
        tokio::time::sleep(ms(10)).await;
    }
}

#[tokio::test]
async fn tcp_port_problems_are_reported() {
    let simulator = Simulator::spawn("slider-x", SimOptions::default()).unwrap();
    let addr = simulator.serve_tcp("127.0.0.1:0").await.unwrap();
    // The same port twice, and something that is not an address.
    let busy = simulator.serve_tcp(&addr.to_string()).await.unwrap_err();
    assert_eq!(busy.code, ErrorCode::Busy);
    assert!(simulator.serve_tcp("not an address").await.is_err());
    // A second port for the same device is fine.
    let other = simulator.serve_tcp("127.0.0.1:0").await.unwrap();
    assert_ne!(other.port(), addr.port());
    let mut host = TcpHost::connect(other).await;
    host.exchange("M321 60", "Ok").await;
}

#[tokio::test]
async fn tcp_serves_a_device_whose_handle_is_gone_until_its_last_link_closes() {
    let simulator = Simulator::spawn("x-conveyor", options(50.0, false)).unwrap();
    let addr = simulator.serve_tcp("127.0.0.1:0").await.unwrap();
    let memory = Host::new(simulator.connect());
    drop(simulator);
    let mut host = TcpHost::connect(addr).await;
    host.exchange("IsXConveyor", "YesXConveyor").await;
    // The TCP client alone keeps the device alive.
    memory.close().await;
    tokio::time::sleep(ms(500)).await;
    host.exchange("IsXEncoder", "YesXEncoder").await;
    // The last link goes: the device ends and the port closes.
    drop(host);
    let deadline = Instant::now() + REAL_PATIENCE;
    while TcpStream::connect(addr).await.is_ok() {
        assert!(Instant::now() < deadline, "the port is still open");
        tokio::time::sleep(ms(10)).await;
    }
}

#[tokio::test]
async fn conveyor_reset_notice_goes_to_the_serial_side() {
    let simulator = Simulator::spawn("x-conveyor", options(50.0, false)).unwrap();
    let addr = simulator.serve_tcp("127.0.0.1:0").await.unwrap();
    let mut serial = Host::new(simulator.connect());
    let mut tcp = TcpHost::connect(addr).await;
    tcp.exchange("IsXConveyor", "YesXConveyor").await;
    // Site: the text is printed on the serial port even when the command came over TCP.
    tcp.write("Reset\n").await;
    assert_eq!(
        serial.line_within(REAL_PATIENCE).await.as_deref(),
        Some("XConveyor Reset")
    );
    tcp.silent_for(ms(100)).await;
    tcp.exchange("IsXConveyor", "YesXConveyor").await;
}

// ───────────────────────── pseudo-terminal (unix, real time) ─────────────────────────

#[cfg(unix)]
mod pty {
    use super::*;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
    use std::path::Path;

    /// Open the slave end the way a serial library would, with plain file I/O.
    fn open(path: &Path) -> File {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
            .open(path)
            .unwrap_or_else(|e| panic!("cannot open {}: {e}", path.display()))
    }

    /// Write `bytes` and collect `count` reply lines (terminators included).
    fn exchange(port: &mut File, bytes: &str, count: usize) -> Vec<String> {
        port.write_all(bytes.as_bytes()).expect("write");
        read_lines(port, count)
    }

    /// Reads one byte at a time so it stops right after the `count`-th line: a later line
    /// that arrived in the same burst (an automatic report on a slow machine) stays in the
    /// port for the next read.
    fn read_lines(port: &mut File, count: usize) -> Vec<String> {
        let deadline = std::time::Instant::now() + REAL_PATIENCE;
        let mut received = Vec::new();
        let mut buf = [0u8; 1];
        while received.iter().filter(|b| **b == b'\n').count() < count {
            assert!(
                std::time::Instant::now() < deadline,
                "no reply on the pseudo-terminal, got {:?}",
                String::from_utf8_lossy(&received)
            );
            match port.read(&mut buf) {
                Ok(n) if n > 0 => received.extend_from_slice(&buf[..n]),
                Ok(_) => std::thread::sleep(ms(2)),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(ms(2));
                }
                Err(e) => panic!("read: {e}"),
            }
        }
        String::from_utf8(received)
            .expect("utf-8")
            .split_inclusive('\n')
            .map(str::to_string)
            .collect()
    }

    /// Nothing may arrive for `period`.
    fn silent_for(port: &mut File, period: Duration) {
        let deadline = std::time::Instant::now() + period;
        let mut buf = [0u8; 256];
        while std::time::Instant::now() < deadline {
            match port.read(&mut buf) {
                Ok(n) if n > 0 => panic!(
                    "expected silence, got {:?}",
                    String::from_utf8_lossy(&buf[..n])
                ),
                _ => std::thread::sleep(ms(2)),
            }
        }
    }

    #[tokio::test]
    async fn pty_round_trip() {
        let simulator = Simulator::spawn("delta-x-3", options(50.0, false)).unwrap();
        let path = simulator.serve_pty().unwrap();
        assert!(path.is_absolute(), "{}", path.display());
        let kind = std::fs::metadata(&path)
            .expect("the port exists")
            .file_type();
        assert!(kind.is_char_device());
        assert_eq!(simulator.snapshot()["links"], 1);

        let port_path = path.clone();
        tokio::task::spawn_blocking(move || {
            let mut port = open(&port_path);
            // Raw mode: no echo, replies end with CR-LF.
            assert_eq!(exchange(&mut port, "IsDelta\n", 1), ["YesDelta\r\n"]);
            assert_eq!(exchange(&mut port, "G28\r\n", 1), ["Ok\r\n"]);
            assert_eq!(
                exchange(&mut port, "Position\nDeltaState\n", 2),
                [format!("{X3_HOME}\r\n"), "Free\r\n".to_string()]
            );
            assert_eq!(
                exchange(&mut port, "Infor\n", 4),
                [
                    "@Delta X Robotics\r\n",
                    "Main_board_version: V1.02\r\n",
                    "Firmware_version: 1.08\r\n",
                    "Model: DELTA_X_3\r\n",
                ]
            );
            silent_for(&mut port, ms(100));
        })
        .await
        .unwrap();

        // The port stays when a host closes it, like an adapter that stays plugged in: the
        // device keeps its state and the next host can open the same path.
        let port_path = path.clone();
        tokio::task::spawn_blocking(move || {
            let mut port = open(&port_path);
            assert_eq!(
                exchange(&mut port, "Position\n", 1),
                [format!("{X3_HOME}\r\n")]
            );
        })
        .await
        .unwrap();
        assert_eq!(simulator.snapshot()["homed"], true);
        assert_eq!(simulator.snapshot()["links"], 1);

        // A second pseudo-terminal is another port of the same device.
        let second = simulator.serve_pty().unwrap();
        assert_ne!(second, path);
        assert_eq!(simulator.snapshot()["links"], 2);
        tokio::task::spawn_blocking(move || {
            let mut port = open(&second);
            assert_eq!(
                exchange(&mut port, "Position\n", 1),
                [format!("{X3_HOME}\r\n")]
            );
        })
        .await
        .unwrap();
        simulator.shutdown();
        assert_eq!(simulator.snapshot()["links"], 0);
    }

    #[tokio::test]
    async fn pty_is_a_serial_port_for_the_conveyor() {
        let simulator = Simulator::spawn("x-conveyor", options(50.0, false)).unwrap();
        let path = simulator.serve_pty().unwrap();
        let addr = simulator.serve_tcp("127.0.0.1:0").await.unwrap();
        let mut tcp = TcpHost::connect(addr).await;
        tcp.exchange("IsXConveyor", "YesXConveyor").await;
        tcp.exchange("M310 2", "Ok").await;
        tcp.exchange("M315 A0", "Ok").await;
        tcp.exchange("M311 100", "Ok").await;

        let mut port = tokio::task::spawn_blocking(move || {
            let mut port = open(&path);
            // Automatic reports go to the port that asked for them.
            assert_eq!(exchange(&mut port, "M317 T100\n", 1), ["Ok\r\n"]);
            let reports = read_lines(&mut port, 3);
            assert!(
                reports.iter().all(|line| line.starts_with("P0:")),
                "{reports:?}"
            );
            // Its `Ok` may come after a report that was already on its way.
            let rest = exchange(&mut port, "M317 T0\n", 1);
            assert!(!rest.is_empty());
            port
        })
        .await
        .unwrap();
        // `Reset` over TCP prints its notice on the serial port.
        tcp.write("Reset\n").await;
        let notice = tokio::task::spawn_blocking(move || {
            // A last report may still be on its way before the notice.
            loop {
                let line = read_lines(&mut port, 1).remove(0);
                if !line.starts_with("P0:") && line != "Ok\r\n" {
                    return line;
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(notice, "XConveyor Reset\r\n");
        tcp.silent_for(ms(100)).await;
    }

    #[tokio::test]
    async fn a_pty_alone_does_not_keep_a_dropped_device_alive() {
        let simulator = Simulator::spawn("slider-x", SimOptions::default()).unwrap();
        let path = simulator.serve_pty().unwrap();
        let addr = simulator.serve_tcp("127.0.0.1:0").await.unwrap();
        drop(simulator);
        // Nobody can reach the handle and no host is attached: the device ends, although the
        // simulator itself still holds the pseudo-terminal.
        let deadline = Instant::now() + REAL_PATIENCE;
        while TcpStream::connect(addr).await.is_ok() {
            assert!(Instant::now() < deadline, "the device is still running");
            tokio::time::sleep(ms(10)).await;
        }
        drop(path);
    }
}
