//! The `dxsim` binary: its command line, what it prints, and a round trip through the ports
//! it opens. Runs in real time against the real executable.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(20);

fn dxsim() -> Command {
    Command::new(env!("CARGO_BIN_EXE_dxsim"))
}

/// A running `dxsim` whose output is collected line by line. Killed when dropped.
struct Running {
    child: Child,
    stdout: mpsc::Receiver<String>,
    stderr: mpsc::Receiver<String>,
}

fn lines(stream: impl Read + Send + 'static) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

impl Running {
    fn start(args: &[&str]) -> Running {
        let mut child = dxsim()
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start dxsim");
        let stdout = lines(child.stdout.take().expect("stdout"));
        let stderr = lines(child.stderr.take().expect("stderr"));
        Running {
            child,
            stdout,
            stderr,
        }
    }

    fn stdout_line(&self) -> String {
        self.stdout
            .recv_timeout(PATIENCE)
            .expect("dxsim printed nothing on stdout")
    }

    /// Wait until a stderr line ends with `text`.
    fn logged(&self, text: &str) {
        loop {
            let line = self
                .stderr
                .recv_timeout(PATIENCE)
                .unwrap_or_else(|_| panic!("dxsim did not log {text:?}"));
            if line.ends_with(text) {
                return;
            }
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn list_prints_the_model_ids() {
    let output = dxsim().arg("--list").output().expect("run dxsim");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "delta-x-3\ndelta-x-2\ndelta-x-s-d400\ndelta-x-s-d600\ndelta-x-s-d800\nx-conveyor\nx-encoder\nslider-x\nelbot\n"
    );
    let help = dxsim().arg("--help").output().expect("run dxsim");
    assert!(help.status.success());
    let text = String::from_utf8(help.stdout).unwrap();
    for option in [
        "--model",
        "--tcp",
        "--pty",
        "--time-scale",
        "--homed",
        "--list",
    ] {
        assert!(text.contains(option), "help does not mention {option}");
    }
}

#[test]
fn bad_command_lines_fail_with_a_message() {
    let cases: [(&[&str], &str); 6] = [
        (&["--frobnicate"], "unknown argument --frobnicate"),
        (&["--model"], "--model needs a value"),
        (&[], "--model is required"),
        (&["--model", "delta-x-9"], "delta-x-9"),
        (&["--model", "delta-x-3", "--time-scale", "0"], "time_scale"),
        (&["--model", "slider-x", "--belt", "5"], "--belt"),
    ];
    for (args, message) in cases {
        let output = dxsim().args(args).output().expect("run dxsim");
        assert!(!output.status.success(), "{args:?} should fail");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(message), "{args:?}: {stderr}");
        assert!(output.stdout.is_empty(), "{args:?} printed on stdout");
    }
}

#[test]
fn serves_tcp_prints_the_address_and_logs_traffic() {
    let sim = Running::start(&[
        "--model",
        "delta-x-3",
        "--tcp",
        "127.0.0.1:0",
        "--time-scale",
        "50",
        "--homed",
    ]);
    let listening = sim.stdout_line();
    let addr = listening
        .strip_prefix("dxsim: delta-x-3 listening on tcp ")
        .unwrap_or_else(|| panic!("unexpected first line {listening:?}"))
        .to_string();
    assert_eq!(sim.stdout_line(), "dxsim: press Ctrl+C to stop");

    let mut stream = std::net::TcpStream::connect(&addr).expect("connect");
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    stream
        .write_all(b"IsDelta\nPosition\nG01 X0 Y0 Z-360\n")
        .unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut reply = |expected: &str| {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read");
        assert_eq!(line, format!("{expected}\r\n"));
    };
    reply("YesDelta");
    // `--homed`: no `G28` needed.
    reply("-0.26,0.82,-303.66");
    reply("Ok");

    // Traffic is logged on stderr.
    sim.logged("-> IsDelta");
    sim.logged("<- YesDelta");
    sim.logged("<- Ok");

    // Ctrl+C ends it cleanly.
    #[cfg(unix)]
    {
        let mut sim = sim;
        let pid = libc::pid_t::try_from(sim.child.id()).expect("pid");
        // SAFETY: sends a signal to the child process this test started.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGINT) }, 0);
        assert_eq!(sim.stdout_line(), "dxsim: stopped");
        let status = sim.child.wait().expect("wait");
        assert!(status.success(), "{status}");
    }
}

#[cfg(unix)]
#[test]
fn serves_a_pseudo_terminal() {
    use std::os::unix::fs::OpenOptionsExt;

    let sim = Running::start(&["--model", "x-encoder", "--pty", "--belt", "100"]);
    let listening = sim.stdout_line();
    let path = listening
        .strip_prefix("dxsim: x-encoder listening on pty ")
        .unwrap_or_else(|| panic!("unexpected first line {listening:?}"))
        .to_string();
    // Only the pseudo-terminal was asked for, so no TCP port is opened.
    assert_eq!(sim.stdout_line(), "dxsim: press Ctrl+C to stop");

    let mut port = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
        .open(&path)
        .unwrap_or_else(|e| panic!("cannot open {path}: {e}"));
    let mut ask = |command: &str| -> String {
        port.write_all(command.as_bytes()).expect("write");
        let deadline = std::time::Instant::now() + PATIENCE;
        let mut received = Vec::new();
        let mut buf = [0u8; 128];
        while !received.ends_with(b"\n") {
            assert!(
                std::time::Instant::now() < deadline,
                "no reply to {command:?}"
            );
            match port.read(&mut buf) {
                Ok(n) if n > 0 => received.extend_from_slice(&buf[..n]),
                _ => std::thread::sleep(Duration::from_millis(2)),
            }
        }
        String::from_utf8(received).expect("utf-8")
    };
    assert_eq!(ask("IsXEncoder\n"), "YesXEncoder\r\n");
    assert_eq!(ask("FirmwareVersion\n"), "FirmwareVersion:2.1.1\r\n");
    // `--belt 100`: the encoder counts although nothing was commanded.
    std::thread::sleep(Duration::from_millis(100));
    let position = ask("M317\n");
    let value: f64 = position
        .trim_end()
        .strip_prefix("P0:")
        .unwrap_or_else(|| panic!("unexpected reply {position:?}"))
        .parse()
        .expect("a number");
    assert!(value >= 10.0, "the belt has moved only {value} mm");
    sim.logged("-> M317");
}
