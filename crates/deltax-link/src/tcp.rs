//! TCP line link: connect with a timeout, `TCP_NODELAY`, a reader task and a writer task.
//!
//! The reader task is the only one that sends [`LinkEvent`]s and it owns the teardown, so
//! `Closed` is the last event, exactly once: on a close request, when the remote end closes
//! or when a read or write fails, it waits until both halves of the socket are dropped and
//! then reports.
//!
//! Lines are written by the writer task, not by the caller of `send_line`: a caller that
//! gives up waiting (a timeout around `send_line`) can therefore never leave half a line on
//! the wire. Once a line is queued it is written whole or the link is dropped.

use crate::framing::{encode_line, LineSplitter};
use async_trait::async_trait;
use deltax_contract::{now_ms, Error, ErrorCode, LineSink, LinkEvent, OpenLink, Result};
use std::io::ErrorKind as IoKind;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// A line that cannot be handed to the network stack for this long means the other end
/// stopped reading.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const READ_BUF: usize = 4096;
/// How long a line that ends with `\r` alone waits for a `\n` before it is delivered.
const CR_QUIET: Duration = Duration::from_millis(30);
/// Lines waiting for the owner of the link. When it is full the reader stops reading and
/// TCP flow control holds the sender back.
const EVENT_QUEUE: usize = 1024;
/// Lines waiting for the writer task.
const WRITE_QUEUE: usize = 64;
/// Upper bound for `close()` to wait for the socket to be released.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
enum State {
    Open,
    /// `close()` was called, the sink was dropped or nobody listens any more.
    Closing,
    /// The connection dropped.
    Failed(Error),
}

/// One queued line and where to report the outcome.
struct Write {
    data: Vec<u8>,
    reply: oneshot::Sender<Result<()>>,
}

struct Shared {
    /// `host:port`, for messages.
    target: String,
    state: watch::Sender<State>,
    /// Queue to the writer task, which stops taking lines when the link leaves `Open`.
    queue: mpsc::Sender<Write>,
}

impl Shared {
    fn is_open(&self) -> bool {
        matches!(&*self.state.borrow(), State::Open)
    }

    /// The error for anything attempted on a link that is closed or lost.
    fn closed(&self) -> Error {
        let message = match &*self.state.borrow() {
            State::Failed(e) => e.message.clone(),
            _ => format!("the connection to {} is closed", self.target),
        };
        Error::new(ErrorCode::Disconnected, message)
    }

    /// Leaves `Open` (the first reason wins) and wakes everyone waiting on the state.
    fn leave_open(&self, to: State) {
        self.state.send_if_modified(|state| {
            let open = matches!(state, State::Open);
            if open {
                *state = to;
            }
            open
        });
    }
}

struct TcpSink {
    shared: Arc<Shared>,
    /// Becomes `true` when the reader task has released the socket.
    released: watch::Receiver<bool>,
}

#[async_trait]
impl LineSink for TcpSink {
    async fn send_line(&self, line: &str) -> Result<()> {
        self.write(encode_line(line)).await
    }

    async fn send_bytes(&self, bytes: &[u8]) -> Result<()> {
        self.write(bytes.to_vec()).await
    }

    async fn close(&self) {
        self.close_socket().await
    }
}

impl TcpSink {
    /// Queue `data` for the writer task and wait until it is written.
    async fn write(&self, data: Vec<u8>) -> Result<()> {
        let shared = &self.shared;
        if !shared.is_open() {
            return Err(shared.closed());
        }
        let (reply, outcome) = oneshot::channel();
        // Both waits end with an error when the writer task stops (link closed or lost).
        shared
            .queue
            .send(Write { data, reply })
            .await
            .map_err(|_| shared.closed())?;
        outcome.await.map_err(|_| shared.closed())?
    }

    async fn close_socket(&self) {
        self.shared.leave_open(State::Closing);
        let mut released = self.released.clone();
        let wait = async {
            let _ = released.wait_for(|released| *released).await;
        };
        if tokio::time::timeout(CLOSE_WAIT, wait).await.is_err() {
            tracing::warn!(peer = %self.shared.target, "TCP socket was not released in time");
        }
    }
}

impl Drop for TcpSink {
    /// A link nobody can close any more must not keep the socket.
    fn drop(&mut self) {
        self.shared.leave_open(State::Closing);
    }
}

/// Resolves once the link is no longer open.
async fn left_open(state: &mut watch::Receiver<State>) {
    let _ = state.wait_for(|state| !matches!(state, State::Open)).await;
}

/// Connects to `host:port`.
pub(crate) async fn open(host: &str, port: u16) -> Result<OpenLink> {
    let host = host.trim();
    if host.is_empty() {
        return Err(Error::invalid("the host name or address is empty"));
    }
    if port == 0 {
        return Err(Error::invalid(format!(
            "the TCP port of {host} must be between 1 and 65535"
        )));
    }
    // A bare IPv6 address needs brackets to be readable next to the port.
    let target = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let address = host.trim_start_matches('[').trim_end_matches(']');

    let stream =
        match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((address, port))).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(e)) => return Err(connect_error(&e, &target)),
            Err(_) => {
                return Err(Error::timeout(format!(
                    "no answer from {target} within {} s",
                    CONNECT_TIMEOUT.as_secs()
                )))
            }
        };
    // Commands are short lines that must leave at once.
    if let Err(e) = stream.set_nodelay(true) {
        tracing::debug!(peer = %target, "cannot set TCP_NODELAY: {e}");
    }
    tracing::info!(peer = %target, "TCP link connected");

    let (reader, writer) = stream.into_split();
    let (events, rx) = mpsc::channel(EVENT_QUEUE);
    let (queue, queued) = mpsc::channel(WRITE_QUEUE);
    let (release, released) = watch::channel(false);
    let shared = Arc::new(Shared {
        target: target.clone(),
        state: watch::Sender::new(State::Open),
        queue,
    });
    let writing = tokio::spawn(writer_task(shared.clone(), writer, queued));
    tokio::spawn(reader_task(
        shared.clone(),
        reader,
        events,
        writing,
        release,
    ));

    Ok(OpenLink {
        tx: Arc::new(TcpSink { shared, released }),
        rx,
        description: target,
        simulated: None,
    })
}

/// Turns a connect failure into an app error that names the target.
fn connect_error(e: &std::io::Error, target: &str) -> Error {
    let text = e.to_string().to_lowercase();
    match e.kind() {
        IoKind::ConnectionRefused => Error::new(
            ErrorCode::NotFound,
            format!("nothing is listening at {target} (connection refused)"),
        ),
        IoKind::TimedOut => Error::timeout(format!("no answer from {target} ({e})")),
        IoKind::HostUnreachable
        | IoKind::NetworkUnreachable
        | IoKind::NetworkDown
        | IoKind::AddrNotAvailable => Error::new(
            ErrorCode::NotFound,
            format!("{target} cannot be reached from this computer ({e})"),
        ),
        IoKind::PermissionDenied => Error::new(
            ErrorCode::PermissionDenied,
            format!("no permission to connect to {target} ({e})"),
        ),
        IoKind::InvalidInput => Error::invalid(format!("{target} is not a valid address ({e})")),
        // Name resolution failures have no kind of their own.
        _ if text.contains("lookup") || text.contains("not known") || text.contains("resolve") => {
            Error::new(
                ErrorCode::NotFound,
                format!("the host name of {target} is unknown ({e})"),
            )
        }
        _ => Error::new(ErrorCode::Io, format!("cannot connect to {target}: {e}")),
    }
}

/// Writes queued lines, one at a time, until the link leaves `Open`.
async fn writer_task(
    shared: Arc<Shared>,
    mut stream: OwnedWriteHalf,
    mut queue: mpsc::Receiver<Write>,
) {
    let mut state = shared.state.subscribe();
    loop {
        let Write { data, reply } = tokio::select! {
            biased;
            _ = left_open(&mut state) => break,
            next = queue.recv() => match next {
                Some(write) => write,
                None => break,
            },
        };
        let written = tokio::select! {
            biased;
            _ = left_open(&mut state) => {
                let _ = reply.send(Err(shared.closed()));
                break;
            }
            written = tokio::time::timeout(WRITE_TIMEOUT, stream.write_all(&data)) => written,
        };
        let failure = match written {
            Ok(Ok(())) => {
                let _ = reply.send(Ok(()));
                continue;
            }
            Ok(Err(e)) => format!("the connection to {} was lost: {e}", shared.target),
            Err(_) => format!(
                "{} accepted no data for {} s",
                shared.target,
                WRITE_TIMEOUT.as_secs()
            ),
        };
        // Part of the line may be on the wire: the link is unusable, the reader ends it.
        let error = Error::new(ErrorCode::Disconnected, failure);
        tracing::warn!(peer = %shared.target, "TCP write failed: {}", error.message);
        shared.leave_open(State::Failed(error.clone()));
        let _ = reply.send(Err(error));
        break;
    }
    // Lines still queued are dropped with the queue, which fails their `send_line` at once.
    drop(queue);
    // Best effort FIN; never wait for a peer that is gone.
    let _ = tokio::time::timeout(Duration::from_millis(200), stream.shutdown()).await;
}

async fn reader_task(
    shared: Arc<Shared>,
    mut stream: OwnedReadHalf,
    events: mpsc::Sender<LinkEvent>,
    writing: JoinHandle<()>,
    release: watch::Sender<bool>,
) {
    let mut state = shared.state.subscribe();
    let seen = read_until_closed(&shared.target, &mut stream, &events, &mut state).await;

    // What the reader saw only counts while nobody else ended the link first.
    shared.leave_open(match seen {
        Some(e) => State::Failed(e),
        None => State::Closing,
    });
    let reason = match &*shared.state.borrow() {
        State::Failed(e) => Some(e.clone()),
        _ => None,
    };
    match &reason {
        Some(e) => tracing::warn!(peer = %shared.target, "TCP link lost: {}", e.message),
        None => tracing::info!(peer = %shared.target, "TCP link closed"),
    }

    // Free the socket first, so that whoever hears about the close can reconnect at once.
    // The writer task stops as soon as the state leaves `Open` and drops its half.
    drop(stream);
    if tokio::time::timeout(CLOSE_WAIT, writing).await.is_err() {
        tracing::warn!(peer = %shared.target, "TCP writer did not stop in time");
    }
    release.send_replace(true);

    // Waits for room in the queue; returns at once when nobody listens any more.
    let _ = events.send(LinkEvent::Closed { reason }).await;
}

/// Reads lines until the link ends. `None`: close requested (or nobody listens),
/// `Some`: the connection dropped.
async fn read_until_closed(
    target: &str,
    stream: &mut OwnedReadHalf,
    events: &mpsc::Sender<LinkEvent>,
    state: &mut watch::Receiver<State>,
) -> Option<Error> {
    let lost = |detail: String| Error::new(ErrorCode::Disconnected, detail);
    let mut splitter = LineSplitter::new();
    let mut buf = vec![0u8; READ_BUF];
    let mut lines = Vec::new();
    loop {
        // A line that ends with `\r` alone (a barcode reader) is complete once the
        // connection has been quiet for a moment.
        let waiting = splitter.ends_with_cr();
        let quiet = async move {
            if waiting {
                tokio::time::sleep(CR_QUIET).await
            } else {
                std::future::pending::<()>().await
            }
        };
        tokio::select! {
            biased;
            _ = left_open(state) => return None,
            _ = events.closed() => return None,
            _ = quiet => {
                let at = now_ms();
                splitter.idle(|text| lines.push(text));
                for text in lines.drain(..) {
                    if events.send(LinkEvent::Line { text, at }).await.is_err() {
                        return None;
                    }
                }
            }
            read = stream.read(&mut buf) => match read {
                Ok(0) => return Some(lost(format!("{target} closed the connection"))),
                Ok(n) => {
                    let at = now_ms();
                    splitter.push(&buf[..n], |text| lines.push(text));
                    for text in lines.drain(..) {
                        tokio::select! {
                            biased;
                            _ = left_open(state) => return None,
                            sent = events.send(LinkEvent::Line { text, at }) => {
                                if sent.is_err() {
                                    return None;
                                }
                            }
                        }
                    }
                }
                Err(e) if e.kind() == IoKind::Interrupted => {}
                Err(e) => {
                    return Some(lost(format!("the connection to {target} was lost: {e}")))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(kind: IoKind, text: &str) -> ErrorCode {
        connect_error(&std::io::Error::new(kind, text), "192.168.0.100:8844").code
    }

    #[test]
    fn connect_errors() {
        assert_eq!(
            code(IoKind::ConnectionRefused, "Connection refused"),
            ErrorCode::NotFound
        );
        assert_eq!(
            code(IoKind::HostUnreachable, "No route to host"),
            ErrorCode::NotFound
        );
        assert_eq!(
            code(IoKind::NetworkUnreachable, "Network is unreachable"),
            ErrorCode::NotFound
        );
        assert_eq!(
            code(IoKind::TimedOut, "Operation timed out"),
            ErrorCode::Timeout
        );
        assert_eq!(
            code(
                IoKind::Other,
                "failed to lookup address information: nodename nor servname provided, or not known"
            ),
            ErrorCode::NotFound
        );
        assert_eq!(code(IoKind::Other, "something else"), ErrorCode::Io);

        let e = connect_error(
            &std::io::Error::new(IoKind::ConnectionRefused, "Connection refused"),
            "192.168.0.100:8844",
        );
        assert!(e.message.contains("192.168.0.100:8844"), "{}", e.message);
    }

    #[tokio::test]
    async fn bad_arguments() {
        let err = open("  ", 8844).await.err().expect("empty host");
        assert_eq!(err.code, ErrorCode::InvalidArgument);
        let err = open("127.0.0.1", 0).await.err().expect("port 0");
        assert_eq!(err.code, ErrorCode::InvalidArgument);
    }
}
