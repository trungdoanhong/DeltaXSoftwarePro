//! The last output lines of every program run.
//!
//! The engine publishes program output (`PRINT`, runtime messages) only as events. A tool
//! that asks "what did the program print?" after the fact needs them kept somewhere, so one
//! listener per engine keeps the tail of each program's latest run.

use deltax_core::{CoreEvent, ProgramId, WorkerOutput};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use tokio::sync::broadcast::{error::RecvError, Receiver};

/// Lines kept per program.
const KEEP_LINES: usize = 500;

#[derive(Default)]
struct Run {
    /// `started_at` of the run the lines belong to.
    started_at: Option<u64>,
    lines: VecDeque<WorkerOutput>,
    /// Lines of this run that fell out of the buffer.
    dropped: u64,
    /// `finished_at` of the run once its end was seen.
    finished_at: Option<u64>,
}

/// What a program printed in its latest run.
pub(crate) struct OutputTail {
    /// Oldest first.
    pub lines: Vec<WorkerOutput>,
    /// Output lines of the run that are not in `lines`.
    pub earlier: u64,
}

#[derive(Default)]
pub(crate) struct OutputTap {
    runs: Mutex<HashMap<ProgramId, Run>>,
}

impl OutputTap {
    /// Start listening on `events`. The listener ends when the engine is dropped. Must be
    /// called inside a tokio runtime.
    pub(crate) fn spawn(mut events: Receiver<CoreEvent>) -> Arc<Self> {
        let tap = Arc::new(Self::default());
        let weak = Arc::downgrade(&tap);
        tokio::spawn(async move {
            loop {
                let event = match events.recv().await {
                    Ok(event) => event,
                    // Missed events only cost some output lines.
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                };
                let Some(tap) = weak.upgrade() else { break };
                tap.record(&event);
            }
        });
        tap
    }

    fn record(&self, event: &CoreEvent) {
        match event {
            CoreEvent::Worker { worker } => {
                let mut runs = self.runs.lock();
                let run = runs.entry(worker.program.clone()).or_default();
                // A new run starts with a clean page.
                if worker.started_at.is_some() && run.started_at != worker.started_at {
                    *run = Run {
                        started_at: worker.started_at,
                        ..Run::default()
                    };
                }
                if worker.finished_at.is_some() {
                    run.finished_at = worker.finished_at;
                }
            }
            CoreEvent::WorkerOutput { output } => {
                let mut runs = self.runs.lock();
                let run = runs.entry(output.program.clone()).or_default();
                if run.lines.len() >= KEEP_LINES {
                    run.lines.pop_front();
                    run.dropped += 1;
                }
                run.lines.push_back(output.clone());
            }
            CoreEvent::ProgramRemoved { id } => {
                self.runs.lock().remove(id);
            }
            // Another project: its programs are other programs, even with the same ids.
            CoreEvent::Project { .. } => self.runs.lock().clear(),
            _ => {}
        }
    }

    /// Wait (briefly) until this listener has seen the end of the run that finished at
    /// `finished_at`, so that its output is complete. Events reach every listener in the
    /// same order, but not at the same moment.
    pub(crate) async fn settle(&self, program: &str, finished_at: u64) {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(1);
        while tokio::time::Instant::now() < deadline {
            let seen = self
                .runs
                .lock()
                .get(program)
                .is_some_and(|run| run.finished_at >= Some(finished_at));
            if seen {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    /// The last `max` output lines of the program's latest run.
    pub(crate) fn tail(&self, program: &str, max: usize) -> OutputTail {
        let runs = self.runs.lock();
        let Some(run) = runs.get(program) else {
            return OutputTail {
                lines: Vec::new(),
                earlier: 0,
            };
        };
        let skip = run.lines.len().saturating_sub(max);
        OutputTail {
            lines: run.lines.iter().skip(skip).cloned().collect(),
            earlier: run.dropped + skip as u64,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltax_core::{OutputLevel, WorkerInfo, WorkerState};

    fn worker(program: &str, started_at: u64) -> CoreEvent {
        CoreEvent::Worker {
            worker: WorkerInfo {
                program: program.into(),
                state: WorkerState::Running,
                line: None,
                revision: Some(1),
                started_at: Some(started_at),
                finished_at: None,
                error: None,
            },
        }
    }

    fn output(program: &str, text: &str) -> CoreEvent {
        CoreEvent::WorkerOutput {
            output: WorkerOutput {
                program: program.into(),
                ts: 0,
                level: OutputLevel::Print,
                line: None,
                text: text.into(),
            },
        }
    }

    fn texts(tail: &OutputTail) -> Vec<&str> {
        tail.lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn keeps_the_tail_of_the_latest_run_per_program() {
        let tap = OutputTap::default();
        tap.record(&worker("a", 1));
        tap.record(&output("a", "one"));
        tap.record(&output("b", "other"));
        tap.record(&output("a", "two"));
        // More events of the same run do not clear anything.
        tap.record(&worker("a", 1));
        assert_eq!(texts(&tap.tail("a", 10)), ["one", "two"]);
        let last = tap.tail("a", 1);
        assert_eq!(texts(&last), ["two"]);
        assert_eq!(last.earlier, 1);
        assert_eq!(texts(&tap.tail("b", 10)), ["other"]);
        assert!(tap.tail("never-ran", 10).lines.is_empty());

        // A new run of the same program starts clean.
        tap.record(&worker("a", 2));
        assert!(tap.tail("a", 10).lines.is_empty());
        tap.record(&output("a", "again"));
        assert_eq!(texts(&tap.tail("a", 10)), ["again"]);

        tap.record(&CoreEvent::ProgramRemoved { id: "a".into() });
        assert!(tap.tail("a", 10).lines.is_empty());
    }

    #[test]
    fn the_buffer_is_bounded() {
        let tap = OutputTap::default();
        tap.record(&worker("a", 1));
        for i in 0..(KEEP_LINES + 25) {
            tap.record(&output("a", &i.to_string()));
        }
        let tail = tap.tail("a", 3);
        assert_eq!(tail.lines.len(), 3);
        assert_eq!(tail.lines[2].text, (KEEP_LINES + 24).to_string());
        assert_eq!(tail.earlier, 25 + KEEP_LINES as u64 - 3);
    }
}
