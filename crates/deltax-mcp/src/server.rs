//! [`DeltaXMcp`]: the MCP tool server. One tool is one `Engine` command, nothing more.
//!
//! Every tool body runs through [`DeltaXMcp::run`], which is the single place where the
//! access rule is applied and the call is reported to the UI:
//!
//! - **read** tools always work;
//! - **control** tools (everything that changes a device, a program, a variable or the
//!   project, and everything that makes the app send a line to a device) need the operator's
//!   "Allow AI control" and fail with `controlDisabled` otherwise;
//! - **stop** tools (`stop_all`, `stop_device`) always work.
//!
//! A tool that is not listed as read or stop is a control tool, so a new tool is locked by
//! default. There is deliberately no tool for the AI-control settings, the app settings,
//! resetting a fault or switching projects.

use crate::outputs::OutputTap;
use crate::params::*;
use crate::render::{
    budget, cell_json, cell_line, command_json, compact, cut, detected_json, device_brief,
    device_full, device_line, diagnostic_text, kind_text, link_text, log_line_json, num,
    output_json, position_text, program_json, short, tag, var_from_json, var_json, var_text,
    worker_json, worker_line, Keep, HARD_LIMIT_BYTES, MAX_OUTPUT_BYTES,
};
use deltax_core::dry_run::{DryRunObstacle, DryRunReport, DryRunRequest, DryRunVerdict};
use deltax_core::policy::{self, Ai, Caller};
use deltax_core::{
    now_ms, ActionOutcome, CommandOrigin, CommandRecord, ConnectionState, CoreEvent, DeviceAction,
    DeviceInfo, DeviceKind, Engine, Error, ErrorCode, HomeState, LinkConfig, LogQuery, McpActivity,
    NewDevice, ProfileInfo, ReferenceCategory, RunOptions, Severity, ValidateResult, WorkerInfo,
    WorkerState, APP_NAME,
};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::ToolCallContext;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{tool, tool_handler, tool_router, ErrorData, RoleServer, ServerHandler};
use serde_json::{json, Map, Value};
use std::future::Future;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::broadcast::{error::RecvError, error::TryRecvError, Receiver};

/// Name the server announces, and the key of the ready-to-paste client config.
pub(crate) const SERVER_NAME: &str = "delta-x";
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Taught to the AI when it connects.
pub(crate) const INSTRUCTIONS: &str = "\
Delta X Software Pro controls Delta X robots, conveyors, encoders and sliders and runs GScript programs. These are real machines: a wrong move can hurt someone or break something. Move only what the user asked for, and when asked to \"try\" something prefer the simulator (start_demo), which is always safe.

Workflow
1. Call get_status first: devices with their connection and state, the cell mode, running programs, and whether AI control is on.
2. Read-only tools always work. Tools that change a device, a program, a variable or the project (and every tool that makes the app talk to a device) need \"Allow AI control\", which only the operator can turn on, in the app under Settings → AI control; without it they fail with controlDisabled. stop_all, stop_device and stop_program always work.
3. Connect: list_ports, then quick_connect (or connect_device for a device the project already has). start_demo adds and connects a simulated device.
4. A robot must be homed before it moves (notHomed): call home. Then jog / move_to (millimetres, mm/s), or send_command for one raw firmware line. Each call waits for the device and returns its replies. read_log pages through everything sent and received (pass its nextAfterSeq back to read only what is new).
5. Programs: gscript_reference teaches the language and a device's commands; gscript_validate checks a text before it runs; create_program / save_program store it; dry_run plays a text or a saved program on a simulated twin of the cell (it moves nothing and needs no permission: use it before every real run, and change the program until it does what was asked); run_program_and_wait (or run_program + wait_for_program) runs it and returns the verdict with the program's output. While a program runs the cell is in Auto and manual motion is refused (cellAuto).

Safety rules
- After any stop (stop_all, stop_device, the operator's Stop button) a robot is \"stopped\": it takes only questions until it is homed again. Commands sent meanwhile fail at once with stopped: do not retry them. home is a normal control tool: you may call it to continue once the user wants the robot to move again (or the operator presses Home in the app). Nothing else clears a stop.
- A timeout or a lost connection faults the cell: everything stops and the device is quarantined. recover_device reconnects it, but only the operator can reset the fault, in the app, after checking that the cell is safe. You have no tool for that: tell the user.
- Never resend a motion command whose outcome is unknown (timeout, lost connection). Look at get_status first.
- You cannot change the AI-control settings, the app settings or which project is open.

Results are one summary line, then compact JSON: camelCase keys, unknown or empty fields left out, lengths in mm, speeds in mm/s, times in ms since the Unix epoch. Large results are cut and say \"truncated\": true. Failures are tool errors that start with \"Error [code]:\" (controlDisabled, notHomed, stopped, cellAuto, cellFaulted, quarantined, timeout, deviceRejected, notConnected, notFound, invalidArgument, outOfWorkspace, scriptInvalid, scriptFault…).";

// ───────────────────────────── access rule ─────────────────────────────

/// What a tool needs in order to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    /// Looks only. Always allowed.
    Read,
    /// Changes something or talks to a device. Needs "Allow AI control".
    Control,
    /// Stops motion. Always allowed, in every mode.
    Stop,
}

/// The command of the frontend contract a tool makes, where the two are not named alike: the
/// one table of rights (`deltax_core::policy`) has a row for each.
const COMMAND_OF: &[(&str, &str)] = &[
    ("get_status", "list_devices"),
    ("get_device", "list_devices"),
    ("get_command", "command_status"),
    ("read_log", "log_query"),
    ("get_cell", "cell_state"),
    ("wait_for_program", "list_workers"),
    ("list_variables", "list_vars"),
    ("get_variable", "list_vars"),
    ("get_project", "project_info"),
    ("set_variable", "set_var"),
    ("delete_variable", "delete_var"),
    ("recover_device", "cell_recover_device"),
    ("run_program_and_wait", "run_program"),
    ("home", "device_action"),
    ("jog", "device_action"),
    ("move_to", "device_action"),
    ("set_motion", "device_action"),
    ("set_motors", "device_action"),
    ("set_output", "device_action"),
    ("set_end_effector", "device_action"),
    ("select_end_effector", "device_action"),
    ("read_inputs", "device_action"),
    ("read_position", "device_action"),
    ("encoder_read", "device_action"),
    ("encoder_reset", "device_action"),
    ("encoder_auto_report", "device_action"),
    ("conveyor_run", "device_action"),
    ("conveyor_move_to", "device_action"),
    ("conveyor_set_mode", "device_action"),
    ("slider_move_to", "device_action"),
    ("slider_release", "device_action"),
];

fn command_of(tool: &str) -> &str {
    COMMAND_OF
        .iter()
        .find(|(name, _)| *name == tool)
        .map_or(tool, |(_, command)| command)
}

/// The access a tool needs. Anything not known to be harmless is a control tool.
pub(crate) fn access_of(tool: &str) -> Access {
    match policy::rule(command_of(tool)).map(|rule| rule.ai) {
        Some(Ai::Read) => Access::Read,
        Some(Ai::Stop) => Access::Stop,
        _ => Access::Control,
    }
}

/// Every tool with its schema. The list is static: it does not depend on an engine, so the
/// stdio proxy can show it while the app is closed.
pub(crate) fn tool_list() -> &'static [Tool] {
    static TOOLS: OnceLock<Vec<Tool>> = OnceLock::new();
    TOOLS.get_or_init(|| DeltaXMcp::tool_router().list_all())
}

/// What `initialize` answers, for the tool server and for the stdio proxy alike.
pub(crate) fn server_config() -> ServerConfig {
    let mut server = Implementation::new(SERVER_NAME, VERSION);
    server.title = Some(APP_NAME.to_string());
    ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
        .with_server_info(server)
        .with_instructions(INSTRUCTIONS)
}

// ───────────────────────────── results ─────────────────────────────

/// Every error result starts with this, followed by the error code and `]:`.
pub(crate) const ERROR_PREFIX: &str = "Error [";

/// What a tool did, before it becomes a [`CallToolResult`].
struct Outcome {
    summary: String,
    data: Value,
}

/// Why a tool failed, with anything worth showing next to the error (the command record
/// with the device's replies, a program's output…).
struct Failure {
    error: Error,
    data: Option<Value>,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self { error, data: None }
    }
}

type ToolResult = Result<Outcome, Failure>;

fn ok(summary: impl Into<String>, data: Value) -> ToolResult {
    Ok(Outcome {
        summary: summary.into(),
        data,
    })
}

/// Advice appended to an error so that the AI knows what to do next.
fn hint(code: ErrorCode) -> Option<&'static str> {
    Some(match code {
        ErrorCode::ControlDisabled => {
            "Read-only tools, stop_all, stop_device and stop_program still work. Only the operator can allow AI control, in the app under Settings → AI control."
        }
        ErrorCode::CellFaulted => {
            "The cell is faulted. Only the operator can reset a fault, in the app, after checking that the cell is safe: there is no tool for it, so tell the user. get_cell shows the fault; recover_device reconnects a quarantined device."
        }
        ErrorCode::Quarantined => {
            "The device is isolated after a timeout or a lost connection. recover_device reconnects it; the fault itself can only be reset by the operator in the app."
        }
        ErrorCode::ConfirmRequired => {
            "Only the operator can confirm this, in the app. There is no tool for it: tell the user."
        }
        ErrorCode::NotHomed => "Home the device first (home).",
        ErrorCode::Stopped => {
            "The robot was stopped: it takes only questions until it is homed again (the operator presses Home in the app, or call home once the user wants it to move again). Do not retry the command."
        }
        ErrorCode::CellAuto => {
            "A program is running. Wait for it (wait_for_program) or stop it (stop_program, stop_all) first."
        }
        ErrorCode::Timeout => {
            "The outcome is unknown: do not send the command again. Look at get_status first."
        }
        ErrorCode::NotConnected => "Connect the device first (connect_device).",
        ErrorCode::ScriptInvalid => "gscript_validate lists every problem with its line.",
        _ => return None,
    })
}

fn render_ok(outcome: &Outcome) -> String {
    let data = outcome.data.to_string();
    if data.len() <= HARD_LIMIT_BYTES {
        return format!("{}\n{data}", outcome.summary);
    }
    // A tool forgot to budget its result: still answer with valid JSON.
    let (preview, _) = cut(&data, MAX_OUTPUT_BYTES / 2);
    format!(
        "{}\n{}",
        outcome.summary,
        json!({
            "truncated": true,
            "note": "the result was too large; this is the beginning of it as text",
            "preview": preview,
        })
    )
}

fn render_err(failure: &Failure) -> String {
    let code = tag(&failure.error.code);
    let mut error = Map::new();
    error.insert("code".into(), json!(code));
    error.insert("message".into(), json!(failure.error.message));
    let mut line = format!("{ERROR_PREFIX}{code}]: {}", failure.error.message);
    if let Some(hint) = hint(failure.error.code) {
        error.insert("hint".into(), json!(hint));
        if !line.ends_with(['.', '!', '?']) {
            line.push('.');
        }
        line.push(' ');
        line.push_str(hint);
    }
    let mut data = Map::new();
    data.insert("error".into(), Value::Object(error));
    if let Some(Value::Object(extra)) = &failure.data {
        for (key, value) in extra {
            data.insert(key.clone(), value.clone());
        }
    }
    format!("{line}\n{}", Value::Object(data))
}

fn result_text(result: &CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|block| block.as_text())
        .map(|text| text.text.as_str())
        .collect()
}

/// An error result for a problem found before any tool body ran.
pub(crate) fn error_result(code: &str, message: &str) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(format!(
        "{ERROR_PREFIX}{code}]: {message}\n{}",
        json!({"error": {"code": code, "message": message}})
    ))])
}

// ───────────────────────────── the server ─────────────────────────────

/// Where the tool server runs; reported by `get_status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Inside the desktop app: the AI and the operator share one engine.
    App,
    /// `<app> mcp --headless`: its own engine, no window.
    Headless,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::App => "app",
            Mode::Headless => "headless",
        }
    }
}

/// MCP server exposing the engine as tools. Cheap to clone (one clone per client session).
#[derive(Clone)]
pub(crate) struct DeltaXMcp {
    engine: Arc<Engine>,
    outputs: Arc<OutputTap>,
    mode: Mode,
    tool_router: Arc<ToolRouter<DeltaXMcp>>,
}

const DEFAULT_WAIT_MS: u64 = 30_000;
const MAX_WAIT_MS: u64 = 600_000;
const DEFAULT_OUTPUT_LINES: u32 = 50;
const MAX_OUTPUT_LINES: u32 = 500;
const DEFAULT_LOG_LINES: u32 = 200;
const MAX_LOG_LINES: u32 = 2_000;

/// How a wait for a program ended.
struct Waited {
    /// `None`: the program has never been run.
    worker: Option<WorkerInfo>,
    timed_out: bool,
}

impl DeltaXMcp {
    pub(crate) fn new(engine: Arc<Engine>, outputs: Arc<OutputTap>, mode: Mode) -> Self {
        Self {
            engine,
            outputs,
            mode,
            tool_router: Arc::new(Self::tool_router()),
        }
    }

    // ── the one path every tool takes ──

    /// Apply the access rule, run the tool, report the call to the UI.
    ///
    /// `label` says what was asked in a few words (`send_command robot0 "G28"`); it is what
    /// the operator reads in the app's AI activity list. `work` is not polled at all when
    /// the access rule refuses the call.
    async fn run(
        &self,
        tool: &'static str,
        label: String,
        work: impl Future<Output = ToolResult>,
    ) -> CallToolResult {
        let caller = Caller::Ai {
            allowed: self.engine.control_allowed(),
        };
        let result = match policy::may(&caller, command_of(tool)) {
            Ok(()) => work.await,
            Err(error) => Err(error.into()),
        };
        match result {
            Ok(outcome) => {
                self.report(tool, label, true);
                CallToolResult::success(vec![ContentBlock::text(render_ok(&outcome))])
            }
            Err(failure) => {
                let code = tag(&failure.error.code);
                self.report(tool, format!("{label} — {code}"), false);
                CallToolResult::error(vec![ContentBlock::text(render_err(&failure))])
            }
        }
    }

    fn report(&self, tool: &str, summary: String, ok: bool) {
        tracing::debug!(tool, ok, %summary, "mcp tool call");
        self.engine.record_mcp_activity(McpActivity {
            ts: now_ms(),
            tool: tool.to_string(),
            summary: short(&summary, 200),
            ok,
            // Stop tools change the machines too, even though they need no permission.
            control: access_of(tool) != Access::Read,
        });
    }

    // ── helpers ──

    /// Run a (possibly slow) synchronous engine call off the async threads.
    async fn blocking<T, F>(&self, call: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: FnOnce(&Engine) -> Result<T, Error> + Send + 'static,
    {
        let engine = self.engine.clone();
        tokio::task::spawn_blocking(move || call(&engine))
            .await
            .map_err(|e| Error::internal(format!("task failed: {e}")))?
    }

    fn device(&self, id: &str) -> Result<DeviceInfo, Error> {
        let id = id.trim();
        self.engine.get_device(id).map_err(|_| {
            let known: Vec<String> = self
                .engine
                .list_devices()
                .into_iter()
                .map(|d| d.config.id)
                .collect();
            let known = if known.is_empty() {
                "the project has no devices yet: start_demo adds a simulated one, quick_connect a real one".to_string()
            } else {
                format!("devices: {}", known.join(", "))
            };
            Error::not_found(format!("device \"{id}\"")).with_detail(&known)
        })
    }

    fn profile(&self, id: &str) -> Result<ProfileInfo, Error> {
        let profiles = self.engine.list_profiles();
        let known: Vec<&str> = profiles.iter().map(|p| p.id.as_str()).collect();
        profiles
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| {
                Error::not_found(format!("profile \"{id}\""))
                    .with_detail(&format!("profiles: {}", known.join(", ")))
            })
    }

    fn worker(&self, program: &str) -> Option<WorkerInfo> {
        self.engine
            .list_workers()
            .into_iter()
            .find(|w| w.program == program)
    }

    /// Run a typed action and describe what the device looks like afterwards.
    async fn act(&self, device: &str, action: DeviceAction, done: &str) -> ToolResult {
        let device = device.trim();
        let outcome = self
            .engine
            .device_action(device, action, CommandOrigin::Mcp)
            .await?;
        ok(
            format!("{done}: {}", device_line(&outcome.device)),
            action_json(&outcome),
        )
    }

    /// Wait until the program's run ends or `timeout` passes. `events` must have been
    /// subscribed before the state was first looked at (or the program started), so that
    /// the end cannot slip between the look and the wait.
    async fn wait_worker(
        &self,
        events: &mut Receiver<CoreEvent>,
        program: &str,
        timeout: Duration,
    ) -> Waited {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            match self.worker(program) {
                Some(worker) if worker.state.is_active() => {}
                worker => {
                    return Waited {
                        worker,
                        timed_out: false,
                    }
                }
            }
            // Sleep until something about this program changes.
            loop {
                match tokio::time::timeout_at(deadline, events.recv()).await {
                    Err(_) => {
                        return Waited {
                            worker: self.worker(program),
                            timed_out: true,
                        }
                    }
                    Ok(Ok(CoreEvent::Worker { worker })) if worker.program == program => break,
                    Ok(Ok(_)) => {}
                    // Missed events: look at the state again.
                    Ok(Err(RecvError::Lagged(_))) => break,
                    Ok(Err(RecvError::Closed)) => {
                        return Waited {
                            worker: self.worker(program),
                            timed_out: false,
                        }
                    }
                }
            }
        }
    }

    /// The verdict of a program run with the tail of its output.
    async fn program_report(
        &self,
        program: &str,
        waited: Waited,
        output_lines: Option<u32>,
    ) -> ToolResult {
        let Some(worker) = waited.worker else {
            return ok(
                format!("{program} has not been run yet"),
                json!({"program": program, "state": "idle", "finished": false, "ran": false}),
            );
        };
        let lines = output_lines
            .unwrap_or(DEFAULT_OUTPUT_LINES)
            .clamp(1, MAX_OUTPUT_LINES) as usize;
        if let Some(finished_at) = worker.finished_at {
            self.outputs.settle(program, finished_at).await;
        }
        let tail = self.outputs.tail(program, lines);
        let output = budget(
            tail.lines.iter().map(output_json).collect(),
            MAX_OUTPUT_BYTES / 2,
            Keep::Tail,
        );
        let earlier = tail.earlier + output.omitted as u64;
        let finished = !worker.state.is_active();
        let stopped = worker.state == WorkerState::Idle && worker.finished_at.is_some();

        let mut data = match worker_json(&worker) {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        data.insert("finished".into(), json!(finished));
        if waited.timed_out {
            data.insert("timedOut".into(), json!(true));
        }
        if stopped {
            data.insert("stopped".into(), json!(true));
        }
        if earlier > 0 {
            data.insert("outputOmitted".into(), json!(earlier));
            data.insert("truncated".into(), json!(true));
        }
        let shown = output.items.len();
        data.insert("output".into(), Value::Array(output.items));
        let data = Value::Object(data);

        let state = worker_line(&worker);
        match worker.state {
            WorkerState::Failed | WorkerState::Faulted => {
                let code = if worker.state == WorkerState::Faulted {
                    ErrorCode::CellFaulted
                } else {
                    ErrorCode::ScriptFault
                };
                Err(Failure {
                    error: Error::new(code, format!("program {program} {state}.")),
                    data: Some(data),
                })
            }
            _ if waited.timed_out => ok(
                format!(
                    "{program} is still {state} (the wait timed out; wait_for_program keeps waiting, stop_program ends it)"
                ),
                data,
            ),
            _ => {
                let took = match (worker.started_at, worker.finished_at) {
                    (Some(start), Some(end)) => {
                        format!(" in {} s", num(end.saturating_sub(start) as f64 / 1000.0))
                    }
                    _ => String::new(),
                };
                ok(
                    format!("{program} {state}{took}, {shown} output line(s)"),
                    data,
                )
            }
        }
    }

    /// The final record of the raw command that just failed, when the device got that far.
    fn failed_command(
        &self,
        events: &mut Receiver<CoreEvent>,
        device: &str,
        text: &str,
    ) -> Option<CommandRecord> {
        let mut found = None;
        loop {
            match events.try_recv() {
                Ok(CoreEvent::Command { command })
                    if command.device == device
                        && command.origin == CommandOrigin::Mcp
                        && command.text.trim() == text =>
                {
                    found = Some(command);
                }
                Ok(_) | Err(TryRecvError::Lagged(_)) => {}
                Err(TryRecvError::Empty) | Err(TryRecvError::Closed) => break,
            }
        }
        let found = found?;
        Some(self.engine.command_status(found.id).unwrap_or(found))
    }

    fn validation(result: &ValidateResult) -> (usize, usize) {
        let count = |severity| {
            result
                .diagnostics
                .iter()
                .filter(|d| d.severity == severity)
                .count()
        };
        (count(Severity::Error), count(Severity::Warning))
    }

    /// One clause about a text that was just stored: `valid`, `2 warning(s)`, `3 error(s)…`.
    fn validation_note(result: &ValidateResult) -> String {
        match Self::validation(result) {
            (0, 0) => "valid".to_string(),
            (0, warnings) => format!("valid, {warnings} warning(s)"),
            (errors, _) => {
                let first = result
                    .diagnostics
                    .iter()
                    .find(|d| d.severity == Severity::Error)
                    .map(|d| format!(" — first: {}", short(&diagnostic_text(d), 160)))
                    .unwrap_or_default();
                format!("NOT valid: {errors} error(s){first}; it will not run until fixed (gscript_validate)")
            }
        }
    }
}

/// `Error::not_found("device x")` with a sentence that says what does exist.
trait WithDetail {
    fn with_detail(self, detail: &str) -> Self;
}

impl WithDetail for Error {
    fn with_detail(mut self, detail: &str) -> Self {
        self.message = format!("{} ({detail})", self.message);
        self
    }
}

fn action_json(outcome: &ActionOutcome) -> Value {
    let commands = budget(
        outcome.commands.iter().map(command_json).collect(),
        MAX_OUTPUT_BYTES / 2,
        Keep::Tail,
    );
    let mut data = Map::new();
    if commands.truncated() {
        data.insert("truncated".into(), json!(true));
        data.insert("commandsOmitted".into(), json!(commands.omitted));
    }
    data.insert("commands".into(), Value::Array(commands.items));
    data.insert("device".into(), device_brief(&outcome.device));
    Value::Object(data)
}

/// Variable names are written `#Count` in programs and `Count` everywhere else.
fn var_name(name: &str) -> Result<String, Error> {
    let name = name.trim().trim_start_matches('#').trim();
    if name.is_empty() {
        return Err(Error::invalid("the variable name is empty"));
    }
    Ok(name.to_string())
}

/// Next step for a device that was just connected.
fn connected_note(info: &DeviceInfo) -> &'static str {
    match &info.state.robot {
        Some(robot) if robot.stopped => " It is stopped: home it before moving.",
        Some(robot) if robot.homed != HomeState::Homed => " Home it before moving (home).",
        _ => "",
    }
}

#[tool_router]
impl DeltaXMcp {
    // ───────────── overview ─────────────

    #[tool(
        description = "Start here. One call for the whole picture: app version and mode, the open project, every device with its connection and state (homed, stopped, position, quarantined), the cell mode and fault, running programs, safety settings, and whether AI control is allowed.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_status(&self) -> CallToolResult {
        self.run("get_status", "get_status".into(), async {
            let engine = &self.engine;
            let app = engine.app_info();
            let project = engine.project_info();
            let devices = engine.list_devices();
            let cell = engine.cell_state();
            let workers = engine.list_workers();
            let settings = engine.get_settings();
            let allowed = self.engine.control_allowed();
            let (running, ended): (Vec<&WorkerInfo>, Vec<&WorkerInfo>) =
                workers.iter().partition(|w| w.state.is_active());
            let ended: Vec<Value> = ended
                .into_iter()
                .filter(|w| w.finished_at.is_some())
                .map(worker_json)
                .collect();

            let devices_text = if devices.is_empty() {
                "no devices (start_demo adds a simulated robot)".to_string()
            } else {
                devices
                    .iter()
                    .map(device_line)
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            let programs_text = if running.is_empty() {
                "no program running".to_string()
            } else {
                format!(
                    "running: {}",
                    running
                        .iter()
                        .map(|w| w.program.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let control_text = if allowed {
                "AI control ON"
            } else {
                "AI control OFF (read-only; stop_all and stop_device still work)"
            };
            let summary = format!(
                "{} {} ({}), project \"{}\": {}. {}; {}. {}",
                app.name,
                app.version,
                self.mode.name(),
                project.name,
                short(&devices_text, 600),
                cell_line(&cell),
                programs_text,
                control_text
            );
            let listed = budget(
                devices.iter().map(device_brief).collect(),
                MAX_OUTPUT_BYTES / 2,
                Keep::Head,
            );
            let mut data = json!({
                "app": {
                    "name": app.name,
                    "version": app.version,
                    "mode": self.mode.name(),
                    "os": app.os,
                    "arch": app.arch,
                },
                "aiControl": {
                    "allowed": allowed,
                    "changedBy": "the operator only, in the app: Settings → AI control",
                },
                "project": {
                    "name": project.name,
                    "path": project.path,
                    "isDefault": project.is_default,
                },
                "cell": cell_json(&cell),
                "devices": listed.items,
                "programs": {
                    "count": engine.list_programs().len(),
                    "running": running.iter().map(|w| worker_json(w)).collect::<Vec<_>>(),
                    "lastRuns": ended,
                },
                "safety": {
                    "requireHome": settings.safety.require_home,
                    "cautiousMotion": settings.safety.cautious_motion,
                    "commandTimeoutMs": settings.safety.command_timeout_ms,
                    "motionTimeoutMs": settings.safety.motion_timeout_ms,
                    // Every robot move is capped at this speed (mm/s); null when off. Only
                    // the operator can change it, in the app's settings.
                    "speedLimit": settings.safety.speed_cap(),
                },
            });
            if listed.truncated() {
                data["truncated"] = json!(true);
                data["devicesOmitted"] = json!(listed.omitted);
            }
            ok(summary, data)
        })
        .await
    }

    #[tool(
        description = "The open project: name, folder, how many devices, programs and variables it has, and the recently opened projects. Projects are opened and created only by the operator in the app.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_project(&self) -> CallToolResult {
        self.run("get_project", "get_project".into(), async {
            let engine = &self.engine;
            let project = engine.project_info();
            let devices = engine.list_devices().len();
            let programs = engine.list_programs().len();
            let variables = engine.list_vars(None).len();
            let recent = budget(
                engine.recent_projects().iter().map(compact).collect(),
                MAX_OUTPUT_BYTES / 2,
                Keep::Head,
            );
            ok(
                format!(
                    "project \"{}\" at {}: {devices} device(s), {programs} program(s), {variables} variable(s)",
                    project.name, project.path
                ),
                json!({
                    "project": compact(&project),
                    "devices": devices,
                    "programs": programs,
                    "variables": variables,
                    "recent": recent.items,
                }),
            )
        })
        .await
    }

    // ───────────── ports, profiles, scan ─────────────

    #[tool(
        description = "List the serial ports of this computer (name, USB product, ids) and which device of the project uses each. Nothing is sent to any port.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_ports(&self) -> CallToolResult {
        self.run("list_ports", "list_ports".into(), async {
            let ports = self.blocking(|engine| engine.list_ports()).await?;
            let devices = self.engine.list_devices();
            let rows: Vec<Value> = ports
                .iter()
                .map(|port| {
                    let mut row = Map::new();
                    row.insert("name".into(), json!(port.name));
                    row.insert("label".into(), json!(port.label));
                    row.insert("kind".into(), json!(port.kind));
                    if let Some(vid) = port.vid {
                        row.insert("vid".into(), json!(format!("{vid:04X}")));
                    }
                    if let Some(pid) = port.pid {
                        row.insert("pid".into(), json!(format!("{pid:04X}")));
                    }
                    for (key, value) in [
                        ("serialNumber", &port.serial_number),
                        ("manufacturer", &port.manufacturer),
                        ("product", &port.product),
                    ] {
                        if let Some(value) = value {
                            row.insert(key.into(), json!(value));
                        }
                    }
                    let bound = devices.iter().find(|d| {
                        matches!(&d.config.link, LinkConfig::Serial { port: p, .. } if *p == port.name)
                    });
                    if let Some(device) = bound {
                        row.insert("device".into(), json!(device.config.id));
                        row.insert("connection".into(), json!(device.connection));
                    }
                    Value::Object(row)
                })
                .collect();
            let names: Vec<String> = ports
                .iter()
                .map(|p| {
                    if p.label == p.name {
                        p.name.clone()
                    } else {
                        format!("{} ({})", p.name, p.label)
                    }
                })
                .collect();
            let summary = if ports.is_empty() {
                "no serial ports found".to_string()
            } else {
                format!("{} port(s): {}", ports.len(), short(&names.join(", "), 400))
            };
            let rows = budget(rows, MAX_OUTPUT_BYTES, Keep::Head);
            let mut data = json!({"ports": rows.items});
            if rows.truncated() {
                data["truncated"] = json!(true);
            }
            ok(summary, data)
        })
        .await
    }

    #[tool(
        description = "List the device models the app knows (profiles): id, kind, axes, workspace, motion limits, tools, inputs/outputs, and whether the simulator can play it. Use the id with add_device, quick_connect, start_demo and gscript_reference.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_profiles(&self) -> CallToolResult {
        self.run("list_profiles", "list_profiles".into(), async {
            let profiles = self.engine.list_profiles();
            let names: Vec<String> = profiles
                .iter()
                .map(|p| format!("{} ({})", p.id, kind_text(p.kind)))
                .collect();
            let rows = budget(
                profiles.iter().map(compact).collect(),
                MAX_OUTPUT_BYTES,
                Keep::Head,
            );
            let mut data = json!({"profiles": rows.items});
            if rows.truncated() {
                data["truncated"] = json!(true);
            }
            ok(
                format!("{} profile(s): {}", profiles.len(), names.join(", ")),
                data,
            )
        })
        .await
    }

    #[tool(
        description = "Ask every free serial port what is on it, like the app's start screen does: sends only the identification questions (IsDelta, IsXConveyor…). Returns each port with the device found. Opening a port can restart some boards, so this needs AI control; it sends nothing when the operator turned automatic probing off."
    )]
    async fn scan_devices(&self) -> CallToolResult {
        self.run("scan_devices", "scan_devices".into(), async {
            let rows = self.engine.scan_devices(CommandOrigin::Mcp).await?;
            let found: Vec<String> = rows
                .iter()
                .filter_map(|row| {
                    let probe = row.probe.as_ref()?;
                    Some(format!(
                        "{} = {}",
                        row.port.name,
                        probe
                            .profile
                            .clone()
                            .unwrap_or_else(|| kind_text(probe.kind).to_string())
                    ))
                })
                .collect();
            let summary = match (rows.len(), found.is_empty()) {
                (0, _) => "no serial ports found".to_string(),
                (n, true) => format!("{n} port(s), no Delta X device recognised"),
                (n, false) => format!("{n} port(s): {}", short(&found.join(", "), 400)),
            };
            let rows = budget(
                rows.iter().map(detected_json).collect(),
                MAX_OUTPUT_BYTES,
                Keep::Head,
            );
            let mut data = json!({"ports": rows.items});
            if rows.truncated() {
                data["truncated"] = json!(true);
            }
            ok(summary, data)
        })
        .await
    }

    // ───────────── devices ─────────────

    #[tool(
        description = "Every device of the project with its full state: configuration, connection, identity read from the device, command queue, and the live state (robot: homed, stopped, position, motion parameters, tool, inputs/outputs; conveyor; encoder; slider).",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_devices(&self) -> CallToolResult {
        self.run("list_devices", "list_devices".into(), async {
            let devices = self.engine.list_devices();
            let summary = if devices.is_empty() {
                "no devices (start_demo adds a simulated robot, quick_connect a real one)"
                    .to_string()
            } else {
                short(
                    &devices
                        .iter()
                        .map(device_line)
                        .collect::<Vec<_>>()
                        .join("; "),
                    800,
                )
            };
            let rows = budget(
                devices.iter().map(device_full).collect(),
                MAX_OUTPUT_BYTES,
                Keep::Head,
            );
            let mut data = json!({"devices": rows.items});
            if rows.truncated() {
                data["truncated"] = json!(true);
                data["devicesOmitted"] = json!(rows.omitted);
            }
            ok(summary, data)
        })
        .await
    }

    #[tool(
        description = "One device in full, plus what its model can do (axes, workspace, motion limits, tools, number of inputs and outputs). The state is what the app last knew: read_position and read_inputs ask the device itself.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_device(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("get_device {}", p.device.trim());
        self.run("get_device", label, async {
            let info = self.device(&p.device)?;
            let mut data = device_full(&info);
            if let Ok(profile) = self.profile(&info.config.profile) {
                data["model"] = compact(&profile);
            }
            ok(device_line(&info), data)
        })
        .await
    }

    #[tool(
        description = "Add a device to the project without connecting it. Say how it is reached: port (serial), host + tcp_port (network) or simulated: true. The app assigns the id (robot0, conveyor0…). To add and connect in one step use quick_connect, or start_demo for a simulated device."
    )]
    async fn add_device(&self, Parameters(p): Parameters<AddDeviceArgs>) -> CallToolResult {
        let label = format!("add_device {}", p.profile.trim());
        self.run("add_device", label, async {
            let profile = self.profile(p.profile.trim())?;
            let simulated = p.simulated.unwrap_or(false).then(|| profile.id.clone());
            let link = link_from(p.port, p.baud, p.host, p.tcp_port, simulated)?.ok_or_else(
                || {
                    Error::invalid(
                        "say how the device is reached: port (serial), host + tcp_port (network) or simulated: true",
                    )
                },
            )?;
            let info = self.engine.add_device(NewDevice {
                name: p.name,
                kind: profile.kind,
                profile: profile.id,
                link,
            }, CommandOrigin::Mcp)?;
            ok(
                format!(
                    "added {} ({}, {}); connect it with connect_device",
                    info.config.id,
                    info.config.name,
                    link_text(&info.config.link)
                ),
                device_full(&info),
            )
        })
        .await
    }

    #[tool(
        description = "Change a device of the project: name, auto-connect, safe Z, mounted tool, and — only while it is disconnected — its profile or link. Only the fields you pass change."
    )]
    async fn update_device(&self, Parameters(p): Parameters<UpdateDeviceArgs>) -> CallToolResult {
        let label = format!("update_device {}", p.device.trim());
        self.run("update_device", label, async {
            let info = self.device(&p.device)?;
            let before = info.config.clone();
            let mut config = info.config;
            if let Some(name) = p.name {
                config.name = name;
            }
            if let Some(auto_connect) = p.auto_connect {
                config.auto_connect = auto_connect;
            }
            if let Some(profile) = &p.profile {
                config.profile = self.profile(profile.trim())?.id;
            }
            let simulated = p.simulated.unwrap_or(false).then(|| config.profile.clone());
            if let Some(link) = link_from(p.port, p.baud, p.host, p.tcp_port, simulated)? {
                config.link = link;
            } else if let LinkConfig::Simulated { model } = &mut config.link {
                // A simulated device plays whatever its profile is.
                *model = config.profile.clone();
            }
            if let Some(safe_z) = p.safe_z {
                config.options.safe_z = Some(safe_z);
            }
            if let Some(kind) = p.end_effector {
                config.options.end_effector = kind.into();
            }
            if config == before {
                return Err(Error::invalid("nothing to change: pass at least one field").into());
            }
            let info = self.engine.update_device(config, CommandOrigin::Mcp)?;
            ok(
                format!("updated {}", device_line(&info)),
                device_full(&info),
            )
        })
        .await
    }

    #[tool(
        description = "Remove a device from the project (it is disconnected first). Programs that name it will fail until it exists again."
    )]
    async fn remove_device(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("remove_device {}", p.device.trim());
        self.run("remove_device", label, async {
            let info = self.device(&p.device)?;
            self.engine
                .remove_device(&info.config.id, CommandOrigin::Mcp)
                .await?;
            ok(
                format!("removed {} ({})", info.config.id, info.config.name),
                json!({"removed": info.config.id}),
            )
        })
        .await
    }

    #[tool(
        description = "Connect a device of the project: opens its link, checks what answers and reads its identity. Connecting only asks questions; it never moves or resumes a robot. A robot must then be homed (home) before it moves."
    )]
    async fn connect_device(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("connect_device {}", p.device.trim());
        self.run("connect_device", label, async {
            let id = self.device(&p.device)?.config.id;
            let info = match self.engine.connect_device(&id, CommandOrigin::Mcp).await {
                Ok(info) => info,
                // Asking twice is not a failure.
                Err(e) if e.is(ErrorCode::AlreadyConnected) => self.device(&id)?,
                Err(e) => return Err(e.into()),
            };
            ok(
                format!("{}.{}", device_line(&info), connected_note(&info)),
                device_full(&info),
            )
        })
        .await
    }

    #[tool(
        description = "Disconnect a device: cancels what is queued for it and closes its link. The device stays in the project."
    )]
    async fn disconnect_device(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("disconnect_device {}", p.device.trim());
        self.run("disconnect_device", label, async {
            let id = self.device(&p.device)?.config.id;
            let info = self
                .engine
                .disconnect_device(&id, CommandOrigin::Mcp)
                .await?;
            ok(device_line(&info), device_full(&info))
        })
        .await
    }

    #[tool(
        description = "Connect whatever is on a serial port (port) or network address (host + tcp_port) in one step: asks the device what it is, adds it to the project and connects it. A device of the project already bound to that link is reused. Pass profile to skip the question (needed for a Slider X)."
    )]
    async fn quick_connect(&self, Parameters(p): Parameters<QuickConnectArgs>) -> CallToolResult {
        let target = p
            .port
            .clone()
            .or_else(|| p.host.clone())
            .unwrap_or_default();
        let label = format!("quick_connect {}", target.trim());
        self.run("quick_connect", label, async {
            let link = link_from(p.port, p.baud, p.host, p.tcp_port, None)?.ok_or_else(|| {
                Error::invalid(
                    "say where the device is: port (see list_ports) or host + tcp_port. For a simulated device use start_demo",
                )
            })?;
            let profile = match p.profile {
                Some(profile) => Some(self.profile(profile.trim())?.id),
                None => None,
            };
            let info = self.engine.quick_connect(link, profile, CommandOrigin::Mcp).await?;
            ok(
                format!("{}.{}", device_line(&info), connected_note(&info)),
                device_full(&info),
            )
        })
        .await
    }

    #[tool(
        description = "Add and connect a simulated device (default: a Delta X 3 robot). It behaves like the real firmware but moves nothing, so it is always safe for trying commands and programs. Like a real robot it starts un-homed: call home."
    )]
    async fn start_demo(&self, Parameters(p): Parameters<StartDemoArgs>) -> CallToolResult {
        let label = match &p.model {
            Some(model) => format!("start_demo {}", model.trim()),
            None => "start_demo".to_string(),
        };
        self.run("start_demo", label, async {
            let model = match p.model {
                Some(model) => {
                    let profile = self.profile(model.trim())?;
                    if !profile.simulated {
                        return Err(Error::unsupported(format!(
                            "the simulator cannot play {} (list_profiles shows which it can)",
                            profile.id
                        ))
                        .into());
                    }
                    Some(profile.id)
                }
                None => None,
            };
            let info = self.engine.start_demo(model, CommandOrigin::Mcp).await?;
            ok(
                format!(
                    "simulated device ready: {}.{}",
                    device_line(&info),
                    connected_note(&info)
                ),
                device_full(&info),
            )
        })
        .await
    }

    // ───────────── raw commands ─────────────

    #[tool(
        description = "Send one raw line to a device (a G-code such as \"G01 X10 Z-300\", or a text command such as \"Position\") and wait until the device has finished it. Returns the command record with every reply line. gscript_reference with the device's profile lists the commands the firmware understands. Prefer the typed tools (home, jog, move_to…) when one fits. Lines that change what the device stores or how it is reached (M500, network and Wi-Fi setup, FEEDBACK:…) are the operator's and fail with confirmRequired."
    )]
    async fn send_command(&self, Parameters(p): Parameters<SendCommandArgs>) -> CallToolResult {
        let text = p.command.trim().to_string();
        let label = format!("send_command {} {:?}", p.device.trim(), short(&text, 80));
        self.run("send_command", label, async {
            let device = self.device(&p.device)?.config.id;
            if text.is_empty() {
                return Err(Error::invalid("command is empty").into());
            }
            if text.contains(['\n', '\r']) {
                return Err(Error::invalid(
                    "command must be one line; send several lines with several calls, or write a program",
                )
                .into());
            }
            // Lines that rewrite stored settings or networking are refused by the device's
            // profile (`operator_only`) with confirmRequired, for programs too.
            // Listen before sending: the record of a command that fails is only on the bus.
            let mut events = self.engine.subscribe();
            let sent = self
                .engine
                .send_command_wait(&device, &text, CommandOrigin::Mcp, p.timeout_ms)
                .await;
            match sent {
                Ok(record) => {
                    let replies = match record.replies.as_slice() {
                        [] => "no reply text".to_string(),
                        lines => short(&lines.join(" | "), 300),
                    };
                    ok(
                        format!("{device} {:?} → {replies}", short(&text, 80)),
                        command_json(&record),
                    )
                }
                Err(error) => Err(Failure {
                    data: self
                        .failed_command(&mut events, &device, &text)
                        .map(|record| json!({"command": command_json(&record)})),
                    error,
                }),
            }
        })
        .await
    }

    #[tool(
        description = "Look up a command by id: its state (queued, sent, done, failed, timedOut, cancelled), the reply lines and the error. Recent commands of every origin are kept.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_command(&self, Parameters(p): Parameters<GetCommandArgs>) -> CallToolResult {
        self.run("get_command", format!("get_command {}", p.id), async {
            let record = self.engine.command_status(p.id)?;
            ok(
                format!(
                    "command {} on {}: {:?} is {}",
                    record.id,
                    record.device,
                    short(&record.text, 80),
                    tag(&record.state)
                ),
                command_json(&record),
            )
        })
        .await
    }

    // ───────────── typed actions: robot ─────────────

    #[tool(
        description = "Home a robot or a slider and wait until it is done. Homing is required before any motion, and it is the only thing that lets a robot move again after a stop: it resumes the firmware, finds the home position, and sets absolute mode and the app's cautious motion parameters. The machine moves: make sure the user wants that."
    )]
    async fn home(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("home {}", p.device.trim());
        self.run("home", label, async {
            let info = self.device(&p.device)?;
            let action = match info.config.kind {
                DeviceKind::Slider => DeviceAction::SliderHome,
                _ => DeviceAction::Home,
            };
            self.act(&info.config.id, action, "homed").await
        })
        .await
    }

    #[tool(
        description = "Move a robot by a signed step along one axis, relative to where it is, and wait until it is done. Refused when the step would leave the workspace."
    )]
    async fn jog(&self, Parameters(p): Parameters<JogArgs>) -> CallToolResult {
        let step = format!("{}{}", p.axis.letter(), num(p.distance));
        let label = format!("jog {} {step}", p.device.trim());
        self.run("jog", label, async {
            if p.distance == 0.0 {
                return Err(Error::invalid("distance is 0: nothing to move").into());
            }
            self.act(
                &p.device,
                DeviceAction::Jog {
                    axis: p.axis.into(),
                    distance: p.distance,
                    feed: p.feed,
                },
                &format!("moved {step}"),
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Move a robot in a straight line to a position (mm) and wait until it is there. Axes you leave out keep their value; relative: true treats the values as offsets. get_device shows the workspace: a target outside it is refused before anything is sent."
    )]
    async fn move_to(&self, Parameters(p): Parameters<MoveToArgs>) -> CallToolResult {
        let mut target_text = String::new();
        for (letter, value) in [
            ('X', p.x),
            ('Y', p.y),
            ('Z', p.z),
            ('W', p.w),
            ('U', p.u),
            ('V', p.v),
        ] {
            if let Some(value) = value {
                target_text.push_str(&format!(" {letter}{}", num(value)));
            }
        }
        let relative = p.relative.unwrap_or(false);
        if relative {
            target_text.push_str(" (relative)");
        }
        let label = format!("move_to {}{target_text}", p.device.trim());
        self.run("move_to", label, async {
            let target = p.target()?;
            self.act(
                &p.device,
                DeviceAction::MoveTo {
                    target,
                    relative,
                    motion: p.motion(),
                },
                &format!("moved to{target_text}"),
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Set a robot's default motion parameters for the following moves: feed (mm/s), accel (mm/s²), jerk, start and end speed. Values above the model's limits are refused; get_device shows the limits and the cautious values the app applies when homing."
    )]
    async fn set_motion(&self, Parameters(p): Parameters<SetMotionArgs>) -> CallToolResult {
        let label = format!("set_motion {}", p.device.trim());
        self.run("set_motion", label, async {
            let motion = p.motion()?;
            self.act(
                &p.device,
                DeviceAction::SetMotion { motion },
                "motion parameters set",
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Switch a robot's tool on or off (vacuum, gripper, pen, laser), with an optional level for tools that have one."
    )]
    async fn set_end_effector(
        &self,
        Parameters(p): Parameters<SetEndEffectorArgs>,
    ) -> CallToolResult {
        let state = if p.on { "on" } else { "off" };
        let label = format!("set_end_effector {} {state}", p.device.trim());
        self.run("set_end_effector", label, async {
            self.act(
                &p.device,
                DeviceAction::SetEndEffector {
                    on: p.on,
                    value: p.value,
                },
                &format!("tool {state}"),
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Tell the robot which tool is mounted (none, vacuum, gripper, pen, laser, custom), so that set_end_effector sends the right command."
    )]
    async fn select_end_effector(
        &self,
        Parameters(p): Parameters<SelectEndEffectorArgs>,
    ) -> CallToolResult {
        let kind: deltax_core::EndEffectorKind = p.kind.into();
        let label = format!("select_end_effector {} {}", p.device.trim(), tag(&kind));
        self.run("select_end_effector", label, async {
            self.act(
                &p.device,
                DeviceAction::SelectEndEffector { kind },
                &format!("tool is now {}", tag(&kind)),
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Set one output of a device: 0 or 1 for a digital output, a level for an analog (PWM) output."
    )]
    async fn set_output(&self, Parameters(p): Parameters<SetOutputArgs>) -> CallToolResult {
        let analog = p.analog.unwrap_or(false);
        let what = format!(
            "{}output {} = {}",
            if analog { "analog " } else { "" },
            p.index,
            num(p.value)
        );
        let label = format!("set_output {} {what}", p.device.trim());
        self.run("set_output", label, async {
            if !analog && p.value != 0.0 && p.value != 1.0 {
                return Err(Error::invalid(
                    "a digital output takes 0 or 1 (pass analog: true for a PWM level)",
                )
                .into());
            }
            self.act(
                &p.device,
                DeviceAction::SetOutput {
                    index: p.index,
                    analog,
                    value: p.value,
                },
                &what,
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Ask a device for the current value of every input its model has, and return them. It sends questions to the device, so it needs AI control; get_device shows the last known values without asking."
    )]
    async fn read_inputs(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("read_inputs {}", p.device.trim());
        self.run("read_inputs", label, async {
            let device = p.device.trim();
            let outcome = self
                .engine
                .device_action(device, DeviceAction::ReadInputs, CommandOrigin::Mcp)
                .await?;
            let inputs = outcome
                .device
                .state
                .robot
                .as_ref()
                .map(|robot| compact(&robot.inputs))
                .unwrap_or_else(|| json!([]));
            let mut data = action_json(&outcome);
            data["inputs"] = inputs.clone();
            let text: Vec<String> = inputs
                .as_array()
                .map(|points| {
                    points
                        .iter()
                        .map(|point| {
                            format!(
                                "{}{}={}",
                                if point["analog"] == json!(true) {
                                    "A"
                                } else {
                                    "I"
                                },
                                point["index"],
                                point.get("value").map_or("?".to_string(), Value::to_string)
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            ok(
                format!(
                    "{device} inputs: {}",
                    if text.is_empty() {
                        "none reported".to_string()
                    } else {
                        short(&text.join(" "), 400)
                    }
                ),
                data,
            )
        })
        .await
    }

    #[tool(
        description = "Ask a robot where it is and return the position it reports. It sends a question to the device, so it needs AI control; get_device shows the last known position without asking."
    )]
    async fn read_position(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("read_position {}", p.device.trim());
        self.run("read_position", label, async {
            let device = p.device.trim();
            let outcome = self
                .engine
                .device_action(device, DeviceAction::QueryPosition, CommandOrigin::Mcp)
                .await?;
            let position = outcome
                .device
                .state
                .robot
                .as_ref()
                .and_then(|robot| robot.position);
            let summary = match &position {
                Some(position) => format!("{device} is at {}", position_text(position)),
                None => format!("{device} did not report a position"),
            };
            let mut data = action_json(&outcome);
            if let Some(position) = &position {
                data["position"] = compact(position);
            }
            ok(summary, data)
        })
        .await
    }

    #[tool(
        description = "Enable or release a robot's motors. Released motors let the arms be moved by hand and lose the position: the robot must be homed again."
    )]
    async fn set_motors(&self, Parameters(p): Parameters<SetMotorsArgs>) -> CallToolResult {
        let state = if p.enabled { "enabled" } else { "released" };
        let label = format!("set_motors {} {state}", p.device.trim());
        self.run("set_motors", label, async {
            self.act(
                &p.device,
                DeviceAction::SetMotors { enabled: p.enabled },
                &format!("motors {state}"),
            )
            .await
        })
        .await
    }

    // ───────────── typed actions: conveyor, encoder, slider ─────────────

    #[tool(
        description = "Choose how a conveyor is controlled: velocity (conveyor_run), position (conveyor_move_to), output, input (its own inputs) or manual (the knob on the device)."
    )]
    async fn conveyor_set_mode(
        &self,
        Parameters(p): Parameters<ConveyorSetModeArgs>,
    ) -> CallToolResult {
        let mode: deltax_core::ConveyorMode = p.mode.into();
        let label = format!("conveyor_set_mode {} {}", p.device.trim(), tag(&mode));
        self.run("conveyor_set_mode", label, async {
            self.act(
                &p.device,
                DeviceAction::ConveyorSetMode { mode },
                &format!("mode {}", tag(&mode)),
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Run a conveyor belt at a signed speed in mm/s (velocity mode). Speed 0 stops the belt. The belt keeps running after this call returns."
    )]
    async fn conveyor_run(&self, Parameters(p): Parameters<ConveyorRunArgs>) -> CallToolResult {
        let label = format!("conveyor_run {} {} mm/s", p.device.trim(), num(p.speed));
        self.run("conveyor_run", label, async {
            self.act(
                &p.device,
                DeviceAction::ConveyorRun { speed: p.speed },
                &format!("belt speed {} mm/s", num(p.speed)),
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Move a conveyor belt to an absolute position in mm (position mode), at an optional speed."
    )]
    async fn conveyor_move_to(
        &self,
        Parameters(p): Parameters<ConveyorMoveToArgs>,
    ) -> CallToolResult {
        let label = format!("conveyor_move_to {} {}", p.device.trim(), num(p.position));
        self.run("conveyor_move_to", label, async {
            self.act(
                &p.device,
                DeviceAction::ConveyorMoveTo {
                    position: p.position,
                    speed: p.speed,
                },
                &format!("belt moved to {}", num(p.position)),
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Ask an encoder for its position and return it. It sends a question to the device, so it needs AI control; get_device shows the last reported value without asking."
    )]
    async fn encoder_read(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("encoder_read {}", p.device.trim());
        self.run("encoder_read", label, async {
            let device = p.device.trim();
            let outcome = self
                .engine
                .device_action(device, DeviceAction::EncoderRead, CommandOrigin::Mcp)
                .await?;
            let position = outcome
                .device
                .state
                .encoder
                .as_ref()
                .and_then(|encoder| encoder.position);
            let summary = match position {
                Some(position) => format!("{device} reads {}", num(position)),
                None => format!("{device} did not report a position"),
            };
            let mut data = action_json(&outcome);
            if let Some(position) = position {
                data["position"] = json!(position);
            }
            ok(summary, data)
        })
        .await
    }

    #[tool(description = "Set an encoder's position back to 0.")]
    async fn encoder_reset(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("encoder_reset {}", p.device.trim());
        self.run("encoder_reset", label, async {
            self.act(&p.device, DeviceAction::EncoderReset, "encoder reset")
                .await
        })
        .await
    }

    #[tool(
        description = "Make an encoder report its position by itself every interval_ms milliseconds (0 turns the reports off). The reports appear in read_log and update get_device."
    )]
    async fn encoder_auto_report(
        &self,
        Parameters(p): Parameters<EncoderAutoReportArgs>,
    ) -> CallToolResult {
        let label = format!(
            "encoder_auto_report {} {} ms",
            p.device.trim(),
            p.interval_ms
        );
        self.run("encoder_auto_report", label, async {
            let done = if p.interval_ms == 0 {
                "automatic reports off".to_string()
            } else {
                format!("reporting every {} ms", p.interval_ms)
            };
            self.act(
                &p.device,
                DeviceAction::EncoderAutoReport {
                    interval_ms: p.interval_ms,
                },
                &done,
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Move a slider to an absolute position in mm and wait until it is there, with optional speed and acceleration. Home the slider first (home)."
    )]
    async fn slider_move_to(&self, Parameters(p): Parameters<SliderMoveToArgs>) -> CallToolResult {
        let label = format!("slider_move_to {} {}", p.device.trim(), num(p.position));
        self.run("slider_move_to", label, async {
            self.act(
                &p.device,
                DeviceAction::SliderMoveTo {
                    position: p.position,
                    speed: p.speed,
                    accel: p.accel,
                },
                &format!("slider moved to {}", num(p.position)),
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Release a slider's motor so that the carriage can be moved by hand. The slider must be homed again afterwards."
    )]
    async fn slider_release(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("slider_release {}", p.device.trim());
        self.run("slider_release", label, async {
            self.act(&p.device, DeviceAction::SliderRelease, "slider released")
                .await
        })
        .await
    }

    // ───────────── stop (always allowed) ─────────────

    #[tool(
        description = "STOP one device now: cancels everything queued for it and sends the firmware stop ahead of the queue. Always allowed, with AI control on or off. Afterwards a robot takes only questions until it is homed again (home). This is a software stop, not an emergency stop."
    )]
    async fn stop_device(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("stop_device {}", p.device.trim());
        self.run("stop_device", label, async {
            let id = self.device(&p.device)?.config.id;
            self.engine.stop_device(&id, CommandOrigin::Mcp).await?;
            let info = self.device(&id)?;
            let note = if info.state.robot.is_some() {
                " It takes only questions until it is homed again (home)."
            } else {
                ""
            };
            ok(
                format!("stop sent to {id}.{note}"),
                json!({"device": device_brief(&info), "cell": cell_json(&self.engine.cell_state())}),
            )
        })
        .await
    }

    #[tool(
        description = "STOP everything now: every device and every running program. Always allowed, with AI control on or off, in every cell mode. Afterwards robots take only questions until they are homed again (home). This is a software stop, not an emergency stop."
    )]
    async fn stop_all(&self) -> CallToolResult {
        self.run("stop_all", "stop_all".into(), async {
            self.engine.stop_all(CommandOrigin::Mcp).await;
            let devices = self.engine.list_devices();
            let connected = devices
                .iter()
                .filter(|d| d.connection == ConnectionState::Connected)
                .count();
            let cell = self.engine.cell_state();
            let listed = budget(
                devices.iter().map(device_brief).collect(),
                MAX_OUTPUT_BYTES / 2,
                Keep::Head,
            );
            ok(
                format!(
                    "stop sent to {connected} connected device(s); every program was stopped. Robots take only questions until they are homed again (home). {}",
                    cell_line(&cell)
                ),
                json!({"cell": cell_json(&cell), "devices": listed.items}),
            )
        })
        .await
    }

    // ───────────── log ─────────────

    #[tool(
        description = "Read the device log: every line sent (tx) and received (rx), with app notes (info, error), who sent it (manual, script:<program>, mcp, system) and the command id. With after_seq it returns the lines after that cursor, oldest first: pass the returned nextAfterSeq to read only what is new. Without it, the newest lines. Filter by device and by text.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn read_log(&self, Parameters(p): Parameters<ReadLogArgs>) -> CallToolResult {
        let label = match &p.device {
            Some(device) => format!("read_log {}", device.trim()),
            None => "read_log".to_string(),
        };
        self.run("read_log", label, async {
            let device = match &p.device {
                Some(device) => Some(self.device(device)?.config.id),
                None => None,
            };
            let limit = p.limit.unwrap_or(DEFAULT_LOG_LINES).clamp(1, MAX_LOG_LINES);
            let forward = p.after_seq.is_some();
            let page = self.engine.log_query(LogQuery {
                device,
                after_seq: p.after_seq,
                before_seq: p.before_seq,
                limit,
                contains: p.contains.clone().filter(|text| !text.is_empty()),
            });
            let total = page.lines.len();
            // Paging forward continues after the last line shown; a tail keeps the newest.
            let lines = budget(
                page.lines.iter().map(log_line_json).collect(),
                MAX_OUTPUT_BYTES,
                if forward { Keep::Head } else { Keep::Tail },
            );
            let shown = lines.items.len();
            let last_seq = lines
                .items
                .last()
                .and_then(|line| line["seq"].as_u64())
                .or(p.after_seq)
                .unwrap_or(0);
            let first_seq = lines.items.first().and_then(|line| line["seq"].as_u64());
            let has_more = page.has_more || (forward && lines.truncated());
            let mut data = Map::new();
            data.insert("nextAfterSeq".into(), json!(last_seq));
            if let Some(first_seq) = first_seq {
                data.insert("firstSeq".into(), json!(first_seq));
            }
            data.insert("hasMore".into(), json!(has_more));
            if lines.truncated() {
                data.insert("truncated".into(), json!(true));
                data.insert("linesOmitted".into(), json!(lines.omitted));
            }
            data.insert("lines".into(), Value::Array(lines.items));
            let more = match (has_more, forward) {
                (true, true) => "; more follow (call again with after_seq = nextAfterSeq)",
                (true, false) => "; older lines exist (before_seq = firstSeq)",
                (false, _) => "",
            };
            ok(
                format!(
                    "{shown} of {total} line(s){}{more}",
                    if shown == 0 { "" } else { ", oldest first" }
                ),
                Value::Object(data),
            )
        })
        .await
    }

    // ───────────── cell ─────────────

    #[tool(
        description = "The cell's safety state: mode (ready, autoRunning, stopping, faulted, recovering), the fault with its cause, the quarantined devices and the programs holding the cell in Auto. A fault is reset only by the operator in the app.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_cell(&self) -> CallToolResult {
        self.run("get_cell", "get_cell".into(), async {
            let cell = self.engine.cell_state();
            let mut data = cell_json(&cell);
            if cell.fault.is_some() {
                data["howToRecover"] = json!(
                    "recover_device reconnects each quarantined device; then the operator resets the fault in the app after checking that the cell is safe. No tool can reset a fault."
                );
            }
            if cell.interlock.is_some() {
                data["howToUnlock"] = json!(
                    "The emergency stop is pressed, or the app cannot tell whether it is. Tell the user what the interlock says: only someone at the machine can release it or repair the signal. No tool can lift it; do not retry."
                );
            }
            ok(cell_line(&cell), data)
        })
        .await
    }

    #[tool(
        description = "Reconnect a device that was quarantined after a timeout or a lost connection (disconnect, then connect). The cell stays faulted afterwards: only the operator can reset the fault, in the app."
    )]
    async fn recover_device(&self, Parameters(p): Parameters<DeviceArgs>) -> CallToolResult {
        let label = format!("recover_device {}", p.device.trim());
        self.run("recover_device", label, async {
            let id = self.device(&p.device)?.config.id;
            let info = self
                .engine
                .cell_recover_device(&id, CommandOrigin::Mcp)
                .await?;
            let cell = self.engine.cell_state();
            let next = if cell.fault.is_some() {
                " The cell is still faulted: ask the operator to reset the fault in the app."
            } else {
                ""
            };
            ok(
                format!("reconnected: {}.{next}", device_line(&info)),
                json!({"device": device_brief(&info), "cell": cell_json(&cell)}),
            )
        })
        .await
    }

    // ───────────── GScript ─────────────

    #[tool(
        description = "Check a GScript text (source) or a saved program (program) without running it. Returns every problem with its code, line and column. Errors (GS1xxx) block running; warnings (GS2xxx) do not.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn gscript_validate(&self, Parameters(p): Parameters<ValidateArgs>) -> CallToolResult {
        let label = match &p.program {
            Some(program) => format!("gscript_validate {}", program.trim()),
            None => "gscript_validate".to_string(),
        };
        self.run("gscript_validate", label, async {
            let source = match (p.source, p.program) {
                (Some(source), None) => source,
                (None, Some(program)) => self.engine.get_program(program.trim())?.source,
                _ => {
                    return Err(Error::invalid(
                        "pass either source (a text) or program (the id of a saved program)",
                    )
                    .into())
                }
            };
            let result = self.engine.gscript_validate(&source);
            let (errors, warnings) = Self::validation(&result);
            let diagnostics = budget(
                result.diagnostics.iter().map(compact).collect(),
                MAX_OUTPUT_BYTES,
                Keep::Head,
            );
            let mut data = json!({
                "ok": result.ok,
                "errors": errors,
                "warnings": warnings,
                "diagnostics": diagnostics.items,
            });
            if diagnostics.truncated() {
                data["truncated"] = json!(true);
                data["diagnosticsOmitted"] = json!(diagnostics.omitted);
            }
            ok(Self::validation_note(&result), data)
        })
        .await
    }

    #[tool(
        description = "The GScript language reference: keywords, built-in commands and functions, each with its signature, a summary and an example. With profile or device it also lists the firmware commands of that device model (G-codes, M-codes, text commands). Narrow it with category and query.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn gscript_reference(&self, Parameters(p): Parameters<ReferenceArgs>) -> CallToolResult {
        self.run("gscript_reference", "gscript_reference".into(), async {
            let profile = match (&p.profile, &p.device) {
                (Some(profile), _) => Some(self.profile(profile.trim())?.id),
                (None, Some(device)) => Some(self.device(device)?.config.profile),
                (None, None) => None,
            };
            let category: Option<ReferenceCategory> = p.category.map(Into::into);
            let needle = p
                .query
                .as_deref()
                .map(str::trim)
                .filter(|q| !q.is_empty())
                .map(str::to_lowercase);
            let all = self.engine.gscript_reference(profile.clone());
            let total = all.len();
            let matching: Vec<_> = all
                .into_iter()
                .filter(|item| category.is_none_or(|c| item.category == c))
                .filter(|item| {
                    needle.as_ref().is_none_or(|needle| {
                        [&item.name, &item.signature, &item.summary]
                            .iter()
                            .any(|text| text.to_lowercase().contains(needle))
                    })
                })
                .collect();
            let found = matching.len();
            let items = budget(
                matching.iter().map(compact).collect(),
                MAX_OUTPUT_BYTES,
                Keep::Head,
            );
            let mut data = Map::new();
            if let Some(profile) = &profile {
                data.insert("profile".into(), json!(profile));
            }
            data.insert("total".into(), json!(total));
            data.insert("matching".into(), json!(found));
            if items.truncated() {
                data.insert("truncated".into(), json!(true));
                data.insert("itemsOmitted".into(), json!(items.omitted));
            }
            data.insert("items".into(), Value::Array(items.items));
            let scope = match &profile {
                Some(profile) => format!("language + {profile} commands"),
                None => "language only (pass profile or device for firmware commands)".to_string(),
            };
            let cut_note = if data.contains_key("truncated") {
                "; cut to fit, narrow it with category or query"
            } else {
                ""
            };
            ok(
                format!("{found} of {total} reference entries, {scope}{cut_note}"),
                Value::Object(data),
            )
        })
        .await
    }

    // ───────────── programs ─────────────

    #[tool(
        description = "List the programs of the project: id, name, file, default device, revision, and the state of each one's latest run.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_programs(&self) -> CallToolResult {
        self.run("list_programs", "list_programs".into(), async {
            let programs = self.engine.list_programs();
            let workers = self.engine.list_workers();
            let names: Vec<String> = programs
                .iter()
                .map(
                    |program| match workers.iter().find(|w| w.program == program.id) {
                        Some(worker) if worker.state.is_active() => {
                            format!("{} ({})", program.id, worker_line(worker))
                        }
                        _ => program.id.clone(),
                    },
                )
                .collect();
            let rows = budget(
                programs
                    .iter()
                    .map(|program| {
                        program_json(program, workers.iter().find(|w| w.program == program.id))
                    })
                    .collect(),
                MAX_OUTPUT_BYTES,
                Keep::Head,
            );
            let mut data = json!({"programs": rows.items});
            if rows.truncated() {
                data["truncated"] = json!(true);
                data["programsOmitted"] = json!(rows.omitted);
            }
            let summary = if programs.is_empty() {
                "no programs (create_program makes one)".to_string()
            } else {
                format!(
                    "{} program(s): {}",
                    programs.len(),
                    short(&names.join(", "), 600)
                )
            };
            ok(summary, data)
        })
        .await
    }

    #[tool(
        description = "Read a program: its GScript text, revision, default device and the state of its latest run.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_program(&self, Parameters(p): Parameters<ProgramArgs>) -> CallToolResult {
        let label = format!("get_program {}", p.program.trim());
        self.run("get_program", label, async {
            let doc = self.engine.get_program(p.program.trim())?;
            let worker = self.worker(&doc.meta.id);
            let mut data = program_json(&doc.meta, worker.as_ref());
            let lines = doc.source.lines().count();
            let (source, was_cut) = cut(&doc.source, MAX_OUTPUT_BYTES);
            data["lines"] = json!(lines);
            data["sourceBytes"] = json!(doc.source.len());
            if was_cut {
                data["truncated"] = json!(true);
            }
            data["source"] = json!(source);
            ok(
                format!(
                    "{} \"{}\": {lines} line(s), revision {}{}",
                    doc.meta.id,
                    doc.meta.name,
                    doc.meta.revision,
                    if was_cut { ", text cut to fit" } else { "" }
                ),
                data,
            )
        })
        .await
    }

    #[tool(
        description = "Create a program in the project from a name and a GScript text. Returns its id (derived from the name) and whether the text is valid. device sets the device that lines without a device prefix go to until a SELECT or a prefixed line changes it."
    )]
    async fn create_program(&self, Parameters(p): Parameters<CreateProgramArgs>) -> CallToolResult {
        let label = format!("create_program {:?}", short(p.name.trim(), 60));
        self.run("create_program", label, async {
            if p.name.trim().is_empty() {
                return Err(Error::invalid("name is empty").into());
            }
            // Check the device before anything is created.
            let device = match &p.device {
                Some(device) => Some(self.device(device)?.config.id),
                None => None,
            };
            let check = self
                .engine
                .gscript_validate(p.source.as_deref().unwrap_or_default());
            let mut meta =
                self.engine
                    .create_program(p.name.trim(), p.source, CommandOrigin::Mcp)?;
            if device.is_some() {
                meta = self
                    .engine
                    .set_program_device(&meta.id, device, CommandOrigin::Mcp)?;
            }
            let mut data = program_json(&meta, None);
            data["valid"] = json!(check.ok);
            ok(
                format!(
                    "created program {} (\"{}\"): {}",
                    meta.id,
                    meta.name,
                    Self::validation_note(&check)
                ),
                data,
            )
        })
        .await
    }

    #[tool(
        description = "Replace the text of a program. Pass expected_revision (from get_program) so that the save is refused instead of overwriting changes the user made meanwhile. Returns the new revision and whether the text is valid. A program that is running keeps running the text it started with."
    )]
    async fn save_program(&self, Parameters(p): Parameters<SaveProgramArgs>) -> CallToolResult {
        let label = format!("save_program {}", p.program.trim());
        self.run("save_program", label, async {
            let check = self.engine.gscript_validate(&p.source);
            let meta = self.engine.save_program(
                p.program.trim(),
                &p.source,
                p.expected_revision,
                CommandOrigin::Mcp,
            )?;
            let mut data = program_json(&meta, self.worker(&meta.id).as_ref());
            data["valid"] = json!(check.ok);
            ok(
                format!(
                    "saved {} (revision {}): {}",
                    meta.id,
                    meta.revision,
                    Self::validation_note(&check)
                ),
                data,
            )
        })
        .await
    }

    #[tool(
        description = "Rename a program. Its id changes with the name; the new id is returned. Refused while the program runs."
    )]
    async fn rename_program(&self, Parameters(p): Parameters<RenameProgramArgs>) -> CallToolResult {
        let label = format!(
            "rename_program {} → {:?}",
            p.program.trim(),
            short(p.name.trim(), 60)
        );
        self.run("rename_program", label, async {
            if p.name.trim().is_empty() {
                return Err(Error::invalid("name is empty").into());
            }
            let old = p.program.trim();
            let meta = self
                .engine
                .rename_program(old, p.name.trim(), CommandOrigin::Mcp)?;
            ok(
                format!("renamed {old} to {} (\"{}\")", meta.id, meta.name),
                program_json(&meta, None),
            )
        })
        .await
    }

    #[tool(
        description = "Delete a program and its file from the project. This cannot be undone. Refused while the program runs."
    )]
    async fn delete_program(&self, Parameters(p): Parameters<ProgramArgs>) -> CallToolResult {
        let label = format!("delete_program {}", p.program.trim());
        self.run("delete_program", label, async {
            let id = p.program.trim();
            self.engine.delete_program(id, CommandOrigin::Mcp)?;
            ok(format!("deleted program {id}"), json!({"deleted": id}))
        })
        .await
    }

    #[tool(
        description = "Set the device a program starts with for lines without a device prefix (\"G01 X10\" instead of \"robot0 G01 X10\"). A SELECT line, or a line with a device prefix, changes it for the lines after it. Leave device out to clear it."
    )]
    async fn set_program_device(
        &self,
        Parameters(p): Parameters<SetProgramDeviceArgs>,
    ) -> CallToolResult {
        let label = format!(
            "set_program_device {} {}",
            p.program.trim(),
            p.device.as_deref().map_or("(none)", str::trim)
        );
        self.run("set_program_device", label, async {
            let device = match &p.device {
                Some(device) => Some(self.device(device)?.config.id),
                None => None,
            };
            let meta = self.engine.set_program_device(
                p.program.trim(),
                device.clone(),
                CommandOrigin::Mcp,
            )?;
            ok(
                format!(
                    "{} now uses {}",
                    meta.id,
                    device.as_deref().unwrap_or("no default device")
                ),
                program_json(&meta, self.worker(&meta.id).as_ref()),
            )
        })
        .await
    }

    #[tool(
        description = "Start a saved program and return at once with its run state. The program moves real devices: validate it first and make sure the user wants it to run. Follow it with wait_for_program, stop it with stop_program. While it runs the cell is in Auto and manual motion is refused."
    )]
    async fn run_program(&self, Parameters(p): Parameters<RunProgramArgs>) -> CallToolResult {
        let label = format!("run_program {}", p.program.trim());
        self.run("run_program", label, async {
            let device = match &p.device {
                Some(device) => Some(self.device(device)?.config.id),
                None => None,
            };
            let worker = self.engine.run_program(
                p.program.trim(),
                RunOptions {
                    default_device: device,
                    from_line: p.from_line,
                },
                CommandOrigin::Mcp,
            )?;
            ok(
                format!(
                    "{} started ({}); wait_for_program returns its verdict",
                    worker.program,
                    worker_line(&worker)
                ),
                worker_json(&worker),
            )
        })
        .await
    }

    #[tool(
        description = "Stop one running program. The devices it was using are stopped too, so its robot takes only questions until it is homed again. To stop everything at once use stop_all, which needs no permission."
    )]
    async fn stop_program(&self, Parameters(p): Parameters<ProgramArgs>) -> CallToolResult {
        let label = format!("stop_program {}", p.program.trim());
        self.run("stop_program", label, async {
            let worker = self.engine.stop_program(p.program.trim()).await?;
            ok(
                format!("{} {}", worker.program, worker_line(&worker)),
                worker_json(&worker),
            )
        })
        .await
    }

    #[tool(
        description = "Try a GScript text (source) or a saved program (program) on a simulated twin of the cell, without moving anything: a copy of the project in which every robot, conveyor, encoder, slider and I/O module the simulators can play is a simulator, homed and where the real one stands when the real one is homed (see homed). Its clock runs as fast as the computer allows: minutes of a program take a moment, and the report gives the cycle time. Returns how it ended (completed, failed, faulted, invalid, timeLimit, tooSlow) with the error and its line, the simulated time, each robot's travel (start, end, the box the tool stayed in, distance, how often the tool came on on a Delta X 2 or 3, time moving, and its path when asked), the lines each device was sent, the errors devices answered, what the program printed and the variables it changed. The app, its project and its devices are left as they were. Not played: real cameras and external detectors (practice cameras and picture files are), the PLC door, the emergency-stop signal, devices without a simulator, and anything in the cell the project does not describe. Collisions are reported (collisions) with what the project knows: each robot's table height and keep-out boxes (get_device shows them in its options: tableZ, keepOut) and the bins of vision jobs; ask the user for the rest. One dry run at a time.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn dry_run(&self, Parameters(p): Parameters<DryRunArgs>) -> CallToolResult {
        let label = match &p.program {
            Some(program) => format!("dry_run {}", program.trim()),
            None => "dry_run".to_string(),
        };
        self.run("dry_run", label, async {
            let device = match &p.device {
                Some(device) => Some(self.device(device)?.config.id),
                None => None,
            };
            let report = self
                .engine
                .dry_run(DryRunRequest {
                    program: p.program.map(|id| id.trim().to_string()),
                    source: p.source,
                    device,
                    max_seconds: p.max_seconds,
                    homed: p.homed,
                    path: p.path.unwrap_or(false),
                    // An assistant reads the path: the default 300 points are enough.
                    path_points: None,
                    preview_tool_length: None,
                })
                .await?;
            ok(dry_run_summary(&report), dry_run_json(&report))
        })
        .await
    }

    #[tool(
        description = "Wait until a program's run ends, or until timeout_ms passes, and return the verdict: final state (completed, failed, faulted, stopped), the line it ended on, the error, and the last lines the program printed. A program that failed is reported as a tool error with the same details. It only watches: the program keeps running when the wait times out.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn wait_for_program(&self, Parameters(p): Parameters<WaitProgramArgs>) -> CallToolResult {
        let label = format!("wait_for_program {}", p.program.trim());
        self.run("wait_for_program", label, async {
            // Listen first, look second: the end of the run cannot slip in between.
            let mut events = self.engine.subscribe();
            let id = self.engine.get_program(p.program.trim())?.meta.id;
            let timeout = p.timeout_ms.unwrap_or(DEFAULT_WAIT_MS).min(MAX_WAIT_MS);
            let waited = self
                .wait_worker(&mut events, &id, Duration::from_millis(timeout))
                .await;
            self.program_report(&id, waited, p.output_lines).await
        })
        .await
    }

    #[tool(
        description = "Start a saved program and wait until it ends (or timeout_ms passes). Returns the verdict like wait_for_program: final state, the line it ended on, the error, and the last lines the program printed. The program moves real devices: validate it first and make sure the user wants it to run. When the wait times out the program is still running: wait_for_program keeps waiting, stop_program ends it."
    )]
    async fn run_program_and_wait(
        &self,
        Parameters(p): Parameters<RunAndWaitArgs>,
    ) -> CallToolResult {
        let label = format!("run_program_and_wait {}", p.program.trim());
        self.run("run_program_and_wait", label, async {
            let device = match &p.device {
                Some(device) => Some(self.device(device)?.config.id),
                None => None,
            };
            // Listen before starting: a short program can end before the wait begins.
            let mut events = self.engine.subscribe();
            let started = self.engine.run_program(
                p.program.trim(),
                RunOptions {
                    default_device: device,
                    from_line: p.from_line,
                },
                CommandOrigin::Mcp,
            );
            let id = match started {
                Ok(worker) => worker.program,
                // A text that does not validate never starts; say why with its output.
                Err(error) => {
                    let id = p.program.trim();
                    let mut output = Vec::new();
                    while let Ok(event) = events.try_recv() {
                        if let CoreEvent::WorkerOutput { output: line } = event {
                            if line.program == id {
                                output.push(output_json(&line));
                            }
                        }
                    }
                    let output = budget(output, MAX_OUTPUT_BYTES / 2, Keep::Tail);
                    let data = (!output.items.is_empty()).then(|| json!({"output": output.items}));
                    return Err(Failure { error, data });
                }
            };
            let timeout = p.timeout_ms.unwrap_or(DEFAULT_WAIT_MS).min(MAX_WAIT_MS);
            let waited = self
                .wait_worker(&mut events, &id, Duration::from_millis(timeout))
                .await;
            self.program_report(&id, waited, p.output_lines).await
        })
        .await
    }

    // ───────────── variables ─────────────

    #[tool(
        description = "List the project's variables (the #names programs read and write), optionally only those starting with a prefix. Each has a type (number, text, bool, point2, point3, matrix, list, map), a value and whether it is saved with the project.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_variables(&self, Parameters(p): Parameters<ListVariablesArgs>) -> CallToolResult {
        self.run("list_variables", "list_variables".into(), async {
            let prefix = p
                .prefix
                .map(|prefix| prefix.trim().trim_start_matches('#').to_string())
                .filter(|prefix| !prefix.is_empty());
            let vars = self.engine.list_vars(prefix.clone());
            let total = vars.len();
            let rows = budget(
                vars.iter().map(var_json).collect(),
                MAX_OUTPUT_BYTES,
                Keep::Head,
            );
            let mut data = json!({"count": total, "variables": rows.items});
            if rows.truncated() {
                data["truncated"] = json!(true);
                data["variablesOmitted"] = json!(rows.omitted);
            }
            let scope = prefix
                .map(|prefix| format!(" starting with \"{prefix}\""))
                .unwrap_or_default();
            let cut_note = if data.get("truncated").is_some() {
                "; cut to fit, narrow it with prefix"
            } else {
                ""
            };
            ok(format!("{total} variable(s){scope}{cut_note}"), data)
        })
        .await
    }

    #[tool(
        description = "Read one variable by name (without the # sigil).",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_variable(&self, Parameters(p): Parameters<VariableArgs>) -> CallToolResult {
        let label = format!("get_variable {}", p.name.trim());
        self.run("get_variable", label, async {
            let entry = self.engine.get_var(&var_name(&p.name)?)?;
            ok(
                format!("{} = {}", entry.name, var_text(&entry.value)),
                var_json(&entry),
            )
        })
        .await
    }

    #[tool(
        description = "Create or change a variable. Running programs see the new value at once, so this can steer a program (for example a flag it waits on). By default an existing variable keeps the way it is stored and a new one is saved with the project."
    )]
    async fn set_variable(&self, Parameters(p): Parameters<SetVariableArgs>) -> CallToolResult {
        let label = format!("set_variable {}", p.name.trim());
        self.run("set_variable", label, async {
            let name = var_name(&p.name)?;
            let value = var_from_json(p.value).map_err(Error::invalid)?;
            let persistent = match p.persistent {
                Some(persistent) => persistent,
                None => self
                    .engine
                    .get_var(&name)
                    .map(|existing| existing.persistent)
                    .unwrap_or(true),
            };
            self.engine
                .set_var(&name, value, persistent, CommandOrigin::Mcp)?;
            let entry = self.engine.get_var(&name)?;
            ok(
                format!(
                    "{} = {} ({})",
                    entry.name,
                    var_text(&entry.value),
                    if entry.persistent {
                        "saved with the project"
                    } else {
                        "until the app closes"
                    }
                ),
                var_json(&entry),
            )
        })
        .await
    }

    #[tool(description = "Delete a variable. Programs that read it afterwards see it as unset.")]
    async fn delete_variable(&self, Parameters(p): Parameters<VariableArgs>) -> CallToolResult {
        let label = format!("delete_variable {}", p.name.trim());
        self.run("delete_variable", label, async {
            let name = var_name(&p.name)?;
            self.engine.delete_var(&name, CommandOrigin::Mcp)?;
            ok(format!("deleted variable {name}"), json!({"deleted": name}))
        })
        .await
    }
}

/// The first line of a dry run's result.
fn dry_run_summary(report: &DryRunReport) -> String {
    let seconds = |ms: u64| format!("{:.2} s", ms as f64 / 1000.0);
    let on_line = |line: Option<u32>| line.map(|l| format!(" on line {l}")).unwrap_or_default();
    let error = report
        .error
        .as_ref()
        .map(|e| format!(": {}", e.message))
        .unwrap_or_default();
    let mut text = match report.verdict {
        DryRunVerdict::Completed => {
            let robots: Vec<String> = report
                .devices
                .iter()
                .filter_map(|d| {
                    d.robot.as_ref().map(|r| {
                        let tool = r
                            .tool_on
                            .map(|n| format!(", tool on {n}×"))
                            .unwrap_or_default();
                        format!("{} travelled {} mm{tool}", d.id, num(r.travel_mm))
                    })
                })
                .collect();
            let mut text = format!(
                "Dry run completed in {} simulated ({} real)",
                seconds(report.simulated_ms),
                seconds(report.real_ms)
            );
            if !robots.is_empty() {
                text.push_str(&format!(". {}", robots.join("; ")));
            }
            text
        }
        DryRunVerdict::Failed | DryRunVerdict::Faulted => format!(
            "Dry run {}{} after {} simulated{error}",
            if report.verdict == DryRunVerdict::Faulted {
                "faulted"
            } else {
                "failed"
            },
            on_line(report.error.as_ref().and_then(|e| e.line).or(report.line)),
            seconds(report.simulated_ms)
        ),
        DryRunVerdict::Invalid => format!(
            "Dry run: NOT valid, it did not run{}{error} (gscript_validate lists every problem)",
            on_line(report.error.as_ref().and_then(|e| e.line))
        ),
        DryRunVerdict::TimeLimit => format!(
            "Dry run stopped at the time allowed, {} simulated{}: the program did not end (a wait for something that never comes, or a loop without end)",
            seconds(report.simulated_ms),
            on_line(report.line)
        ),
        DryRunVerdict::TooSlow => format!(
            "Dry run stopped after a minute of real time, {} simulated{}",
            seconds(report.simulated_ms),
            on_line(report.line)
        ),
    };
    if let Some(first) = report.collisions.first() {
        let what = match first.with {
            DryRunObstacle::Table => "the table".to_string(),
            DryRunObstacle::KeepOut => format!(
                "keep-out box \"{}\"",
                first.name.as_deref().unwrap_or_default()
            ),
            DryRunObstacle::BinWall => format!(
                "the wall of bin \"{}\"",
                first.name.as_deref().unwrap_or_default()
            ),
            DryRunObstacle::BinFloor => format!(
                "the floor of bin \"{}\"",
                first.name.as_deref().unwrap_or_default()
            ),
        };
        let line = first
            .line
            .map(|l| format!(" on line {l}"))
            .unwrap_or_default();
        text.push_str(&format!(
            ". COLLISION: {} went {} mm into {what}{line}",
            first.device,
            num(first.depth_mm)
        ));
        if report.collisions.len() > 1 {
            text.push_str(&format!(" (and {} more)", report.collisions.len() - 1));
        }
    }
    if !report.notes.is_empty() {
        text.push_str(&format!(
            ". {} note(s) on what the twin does not play",
            report.notes.len()
        ));
    }
    text
}

/// A dry run's report, its printed lines kept within the budget.
fn dry_run_json(report: &DryRunReport) -> Value {
    let mut data = compact(report);
    let output = budget(
        report.output.iter().map(compact).collect(),
        MAX_OUTPUT_BYTES / 4,
        Keep::Tail,
    );
    if output.truncated() {
        data["output"] = json!(output.items);
        data["outputOmitted"] = json!(report.output_omitted + output.omitted);
        data["truncated"] = json!(true);
    }
    data
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for DeltaXMcp {
    fn get_info(&self) -> ServerConfig {
        server_config()
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.to_string();
        if !self.tool_router.has_route(&name) {
            self.report(&name, format!("{name} — unknown tool"), false);
            return Err(ErrorData::invalid_params(
                format!("unknown tool \"{name}\" (tools/list shows the tools)"),
                None,
            ));
        }
        let call = ToolCallContext::new(self, request, context);
        // Arguments that do not fit the schema never reach a tool body: rmcp answers them
        // itself. Answer in our format (`Error [invalidArgument]: …`), which the AI reads and
        // corrects, and report the call, since no tool body did.
        let refused = |message: &str| {
            self.report(&name, format!("{name} — invalidArgument"), false);
            Ok(error_result("invalidArgument", message).into())
        };
        match self.tool_router.call(call).await {
            Ok(CallToolResponse::Complete(result))
                if result.is_error == Some(true)
                    && !result_text(&result).starts_with(ERROR_PREFIX) =>
            {
                refused(&result_text(&result))
            }
            Ok(response) => Ok(response),
            Err(error) if error.code == rmcp::model::ErrorCode::INVALID_PARAMS => {
                refused(&error.message)
            }
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_classified_and_annotated_to_match() {
        let tools = tool_list();
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
        for (listed, _) in COMMAND_OF {
            assert!(
                names.contains(listed),
                "{listed} is listed but is not a tool"
            );
        }
        for name in names {
            let row = policy::rule(command_of(name))
                .unwrap_or_else(|| panic!("{name} makes no command of the table of rights"));
            assert_ne!(row.ai, Ai::Never, "{name}");
        }
        for tool in tools {
            let read_only = tool
                .annotations
                .as_ref()
                .and_then(|a| a.read_only_hint)
                .unwrap_or(false);
            assert_eq!(
                read_only,
                access_of(&tool.name) == Access::Read,
                "{}: readOnlyHint must say the same as the access table",
                tool.name
            );
            assert_eq!(
                tool.input_schema.get("type"),
                Some(&json!("object")),
                "{}",
                tool.name
            );
            let description = tool.description.as_deref().unwrap_or_default();
            assert!(description.len() > 30, "{} needs a description", tool.name);
        }
    }

    #[test]
    fn stop_always_works_and_unknown_tools_are_locked() {
        assert_eq!(access_of("stop_all"), Access::Stop);
        assert_eq!(access_of("stop_device"), Access::Stop);
        assert_eq!(access_of("get_status"), Access::Read);
        assert_eq!(access_of("home"), Access::Control);
        assert_eq!(access_of("stop_program"), Access::Stop);
        assert_eq!(access_of("a_tool_added_tomorrow"), Access::Control);
    }

    #[test]
    fn no_tool_touches_what_only_the_operator_may_change() {
        let forbidden = [
            "set_mcp_settings",
            "set_allow_control",
            "allow_control",
            "set_settings",
            "update_settings",
            "regenerate_token",
            "set_port",
            "cell_reset_fault",
            "reset_fault",
            "new_project",
            "open_project",
            "clear_log",
        ];
        for tool in tool_list() {
            assert!(
                !forbidden.contains(&tool.name.as_ref()),
                "{} must not exist",
                tool.name
            );
            for word in ["token", "setting", "fault_reset", "reset_fault", "legacy"] {
                assert!(
                    !tool.name.contains(word),
                    "{} looks operator-only",
                    tool.name
                );
            }
        }
    }

    #[test]
    fn instructions_teach_the_workflow_and_the_safety_rules() {
        for needed in [
            "get_status",
            "start_demo",
            "home",
            "stop_all",
            "stop_device",
            "recover_device",
            "gscript_reference",
            "gscript_validate",
            "run_program_and_wait",
            "read_log",
            "controlDisabled",
            "only the operator can reset the fault",
            "real machines",
        ] {
            assert!(
                INSTRUCTIONS.contains(needed),
                "instructions lack {needed:?}"
            );
        }
        // Every tool the instructions name exists.
        let names: Vec<&str> = tool_list().iter().map(|t| t.name.as_ref()).collect();
        for word in INSTRUCTIONS
            .split(|c: char| !(c.is_ascii_lowercase() || c == '_'))
            .filter(|word| word.contains('_'))
        {
            assert!(
                names.contains(&word),
                "instructions name a tool that does not exist: {word}"
            );
        }
    }

    #[test]
    fn errors_carry_the_code_the_message_and_what_to_do() {
        let text = render_err(&Failure {
            error: Error::new(ErrorCode::CellFaulted, "The cell is faulted."),
            data: Some(json!({"device": "robot0"})),
        });
        let (line, data) = text.split_once('\n').unwrap();
        assert!(line.starts_with("Error [cellFaulted]: The cell is faulted."));
        assert!(line.contains("Only the operator can reset a fault"));
        let data: Value = serde_json::from_str(data).unwrap();
        assert_eq!(data["error"]["code"], "cellFaulted");
        assert_eq!(data["device"], "robot0");
        assert!(data["error"]["hint"].as_str().unwrap().contains("no tool"));

        let plain = render_err(&Error::not_found("program x").into());
        assert!(plain.starts_with("Error [notFound]: program x not found\n"));
    }

    #[test]
    fn an_oversized_result_is_still_valid_json() {
        let text = render_ok(&Outcome {
            summary: "big".into(),
            data: json!({"blob": "x".repeat(HARD_LIMIT_BYTES * 2)}),
        });
        assert!(text.len() < HARD_LIMIT_BYTES);
        let data: Value = serde_json::from_str(text.split_once('\n').unwrap().1).unwrap();
        assert_eq!(data["truncated"], true);
    }

    #[test]
    fn variable_names_lose_the_sigil() {
        assert_eq!(var_name(" #Count ").unwrap(), "Count");
        assert_eq!(var_name("pick.offset").unwrap(), "pick.offset");
        assert!(var_name("#").is_err());
    }
}
