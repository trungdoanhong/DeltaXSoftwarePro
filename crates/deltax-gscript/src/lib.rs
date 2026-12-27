//! GScript: the scripting language of Delta X Software.
//!
//! * [`analyze`] checks a program before it may run (`GS1xxx` errors, `GS2xxx` warnings).
//! * [`reference`] lists the language for the editor and for AI assistants.
//! * [`WorkerPool`] runs programs, one worker task each, against the device gateway, the cell
//!   supervisor and the variable store it is given.
//!
//! Programs written for the earlier Delta X Software run unchanged: the language is the same,
//! only its implementation is new. A program is compiled once (lexer → parser → statement
//! tree per line) and interpreted line by line.

mod analyzer;
mod check;
mod expr;
mod halt;
mod points;
mod program;
mod reference;
mod rename;
pub use rename::{rename_point_references, valid_point_name};
mod runtime;
mod syntax;
mod value;

use deltax_contract::*;
use std::sync::Arc;

pub use check::{named_devices, sets_check, text_check, variables_named, NamedDevices, TextCheck};

/// Check a program. `ok` is false when a diagnostic of severity `Error` exists.
///
/// Vision, tracking, object and cloud-mapping primitives are part of the language and are
/// accepted; because this build has no feature providing them, their first use gets a
/// warning (`GS2903`).
pub fn analyze(source: &str) -> ValidateResult {
    analyze_with_extensions(source, &[])
}

/// Like [`analyze`], for an app whose script extensions handle the primitives `extensions`
/// (lower-case names): those are checked as known and get no warning.
pub fn analyze_with_extensions(source: &str, extensions: &[String]) -> ValidateResult {
    let analysis = analyzer::analyze_with(source, extensions);
    ValidateResult {
        ok: !analysis.has_errors(),
        diagnostics: analysis.diagnostics,
    }
}

/// Every keyword, built-in primitive and function, with signature, summary and example.
pub fn reference() -> Vec<ReferenceItem> {
    reference::items()
}

/// What a running program may touch.
#[derive(Clone)]
pub struct RuntimeContext {
    pub bus: Bus,
    pub devices: Arc<dyn DeviceGateway>,
    pub cell: Arc<dyn CellGate>,
    pub vars: Arc<dyn VarStore>,
    /// Unknown primitives that no extension handles are a validation warning and a runtime error.
    pub extensions: Vec<Arc<dyn ScriptExtension>>,
}

/// A request to run one program.
#[derive(Clone, Debug, PartialEq)]
pub struct RunRequest {
    pub program: ProgramId,
    pub source: String,
    pub revision: u64,
    /// Device that plain G-code lines go to until the program selects another one.
    pub default_device: Option<DeviceId>,
    /// 1-based line to start at (with a fresh scope) instead of the first line.
    pub from_line: Option<u32>,
    /// The answer to `#Checked` in this run, for a program that asks for it ([`text_check`]):
    /// its own, which no other program can give and which it cannot set. `None`: `#Checked`
    /// is an ordinary variable.
    pub checked: Option<bool>,
}

/// Runs programs: one worker (a tokio task) per running program.
pub struct WorkerPool {
    pool: runtime::pool::Pool,
}

impl WorkerPool {
    /// Must be called inside a tokio runtime.
    pub fn new(ctx: RuntimeContext) -> Arc<Self> {
        Arc::new(WorkerPool {
            pool: runtime::pool::Pool::new(ctx),
        })
    }

    /// Validate and start a program. Errors: `scriptInvalid` (the worker ends `failed` with
    /// the first diagnostic), `busy` (this program is already running), or whatever
    /// `CellGate::begin_auto` refused with (`cellFaulted`, `busy`).
    pub fn start(&self, request: RunRequest) -> Result<WorkerInfo> {
        self.pool.start(request)
    }

    /// End at the current command boundary. The worker remains active until the reply.
    pub fn finish_program(&self, program: &str) -> Result<()> {
        self.pool.finish_program(program)
    }

    /// Stop a program and wait until it ended: at most 2 s, after which the worker is
    /// abandoned and reported `failed`. A stopped program ends `idle`.
    pub async fn stop(&self, program: &str) -> Result<WorkerInfo> {
        self.pool.stop(program).await
    }

    /// Stop every running program (same bound as [`WorkerPool::stop`], shared by all).
    pub async fn stop_all(&self) {
        self.pool.stop_all().await
    }

    pub fn list(&self) -> Vec<WorkerInfo> {
        self.pool.list()
    }

    pub fn get(&self, program: &str) -> Option<WorkerInfo> {
        self.pool.get(program)
    }

    /// Drop the record of a program that is not running.
    pub fn forget(&self, program: &str) {
        self.pool.forget(program)
    }
}
