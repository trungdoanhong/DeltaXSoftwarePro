//! Worker supervision: start, stop, final state, and the cell's `begin_auto`/`end_auto`.

use super::interp::{Interp, Outcome};
use super::started::Started;
use super::{Reporter, Signal};
use crate::analyzer::analyze_with;
use crate::halt::Halt;
use crate::points;
use crate::program::compile;
use crate::{RunRequest, RuntimeContext};
use deltax_contract::*;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::task::{AbortHandle, JoinHandle};
use tokio::time::Instant;

/// A stop is final within this time, whatever the worker is doing.
const STOP_LIMIT: Duration = Duration::from_millis(2000);
/// The last part of that time is for a worker that did not react: its task is cancelled.
const ABANDON_GRACE: Duration = Duration::from_millis(300);
/// After a cancelled device command: time for the reason (stop or cell fault) to show.
const CANCEL_GRACE: Duration = Duration::from_millis(50);

pub(crate) struct Entry {
    reporter: Arc<Reporter>,
    signal: watch::Sender<Signal>,
    done: watch::Receiver<bool>,
    abort: Mutex<Option<AbortHandle>>,
    started: Arc<Started>,
}

pub(crate) struct PoolState {
    workers: Mutex<HashMap<ProgramId, Arc<Entry>>>,
}

/// Calls `end_auto` when the worker ends, however it ends.
struct AutoGuard {
    cell: Arc<dyn CellGate>,
    program: ProgramId,
}

impl Drop for AutoGuard {
    fn drop(&mut self) {
        self.cell.end_auto(&self.program);
    }
}

pub(crate) struct Pool {
    ctx: RuntimeContext,
    state: Arc<PoolState>,
    listener: JoinHandle<()>,
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

fn diagnostic(code: &str, line: u32, message: String) -> Diagnostic {
    Diagnostic {
        code: code.to_string(),
        severity: Severity::Error,
        line: line.max(1),
        column: 1,
        end_column: None,
        message,
    }
}

/// The text of a runtime error. It does not start with the line: the diagnostic carries the
/// line on its own and every place that shows it (the program banner, the output, the AI
/// tools) puts the line in front, so the text would say it twice.
fn runtime_message(detail: &str, device: Option<(&str, &str)>, trace: &str) -> String {
    let mut message = detail.to_string();
    if let Some((device, command)) = device {
        message.push_str(&format!(" Device: {device}; command: {command}."));
    }
    if !trace.is_empty() {
        message.push_str(&format!(" Call stack: {trace}."));
    }
    message
}

pub(crate) fn extension_names(ctx: &RuntimeContext) -> Vec<String> {
    let mut names: Vec<String> = ctx
        .extensions
        .iter()
        .flat_map(|e| e.names())
        .map(|n| n.to_ascii_lowercase())
        .collect();
    names.sort();
    names.dedup();
    names
}

impl Pool {
    /// Must be called inside a tokio runtime.
    pub fn new(ctx: RuntimeContext) -> Self {
        let state = Arc::new(PoolState {
            workers: Mutex::new(HashMap::new()),
        });
        let listener = spawn_cell_listener(Arc::downgrade(&state), &ctx);
        Pool {
            ctx,
            state,
            listener,
        }
    }

    pub fn start(&self, request: RunRequest) -> Result<WorkerInfo> {
        let RunRequest {
            program,
            source,
            revision,
            default_device,
            from_line,
            checked,
        } = request;
        let (signal_tx, signal_rx) = watch::channel(Signal::None);
        let (done_tx, done_rx) = watch::channel(false);
        let reporter = Reporter::new(
            self.ctx.bus.clone(),
            WorkerInfo {
                program: program.clone(),
                state: WorkerState::Validating,
                line: None,
                revision: Some(revision),
                started_at: Some(now_ms()),
                finished_at: None,
                error: None,
            },
        );
        let entry = Arc::new(Entry {
            reporter: reporter.clone(),
            signal: signal_tx,
            done: done_rx,
            abort: Mutex::new(None),
            started: Started::new(self.ctx.devices.clone(), program.clone()),
        });
        {
            let mut workers = self.state.workers.lock();
            if let Some(existing) = workers.get(&program) {
                if existing.reporter.snapshot().state.is_active() {
                    return Err(Error::new(
                        ErrorCode::Busy,
                        format!("GSR1001: program '{program}' is already running."),
                    ));
                }
            }
            workers.insert(program.clone(), entry.clone());
        }
        reporter.announce();

        let extensions = extension_names(&self.ctx);
        let analysis = analyze_with(&source, &extensions);
        let errors = analysis
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();
        if let Some(first) = analysis
            .diagnostics
            .iter()
            .find(|d| d.severity == Severity::Error)
        {
            let warnings = analysis
                .diagnostics
                .iter()
                .filter(|d| d.severity == Severity::Warning)
                .count();
            let message = format!(
                "Validation failed: {errors} error(s), {warnings} warning(s). Line {}: {}",
                first.line, first.message
            );
            reporter.output(OutputLevel::Error, Some(first.line), message.clone());
            reporter.finish(WorkerState::Failed, Some(first.line), Some(first.clone()));
            let _ = done_tx.send(true);
            return Err(Error::new(ErrorCode::ScriptInvalid, message));
        }

        let compiled = Arc::new(compile(&source, &extensions));
        let start_line = from_line.map_or(0, |line| line.saturating_sub(1) as usize);
        let stored = self.ctx.vars.list(None);
        let stored = stored.into_iter().map(|e| (e.name.clone(), e)).collect();
        if let Some((line, message)) = points::trouble(&compiled, start_line, &stored) {
            reporter.output(OutputLevel::Error, Some(line), message.clone());
            reporter.finish(
                WorkerState::Failed,
                Some(line),
                Some(diagnostic("GSR1008", line, message.clone())),
            );
            let _ = done_tx.send(true);
            return Err(Error::new(
                ErrorCode::ScriptInvalid,
                format!("Line {line}: {message}"),
            ));
        }

        if let Err(error) = self.ctx.cell.begin_auto(&program) {
            let message = format!("The program was not started: {}", error.message);
            reporter.output(OutputLevel::Error, None, message.clone());
            reporter.finish(
                WorkerState::Failed,
                None,
                Some(diagnostic("GSR1007", 1, message)),
            );
            let _ = done_tx.send(true);
            return Err(error);
        }
        // From here on the guard owns `end_auto`.
        let guard = AutoGuard {
            cell: self.ctx.cell.clone(),
            program: program.clone(),
        };

        let interp = Interp::new(
            self.ctx.clone(),
            compiled,
            default_device.as_deref(),
            start_line,
            signal_rx,
            reporter.clone(),
            entry.started.clone(),
        )
        .with_check(checked);
        reporter.set_state(WorkerState::Running);
        let snapshot = reporter.snapshot();

        let ctx = self.ctx.clone();
        let supervised = entry.clone();
        tokio::spawn(async move {
            let guard = guard;
            // The interpreter runs in its own task so that a panic or an abort cannot skip
            // the bookkeeping below.
            let task = tokio::spawn(interp.run());
            *supervised.abort.lock() = Some(task.abort_handle());
            let (state, line, error) = match task.await {
                Ok(outcome) => conclude(&ctx, &program, &supervised, outcome).await,
                Err(join) if join.is_cancelled() => {
                    let line = supervised.reporter.snapshot().line;
                    (WorkerState::Failed, line, Some(abandoned(line)))
                }
                Err(_) => {
                    let line = supervised.reporter.snapshot().line;
                    (
                        WorkerState::Failed,
                        line,
                        Some(diagnostic(
                            "GSR1099",
                            line.unwrap_or(1),
                            "Internal error: the interpreter ended unexpectedly.".to_string(),
                        )),
                    )
                }
            };
            // Whatever ended the program early, a panic and an abort included. After a fault
            // the cell has stopped every device itself.
            if state == WorkerState::Completed || ctx.cell.state().mode == CellMode::Faulted {
                supervised.started.clear();
            } else {
                supervised.started.stop().await;
            }
            drop(guard);
            // Nothing is reported twice for a worker the pool already gave up on.
            if supervised.reporter.snapshot().state.is_active() {
                if let Some(error) = &error {
                    supervised
                        .reporter
                        .output(OutputLevel::Error, line, error.message.clone());
                }
                supervised.reporter.finish(state, line, error);
            }
            let _ = done_tx.send(true);
        });
        Ok(snapshot)
    }

    pub fn finish_program(&self, program: &str) -> Result<()> {
        let entry = self
            .state
            .workers
            .lock()
            .get(program)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("worker '{program}'")))?;
        if entry.reporter.snapshot().state.is_active() {
            entry.signal.send_if_modified(|signal| {
                if *signal != Signal::None {
                    return false;
                }
                *signal = Signal::Finish;
                true
            });
            entry.reporter.set_stopping();
        }
        Ok(())
    }

    pub async fn stop(&self, program: &str) -> Result<WorkerInfo> {
        let entry = self
            .state
            .workers
            .lock()
            .get(program)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("worker '{program}'")))?;
        request_stop(&entry);
        await_stop(&entry, Instant::now() + STOP_LIMIT).await;
        Ok(entry.reporter.snapshot())
    }

    pub async fn stop_all(&self) {
        let entries: Vec<Arc<Entry>> = self.state.workers.lock().values().cloned().collect();
        for entry in &entries {
            request_stop(entry);
        }
        let deadline = Instant::now() + STOP_LIMIT;
        for entry in &entries {
            await_stop(entry, deadline).await;
        }
    }

    pub fn list(&self) -> Vec<WorkerInfo> {
        let mut workers: Vec<WorkerInfo> = self
            .state
            .workers
            .lock()
            .values()
            .map(|entry| entry.reporter.snapshot())
            .collect();
        workers.sort_by(|a, b| a.program.cmp(&b.program));
        workers
    }

    pub fn get(&self, program: &str) -> Option<WorkerInfo> {
        self.state
            .workers
            .lock()
            .get(program)
            .map(|entry| entry.reporter.snapshot())
    }

    pub fn forget(&self, program: &str) {
        let mut workers = self.state.workers.lock();
        if workers
            .get(program)
            .is_some_and(|entry| !entry.reporter.snapshot().state.is_active())
        {
            workers.remove(program);
        }
    }
}

fn request_stop(entry: &Entry) {
    if !entry.reporter.snapshot().state.is_active() {
        return;
    }
    entry.reporter.set_stopping();
    entry.signal.send_if_modified(|signal| {
        if matches!(*signal, Signal::None | Signal::Finish) {
            *signal = Signal::Stop;
            true
        } else {
            false
        }
    });
}

/// Wait until the worker ended. `deadline` is the stop request plus [`STOP_LIMIT`].
async fn await_stop(entry: &Entry, deadline: Instant) {
    let mut done = entry.done.clone();
    let cooperative = deadline - ABANDON_GRACE;
    if tokio::time::timeout_at(cooperative, done.wait_for(|finished| *finished))
        .await
        .is_ok()
    {
        return;
    }
    // The worker did not react: abandon it. Its supervisor still reports the end.
    let handle = entry.abort.lock().take();
    if let Some(handle) = handle {
        handle.abort();
    }
    if tokio::time::timeout_at(deadline, done.wait_for(|finished| *finished))
        .await
        .is_ok()
    {
        return;
    }
    // The task is stuck where it cannot even be cancelled. The stop is reported now;
    // `end_auto` follows when the task really ends.
    let started = entry.started.clone();
    tokio::spawn(async move { started.stop().await });
    let line = entry.reporter.snapshot().line;
    let error = abandoned(line);
    entry
        .reporter
        .output(OutputLevel::Error, line, error.message.clone());
    entry
        .reporter
        .finish(WorkerState::Failed, line, Some(error));
}

fn abandoned(line: Option<u32>) -> Diagnostic {
    let message = format!(
        "The program did not stop within {} ms and was abandoned.",
        STOP_LIMIT.as_millis()
    );
    diagnostic("GSR1006", line.unwrap_or(1), message)
}

/// Turn the interpreter's outcome into the worker's final state.
async fn conclude(
    ctx: &RuntimeContext,
    program: &str,
    entry: &Entry,
    outcome: Outcome,
) -> (WorkerState, Option<u32>, Option<Diagnostic>) {
    let line = outcome.line;
    let cell_faulted = || {
        ctx.cell.state().mode == CellMode::Faulted || *entry.signal.borrow() == Signal::CellFault
    };
    let by_cell = |detail: &str| {
        let reason = ctx
            .cell
            .state()
            .fault
            .map(|fault| format!(" ({})", fault.message))
            .unwrap_or_default();
        (
            WorkerState::Faulted,
            Some(line),
            Some(diagnostic(
                "GSR1005",
                line,
                runtime_message(&format!("{detail}{reason}"), None, &outcome.trace),
            )),
        )
    };
    // A fault this worker is the first to see is reported to the cell; one the cell already
    // knows is not raised twice.
    // A cell fault has no line of its own, so its text names the line.
    let raise = |code: ErrorCode, message: &str, device: Option<&str>| {
        if cell_faulted() {
            return;
        }
        ctx.cell.raise_fault(CellFault {
            code,
            message: format!("Line {line}: {message}"),
            device: device.map(str::to_string),
            program: Some(program.to_string()),
            at: now_ms(),
        });
    };
    let Some(halt) = outcome.halt else {
        return (WorkerState::Completed, Some(line), None);
    };
    match halt {
        Halt::Stopped => {
            entry
                .reporter
                .output(OutputLevel::Info, Some(line), "Program stopped.");
            (WorkerState::Idle, Some(line), None)
        }
        Halt::CellFaulted => by_cell("The cell faulted; the program was stopped."),
        Halt::Error(detail) => (
            WorkerState::Failed,
            Some(line),
            Some(diagnostic(
                "GSR1002",
                line,
                runtime_message(&detail, None, &outcome.trace),
            )),
        ),
        Halt::Device {
            error,
            device,
            command,
        } => match error.code {
            ErrorCode::Cancelled => {
                // A cancelled command is a stop, unless the cell faulted underneath it.
                if *entry.signal.borrow() == Signal::None && !cell_faulted() {
                    tokio::time::sleep(CANCEL_GRACE).await;
                }
                if cell_faulted() {
                    by_cell("The cell faulted; the pending device command was cancelled.")
                } else {
                    entry
                        .reporter
                        .output(OutputLevel::Info, Some(line), "Program stopped.");
                    (WorkerState::Idle, Some(line), None)
                }
            }
            ErrorCode::Timeout
            | ErrorCode::Disconnected
            | ErrorCode::Quarantined
            | ErrorCode::CellFaulted => {
                let message =
                    runtime_message(&error.message, Some((&device, &command)), &outcome.trace);
                if matches!(error.code, ErrorCode::Timeout | ErrorCode::Disconnected) {
                    raise(error.code, &message, Some(&device));
                }
                (
                    WorkerState::Faulted,
                    Some(line),
                    Some(diagnostic("GSR1004", line, message)),
                )
            }
            _ => (
                WorkerState::Failed,
                Some(line),
                Some(diagnostic(
                    "GSR1003",
                    line,
                    runtime_message(&error.message, Some((&device, &command)), &outcome.trace),
                )),
            ),
        },
        Halt::Extension { error, name } => {
            let message = runtime_message(
                &format!("{name} failed: {}", error.message),
                None,
                &outcome.trace,
            );
            match error.code {
                ErrorCode::Cancelled => (WorkerState::Idle, Some(line), None),
                ErrorCode::Quarantined | ErrorCode::CellFaulted => (
                    WorkerState::Faulted,
                    Some(line),
                    Some(diagnostic("GSR1004", line, message)),
                ),
                // A camera that sends no picture (or any other extension that times out or
                // loses its link) moves nothing: it ends this program, not the cell. Devices
                // an extension drives fault the cell themselves when they stop answering.
                _ => (
                    WorkerState::Failed,
                    Some(line),
                    Some(diagnostic("GSR1002", line, message)),
                ),
            }
        }
    }
}

/// When the cell faults, every running worker must end, whatever it is waiting for.
fn spawn_cell_listener(state: Weak<PoolState>, ctx: &RuntimeContext) -> JoinHandle<()> {
    let mut events = ctx.bus.subscribe();
    let cell = ctx.cell.clone();
    tokio::spawn(async move {
        loop {
            let faulted = match events.recv().await {
                Ok(CoreEvent::Cell { cell }) => cell.mode == CellMode::Faulted,
                Ok(_) => false,
                Err(RecvError::Lagged(_)) => cell.state().mode == CellMode::Faulted,
                Err(RecvError::Closed) => break,
            };
            // The announcement may be old news (the cell was reset since): the cell itself
            // has the last word.
            if !faulted || cell.state().mode != CellMode::Faulted {
                continue;
            }
            let Some(state) = state.upgrade() else {
                break;
            };
            let entries: Vec<Arc<Entry>> = state.workers.lock().values().cloned().collect();
            for entry in entries {
                if entry.reporter.snapshot().state.is_active() {
                    entry
                        .signal
                        .send_modify(|signal| *signal = Signal::CellFault);
                }
            }
        }
    })
}
