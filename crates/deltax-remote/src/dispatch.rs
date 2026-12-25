//! Every call of the frontend contract (`src/api/commands.ts`) that a paired browser may
//! make, each delegating to one [`Engine`] method: the same calls, with the same names and
//! argument names, as the Tauri commands of the desktop shell (`src-tauri/src/commands.rs`).
//!
//! - The caller is a person in a paired browser, so the origin is always
//!   [`CommandOrigin::Api`]: runs are written down under the door `remote`.
//! - [`level_of`] says who may make a call. The server checks it before [`dispatch`].
//! - Calls that read or write files, list serial ports or analyse a whole program run on the
//!   blocking pool, as in the desktop shell.
//!
//! When a command is added to `commands.ts`, add it here (or to [`LOCAL`]): the test at the
//! end reads `commands.ts` and fails for a name this file does not know.

use deltax_core::*;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{Map, Value};
use std::future::Future;
use std::sync::Arc;

const ORIGIN: CommandOrigin = CommandOrigin::Api;

// Older clients expect a JSON null. A pendant can opt in to the sample that
// belongs to its own hold, without another round trip or serial query.
pub(crate) fn pulse(engine: &Engine, lease: u64, args: &Map<String, Value>) -> Result<Value> {
    engine.jog_pulse(lease)?;
    if args.get("readout") == Some(&Value::Bool(true)) {
        if let Some(sample) = engine.jog_readout(lease) {
            return Ok(serde_json::json!({
                "ageMs": sample.sampled.elapsed().as_millis(),
                "position": sample.position,
                "joints": sample.joints,
            }));
        }
    }
    Ok(Value::Null)
}

/// Who may make a call through the remote door.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Level {
    /// Every paired browser: it changes nothing.
    Read,
    /// The operator: run and stop the cell, home, choose the product, leave a fault.
    Operate,
    /// The engineer only.
    Engineer,
    /// Only at the computer that runs the app (file dialogs, updates, AI access, the doors).
    Local,
}

/// Answered by the server itself (they need the session or the door), not by [`dispatch`].
pub(crate) const SERVER: &[(&str, Level)] = &[
    ("wait_until_ready", Level::Read),
    ("access_status", Level::Read),
    ("pendant_step", Level::Operate),
    ("pendant_dry_run", Level::Operate),
    ("pendant_run", Level::Operate),
    ("pendant_finish", Level::Operate),
    ("pendant_teach", Level::Operate),
    ("pendant_connect", Level::Operate),
    ("pendant_disconnect", Level::Operate),
    ("pendant_read_mode", Level::Operate),
    ("pendant_output", Level::Operate),
    ("pendant_hold_motors", Level::Operate),
    ("pendant_review_release", Level::Operate),
    ("pendant_release", Level::Operate),
    ("review_elbot_home", Level::Engineer),
    ("save_elbot_home", Level::Engineer),
    ("review_elbot_drive_reset", Level::Engineer),
    ("reset_elbot_drive", Level::Engineer),
    ("review_elbot_output_mode", Level::Engineer),
    ("set_elbot_output_mode", Level::Engineer),
    ("access_unlock", Level::Read),
    ("access_lock", Level::Read),
    ("access_set_password", Level::Engineer),
    ("remote_status", Level::Engineer),
    ("remote_start_pairing", Level::Engineer),
    ("remote_cancel_pairing", Level::Engineer),
    ("remote_remove_device", Level::Engineer),
    // The phone page's address carries the door's: the server knows it.
    ("phone_link_open", Level::Engineer),
];

const READ: &[&str] = &[
    "app_info",
    "get_settings",
    "mcp_status",
    "list_ports",
    "list_profiles",
    "list_devices",
    "command_status",
    "log_query",
    "cell_state",
    "gscript_validate",
    "gscript_reference",
    "list_programs",
    "get_program",
    "list_workers",
    "project_start_list",
    "operator_setup",
    "check_operator_pin",
    "production_setup",
    "production_report",
    "production_find_parts",
    "production_picture",
    "line_setup",
    "line_status",
    "file_problems",
    "list_vars",
    "project_info",
    "recent_projects",
    "get_layout",
    "vision_state",
    "vision_detectors",
    "vision_frame",
    "vision_belt_position",
    "tracked_objects",
    "cell_layout",
    "practice_world",
    "vision_practice_part_file",
    "vision_practice_part_top",
];

/// `device_action` is here for **Home** on the operator screen; the server lets an operator
/// send no other action.
const OPERATE: &[&str] = &[
    "stop_device",
    "stop_all",
    "stop_program",
    "stop_all_programs",
    "cell_reset_fault",
    "cell_recover_device",
    "connect_project_devices",
    "operator_select_product",
    "operator_run",
    "operator_stop",
    "operator_set_value",
    "device_action",
];

/// Not offered through the remote door.
pub(crate) const LOCAL: &[&str] = &[
    "vision_home",
    "export_home_board",
    // The event stream is `GET /api/events`.
    "subscribe_events",
    "unsubscribe_events",
    // The app updates itself only at its own window.
    "check_update",
    "install_update",
    // Who else may control the cell is decided at the computer.
    "mcp_set_enabled",
    "mcp_set_allow_control",
    "mcp_set_port",
    "mcp_regenerate_token",
    "mcp_tools",
    "set_line_settings",
    "remote_set_enabled",
    "remote_set_port",
    // These take a path chosen in a file dialog of the computer.
    "import_program",
    "export_project",
    "export_production",
    // Plugins are installed and run only at the computer: their pages are not served
    // through the door.
    "plugin_list",
    "plugin_inspect",
    "plugin_install",
    "plugin_set_enabled",
    "plugin_uninstall",
    "plugin_store",
    "plugin_store_inspect",
    "plugin_store_install",
    "plugin_call",
    "plugin_set_control",
    "plugin_set_developer_mode",
];

/// The calls [`dispatch`] answers.
pub(crate) const DISPATCHED: &[&str] = &[
    "app_info",
    "get_settings",
    "set_settings",
    "mcp_status",
    "list_ports",
    "list_profiles",
    "probe",
    "scan_devices",
    "list_devices",
    "add_device",
    "update_device",
    "remove_device",
    "connect_device",
    "disconnect_device",
    "quick_connect",
    "start_demo",
    "send_command",
    "send_command_wait",
    "command_status",
    "device_action",
    "jog_start",
    "jog_pulse",
    "jog_stop",
    "follow_start",
    "follow_target",
    "follow_stop",
    "phone_link_close",
    "phone_offer_take",
    "phone_answer_put",
    "phone_pose",
    "phone_camera_teach",
    "phone_cameras",
    "phone_camera_forget",
    "phone_sheet_svg",
    "stop_device",
    "stop_all",
    "log_query",
    "log_clear",
    "cell_state",
    "cell_reset_fault",
    "cell_recover_device",
    "gscript_validate",
    "dry_run",
    "gscript_reference",
    "list_programs",
    "get_program",
    "create_program",
    "save_program",
    "set_program_device",
    "set_program_check",
    "rename_program",
    "delete_program",
    "list_workers",
    "run_program",
    "finish_program",
    "stop_program",
    "stop_all_programs",
    "project_start_list",
    "set_project_start_list",
    "run_project",
    "operator_setup",
    "set_operator_setup",
    "set_operator_pin",
    "check_operator_pin",
    "operator_select_product",
    "operator_run",
    "operator_stop",
    "operator_set_value",
    "production_setup",
    "set_production_setup",
    "production_report",
    "production_find_parts",
    "production_picture",
    "clear_production",
    "line_setup",
    "set_line_setup",
    "line_status",
    "file_problems",
    "file_problem_seen",
    "set_device_signals",
    "list_vars",
    "set_var",
    "delete_var",
    "project_info",
    "recent_projects",
    "new_project",
    "open_project",
    "connect_project_devices",
    "rename_project",
    "get_layout",
    "set_layout",
    "vision_state",
    "vision_allow_detector",
    "vision_create_detector",
    "vision_save_detector_sample",
    "vision_run_detector",
    "vision_save_job",
    "vision_delete_job",
    "vision_set_calibration",
    "vision_frame",
    "vision_teach",
    "vision_learn_check",
    "vision_add_kind_example",
    "vision_train_kinds",
    "vision_practice_layout",
    "vision_detect",
    "vision_practice",
    "vision_depth_point",
    "vision_find_board",
    "vision_measure_belt",
    "vision_belt_position",
    "tracked_objects",
    "cell_layout",
    "practice_world",
    "practice_world_reset",
    "vision_practice_board",
    "vision_find_cameras",
    "vision_set_camera_settings",
    "vision_add_practice_part",
    "vision_remove_practice_part",
    "vision_practice_part_file",
    "vision_practice_part_top",
    "vision_camera_take_address",
    "vision_step_folder",
    "vision_detectors",
];

/// Who may make the call `name`, or `None` for a name that is not part of the contract.
pub(crate) fn level_of(name: &str) -> Option<Level> {
    if let Some((_, level)) = SERVER.iter().find(|(known, _)| *known == name) {
        return Some(*level);
    }
    if LOCAL.contains(&name) {
        Some(Level::Local)
    } else if READ.contains(&name) {
        Some(Level::Read)
    } else if OPERATE.contains(&name) {
        Some(Level::Operate)
    } else if DISPATCHED.contains(&name) {
        Some(Level::Engineer)
    } else {
        None
    }
}

fn task_failed(e: tokio::task::JoinError) -> Error {
    Error::internal(format!("the operation stopped unexpectedly: {e}"))
}

/// Run a synchronous engine call on the blocking pool.
pub(crate) async fn blocking<T, F>(engine: &Arc<Engine>, call: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(&Engine) -> Result<T> + Send + 'static,
{
    let engine = Arc::clone(engine);
    tokio::task::spawn_blocking(move || call(&engine))
        .await
        .map_err(task_failed)?
}

/// Drive an engine future on a blocking-pool thread: for calls that are `async` but also
/// read and write many files (switching projects).
async fn offload<T, F, Fut>(engine: &Arc<Engine>, call: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(Arc<Engine>) -> Fut + Send + 'static,
    Fut: Future<Output = Result<T>>,
{
    let engine = Arc::clone(engine);
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || runtime.block_on(call(engine)))
        .await
        .map_err(task_failed)?
}

/// Take the argument `key` out of the call. A missing one reads as `null`: `None` for an
/// optional argument, an error for the others.
pub(crate) fn arg<T: DeserializeOwned>(raw: &mut Map<String, Value>, key: &str) -> Result<T> {
    let value = raw.remove(key).unwrap_or(Value::Null);
    serde_json::from_value(value)
        .map_err(|e| Error::invalid(format!("The argument \"{key}\" is missing or wrong: {e}")))
}

pub(crate) fn reply<T: Serialize>(done: Result<T>) -> Result<Value> {
    serde_json::to_value(done?)
        .map_err(|e| Error::internal(format!("the answer cannot be written as JSON: {e}")))
}

/// Make the call `name` with the arguments `raw` (the keys the frontend sends).
pub(crate) async fn dispatch(
    engine: &Arc<Engine>,
    name: &str,
    mut raw: Map<String, Value>,
) -> Result<Value> {
    match name {
        "app_info" => {
            let done: Result<AppInfo> = { Ok(engine.app_info()) };
            reply(done)
        }
        "get_settings" => {
            let done: Result<Settings> = { Ok(engine.get_settings()) };
            reply(done)
        }
        "set_settings" => {
            let settings: Settings = arg(&mut raw, "settings")?;
            let done: Result<Settings> =
                { blocking(engine, move |e| e.set_settings(settings, ORIGIN)).await };
            reply(done)
        }
        "mcp_status" => {
            let done: Result<McpStatus> = { Ok(engine.mcp_status()) };
            reply(done)
        }
        "list_ports" => {
            let done: Result<Vec<PortInfo>> = { blocking(engine, |e| e.list_ports()).await };
            reply(done)
        }
        "list_profiles" => {
            let done: Result<Vec<ProfileInfo>> = { Ok(engine.list_profiles()) };
            reply(done)
        }
        "probe" => {
            let link: LinkConfig = arg(&mut raw, "link")?;
            let done: Result<ProbeResult> = { engine.probe(link).await };
            reply(done)
        }
        "scan_devices" => {
            let done: Result<Vec<DetectedDevice>> = { engine.scan_devices().await };
            reply(done)
        }
        "list_devices" => {
            let done: Result<Vec<DeviceInfo>> = { Ok(engine.list_devices()) };
            reply(done)
        }
        "add_device" => {
            let device: NewDevice = arg(&mut raw, "device")?;
            let done: Result<DeviceInfo> =
                { blocking(engine, move |e| e.add_device(device, ORIGIN)).await };
            reply(done)
        }
        "update_device" => {
            let config: DeviceConfig = arg(&mut raw, "config")?;
            let done: Result<DeviceInfo> =
                { blocking(engine, move |e| e.update_device(config, ORIGIN)).await };
            reply(done)
        }
        "remove_device" => {
            let id: DeviceId = arg(&mut raw, "id")?;
            let done: Result<()> = { engine.remove_device(&id, ORIGIN).await };
            reply(done)
        }
        "connect_device" => {
            let id: DeviceId = arg(&mut raw, "id")?;
            let done: Result<DeviceInfo> = { engine.connect_device(&id, ORIGIN).await };
            reply(done)
        }
        "disconnect_device" => {
            let id: DeviceId = arg(&mut raw, "id")?;
            let done: Result<DeviceInfo> = { engine.disconnect_device(&id, ORIGIN).await };
            reply(done)
        }
        "quick_connect" => {
            let link: LinkConfig = arg(&mut raw, "link")?;
            let profile: Option<String> = arg(&mut raw, "profile")?;
            let done: Result<DeviceInfo> = { engine.quick_connect(link, profile, ORIGIN).await };
            reply(done)
        }
        "start_demo" => {
            let model: Option<String> = arg(&mut raw, "model")?;
            let done: Result<DeviceInfo> = { engine.start_demo(model, ORIGIN).await };
            reply(done)
        }
        "send_command" => {
            let device: DeviceId = arg(&mut raw, "device")?;
            let text: String = arg(&mut raw, "text")?;
            let done: Result<CommandId> = { engine.send_command(&device, &text, ORIGIN) };
            reply(done)
        }
        "send_command_wait" => {
            let device: DeviceId = arg(&mut raw, "device")?;
            let text: String = arg(&mut raw, "text")?;
            let timeout_ms: Option<u64> = arg(&mut raw, "timeoutMs")?;
            let done: Result<CommandRecord> = {
                engine
                    .send_command_wait(&device, &text, ORIGIN, timeout_ms)
                    .await
            };
            reply(done)
        }
        "command_status" => {
            let id: CommandId = arg(&mut raw, "id")?;
            let done: Result<CommandRecord> = { engine.command_status(id) };
            reply(done)
        }
        "device_action" => {
            let device: DeviceId = arg(&mut raw, "device")?;
            let action: DeviceAction = arg(&mut raw, "action")?;
            let done: Result<ActionOutcome> =
                { engine.device_action(&device, action, ORIGIN).await };
            reply(done)
        }
        "jog_start" => {
            let request: JogHoldRequest = arg(&mut raw, "request")?;
            let done: Result<JogLease> = { engine.jog_start(request, ORIGIN).await };
            reply(done)
        }
        "jog_pulse" => {
            let lease: u64 = arg(&mut raw, "lease")?;
            pulse(engine, lease, &raw)
        }
        "jog_stop" => {
            let lease: u64 = arg(&mut raw, "lease")?;
            let done: Result<()> = { engine.jog_stop(lease).await };
            reply(done)
        }
        "phone_link_close" => {
            engine.phone_link_close();
            reply(Ok(()))
        }
        "phone_offer_take" => {
            let after: u64 = arg(&mut raw, "after")?;
            reply(Ok(engine.phone_offer_take(after)))
        }
        "phone_answer_put" => {
            let id: u64 = arg(&mut raw, "id")?;
            let sdp: String = arg(&mut raw, "sdp")?;
            reply(engine.phone_answer_put(id, &sdp))
        }
        "phone_pose" => {
            let request: PhonePoseRequest = arg(&mut raw, "request")?;
            let engine = engine.clone();
            let done = tokio::task::spawn_blocking(move || engine.phone_pose(&request))
                .await
                .map_err(|e| Error::internal(e.to_string()))?;
            reply(done)
        }
        "phone_camera_teach" => {
            let request: PhoneCameraTeach = arg(&mut raw, "request")?;
            let engine = engine.clone();
            let done = tokio::task::spawn_blocking(move || engine.phone_camera_teach(&request))
                .await
                .map_err(|e| Error::internal(e.to_string()))?;
            reply(done)
        }
        "phone_cameras" => reply(engine.phone_cameras()),
        "phone_camera_forget" => {
            let phone: String = arg(&mut raw, "phone")?;
            reply(engine.phone_camera_forget(&phone))
        }
        "phone_sheet_svg" => {
            let square_mm: f64 = arg(&mut raw, "squareMm")?;
            reply(engine.phone_sheet_svg(square_mm))
        }
        "follow_start" => {
            let request: FollowRequest = arg(&mut raw, "request")?;
            let done: Result<JogLease> = { engine.follow_start(request, ORIGIN).await };
            reply(done)
        }
        "follow_target" => {
            let lease: u64 = arg(&mut raw, "lease")?;
            let target: FollowTarget = arg(&mut raw, "target")?;
            let done: Result<()> = { engine.follow_target(lease, target) };
            reply(done)
        }
        "follow_stop" => {
            let lease: u64 = arg(&mut raw, "lease")?;
            let done: Result<()> = { engine.follow_stop(lease).await };
            reply(done)
        }
        "stop_device" => {
            let device: DeviceId = arg(&mut raw, "device")?;
            let done: Result<()> = { engine.stop_device(&device, ORIGIN).await };
            reply(done)
        }
        "stop_all" => {
            let done: Result<()> = {
                engine.stop_all(ORIGIN).await;
                Ok(())
            };
            reply(done)
        }
        "log_query" => {
            let query: LogQuery = arg(&mut raw, "query")?;
            let done: Result<LogPage> = { Ok(engine.log_query(query)) };
            reply(done)
        }
        "log_clear" => {
            let device: Option<DeviceId> = arg(&mut raw, "device")?;
            let done: Result<()> = {
                engine.log_clear(device);
                Ok(())
            };
            reply(done)
        }
        "cell_state" => {
            let done: Result<CellState> = { Ok(engine.cell_state()) };
            reply(done)
        }
        "cell_reset_fault" => {
            let confirm_safe: bool = arg(&mut raw, "confirmSafe")?;
            let done: Result<CellState> = { engine.cell_reset_fault(confirm_safe, ORIGIN) };
            reply(done)
        }
        "cell_recover_device" => {
            let id: DeviceId = arg(&mut raw, "id")?;
            let done: Result<DeviceInfo> = { engine.cell_recover_device(&id, ORIGIN).await };
            reply(done)
        }
        "gscript_validate" => {
            let source: String = arg(&mut raw, "source")?;
            let done: Result<ValidateResult> =
                { blocking(engine, move |e| Ok(e.gscript_validate(&source))).await };
            reply(done)
        }
        "dry_run" => {
            let request: deltax_core::dry_run::DryRunRequest = arg(&mut raw, "request")?;
            let done: Result<deltax_core::dry_run::DryRunReport> =
                { engine.dry_run(request).await };
            reply(done)
        }
        "gscript_reference" => {
            let profile: Option<String> = arg(&mut raw, "profile")?;
            let done: Result<Vec<ReferenceItem>> = { Ok(engine.gscript_reference(profile)) };
            reply(done)
        }
        "list_programs" => {
            let done: Result<Vec<ProgramMeta>> = { Ok(engine.list_programs()) };
            reply(done)
        }
        "get_program" => {
            let id: ProgramId = arg(&mut raw, "id")?;
            let done: Result<ProgramDoc> = { blocking(engine, move |e| e.get_program(&id)).await };
            reply(done)
        }
        "create_program" => {
            let name: String = arg(&mut raw, "name")?;
            let source: Option<String> = arg(&mut raw, "source")?;
            let done: Result<ProgramMeta> =
                { blocking(engine, move |e| e.create_program(&name, source, ORIGIN)).await };
            reply(done)
        }
        "save_program" => {
            let id: ProgramId = arg(&mut raw, "id")?;
            let source: String = arg(&mut raw, "source")?;
            let expected_revision: Option<u64> = arg(&mut raw, "expectedRevision")?;
            let done: Result<ProgramMeta> = {
                blocking(engine, move |e| {
                    e.save_program(&id, &source, expected_revision, ORIGIN)
                })
                .await
            };
            reply(done)
        }
        "set_program_device" => {
            let id: ProgramId = arg(&mut raw, "id")?;
            let device: Option<DeviceId> = arg(&mut raw, "device")?;
            let done: Result<ProgramMeta> =
                { blocking(engine, move |e| e.set_program_device(&id, device, ORIGIN)).await };
            reply(done)
        }
        "set_program_check" => {
            let id: ProgramId = arg(&mut raw, "id")?;
            let checked: bool = arg(&mut raw, "checked")?;
            let device: Option<DeviceId> = arg(&mut raw, "device")?;
            let revision: u64 = arg(&mut raw, "revision")?;
            let done: Result<ProgramMeta> = {
                blocking(engine, move |e| {
                    e.set_program_check(&id, checked, device, revision, ORIGIN)
                })
                .await
            };
            reply(done)
        }
        "rename_program" => {
            let id: ProgramId = arg(&mut raw, "id")?;
            let name: String = arg(&mut raw, "name")?;
            let done: Result<ProgramMeta> =
                { blocking(engine, move |e| e.rename_program(&id, &name, ORIGIN)).await };
            reply(done)
        }
        "delete_program" => {
            let id: ProgramId = arg(&mut raw, "id")?;
            let done: Result<()> =
                { blocking(engine, move |e| e.delete_program(&id, ORIGIN)).await };
            reply(done)
        }
        "list_workers" => {
            let done: Result<Vec<WorkerInfo>> = { Ok(engine.list_workers()) };
            reply(done)
        }
        "run_program" => {
            let id: ProgramId = arg(&mut raw, "id")?;
            let options: Option<RunOptions> = arg(&mut raw, "options")?;
            let done: Result<WorkerInfo> = {
                blocking(engine, move |e| {
                    e.run_program(&id, options.unwrap_or_default(), ORIGIN)
                })
                .await
            };
            reply(done)
        }
        "finish_program" => {
            let id: ProgramId = arg(&mut raw, "id")?;
            reply(engine.finish_program(&id))
        }
        "stop_program" => {
            let id: ProgramId = arg(&mut raw, "id")?;
            let done: Result<WorkerInfo> = { engine.stop_program(&id).await };
            reply(done)
        }
        "stop_all_programs" => {
            let done: Result<()> = {
                engine.stop_all_programs().await;
                Ok(())
            };
            reply(done)
        }
        "project_start_list" => {
            let done: Result<Vec<ProgramMeta>> = { Ok(engine.project_start_list()) };
            reply(done)
        }
        "set_project_start_list" => {
            let programs: Vec<ProgramId> = arg(&mut raw, "programs")?;
            let done: Result<Vec<ProgramMeta>> =
                { blocking(engine, move |e| e.set_project_start_list(programs, ORIGIN)).await };
            reply(done)
        }
        "run_project" => {
            let done: Result<Vec<WorkerInfo>> =
                { offload(engine, move |e| async move { e.run_project(ORIGIN).await }).await };
            reply(done)
        }
        "operator_setup" => {
            let done: Result<OperatorSetup> = { Ok(engine.operator_setup()) };
            reply(done)
        }
        "set_operator_setup" => {
            let setup: OperatorSetup = arg(&mut raw, "setup")?;
            let done: Result<OperatorSetup> =
                { blocking(engine, move |e| e.set_operator_setup(setup, ORIGIN)).await };
            reply(done)
        }
        "set_operator_pin" => {
            let pin: Option<String> = arg(&mut raw, "pin")?;
            let done: Result<OperatorSetup> =
                { blocking(engine, move |e| e.set_operator_pin(pin, ORIGIN)).await };
            reply(done)
        }
        "check_operator_pin" => {
            let pin: String = arg(&mut raw, "pin")?;
            let done: Result<bool> = { Ok(engine.check_operator_pin(&pin)) };
            reply(done)
        }
        "operator_select_product" => {
            let id: String = arg(&mut raw, "id")?;
            let done: Result<OperatorSetup> =
                { blocking(engine, move |e| e.operator_select_product(&id, ORIGIN)).await };
            reply(done)
        }
        "operator_run" => {
            let done: Result<Vec<WorkerInfo>> =
                { offload(engine, move |e| async move { e.operator_run(ORIGIN).await }).await };
            reply(done)
        }
        "operator_stop" => {
            let done: Result<()> = {
                offload(
                    engine,
                    move |e| async move { e.operator_stop(ORIGIN).await },
                )
                .await
            };
            reply(done)
        }
        "operator_set_value" => {
            let var: String = arg(&mut raw, "var")?;
            let value: f64 = arg(&mut raw, "value")?;
            let done: Result<()> =
                { blocking(engine, move |e| e.operator_set_value(&var, value, ORIGIN)).await };
            reply(done)
        }
        "production_setup" => {
            let done: Result<ProductionSetup> = { Ok(engine.production_setup()) };
            reply(done)
        }
        "set_production_setup" => {
            let setup: ProductionSetup = arg(&mut raw, "setup")?;
            let done: Result<ProductionSetup> =
                { blocking(engine, move |e| e.set_production_setup(setup, ORIGIN)).await };
            reply(done)
        }
        "production_report" => {
            let from: f64 = arg(&mut raw, "from")?;
            let to: f64 = arg(&mut raw, "to")?;
            let done: Result<ProductionReport> = {
                blocking(engine, move |e| {
                    Ok(e.production_report(from.max(0.0) as u64, to.max(0.0) as u64))
                })
                .await
            };
            reply(done)
        }
        "production_find_parts" => {
            let text: String = arg(&mut raw, "text")?;
            let done: Result<Vec<ProductionPart>> =
                { blocking(engine, move |e| Ok(e.production_find_parts(&text))).await };
            reply(done)
        }
        "production_picture" => {
            let path: String = arg(&mut raw, "path")?;
            let done: Result<String> =
                { blocking(engine, move |e| e.production_picture(&path)).await };
            reply(done)
        }
        "clear_production" => {
            let done: Result<()> = { blocking(engine, move |e| e.clear_production(ORIGIN)).await };
            reply(done)
        }
        "line_setup" => {
            let done: Result<LineSetup> = { Ok(engine.line_setup()) };
            reply(done)
        }
        "set_line_setup" => {
            let setup: LineSetup = arg(&mut raw, "setup")?;
            let done: Result<LineSetup> =
                { blocking(engine, move |e| e.set_line_setup(setup, ORIGIN)).await };
            reply(done)
        }
        "line_status" => {
            let done: Result<LineStatus> = { Ok(engine.line_status()) };
            reply(done)
        }
        "file_problems" => {
            let done: Result<Vec<FileProblem>> =
                { blocking(engine, move |e| Ok(e.file_problems())).await };
            reply(done)
        }
        "file_problem_seen" => {
            let id: String = arg(&mut raw, "id")?;
            let done: Result<()> =
                { blocking(engine, move |e| e.file_problem_seen(&id, ORIGIN)).await };
            reply(done)
        }
        "set_device_signals" => {
            let id: DeviceId = arg(&mut raw, "id")?;
            let table: SignalTable = arg(&mut raw, "table")?;
            let done: Result<DeviceInfo> = { engine.set_device_signals(&id, table, ORIGIN).await };
            reply(done)
        }
        "list_vars" => {
            let prefix: Option<String> = arg(&mut raw, "prefix")?;
            let done: Result<Vec<VarEntry>> = { Ok(engine.list_vars(prefix)) };
            reply(done)
        }
        "set_var" => {
            let name: String = arg(&mut raw, "name")?;
            let value: VarValue = arg(&mut raw, "value")?;
            let persistent: bool = arg(&mut raw, "persistent")?;
            let done: Result<()> =
                { blocking(engine, move |e| e.set_var(&name, value, persistent, ORIGIN)).await };
            reply(done)
        }
        "delete_var" => {
            let name: String = arg(&mut raw, "name")?;
            let done: Result<()> = { blocking(engine, move |e| e.delete_var(&name, ORIGIN)).await };
            reply(done)
        }
        "project_info" => {
            let done: Result<ProjectInfo> = { Ok(engine.project_info()) };
            reply(done)
        }
        "recent_projects" => {
            let done: Result<Vec<RecentProject>> = { Ok(engine.recent_projects()) };
            reply(done)
        }
        "new_project" => {
            let name: String = arg(&mut raw, "name")?;
            let parent_dir: Option<String> = arg(&mut raw, "parentDir")?;
            let done: Result<ProjectInfo> = {
                offload(engine, move |e| async move {
                    e.new_project(&name, parent_dir, ORIGIN).await
                })
                .await
            };
            reply(done)
        }
        "open_project" => {
            let path: String = arg(&mut raw, "path")?;
            let done: Result<ProjectInfo> = {
                offload(engine, move |e| async move {
                    e.open_project(&path, ORIGIN).await
                })
                .await
            };
            reply(done)
        }
        "connect_project_devices" => {
            let done: Result<Vec<DeviceReconnect>> = {
                offload(engine, move |e| async move {
                    Ok(e.connect_project_devices().await)
                })
                .await
            };
            reply(done)
        }
        "rename_project" => {
            let name: String = arg(&mut raw, "name")?;
            let done: Result<ProjectInfo> =
                { blocking(engine, move |e| e.rename_project(&name, ORIGIN)).await };
            reply(done)
        }
        "get_layout" => {
            let done: Result<Option<serde_json::Value>> = { Ok(engine.get_layout()) };
            reply(done)
        }
        "set_layout" => {
            let layout: serde_json::Value = arg(&mut raw, "layout")?;
            let done: Result<()> = { blocking(engine, move |e| e.set_layout(layout)).await };
            reply(done)
        }
        "vision_state" => {
            let done: Result<VisionState> = {
                // Listing cameras asks the operating system: not on a runtime worker.
                blocking(engine, |e| Ok(e.vision_state())).await
            };
            reply(done)
        }
        "vision_allow_detector" => {
            let job: String = arg(&mut raw, "job")?;
            let done: Result<ExternalState> =
                { blocking(engine, move |e| e.vision_allow_detector(&job)).await };
            reply(done)
        }
        "vision_create_detector" => {
            let job: String = arg(&mut raw, "job")?;
            let done: Result<VisionJob> =
                { blocking(engine, move |e| e.vision_create_detector(&job)).await };
            reply(done)
        }
        "vision_save_detector_sample" => {
            let job: String = arg(&mut raw, "job")?;
            let done: Result<String> = { engine.vision_save_detector_sample(&job).await };
            reply(done)
        }
        "vision_run_detector" => {
            let job: String = arg(&mut raw, "job")?;
            let on: bool = arg(&mut raw, "on")?;
            let done: Result<ExternalState> =
                { blocking(engine, move |e| e.vision_run_detector(&job, on, ORIGIN)).await };
            reply(done)
        }
        "vision_save_job" => {
            let job: VisionJob = arg(&mut raw, "job")?;
            let done: Result<VisionJob> =
                { blocking(engine, move |e| e.vision_save_job(job, ORIGIN)).await };
            reply(done)
        }
        "vision_delete_job" => {
            let id: String = arg(&mut raw, "id")?;
            let done: Result<()> =
                { blocking(engine, move |e| e.vision_delete_job(&id, ORIGIN)).await };
            reply(done)
        }
        "vision_set_calibration" => {
            let camera: String = arg(&mut raw, "camera")?;
            let calibration: Calibration = arg(&mut raw, "calibration")?;
            let done: Result<Calibration> = {
                blocking(engine, move |e| {
                    e.vision_set_calibration(&camera, calibration, ORIGIN)
                })
                .await
            };
            reply(done)
        }
        "vision_frame" => {
            let job: String = arg(&mut raw, "job")?;
            let options: Option<FrameOptions> = arg(&mut raw, "options")?;
            let done: Result<VisionFrame> =
                { engine.vision_frame(&job, options.unwrap_or_default()).await };
            reply(done)
        }
        "vision_teach" => {
            let job: String = arg(&mut raw, "job")?;
            let sample: TeachBox = arg(&mut raw, "sample")?;
            let done: Result<TeachProposal> = { engine.vision_teach(&job, sample).await };
            reply(done)
        }
        "vision_learn_check" => {
            let job: String = arg(&mut raw, "job")?;
            let part: u32 = arg(&mut raw, "part")?;
            let check: u32 = arg(&mut raw, "check")?;
            let at: Option<[f64; 2]> = arg(&mut raw, "at")?;
            let done: Result<VisionJob> = {
                engine
                    .vision_learn_check(&job, part, check, at, ORIGIN)
                    .await
            };
            reply(done)
        }
        "vision_detect" => {
            let job: String = arg(&mut raw, "job")?;
            let done: Result<Detection> = { engine.vision_detect(&job).await };
            reply(done)
        }
        "vision_practice" => {
            let belt: Option<bool> = arg(&mut raw, "belt")?;
            let checks: Option<bool> = arg(&mut raw, "checks")?;
            let codes: Option<bool> = arg(&mut raw, "codes")?;
            let shiny: Option<bool> = arg(&mut raw, "shiny")?;
            let bin: Option<bool> = arg(&mut raw, "bin")?;
            let text: Option<bool> = arg(&mut raw, "text")?;
            let wide: Option<bool> = arg(&mut raw, "wide")?;
            let kinds: Option<bool> = arg(&mut raw, "kinds")?;
            let done: Result<VisionJob> = {
                let belt = belt.unwrap_or(false);
                if kinds.unwrap_or(false) {
                    blocking(engine, move |e| e.vision_practice_kinds(ORIGIN)).await
                } else if wide.unwrap_or(false) {
                    blocking(engine, move |e| e.vision_practice_wide(ORIGIN)).await
                } else if text.unwrap_or(false) {
                    blocking(engine, move |e| e.vision_practice_text(ORIGIN)).await
                } else if bin.unwrap_or(false) {
                    blocking(engine, move |e| e.vision_practice_bin(ORIGIN)).await
                } else if shiny.unwrap_or(false) {
                    blocking(engine, move |e| e.vision_practice_shiny(ORIGIN)).await
                } else if codes.unwrap_or(false) {
                    blocking(engine, move |e| e.vision_practice_codes(ORIGIN)).await
                } else if checks.unwrap_or(false) {
                    blocking(engine, move |e| e.vision_practice_checks(ORIGIN)).await
                } else {
                    blocking(engine, move |e| e.vision_practice(belt, ORIGIN)).await
                }
            };
            reply(done)
        }
        "vision_depth_point" => {
            let job: String = arg(&mut raw, "job")?;
            let pixel: [f64; 2] = arg(&mut raw, "pixel")?;
            let done: Result<[f64; 3]> =
                { blocking(engine, move |e| e.vision_depth_point(&job, pixel)).await };
            reply(done)
        }
        "vision_find_board" => {
            let camera: String = arg(&mut raw, "camera")?;
            let spec: BoardSpec = arg(&mut raw, "spec")?;
            let done: Result<BoardCalibration> = { engine.vision_find_board(&camera, spec).await };
            reply(done)
        }
        "vision_measure_belt" => {
            let job: String = arg(&mut raw, "job")?;
            let seconds: Option<f64> = arg(&mut raw, "seconds")?;
            let done: Result<BeltMeasurement> = {
                engine
                    .vision_measure_belt(&job, seconds.unwrap_or(3.0))
                    .await
            };
            reply(done)
        }
        "vision_belt_position" => {
            let job: String = arg(&mut raw, "job")?;
            let done: Result<Option<f64>> = { engine.vision_belt_position(&job).await };
            reply(done)
        }
        "tracked_objects" => {
            let robot: Option<String> = arg(&mut raw, "robot")?;
            let done: Result<Vec<TrackedList>> = { Ok(engine.tracked_objects(robot.as_deref())) };
            reply(done)
        }
        "cell_layout" => {
            let robot: Option<String> = arg(&mut raw, "robot")?;
            let done: Result<CellLayout> = { Ok(engine.cell_layout(robot.as_deref())) };
            reply(done)
        }
        "practice_world" => {
            let done: Result<PracticeWorld> = { Ok(engine.practice_world()) };
            reply(done)
        }
        "practice_world_reset" => {
            let done: Result<PracticeWorld> = { engine.practice_world_reset(ORIGIN) };
            reply(done)
        }
        "vision_add_kind_example" => {
            let job: String = arg(&mut raw, "job")?;
            let part: u32 = arg(&mut raw, "part")?;
            let kind: String = arg(&mut raw, "kind")?;
            let at: [f64; 2] = arg(&mut raw, "at")?;
            let done: Result<VisionJob> = {
                engine
                    .vision_add_kind_example(&job, part, &kind, at, ORIGIN)
                    .await
            };
            reply(done)
        }
        "vision_train_kinds" => {
            let job: String = arg(&mut raw, "job")?;
            let part: u32 = arg(&mut raw, "part")?;
            let done: Result<VisionJob> = { engine.vision_train_kinds(&job, part, ORIGIN).await };
            reply(done)
        }
        "vision_practice_layout" => {
            let done: Result<u64> =
                { blocking(engine, move |e| e.vision_practice_layout(ORIGIN)).await };
            reply(done)
        }
        "vision_practice_board" => {
            let on: bool = arg(&mut raw, "on")?;
            let done: Result<VisionState> =
                { blocking(engine, move |e| e.vision_practice_board(on, ORIGIN)).await };
            reply(done)
        }
        "vision_find_cameras" => {
            let done: Result<VisionState> = { engine.vision_find_cameras().await };
            reply(done)
        }
        "vision_set_camera_settings" => {
            let settings: CameraSettings = arg(&mut raw, "settings")?;
            let done: Result<VisionState> = {
                blocking(engine, move |e| {
                    e.vision_set_camera_settings(settings, ORIGIN)
                })
                .await
            };
            reply(done)
        }
        "vision_add_practice_part" => {
            let name: String = arg(&mut raw, "name")?;
            let glb_base64: String = arg(&mut raw, "glbBase64")?;
            let done: Result<VisionState> = {
                blocking(engine, move |e| {
                    e.vision_add_practice_part(&name, &glb_base64, ORIGIN)
                })
                .await
            };
            reply(done)
        }
        "vision_remove_practice_part" => {
            let id: String = arg(&mut raw, "id")?;
            let done: Result<VisionState> =
                { blocking(engine, move |e| e.vision_remove_practice_part(&id, ORIGIN)).await };
            reply(done)
        }
        "vision_practice_part_file" => {
            let id: String = arg(&mut raw, "id")?;
            let done: Result<String> =
                { blocking(engine, move |e| e.vision_practice_part_file(&id)).await };
            reply(done)
        }
        "vision_practice_part_top" => {
            let id: String = arg(&mut raw, "id")?;
            let done: Result<String> =
                { blocking(engine, move |e| e.vision_practice_part_top(&id)).await };
            reply(done)
        }
        "vision_camera_take_address" => {
            let camera: String = arg(&mut raw, "camera")?;
            let done: Result<VisionState> =
                { engine.vision_camera_take_address(&camera, ORIGIN).await };
            reply(done)
        }
        "vision_step_folder" => {
            let camera: String = arg(&mut raw, "camera")?;
            let by: i64 = arg(&mut raw, "by")?;
            let done: Result<VisionState> =
                { blocking(engine, move |e| e.vision_step_folder(&camera, by, ORIGIN)).await };
            reply(done)
        }
        "vision_detectors" => reply(Ok(engine.vision_detectors())),
        _ => Err(Error::new(
            ErrorCode::NotFound,
            format!("There is no call named \"{name}\"."),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Invoke names shared with the desktop or specific to a browser session.
    fn contract_names() -> BTreeSet<String> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/api/commands.ts");
        let mut text = std::fs::read_to_string(path).expect("src/api/commands.ts");
        // The browser also has session-specific calls, unavailable to Tauri.
        text.push_str(include_str!("../../../src/api/remote.ts"));
        let mut names = BTreeSet::new();
        // Pendant-only calls are declared by its C client, not the web UI.
        let header = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/elbot-pendant/main/control.h"
        ))
        .unwrap();
        for line in header.lines().filter(|s| s.starts_with("#define PENDANT_")) {
            names.insert(line.split('"').nth(1).unwrap().to_owned());
        }
        let mut rest = text.as_str();
        while let Some(at) = rest.find("invoke") {
            rest = &rest[at + "invoke".len()..];
            // `invoke("name"`, `invoke<T>("name"`.
            let Some(open) = rest.find('(') else { break };
            if !rest[..open].chars().all(|c| c != '\n' && c != ';') {
                continue;
            }
            let after = rest[open + 1..].trim_start();
            if let Some(quoted) = after.strip_prefix('"') {
                if let Some(end) = quoted.find('"') {
                    names.insert(quoted[..end].to_string());
                }
            }
        }
        names
    }

    #[test]
    fn every_call_of_the_contract_has_a_level() {
        let names = contract_names();
        assert!(names.len() > 100, "commands.ts was not read: {names:?}");
        let unknown: Vec<_> = names.iter().filter(|n| level_of(n).is_none()).collect();
        assert!(
            unknown.is_empty(),
            "calls of commands.ts the remote door does not know (add them to dispatch.rs): {unknown:?}"
        );
    }

    #[test]
    fn every_listed_call_is_part_of_the_contract_and_listed_once() {
        let names = contract_names();
        let mut seen = BTreeSet::new();
        let all = SERVER
            .iter()
            .map(|(name, _)| *name)
            .chain(LOCAL.iter().copied())
            .chain(DISPATCHED.iter().copied());
        for name in all {
            assert!(names.contains(name), "{name} is not in commands.ts");
            assert!(seen.insert(name), "{name} is listed twice");
        }
        for name in READ.iter().chain(OPERATE) {
            assert!(DISPATCHED.contains(name), "{name} has a level but no call");
        }
    }

    #[test]
    fn what_an_operator_may_do_is_a_short_list() {
        // A change here changes what every paired phone can do: look twice.
        assert_eq!(OPERATE.len(), 12);
        for name in [
            "run_program",
            "finish_program",
            "review_elbot_home",
            "save_elbot_home",
            "review_elbot_drive_reset",
            "reset_elbot_drive",
            "review_elbot_output_mode",
            "set_elbot_output_mode",
            "send_command",
            "set_var",
            "save_program",
            "jog_start",
        ] {
            assert_eq!(level_of(name), Some(Level::Engineer), "{name}");
        }
        for name in [
            "operator_run",
            "operator_stop",
            "stop_all",
            "cell_reset_fault",
        ] {
            assert_eq!(level_of(name), Some(Level::Operate), "{name}");
        }
        assert_eq!(level_of("install_update"), Some(Level::Local));
        assert_eq!(level_of("no_such_call"), None);
    }
}
