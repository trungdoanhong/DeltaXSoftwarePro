//! Serial line link: 8 data bits, no parity, 1 stop bit, no flow control.
//!
//! The `serialport` crate is blocking, so every open port has two OS threads:
//! - the **reader** polls the port with a short timeout (so that it notices a close request
//!   quickly), splits the bytes into lines and is the only one that sends [`LinkEvent`]s —
//!   which is what makes `Closed` the last event, exactly once;
//! - the **writer** takes queued lines one at a time and writes them through a second handle
//!   of the same port, so a write never waits for a read.
//!
//! The reader also owns the teardown: on a close request, an unplugged device or a failed
//! write it drops both handles (the OS port is free again) and only then reports `Closed`.
//! DTR and RTS are left exactly as the OS sets them when the port is opened.

use crate::framing::{encode_line, LineSplitter};
use async_trait::async_trait;
use deltax_contract::{now_ms, Error, ErrorCode, LineSink, LinkEvent, OpenLink, Result};
use parking_lot::Mutex;
use serialport::SerialPort;
use std::io::ErrorKind as IoKind;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, oneshot, watch};

/// Read/write poll timeout: how long the threads take to notice a close request.
const IO_TIMEOUT: Duration = Duration::from_millis(20);
const READ_BUF: usize = 4096;
/// Lines waiting for the owner of the link. When it is full the reader stops reading and
/// the data waits in the OS buffer.
const EVENT_QUEUE: usize = 1024;
/// Lines waiting for the writer thread.
const WRITE_QUEUE: usize = 64;
/// How often the reader retries while the owner of the link is not taking lines.
const BACKPRESSURE_POLL: Duration = Duration::from_millis(2);
/// A write that makes no progress for this long means the device stopped reading.
const WRITE_STALL_LIMIT: Duration = Duration::from_secs(5);
/// Upper bound for `close()` to wait for the port to be released.
const CLOSE_WAIT: Duration = Duration::from_secs(2);
/// Upper bound for the OS to open a port. USB ports open in milliseconds; a Bluetooth port
/// whose device is away can block for a long time.
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

/// One queued line and where to report the outcome.
struct Write {
    data: Vec<u8>,
    reply: oneshot::Sender<Result<()>>,
}

/// State shared by the sink and the two threads.
struct Shared {
    /// OS port name, for messages.
    port: String,
    /// `close()` was called or the sink was dropped.
    stop: AtomicBool,
    /// The reader is tearing the link down (closed or lost).
    down: AtomicBool,
    /// Write handle; `None` once the link is closed or lost.
    writer: Mutex<Option<Box<dyn SerialPort>>>,
    /// Queue to the writer thread; `None` once the link is closed or lost.
    queue: Mutex<Option<mpsc::Sender<Write>>>,
    /// A write failed because the device is gone; the reader reports it as the close reason.
    failure: Mutex<Option<Error>>,
    /// Why the link dropped, once it did (`None` while open and after a requested close).
    lost_because: Mutex<Option<Error>>,
}

impl Shared {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn closing(&self) -> bool {
        self.stopped() || self.down.load(Ordering::Acquire)
    }

    /// The error for anything attempted on a link that is closed or lost.
    fn closed(&self) -> Error {
        match &*self.lost_because.lock() {
            Some(reason) => reason.clone(),
            None => Error::new(ErrorCode::Disconnected, format!("{} is closed", self.port)),
        }
    }

    fn lost(&self, detail: impl std::fmt::Display) -> Error {
        Error::new(
            ErrorCode::Disconnected,
            format!("{} was disconnected ({detail})", self.port),
        )
    }

    /// Writes one line through the write handle. A failure here means the device is gone
    /// (or no longer reads): it is remembered for the reader, which then drops the link.
    fn write(&self, data: &[u8]) -> Result<()> {
        let mut writer = self.writer.lock();
        let Some(port) = writer.as_mut() else {
            return Err(self.closed());
        };
        let result = write_all(port.as_mut(), data, self);
        if let Err(e) = &result {
            if !self.closing() {
                tracing::warn!(port = %self.port, "serial write failed: {}", e.message);
                self.failure.lock().get_or_insert_with(|| e.clone());
            }
        }
        result
    }
}

struct SerialSink {
    shared: Arc<Shared>,
    /// Becomes `true` when the reader has released the OS port.
    released: watch::Receiver<bool>,
}

#[async_trait]
impl LineSink for SerialSink {
    async fn send_line(&self, line: &str) -> Result<()> {
        self.write(encode_line(line)).await
    }

    async fn send_bytes(&self, bytes: &[u8]) -> Result<()> {
        self.write(bytes.to_vec()).await
    }

    async fn close(&self) {
        self.close_port().await
    }
}

impl SerialSink {
    /// Queue `data` for the writer thread and wait until it is written.
    async fn write(&self, data: Vec<u8>) -> Result<()> {
        let queue = self
            .shared
            .queue
            .lock()
            .clone()
            .ok_or_else(|| self.shared.closed())?;
        let (reply, outcome) = oneshot::channel();
        queue
            .send(Write { data, reply })
            .await
            .map_err(|_| self.shared.closed())?;
        // Not holding a sender while waiting lets the writer thread end when the link closes.
        drop(queue);
        outcome.await.map_err(|_| self.shared.closed())?
    }

    async fn close_port(&self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.queue.lock().take();
        let mut released = self.released.clone();
        let wait = async {
            let _ = released.wait_for(|released| *released).await;
        };
        if tokio::time::timeout(CLOSE_WAIT, wait).await.is_err() {
            tracing::warn!(port = %self.shared.port, "serial port was not released in time");
        }
    }
}

impl Drop for SerialSink {
    /// A link nobody can close any more must not keep the OS port.
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.queue.lock().take();
    }
}

/// Opens `port` at `baud`, 8N1, no flow control.
pub(crate) async fn open(port: &str, baud: u32) -> Result<OpenLink> {
    let name = port.to_string();
    if name.trim().is_empty() {
        return Err(Error::invalid("the serial port name is empty"));
    }
    if baud == 0 {
        return Err(Error::invalid(format!(
            "the baud rate of {name} must be greater than 0"
        )));
    }

    // Opening talks to the driver, so it runs off the async runtime.
    let opening = {
        let name = name.clone();
        tokio::task::spawn_blocking(move || open_port(&name, baud))
    };
    let (reader, writer) = match tokio::time::timeout(OPEN_TIMEOUT, opening).await {
        Ok(Ok(opened)) => opened?,
        Ok(Err(e)) => {
            return Err(Error::internal(format!(
                "opening {name} failed unexpectedly: {e}"
            )))
        }
        // A blocked open cannot be cancelled. Should it still succeed later, its handles are
        // dropped with the abandoned task and the port is closed again at once.
        Err(_) => {
            return Err(Error::timeout(format!(
                "{name} did not open within {} s",
                OPEN_TIMEOUT.as_secs()
            )))
        }
    };
    tracing::info!(port = %name, baud, "serial port opened");

    let (events, rx) = mpsc::channel(EVENT_QUEUE);
    let (queue, queued) = mpsc::channel(WRITE_QUEUE);
    let (release, released) = watch::channel(false);
    let shared = Arc::new(Shared {
        port: name.clone(),
        stop: AtomicBool::new(false),
        down: AtomicBool::new(false),
        writer: Mutex::new(Some(writer)),
        queue: Mutex::new(Some(queue)),
        failure: Mutex::new(None),
        lost_because: Mutex::new(None),
    });

    let thread_error = |e: std::io::Error| {
        Error::internal(format!("cannot start a thread for serial port {name}: {e}"))
    };
    {
        let shared = shared.clone();
        std::thread::Builder::new()
            .name(format!("deltax-serial-tx {name}"))
            .spawn(move || writer_loop(shared, queued))
            .map_err(thread_error)?;
    }
    {
        let reader_shared = shared.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("deltax-serial-rx {name}"))
            .spawn(move || reader_loop(reader_shared, reader, events, release));
        if let Err(e) = spawned {
            // Ends the writer thread that is already running and frees the port.
            shared.queue.lock().take();
            shared.writer.lock().take();
            return Err(thread_error(e));
        }
    }

    Ok(OpenLink {
        tx: Arc::new(SerialSink { shared, released }),
        rx,
        description: format!("{name} @{baud}"),
        simulated: None,
    })
}

// ───────────────────────────── opening ─────────────────────────────

/// Opens the port: 8 data bits, one stop bit, no flow control. Reads give up after
/// `timeout`. Also used by the Modbus RTU link.
pub(crate) fn open_raw(
    name: &str,
    baud: u32,
    parity: serialport::Parity,
    timeout: Duration,
) -> Result<Box<dyn SerialPort>> {
    // DTR is not requested either way: the port keeps what the OS does on open.
    let builder = serialport::new(name, baud)
        .data_bits(serialport::DataBits::Eight)
        .parity(parity)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(timeout);

    match builder.clone().open() {
        Ok(port) => Ok(port),
        // Pseudo terminals (virtual ports, socat, the simulator) reject the macOS baud rate
        // ioctl. A baud rate means nothing to them, so open without setting it.
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        Err(e) if rejects_baud_ioctl(&e) => {
            tracing::debug!(port = %name, "virtual port: opening without a baud rate");
            builder
                .baud_rate(0)
                .open()
                .map_err(|e| open_error(&e, name))
        }
        Err(e) => Err(open_error(&e, name)),
    }
}

/// Opens the port and a second handle for writing.
fn open_port(name: &str, baud: u32) -> Result<(Box<dyn SerialPort>, Box<dyn SerialPort>)> {
    let reader = open_raw(name, baud, serialport::Parity::None, IO_TIMEOUT)?;
    let writer = reader.try_clone().map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot open {name}: no second handle for writing ({e})"),
        )
    })?;
    Ok((reader, writer))
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn rejects_baud_ioctl(e: &serialport::Error) -> bool {
    // ENOTTY, worded differently by libc versions.
    let text = e.to_string().to_lowercase();
    text.contains("typewriter") || text.contains("inappropriate ioctl")
}

/// Turns a `serialport` open failure into an app error that names the port.
fn open_error(e: &serialport::Error, port: &str) -> Error {
    let detail = e.to_string();
    let code = classify_open_error(&e.kind(), &detail, || is_listed(port));
    let message = match code {
        ErrorCode::PortBusy => format!("{port} is in use by another program ({detail})"),
        ErrorCode::NotFound => format!("serial port {port} was not found ({detail})"),
        ErrorCode::PermissionDenied => format!("no permission to open {port} ({detail})"),
        ErrorCode::InvalidArgument => {
            format!("{port} cannot be opened with these settings ({detail})")
        }
        _ => format!("cannot open {port}: {detail}"),
    };
    Error::new(code, message)
}

/// `serialport` reports "in use" inconsistently: as `NoDevice` with "Device or resource
/// busy" (TIOCEXCL) or "Unable to acquire exclusive lock" (flock) on Unix, and as
/// `NoDevice` with "Access is denied." on Windows — the same kind it uses for a missing
/// port. The OS text decides; `is_listed` settles what the text does not (a localized
/// Windows message): a port that the OS still lists exists, so somebody else holds it.
fn classify_open_error(
    kind: &serialport::ErrorKind,
    detail: &str,
    is_listed: impl FnOnce() -> bool,
) -> ErrorCode {
    use serialport::ErrorKind as Kind;
    let text = detail.to_lowercase();
    let has = |needle: &str| text.contains(needle);

    if has("busy")
        || has("in use")
        || has("used by another")
        || (has("lock") && has("acquire"))
        || has("access is denied")
    {
        return ErrorCode::PortBusy;
    }
    if matches!(kind, Kind::Io(IoKind::PermissionDenied))
        || has("permission denied")
        || has("not permitted")
    {
        return ErrorCode::PermissionDenied;
    }
    if matches!(kind, Kind::Io(IoKind::NotFound))
        || has("no such")
        || has("cannot find")
        || has("not found")
        || has("not configured")
    {
        return ErrorCode::NotFound;
    }
    match kind {
        Kind::NoDevice => {
            if is_listed() {
                ErrorCode::PortBusy
            } else {
                ErrorCode::NotFound
            }
        }
        Kind::InvalidInput => ErrorCode::InvalidArgument,
        Kind::Io(IoKind::TimedOut) => ErrorCode::Timeout,
        _ => ErrorCode::Io,
    }
}

/// Whether the OS currently lists `port` (enumeration only, nothing is opened).
fn is_listed(port: &str) -> bool {
    let wanted = port.trim_start_matches(r"\\.\");
    serialport::available_ports()
        .map(|ports| {
            ports
                .iter()
                .any(|p| p.port_name.eq_ignore_ascii_case(wanted))
        })
        .unwrap_or(false)
}

// ───────────────────────────── writer thread ─────────────────────────────

fn writer_loop(shared: Arc<Shared>, mut queue: mpsc::Receiver<Write>) {
    // Ends when every sender is gone: the sink and the reader both drop theirs on close.
    while let Some(Write { data, reply }) = queue.blocking_recv() {
        let _ = reply.send(shared.write(&data));
    }
}

/// Writes everything, retrying on poll timeouts.
fn write_all(port: &mut dyn SerialPort, data: &[u8], shared: &Shared) -> Result<()> {
    let mut sent = 0;
    let mut last_progress = Instant::now();
    while sent < data.len() {
        if shared.closing() {
            return Err(shared.closed());
        }
        match port.write(&data[sent..]) {
            Ok(0) => std::thread::sleep(Duration::from_millis(1)),
            Ok(n) => {
                sent += n;
                last_progress = Instant::now();
                continue;
            }
            Err(e)
                if matches!(
                    e.kind(),
                    IoKind::TimedOut | IoKind::WouldBlock | IoKind::Interrupted
                ) => {}
            Err(e) => return Err(shared.lost(format_args!("write failed: {e}"))),
        }
        if last_progress.elapsed() > WRITE_STALL_LIMIT {
            return Err(shared.lost(format_args!(
                "the device accepted no data for {} s",
                WRITE_STALL_LIMIT.as_secs()
            )));
        }
    }
    Ok(())
}

// ───────────────────────────── reader thread ─────────────────────────────

fn reader_loop(
    shared: Arc<Shared>,
    mut port: Box<dyn SerialPort>,
    events: mpsc::Sender<LinkEvent>,
    release: watch::Sender<bool>,
) {
    let seen = read_until_closed(&shared, port.as_mut(), &events);
    // A requested close wins over a failure seen at the same moment.
    let reason = if shared.stopped() { None } else { seen };
    match &reason {
        Some(e) => tracing::warn!(port = %shared.port, "serial link lost: {}", e.message),
        None => tracing::info!(port = %shared.port, "serial port closed"),
    }

    // Free the OS port first, so that whoever hears about the close can reopen it at once.
    shared.lost_because.lock().clone_from(&reason);
    shared.down.store(true, Ordering::Release);
    shared.queue.lock().take();
    drop(port);
    // A write in progress gives up within one poll timeout once `down` is set.
    drop(shared.writer.lock().take());
    release.send_replace(true);

    // Waits for room in the queue; returns at once when nobody listens any more.
    let _ = events.blocking_send(LinkEvent::Closed { reason });
}

/// Reads lines until the link ends. `None`: close requested (or nobody listens),
/// `Some`: the device is gone.
fn read_until_closed(
    shared: &Shared,
    port: &mut dyn SerialPort,
    events: &mpsc::Sender<LinkEvent>,
) -> Option<Error> {
    let mut splitter = LineSplitter::new();
    let mut buf = [0u8; READ_BUF];
    let mut lines = Vec::new();
    loop {
        if shared.stopped() || events.is_closed() {
            return None;
        }
        if let Some(e) = shared.failure.lock().take() {
            return Some(e);
        }
        match port.read(&mut buf) {
            // POSIX: a readable descriptor that returns no bytes is a hang-up.
            Ok(0) if cfg!(unix) => return Some(shared.lost("the device hung up")),
            Ok(0) => {}
            Ok(n) => {
                let at = now_ms();
                splitter.push(&buf[..n], |text| lines.push(text));
                for text in lines.drain(..) {
                    if !deliver(shared, events, LinkEvent::Line { text, at }) {
                        return None;
                    }
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    IoKind::TimedOut | IoKind::WouldBlock | IoKind::Interrupted
                ) =>
            {
                // Nothing came for a whole read timeout: a line that ends with `\r` alone
                // (a barcode reader) is complete.
                if e.kind() == IoKind::TimedOut && splitter.ends_with_cr() {
                    let at = now_ms();
                    splitter.idle(|text| lines.push(text));
                    for text in lines.drain(..) {
                        if !deliver(shared, events, LinkEvent::Line { text, at }) {
                            return None;
                        }
                    }
                }
            }
            Err(e) => return Some(shared.lost(e)),
        }
    }
}

/// Queues an event for the owner of the link, waiting while the queue is full. Returns
/// `false` when the link is being closed or nobody listens any more.
fn deliver(shared: &Shared, events: &mpsc::Sender<LinkEvent>, mut event: LinkEvent) -> bool {
    loop {
        match events.try_send(event) {
            Ok(()) => return true,
            Err(TrySendError::Closed(_)) => return false,
            Err(TrySendError::Full(back)) => {
                if shared.stopped() {
                    return false;
                }
                event = back;
                std::thread::sleep(BACKPRESSURE_POLL);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serialport::ErrorKind as Kind;

    fn code(kind: Kind, detail: &str, listed: bool) -> ErrorCode {
        classify_open_error(&kind, detail, || listed)
    }

    /// The UI recognises a port that is not plugged in by this wording (`portMissing` in
    /// `src/components/format.ts`): keep them in step.
    #[test]
    fn a_missing_port_is_named_in_the_message() {
        let e = serialport::Error::new(Kind::Io(IoKind::NotFound), "No such file or directory");
        let error = open_error(&e, "/dev/cu.usbserial-1140");
        assert_eq!(error.code, ErrorCode::NotFound);
        assert!(
            error
                .message
                .starts_with("serial port /dev/cu.usbserial-1140 was not found"),
            "{}",
            error.message
        );
    }

    #[test]
    fn port_in_use_is_port_busy() {
        // Unix: TIOCEXCL held by another program, then the flock variant.
        assert_eq!(
            code(Kind::NoDevice, "Device or resource busy", false),
            ErrorCode::PortBusy
        );
        assert_eq!(
            code(Kind::NoDevice, "Resource busy", false),
            ErrorCode::PortBusy
        );
        assert_eq!(
            code(
                Kind::NoDevice,
                "Unable to acquire exclusive lock on serial port",
                false
            ),
            ErrorCode::PortBusy
        );
        // Windows.
        assert_eq!(
            code(Kind::NoDevice, "Access is denied.", false),
            ErrorCode::PortBusy
        );
        assert_eq!(
            code(
                Kind::Io(IoKind::Other),
                "The process cannot access the file because it is being used by another process.",
                false
            ),
            ErrorCode::PortBusy
        );
        // A localized Windows message: the port is still listed, so it is held by someone.
        assert_eq!(
            code(Kind::NoDevice, "Truy cập bị từ chối.", true),
            ErrorCode::PortBusy
        );
    }

    #[test]
    fn missing_port_is_not_found() {
        assert_eq!(
            code(
                Kind::Io(IoKind::NotFound),
                "No such file or directory",
                true
            ),
            ErrorCode::NotFound
        );
        assert_eq!(
            code(
                Kind::NoDevice,
                "The system cannot find the file specified.",
                false
            ),
            ErrorCode::NotFound
        );
        assert_eq!(
            code(Kind::Unknown, "Device not configured", false),
            ErrorCode::NotFound
        );
        assert_eq!(
            code(Kind::NoDevice, "Không tìm thấy tệp.", false),
            ErrorCode::NotFound
        );
    }

    #[test]
    fn permissions_and_the_rest() {
        assert_eq!(
            code(
                Kind::Io(IoKind::PermissionDenied),
                "Permission denied",
                true
            ),
            ErrorCode::PermissionDenied
        );
        assert_eq!(
            code(Kind::Unknown, "Operation not permitted", true),
            ErrorCode::PermissionDenied
        );
        assert_eq!(
            code(Kind::InvalidInput, "Invalid argument", true),
            ErrorCode::InvalidArgument
        );
        assert_eq!(
            code(Kind::Unknown, "Settings did not apply correctly", true),
            ErrorCode::Io
        );
    }

    #[test]
    fn open_errors_name_the_port() {
        let e = serialport::Error::new(Kind::NoDevice, "Device or resource busy");
        let err = open_error(&e, "/dev/ttyUSB0");
        assert_eq!(err.code, ErrorCode::PortBusy);
        assert!(err.message.contains("/dev/ttyUSB0"), "{}", err.message);
        assert!(err.message.contains("in use"), "{}", err.message);
    }

    /// A name that cannot exist: nothing real is opened.
    #[tokio::test]
    async fn missing_port_and_bad_arguments() {
        let missing = if cfg!(windows) {
            "COM254"
        } else {
            "/dev/deltax-link-test-no-such-port"
        };
        let err = open(missing, 115_200).await.err().expect("must not open");
        assert_eq!(err.code, ErrorCode::NotFound, "{}", err.message);
        assert!(err.message.contains(missing), "{}", err.message);

        let err = open("", 115_200).await.err().expect("empty name");
        assert_eq!(err.code, ErrorCode::InvalidArgument);
        let err = open(missing, 0).await.err().expect("zero baud");
        assert_eq!(err.code, ErrorCode::InvalidArgument);
    }
}
