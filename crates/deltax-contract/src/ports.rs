//! Traits ("ports") that let the crates work together without depending on each other.
//!
//! ```text
//! deltax-link ──implements──▶ LinkOpener ◀──uses── deltax-device ──implements──▶ DeviceGateway, CellGate
//! deltax-sim  ──produces───▶ OpenLink                                              ▲            ▲
//! deltax-project ─implements▶ VarStore ◀───────────────uses─────────── deltax-gscript (runtime) ─┘
//! ```

use crate::error::{Error, ErrorCode, Result};
use crate::types::*;
use async_trait::async_trait;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc;

// ───────────────────────────── Links ─────────────────────────────

/// What a link delivers to its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkEvent {
    /// One received line: split on `\n`, trailing `\r` removed, empty lines dropped.
    Line { text: String, at: u64 },
    /// The link is closed. `reason` is `None` after a requested close, `Some` when it dropped.
    /// Always the last event.
    Closed { reason: Option<Error> },
}

/// Write side of an open link.
#[async_trait]
pub trait LineSink: Send + Sync {
    /// Write one line. The link appends `\n` (a protocol that needs CRLF ends the line with `\r`).
    async fn send_line(&self, line: &str) -> Result<()>;
    /// Write bytes as they are, with no terminator (a binary block that follows a line).
    /// A link that cannot carry binary data refuses.
    async fn send_bytes(&self, bytes: &[u8]) -> Result<()> {
        let _ = bytes;
        Err(Error::unsupported("this link cannot carry binary data"))
    }
    /// Close the link. Idempotent. The receiver then yields `Closed { reason: None }`.
    async fn close(&self);
}

/// An open, line-oriented, bidirectional link to one device.
pub struct OpenLink {
    pub tx: Arc<dyn LineSink>,
    pub rx: mpsc::Receiver<LinkEvent>,
    /// For logs: `COM5 @115200`, `192.168.0.100:8844`, `simulator delta-x-3`.
    pub description: String,
    /// A simulated device's own state, read without asking it anything (where its tool
    /// truly is, whether its vacuum is on): the practice world plays physics with it.
    /// `None` for every real link.
    pub simulated: Option<Arc<dyn SimulatedDevice>>,
}

/// The inside of a simulated device, read by the app's practice world.
pub trait SimulatedDevice: Send + Sync {
    /// Its state now as JSON: `position` (`x`, `y`, `z` …), `outputs` …, as the simulator
    /// reports it.
    fn snapshot(&self) -> serde_json::Value;

    /// Set one of its inputs as something outside it would (a light barrier the practice
    /// world plays): `I2` of a robot or a conveyor, `DI0` (discrete input 0) or `IR3` (input
    /// register 3) of the simulated I/O module.
    fn set_input(&self, name: &str, value: f64) -> Result<()> {
        let _ = value;
        Err(Error::invalid(format!(
            "this simulated device has no input {name}"
        )))
    }
}

/// Opens links. Implemented by `deltax-link` (serial, TCP) and wrapped by the engine to add
/// simulated links.
#[async_trait]
pub trait LinkOpener: Send + Sync {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink>;

    /// The serial ports this opener can open right now. The engine's opener lists the
    /// computer's ports; one that opens only simulators has none.
    fn list_ports(&self) -> Result<Vec<PortInfo>> {
        Ok(Vec::new())
    }
}

/// Device end of an in-memory link (tests and the simulator).
pub struct MemoryPeer {
    /// Lines the host wrote, without terminator.
    pub from_host: mpsc::UnboundedReceiver<String>,
    /// Binary blocks the host wrote with [`LineSink::send_bytes`], in order. A block always
    /// follows the line that announced it on `from_host`.
    pub from_host_bytes: mpsc::UnboundedReceiver<Vec<u8>>,
    to_host: mpsc::Sender<LinkEvent>,
    closed: Arc<AtomicBool>,
}

impl MemoryPeer {
    /// Deliver a line to the host. Returns `false` when the host side is gone.
    pub async fn send(&self, text: impl Into<String>) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        self.to_host
            .send(LinkEvent::Line {
                text: text.into(),
                at: now_ms(),
            })
            .await
            .is_ok()
    }

    /// Drop the link from the device side, as an unplugged cable would.
    pub async fn disconnect(&self, message: &str) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            let _ = self
                .to_host
                .send(LinkEvent::Closed {
                    reason: Some(Error::new(ErrorCode::Disconnected, message)),
                })
                .await;
        }
    }

    /// The host closed the link (or it was disconnected).
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
}

struct MemorySink {
    to_peer: mpsc::UnboundedSender<String>,
    bytes_to_peer: mpsc::UnboundedSender<Vec<u8>>,
    to_host: mpsc::Sender<LinkEvent>,
    closed: Arc<AtomicBool>,
}

#[async_trait]
impl LineSink for MemorySink {
    async fn send_line(&self, line: &str) -> Result<()> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(Error::new(ErrorCode::Disconnected, "link is closed"));
        }
        self.to_peer
            .send(line.to_string())
            .map_err(|_| Error::new(ErrorCode::Disconnected, "peer is gone"))
    }

    async fn send_bytes(&self, bytes: &[u8]) -> Result<()> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(Error::new(ErrorCode::Disconnected, "link is closed"));
        }
        self.bytes_to_peer
            .send(bytes.to_vec())
            .map_err(|_| Error::new(ErrorCode::Disconnected, "peer is gone"))
    }

    async fn close(&self) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            let _ = self.to_host.send(LinkEvent::Closed { reason: None }).await;
        }
    }
}

/// An in-memory link: the host gets an [`OpenLink`], the fake device a [`MemoryPeer`].
/// When the host closes, `MemoryPeer::from_host` ends once the `OpenLink` is dropped.
pub fn memory_link(description: impl Into<String>) -> (OpenLink, MemoryPeer) {
    let (to_peer, from_host) = mpsc::unbounded_channel();
    let (bytes_to_peer, from_host_bytes) = mpsc::unbounded_channel();
    let (to_host, rx) = mpsc::channel(1024);
    let closed = Arc::new(AtomicBool::new(false));
    let sink = MemorySink {
        to_peer,
        bytes_to_peer,
        to_host: to_host.clone(),
        closed: closed.clone(),
    };
    (
        OpenLink {
            tx: Arc::new(sink),
            rx,
            description: description.into(),
            simulated: None,
        },
        MemoryPeer {
            from_host,
            from_host_bytes,
            to_host,
            closed,
        },
    )
}

// ───────────────────────────── Devices ─────────────────────────────

/// How scripts, MCP and the engine reach devices. Implemented by `deltax-device`.
///
/// Every call goes through the device's command broker: one command in flight per device,
/// FIFO with an owner, replies only to the owner, quarantine after a timeout.
#[async_trait]
pub trait DeviceGateway: Send + Sync {
    fn devices(&self) -> Vec<DeviceInfo>;
    fn device(&self, id: &str) -> Result<DeviceInfo>;

    /// Queue one raw line and wait until it is final. `Ok` only when the record's state is
    /// `done`; a rejected/timed-out/cancelled command is an `Err` with the matching code
    /// (`deviceRejected`, `timeout`, `cancelled`, `quarantined`, `cellAuto`, `notHomed`, …).
    async fn execute(&self, request: CommandRequest) -> Result<CommandRecord>;

    /// Queue one raw line and return at once; follow it with `command` events or `command()`.
    fn submit(&self, request: CommandRequest) -> Result<CommandId>;

    /// Look up a command by id (recent history is kept).
    fn command(&self, id: CommandId) -> Option<CommandRecord>;

    /// Run a typed action: expands to wire lines for the device's model and waits for all.
    async fn act(
        &self,
        device: &str,
        action: DeviceAction,
        origin: CommandOrigin,
    ) -> Result<ActionOutcome>;

    /// Priority stop of one device: cancels its queue and sends the firmware stop, bypassing
    /// the FIFO. Allowed in every cell mode and for every origin.
    async fn stop_device(&self, device: &str, origin: CommandOrigin) -> Result<()>;

    /// Priority stop of every connected device.
    async fn stop_all(&self, origin: CommandOrigin);
}

/// The cell supervisor (Ready / Auto / Faulted). Implemented by `deltax-device`, used by the
/// script runtime.
pub trait CellGate: Send + Sync {
    fn state(&self) -> CellState;

    /// A program starts: Ready/AutoRunning → AutoRunning. Fails with `cellFaulted` while
    /// Faulted, or `busy` while Stopping/Recovering.
    fn begin_auto(&self, program: &str) -> Result<()>;

    /// The program ended (any reason). When no program is left the cell returns to Ready,
    /// unless it is Faulted.
    fn end_auto(&self, program: &str);

    /// Something went wrong that the operator must look at: the cell becomes Faulted and
    /// every device is stopped. Subscribe to `cell` events to react.
    fn raise_fault(&self, fault: CellFault);
}

// ───────────────────────────── Variables ─────────────────────────────

/// Project variables shared by scripts, the UI and MCP. Implemented by `deltax-project`.
/// Names are dotted, without the `#` sigil. Emits `CoreEvent::Vars` on change.
pub trait VarStore: Send + Sync {
    fn get(&self, name: &str) -> Option<VarValue>;
    /// Create or replace. `persistent` = saved with the project.
    fn set(&self, name: &str, value: VarValue, persistent: bool) -> Result<()>;
    /// [`Self::set`] by the running program `program`: a taught point it moves is no longer
    /// where the other programs that use it were checked.
    fn set_from(
        &self,
        _program: &str,
        name: &str,
        value: VarValue,
        persistent: bool,
    ) -> Result<()> {
        self.set(name, value, persistent)
    }
    /// Replace only when the current value equals `expected` (`None` = must not exist).
    /// Fails with `conflict` otherwise.
    fn compare_and_set(
        &self,
        name: &str,
        expected: Option<&VarValue>,
        value: VarValue,
        persistent: bool,
    ) -> Result<()>;
    /// Returns whether it existed.
    fn remove(&self, name: &str) -> bool;
    /// All entries whose name starts with `prefix` (all when `None`), sorted by name.
    fn list(&self, prefix: Option<&str>) -> Vec<VarEntry>;
}

// ───────────────────────────── Script extensions ─────────────────────────────

/// Extra GScript primitives provided by later features (vision, tracking). The runtime asks
/// each registered extension in turn; the first that knows the name handles the call.
#[async_trait]
pub trait ScriptExtension: Send + Sync {
    /// Names this extension handles (lower-case), for validation and the reference list.
    fn names(&self) -> Vec<String>;
    async fn call(&self, program: &str, name: &str, args: &[VarValue]) -> Result<VarValue>;
    /// [`Self::call`] from a program whose moves go to `robot` (the robot it addresses now):
    /// positions may be given in that robot's coordinates.
    async fn call_for(
        &self,
        program: &str,
        robot: &str,
        name: &str,
        args: &[VarValue],
    ) -> Result<VarValue> {
        let _ = robot;
        self.call(program, name, args).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn memory_link_round_trip() {
        let (mut link, mut peer) = memory_link("test");
        link.tx.send_line("IsDelta").await.unwrap();
        assert_eq!(peer.from_host.recv().await.as_deref(), Some("IsDelta"));
        link.tx.send_bytes(&[0, 0xFF, 10]).await.unwrap();
        assert_eq!(peer.from_host_bytes.recv().await, Some(vec![0, 0xFF, 10]));
        assert!(peer.send("YesDelta").await);
        match link.rx.recv().await {
            Some(LinkEvent::Line { text, .. }) => assert_eq!(text, "YesDelta"),
            other => panic!("unexpected {other:?}"),
        }
        link.tx.close().await;
        assert_eq!(
            link.rx.recv().await,
            Some(LinkEvent::Closed { reason: None })
        );
        assert!(link.tx.send_line("G28").await.is_err());
        assert!(peer.is_closed());
    }

    #[tokio::test]
    async fn memory_link_device_disconnect() {
        let (mut link, peer) = memory_link("test");
        peer.disconnect("unplugged").await;
        match link.rx.recv().await {
            Some(LinkEvent::Closed { reason: Some(e) }) => {
                assert_eq!(e.code, ErrorCode::Disconnected)
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
