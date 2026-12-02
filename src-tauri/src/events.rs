//! Streams core events to the webview over Tauri channels, in batches.
//!
//! Every `subscribe_events` call gets its own forwarder task with its own bus receiver, so
//! several subscribers work side by side. A batch goes out [`FLUSH_INTERVAL`] after its first
//! event, or as soon as it holds [`MAX_BATCH`] events: a burst of log lines becomes a few
//! large messages instead of thousands of small ones, and an idle app sends (and wakes up
//! for) nothing.
//!
//! A forwarder ends when
//! - the UI calls `unsubscribe_events`,
//! - its webview loads a new document (a reload cannot unsubscribe, and sending to a channel
//!   of the old document does not fail: see [`EventHub::drop_webview`]),
//! - sending fails (the webview is gone), or
//! - the app shuts down.
//!
//! # Lost events
//!
//! The bus is a bounded broadcast channel: a subscriber that falls too far behind loses the
//! oldest events. Events carry whole snapshots, so nothing is merged wrongly, but the UI
//! could keep showing a state that has changed (a device that was removed, a cell that
//! faulted). The contract has no "resync" event, so after a lag the forwarder
//! 1. drops what is still queued (older than what comes next),
//! 2. sends the current settings, ports, MCP status, devices, workers and cell state, plus
//!    the newest device-log lines the UI has not seen, and
//! 3. sends a `project` event for the open project, which makes the UI reload devices,
//!    programs, workers, variables and the cell (that also clears what no longer exists).
//!
//! Script output and `command` events that were dropped cannot be recovered.

use deltax_core::{CoreEvent, Engine, LogQuery};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::ipc::Channel;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::task::AbortHandle;
use tokio::time::Instant;

/// How long the first event of a batch waits for company: about one frame.
pub const FLUSH_INTERVAL: Duration = Duration::from_millis(16);
/// A batch is sent at once when it reaches this size.
pub const MAX_BATCH: usize = 1000;
/// Device-log lines re-sent after a lag (the UI drops the ones it already has by `seq`).
const RESYNC_LOG_LINES: u32 = 2000;

// ───────────────────────────── subscribers ─────────────────────────────

struct Subscriber {
    webview: String,
    task: AbortHandle,
}

/// The running forwarder tasks, by subscription id.
#[derive(Default)]
pub struct EventHub {
    last_id: AtomicU32,
    subscribers: Mutex<HashMap<u32, Subscriber>>,
}

impl EventHub {
    /// Register a forwarder for `webview`. `spawn` starts the task for the new id and returns
    /// its abort handle.
    pub fn subscribe(&self, webview: &str, spawn: impl FnOnce(u32) -> AbortHandle) -> u32 {
        let mut subscribers = self.lock();
        // Forwarders that ended on their own (dead channel) leave their entry behind.
        subscribers.retain(|_, s| !s.task.is_finished());
        let id = self.last_id.fetch_add(1, Ordering::Relaxed) + 1;
        subscribers.insert(
            id,
            Subscriber {
                webview: webview.to_string(),
                task: spawn(id),
            },
        );
        tracing::debug!(
            subscriber = id,
            webview,
            active = subscribers.len(),
            "event subscriber added"
        );
        id
    }

    /// Stop one forwarder. Unknown ids are ignored (it may have ended already).
    pub fn unsubscribe(&self, id: u32) {
        if let Some(subscriber) = self.lock().remove(&id) {
            subscriber.task.abort();
            tracing::debug!(subscriber = id, "event subscriber removed");
        }
    }

    /// Stop every forwarder of one webview: its document was replaced (reload, navigation)
    /// or it was closed, so the channels it created have nobody listening. Returns how many
    /// were stopped.
    pub fn drop_webview(&self, webview: &str) -> usize {
        let mut subscribers = self.lock();
        let before = subscribers.len();
        subscribers.retain(|_, s| {
            let stale = s.webview == webview;
            if stale {
                s.task.abort();
            }
            !stale
        });
        before - subscribers.len()
    }

    /// Stop everything (app exit).
    pub fn stop_all(&self) {
        for (_, subscriber) in self.lock().drain() {
            subscriber.task.abort();
        }
    }

    /// Forwarders that are still running.
    #[cfg(test)]
    pub fn active(&self) -> usize {
        self.lock()
            .values()
            .filter(|s| !s.task.is_finished())
            .count()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<u32, Subscriber>> {
        self.subscribers.lock().unwrap_or_else(|p| p.into_inner())
    }
}

// ───────────────────────────── forwarding ─────────────────────────────

/// Where batches go. A trait so the forwarder can be tested without a webview.
pub trait Sink: Send + 'static {
    /// `false` when the receiving side is gone.
    fn send(&self, batch: Vec<CoreEvent>) -> bool;
}

impl Sink for Channel<Vec<CoreEvent>> {
    fn send(&self, batch: Vec<CoreEvent>) -> bool {
        match Channel::send(self, batch) {
            Ok(()) => true,
            Err(e) => {
                tracing::debug!(error = %e, "event channel is closed");
                false
            }
        }
    }
}

/// The current state of the core as events, for a subscriber that lost some.
pub trait Resync: Send + Sync + 'static {
    /// `after_log_seq` is the highest device-log `seq` the subscriber already received.
    /// May block (it lists the serial ports).
    fn snapshot(&self, after_log_seq: u64) -> Vec<CoreEvent>;
}

impl Resync for Engine {
    fn snapshot(&self, after_log_seq: u64) -> Vec<CoreEvent> {
        let mut events = vec![CoreEvent::Settings {
            settings: self.get_settings(),
        }];
        match self.list_ports() {
            Ok(ports) => events.push(CoreEvent::Ports { ports }),
            Err(e) => tracing::debug!(error = %e, "resync: cannot list the serial ports"),
        }
        events.push(CoreEvent::McpStatus {
            status: self.mcp_status(),
        });
        events.extend(
            self.list_devices()
                .into_iter()
                .map(|device| CoreEvent::Device { device }),
        );
        events.extend(
            self.list_workers()
                .into_iter()
                .map(|worker| CoreEvent::Worker { worker }),
        );
        events.push(CoreEvent::Cell {
            cell: self.cell_state(),
        });
        let newest = self.log_query(LogQuery {
            limit: RESYNC_LOG_LINES,
            ..LogQuery::default()
        });
        events.extend(
            newest
                .lines
                .into_iter()
                .filter(|line| line.seq > after_log_seq)
                .map(|line| CoreEvent::Log { line }),
        );
        // Last: the UI answers a `project` event by reloading everything that belongs to the
        // project, which also removes devices and programs that are gone.
        events.push(CoreEvent::Project {
            project: self.project_info(),
        });
        events
    }
}

/// The batch being filled for one subscriber.
struct Batcher<S> {
    sink: S,
    batch: Vec<CoreEvent>,
    /// When the current (non-empty) batch must go out.
    deadline: Instant,
    /// Highest device-log `seq` handed to the sink so far.
    last_log_seq: u64,
}

impl<S: Sink> Batcher<S> {
    fn new(sink: S) -> Self {
        Self {
            sink,
            batch: Vec::new(),
            deadline: Instant::now(),
            last_log_seq: 0,
        }
    }

    /// Add one event; sends the batch when it is full. `false` when the sink is gone.
    fn push(&mut self, event: CoreEvent) -> bool {
        if self.batch.is_empty() {
            self.deadline = Instant::now() + FLUSH_INTERVAL;
        }
        if let CoreEvent::Log { line } = &event {
            self.last_log_seq = self.last_log_seq.max(line.seq);
        }
        self.batch.push(event);
        self.batch.len() < MAX_BATCH || self.flush()
    }

    /// Send what is collected. `false` when the sink is gone.
    fn flush(&mut self) -> bool {
        self.batch.is_empty() || self.sink.send(std::mem::take(&mut self.batch))
    }
}

/// Forward `rx` to `sink` until the sink is gone or the bus closes.
pub async fn forward<S: Sink>(
    id: u32,
    mut rx: broadcast::Receiver<CoreEvent>,
    sink: S,
    resync: Arc<dyn Resync>,
) {
    let mut out = Batcher::new(sink);
    loop {
        let received = if out.batch.is_empty() {
            // Idle: no timer runs while there is nothing to send.
            rx.recv().await
        } else {
            match tokio::time::timeout_at(out.deadline, rx.recv()).await {
                Ok(received) => received,
                Err(_) => {
                    if !out.flush() {
                        break;
                    }
                    continue;
                }
            }
        };
        let alive = match received {
            Ok(event) => out.push(event),
            Err(RecvError::Lagged(skipped)) => {
                tracing::warn!(
                    subscriber = id,
                    skipped,
                    "the UI event stream fell behind and lost events; resending the current state"
                );
                // What is still queued is older than the snapshot taken next: skip it.
                rx = rx.resubscribe();
                let source = resync.clone();
                let after = out.last_log_seq;
                match tokio::task::spawn_blocking(move || source.snapshot(after)).await {
                    Ok(snapshot) => snapshot.into_iter().all(|event| out.push(event)),
                    Err(e) => {
                        tracing::error!(subscriber = id, error = %e, "resync failed");
                        true
                    }
                }
            }
            Err(RecvError::Closed) => {
                out.flush();
                tracing::debug!(subscriber = id, "event bus closed; forwarder stops");
                return;
            }
        };
        if !alive {
            break;
        }
    }
    tracing::debug!(subscriber = id, "event channel closed; forwarder stops");
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltax_core::{CellState, LogDir, LogLine};
    use std::sync::atomic::AtomicBool;

    #[derive(Clone, Default)]
    struct VecSink {
        batches: Arc<Mutex<Vec<Vec<CoreEvent>>>>,
        closed: Arc<AtomicBool>,
    }

    impl VecSink {
        fn batches(&self) -> Vec<Vec<CoreEvent>> {
            self.batches.lock().unwrap().clone()
        }
        fn events(&self) -> Vec<CoreEvent> {
            self.batches().concat()
        }
        async fn wait_for(&self, events: usize) {
            tokio::time::timeout(Duration::from_secs(5), async {
                while self.events().len() < events {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
            })
            .await
            .expect("the events should arrive");
        }
    }

    impl Sink for VecSink {
        fn send(&self, batch: Vec<CoreEvent>) -> bool {
            if self.closed.load(Ordering::SeqCst) {
                return false;
            }
            self.batches.lock().unwrap().push(batch);
            true
        }
    }

    /// A resync source that answers with one recognisable event.
    struct Marker;

    impl Resync for Marker {
        fn snapshot(&self, after_log_seq: u64) -> Vec<CoreEvent> {
            vec![
                log(after_log_seq + 1000),
                CoreEvent::Cell {
                    cell: CellState::default(),
                },
            ]
        }
    }

    fn log(seq: u64) -> CoreEvent {
        CoreEvent::Log {
            line: LogLine {
                seq,
                ts: 0,
                device: None,
                dir: LogDir::Info,
                text: format!("line {seq}"),
                origin: None,
                command: None,
            },
        }
    }

    fn seq_of(event: &CoreEvent) -> Option<u64> {
        match event {
            CoreEvent::Log { line } => Some(line.seq),
            _ => None,
        }
    }

    fn spawn_forward(
        rx: broadcast::Receiver<CoreEvent>,
        sink: VecSink,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(forward(1, rx, sink, Arc::new(Marker)))
    }

    #[tokio::test]
    async fn a_burst_becomes_few_batches_in_order() {
        let (tx, rx) = broadcast::channel(16_384);
        let sink = VecSink::default();
        let total = MAX_BATCH as u64 * 3 + 10;
        for seq in 1..=total {
            tx.send(log(seq)).unwrap();
        }
        let task = spawn_forward(rx, sink.clone());
        sink.wait_for(total as usize).await;

        let batches = sink.batches();
        assert!(batches.len() <= 5, "{} batches", batches.len());
        assert!(batches
            .iter()
            .all(|b| !b.is_empty() && b.len() <= MAX_BATCH));
        let seqs: Vec<u64> = sink.events().iter().filter_map(seq_of).collect();
        assert_eq!(seqs, (1..=total).collect::<Vec<_>>());
        task.abort();
    }

    #[tokio::test]
    async fn a_single_event_is_flushed_by_the_timer() {
        let (tx, rx) = broadcast::channel(64);
        let sink = VecSink::default();
        let task = spawn_forward(rx, sink.clone());
        tokio::task::yield_now().await;
        tx.send(log(1)).unwrap();
        sink.wait_for(1).await;
        assert_eq!(sink.batches().len(), 1);
        // Nothing more is sent while the bus is quiet.
        tokio::time::sleep(FLUSH_INTERVAL * 4).await;
        assert_eq!(sink.batches().len(), 1);
        task.abort();
    }

    #[tokio::test]
    async fn the_rest_is_flushed_when_the_bus_closes() {
        let (tx, rx) = broadcast::channel(64);
        let sink = VecSink::default();
        tx.send(log(1)).unwrap();
        tx.send(log(2)).unwrap();
        drop(tx);
        forward(1, rx, sink.clone(), Arc::new(Marker)).await;
        assert_eq!(sink.events().len(), 2);
    }

    #[tokio::test]
    async fn a_lagging_subscriber_gets_the_current_state() {
        let (tx, rx) = broadcast::channel(4);
        // The subscriber is not reading yet: 10 events into a bus of 4 lose the oldest.
        for seq in 1..=10 {
            tx.send(log(seq)).unwrap();
        }
        let sink = VecSink::default();
        let task = spawn_forward(rx, sink.clone());
        sink.wait_for(2).await;
        // The stale backlog was skipped; the snapshot stands in for it.
        let events = sink.events();
        assert_eq!(seq_of(&events[0]), Some(1000), "{events:?}");
        assert!(matches!(events[1], CoreEvent::Cell { .. }));
        assert_eq!(events.len(), 2);

        // The stream goes on after the resync, and the next snapshot would start after the
        // log lines already sent.
        tx.send(log(2000)).unwrap();
        sink.wait_for(3).await;
        assert_eq!(seq_of(&sink.events()[2]), Some(2000));
        for seq in 2001..=2010 {
            tx.send(log(seq)).unwrap();
        }
        task.abort();
    }

    #[tokio::test]
    async fn resync_asks_for_log_lines_after_the_last_one_sent() {
        let (tx, rx) = broadcast::channel(4);
        let sink = VecSink::default();
        let task = spawn_forward(rx, sink.clone());
        tokio::task::yield_now().await;
        tx.send(log(7)).unwrap();
        sink.wait_for(1).await;
        // Overflow the bus in one go, before the forwarder runs again.
        for seq in 8..=20 {
            tx.send(log(seq)).unwrap();
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if sink
                    .events()
                    .iter()
                    .any(|e| matches!(e, CoreEvent::Cell { .. }))
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("a resync should happen");
        let events = sink.events();
        let cell = events
            .iter()
            .position(|e| matches!(e, CoreEvent::Cell { .. }))
            .unwrap();
        // `Marker` answers with seq = after + 1000, and `after` is the newest line sent so far.
        let marker = seq_of(&events[cell - 1]).unwrap();
        let before: u64 = events[..cell - 1].iter().filter_map(seq_of).max().unwrap();
        assert_eq!(marker, before + 1000, "{events:?}");
        task.abort();
    }

    #[tokio::test]
    async fn a_dead_sink_ends_the_forwarder() {
        let (tx, rx) = broadcast::channel(64);
        let sink = VecSink::default();
        sink.closed.store(true, Ordering::SeqCst);
        let task = spawn_forward(rx, sink);
        tx.send(log(1)).unwrap();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the forwarder should stop")
            .unwrap();
    }

    #[tokio::test]
    async fn the_hub_runs_and_stops_subscribers_independently() {
        let (tx, _) = broadcast::channel::<CoreEvent>(64);
        let hub = EventHub::default();
        let sinks: Vec<VecSink> = (0..3).map(|_| VecSink::default()).collect();
        let spawn = |sink: &VecSink| {
            let (rx, sink) = (tx.subscribe(), sink.clone());
            move |id| tokio::spawn(forward(id, rx, sink, Arc::new(Marker))).abort_handle()
        };
        let a = hub.subscribe("main", spawn(&sinks[0]));
        let b = hub.subscribe("main", spawn(&sinks[1]));
        let c = hub.subscribe("other", spawn(&sinks[2]));
        assert!(a != b && b != c && a != c);
        assert_eq!(hub.active(), 3);

        tx.send(log(1)).unwrap();
        for sink in &sinks {
            sink.wait_for(1).await;
        }

        // One subscriber leaves: the others keep receiving.
        hub.unsubscribe(a);
        hub.unsubscribe(a); // twice is fine
        tokio::time::sleep(Duration::from_millis(20)).await;
        tx.send(log(2)).unwrap();
        sinks[1].wait_for(2).await;
        sinks[2].wait_for(2).await;
        assert_eq!(sinks[0].events().len(), 1);

        // The "main" webview reloads: only its subscribers end.
        assert_eq!(hub.drop_webview("main"), 1);
        tokio::time::sleep(Duration::from_millis(20)).await;
        tx.send(log(3)).unwrap();
        sinks[2].wait_for(3).await;
        assert_eq!(sinks[1].events().len(), 2);
        assert_eq!(hub.active(), 1);

        hub.stop_all();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(hub.active(), 0);
        assert_eq!(
            tx.receiver_count(),
            0,
            "every forwarder dropped its receiver"
        );
    }

    #[tokio::test]
    async fn the_hub_forgets_forwarders_that_ended_on_their_own() {
        let (tx, _) = broadcast::channel::<CoreEvent>(64);
        let hub = EventHub::default();
        let dead = VecSink::default();
        dead.closed.store(true, Ordering::SeqCst);
        let rx = tx.subscribe();
        hub.subscribe("main", move |id| {
            tokio::spawn(forward(id, rx, dead, Arc::new(Marker))).abort_handle()
        });
        tx.send(log(1)).unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while hub.active() > 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("the forwarder should stop");
        let rx = tx.subscribe();
        hub.subscribe("main", move |id| {
            tokio::spawn(forward(id, rx, VecSink::default(), Arc::new(Marker))).abort_handle()
        });
        assert_eq!(hub.lock().len(), 1, "the finished entry was pruned");
        hub.stop_all();
    }
}
