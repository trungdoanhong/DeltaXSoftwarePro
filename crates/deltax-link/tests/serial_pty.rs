//! Serial links on pseudo-terminal pairs (Unix only): the link opens the PTY slave like a
//! serial port, the test plays the device on the master. No real serial port is touched.
#![cfg(unix)]

mod common;

use common::*;
use deltax_contract::{now_ms, ErrorCode, LinkConfig, LinkEvent, LinkOpener, OpenLink};
use deltax_link::SystemLinks;
use std::ffi::CStr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::time::{Duration, Instant};

/// A PTY pair. The master is the device; the slave path is the "serial port".
struct Pty {
    master: Option<OwnedFd>,
    /// Kept open like a device that stays plugged in, so the port survives a link closing.
    _slave: OwnedFd,
    path: String,
}

impl Pty {
    fn open() -> Pty {
        let mut master: libc::c_int = -1;
        let mut slave: libc::c_int = -1;
        // SAFETY: openpty writes two descriptors; name, termios and window size may be null.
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

        // ttyname_r, never ttyname: ttyname returns a static buffer (glibc), so tests creating
        // PTYs on several threads could get each other's path.
        //
        // On macOS ttyname_r itself fails now and then with ERANGE while other threads create
        // or close PTYs (its device-name lookup races with them; measured: thousands of
        // failures in 24 000 calls on 8 threads, none left after one retry). So: retry.
        let mut buf = [0 as libc::c_char; 256];
        let mut tries = 0;
        loop {
            // SAFETY: the buffer is valid for its length.
            let rc = unsafe { libc::ttyname_r(slave.as_raw_fd(), buf.as_mut_ptr(), buf.len()) };
            if rc == 0 {
                break;
            }
            tries += 1;
            assert!(tries < 200, "ttyname_r keeps failing: error {rc}");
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
        // The device side never blocks: a test that floods the port must be able to give up.
        // SAFETY: plain fcntl calls on a valid descriptor.
        unsafe {
            let flags = libc::fcntl(master.as_raw_fd(), libc::F_GETFL);
            assert!(flags >= 0);
            assert_eq!(
                libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK),
                0
            );
        }

        Pty {
            master: Some(master),
            _slave: slave,
            path,
        }
    }

    fn config(&self) -> LinkConfig {
        LinkConfig::Serial {
            port: self.path.clone(),
            baud: 115_200,
        }
    }

    async fn open_link(&self) -> OpenLink {
        SystemLinks::new()
            .open(&self.config())
            .await
            .unwrap_or_else(|e| panic!("open {}: {e:?}", self.path))
    }

    fn master(&self) -> RawFd {
        self.master
            .as_ref()
            .expect("the device is unplugged")
            .as_raw_fd()
    }

    /// The device sends bytes.
    async fn device_writes(&self, data: &[u8]) {
        let (fd, data) = (self.master(), data.to_vec());
        let written = tokio::task::spawn_blocking(move || fd_write(fd, &data, WAIT))
            .await
            .unwrap();
        assert!(written, "the device could not send its data");
    }

    /// The device receives exactly `n` bytes.
    async fn device_reads(&self, n: usize) -> Vec<u8> {
        let fd = self.master();
        let data = tokio::task::spawn_blocking(move || fd_read(fd, n, WAIT))
            .await
            .unwrap();
        assert_eq!(data.len(), n, "the device got only {data:?}");
        data
    }

    /// The device disappears, as when the cable is pulled.
    fn unplug(&mut self) {
        self.master = None;
    }
}

/// Writes all of `data` before `limit` runs out; `false` when it could not.
fn fd_write(fd: RawFd, mut data: &[u8], limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while !data.is_empty() {
        if !fd_wait(fd, libc::POLLOUT, deadline) {
            return false;
        }
        // SAFETY: a valid descriptor and buffer.
        let n = unsafe { libc::write(fd, data.as_ptr().cast(), data.len()) };
        if n < 0 {
            let e = std::io::Error::last_os_error();
            if matches!(
                e.kind(),
                std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
            ) {
                continue;
            }
            return false;
        }
        data = &data[n as usize..];
    }
    true
}

/// Reads up to `want` bytes; returns early with what it has when `limit` runs out.
fn fd_read(fd: RawFd, want: usize, limit: Duration) -> Vec<u8> {
    let deadline = Instant::now() + limit;
    let mut out = Vec::with_capacity(want);
    let mut buf = [0u8; 4096];
    while out.len() < want && fd_wait(fd, libc::POLLIN, deadline) {
        let room = (want - out.len()).min(buf.len());
        // SAFETY: a valid descriptor and a buffer of at least `room` bytes.
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), room) };
        if n <= 0 {
            // Hang-up: nobody has the port open right now. More may come after a reopen.
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        out.extend_from_slice(&buf[..n as usize]);
    }
    out
}

/// Waits until `fd` is ready for `events`; `false` when `deadline` passed first.
fn fd_wait(fd: RawFd, events: libc::c_short, deadline: Instant) -> bool {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        let mut poll = libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        // SAFETY: one valid pollfd.
        let rc = unsafe { libc::poll(&mut poll, 1, left.as_millis().min(100) as libc::c_int) };
        if rc > 0 {
            return true;
        }
    }
}

// The link must work on a single-threaded runtime as well as on a multi-threaded one, so the
// tests use both flavors.
#[tokio::test]
async fn round_trip() {
    let pty = Pty::open();
    let mut link = pty.open_link().await;
    assert_eq!(link.description, format!("{} @115200", pty.path));

    link.tx.send_line("IsDelta").await.unwrap();
    assert_eq!(pty.device_reads(8).await, b"IsDelta\n");

    let before = now_ms();
    pty.device_writes(b"YesDelta\r\n").await;
    match next_event(&mut link).await {
        Some(LinkEvent::Line { text, at }) => {
            assert_eq!(text, "YesDelta");
            assert!(at >= before && at <= now_ms(), "timestamp {at}");
        }
        other => panic!("expected a line, got {other:?}"),
    }

    // Framing is the same as on TCP: CRLF, empty lines, a line split over several reads.
    pty.device_writes(b"Ok\r\n\r\n\nX:1").await;
    expect_lines(&mut link, &["Ok"]).await;
    pty.device_writes(b"0.5 Y:2\r").await;
    tokio::time::sleep(Duration::from_millis(30)).await;
    pty.device_writes(b"\nDone\n").await;
    expect_lines(&mut link, &["X:10.5 Y:2", "Done"]).await;

    // The link adds only `\n`.
    link.tx.send_line("M360 E0\r").await.unwrap();
    assert_eq!(pty.device_reads(9).await, b"M360 E0\r\n");

    close_quickly(&link).await;
    assert_eq!(expect_closed(&mut link).await, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lines_keep_their_order_in_both_directions() {
    let pty = Pty::open();
    let mut link = pty.open_link().await;

    // Device → host, more than one read's worth.
    let to_host: String = (0..400).map(|i| format!("pos {i}\r\n")).collect();
    let (fd, bytes) = (pty.master(), to_host.into_bytes());
    let device = tokio::task::spawn_blocking(move || fd_write(fd, &bytes, WAIT));
    for i in 0..400 {
        assert_eq!(expect_line(&mut link).await, format!("pos {i}"));
    }
    assert!(device.await.unwrap());

    // Host → device.
    let expected: String = (0..400).map(|i| format!("G1 X{i}\n")).collect();
    let (fd, n) = (pty.master(), expected.len());
    let device = tokio::task::spawn_blocking(move || fd_read(fd, n, WAIT));
    for i in 0..400 {
        link.tx.send_line(&format!("G1 X{i}")).await.unwrap();
    }
    assert_eq!(String::from_utf8(device.await.unwrap()).unwrap(), expected);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn device_side_close_reports_disconnected_as_the_last_event() {
    let mut pty = Pty::open();
    let mut link = pty.open_link().await;
    pty.device_writes(b"Ok\n").await;
    expect_lines(&mut link, &["Ok"]).await;

    pty.unplug();
    // A send that races with the unplug may still be accepted by the OS or fail, but it
    // must return.
    let _ = tokio::time::timeout(WAIT, link.tx.send_line("G28"))
        .await
        .expect("send_line must not hang on an unplugged device");
    let reason = expect_disconnected(&mut link).await;
    assert!(reason.message.contains(&pty.path), "{}", reason.message);

    // From now on sending fails, with the reason of the drop.
    let err = link.tx.send_line("G28").await.unwrap_err();
    assert_eq!(err, reason);
    // Closing a link that already dropped changes nothing.
    close_quickly(&link).await;
    assert_eq!(next_event(&mut link).await, None);
}

#[tokio::test]
async fn reopen_right_after_close() {
    let pty = Pty::open();
    for round in 0..4 {
        let mut link = pty.open_link().await;
        let line = format!("round {round}");
        link.tx.send_line(&line).await.unwrap();
        assert_eq!(
            pty.device_reads(line.len() + 1).await,
            format!("{line}\n").as_bytes()
        );
        pty.device_writes(b"Ok\n").await;
        expect_lines(&mut link, &["Ok"]).await;

        // The OS port is free as soon as `close` returns: the next round opens it at once.
        close_quickly(&link).await;
        expect_send_refused(&link).await;
        close_quickly(&link).await;
        assert_eq!(expect_closed(&mut link).await, None);
        expect_send_refused(&link).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_port_that_is_open_is_busy() {
    let pty = Pty::open();
    let mut first = pty.open_link().await;

    let err = SystemLinks::new()
        .open(&pty.config())
        .await
        .err()
        .expect("the port is already open");
    // Exclusive access (TIOCEXCL + flock) is what the serial driver uses on these systems.
    if cfg!(any(target_os = "macos", target_os = "linux")) {
        assert_eq!(err.code, ErrorCode::PortBusy, "{err:?}");
    }
    assert!(err.message.contains(&pty.path), "{}", err.message);

    // The failed attempt did not disturb the open link.
    pty.device_writes(b"Ok\n").await;
    expect_lines(&mut first, &["Ok"]).await;
    first.tx.send_line("G28").await.unwrap();
    assert_eq!(pty.device_reads(4).await, b"G28\n");

    close_quickly(&first).await;
    let second = pty.open_link().await;
    close_quickly(&second).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn close_returns_while_the_owner_is_not_reading() {
    let pty = Pty::open();
    let mut link = pty.open_link().await;

    // More lines than the link queues; nobody takes them, so the device ends up blocked.
    let flood: String = (0..3000).map(|i| format!("line {i:04}\n")).collect();
    let (fd, bytes) = (pty.master(), flood.into_bytes());
    let device =
        tokio::task::spawn_blocking(move || fd_write(fd, &bytes, Duration::from_millis(700)));
    tokio::time::sleep(Duration::from_millis(400)).await;

    close_quickly(&link).await;
    // The port is free although the old link still has undelivered lines.
    let again = pty.open_link().await;
    close_quickly(&again).await;
    let _ = device.await.unwrap();

    // What was queued is still delivered in order, then `Closed`, then nothing.
    let mut count = 0usize;
    loop {
        match next_event(&mut link).await {
            Some(LinkEvent::Line { text, .. }) => {
                assert_eq!(text, format!("line {count:04}"));
                count += 1;
            }
            Some(LinkEvent::Closed { reason }) => {
                assert_eq!(reason, None);
                break;
            }
            None => panic!("the channel ended without Closed"),
        }
    }
    assert!(count >= 1024, "only {count} lines were queued");
    assert_eq!(next_event(&mut link).await, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_the_link_releases_the_port() {
    let pty = Pty::open();
    let link = pty.open_link().await;
    drop(link);

    // Nobody waited for the release, so it may take a moment.
    let deadline = Instant::now() + WAIT;
    let reopened = loop {
        match SystemLinks::new().open(&pty.config()).await {
            Ok(link) => break link,
            Err(e) if Instant::now() < deadline => {
                if cfg!(any(target_os = "macos", target_os = "linux")) {
                    assert_eq!(e.code, ErrorCode::PortBusy, "{e:?}");
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Err(e) => panic!("the port was never released: {e:?}"),
        }
    };

    // Dropping only the sink closes the link too: the owner is told.
    let OpenLink { tx, mut rx, .. } = reopened;
    drop(tx);
    let event = tokio::time::timeout(WAIT, rx.recv()).await.unwrap();
    assert_eq!(event, Some(LinkEvent::Closed { reason: None }));
}
