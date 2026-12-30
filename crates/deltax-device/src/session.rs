//! One session task per connected device. It owns the link, is the only writer to it, and
//! drives the device's [`Protocol`]:
//!
//! ```text
//! open link ─▶ handshake (3–4 s max) ─▶ identity queries ─▶ connect lines ─▶ Connected
//!                                                                                  │
//!      ┌───────────────────────────────────────────────────────────────────────────┘
//!      ▼
//!  serve: stop request? ─▶ write the stop lines, settle window
//!         nothing in flight? ─▶ take the next queued command, write it
//!         wait for: a line │ the deadline of the command in flight │ a wake-up
//! ```
//!
//! Faults raised here (safety rules 2 and 3): a command that gets no completion in time
//! and a link that drops with a command on the wire both cancel the queue, quarantine the
//! device and fault the cell. Nothing is ever written a second time.
//!
//! Also here: `probe` (handshakes on an unknown link) — it has no device and no session.

use crate::broker::{cancelled, is_immediate, Core, Dev, Finished, Live, Pending, Settle};
use crate::shared::Shared;
use crate::tuning::{
    ABORT_WAIT, CLOSE_TIMEOUT, DISCONNECT_WAIT, HANDSHAKE_BUDGET, HANDSHAKE_DRAIN,
    HANDSHAKE_RETRY_EVERY, HANDSHAKE_TRY_MAX, HANDSHAKE_TRY_MIN, OPEN_TIMEOUT,
    SERIAL_HANDSHAKE_BUDGET, SETTLE_MAX, SETTLE_QUIET, WRITE_TIMEOUT,
};
use deltax_contract::{
    now_ms, CellFault, CommandClass, CommandId, CommandOrigin, CommandState, Completion,
    ConnectionState, DeviceIdentity, DeviceInfo, Error, ErrorCode, LineClass, LinkConfig,
    LinkEvent, LogDir, OpenLink, Outgoing, ProbeResult, ProbeStep, Protocol, Result,
};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::{timeout, Instant};

/// Why a session ended.
enum End {
    /// Asked for: `disconnect`, `remove`, `replace_all`, `shutdown`.
    Closed,
    /// The connect sequence failed; the device never was Connected.
    Failed(Error),
    /// The link dropped, or a write failed, while Connected.
    Lost(Error),
    /// Somebody else already ended this session: touch nothing.
    Superseded,
}

/// What the session task can wake up for.
enum Ev {
    Line(String, u64),
    Closed(Option<Error>),
    Deadline,
    Woken,
}

/// What the session task does next (decided under the device lock).
enum Step {
    Exit(End),
    /// Write the stop lines; `settle` = wait for a quiet line afterwards even when there
    /// are no stop lines (a cancelled command's reply may still come).
    Stop {
        seq: u64,
        origin: CommandOrigin,
        settle: bool,
    },
    /// Write this line: it is the command in flight now.
    Send {
        id: CommandId,
        line: String,
        /// Bytes written right after the line (see `Outgoing::payload`).
        payload: Option<Vec<u8>>,
        immediate: bool,
    },
    Wait(Option<Instant>),
    /// Write the beat of the command in flight (`Protocol::keep_alive`).
    Beat(String),
    /// A deadline has passed: the settle window is over or the command timed out.
    Expired,
}

fn superseded() -> Error {
    cancelled("cancelled: the session was closed")
}

fn close_requested_error() -> Error {
    cancelled("cancelled: disconnect requested")
}

/// A link failure as the error recorded on commands and devices.
fn lost(cause: &Error) -> Error {
    Error::new(
        ErrorCode::Disconnected,
        format!("the link was lost: {}", cause.message),
    )
}

fn lost_reason(reason: Option<Error>) -> Error {
    match reason {
        Some(e) => lost(&e),
        None => Error::new(ErrorCode::Disconnected, "the link was closed"),
    }
}

/// Write a command's line and the bytes that follow it, if any.
async fn write_command(link: &OpenLink, line: &str, payload: Option<&[u8]>) -> Result<()> {
    write_line(link, line).await?;
    let Some(bytes) = payload else {
        return Ok(());
    };
    match timeout(WRITE_TIMEOUT, link.tx.send_bytes(bytes)).await {
        Ok(result) => result,
        Err(_) => Err(Error::new(
            ErrorCode::Timeout,
            format!("writing took longer than {} ms", WRITE_TIMEOUT.as_millis()),
        )),
    }
}

async fn write_line(link: &OpenLink, line: &str) -> Result<()> {
    match timeout(WRITE_TIMEOUT, link.tx.send_line(line)).await {
        Ok(result) => result,
        Err(_) => Err(Error::new(
            ErrorCode::Timeout,
            format!("writing took longer than {} ms", WRITE_TIMEOUT.as_millis()),
        )),
    }
}

async fn close_link(link: OpenLink) {
    let _ = timeout(CLOSE_TIMEOUT, link.tx.close()).await;
}

async fn sleep_until_opt(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

fn link_event(event: Option<LinkEvent>) -> Ev {
    match event {
        Some(LinkEvent::Line { text, at }) => Ev::Line(text, at),
        Some(LinkEvent::Closed { reason }) => Ev::Closed(reason),
        None => Ev::Closed(None),
    }
}

struct Session {
    shared: Arc<Shared>,
    dev: Arc<Dev>,
    epoch: u64,
    protocol: Arc<dyn Protocol>,
}

/// Ends the session's bookkeeping when the task dies without doing it itself (it was
/// aborted after a stuck link, or protocol code panicked).
struct Abandon<'a> {
    session: &'a Session,
    armed: bool,
}

impl Drop for Abandon<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.session.abandon();
        }
    }
}

impl Session {
    /// Run `f` under the device lock if this session is still the device's session.
    fn locked<R>(&self, f: impl FnOnce(&mut Core) -> R) -> Option<R> {
        let mut core = self.dev.core.lock();
        match &core.live {
            Some(live) if live.epoch == self.epoch => Some(f(&mut core)),
            _ => None,
        }
    }

    fn close_requested(&self) -> bool {
        self.locked(|core| core.live.as_ref().is_some_and(|l| l.close_requested))
            .unwrap_or(true)
    }

    fn note(&self, dir: LogDir, text: &str) {
        self.shared.log(Some(&self.dev.id), dir, text, None, None);
    }

    async fn next(&self, link: &mut OpenLink, deadline: Option<Instant>) -> Ev {
        tokio::select! {
            biased;
            _ = self.dev.wake.notified() => Ev::Woken,
            event = link.rx.recv() => link_event(event),
            _ = sleep_until_opt(deadline) => Ev::Deadline,
        }
    }

    // ── life cycle ──

    async fn run(self, ready: oneshot::Sender<Result<()>>) {
        let mut abandon = Abandon {
            session: &self,
            armed: true,
        };
        let mut link = match self.open().await {
            Ok(link) => link,
            Err(e) => {
                self.wind_down(&self.connect_failure(&e));
                self.release();
                abandon.armed = false;
                let _ = ready.send(Err(e));
                return;
            }
        };
        if let Err(e) = self.establish(&mut link).await {
            self.wind_down(&self.connect_failure(&e));
            close_link(link).await;
            self.release();
            abandon.armed = false;
            let _ = ready.send(Err(e));
            return;
        }
        let _ = ready.send(Ok(()));
        let end = self.serve(&mut link).await;
        self.wind_down(&end);
        close_link(link).await;
        self.release();
        abandon.armed = false;
    }

    /// A failed connect is a failure, unless it failed because it was called off.
    fn connect_failure(&self, error: &Error) -> End {
        match self.locked(|core| core.live.as_ref().is_some_and(|l| l.close_requested)) {
            None => End::Superseded,
            Some(true) => End::Closed,
            Some(false) => End::Failed(error.clone()),
        }
    }

    async fn open(&self) -> Result<OpenLink> {
        let config = self
            .locked(|core| core.config.link.clone())
            .ok_or_else(superseded)?;
        let opening = timeout(OPEN_TIMEOUT, self.shared.links.open(&config));
        tokio::pin!(opening);
        let link = loop {
            tokio::select! {
                biased;
                _ = self.dev.wake.notified() => {
                    if self.close_requested() {
                        return Err(close_requested_error());
                    }
                }
                opened = &mut opening => {
                    break match opened {
                        Ok(result) => result?,
                        Err(_) => {
                            return Err(Error::timeout(format!(
                                "opening the link took longer than {} s",
                                OPEN_TIMEOUT.as_secs()
                            )));
                        }
                    };
                }
            }
        };
        let description = link.description.clone();
        let simulated = link.simulated.clone();
        let current = self.locked(|core| {
            if let Some(live) = core.live.as_mut() {
                live.simulated = simulated;
            }
            core.connection = ConnectionState::Identifying;
            self.note(LogDir::Info, &format!("link open: {description}"));
            self.shared.touch(&self.dev, core, true);
        });
        if current.is_none() {
            close_link(link).await;
            return Err(superseded());
        }
        Ok(link)
    }

    /// Handshake, identity, connect lines; then the device is Connected. Any error here
    /// only fails the connect: no quarantine, no cell fault.
    async fn establish(&self, link: &mut OpenLink) -> Result<()> {
        let serial = self
            .locked(|core| matches!(core.config.link, LinkConfig::Serial { .. }))
            .ok_or_else(superseded)?;
        let mut identity = DeviceIdentity::default();
        let step = self.protocol.handshake();
        if !step.send.trim().is_empty() {
            identity.handshake = self.handshake(link, &step, serial).await?;
        }
        for query in self.protocol.identify() {
            // Best effort: a model that does not know an identity query stays silent or
            // answers with an error. That is not a reason to refuse the device.
            let name = query.line.clone();
            let finished = self.exchange(link, query).await?;
            self.protocol
                .on_identity(&mut identity, &name, &finished.data);
        }
        // The port may have changed hands since the scan. Several models share
        // a handshake, so check the fresh identity before any model-specific setup.
        // A silent query still leaves the operator's explicit choice in effect.
        let profile = self.protocol.info();
        let mismatch = self
            .shared
            .profiles
            .match_profile(profile.kind, &identity)
            .filter(|found| found != &profile.id)
            .map(|found| {
                format!(
                    "the device identifies as profile {found}, but it is set up as {}",
                    profile.id
                )
            });
        if serial {
            if let Some(message) = mismatch {
                return Err(Error::new(ErrorCode::NotRecognized, message));
            }
        }
        let (safety, options) = {
            let safety = self.shared.safety.read().clone();
            let options = self
                .locked(|core| {
                    core.identity = Some(identity.clone());
                    self.shared.touch(&self.dev, core, true);
                    core.config.options.clone()
                })
                .ok_or_else(superseded)?;
            (safety, options)
        };
        for line in self.protocol.on_connect(&safety, &options) {
            let finished = self.exchange(link, line).await?;
            if finished.record.state != CommandState::Done {
                return Err(finished
                    .record
                    .error
                    .unwrap_or_else(|| Error::internal("a connect line did not complete")));
            }
        }
        self.mark_connected(&link.description, &identity, mismatch.as_deref())
    }

    /// Send the handshake until the exact reply arrives. A board that resets when its port
    /// opens misses the first attempts and prints a banner: other lines are ignored and
    /// only the handshake is repeated, about once per second on the same link.
    async fn handshake(
        &self,
        link: &mut OpenLink,
        step: &ProbeStep,
        serial: bool,
    ) -> Result<String> {
        let expect = step.expect.trim();
        let per_try = Duration::from_millis(step.timeout_ms)
            .clamp(HANDSHAKE_TRY_MIN, HANDSHAKE_TRY_MAX)
            .max(HANDSHAKE_RETRY_EVERY);
        let budget_end = Instant::now()
            + if serial {
                SERIAL_HANDSHAKE_BUDGET
            } else {
                HANDSHAKE_BUDGET
            };
        let system = CommandOrigin::System;
        let mut attempts = 0u32;
        let mut stray: Option<String> = None;
        while Instant::now() < budget_end {
            if self.close_requested() {
                return Err(close_requested_error());
            }
            attempts += 1;
            self.shared.log(
                Some(&self.dev.id),
                LogDir::Tx,
                &step.send,
                Some(&system),
                None,
            );
            let write = write_line(link, &step.send);
            let written = if serial {
                tokio::time::timeout_at(budget_end, write)
                    .await
                    .unwrap_or_else(|_| Err(Error::timeout("serial handshake write timed out")))
            } else {
                write.await
            };
            written.map_err(|e| lost(&e))?;
            let try_end = (Instant::now() + per_try).min(budget_end);
            loop {
                match self.next(link, Some(try_end)).await {
                    // next() prefers a queued line to the timer, even at the deadline.
                    Ev::Line(..) if serial && Instant::now() >= budget_end => break,
                    Ev::Line(text, at) if text.trim() == expect => {
                        self.shared.log_at(
                            at,
                            Some(&self.dev.id),
                            LogDir::Rx,
                            &text,
                            Some(&system),
                            None,
                        );
                        if attempts > 1 {
                            self.drain_duplicates(link, expect).await?;
                        }
                        return Ok(text.trim().to_string());
                    }
                    Ev::Line(text, at) => {
                        self.unowned_line(&text, at);
                        stray = Some(text);
                        if serial && Instant::now() >= try_end {
                            break;
                        }
                    }
                    Ev::Closed(reason) => return Err(lost_reason(reason)),
                    Ev::Deadline => break,
                    Ev::Woken => {
                        if self.close_requested() {
                            return Err(close_requested_error());
                        }
                    }
                }
            }
        }
        Err(Error::new(
            ErrorCode::NotRecognized,
            match stray {
                Some(line) => format!(
                    "no `{expect}` in reply to `{}` after {attempts} attempt(s); the device said `{line}`",
                    step.send
                ),
                None => format!(
                    "nothing answered `{}` after {attempts} attempt(s)",
                    step.send
                ),
            },
        ))
    }

    /// Several handshakes were sent, so several replies may come: swallow the extra ones
    /// before the first real query, or they would be read as its answer.
    async fn drain_duplicates(&self, link: &mut OpenLink, expect: &str) -> Result<()> {
        let until = Instant::now() + HANDSHAKE_DRAIN;
        loop {
            match self.next(link, Some(until)).await {
                Ev::Line(text, at) if text.trim() == expect => {
                    self.shared.log_at(
                        at,
                        Some(&self.dev.id),
                        LogDir::Rx,
                        &text,
                        Some(&CommandOrigin::System),
                        None,
                    );
                }
                Ev::Line(text, at) => self.unowned_line(&text, at),
                Ev::Closed(reason) => return Err(lost_reason(reason)),
                Ev::Deadline => return Ok(()),
                Ev::Woken => {
                    if self.close_requested() {
                        return Err(close_requested_error());
                    }
                }
            }
        }
    }

    /// A line outside any command (banner, automatic report): log it, let the protocol
    /// update the state.
    fn unowned_line(&self, text: &str, at: u64) {
        self.locked(|core| {
            let _ = self.shared.on_line(&self.dev, core, text, at);
        });
    }

    /// Run one of the app's own lines during the connect sequence and return it in its
    /// final state, whatever that is (`done`, `failed`, `timedOut`). `Err` only when the
    /// connect cannot go on: the link dropped or the connect was called off.
    async fn exchange(&self, link: &mut OpenLink, mut out: Outgoing) -> Result<Finished> {
        if out.timeout_ms == 0 {
            out.timeout_ms = self.shared.safety.read().command_timeout_ms.max(1);
        }
        let limit = out.timeout_ms;
        let immediate = is_immediate(&out);
        let optional = out.completion == Completion::Optional;
        let (deadline, line, payload) = self
            .locked(|core| {
                let record = self.shared.history.lock().create(
                    &self.dev.id,
                    &out.line,
                    CommandOrigin::System,
                );
                self.shared.begin_flight(
                    &self.dev,
                    core,
                    Pending {
                        record,
                        out,
                        waiter: None,
                        group: None,
                        raw: false,
                        queue_alternative: None,
                    },
                );
                // The line as the protocol wrote it out (see `Protocol::on_write`).
                core.in_flight.as_ref().map(|f| {
                    (
                        f.deadline,
                        f.pending.out.line.clone(),
                        f.pending.out.payload.clone(),
                    )
                })
            })
            .flatten()
            .ok_or_else(superseded)?;

        let finish = |state: CommandState, error: Option<Error>, ok: Option<bool>| {
            self.locked(|core| {
                let finished = self.shared.finish_flight(core, state, error, ok);
                self.shared.touch(&self.dev, core, false);
                finished
            })
            .flatten()
            .ok_or_else(superseded)
        };

        if let Err(e) = write_command(link, &line, payload.as_deref()).await {
            let e = lost(&e);
            finish(CommandState::Failed, Some(e.clone()), None)?;
            return Err(e);
        }
        if immediate {
            return finish(CommandState::Done, None, Some(true));
        }
        loop {
            match self.next(link, Some(deadline)).await {
                Ev::Line(text, at) => {
                    let finished = self
                        .locked(|core| self.shared.on_line(&self.dev, core, &text, at))
                        .ok_or_else(superseded)?;
                    if let Some(finished) = finished {
                        return Ok(finished);
                    }
                }
                Ev::Closed(reason) => {
                    let e = lost_reason(reason);
                    finish(CommandState::Failed, Some(e.clone()), None)?;
                    return Err(e);
                }
                Ev::Deadline if optional => {
                    return self
                        .locked(|core| self.unanswered(core))
                        .flatten()
                        .ok_or_else(superseded);
                }
                Ev::Deadline => {
                    let e = Error::timeout(format!(
                        "{} did not answer `{line}` within {limit} ms",
                        self.dev.id
                    ));
                    return finish(CommandState::TimedOut, Some(e), None);
                }
                Ev::Woken => {
                    if self.close_requested() {
                        let e = close_requested_error();
                        finish(CommandState::Cancelled, Some(e.clone()), None)?;
                        return Err(e);
                    }
                }
            }
        }
    }

    /// The new session is established: this is what clears a quarantine.
    fn mark_connected(
        &self,
        description: &str,
        identity: &DeviceIdentity,
        mismatch: Option<&str>,
    ) -> Result<()> {
        self.locked(|core| {
            core.connection = ConnectionState::Connected;
            core.quarantine = None;
            core.last_error = None;
            let mut text = format!("connected: {description}");
            if let Some(model) = &identity.model {
                text.push_str(&format!(", model {model}"));
            }
            if let Some(board) = identity.extra.get("MainboardVersion") {
                text.push_str(&format!(", board {board}"));
            }
            if let Some(firmware) = &identity.firmware {
                text.push_str(&format!(", firmware {firmware}"));
            }
            self.note(LogDir::Info, &text);
            if let Some(message) = mismatch {
                self.note(LogDir::Info, message);
            }
            self.shared.touch(&self.dev, core, true);
        })
        .ok_or_else(superseded)?;
        self.shared
            .cell_update(|cell| cell.set_quarantined(&self.dev.id, false));
        Ok(())
    }

    // ── the broker loop ──

    async fn serve(&self, link: &mut OpenLink) -> End {
        loop {
            match self.next_step() {
                Step::Exit(end) => return end,
                Step::Stop {
                    seq,
                    origin,
                    settle,
                } => {
                    let lines = self.protocol.stop_lines();
                    for out in &lines {
                        let current = self.locked(|core| {
                            self.shared.log(
                                Some(&self.dev.id),
                                LogDir::Tx,
                                &out.line,
                                Some(&origin),
                                None,
                            );
                            self.protocol.on_sent(&mut core.state, &out.line);
                            self.shared.touch(&self.dev, core, false);
                        });
                        if current.is_none() {
                            return End::Superseded;
                        }
                        if let Err(e) = write_line(link, &out.line).await {
                            return End::Lost(lost(&e));
                        }
                    }
                    let wait = settle || !lines.is_empty();
                    self.locked(|core| {
                        let now = Instant::now();
                        let Some(live) = core.live.as_mut() else {
                            return;
                        };
                        if wait {
                            live.settle = Some(Settle {
                                seq,
                                quiet_until: now + SETTLE_QUIET,
                                hard_until: now + SETTLE_MAX,
                            });
                        } else {
                            live.stop_settled = live.stop_settled.max(seq);
                        }
                        let settled = live.stop_settled;
                        live.progress.send_modify(|p| {
                            p.stop_written = seq;
                            p.stop_settled = settled;
                        });
                    });
                }
                Step::Send {
                    id,
                    line,
                    payload,
                    immediate,
                } => {
                    if let Err(e) = write_command(link, &line, payload.as_deref()).await {
                        return End::Lost(lost(&e));
                    }
                    if immediate {
                        self.locked(|core| {
                            let still_ours = core
                                .in_flight
                                .as_ref()
                                .is_some_and(|f| f.pending.record.id == id);
                            if still_ours {
                                self.shared.finish_flight(
                                    core,
                                    CommandState::Done,
                                    None,
                                    Some(true),
                                );
                                self.shared.touch(&self.dev, core, false);
                            }
                        });
                    }
                }
                Step::Wait(deadline) => match self.next(link, deadline).await {
                    Ev::Line(text, at) => {
                        self.locked(|core| {
                            let _ = self.shared.on_line(&self.dev, core, &text, at);
                        });
                    }
                    Ev::Closed(reason) => return End::Lost(lost_reason(reason)),
                    Ev::Deadline | Ev::Woken => {}
                },
                Step::Beat(line) => {
                    if let Err(e) = write_command(link, &line, None).await {
                        return End::Lost(lost(&e));
                    }
                }
                Step::Expired => self.expire(),
            }
        }
    }

    fn next_step(&self) -> Step {
        self.locked(|core| {
            let now = Instant::now();
            let Some(live) = core.live.as_mut() else {
                return Step::Exit(End::Superseded);
            };
            if live.close_requested {
                return Step::Exit(End::Closed);
            }
            if live.stop_requested > live.stop_taken {
                live.stop_taken = live.stop_requested;
                // A newer stop restarts the window.
                live.settle = None;
                let settle = std::mem::take(&mut live.stop_needs_settle);
                return Step::Stop {
                    seq: live.stop_taken,
                    origin: live.stop_origin.clone(),
                    settle,
                };
            }
            if let Some(settle) = &live.settle {
                let until = settle.quiet_until.min(settle.hard_until);
                return if now >= until {
                    Step::Expired
                } else {
                    Step::Wait(Some(until))
                };
            }
            if let Some(flight) = core.in_flight.as_mut() {
                if now >= flight.deadline {
                    return Step::Expired;
                }
                if let Some(beat) = flight.beat.as_mut() {
                    if now >= beat.due {
                        beat.due = now + beat.every;
                        return Step::Beat(beat.line.clone());
                    }
                    return Step::Wait(Some(flight.deadline.min(beat.due)));
                }
                return Step::Wait(Some(flight.deadline));
            }
            if core.quarantine.is_some() {
                // Nothing is sent to a quarantined device; keep reading (and logging) it.
                return Step::Wait(None);
            }
            match core.queue.pop_front() {
                Some(pending) => {
                    let id = pending.record.id;
                    let immediate = is_immediate(&pending.out);
                    self.shared.begin_flight(&self.dev, core, pending);
                    // The protocol may rewrite the line as it goes out (a tracked move is
                    // planned again for the moment it is written): send what it settled on.
                    let (line, payload) = core
                        .in_flight
                        .as_ref()
                        .map(|flight| {
                            (
                                flight.pending.out.line.clone(),
                                flight.pending.out.payload.clone(),
                            )
                        })
                        .unwrap_or_default();
                    Step::Send {
                        id,
                        line,
                        payload,
                        immediate,
                    }
                }
                None => Step::Wait(None),
            }
        })
        .unwrap_or(Step::Exit(End::Superseded))
    }

    /// A deadline passed: end the settle window, or time out the command in flight.
    fn expire(&self) {
        let mut fault = None;
        // Whoever waits for the timed-out command is told only after the cell is faulted,
        // so that "it timed out" is never seen next to a cell that still reads ready.
        let mut waiting = None;
        self.locked(|core| {
            let now = Instant::now();
            if let Some(live) = core.live.as_mut() {
                if let Some(settle) = &live.settle {
                    if now >= settle.quiet_until.min(settle.hard_until) {
                        live.stop_settled = live.stop_settled.max(settle.seq);
                        live.settle = None;
                        let settled = live.stop_settled;
                        live.progress.send_modify(|p| p.stop_settled = settled);
                    }
                    return;
                }
            }
            let Some(flight) = core.in_flight.as_ref() else {
                return;
            };
            if now < flight.deadline {
                return;
            }
            if flight.pending.out.completion == Completion::Optional {
                // Silence is an answer here: the firmware does not know the line.
                let waiter = core
                    .in_flight
                    .as_mut()
                    .and_then(|flight| flight.pending.waiter.take());
                let finished = self.unanswered(core);
                waiting = waiter.zip(finished.map(|finished| finished.record));
                return;
            }
            // Rules 2 and 3: the outcome is unknown. Nothing is resent; the queue is
            // cancelled; the device is isolated so that a late reply cannot be credited to
            // another command; the cell is faulted.
            let id = &self.dev.id;
            let line = flight.pending.out.line.clone();
            let limit = flight.pending.out.timeout_ms;
            let motion = flight.pending.out.class == CommandClass::Motion;
            let program = match &flight.pending.record.origin {
                CommandOrigin::Script { program } => Some(program.clone()),
                _ => None,
            };
            let mut message = format!("{id} did not answer `{line}` within {limit} ms");
            if motion {
                message.push_str("; the machine may have moved or may still be moving");
            }
            let waiter = core
                .in_flight
                .as_mut()
                .and_then(|flight| flight.pending.waiter.take());
            let finished = self.shared.finish_flight(
                core,
                CommandState::TimedOut,
                Some(Error::timeout(message.clone())),
                None,
            );
            waiting = waiter.zip(finished.map(|finished| finished.record));
            self.shared
                .cancel_queue(core, &format!("cancelled: {id} timed out"));
            self.protocol.on_uncertain(&mut core.state);
            let clock = self.shared.clock_s();
            core.observe_belt(clock);
            if core.quarantine.is_none() {
                core.quarantine = Some(format!("no reply to `{line}` within {limit} ms"));
            }
            self.note(
                LogDir::Error,
                &format!("{message}; {id} is quarantined until it is reconnected"),
            );
            self.shared.touch(&self.dev, core, true);
            fault = Some(CellFault {
                code: ErrorCode::Timeout,
                message,
                device: Some(id.clone()),
                program,
                at: now_ms(),
            });
        });
        if let Some(fault) = fault {
            self.shared.fault(fault, Some(&self.dev.id), false);
        }
        if let Some((waiter, record)) = waiting {
            // The submitter may have gone away; the record is in the history either way.
            let _ = waiter.send(record);
        }
    }

    /// Complete the [`Completion::Optional`] line in flight that got no answer in time.
    fn unanswered(&self, core: &mut Core) -> Option<Finished> {
        let flight = core.in_flight.as_ref()?;
        let line = flight.pending.out.line.clone();
        let limit = flight.pending.out.timeout_ms;
        self.protocol.on_unanswered(&mut core.state, &line);
        self.note(
            LogDir::Info,
            &format!(
                "{} did not answer `{line}` within {limit} ms: its firmware does not know it; going on",
                self.dev.id
            ),
        );
        let finished = self
            .shared
            .finish_flight(core, CommandState::Done, None, None);
        self.shared.touch(&self.dev, core, true);
        finished
    }

    // ── the end ──

    /// Settle every command and the device's public state for the way the session ended.
    /// The link is closed afterwards; [`Self::release`] then frees the device for a new
    /// session.
    fn wind_down(&self, end: &End) {
        let id = &self.dev.id;
        let mut lost_fault: Option<(CellFault, bool)> = None;
        // As in `expire`: the submitter of the command that was on the wire hears about it
        // after the cell is faulted.
        let mut waiting = None;
        let current = self.locked(|core| {
            match end {
                End::Superseded => return,
                End::Closed => {
                    let reason = "cancelled: the device was disconnected";
                    self.shared.finish_flight(
                        core,
                        CommandState::Cancelled,
                        Some(cancelled(reason)),
                        None,
                    );
                    self.shared.cancel_queue(core, reason);
                    core.connection = ConnectionState::Disconnected;
                    core.last_error = None;
                    self.note(LogDir::Info, "disconnected");
                }
                End::Failed(error) => {
                    self.shared
                        .cancel_queue(core, "cancelled: the connection failed");
                    core.connection = ConnectionState::Disconnected;
                    core.last_error = Some(error.clone());
                    self.note(
                        LogDir::Error,
                        &format!("connection failed: {}", error.message),
                    );
                }
                End::Lost(error) => {
                    let flight = core.in_flight.as_ref().map(|f| {
                        let program = match &f.pending.record.origin {
                            CommandOrigin::Script { program } => Some(program.clone()),
                            _ => None,
                        };
                        (f.pending.out.line.clone(), program)
                    });
                    let waiter = core
                        .in_flight
                        .as_mut()
                        .and_then(|flight| flight.pending.waiter.take());
                    let finished = self.shared.finish_flight(
                        core,
                        CommandState::Failed,
                        Some(error.clone()),
                        None,
                    );
                    waiting = waiter.zip(finished.map(|finished| finished.record));
                    self.shared
                        .cancel_queue(core, &format!("cancelled: the link to {id} was lost"));
                    let (message, program) = match &flight {
                        Some((line, program)) => (
                            format!(
                                "the link to {id} was lost while `{line}` was running: {}",
                                error.message
                            ),
                            program.clone(),
                        ),
                        None => (
                            format!("the link to {id} was lost: {}", error.message),
                            None,
                        ),
                    };
                    if core.quarantine.is_none() {
                        core.quarantine = Some(match &flight {
                            Some((line, _)) => format!("link lost during `{line}`"),
                            None => "link lost".to_string(),
                        });
                    }
                    core.connection = ConnectionState::Lost;
                    core.last_error = Some(error.clone());
                    self.note(
                        LogDir::Error,
                        &format!("{message}; {id} is quarantined until it is reconnected"),
                    );
                    lost_fault = Some((
                        CellFault {
                            code: ErrorCode::Disconnected,
                            message,
                            device: Some(id.clone()),
                            program,
                            at: now_ms(),
                        },
                        flight.is_some(),
                    ));
                }
            }
            // Nothing is known about a device without a session.
            core.state = self.protocol.initial_state();
            core.encoder_track.clear();
            core.belt_model.clear();
            self.shared.touch(&self.dev, core, true);
        });
        if current.is_some() {
            if let Some((fault, mid_command)) = lost_fault {
                // Lost with a command on the wire: always a fault. Lost while idle: the
                // device is isolated, and the cell faults only when a program is running.
                self.shared.fault(fault, Some(id), !mid_command);
            }
        }
        if let Some((waiter, record)) = waiting {
            // The submitter may have gone away; the record is in the history either way.
            let _ = waiter.send(record);
        }
    }

    /// The link is closed: the device can start a new session.
    fn release(&self) {
        let mut core = self.dev.core.lock();
        if let Some(live) = &core.live {
            if live.epoch == self.epoch {
                live.progress.send_modify(|p| p.ended = true);
                core.live = None;
            }
        }
    }

    /// The task is dying without having ended the session (aborted or panicked).
    fn abandon(&self) {
        let end = self.locked(|core| {
            if core.live.as_ref().is_some_and(|l| l.close_requested) {
                End::Closed
            } else {
                let error = Error::internal("the session task ended unexpectedly");
                if core.connection == ConnectionState::Connected {
                    End::Lost(error)
                } else {
                    End::Failed(error)
                }
            }
        });
        if let Some(end) = end {
            tracing::error!(device = %self.dev.id, "device session ended without cleanup");
            self.wind_down(&end);
            self.release();
        }
    }
}

impl Shared {
    // ── sessions ──

    pub(crate) async fn connect(&self, id: &str) -> Result<DeviceInfo> {
        let dev = self.find(id)?;
        let shared = self
            .arc()
            .ok_or_else(|| Error::internal("the device manager is gone"))?;
        // A session on its way out (link lost, connect failed, disconnect) already shows
        // its final state while it still closes its link. Reconnecting in that moment is
        // not "busy": wait for the old link to be closed, then go on.
        let ending = {
            let core = dev.core.lock();
            match &core.live {
                Some(live)
                    if matches!(
                        core.connection,
                        ConnectionState::Lost | ConnectionState::Disconnected
                    ) =>
                {
                    Some(live.progress.subscribe())
                }
                _ => None,
            }
        };
        if let Some(mut progress) = ending {
            let _ = timeout(DISCONNECT_WAIT, progress.wait_for(|p| p.ended)).await;
        }
        let ready = {
            let mut core = dev.core.lock();
            if core.removed {
                return Err(Error::not_found(format!("device {id}")));
            }
            if core.live.is_some() {
                return Err(match core.connection {
                    ConnectionState::Connected => Error::new(
                        ErrorCode::AlreadyConnected,
                        format!("{id} is already connected"),
                    ),
                    _ => Error::new(
                        ErrorCode::Busy,
                        format!("{id} is connecting or disconnecting"),
                    ),
                });
            }
            super::DeviceManager::check_simulator(&core.config.profile, &core.config.link)?;
            if core.config.profile == deltax_contract::signal_lines::WELDER_SIM
                && core.config.options.signals
                    != Some(deltax_contract::signal_lines::welder_signals())
            {
                return Err(Error::invalid("Invalid Weld Simulator signals"));
            }
            let Some(protocol) = self.profiles.get(&core.config.profile) else {
                let error = Error::not_found(format!("profile {}", core.config.profile));
                core.connection = ConnectionState::Disconnected;
                core.last_error = Some(error.clone());
                self.touch(&dev, &mut core, true);
                return Err(error);
            };
            let epoch = self.new_epoch();
            core.live = Some(Live::new(epoch, protocol.clone()));
            core.connection = ConnectionState::Connecting;
            core.last_error = None;
            core.identity = None;
            core.state = protocol.initial_state();
            core.encoder_track.clear();
            core.belt_model.clear();
            self.touch(&dev, &mut core, true);
            let (ready_tx, ready_rx) = oneshot::channel();
            let session = Session {
                shared,
                dev: dev.clone(),
                epoch,
                protocol,
            };
            let task = self.rt.spawn(session.run(ready_tx));
            if let Some(live) = core.live.as_mut() {
                live.abort = Some(task.abort_handle());
            }
            ready_rx
        };
        match ready.await {
            Ok(Ok(())) => Ok(dev.core.lock().snapshot()),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(Error::internal("the connection task ended unexpectedly")),
        }
    }

    pub(crate) async fn disconnect(&self, id: &str) -> Result<DeviceInfo> {
        let dev = self.find(id)?;
        self.close_session(&dev).await;
        let info = dev.core.lock().snapshot();
        Ok(info)
    }

    /// Ask the device's session to end and wait until the link is closed (bounded: a
    /// session stuck in its link is aborted). Without a session, a Lost device simply
    /// becomes Disconnected; its quarantine stays until a new session is established.
    pub(crate) async fn close_session(&self, dev: &Arc<Dev>) {
        let waiting = {
            let mut core = dev.core.lock();
            match core.live.as_mut() {
                Some(live) => {
                    live.close_requested = true;
                    Some((live.progress.subscribe(), live.abort.clone()))
                }
                None => {
                    if core.connection != ConnectionState::Disconnected {
                        core.connection = ConnectionState::Disconnected;
                        self.touch(dev, &mut core, true);
                    }
                    None
                }
            }
        };
        let Some((mut progress, abort)) = waiting else {
            return;
        };
        dev.wake.notify_one();
        let ended = timeout(DISCONNECT_WAIT, progress.wait_for(|p| p.ended))
            .await
            .is_ok();
        if !ended {
            tracing::warn!(device = %dev.id, "device session did not end in time; aborting it");
            if let Some(abort) = abort {
                abort.abort();
            }
            let _ = timeout(ABORT_WAIT, progress.wait_for(|p| p.ended)).await;
        }
    }

    // ── probe ──

    /// Open `link`, try the registry's handshakes, read the identity, close.
    pub(crate) async fn probe(&self, config: &LinkConfig) -> Result<ProbeResult> {
        let steps: Vec<ProbeStep> = self
            .profiles
            .probe_steps()
            .into_iter()
            .filter(|step| !step.send.trim().is_empty() && !step.expect.trim().is_empty())
            .collect();
        if steps.is_empty() {
            return Err(Error::new(
                ErrorCode::NotRecognized,
                "no device profile has a handshake to try",
            ));
        }
        let mut link = match timeout(OPEN_TIMEOUT, self.links.open(config)).await {
            Ok(opened) => opened?,
            Err(_) => {
                return Err(Error::timeout(format!(
                    "opening the link took longer than {} s",
                    OPEN_TIMEOUT.as_secs()
                )));
            }
        };
        let description = link.description.clone();
        self.log(
            None,
            LogDir::Info,
            &format!("probing {description}"),
            Some(&CommandOrigin::System),
            None,
        );
        let result = self.probe_link(&mut link, &steps, config).await;
        close_link(link).await;
        let summary = match &result {
            Ok(found) => format!(
                "probe of {description}: {:?} (`{}`)",
                found.kind, found.identity.handshake
            ),
            Err(e) => format!("probe of {description}: {}", e.message),
        };
        self.log(
            None,
            LogDir::Info,
            &summary,
            Some(&CommandOrigin::System),
            None,
        );
        result
    }

    async fn probe_link(
        &self,
        link: &mut OpenLink,
        steps: &[ProbeStep],
        config: &LinkConfig,
    ) -> Result<ProbeResult> {
        let system = CommandOrigin::System;
        let budget_end = Instant::now() + HANDSHAKE_BUDGET;
        // A reply may arrive late, while a later handshake is being tried: every line is
        // compared with the expected reply of every handshake already sent.
        let mut sent = 0usize;
        let mut rounds = 0u32;
        let (step, reply) = 'found: loop {
            rounds += 1;
            let round_end = Instant::now() + HANDSHAKE_RETRY_EVERY;
            for (index, step) in steps.iter().enumerate() {
                self.log(None, LogDir::Tx, &step.send, Some(&system), None);
                write_line(link, &step.send).await.map_err(|e| lost(&e))?;
                sent = sent.max(index + 1);
                let mut until = Instant::now()
                    + Duration::from_millis(step.timeout_ms)
                        .clamp(HANDSHAKE_TRY_MIN, HANDSHAKE_TRY_MAX);
                if index + 1 == steps.len() {
                    // Before the next round, give a booting board time to come up.
                    until = until.max(round_end.min(budget_end));
                }
                loop {
                    let event = tokio::select! {
                        biased;
                        event = link.rx.recv() => link_event(event),
                        _ = tokio::time::sleep_until(until) => Ev::Deadline,
                    };
                    match event {
                        Ev::Line(text, at) => {
                            self.log_at(at, None, LogDir::Rx, &text, Some(&system), None);
                            let matched = steps[..sent]
                                .iter()
                                .find(|s| s.expect.trim() == text.trim());
                            if let Some(matched) = matched {
                                break 'found (matched, text.trim().to_string());
                            }
                        }
                        Ev::Closed(reason) => return Err(lost_reason(reason)),
                        Ev::Deadline | Ev::Woken => break,
                    }
                }
            }
            if Instant::now() >= budget_end {
                return Err(Error::new(
                    ErrorCode::NotRecognized,
                    format!(
                        "nothing answered {} handshake(s) in {rounds} round(s)",
                        steps.len()
                    ),
                ));
            }
        };

        let mut identity = DeviceIdentity {
            handshake: reply,
            ..DeviceIdentity::default()
        };
        if let Some(protocol) = self.profiles.get(&step.profile) {
            let mut scratch = protocol.initial_state();
            for query in protocol.identify() {
                let mut replies = Vec::new();
                let limit = match query.timeout_ms {
                    0 => self.safety.read().command_timeout_ms.max(1),
                    n => n,
                };
                self.log(None, LogDir::Tx, &query.line, Some(&system), None);
                write_line(link, &query.line).await.map_err(|e| lost(&e))?;
                let until = Instant::now() + Duration::from_millis(limit);
                if !is_immediate(&query) {
                    loop {
                        let event = tokio::select! {
                            biased;
                            event = link.rx.recv() => link_event(event),
                            _ = tokio::time::sleep_until(until) => Ev::Deadline,
                        };
                        match event {
                            Ev::Line(text, at) => {
                                self.log_at(at, None, LogDir::Rx, &text, Some(&system), None);
                                match protocol.on_line(&mut scratch, Some(&query.line), &text) {
                                    LineClass::Data { done } => {
                                        replies.push(text);
                                        if done {
                                            break;
                                        }
                                    }
                                    LineClass::Ack | LineClass::Error { .. } => break,
                                    LineClass::Unsolicited => {}
                                }
                            }
                            Ev::Closed(reason) => return Err(lost_reason(reason)),
                            // Best effort, as when connecting.
                            Ev::Deadline | Ev::Woken => break,
                        }
                    }
                }
                protocol.on_identity(&mut identity, &query.line, &replies);
            }
        }
        let profile = self.profiles.match_profile(step.kind, &identity);
        Ok(ProbeResult {
            link: config.clone(),
            kind: step.kind,
            profile,
            identity,
        })
    }
}
