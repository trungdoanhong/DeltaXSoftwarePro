//! Modbus links against a PLC in the test: over TCP on the loopback interface, and over a
//! pseudo-terminal pair for RTU (Unix). No real port or device is touched.

mod common;

use common::*;
use deltax_contract::{ErrorCode, LinkConfig, LinkOpener, OpenLink};
use deltax_link::modbus::server::{ModbusServer, ServerOptions};
use deltax_link::modbus::sim::MemoryBank;
use deltax_link::SystemLinks;
use std::sync::Arc;
use std::time::Duration;

async fn plc() -> (Arc<MemoryBank>, ModbusServer) {
    let bank = Arc::new(MemoryBank::new(200));
    let server = ModbusServer::bind(0, bank.clone(), ServerOptions::default())
        .await
        .unwrap();
    (bank, server)
}

async fn connect(server: &ModbusServer) -> OpenLink {
    SystemLinks::new()
        .open(&LinkConfig::ModbusTcp {
            host: "127.0.0.1".into(),
            port: server.port(),
            unit: 1,
        })
        .await
        .unwrap()
}

async fn say(link: &mut OpenLink, line: &str, expected: &[&str]) {
    link.tx.send_line(line).await.unwrap();
    expect_lines(link, expected).await;
}

#[tokio::test]
async fn signals_are_defined_read_and_written_by_name() {
    let (bank, server) = plc().await;
    bank.set_discrete(3, true);
    bank.set_input(10, 123);
    // -2 as two words, high word first.
    bank.set_holding(20, 0xFFFF);
    bank.set_holding(21, 0xFFFE);
    let mut link = connect(&server).await;
    assert!(link.description.starts_with("Modbus TCP 127.0.0.1:"));

    say(&mut link, "DEF Ready discrete 3 bit", &["Ok"]).await;
    say(&mut link, "DEF Valve coil 5 bit", &["Ok"]).await;
    say(&mut link, "DEF Weight input 10 u16 0.1", &["Ok"]).await;
    say(&mut link, "DEF Offset holding 20 i32", &["Ok"]).await;
    say(
        &mut link,
        "DEF Ready coil 9 bit",
        &["Error: there is a signal Ready already"],
    )
    .await;

    // The first round tells every signal, in the order of the areas.
    say(
        &mut link,
        "POLL 20",
        &["Valve=0", "Ready=1", "Offset=-2", "Weight=12.3", "Ok"],
    )
    .await;
    assert_eq!(server.clients().len(), 1);

    // Only what changes is told.
    bank.set_discrete(3, false);
    assert_eq!(expect_line(&mut link).await, "Ready=0");
    bank.set_input(10, 124);
    assert_eq!(expect_line(&mut link).await, "Weight=12.4");

    // A write is told at once, then acknowledged; the PLC has it.
    say(&mut link, "Valve=1", &["Valve=1", "Ok"]).await;
    assert!(bank.coil(5));
    say(&mut link, "Offset=70000", &["Offset=70000", "Ok"]).await;
    assert_eq!((bank.holding(20), bank.holding(21)), (1, 0x1170));
    say(&mut link, "Valve=1", &["Ok"]).await;
    say(&mut link, "Weight?", &["Weight=12.4", "Ok"]).await;

    say(
        &mut link,
        "Ready=1",
        &["Error: Ready is read only (a discrete input)"],
    )
    .await;
    say(
        &mut link,
        "Weight=1",
        &["Error: Weight is read only (an input register)"],
    )
    .await;
    say(&mut link, "Pump=1", &["Error: there is no signal Pump"]).await;
    link.tx.send_line("G28").await.unwrap();
    assert!(expect_line(&mut link)
        .await
        .starts_with("Error: \"G28\" is not understood"));

    link.tx.close().await;
    assert_eq!(expect_closed(&mut link).await, None);
    expect_send_refused(&link).await;
}

#[tokio::test]
async fn words_can_come_low_word_first() {
    let (bank, server) = plc().await;
    bank.set_holding(0, 0x0000);
    bank.set_holding(1, 0x4148);
    let mut link = connect(&server).await;
    say(&mut link, "DEF Level holding 0 f32", &["Ok"]).await;
    say(&mut link, "POLL 1000 low", &["Level=12.5", "Ok"]).await;
    say(&mut link, "Level=0.1", &["Level=0.1", "Ok"]).await;
    assert_eq!((bank.holding(0), bank.holding(1)), (0xCCCD, 0x3DCC));
}

#[tokio::test]
async fn a_table_the_plc_does_not_have_is_refused_when_reading_starts() {
    let (_bank, server) = plc().await;
    let mut link = connect(&server).await;
    say(&mut link, "DEF Far holding 5000 u16", &["Ok"]).await;
    link.tx.send_line("POLL 50").await.unwrap();
    let refusal = expect_line(&mut link).await;
    assert_eq!(
        refusal,
        "Error: reading holding register 5000: exception 2: the device has nothing at this address"
    );
}

#[tokio::test]
async fn a_plc_that_goes_away_ends_the_link() {
    let (_bank, server) = plc().await;
    let mut link = connect(&server).await;
    say(&mut link, "DEF A coil 0 bit", &["Ok"]).await;
    say(&mut link, "POLL 20", &["A=0", "Ok"]).await;
    drop(server);
    let reason = expect_disconnected(&mut link).await;
    assert!(
        reason.message.contains("Modbus TCP 127.0.0.1"),
        "{}",
        reason.message
    );
}

#[tokio::test]
async fn nothing_listening_is_said_plainly() {
    // A port that was free a moment ago.
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let error = match SystemLinks::new()
        .open(&LinkConfig::ModbusTcp {
            host: "127.0.0.1".into(),
            port,
            unit: 1,
        })
        .await
    {
        Ok(_) => panic!("nothing listens there"),
        Err(e) => e,
    };
    assert_eq!(error.code, ErrorCode::Io);
    assert!(
        error.message.contains("refused the connection"),
        "{}",
        error.message
    );
}

#[tokio::test]
async fn the_server_keeps_strangers_out() {
    let bank = Arc::new(MemoryBank::new(16));
    let server = ModbusServer::bind(
        0,
        bank,
        ServerOptions {
            only_from: Some("192.0.2.7".parse().unwrap()),
            on_clients: None,
        },
    )
    .await
    .unwrap();
    let mut link = connect(&server).await;
    say(&mut link, "DEF A coil 0 bit", &["Ok"]).await;
    // The connection was accepted by the OS and dropped by the server: the link is lost.
    link.tx.send_line("POLL 20").await.unwrap();
    expect_disconnected(&mut link).await;
    assert!(server.clients().is_empty());
}

#[tokio::test]
async fn the_simulated_module_wires_outputs_back_to_inputs() {
    let mut link = deltax_link::modbus::open_simulated();
    say(&mut link, "DEF Out1 coil 1 bit", &["Ok"]).await;
    say(&mut link, "DEF In1 discrete 1 bit", &["Ok"]).await;
    say(&mut link, "DEF Speed holding 4 u16", &["Ok"]).await;
    say(&mut link, "DEF SpeedBack input 4 u16", &["Ok"]).await;
    say(
        &mut link,
        "POLL 20",
        &["Out1=0", "In1=0", "Speed=0", "SpeedBack=0", "Ok"],
    )
    .await;
    say(&mut link, "Out1=1", &["Out1=1", "Ok"]).await;
    assert_eq!(expect_line(&mut link).await, "In1=1");
    say(&mut link, "Speed=250", &["Speed=250", "Ok"]).await;
    assert_eq!(expect_line(&mut link).await, "SpeedBack=250");
    link.tx.close().await;
    assert_eq!(expect_closed(&mut link).await, None);
}

#[cfg(unix)]
mod rtu {
    use super::*;
    use deltax_contract::Parity;
    use deltax_link::modbus::codec::{request_pdu_len, rtu_frame, rtu_unframe, Request};
    use deltax_link::modbus::server::answer;
    use std::ffi::CStr;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    /// A pseudo-terminal pair: the master is the device, the slave path the "serial port".
    fn pty() -> (File, OwnedFd, String) {
        let (mut master, mut slave): (libc::c_int, libc::c_int) = (-1, -1);
        // SAFETY: openpty writes two descriptors; the other arguments may be null.
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(rc, 0, "openpty failed: {}", std::io::Error::last_os_error());
        // SAFETY: both descriptors were just returned by openpty and are owned by us.
        let (master, slave) =
            unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        let mut buf = [0 as libc::c_char; 256];
        let mut tries = 0;
        // ttyname_r fails now and then on macOS while other threads make PTYs: retry.
        // SAFETY: the buffer is valid for its length.
        while unsafe { libc::ttyname_r(slave.as_raw_fd(), buf.as_mut_ptr(), buf.len()) } != 0 {
            tries += 1;
            assert!(tries < 200, "ttyname_r keeps failing");
            std::thread::sleep(Duration::from_millis(1));
        }
        // SAFETY: ttyname_r NUL-terminated the buffer on success.
        let path = unsafe { CStr::from_ptr(buf.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        // Raw mode: no echo, no CR/LF translation, 8-bit clean.
        // SAFETY: a valid descriptor and a properly sized termios struct.
        unsafe {
            let mut termios: libc::termios = std::mem::zeroed();
            assert_eq!(libc::tcgetattr(slave.as_raw_fd(), &mut termios), 0);
            libc::cfmakeraw(&mut termios);
            assert_eq!(
                libc::tcsetattr(slave.as_raw_fd(), libc::TCSANOW, &termios),
                0
            );
        }
        (File::from(master), slave, path)
    }

    /// An RTU device of unit 7 on the master side of the PTY, answering from `bank`.
    /// `garble`: how many answers get a wrong checksum first.
    fn device(mut master: File, bank: Arc<MemoryBank>, mut garble: u32) {
        std::thread::spawn(move || {
            let mut frame: Vec<u8> = Vec::new();
            let mut buf = [0u8; 256];
            loop {
                let Ok(n) = master.read(&mut buf) else { return };
                if n == 0 {
                    return;
                }
                frame.extend_from_slice(&buf[..n]);
                let Some(pdu_len) = frame.get(1..).and_then(request_pdu_len) else {
                    continue;
                };
                if frame.len() < pdu_len + 3 {
                    continue;
                }
                let whole: Vec<u8> = frame.drain(..pdu_len + 3).collect();
                let Some((unit, pdu)) = rtu_unframe(&whole) else {
                    continue;
                };
                // A request for another unit is not answered.
                if unit != 7 {
                    continue;
                }
                let reply = match Request::decode(pdu) {
                    Ok(request) => match answer(bank.as_ref(), &request) {
                        Ok(response) => response.encode(&request),
                        Err(exception) => exception.encode(request.function()),
                    },
                    Err(exception) => exception.encode(pdu[0]),
                };
                let mut out = rtu_frame(unit, &reply);
                if garble > 0 {
                    garble -= 1;
                    let last = out.len() - 1;
                    out[last] ^= 0xFF;
                }
                if master.write_all(&out).is_err() {
                    return;
                }
            }
        });
    }

    async fn open(path: &str, unit: u8) -> OpenLink {
        SystemLinks::new()
            .open(&LinkConfig::ModbusRtu {
                port: path.to_string(),
                baud: 19_200,
                parity: Parity::None,
                unit,
            })
            .await
            .unwrap_or_else(|e| panic!("open {path}: {e:?}"))
    }

    #[tokio::test]
    async fn rtu_frames_reach_the_device_and_come_back() {
        let (master, _slave, path) = pty();
        let bank = Arc::new(MemoryBank::new(64));
        bank.set_input(2, 0x1234);
        bank.set_discrete(0, true);
        device(master, bank.clone(), 0);
        let mut link = open(&path, 7).await;
        assert!(
            link.description.contains("8N1 unit 7"),
            "{}",
            link.description
        );
        say(&mut link, "DEF Door discrete 0 bit", &["Ok"]).await;
        say(&mut link, "DEF Raw input 2 u16", &["Ok"]).await;
        say(&mut link, "DEF Lamp coil 4 bit", &["Ok"]).await;
        say(&mut link, "DEF Setpoint holding 8 i32", &["Ok"]).await;
        say(
            &mut link,
            "POLL 30",
            &["Lamp=0", "Door=1", "Setpoint=0", "Raw=4660", "Ok"],
        )
        .await;
        say(&mut link, "Lamp=1", &["Lamp=1", "Ok"]).await;
        assert!(bank.coil(4));
        say(&mut link, "Setpoint=-5", &["Setpoint=-5", "Ok"]).await;
        assert_eq!((bank.holding(8), bank.holding(9)), (0xFFFF, 0xFFFB));
        bank.set_discrete(0, false);
        assert_eq!(expect_line(&mut link).await, "Door=0");
        link.tx.close().await;
        assert_eq!(expect_closed(&mut link).await, None);
    }

    #[tokio::test]
    async fn a_wrong_checksum_is_a_refused_line_not_a_lost_link() {
        let (master, _slave, path) = pty();
        let bank = Arc::new(MemoryBank::new(64));
        device(master, bank, 1);
        let mut link = open(&path, 7).await;
        say(&mut link, "DEF Lamp coil 4 bit", &["Ok"]).await;
        say(
            &mut link,
            "Lamp=1",
            &["Error: writing Lamp: the device sent an answer with a wrong checksum"],
        )
        .await;
        say(&mut link, "Lamp=1", &["Lamp=1", "Ok"]).await;
    }

    #[tokio::test]
    async fn a_silent_unit_is_reported_and_then_given_up() {
        let (master, _slave, path) = pty();
        device(master, Arc::new(MemoryBank::new(64)), 0);
        // Nobody is unit 9 on this line.
        let mut link = open(&path, 9).await;
        say(&mut link, "DEF Lamp coil 4 bit", &["Ok"]).await;
        link.tx.send_line("POLL 20").await.unwrap();
        let refusal = expect_line(&mut link).await;
        assert!(
            refusal.starts_with("Error: reading coil 4: the device did not answer"),
            "{refusal}"
        );
    }
}
