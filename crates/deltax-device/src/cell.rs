//! The cell supervisor: Ready / AutoRunning / Stopping / Faulted / Recovering.
//!
//! The mode is never stored; it is derived from what is true right now, so no transition
//! can be forgotten:
//!
//! | condition (first that holds)            | mode          |
//! |-----------------------------------------|---------------|
//! | a fault is set and a recover is running | `Recovering`  |
//! | a fault is set                          | `Faulted`     |
//! | a stop-all is in progress               | `Stopping`    |
//! | a program holds the cell                | `AutoRunning` |
//! | otherwise                               | `Ready`       |
//!
//! Beside the mode there is the interlock: a reason (the emergency stop is pressed, or nobody
//! can tell) for which nothing may move or switch, in any mode. [`CellInner::admit`],
//! `begin_auto` and `reset_fault` ask it, and every line to a device passes `admit`: a new
//! feature is covered without knowing the rule.
//!
//! Lock order: the cell lock may be taken **before** a device lock (command admission is
//! atomic with respect to faults), never after one.

use crate::shared::Shared;
use deltax_contract::{
    now_ms, CellFault, CellGate, CellInterlock, CellMode, CellState, CommandClass, CommandOrigin,
    ConnectionState, CoreEvent, DeviceId, Error, ErrorCode, InterlockReason, LogDir, ProgramId,
    Result,
};

#[derive(Default)]
pub(crate) struct CellInner {
    pub(crate) fault: Option<CellFault>,
    /// Programs holding the cell, in start order. Changed only by `begin_auto` / `end_auto`
    /// (and emptied when a fault is reset).
    pub(crate) running: Vec<ProgramId>,
    /// Mirror of the devices whose broker is quarantined.
    pub(crate) quarantined: Vec<DeviceId>,
    /// Number of `recover` calls in progress.
    pub(crate) recovering: u32,
    /// Number of `stop_all` calls in progress.
    pub(crate) stopping: u32,
    /// Why nothing may move now. Set only by [`Shared::set_interlock`].
    pub(crate) interlock: Option<CellInterlock>,
}

impl CellInner {
    pub(crate) fn mode(&self) -> CellMode {
        if self.fault.is_some() {
            if self.recovering > 0 {
                CellMode::Recovering
            } else {
                CellMode::Faulted
            }
        } else if self.stopping > 0 {
            CellMode::Stopping
        } else if !self.running.is_empty() {
            CellMode::AutoRunning
        } else {
            CellMode::Ready
        }
    }

    pub(crate) fn state(&self) -> CellState {
        CellState {
            mode: self.mode(),
            fault: self.fault.clone(),
            quarantined: self.quarantined.clone(),
            running: self.running.clone(),
            interlock: self.interlock.clone(),
        }
    }

    pub(crate) fn set_quarantined(&mut self, device: &str, quarantined: bool) {
        let known = self.quarantined.iter().any(|d| d == device);
        if quarantined && !known {
            self.quarantined.push(device.to_string());
        } else if !quarantined && known {
            self.quarantined.retain(|d| d != device);
        }
    }

    pub(crate) fn ensure_unlocked(&self) -> Result<()> {
        match &self.interlock {
            Some(lock) => Err(Error::new(ErrorCode::EmergencyStop, lock.message.clone())),
            None => Ok(()),
        }
    }

    /// May `origin` send a command of `class` right now? (Safety rule 5, the interlock and
    /// the fault rules.) Device-level checks (connected, quarantined, stopping) are the
    /// broker's.
    pub(crate) fn admit(&self, origin: &CommandOrigin, class: CommandClass) -> Result<()> {
        // Locked: only questions, whoever asks. The app's own lines that move nothing (the
        // ones of a connection, the end of a jog) pass too: connecting is the way out.
        let harmless = class == CommandClass::Query
            || (matches!(origin, CommandOrigin::System) && class != CommandClass::Motion);
        if !harmless {
            self.ensure_unlocked().map_err(|e| match origin {
                // A program learns it was stopped, not that it made a mistake.
                CommandOrigin::Script { .. } => {
                    Error::new(ErrorCode::Cancelled, format!("cancelled: {}", e.message))
                }
                _ => e,
            })?;
        }
        // The app's own traffic (connect, recover) is never blocked by the cell.
        if matches!(origin, CommandOrigin::System) {
            return Ok(());
        }
        let query = class == CommandClass::Query;
        let mode = self.mode();
        if !query {
            match mode {
                CellMode::Faulted => {
                    return Err(Error::new(
                        ErrorCode::CellFaulted,
                        "the cell is faulted: only queries are accepted until an operator resets the fault",
                    ));
                }
                CellMode::Recovering => {
                    return Err(Error::new(
                        ErrorCode::Busy,
                        "a device is being recovered: only queries are accepted",
                    ));
                }
                CellMode::Stopping => {
                    return Err(match origin {
                        // A program learns it was stopped, not that it made a mistake.
                        CommandOrigin::Script { .. } => {
                            Error::new(ErrorCode::Cancelled, "cancelled: the cell is stopping")
                        }
                        _ => Error::new(
                            ErrorCode::Busy,
                            "the cell is stopping: only queries are accepted",
                        ),
                    });
                }
                CellMode::Ready | CellMode::AutoRunning => {}
            }
        }
        match origin {
            CommandOrigin::Script { program } => {
                if self.running.iter().any(|p| p == program) {
                    Ok(())
                } else {
                    Err(Error::new(
                        ErrorCode::Cancelled,
                        format!("program {program} does not hold the cell (it is not running)"),
                    ))
                }
            }
            CommandOrigin::Manual
            | CommandOrigin::Mcp
            | CommandOrigin::Api
            | CommandOrigin::Plugin { .. } => {
                if mode == CellMode::AutoRunning && !query {
                    Err(Error::new(
                        ErrorCode::CellAuto,
                        "a program is running: manual and remote control is limited to queries",
                    ))
                } else {
                    Ok(())
                }
            }
            CommandOrigin::System => Ok(()),
        }
    }
}

impl Shared {
    /// Change the cell under its lock and emit `cell` when the public state changed.
    /// The event is sent while the lock is held, so events arrive in the order of changes.
    pub(crate) fn cell_update<R>(&self, change: impl FnOnce(&mut CellInner) -> R) -> R {
        let mut cell = self.cell.lock();
        let before = cell.state();
        let result = change(&mut cell);
        let after = cell.state();
        if after != before {
            self.announce_cell(after);
        }
        result
    }

    fn announce_cell(&self, state: CellState) {
        self.cell_epoch.send_modify(|epoch| *epoch += 1);
        self.bus.emit(CoreEvent::Cell { cell: state });
    }

    /// Fault the cell and stop every device. The first fault is kept (it is the cause);
    /// later ones are only logged. `quarantine` adds a device to the quarantined list in
    /// the same step. With `only_if_auto` the fault is raised only while a program runs
    /// (a link lost while idle). Returns whether the cell was faulted by this call or
    /// already was.
    pub(crate) fn fault(
        &self,
        fault: CellFault,
        quarantine: Option<&str>,
        only_if_auto: bool,
    ) -> bool {
        let faulted = {
            let mut cell = self.cell.lock();
            let before = cell.state();
            if let Some(device) = quarantine {
                cell.set_quarantined(device, true);
            }
            let raise = !only_if_auto || cell.mode() == CellMode::AutoRunning;
            if raise && cell.fault.is_none() {
                cell.fault = Some(fault.clone());
            }
            let after = cell.state();
            // A raised fault is always announced, even when the state did not change, so
            // that whoever watches `cell` events (the script runtime) sees every fault.
            if raise || after != before {
                self.announce_cell(after);
            }
            raise
        };
        if faulted {
            self.log(
                fault.device.as_deref(),
                LogDir::Error,
                &format!("cell fault: {}", fault.message),
                None,
                None,
            );
            self.stop_every_device(&CommandOrigin::System, "cancelled: the cell is faulted");
        }
        faulted
    }

    /// Lock the cell, or unlock it with `None` (see `DeviceManager::set_interlock`). Returns
    /// whether that faulted the cell.
    ///
    /// Whether something moves is looked at under the cell lock: a line is either refused by
    /// the new lock or already seen here, never missed.
    pub(crate) fn set_interlock(&self, next: Option<CellInterlock>) -> bool {
        let (before, stop) = self.cell_update(|cell| {
            let before = std::mem::replace(&mut cell.interlock, next.clone());
            let stop = next.as_ref().is_some_and(|next| match next.reason {
                InterlockReason::EstopPressed => before
                    .as_ref()
                    .is_none_or(|b| b.reason != InterlockReason::EstopPressed),
                // The signal is lost while something moves: that button could no longer stop
                // it.
                InterlockReason::EstopUnreadable | InterlockReason::LineSetupUnreadable => {
                    before.is_none() && (!cell.running.is_empty() || self.anything_moves())
                }
                InterlockReason::ProjectOpening => false,
            });
            (before, stop)
        });
        let message = |lock: &Option<CellInterlock>| lock.as_ref().map(|l| l.message.clone());
        if message(&before) != message(&next) {
            let text = match &next {
                Some(lock) => format!("the cell is locked: {}", lock.message),
                None => "the cell is unlocked".to_string(),
            };
            self.log(None, LogDir::Info, &text, None, None);
        }
        if let (true, Some(lock)) = (stop, next) {
            self.fault(
                CellFault {
                    code: ErrorCode::EmergencyStop,
                    message: lock.message,
                    device: None,
                    program: None,
                    at: now_ms(),
                },
                None,
                false,
            );
        }
        stop
    }

    /// Whether anything in the cell moves, or is about to: a hold, a line that is not a
    /// question and waits or runs, or a device that says so.
    fn anything_moves(&self) -> bool {
        self.jogs.lock().any()
            || self.all().iter().any(|dev| {
                let core = dev.core.lock();
                core.connection == ConnectionState::Connected && core.moves()
            })
    }

    /// Faulted → Ready (see `DeviceManager::reset_fault`).
    pub(crate) fn reset_fault(&self, confirm_safe: bool) -> Result<CellState> {
        if !confirm_safe {
            return Err(Error::new(
                ErrorCode::ConfirmRequired,
                "resetting a fault needs the operator's confirmation that the cell is safe",
            ));
        }
        let result = self.cell_update(|cell| {
            if cell.fault.is_none() {
                return Ok(cell.state());
            }
            if cell.recovering > 0 {
                return Err(Error::new(
                    ErrorCode::Busy,
                    "a device is being recovered; wait until it has reconnected",
                ));
            }
            if !cell.quarantined.is_empty() {
                return Err(Error::new(
                    ErrorCode::Quarantined,
                    format!(
                        "reconnect {} before resetting the fault",
                        cell.quarantined.join(", ")
                    ),
                ));
            }
            // Not over a pressed emergency stop, nor one nobody can read.
            cell.ensure_unlocked()?;
            cell.fault = None;
            // Every program ended with the fault. One that did not report it loses the
            // cell here: its commands are refused from now on.
            cell.running.clear();
            Ok(cell.state())
        });
        if result.is_ok() {
            self.log(
                None,
                LogDir::Info,
                "cell fault reset by the operator",
                None,
                None,
            );
        }
        result
    }
}

impl CellGate for Shared {
    fn state(&self) -> CellState {
        self.cell.lock().state()
    }

    fn begin_auto(&self, program: &str) -> Result<()> {
        self.cell_update(|cell| {
            cell.ensure_unlocked()?;
            match cell.mode() {
                CellMode::Faulted => Err(Error::new(
                    ErrorCode::CellFaulted,
                    "the cell is faulted: reset the fault before running a program",
                )),
                CellMode::Recovering => {
                    Err(Error::new(ErrorCode::Busy, "a device is being recovered"))
                }
                CellMode::Stopping => Err(Error::new(ErrorCode::Busy, "the cell is stopping")),
                CellMode::Ready | CellMode::AutoRunning => {
                    if !cell.running.iter().any(|p| p == program) {
                        cell.running.push(program.to_string());
                    }
                    Ok(())
                }
            }
        })
    }

    fn end_auto(&self, program: &str) {
        self.cell_update(|cell| cell.running.retain(|p| p != program));
    }

    fn raise_fault(&self, fault: CellFault) {
        self.fault(fault, None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fault() -> CellFault {
        CellFault {
            code: ErrorCode::Timeout,
            message: "robot0 timed out".into(),
            device: Some("robot0".into()),
            program: None,
            at: now_ms(),
        }
    }

    fn script(program: &str) -> CommandOrigin {
        CommandOrigin::Script {
            program: program.into(),
        }
    }

    fn code(result: Result<()>) -> Option<ErrorCode> {
        result.err().map(|e| e.code)
    }

    #[test]
    fn mode_is_derived_from_the_facts() {
        let mut cell = CellInner::default();
        assert_eq!(cell.mode(), CellMode::Ready);
        cell.running.push("pick".into());
        assert_eq!(cell.mode(), CellMode::AutoRunning);
        cell.stopping = 1;
        assert_eq!(cell.mode(), CellMode::Stopping);
        cell.fault = Some(fault());
        assert_eq!(cell.mode(), CellMode::Faulted);
        cell.recovering = 1;
        assert_eq!(cell.mode(), CellMode::Recovering);
        cell.recovering = 0;
        cell.stopping = 0;
        cell.running.clear();
        assert_eq!(cell.mode(), CellMode::Faulted);
        cell.fault = None;
        assert_eq!(cell.mode(), CellMode::Ready);
    }

    #[test]
    fn admission_matrix() {
        use CommandClass::{Change, Motion, Query};
        use CommandOrigin::{Api, Manual, Mcp, System};
        let outsiders = [Manual, Mcp, Api];

        // Ready: operators and remote clients may do anything; a program must hold the cell.
        let mut cell = CellInner::default();
        for origin in &outsiders {
            for class in [Query, Change, Motion] {
                assert_eq!(code(cell.admit(origin, class)), None);
            }
        }
        for class in [Query, Change, Motion] {
            assert_eq!(code(cell.admit(&System, class)), None);
            assert_eq!(
                code(cell.admit(&script("pick"), class)),
                Some(ErrorCode::Cancelled)
            );
        }

        // Auto: outsiders may only query; the holder may do anything, other programs nothing.
        cell.running.push("pick".into());
        for origin in &outsiders {
            assert_eq!(code(cell.admit(origin, Query)), None);
            assert_eq!(code(cell.admit(origin, Change)), Some(ErrorCode::CellAuto));
            assert_eq!(code(cell.admit(origin, Motion)), Some(ErrorCode::CellAuto));
        }
        for class in [Query, Change, Motion] {
            assert_eq!(code(cell.admit(&script("pick"), class)), None);
            assert_eq!(
                code(cell.admit(&script("other"), class)),
                Some(ErrorCode::Cancelled)
            );
            assert_eq!(code(cell.admit(&System, class)), None);
        }

        // Stopping: queries only; a program is told it was cancelled.
        cell.stopping = 1;
        for origin in &outsiders {
            assert_eq!(code(cell.admit(origin, Query)), None);
            assert_eq!(code(cell.admit(origin, Motion)), Some(ErrorCode::Busy));
        }
        assert_eq!(code(cell.admit(&script("pick"), Query)), None);
        assert_eq!(
            code(cell.admit(&script("pick"), Motion)),
            Some(ErrorCode::Cancelled)
        );
        assert_eq!(code(cell.admit(&System, Motion)), None);
        cell.stopping = 0;

        // Faulted: queries only, for everyone but the app itself.
        cell.fault = Some(fault());
        for origin in &outsiders {
            assert_eq!(code(cell.admit(origin, Query)), None);
            assert_eq!(
                code(cell.admit(origin, Change)),
                Some(ErrorCode::CellFaulted)
            );
            assert_eq!(
                code(cell.admit(origin, Motion)),
                Some(ErrorCode::CellFaulted)
            );
        }
        assert_eq!(code(cell.admit(&script("pick"), Query)), None);
        assert_eq!(
            code(cell.admit(&script("pick"), Motion)),
            Some(ErrorCode::CellFaulted)
        );
        assert_eq!(code(cell.admit(&System, Motion)), None);

        // Recovering: as Faulted, reported as busy.
        cell.recovering = 1;
        for origin in &outsiders {
            assert_eq!(code(cell.admit(origin, Query)), None);
            assert_eq!(code(cell.admit(origin, Motion)), Some(ErrorCode::Busy));
        }
        assert_eq!(
            code(cell.admit(&script("pick"), Change)),
            Some(ErrorCode::Busy)
        );
        assert_eq!(code(cell.admit(&System, Motion)), None);

        // A program that already ended may not even query.
        cell.running.clear();
        assert_eq!(
            code(cell.admit(&script("pick"), Query)),
            Some(ErrorCode::Cancelled)
        );
    }

    #[test]
    fn quarantine_list_has_no_duplicates() {
        let mut cell = CellInner::default();
        cell.set_quarantined("robot0", true);
        cell.set_quarantined("robot0", true);
        cell.set_quarantined("conveyor0", true);
        assert_eq!(cell.quarantined, vec!["robot0", "conveyor0"]);
        cell.set_quarantined("robot0", false);
        cell.set_quarantined("robot0", false);
        assert_eq!(cell.quarantined, vec!["conveyor0"]);
    }
}
