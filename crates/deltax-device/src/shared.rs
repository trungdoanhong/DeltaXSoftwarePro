//! State shared by the manager's API, the session tasks and the hold-to-jog tasks.
//!
//! Locks (all `parking_lot`, none ever held across an `.await`), in the only order they
//! may be nested: `cell` → `devices` → one device's `core` → `history` / `log` / `jogs`.

use crate::broker::{Core, Dev};
use crate::cell::CellInner;
use crate::history::History;
use crate::jog::JogTable;
use crate::logbook::LogBook;
use crate::tuning::DEVICE_EVENT_INTERVAL;
use deltax_contract::{
    now_ms, Bus, CommandId, CommandOrigin, CommandRecord, CoreEvent, DeviceConfig, Error,
    LinkOpener, LogDir, ProfileSource, Result, SafetySettings,
};
use parking_lot::{Mutex, RwLock};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::time::Instant;

pub(crate) struct Shared {
    /// For tasks spawned from `&self` methods.
    me: Weak<Shared>,
    pub(crate) bus: Bus,
    pub(crate) links: Arc<dyn LinkOpener>,
    pub(crate) profiles: Arc<dyn ProfileSource>,
    /// The runtime the manager was created in: the sync API may be called from any thread.
    pub(crate) rt: Handle,
    pub(crate) safety: RwLock<SafetySettings>,
    /// In creation order.
    pub(crate) devices: Mutex<Vec<Arc<Dev>>>,
    pub(crate) cell: Mutex<CellInner>,
    /// Bumped with every `cell` event; hold-to-jog watches it.
    pub(crate) cell_epoch: watch::Sender<u64>,
    pub(crate) log: Mutex<LogBook>,
    pub(crate) history: Mutex<History>,
    pub(crate) jogs: Mutex<JogTable>,
    next_epoch: AtomicU64,
    next_group: AtomicU64,
    /// Zero of the device clock that protocols plan in time with (conveyor tracking).
    started: Instant,
}

impl Shared {
    pub(crate) fn new(
        bus: Bus,
        links: Arc<dyn LinkOpener>,
        profiles: Arc<dyn ProfileSource>,
    ) -> Arc<Self> {
        let (cell_epoch, _) = watch::channel(0);
        Arc::new_cyclic(|me| Shared {
            me: me.clone(),
            bus,
            links,
            profiles,
            rt: Handle::current(),
            safety: RwLock::new(SafetySettings::default()),
            devices: Mutex::new(Vec::new()),
            cell: Mutex::new(CellInner::default()),
            cell_epoch,
            log: Mutex::new(LogBook::new()),
            history: Mutex::new(History::new()),
            jogs: Mutex::new(JogTable::default()),
            next_epoch: AtomicU64::new(1),
            next_group: AtomicU64::new(1),
            started: Instant::now(),
        })
    }

    /// The device clock: seconds since the manager started.
    pub(crate) fn clock_s(&self) -> f64 {
        Instant::now().duration_since(self.started).as_secs_f64()
    }

    pub(crate) fn arc(&self) -> Option<Arc<Shared>> {
        self.me.upgrade()
    }

    /// Identifies one connection session of one device.
    pub(crate) fn new_epoch(&self) -> u64 {
        self.next_epoch.fetch_add(1, Ordering::Relaxed)
    }

    /// Identifies the lines of one typed action.
    pub(crate) fn new_group(&self) -> u64 {
        self.next_group.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn find(&self, id: &str) -> Result<Arc<Dev>> {
        self.devices
            .lock()
            .iter()
            .find(|d| d.id == id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("device {id}")))
    }

    pub(crate) fn all(&self) -> Vec<Arc<Dev>> {
        self.devices.lock().clone()
    }

    pub(crate) fn configs(&self) -> Vec<DeviceConfig> {
        self.all()
            .iter()
            .map(|dev| dev.core.lock().config.clone())
            .collect()
    }

    // ── log ──

    /// Append a line to the device log and emit it. Safe to call under a device lock.
    pub(crate) fn log(
        &self,
        device: Option<&str>,
        dir: LogDir,
        text: &str,
        origin: Option<&CommandOrigin>,
        command: Option<CommandId>,
    ) {
        self.log_at(now_ms(), device, dir, text, origin, command);
    }

    pub(crate) fn log_at(
        &self,
        ts: u64,
        device: Option<&str>,
        dir: LogDir,
        text: &str,
        origin: Option<&CommandOrigin>,
        command: Option<CommandId>,
    ) {
        // Emitted under the log lock so that events arrive in `seq` order.
        let mut log = self.log.lock();
        let line = log.push(ts, device, dir, text, origin, command);
        self.bus.emit(CoreEvent::Log { line });
    }

    // ── commands ──

    /// Store the newer copy of a command and emit it. Called under the device lock, so the
    /// events of one command arrive in the order of its states.
    pub(crate) fn publish(&self, record: &CommandRecord) {
        self.history.lock().update(record);
        self.bus.emit(CoreEvent::Command {
            command: record.clone(),
        });
    }

    // ── device snapshots ──

    /// The device's snapshot may have changed: emit `device` now, or shortly when the last
    /// one went out less than [`DEVICE_EVENT_INTERVAL`] ago (bursts are coalesced; the final
    /// state is always sent). `urgent` skips the spacing (connection and quarantine changes).
    pub(crate) fn touch(&self, dev: &Arc<Dev>, core: &mut Core, urgent: bool) {
        if core.removed {
            return;
        }
        let now = Instant::now();
        let due = core
            .last_emit_at
            .is_none_or(|at| now.duration_since(at) >= DEVICE_EVENT_INTERVAL);
        if urgent || (due && !core.flush_scheduled) {
            self.emit_device(core, now);
            return;
        }
        if core.flush_scheduled {
            return;
        }
        let Some(shared) = self.arc() else {
            return;
        };
        let when = core.last_emit_at.unwrap_or(now) + DEVICE_EVENT_INTERVAL;
        core.flush_scheduled = true;
        let dev = dev.clone();
        self.rt.spawn(async move {
            tokio::time::sleep_until(when).await;
            let mut core = dev.core.lock();
            core.flush_scheduled = false;
            if !core.removed {
                shared.emit_device(&mut core, Instant::now());
            }
        });
    }

    fn emit_device(&self, core: &mut Core, now: Instant) {
        let info = core.snapshot();
        if core.last_emitted.as_ref() == Some(&info) {
            return;
        }
        core.last_emit_at = Some(now);
        core.last_emitted = Some(info.clone());
        self.bus.emit(CoreEvent::Device { device: info });
    }
}
