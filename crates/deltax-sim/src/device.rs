//! The seam between the transport engine and the device state machines.
//!
//! A device is a line-in / line-out state machine driven by simulated time ("device time",
//! microseconds since power-on). It never sleeps and never touches a socket: the engine feeds
//! it lines, asks for the next instant it needs attention and routes what it emits.

use deltax_contract::Result;

/// Device time in microseconds since the simulator was started.
pub(crate) type Micros = u64;

pub(crate) const MS: Micros = 1_000;

/// Convert seconds of simulated time to device microseconds (never negative).
pub(crate) fn secs_to_micros(seconds: f64) -> Micros {
    if seconds.is_finite() && seconds > 0.0 {
        (seconds * 1e6).round() as Micros
    } else {
        0
    }
}

/// What kind of physical port a link stands for. In-memory links and pseudo-terminals are the
/// device's USB/UART serial port; every TCP connection is its own Ethernet client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum PortClass {
    Serial,
    Tcp,
}

/// One attached host connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct LinkId {
    pub n: u32,
    pub class: PortClass,
}

/// Where an emitted line goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dest {
    /// The link that sent the command (or enabled the report). When that link is gone and it
    /// was a serial-class link, the engine delivers to the most recently attached serial link:
    /// a host that re-opens the port sees the tail of the previous session, as on hardware.
    Link(LinkId),
    /// Every serial-class link (text the firmware always prints on its serial port).
    Serial,
    /// Every attached link (engine only: `Fault::SpuriousLine`).
    All,
}

/// One line the device wants to send.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Emit {
    pub dest: Dest,
    pub text: String,
    /// Sequence number of the command this line answers; `None` for unsolicited lines
    /// (automatic reports, boot text). `Fault::DropAcks` only swallows solicited lines.
    pub cmd: Option<u64>,
}

/// Collects the lines a device emits while handling one event.
#[derive(Default)]
pub(crate) struct Outbox {
    pub lines: Vec<Emit>,
}

impl Outbox {
    /// A line that answers command `seq`, sent to the link it came from.
    pub fn reply(&mut self, link: LinkId, seq: u64, text: impl Into<String>) {
        self.lines.push(Emit {
            dest: Dest::Link(link),
            text: text.into(),
            cmd: Some(seq),
        });
    }

    /// An unsolicited line for one link.
    pub fn report(&mut self, link: LinkId, text: impl Into<String>) {
        self.lines.push(Emit {
            dest: Dest::Link(link),
            text: text.into(),
            cmd: None,
        });
    }

    /// An unsolicited line for every link.
    pub fn broadcast(&mut self, text: impl Into<String>) {
        self.lines.push(Emit {
            dest: Dest::All,
            text: text.into(),
            cmd: None,
        });
    }

    /// A line printed on the serial port whatever link the command came from.
    pub fn serial(&mut self, text: impl Into<String>, cmd: Option<u64>) {
        self.lines.push(Emit {
            dest: Dest::Serial,
            text: text.into(),
            cmd,
        });
    }
}

/// A simulated device.
pub(crate) trait Device: Send {
    /// Handle one received line (no terminator, never empty). `poll(now)` was called first.
    fn on_line(&mut self, now: Micros, from: LinkId, seq: u64, line: &str, out: &mut Outbox);

    /// Binary bytes from a link: a block announced by a line (the Elbot's `EBUF:BLOCK`).
    /// They arrive after that line, possibly in several pieces. `poll(now)` was called first.
    /// Devices without binary commands ignore them.
    fn on_bytes(&mut self, now: Micros, from: LinkId, bytes: &[u8], out: &mut Outbox) {
        let _ = (now, from, bytes, out);
    }

    /// How many of the next bytes from `from` are binary rather than text: on a byte stream
    /// (TCP, a pseudo-terminal) the engine asks after every line and hands that many bytes
    /// to `on_bytes` before it looks for lines again.
    fn binary_expected(&self, from: LinkId) -> usize {
        let _ = from;
        0
    }

    /// Fire everything that is due at or before `now`, in time order.
    fn poll(&mut self, now: Micros, out: &mut Outbox);

    /// The next instant `poll` has work to do.
    fn deadline(&self) -> Option<Micros>;

    /// Internal state as JSON, evaluated at `now` without changing anything.
    fn snapshot(&self, now: Micros) -> serde_json::Value;

    /// Change a simulated physical input (digital/analog input, external belt speed…).
    /// `poll(now)` was called first.
    fn set_input(&mut self, now: Micros, name: &str, value: f64, out: &mut Outbox) -> Result<()>;
}
