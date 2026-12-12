//! The transport engine: one task per simulated device that owns the device state machine,
//! the attached links, the simulated clock and the injected faults.
//!
//! All timing uses `tokio::time`, so tests can run under `tokio::time::pause()`.

use crate::device::{Dest, Device, Emit, LinkId, Micros, Outbox, PortClass};
use crate::Fault;
use deltax_contract::{memory_link, Error, MemoryPeer, OpenLink, Result};
use parking_lot::Mutex;
use serde_json::json;
use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch, Notify};
use tokio::time::Instant;

/// How often an idle in-memory link checks whether the host closed it.
const CLOSE_POLL: Duration = Duration::from_millis(200);
/// Replies end with CR-LF on byte-stream transports (the firmware prints with `println`).
// ASSUMPTION: the documents do not state the terminator of replies; CR-LF is used.
pub(crate) const REPLY_TERMINATOR: &str = "\r\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkKind {
    Memory,
    Tcp,
    /// Only created on unix (`serve_pty`).
    #[cfg_attr(not(unix), allow(dead_code))]
    Pty,
}

impl LinkKind {
    fn class(self) -> PortClass {
        match self {
            LinkKind::Tcp => PortClass::Tcp,
            LinkKind::Memory | LinkKind::Pty => PortClass::Serial,
        }
    }
}

/// What the engine tells a link's I/O task.
pub(crate) enum LinkCmd {
    Line(String),
    /// Drop the link as an unplugged cable would.
    Disconnect(String),
}

struct Link {
    id: LinkId,
    kind: LinkKind,
    tx: mpsc::UnboundedSender<LinkCmd>,
}

#[derive(Default)]
struct Faults {
    drop_acks: u32,
    delay_ms: u64,
    reject_next: Option<String>,
}

/// What a link received.
enum Inbound {
    /// One line, terminator removed (a line-oriented link).
    Line(String),
    /// Binary bytes sent after a line on a line-oriented link's own channel.
    Bytes(Vec<u8>),
    /// Raw bytes of a byte stream (TCP, a pseudo-terminal): lines and binary blocks mixed,
    /// split by the engine as the device asks.
    Stream(Vec<u8>),
}

struct Delayed {
    at: Instant,
    dest: Dest,
    text: String,
}

#[derive(Default)]
struct Counters {
    lines_received: u64,
    lines_sent: u64,
    replies_dropped: u64,
    commands_rejected: u64,
    lines_undeliverable: u64,
    bytes_received: u64,
}

pub(crate) struct Core {
    device: Box<dyn Device>,
    links: BTreeMap<u32, Link>,
    next_link: u32,
    next_seq: u64,
    inbox: VecDeque<(LinkId, Inbound)>,
    /// The partial line of every byte-stream link.
    streams: BTreeMap<u32, LineSplitter>,
    faults: Faults,
    /// Recent `DropAcks` decisions per command, so that every line of one reply shares a fate.
    decisions: VecDeque<(u64, bool)>,
    outbox: VecDeque<Delayed>,
    last_delivery: Option<Instant>,
    last_now: Micros,
    handle_alive: bool,
    closed: bool,
    counters: Counters,
}

pub(crate) struct Shared {
    core: Mutex<Core>,
    wake: Notify,
    stop: watch::Sender<bool>,
    epoch: Instant,
    time_scale: f64,
    model: String,
    rt: tokio::runtime::Handle,
}

impl Shared {
    /// Create the engine and start its task. Needs a tokio runtime.
    pub fn start(model: String, device: Box<dyn Device>, time_scale: f64) -> Result<Arc<Shared>> {
        let rt = tokio::runtime::Handle::try_current()
            .map_err(|_| Error::internal("the simulator needs a tokio runtime"))?;
        let (stop, _) = watch::channel(false);
        let shared = Arc::new(Shared {
            core: Mutex::new(Core {
                device,
                links: BTreeMap::new(),
                next_link: 1,
                next_seq: 1,
                inbox: VecDeque::new(),
                streams: BTreeMap::new(),
                faults: Faults::default(),
                decisions: VecDeque::new(),
                outbox: VecDeque::new(),
                last_delivery: None,
                last_now: 0,
                handle_alive: true,
                closed: false,
                counters: Counters::default(),
            }),
            wake: Notify::new(),
            stop,
            epoch: Instant::now(),
            time_scale,
            model,
            rt: rt.clone(),
        });
        rt.spawn(run(shared.clone()));
        Ok(shared)
    }

    /// Device time now: elapsed tokio time multiplied by the time scale.
    fn now_us(&self) -> Micros {
        (self.epoch.elapsed().as_secs_f64() * self.time_scale * 1e6) as Micros
    }

    /// The real (tokio) instant at which device time reaches `us`.
    fn real_instant(&self, us: Micros) -> Instant {
        let nanos = (us as f64 * 1000.0 / self.time_scale).ceil();
        self.epoch + Duration::from_nanos(nanos as u64)
    }

    /// Device time for an API call: never behind what the device has already seen.
    fn api_now(&self, core: &mut Core) -> Micros {
        let now = self.now_us().max(core.last_now);
        core.last_now = now;
        now
    }

    fn add_link(&self, kind: LinkKind) -> Option<(LinkId, mpsc::UnboundedReceiver<LinkCmd>)> {
        let mut core = self.core.lock();
        if core.closed {
            return None;
        }
        let id = LinkId {
            n: core.next_link,
            class: kind.class(),
        };
        core.next_link += 1;
        let (tx, rx) = mpsc::unbounded_channel();
        core.links.insert(id.n, Link { id, kind, tx });
        tracing::debug!(target: "deltax_sim::traffic", "link #{} attached ({:?})", id.n, kind);
        Some((id, rx))
    }

    pub(crate) fn remove_link(&self, id: LinkId) {
        let mut core = self.core.lock();
        core.streams.remove(&id.n);
        if core.links.remove(&id.n).is_some() {
            tracing::debug!(target: "deltax_sim::traffic", "link #{} detached", id.n);
        }
        drop(core);
        self.wake.notify_one();
    }

    /// A link received one line (terminator already removed).
    pub(crate) fn push_line(&self, id: LinkId, line: &str) {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            return;
        }
        self.push(id, Inbound::Line(line.to_string()));
    }

    /// A line-oriented link received binary bytes (they follow the line that announced them).
    pub(crate) fn push_bytes(&self, id: LinkId, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            self.push(id, Inbound::Bytes(bytes));
        }
    }

    /// A byte-stream link received raw bytes.
    pub(crate) fn push_stream(&self, id: LinkId, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.push(id, Inbound::Stream(bytes.to_vec()));
        }
    }

    fn push(&self, id: LinkId, item: Inbound) {
        self.core.lock().inbox.push_back((id, item));
        self.wake.notify_one();
    }

    pub fn handle_dropped(&self) {
        self.core.lock().handle_alive = false;
        self.wake.notify_one();
    }

    /// Attach a host over an in-memory link. The link carries a probe of this device's state
    /// (the app's practice world reads where the tool is and whether the vacuum is on).
    pub fn connect(self: &Arc<Self>) -> OpenLink {
        let (mut link, peer) = memory_link(format!("simulator {}", self.model));
        link.simulated = Some(Arc::new(Probe(self.clone())));
        match self.add_link(LinkKind::Memory) {
            Some((id, rx)) => {
                self.rt.spawn(memory_link_task(self.clone(), id, peer, rx));
            }
            None => {
                // The simulator was shut down: hand out a link that is already dropped.
                self.rt.spawn(async move {
                    peer.disconnect("simulator is shut down").await;
                });
            }
        }
        link
    }

    pub async fn serve_tcp(self: &Arc<Self>, addr: &str) -> Result<SocketAddr> {
        if self.core.lock().closed {
            return Err(Error::new(
                deltax_contract::ErrorCode::NotConnected,
                "simulator is shut down",
            ));
        }
        let listener = TcpListener::bind(addr).await?;
        let local = listener.local_addr()?;
        let shared = self.clone();
        let mut stop = self.stop.subscribe();
        self.rt.spawn(async move {
            loop {
                tokio::select! {
                    _ = stop.changed() => break,
                    accepted = listener.accept() => match accepted {
                        Ok((stream, _)) => {
                            let _ = stream.set_nodelay(true);
                            tokio::spawn(tcp_link_task(shared.clone(), stream));
                        }
                        Err(_) => break,
                    },
                }
            }
        });
        Ok(local)
    }

    #[cfg(unix)]
    pub fn serve_pty(self: &Arc<Self>) -> Result<std::path::PathBuf> {
        let pty = crate::pty::Pty::open()?;
        let path = pty.path.clone();
        let (id, rx) = self.add_link(LinkKind::Pty).ok_or_else(|| {
            Error::new(
                deltax_contract::ErrorCode::NotConnected,
                "simulator is shut down",
            )
        })?;
        crate::pty::serve(self.clone(), id, pty, rx)?;
        Ok(path)
    }

    pub fn inject(&self, fault: Fault) {
        let mut core = self.core.lock();
        match fault {
            Fault::DropAcks { count } => core.faults.drop_acks = count,
            Fault::DelayReplies { ms } => core.faults.delay_ms = ms,
            Fault::Disconnect => core.drop_links("simulated cable pull"),
            Fault::SpuriousLine { text } => {
                let now = Instant::now();
                core.enqueue(Dest::All, text, now);
                core.flush(now);
            }
            Fault::RejectNext { line } => core.faults.reject_next = Some(line),
            Fault::Clear => core.faults = Faults::default(),
        }
        drop(core);
        self.wake.notify_one();
    }

    pub fn set_input(&self, name: &str, value: f64) -> Result<()> {
        let mut core = self.core.lock();
        if core.closed {
            return Err(Error::new(
                deltax_contract::ErrorCode::NotConnected,
                "simulator is shut down",
            ));
        }
        let now = self.api_now(&mut core);
        let mut out = Outbox::default();
        core.device.poll(now, &mut out);
        let result = core.device.set_input(now, name, value, &mut out);
        let real = Instant::now();
        core.dispatch(out.lines, real);
        core.flush(real);
        drop(core);
        self.wake.notify_one();
        result
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let mut core = self.core.lock();
        let now = self.api_now(&mut core);
        if !core.closed {
            // Bring the device up to date first, so the snapshot never shows an event that
            // is due but has not fired yet.
            let mut out = Outbox::default();
            core.device.poll(now, &mut out);
            let real = Instant::now();
            core.dispatch(out.lines, real);
            core.flush(real);
            self.wake.notify_one();
        }
        let mut value = core.device.snapshot(now);
        if let Some(map) = value.as_object_mut() {
            map.insert("model".into(), json!(self.model));
            map.insert("timeScale".into(), json!(self.time_scale));
            map.insert("running".into(), json!(!core.closed));
            map.insert("deviceTimeMs".into(), json!(now / 1000));
            map.insert("links".into(), json!(core.links.len()));
            map.insert(
                "faults".into(),
                json!({
                    "dropAcks": core.faults.drop_acks,
                    "delayRepliesMs": core.faults.delay_ms,
                    "rejectNext": core.faults.reject_next,
                }),
            );
            map.insert(
                "counters".into(),
                json!({
                    "linesReceived": core.counters.lines_received,
                    "linesSent": core.counters.lines_sent,
                    "repliesDropped": core.counters.replies_dropped,
                    "commandsRejected": core.counters.commands_rejected,
                    "linesUndeliverable": core.counters.lines_undeliverable,
                    "bytesReceived": core.counters.bytes_received,
                }),
            );
        }
        value
    }

    pub fn shutdown(&self) {
        self.core.lock().close("simulator shut down");
        let _ = self.stop.send(true);
        self.wake.notify_one();
    }
}

impl Core {
    /// Advance the device to `now`, handle every waiting line and deliver what is due.
    /// Returns the next instant the engine must wake up at, and the device deadline it stands
    /// for (when it is the device's turn).
    fn step(
        &mut self,
        shared: &Shared,
        forced: Option<Micros>,
    ) -> Option<(Instant, Option<Micros>)> {
        let now = shared.now_us().max(forced.unwrap_or(0)).max(self.last_now);
        self.last_now = now;
        let real = Instant::now();
        let mut out = Outbox::default();
        self.device.poll(now, &mut out);
        while let Some((from, item)) = self.inbox.pop_front() {
            match item {
                Inbound::Line(line) => self.line(now, from, &line, &mut out),
                Inbound::Bytes(bytes) => self.bytes(now, from, &bytes, &mut out),
                Inbound::Stream(bytes) => self.stream(now, from, &bytes, &mut out),
            }
        }
        self.dispatch(out.lines, real);
        self.flush(real);

        let device = self
            .device
            .deadline()
            .map(|us| (shared.real_instant(us), Some(us)));
        let outbox = self.outbox.front().map(|d| (d.at, None));
        match (device, outbox) {
            (Some(d), Some(o)) => Some(if o.0 < d.0 { o } else { d }),
            (d, o) => d.or(o),
        }
    }

    /// Hand one received line to the device.
    fn line(&mut self, now: Micros, from: LinkId, line: &str, out: &mut Outbox) {
        self.counters.lines_received += 1;
        tracing::debug!(target: "deltax_sim::traffic", "#{} -> {}", from.n, line);
        let seq = self.next_seq;
        self.next_seq += 1;
        match self.faults.reject_next.take() {
            Some(reject) => {
                self.counters.commands_rejected += 1;
                out.reply(from, seq, reject);
            }
            None => self.device.on_line(now, from, seq, line, out),
        }
    }

    fn bytes(&mut self, now: Micros, from: LinkId, bytes: &[u8], out: &mut Outbox) {
        self.counters.bytes_received += bytes.len() as u64;
        tracing::debug!(target: "deltax_sim::traffic", "#{} -> ({} bytes)", from.n, bytes.len());
        self.device.on_bytes(now, from, bytes, out);
    }

    /// Split raw bytes of a byte-stream link: binary while the device expects a block from
    /// it, lines otherwise. The device is asked again after every line, so a block that
    /// follows its line in the same packet is read as binary.
    fn stream(&mut self, now: Micros, from: LinkId, mut bytes: &[u8], out: &mut Outbox) {
        let mut splitter = self.streams.remove(&from.n).unwrap_or_default();
        while !bytes.is_empty() {
            let want = self.device.binary_expected(from);
            if want > 0 && splitter.is_empty() {
                let take = want.min(bytes.len());
                self.bytes(now, from, &bytes[..take], out);
                bytes = &bytes[take..];
                continue;
            }
            let (line, used) = splitter.next_line(bytes);
            bytes = &bytes[used..];
            if let Some(line) = line {
                let line = line.trim_end_matches('\r');
                if !line.trim().is_empty() {
                    self.line(now, from, line, out);
                }
            }
        }
        self.streams.insert(from.n, splitter);
    }

    /// Apply `DropAcks` and `DelayReplies`, then queue the lines for delivery.
    fn dispatch(&mut self, lines: Vec<Emit>, real: Instant) {
        for emit in lines {
            if let Some(seq) = emit.cmd {
                if self.swallow(seq) {
                    self.counters.replies_dropped += 1;
                    tracing::debug!(target: "deltax_sim::traffic", "(dropped) {}", emit.text);
                    continue;
                }
            }
            self.enqueue(emit.dest, emit.text, real);
        }
    }

    /// Whether the reply to command `seq` is swallowed by `DropAcks`. Decided when the first
    /// line of the reply is emitted and remembered for the rest of that reply.
    fn swallow(&mut self, seq: u64) -> bool {
        if let Some((_, drop)) = self.decisions.iter().find(|(s, _)| *s == seq) {
            return *drop;
        }
        let drop = self.faults.drop_acks > 0;
        if drop {
            self.faults.drop_acks -= 1;
        }
        self.decisions.push_back((seq, drop));
        if self.decisions.len() > 256 {
            self.decisions.pop_front();
        }
        drop
    }

    fn enqueue(&mut self, dest: Dest, text: String, real: Instant) {
        let mut at = real + Duration::from_millis(self.faults.delay_ms);
        if let Some(last) = self.last_delivery {
            // Never reorder: a line cannot overtake one that was emitted before it.
            at = at.max(last);
        }
        self.last_delivery = Some(at);
        self.outbox.push_back(Delayed { at, dest, text });
    }

    fn flush(&mut self, real: Instant) {
        while self.outbox.front().is_some_and(|d| d.at <= real) {
            let Some(delayed) = self.outbox.pop_front() else {
                break;
            };
            self.deliver(delayed.dest, delayed.text);
        }
    }

    fn deliver(&mut self, dest: Dest, text: String) {
        let targets: Vec<u32> = match dest {
            Dest::Link(id) if self.links.contains_key(&id.n) => vec![id.n],
            // ASSUMPTION: when the sender is gone, a serial port is still the same port for
            // whoever opens it next; a TCP client that left gets nothing.
            Dest::Link(id) if id.class == PortClass::Serial => self
                .links
                .values()
                .filter(|l| l.id.class == PortClass::Serial)
                .map(|l| l.id.n)
                .next_back()
                .into_iter()
                .collect(),
            Dest::Link(_) => Vec::new(),
            Dest::Serial => self
                .links
                .values()
                .filter(|l| l.id.class == PortClass::Serial)
                .map(|l| l.id.n)
                .collect(),
            Dest::All => self.links.keys().copied().collect(),
        };
        if targets.is_empty() {
            self.counters.lines_undeliverable += 1;
            tracing::debug!(target: "deltax_sim::traffic", "(no link) {}", text);
            return;
        }
        for n in targets {
            if let Some(link) = self.links.get(&n) {
                if link.tx.send(LinkCmd::Line(text.clone())).is_ok() {
                    self.counters.lines_sent += 1;
                    tracing::debug!(target: "deltax_sim::traffic", "#{} <- {}", n, text);
                }
            }
        }
    }

    /// Drop every link as if the cable was pulled. The device keeps running.
    fn drop_links(&mut self, reason: &str) {
        for link in std::mem::take(&mut self.links).into_values() {
            let _ = link.tx.send(LinkCmd::Disconnect(reason.to_string()));
        }
    }

    fn close(&mut self, reason: &str) {
        self.closed = true;
        self.inbox.clear();
        self.outbox.clear();
        self.drop_links(reason);
    }

    /// The device ends when it was shut down, or when its handle is gone and no host can
    /// reach it any more (a pseudo-terminal alone does not keep it alive).
    fn should_exit(&self) -> bool {
        self.closed || (!self.handle_alive && self.links.values().all(|l| l.kind == LinkKind::Pty))
    }
}

/// The engine task.
async fn run(shared: Arc<Shared>) {
    let mut forced: Option<Micros> = None;
    loop {
        let next = {
            let mut core = shared.core.lock();
            if core.should_exit() {
                core.close("simulator shut down");
                break;
            }
            core.step(&shared, forced.take())
        };
        match next {
            Some((at, device_deadline)) => {
                tokio::select! {
                    _ = shared.wake.notified() => {}
                    _ = tokio::time::sleep_until(at) => forced = device_deadline,
                }
            }
            None => shared.wake.notified().await,
        }
    }
    let _ = shared.stop.send(true);
    tracing::debug!(target: "deltax_sim::traffic", "simulator {} stopped", shared.model);
}

async fn memory_link_task(
    shared: Arc<Shared>,
    id: LinkId,
    mut peer: MemoryPeer,
    mut rx: mpsc::UnboundedReceiver<LinkCmd>,
) {
    let mut poll = tokio::time::interval(CLOSE_POLL);
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut bytes_open = true;
    loop {
        tokio::select! {
            // Lines first: a block's bytes always follow the line that announced it.
            biased;
            line = peer.from_host.recv() => match line {
                Some(line) => shared.push_line(id, &line),
                None => break,
            },
            bytes = peer.from_host_bytes.recv(), if bytes_open => match bytes {
                Some(bytes) => shared.push_bytes(id, bytes),
                None => bytes_open = false,
            },
            cmd = rx.recv() => match cmd {
                Some(LinkCmd::Line(text)) => {
                    if !peer.send(text).await {
                        break;
                    }
                }
                Some(LinkCmd::Disconnect(reason)) => {
                    peer.disconnect(&reason).await;
                    break;
                }
                None => break,
            },
            _ = poll.tick() => {
                if peer.is_closed() {
                    break;
                }
            }
        }
    }
    shared.remove_link(id);
}

async fn tcp_link_task(shared: Arc<Shared>, stream: TcpStream) {
    let Some((id, mut rx)) = shared.add_link(LinkKind::Tcp) else {
        return;
    };
    let (mut reader, mut writer) = stream.into_split();
    let mut buf = [0u8; 1024];
    loop {
        tokio::select! {
            read = reader.read(&mut buf) => match read {
                Ok(0) | Err(_) => break,
                Ok(n) => shared.push_stream(id, &buf[..n]),
            },
            cmd = rx.recv() => match cmd {
                Some(LinkCmd::Line(text)) => {
                    let framed = format!("{text}{REPLY_TERMINATOR}");
                    if writer.write_all(framed.as_bytes()).await.is_err() {
                        break;
                    }
                }
                Some(LinkCmd::Disconnect(_)) | None => break,
            },
        }
    }
    shared.remove_link(id);
}

/// Splits a byte stream into lines on `\n` (a trailing `\r` is removed by the engine).
#[derive(Default)]
pub(crate) struct LineSplitter {
    buf: Vec<u8>,
}

impl LineSplitter {
    /// Longest line kept while waiting for its terminator; more than any device accepts.
    const MAX: usize = 4096;

    /// Nothing of a line is waiting for its terminator.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Read `bytes` up to and including the first `\n`: the line it ends, if any, and how
    /// many bytes were used (all of them when no line ended).
    pub fn next_line(&mut self, bytes: &[u8]) -> (Option<String>, usize) {
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                let line = String::from_utf8_lossy(&self.buf).into_owned();
                self.buf.clear();
                return (Some(line), i + 1);
            }
            if self.buf.len() < Self::MAX {
                self.buf.push(b);
            }
        }
        (None, bytes.len())
    }

    /// Every line ended by `bytes`.
    #[cfg(test)]
    fn feed(&mut self, mut bytes: &[u8], mut on_line: impl FnMut(&str)) {
        while !bytes.is_empty() {
            let (line, used) = self.next_line(bytes);
            bytes = &bytes[used..];
            if let Some(line) = line {
                on_line(&line);
            }
        }
    }
}

/// A simulated device's state, read by the host without a command.
struct Probe(Arc<Shared>);

impl deltax_contract::SimulatedDevice for Probe {
    fn snapshot(&self) -> serde_json::Value {
        self.0.snapshot()
    }

    fn set_input(&self, name: &str, value: f64) -> Result<()> {
        self.0.set_input(name, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitter_handles_lf_crlf_and_partial_reads() {
        let mut s = LineSplitter::default();
        let mut lines = Vec::new();
        s.feed(b"IsDel", |l| lines.push(l.to_string()));
        s.feed(b"ta\r\nG28\nPos", |l| lines.push(l.to_string()));
        s.feed(b"ition\n", |l| lines.push(l.to_string()));
        assert_eq!(lines, vec!["IsDelta\r", "G28", "Position"]);
    }
}
