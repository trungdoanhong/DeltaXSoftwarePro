//! Running programs: one interpreter task per program, supervised by the worker pool.

pub(crate) mod interp;
pub(crate) mod pool;
pub(crate) mod started;

use deltax_contract::*;
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::Instant;

/// Line-only updates are published at most this often.
const LINE_EVENT_INTERVAL: Duration = Duration::from_millis(33);

/// What the pool asks of a running interpreter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Signal {
    None,
    /// End the program without interrupting a finite robot move.
    Finish,
    /// The operator stopped the program.
    Stop,
    /// The cell faulted for a reason outside this program. Wins over `Stop`.
    CellFault,
}

/// While a program waits, the cell is asked this often whether it faulted. The pool also
/// signals a fault as soon as the cell announces it; asking covers a missed announcement.
const CELL_POLL: Duration = Duration::from_millis(100);

/// Resolve when the wait in progress must end: the pool signalled a stop or a cell fault, or
/// the cell turns out to be faulted. A dropped pool counts as a stop.
pub(crate) async fn interrupted(
    signal: &mut watch::Receiver<Signal>,
    cell: &Arc<dyn CellGate>,
    wait_for_ack: bool,
) -> Signal {
    loop {
        let current = *signal.borrow_and_update();
        if current != Signal::None && !(wait_for_ack && current == Signal::Finish) {
            return current;
        }
        if cell.state().mode == CellMode::Faulted {
            return Signal::CellFault;
        }
        tokio::select! {
            changed = signal.changed() => {
                if changed.is_err() {
                    return Signal::Stop;
                }
            }
            _ = tokio::time::sleep(CELL_POLL) => {}
        }
    }
}

struct Report {
    info: WorkerInfo,
    last_event: Option<Instant>,
    finished: bool,
}

/// Owns a worker's public snapshot and publishes its changes.
pub(crate) struct Reporter {
    bus: Bus,
    report: Mutex<Report>,
}

impl Reporter {
    pub fn new(bus: Bus, info: WorkerInfo) -> Arc<Self> {
        Arc::new(Reporter {
            bus,
            report: Mutex::new(Report {
                info,
                last_event: None,
                finished: false,
            }),
        })
    }

    pub fn snapshot(&self) -> WorkerInfo {
        self.report.lock().info.clone()
    }

    fn publish(&self, worker: WorkerInfo) {
        self.bus.emit(CoreEvent::Worker { worker });
    }

    /// Publish the current snapshot unconditionally.
    pub fn announce(&self) {
        let worker = {
            let mut report = self.report.lock();
            report.last_event = Some(Instant::now());
            report.info.clone()
        };
        self.publish(worker);
    }

    /// The interpreter moved to another line. Published at a limited rate.
    pub fn set_line(&self, line: u32) {
        let worker = {
            let mut report = self.report.lock();
            if report.finished || report.info.line == Some(line) {
                return;
            }
            report.info.line = Some(line);
            let now = Instant::now();
            let due = report
                .last_event
                .is_none_or(|last| now.duration_since(last) >= LINE_EVENT_INTERVAL);
            if !due {
                return;
            }
            report.last_event = Some(now);
            report.info.clone()
        };
        self.publish(worker);
    }

    /// The interpreter changed what it is doing. Ignored once the program is stopping.
    pub fn set_state(&self, state: WorkerState) {
        let worker = {
            let mut report = self.report.lock();
            if report.finished
                || report.info.state == state
                || report.info.state == WorkerState::Stopping
            {
                return;
            }
            report.info.state = state;
            report.last_event = Some(Instant::now());
            report.info.clone()
        };
        self.publish(worker);
    }

    /// A stop was requested.
    pub fn set_stopping(&self) {
        let worker = {
            let mut report = self.report.lock();
            if report.finished || report.info.state == WorkerState::Stopping {
                return;
            }
            report.info.state = WorkerState::Stopping;
            report.last_event = Some(Instant::now());
            report.info.clone()
        };
        self.publish(worker);
    }

    /// The program ended. Always published; nothing changes afterwards.
    pub fn finish(&self, state: WorkerState, line: Option<u32>, error: Option<Diagnostic>) {
        let worker = {
            let mut report = self.report.lock();
            if report.finished {
                return;
            }
            report.finished = true;
            report.info.state = state;
            if line.is_some() {
                report.info.line = line;
            }
            report.info.error = error;
            report.info.finished_at = Some(now_ms());
            report.info.clone()
        };
        self.publish(worker);
    }

    pub fn output(&self, level: OutputLevel, line: Option<u32>, text: impl Into<String>) {
        let program = self.report.lock().info.program.clone();
        self.bus.emit(CoreEvent::WorkerOutput {
            output: WorkerOutput {
                program,
                ts: now_ms(),
                level,
                line,
                text: text.into(),
            },
        });
    }
}
