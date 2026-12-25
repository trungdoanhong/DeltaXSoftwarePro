//! Events the core pushes to the UI (and to MCP subscribers), and the bus that carries them.
//!
//! Every module emits on the same [`Bus`]; the Tauri shell batches events to the webview
//! (`subscribe_events`). Events carry whole snapshots (`DeviceInfo`, `WorkerInfo`, …) so the UI
//! never has to merge partial updates.

use crate::types::*;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

// Events are short-lived and sent whole; boxing the big snapshots would only add noise.
#[allow(clippy::large_enum_variant)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CoreEvent {
    /// The list of serial ports changed (hot-plug).
    Ports {
        ports: Vec<PortInfo>,
    },
    /// A device was added or anything in its snapshot changed.
    Device {
        device: DeviceInfo,
    },
    DeviceRemoved {
        id: DeviceId,
    },
    /// One line of the device log (TX/RX/info).
    Log {
        line: LogLine,
    },
    /// A command changed state (queued → sent → done/failed/timedOut/cancelled).
    Command {
        command: CommandRecord,
    },
    Cell {
        cell: CellState,
    },
    Worker {
        worker: WorkerInfo,
    },
    WorkerOutput {
        output: WorkerOutput,
    },
    /// A program was created, saved, renamed or re-bound to a device.
    Program {
        program: ProgramMeta,
    },
    ProgramRemoved {
        id: ProgramId,
    },
    Vars {
        changed: Vec<VarEntry>,
        removed: Vec<String>,
    },
    /// Another project was opened (or the current one renamed): the UI reloads devices,
    /// programs, variables and layout.
    Project {
        project: ProjectInfo,
    },
    Settings {
        settings: Settings,
    },
    McpStatus {
        status: McpStatus,
    },
    McpActivity {
        activity: McpActivity,
    },
    /// The production journal changed (a run started or ended, a fault, the count, the
    /// setup): ask for the report again.
    Production {},
    /// The line connection changed (the PLC door, a button, the emergency stop, a command
    /// from one of them): ask for `line_status` again.
    Line {},
    /// The product chosen changed (the operator, a PLC, a program): ask for
    /// `operator_setup` again.
    Operator {},
    /// The Vision setup changed (a job, a calibration, a camera's settings), whoever changed
    /// it: ask for `vision_state` again.
    Vision {},
    /// The list of files that are damaged or cannot be saved changed: ask for
    /// `file_problems` again.
    Files {},
    /// The installed plugins changed (installed, removed, turned on or off, withdrawn by the
    /// store): ask for `plugin_list` again.
    Plugins {},
}

/// Cheap-to-clone broadcast bus. Slow subscribers lag (and are told how many events they
/// missed) instead of blocking the core.
#[derive(Clone)]
pub struct Bus {
    tx: broadcast::Sender<CoreEvent>,
}

impl Bus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(16_384);
        Self { tx }
    }

    /// Emit an event. Never blocks and never fails (no subscriber is fine).
    pub fn emit(&self, event: CoreEvent) {
        let _ = self.tx.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.tx.subscribe()
    }
}

impl Default for Bus {
    fn default() -> Self {
        Self::new()
    }
}
