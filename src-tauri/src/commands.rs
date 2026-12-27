//! One `#[tauri::command]` per `invoke("…")` in `src/api/commands.ts`, each delegating to one
//! [`Engine`] method (or to the MCP controller for the AI-control settings, or to the remote
//! door's controller).
//!
//! - Names and argument names are the contract: the UI sends camelCase keys (`timeoutMs`),
//!   Tauri maps them to the snake_case parameters here (`timeout_ms`). The tests at the end
//!   of this file read `commands.ts` and call every command through Tauri's IPC layer with
//!   exactly the keys the UI sends, so the two sides cannot drift apart silently.
//! - Every command is `async`: none runs on the main (UI) thread.
//! - Calls that read or write files, list serial ports or analyse a whole program run on the
//!   blocking pool ([`blocking`], [`offload`]), so they never stall the runtime workers that
//!   keep device sessions and the jog heartbeat on time.
//! - The operator's UI is the caller, so the origin is always [`CommandOrigin::Manual`].
//! - Failures are [`Error`], which reaches the UI as `{ code, message }`.

use crate::events::{self, EventHub};
use crate::updater::{self, UpdateCheck};
use deltax_core::policy::{self, Caller};
use deltax_core::{AccessDoor, AccessStatus, DeviceGrant, ErrorCode, RemoteStatus, Role};
use deltax_core::{
    ActionOutcome, AppInfo, CellState, CommandId, CommandOrigin, CommandRecord, CoreEvent,
    DetectedDevice, DeviceAction, DeviceConfig, DeviceId, DeviceInfo, DeviceReconnect, Engine,
    Error, FollowRequest, FollowTarget, JogHoldRequest, JogLease, LinkConfig, LogPage, LogQuery,
    McpStatus, NewDevice, OperatorSetup, Point3, PortInfo, ProbeResult, ProductionPart,
    ProductionReport, ProductionSetup, ProductionTable, ProfileInfo, ProgramDoc, ProgramId,
    ProgramMeta, ProjectInfo, RecentProject, ReferenceItem, RunOptions, Settings, ValidateResult,
    VarEntry, VarValue, WorkerInfo,
};
use deltax_core::{
    BeltMeasurement, BoardCalibration, BoardSpec, Calibration, CameraSettings, CellLayout,
    Detection, ExternalState, FileProblem, FrameOptions, PracticeWorld, TeachBox, TeachProposal,
    TrackedList, VisionFrame, VisionJob, VisionState,
};
use deltax_core::{LineSettings, LineSetup, LineStatus, SignalTable};
use deltax_core::{
    PhoneCamera, PhoneCameraTeach, PhoneLink, PhoneOffer, PhonePose, PhonePoseRequest,
};
use deltax_core::{PluginInfo, PluginPreview, PluginStoreView};
use deltax_mcp::{McpController, ToolSummary};
use deltax_remote::RemoteController;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::ipc::{Channel, Invoke};
use tauri::{AppHandle, Manager, Runtime, State, Webview};

type Eng<'a> = State<'a, Arc<Engine>>;
type Cmd<T> = Result<T, Error>;

const MANUAL: CommandOrigin = CommandOrigin::Manual;

fn task_failed(e: tauri::Error) -> Error {
    Error::internal(format!("the operation stopped unexpectedly: {e}"))
}

/// Run a synchronous engine call on the blocking pool.
async fn blocking<T, F>(engine: &Arc<Engine>, call: F) -> Cmd<T>
where
    T: Send + 'static,
    F: FnOnce(&Engine) -> Cmd<T> + Send + 'static,
{
    let engine = Arc::clone(engine);
    tauri::async_runtime::spawn_blocking(move || call(&engine))
        .await
        .map_err(task_failed)?
}

/// Drive an engine future on a blocking-pool thread: for calls that are `async` but also
/// read and write many files (switching projects, importing).
async fn offload<T, F, Fut>(engine: &Arc<Engine>, call: F) -> Cmd<T>
where
    T: Send + 'static,
    F: FnOnce(Arc<Engine>) -> Fut + Send + 'static,
    Fut: Future<Output = Cmd<T>>,
{
    let engine = Arc::clone(engine);
    tauri::async_runtime::spawn_blocking(move || tauri::async_runtime::block_on(call(engine)))
        .await
        .map_err(task_failed)?
}

// ───────────────────────────── startup ─────────────────────────────

/// Whether the engine has started: `None` while it starts, then `Ok` or the reason it could
/// not. The window opens first; every other command needs the engine, so the UI calls
/// [`wait_until_ready`] before anything else.
pub type StartupState = tokio::sync::watch::Receiver<Option<Result<(), String>>>;

pub struct Startup(pub StartupState);

#[tauri::command]
pub async fn wait_until_ready(startup: State<'_, Startup>) -> Cmd<()> {
    let mut state = startup.0.clone();
    let outcome = state
        .wait_for(Option::is_some)
        .await
        .map_err(|_| Error::internal("the app stopped while starting"))?
        .clone();
    outcome
        .unwrap_or_else(|| Err("the app did not finish starting".into()))
        .map_err(Error::internal)
}

// ───────────────────────────── events ─────────────────────────────

/// Start streaming core events to `channel`. Returns the id for `unsubscribe_events`.
#[tauri::command]
pub async fn subscribe_events<R: Runtime>(
    webview: Webview<R>,
    engine: Eng<'_>,
    hub: State<'_, EventHub>,
    channel: Channel<Vec<CoreEvent>>,
) -> Cmd<u32> {
    let engine = Arc::clone(&engine);
    Ok(hub.subscribe(webview.label(), |id| {
        // Subscribed before the command returns: the UI loads its first snapshot afterwards
        // and misses nothing in between.
        let rx = engine.subscribe();
        tauri::async_runtime::spawn(events::forward(id, rx, channel, engine))
            .inner()
            .abort_handle()
    }))
}

#[tauri::command]
pub async fn unsubscribe_events(hub: State<'_, EventHub>, id: u32) -> Cmd<()> {
    hub.unsubscribe(id);
    Ok(())
}

// ───────────────────────────── app & settings ─────────────────────────────

#[tauri::command]
pub async fn app_info(engine: Eng<'_>) -> Cmd<AppInfo> {
    Ok(engine.app_info())
}

/// Is there a newer version? `notConfigured` in builds without an update key.
#[tauri::command]
pub async fn check_update<R: Runtime>(app: AppHandle<R>) -> Cmd<UpdateCheck> {
    updater::check(&app).await
}

/// Download, install and restart. Refused (`busy`) while a device is connected or a program
/// runs; returns only on failure.
#[tauri::command]
pub async fn install_update<R: Runtime>(app: AppHandle<R>, engine: Eng<'_>) -> Cmd<()> {
    updater::install(&app, &engine).await
}

#[tauri::command]
pub async fn get_settings(engine: Eng<'_>) -> Cmd<Settings> {
    Ok(engine.get_settings())
}

/// Saves everything except `settings.mcp` (the engine keeps that part as stored).
#[tauri::command]
pub async fn set_settings(engine: Eng<'_>, settings: Settings) -> Cmd<Settings> {
    blocking(&engine, move |e| e.set_settings(settings, MANUAL)).await
}

// ───────────────────────────── AI control (MCP) ─────────────────────────────

/// The MCP controller of this session. These commands are the only way AI access changes;
/// no MCP tool reaches them.
pub struct Mcp(Option<Arc<McpController>>);

impl Mcp {
    pub fn new(controller: Arc<McpController>) -> Self {
        Self(Some(controller))
    }

    /// AI control could not be created: the app works, the AI-control switches report why.
    pub fn unavailable() -> Self {
        Self(None)
    }

    pub fn controller(&self) -> Option<Arc<McpController>> {
        self.0.clone()
    }

    fn require(&self) -> Cmd<Arc<McpController>> {
        self.controller().ok_or_else(|| {
            Error::internal(
                "AI control could not start in this session. Restart the app; details are in the log.",
            )
        })
    }
}

#[tauri::command]
pub async fn mcp_status(engine: Eng<'_>) -> Cmd<McpStatus> {
    Ok(engine.mcp_status())
}

#[tauri::command]
pub async fn mcp_set_enabled(mcp: State<'_, Mcp>, enabled: bool) -> Cmd<McpStatus> {
    mcp.require()?.set_enabled(enabled).await
}

#[tauri::command]
pub async fn mcp_set_allow_control(mcp: State<'_, Mcp>, allow: bool) -> Cmd<McpStatus> {
    mcp.require()?.set_allow_control(allow).await
}

#[tauri::command]
pub async fn mcp_set_port(mcp: State<'_, Mcp>, port: u32) -> Cmd<McpStatus> {
    // Wider than `u16` on purpose: 70000 is answered with `invalidArgument`, not with a
    // deserialization error the UI cannot translate.
    let port = u16::try_from(port)
        .map_err(|_| Error::invalid(format!("The port must be at most 65535, got {port}.")))?;
    mcp.require()?.set_port(port).await
}

#[tauri::command]
pub async fn mcp_regenerate_token(mcp: State<'_, Mcp>) -> Cmd<McpStatus> {
    mcp.require()?.regenerate_token().await
}

#[tauri::command]
pub async fn mcp_tools() -> Cmd<Vec<ToolSummary>> {
    Ok(deltax_mcp::tools())
}

// ───────────────────────────── roles & the remote door ─────────────────────────────

/// Who is at the app's own window. It starts as the engineer; the operator screen gives the
/// role up ([`access_lock`]) and gets it back with the engineer password.
#[derive(Default)]
pub struct LocalRole {
    operator: AtomicBool,
    home: std::sync::Mutex<Option<PendingHome>>,
}

struct PendingHome {
    nonce: String,
    device: DeviceId,
    review: deltax_core::ElbotReview,
}

impl LocalRole {
    fn pending_home(&self) -> Cmd<std::sync::MutexGuard<'_, Option<PendingHome>>> {
        self.home
            .lock()
            .map_err(|_| Error::internal("Home review unavailable"))
    }

    fn role(&self) -> Role {
        if self.operator.load(Ordering::SeqCst) {
            Role::Operator
        } else {
            Role::Engineer
        }
    }
}

fn local_access(engine: &Engine, role: &LocalRole) -> AccessStatus {
    AccessStatus {
        door: AccessDoor::Local,
        role: role.role(),
        has_password: engine.access_has_password(),
        device: None,
    }
}

#[tauri::command]
pub async fn access_status(engine: Eng<'_>, role: State<'_, LocalRole>) -> Cmd<AccessStatus> {
    Ok(local_access(&engine, &role))
}

/// Become the engineer again. Without an engineer password nothing is asked.
#[tauri::command]
pub async fn access_unlock(
    engine: Eng<'_>,
    role: State<'_, LocalRole>,
    password: String,
) -> Cmd<AccessStatus> {
    if engine.access_has_password() {
        // Checking a password takes a moment on purpose: not on a runtime worker.
        let right = blocking(&engine, move |e| e.access_check_password(&password)).await?;
        if !right {
            return Err(Error::new(
                ErrorCode::PermissionDenied,
                "That is not the engineer password.",
            ));
        }
    }
    role.operator.store(false, Ordering::SeqCst);
    Ok(local_access(&engine, &role))
}

#[tauri::command]
pub async fn access_lock(engine: Eng<'_>, role: State<'_, LocalRole>) -> Cmd<AccessStatus> {
    role.operator.store(true, Ordering::SeqCst);
    role.pending_home()?.take();
    Ok(local_access(&engine, &role))
}

#[tauri::command]
pub async fn access_set_password(
    engine: Eng<'_>,
    role: State<'_, LocalRole>,
    current: Option<String>,
    next: Option<String>,
) -> Cmd<AccessStatus> {
    blocking(&engine, move |e| {
        e.access_set_password(current.as_deref(), next.as_deref(), MANUAL)
    })
    .await?;
    Ok(local_access(&engine, &role))
}

/// The remote door of this session. These commands are the only way it opens, moves or
/// closes; a paired browser cannot reach them.
pub struct Remote(Arc<RemoteController>);

impl Remote {
    pub fn new(controller: Arc<RemoteController>) -> Self {
        Self(controller)
    }

    pub fn controller(&self) -> Arc<RemoteController> {
        self.0.clone()
    }
}

#[tauri::command]
pub async fn remote_status(remote: State<'_, Remote>) -> Cmd<RemoteStatus> {
    Ok(remote.0.status().await)
}

#[tauri::command]
pub async fn remote_set_enabled(remote: State<'_, Remote>, enabled: bool) -> Cmd<RemoteStatus> {
    remote.0.set_enabled(enabled).await
}

#[tauri::command]
pub async fn remote_set_port(remote: State<'_, Remote>, port: u32) -> Cmd<RemoteStatus> {
    // Wider than `u16` on purpose, like `mcp_set_port`.
    let port = u16::try_from(port)
        .map_err(|_| Error::invalid(format!("The port must be at most 65535, got {port}.")))?;
    remote.0.set_port(port).await
}

#[tauri::command]
pub async fn remote_start_pairing(remote: State<'_, Remote>) -> Cmd<RemoteStatus> {
    remote.0.start_pairing().await
}

#[tauri::command]
pub async fn remote_cancel_pairing(remote: State<'_, Remote>) -> Cmd<RemoteStatus> {
    remote.0.cancel_pairing().await
}

#[tauri::command]
pub async fn remote_remove_device(remote: State<'_, Remote>, id: String) -> Cmd<RemoteStatus> {
    remote.0.remove_device(&id).await
}

/// Give a paired device exactly these extra rights (an Elbot pendant's).
#[tauri::command]
pub async fn remote_set_grants(
    remote: State<'_, Remote>,
    id: String,
    grants: Vec<DeviceGrant>,
) -> Cmd<RemoteStatus> {
    remote.controller().set_grants(&id, grants).await
}

// ───────────────────────────── ports & discovery ─────────────────────────────

#[tauri::command]
pub async fn list_ports(engine: Eng<'_>) -> Cmd<Vec<PortInfo>> {
    blocking(&engine, |e| e.list_ports()).await
}

#[tauri::command]
pub async fn list_profiles(engine: Eng<'_>) -> Cmd<Vec<ProfileInfo>> {
    Ok(engine.list_profiles())
}

#[tauri::command]
pub async fn probe(engine: Eng<'_>, link: LinkConfig) -> Cmd<ProbeResult> {
    engine.probe(link, MANUAL).await
}

#[tauri::command]
pub async fn scan_devices(engine: Eng<'_>) -> Cmd<Vec<DetectedDevice>> {
    engine.scan_devices(MANUAL).await
}

// ───────────────────────────── devices ─────────────────────────────

#[tauri::command]
pub async fn list_devices(engine: Eng<'_>) -> Cmd<Vec<DeviceInfo>> {
    Ok(engine.list_devices())
}

#[tauri::command]
pub async fn add_device(engine: Eng<'_>, device: NewDevice) -> Cmd<DeviceInfo> {
    blocking(&engine, move |e| e.add_device(device, MANUAL)).await
}

#[tauri::command]
pub async fn update_device(engine: Eng<'_>, config: DeviceConfig) -> Cmd<DeviceInfo> {
    blocking(&engine, move |e| e.update_device(config, MANUAL)).await
}

#[tauri::command]
pub async fn remove_device(engine: Eng<'_>, id: DeviceId) -> Cmd<()> {
    engine.remove_device(&id, MANUAL).await
}

#[tauri::command]
pub async fn connect_device(engine: Eng<'_>, id: DeviceId) -> Cmd<DeviceInfo> {
    engine.connect_device(&id, MANUAL).await
}

#[tauri::command]
pub async fn disconnect_device(engine: Eng<'_>, id: DeviceId) -> Cmd<DeviceInfo> {
    engine.disconnect_device(&id, MANUAL).await
}

#[tauri::command]
pub async fn quick_connect(
    engine: Eng<'_>,
    link: LinkConfig,
    profile: Option<String>,
) -> Cmd<DeviceInfo> {
    engine.quick_connect(link, profile, MANUAL).await
}

#[tauri::command]
pub async fn start_demo(engine: Eng<'_>, model: Option<String>) -> Cmd<DeviceInfo> {
    engine.start_demo(model, MANUAL).await
}

// ───────────────────────────── commands ─────────────────────────────

#[tauri::command]
pub async fn review_elbot_home(
    engine: Eng<'_>,
    role: State<'_, LocalRole>,
    device: DeviceId,
) -> Cmd<String> {
    let mut pending = role.pending_home()?;
    pending.take();
    let review = engine.review_elbot_home(&device, MANUAL)?;
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::internal("Cannot create Home confirmation"))?;
    let nonce = format!("{:032x}", u128::from_le_bytes(bytes));
    *pending = Some(PendingHome {
        nonce: nonce.clone(),
        device,
        review,
    });
    Ok(nonce)
}

#[tauri::command]
pub async fn save_elbot_home(
    engine: Eng<'_>,
    role: State<'_, LocalRole>,
    device: DeviceId,
    nonce: String,
    confirmed: bool,
) -> Cmd<CommandRecord> {
    // Even a mismatched or declined confirmation consumes the local review.
    let pending = role.pending_home()?.take();
    let pending = pending
        .filter(|p| confirmed && p.device == device && p.nonce == nonce)
        .ok_or_else(|| Error::new(ErrorCode::ConfirmRequired, "Review the Elbot pose again"))?;
    engine.save_elbot_home(pending.review, MANUAL).await
}

#[tauri::command]
pub async fn send_command(engine: Eng<'_>, device: DeviceId, text: String) -> Cmd<CommandId> {
    engine.send_command(&device, &text, MANUAL)
}

#[tauri::command]
pub async fn send_command_wait(
    engine: Eng<'_>,
    device: DeviceId,
    text: String,
    timeout_ms: Option<u64>,
) -> Cmd<CommandRecord> {
    engine
        .send_command_wait(&device, &text, MANUAL, timeout_ms)
        .await
}

#[tauri::command]
pub async fn command_status(engine: Eng<'_>, id: CommandId) -> Cmd<CommandRecord> {
    engine.command_status(id)
}

#[tauri::command]
pub async fn device_action(
    engine: Eng<'_>,
    device: DeviceId,
    action: DeviceAction,
) -> Cmd<ActionOutcome> {
    engine.device_action(&device, action, MANUAL).await
}

#[tauri::command]
pub async fn jog_start(engine: Eng<'_>, request: JogHoldRequest) -> Cmd<JogLease> {
    engine.jog_start(request, MANUAL).await
}

#[tauri::command]
pub async fn jog_pulse(engine: Eng<'_>, lease: u64) -> Cmd<()> {
    engine.jog_pulse(lease)
}

#[tauri::command]
pub async fn jog_stop(engine: Eng<'_>, lease: u64) -> Cmd<()> {
    engine.jog_stop(lease).await
}

#[tauri::command]
pub async fn follow_start(engine: Eng<'_>, request: FollowRequest) -> Cmd<JogLease> {
    engine.follow_start(request, MANUAL).await
}

#[tauri::command]
pub async fn follow_target(engine: Eng<'_>, lease: u64, target: FollowTarget) -> Cmd<()> {
    engine.follow_target(lease, target)
}

#[tauri::command]
pub async fn follow_stop(engine: Eng<'_>, lease: u64) -> Cmd<()> {
    engine.follow_stop(lease).await
}

// ── a phone tracked in space (stage 39) ──

/// A new link for a phone, with the remote door's addresses in the phone page's address.
#[tauri::command]
pub async fn phone_link_open(engine: Eng<'_>, remote: State<'_, Remote>) -> Cmd<PhoneLink> {
    let doors = remote.0.status().await.urls;
    engine.phone_link_open(&doors, MANUAL)
}

#[tauri::command]
pub async fn phone_link_close(engine: Eng<'_>) -> Cmd<()> {
    engine.phone_link_close();
    Ok(())
}

#[tauri::command]
pub async fn phone_offer_take(engine: Eng<'_>, after: u64) -> Cmd<Option<PhoneOffer>> {
    Ok(engine.phone_offer_take(after))
}

#[tauri::command]
pub async fn phone_answer_put(engine: Eng<'_>, id: u64, sdp: String) -> Cmd<()> {
    engine.phone_answer_put(id, &sdp)
}

#[tauri::command]
pub async fn phone_pose(engine: Eng<'_>, request: PhonePoseRequest) -> Cmd<PhonePose> {
    blocking(&engine, move |e| e.phone_pose(&request)).await
}

#[tauri::command]
pub async fn vision_home(
    engine: Eng<'_>,
    device: DeviceId,
    view: deltax_core::HomeView,
    squares: deltax_core::HomeSquares,
) -> Cmd<deltax_core::HomeObservation> {
    blocking(&engine, move |e| e.vision_home(&device, view, squares)).await
}

#[tauri::command]
pub async fn export_home_board(
    engine: Eng<'_>,
    device: DeviceId,
    request: deltax_core::HomePrint,
    dest: String,
) -> Cmd<()> {
    blocking(&engine, move |e| {
        e.export_home_board(&device, request, &dest, MANUAL)
    })
    .await
}

#[tauri::command]
pub async fn phone_camera_teach(engine: Eng<'_>, request: PhoneCameraTeach) -> Cmd<PhoneCamera> {
    blocking(&engine, move |e| e.phone_camera_teach(&request, MANUAL)).await
}

#[tauri::command]
pub async fn phone_cameras(engine: Eng<'_>) -> Cmd<Vec<PhoneCamera>> {
    blocking(&engine, |e| e.phone_cameras()).await
}

#[tauri::command]
pub async fn phone_camera_forget(engine: Eng<'_>, phone: String) -> Cmd<Vec<PhoneCamera>> {
    blocking(&engine, move |e| e.phone_camera_forget(&phone, MANUAL)).await
}

#[tauri::command]
pub async fn phone_sheet_svg(engine: Eng<'_>, square_mm: f64) -> Cmd<String> {
    engine.phone_sheet_svg(square_mm)
}

#[tauri::command]
pub async fn stop_device(engine: Eng<'_>, device: DeviceId) -> Cmd<()> {
    engine.stop_device(&device, MANUAL).await
}

/// The STOP button: every device and every program.
#[tauri::command]
pub async fn stop_all(engine: Eng<'_>) -> Cmd<()> {
    engine.stop_all(MANUAL).await;
    Ok(())
}

#[tauri::command]
pub async fn log_query(engine: Eng<'_>, query: LogQuery) -> Cmd<LogPage> {
    Ok(engine.log_query(query))
}

#[tauri::command]
pub async fn log_clear(engine: Eng<'_>, device: Option<DeviceId>) -> Cmd<()> {
    engine.log_clear(device, MANUAL)
}

// ───────────────────────────── cell ─────────────────────────────

#[tauri::command]
pub async fn cell_state(engine: Eng<'_>) -> Cmd<CellState> {
    Ok(engine.cell_state())
}

/// `confirm_safe` is the operator's own confirmation, passed through unchanged.
#[tauri::command]
pub async fn cell_reset_fault(engine: Eng<'_>, confirm_safe: bool) -> Cmd<CellState> {
    engine.cell_reset_fault(confirm_safe, MANUAL)
}

#[tauri::command]
pub async fn cell_recover_device(engine: Eng<'_>, id: DeviceId) -> Cmd<DeviceInfo> {
    engine.cell_recover_device(&id, MANUAL).await
}

// ───────────────────────────── GScript & programs ─────────────────────────────

#[tauri::command]
pub async fn gscript_validate(engine: Eng<'_>, source: String) -> Cmd<ValidateResult> {
    blocking(&engine, move |e| Ok(e.gscript_validate(&source))).await
}

#[tauri::command]
pub async fn dry_run(
    engine: Eng<'_>,
    request: deltax_core::dry_run::DryRunRequest,
) -> Cmd<deltax_core::dry_run::DryRunReport> {
    engine.dry_run(request).await
}

#[tauri::command]
pub async fn gscript_reference(
    engine: Eng<'_>,
    profile: Option<String>,
) -> Cmd<Vec<ReferenceItem>> {
    Ok(engine.gscript_reference(profile))
}

#[tauri::command]
pub async fn list_programs(engine: Eng<'_>) -> Cmd<Vec<ProgramMeta>> {
    Ok(engine.list_programs())
}

#[tauri::command]
pub async fn get_program(engine: Eng<'_>, id: ProgramId) -> Cmd<ProgramDoc> {
    blocking(&engine, move |e| e.get_program(&id)).await
}

#[tauri::command]
pub async fn create_program(
    engine: Eng<'_>,
    name: String,
    source: Option<String>,
) -> Cmd<ProgramMeta> {
    blocking(&engine, move |e| e.create_program(&name, source, MANUAL)).await
}

#[tauri::command]
pub async fn import_program(engine: Eng<'_>, path: String) -> Cmd<ProgramMeta> {
    blocking(&engine, move |e| e.import_program(&path, MANUAL)).await
}

#[tauri::command]
pub async fn save_program(
    engine: Eng<'_>,
    id: ProgramId,
    source: String,
    expected_revision: Option<u64>,
) -> Cmd<ProgramMeta> {
    blocking(&engine, move |e| {
        e.save_program(&id, &source, expected_revision, MANUAL)
    })
    .await
}

#[tauri::command]
pub async fn set_program_device(
    engine: Eng<'_>,
    id: ProgramId,
    device: Option<DeviceId>,
) -> Cmd<ProgramMeta> {
    blocking(&engine, move |e| e.set_program_device(&id, device, MANUAL)).await
}

/// A person says that a program was checked on the machine, or takes that back.
#[tauri::command]
pub async fn set_program_check(
    engine: Eng<'_>,
    id: ProgramId,
    checked: bool,
    device: Option<DeviceId>,
    revision: u64,
) -> Cmd<ProgramMeta> {
    blocking(&engine, move |e| {
        e.set_program_check(&id, checked, device, revision, MANUAL)
    })
    .await
}

#[tauri::command]
pub async fn rename_program(engine: Eng<'_>, id: ProgramId, name: String) -> Cmd<ProgramMeta> {
    blocking(&engine, move |e| e.rename_program(&id, &name, MANUAL)).await
}

#[tauri::command]
pub async fn delete_program(engine: Eng<'_>, id: ProgramId) -> Cmd<()> {
    blocking(&engine, move |e| e.delete_program(&id, MANUAL)).await
}

#[tauri::command]
pub async fn list_workers(engine: Eng<'_>) -> Cmd<Vec<WorkerInfo>> {
    Ok(engine.list_workers())
}

#[tauri::command]
pub async fn run_program(
    engine: Eng<'_>,
    id: ProgramId,
    options: Option<RunOptions>,
) -> Cmd<WorkerInfo> {
    blocking(&engine, move |e| {
        e.run_program(&id, options.unwrap_or_default(), MANUAL)
    })
    .await
}

#[tauri::command]
pub async fn finish_program(engine: Eng<'_>, id: ProgramId) -> Cmd<()> {
    engine.finish_program(&id)
}

#[tauri::command]
pub async fn stop_program(engine: Eng<'_>, id: ProgramId) -> Cmd<WorkerInfo> {
    engine.stop_program(&id).await
}

#[tauri::command]
pub async fn stop_all_programs(engine: Eng<'_>) -> Cmd<()> {
    engine.stop_all_programs().await;
    Ok(())
}

#[tauri::command]
pub async fn project_start_list(engine: Eng<'_>) -> Cmd<Vec<ProgramMeta>> {
    Ok(engine.project_start_list())
}

#[tauri::command]
pub async fn set_project_start_list(
    engine: Eng<'_>,
    programs: Vec<ProgramId>,
) -> Cmd<Vec<ProgramMeta>> {
    blocking(&engine, move |e| e.set_project_start_list(programs, MANUAL)).await
}

#[tauri::command]
pub async fn run_project(engine: Eng<'_>) -> Cmd<Vec<WorkerInfo>> {
    offload(&engine, move |e| async move { e.run_project(MANUAL).await }).await
}

// ───────────────────────────── operator screen ─────────────────────────────

#[tauri::command]
pub async fn operator_setup(engine: Eng<'_>) -> Cmd<OperatorSetup> {
    Ok(engine.operator_setup())
}

#[tauri::command]
pub async fn set_operator_setup(engine: Eng<'_>, setup: OperatorSetup) -> Cmd<OperatorSetup> {
    blocking(&engine, move |e| e.set_operator_setup(setup, MANUAL)).await
}

#[tauri::command]
pub async fn set_operator_pin(engine: Eng<'_>, pin: Option<String>) -> Cmd<OperatorSetup> {
    blocking(&engine, move |e| e.set_operator_pin(pin, MANUAL)).await
}

#[tauri::command]
pub async fn check_operator_pin(engine: Eng<'_>, pin: String) -> Cmd<bool> {
    Ok(engine.check_operator_pin(&pin))
}

#[tauri::command]
pub async fn operator_select_product(engine: Eng<'_>, id: String) -> Cmd<OperatorSetup> {
    blocking(&engine, move |e| e.operator_select_product(&id, MANUAL)).await
}

#[tauri::command]
pub async fn operator_run(engine: Eng<'_>) -> Cmd<Vec<WorkerInfo>> {
    offload(
        &engine,
        move |e| async move { e.operator_run(MANUAL).await },
    )
    .await
}

#[tauri::command]
pub async fn operator_stop(engine: Eng<'_>) -> Cmd<()> {
    offload(
        &engine,
        move |e| async move { e.operator_stop(MANUAL).await },
    )
    .await
}

#[tauri::command]
pub async fn operator_set_value(engine: Eng<'_>, var: String, value: f64) -> Cmd<()> {
    blocking(&engine, move |e| e.operator_set_value(&var, value, MANUAL)).await
}

// ───────────────────────────── production ─────────────────────────────

#[tauri::command]
pub async fn production_setup(engine: Eng<'_>) -> Cmd<ProductionSetup> {
    Ok(engine.production_setup())
}

#[tauri::command]
pub async fn set_production_setup(engine: Eng<'_>, setup: ProductionSetup) -> Cmd<ProductionSetup> {
    blocking(&engine, move |e| e.set_production_setup(setup, MANUAL)).await
}

/// `from` and `to` are milliseconds since the epoch (JavaScript numbers).
#[tauri::command]
pub async fn production_report(engine: Eng<'_>, from: f64, to: f64) -> Cmd<ProductionReport> {
    blocking(&engine, move |e| {
        Ok(e.production_report(from.max(0.0) as u64, to.max(0.0) as u64))
    })
    .await
}

#[tauri::command]
pub async fn export_production(
    engine: Eng<'_>,
    dest: String,
    table: ProductionTable,
    from: f64,
    to: f64,
    utc_offset_min: i32,
) -> Cmd<()> {
    blocking(&engine, move |e| {
        e.export_production(
            &dest,
            table,
            from.max(0.0) as u64,
            to.max(0.0) as u64,
            utc_offset_min,
            MANUAL,
        )
    })
    .await
}

#[tauri::command]
pub async fn production_find_parts(engine: Eng<'_>, text: String) -> Cmd<Vec<ProductionPart>> {
    blocking(&engine, move |e| Ok(e.production_find_parts(&text))).await
}

#[tauri::command]
pub async fn production_picture(engine: Eng<'_>, path: String) -> Cmd<String> {
    blocking(&engine, move |e| e.production_picture(&path)).await
}

#[tauri::command]
pub async fn clear_production(engine: Eng<'_>) -> Cmd<()> {
    blocking(&engine, move |e| e.clear_production(MANUAL)).await
}

// ───────────────────────────── line connection ─────────────────────────────

#[tauri::command]
pub async fn line_setup(engine: Eng<'_>) -> Cmd<LineSetup> {
    Ok(engine.line_setup())
}

#[tauri::command]
pub async fn set_line_setup(engine: Eng<'_>, setup: LineSetup) -> Cmd<LineSetup> {
    blocking(&engine, move |e| e.set_line_setup(setup, MANUAL)).await
}

#[tauri::command]
pub async fn line_status(engine: Eng<'_>) -> Cmd<LineStatus> {
    Ok(engine.line_status())
}

/// Files of the project and of the app that are damaged or cannot be saved.
#[tauri::command]
pub async fn file_problems(engine: Eng<'_>) -> Cmd<Vec<FileProblem>> {
    blocking(&engine, move |e| Ok(e.file_problems())).await
}

/// Someone has seen that a file was damaged: it leaves the list, the copy stays.
#[tauri::command]
pub async fn file_problem_seen(engine: Eng<'_>, id: String) -> Cmd<()> {
    blocking(&engine, move |e| e.file_problem_seen(&id, MANUAL)).await
}

/// Open, move or close the PLC door. Only this command changes it: `set_settings` does not.
#[tauri::command]
pub async fn set_line_settings(engine: Eng<'_>, line: LineSettings) -> Cmd<Settings> {
    engine.set_line_settings(line, MANUAL).await
}

#[tauri::command]
pub async fn set_device_signals(
    engine: Eng<'_>,
    id: DeviceId,
    table: SignalTable,
) -> Cmd<DeviceInfo> {
    engine.set_device_signals(&id, table, MANUAL).await
}

// ───────────────────────────── variables ─────────────────────────────

#[tauri::command]
pub async fn list_vars(engine: Eng<'_>, prefix: Option<String>) -> Cmd<Vec<VarEntry>> {
    Ok(engine.list_vars(prefix))
}

#[tauri::command]
pub async fn set_var(
    engine: Eng<'_>,
    name: String,
    value: VarValue,
    persistent: bool,
    robot: Option<DeviceId>,
) -> Cmd<()> {
    blocking(&engine, move |e| {
        e.set_var_taught(&name, value, persistent, robot, MANUAL)
    })
    .await
}

#[tauri::command]
pub async fn rename_point(
    engine: Eng<'_>,
    old: String,
    new: String,
    updated_at: u64,
    point: Point3,
) -> Cmd<usize> {
    blocking(&engine, move |e| {
        e.rename_point(&old, &new, updated_at, point, MANUAL)
    })
    .await
}

#[tauri::command]
pub async fn delete_var(engine: Eng<'_>, name: String) -> Cmd<()> {
    blocking(&engine, move |e| e.delete_var(&name, MANUAL)).await
}

// ───────────────────────────── project ─────────────────────────────

#[tauri::command]
pub async fn project_info(engine: Eng<'_>) -> Cmd<ProjectInfo> {
    Ok(engine.project_info())
}

#[tauri::command]
pub async fn recent_projects(engine: Eng<'_>) -> Cmd<Vec<RecentProject>> {
    Ok(engine.recent_projects())
}

#[tauri::command]
pub async fn new_project(
    engine: Eng<'_>,
    name: String,
    parent_dir: Option<String>,
) -> Cmd<ProjectInfo> {
    offload(&engine, move |e| async move {
        e.new_project(&name, parent_dir, MANUAL).await
    })
    .await
}

#[tauri::command]
pub async fn open_project(engine: Eng<'_>, path: String) -> Cmd<ProjectInfo> {
    offload(&engine, move |e| async move {
        e.open_project(&path, MANUAL).await
    })
    .await
}

#[tauri::command]
pub async fn export_project(engine: Eng<'_>, dest: String) -> Cmd<()> {
    blocking(&engine, move |e| e.export_project(&dest, MANUAL)).await
}

#[tauri::command]
pub async fn connect_project_devices(engine: Eng<'_>) -> Cmd<Vec<DeviceReconnect>> {
    offload(&engine, move |e| async move {
        e.connect_project_devices(MANUAL).await
    })
    .await
}

#[tauri::command]
pub async fn rename_project(engine: Eng<'_>, name: String) -> Cmd<ProjectInfo> {
    blocking(&engine, move |e| e.rename_project(&name, MANUAL)).await
}

#[tauri::command]
pub async fn get_layout(engine: Eng<'_>) -> Cmd<Option<serde_json::Value>> {
    Ok(engine.get_layout())
}

#[tauri::command]
pub async fn set_layout(engine: Eng<'_>, layout: serde_json::Value) -> Cmd<()> {
    blocking(&engine, move |e| e.set_layout(layout, MANUAL)).await
}

// ───────────────────────────── vision ─────────────────────────────

#[tauri::command]
pub async fn vision_state(engine: Eng<'_>) -> Cmd<VisionState> {
    // Listing cameras asks the operating system: not on a runtime worker.
    blocking(&engine, |e| Ok(e.vision_state())).await
}

#[tauri::command]
pub fn vision_detectors(engine: Eng<'_>) -> ExternalState {
    engine.vision_detectors()
}

/// The operator allows the start command of a job's detector on this computer. Only here,
/// in the app: AI control has no such tool.
#[tauri::command]
pub async fn vision_allow_detector(engine: Eng<'_>, job: String) -> Cmd<ExternalState> {
    blocking(&engine, move |e| e.vision_allow_detector(&job, MANUAL)).await
}

/// A detector to start from, written into the project folder and started. Only here, in the
/// app: AI control has no such tool.
#[tauri::command]
pub async fn vision_create_detector(engine: Eng<'_>, job: String) -> Cmd<VisionJob> {
    blocking(&engine, move |e| e.vision_create_detector(&job, MANUAL)).await
}

/// The picture a job's detector would get now, saved in the project to try a detector on.
/// Only here, in the app.
#[tauri::command]
pub async fn vision_save_detector_sample(engine: Eng<'_>, job: String) -> Cmd<String> {
    engine.vision_save_detector_sample(&job, MANUAL).await
}

#[tauri::command]
pub async fn vision_run_detector(engine: Eng<'_>, job: String, on: bool) -> Cmd<ExternalState> {
    blocking(&engine, move |e| e.vision_run_detector(&job, on, MANUAL)).await
}

#[tauri::command]
pub async fn vision_save_job(engine: Eng<'_>, job: VisionJob) -> Cmd<VisionJob> {
    blocking(&engine, move |e| e.vision_save_job(job, MANUAL)).await
}

#[tauri::command]
pub async fn vision_delete_job(engine: Eng<'_>, id: String) -> Cmd<()> {
    blocking(&engine, move |e| e.vision_delete_job(&id, MANUAL)).await
}

#[tauri::command]
pub async fn vision_set_calibration(
    engine: Eng<'_>,
    camera: String,
    calibration: Calibration,
) -> Cmd<Calibration> {
    blocking(&engine, move |e| {
        e.vision_set_calibration(&camera, calibration, MANUAL)
    })
    .await
}

#[tauri::command]
pub async fn vision_frame(
    engine: Eng<'_>,
    job: String,
    options: Option<FrameOptions>,
) -> Cmd<VisionFrame> {
    engine.vision_frame(&job, options.unwrap_or_default()).await
}

#[tauri::command]
pub async fn vision_teach(engine: Eng<'_>, job: String, sample: TeachBox) -> Cmd<TeachProposal> {
    engine.vision_teach(&job, sample).await
}

#[tauri::command]
pub async fn vision_learn_check(
    engine: Eng<'_>,
    job: String,
    part: u32,
    check: u32,
    at: Option<[f64; 2]>,
) -> Cmd<VisionJob> {
    engine
        .vision_learn_check(&job, part, check, at, MANUAL)
        .await
}

#[tauri::command]
pub async fn vision_add_kind_example(
    engine: Eng<'_>,
    job: String,
    part: u32,
    kind: String,
    at: [f64; 2],
) -> Cmd<VisionJob> {
    engine
        .vision_add_kind_example(&job, part, &kind, at, MANUAL)
        .await
}

#[tauri::command]
pub async fn vision_train_kinds(engine: Eng<'_>, job: String, part: u32) -> Cmd<VisionJob> {
    engine.vision_train_kinds(&job, part, MANUAL).await
}

#[tauri::command]
pub async fn vision_practice_layout(engine: Eng<'_>) -> Cmd<u64> {
    blocking(&engine, move |e| e.vision_practice_layout(MANUAL)).await
}

#[tauri::command]
pub async fn vision_detect(engine: Eng<'_>, job: String) -> Cmd<Detection> {
    engine.vision_detect(&job).await
}

// One flag per practice, as the window sends them.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn vision_practice(
    engine: Eng<'_>,
    belt: Option<bool>,
    checks: Option<bool>,
    codes: Option<bool>,
    shiny: Option<bool>,
    bin: Option<bool>,
    text: Option<bool>,
    wide: Option<bool>,
    kinds: Option<bool>,
) -> Cmd<VisionJob> {
    let belt = belt.unwrap_or(false);
    if kinds.unwrap_or(false) {
        return blocking(&engine, move |e| e.vision_practice_kinds(MANUAL)).await;
    }
    if wide.unwrap_or(false) {
        return blocking(&engine, move |e| e.vision_practice_wide(MANUAL)).await;
    }
    if text.unwrap_or(false) {
        return blocking(&engine, move |e| e.vision_practice_text(MANUAL)).await;
    }
    if bin.unwrap_or(false) {
        return blocking(&engine, move |e| e.vision_practice_bin(MANUAL)).await;
    }
    if shiny.unwrap_or(false) {
        return blocking(&engine, move |e| e.vision_practice_shiny(MANUAL)).await;
    }
    if codes.unwrap_or(false) {
        return blocking(&engine, move |e| e.vision_practice_codes(MANUAL)).await;
    }
    if checks.unwrap_or(false) {
        return blocking(&engine, move |e| e.vision_practice_checks(MANUAL)).await;
    }
    blocking(&engine, move |e| e.vision_practice(belt, MANUAL)).await
}

#[tauri::command]
pub async fn vision_depth_point(engine: Eng<'_>, job: String, pixel: [f64; 2]) -> Cmd<[f64; 3]> {
    blocking(&engine, move |e| e.vision_depth_point(&job, pixel)).await
}

#[tauri::command]
pub async fn vision_find_board(
    engine: Eng<'_>,
    camera: String,
    spec: BoardSpec,
) -> Cmd<BoardCalibration> {
    engine.vision_find_board(&camera, spec).await
}

#[tauri::command]
pub async fn vision_measure_belt(
    engine: Eng<'_>,
    job: String,
    seconds: Option<f64>,
) -> Cmd<BeltMeasurement> {
    engine
        .vision_measure_belt(&job, seconds.unwrap_or(3.0))
        .await
}

#[tauri::command]
pub async fn vision_belt_position(engine: Eng<'_>, job: String) -> Cmd<Option<f64>> {
    engine.vision_belt_position(&job).await
}

#[tauri::command]
pub async fn tracked_objects(engine: Eng<'_>, robot: Option<String>) -> Cmd<Vec<TrackedList>> {
    Ok(engine.tracked_objects(robot.as_deref()))
}

#[tauri::command]
pub async fn cell_layout(engine: Eng<'_>, robot: Option<String>) -> Cmd<CellLayout> {
    Ok(engine.cell_layout(robot.as_deref()))
}

#[tauri::command]
pub async fn practice_world(engine: Eng<'_>) -> Cmd<PracticeWorld> {
    Ok(engine.practice_world())
}

#[tauri::command]
pub async fn practice_world_reset(engine: Eng<'_>) -> Cmd<PracticeWorld> {
    engine.practice_world_reset(MANUAL)
}

#[tauri::command]
pub async fn vision_practice_board(engine: Eng<'_>, on: bool) -> Cmd<VisionState> {
    blocking(&engine, move |e| e.vision_practice_board(on, MANUAL)).await
}

#[tauri::command]
pub async fn vision_add_practice_part(
    engine: Eng<'_>,
    name: String,
    glb_base64: String,
) -> Cmd<VisionState> {
    blocking(&engine, move |e| {
        e.vision_add_practice_part(&name, &glb_base64, MANUAL)
    })
    .await
}

#[tauri::command]
pub async fn vision_remove_practice_part(engine: Eng<'_>, id: String) -> Cmd<VisionState> {
    blocking(&engine, move |e| e.vision_remove_practice_part(&id, MANUAL)).await
}

#[tauri::command]
pub async fn vision_practice_part_file(engine: Eng<'_>, id: String) -> Cmd<String> {
    blocking(&engine, move |e| e.vision_practice_part_file(&id)).await
}

#[tauri::command]
pub async fn vision_practice_part_top(engine: Eng<'_>, id: String) -> Cmd<String> {
    blocking(&engine, move |e| e.vision_practice_part_top(&id)).await
}

#[tauri::command]
pub async fn vision_find_cameras(engine: Eng<'_>) -> Cmd<VisionState> {
    engine.vision_find_cameras().await
}

#[tauri::command]
pub async fn vision_set_camera_settings(
    engine: Eng<'_>,
    settings: CameraSettings,
) -> Cmd<VisionState> {
    blocking(&engine, move |e| {
        e.vision_set_camera_settings(settings, MANUAL)
    })
    .await
}

#[tauri::command]
pub async fn vision_camera_take_address(engine: Eng<'_>, camera: String) -> Cmd<VisionState> {
    engine.vision_camera_take_address(&camera, MANUAL).await
}

#[tauri::command]
pub async fn vision_step_folder(engine: Eng<'_>, camera: String, by: i64) -> Cmd<VisionState> {
    blocking(&engine, move |e| e.vision_step_folder(&camera, by, MANUAL)).await
}

// ───────────────────────────── plugins ─────────────────────────────

#[tauri::command]
pub async fn plugin_list(engine: Eng<'_>) -> Cmd<Vec<PluginInfo>> {
    blocking(&engine, |e| Ok(e.plugin_list())).await
}

#[tauri::command]
pub async fn plugin_inspect(engine: Eng<'_>, path: String) -> Cmd<PluginPreview> {
    blocking(&engine, move |e| e.plugin_inspect(&path)).await
}

#[tauri::command]
pub async fn plugin_install(engine: Eng<'_>, path: String) -> Cmd<PluginInfo> {
    blocking(&engine, move |e| e.plugin_install(&path, MANUAL)).await
}

#[tauri::command]
pub async fn plugin_set_enabled(engine: Eng<'_>, id: String, enabled: bool) -> Cmd<PluginInfo> {
    blocking(&engine, move |e| e.plugin_set_enabled(&id, enabled, MANUAL)).await
}

#[tauri::command]
pub async fn plugin_uninstall(engine: Eng<'_>, id: String) -> Cmd<()> {
    blocking(&engine, move |e| e.plugin_uninstall(&id, MANUAL)).await
}

/// What the plugin store offers; with `refresh`, its list is read again first.
#[tauri::command]
pub async fn plugin_store(engine: Eng<'_>, refresh: bool) -> Cmd<PluginStoreView> {
    engine.plugin_store(refresh).await
}

/// Fetch a plugin of the store and say what installing it would grant.
#[tauri::command]
pub async fn plugin_store_inspect(engine: Eng<'_>, id: String) -> Cmd<PluginPreview> {
    engine.plugin_store_inspect(&id).await
}

#[tauri::command]
pub async fn plugin_store_install(engine: Eng<'_>, id: String) -> Cmd<PluginInfo> {
    engine.plugin_store_install(&id, MANUAL).await
}

/// A call from the page of plugin `id`, passed on by the frame that shows it. The engine
/// checks the plugin's permissions.
#[tauri::command]
pub async fn plugin_call(
    engine: Eng<'_>,
    id: String,
    method: String,
    params: serde_json::Value,
) -> Cmd<serde_json::Value> {
    engine.plugin_call(&id, &method, params, MANUAL).await
}

/// The person at the computer lets plugin `id` control the cell, or not (off again whenever
/// the app starts).
#[tauri::command]
pub async fn plugin_set_control(engine: Eng<'_>, id: String, on: bool) -> Cmd<PluginInfo> {
    blocking(&engine, move |e| e.plugin_set_control(&id, on, MANUAL)).await
}

/// Developer mode: plugins with a helper program may be installed from a file.
#[tauri::command]
pub async fn plugin_set_developer_mode(engine: Eng<'_>, on: bool) -> Cmd<Settings> {
    blocking(&engine, move |e| e.plugin_set_developer_mode(on, MANUAL)).await
}

// ───────────────────────────── registration ─────────────────────────────

/// Declares the command list once: the invoke handler and [`NAMES`] cannot disagree.
macro_rules! registered {
    ($($name:ident),* $(,)?) => {
        /// Every registered command. A test compares this with `src/api/commands.ts`.
        #[cfg(test)]
        pub const NAMES: &[&str] = &[$(stringify!($name)),*];

        fn registered<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
            tauri::generate_handler![$($name),*]
        }
    };
}

/// The invoke handler for [`tauri::Builder::invoke_handler`]: asks the one table of rights
/// (`deltax_core::policy`), then makes the call.
pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    let make = registered::<R>();
    move |invoke| {
        let role = invoke
            .message
            .webview_ref()
            .try_state::<LocalRole>()
            .map_or(Role::Engineer, |role| role.role());
        match policy::may(&Caller::Window(role), invoke.message.command()) {
            Ok(()) => make(invoke),
            Err(refused) => {
                invoke.resolver.reject(refused);
                true
            }
        }
    }
}

registered![
    wait_until_ready,
    subscribe_events,
    unsubscribe_events,
    app_info,
    check_update,
    install_update,
    get_settings,
    set_settings,
    mcp_status,
    mcp_set_enabled,
    mcp_set_allow_control,
    mcp_set_port,
    mcp_regenerate_token,
    mcp_tools,
    access_status,
    access_unlock,
    access_lock,
    access_set_password,
    remote_status,
    remote_set_enabled,
    remote_set_port,
    remote_start_pairing,
    remote_cancel_pairing,
    remote_remove_device,
    remote_set_grants,
    list_ports,
    list_profiles,
    probe,
    scan_devices,
    list_devices,
    add_device,
    update_device,
    remove_device,
    connect_device,
    disconnect_device,
    quick_connect,
    start_demo,
    review_elbot_home,
    save_elbot_home,
    send_command,
    send_command_wait,
    command_status,
    device_action,
    jog_start,
    jog_pulse,
    jog_stop,
    follow_start,
    follow_target,
    follow_stop,
    phone_link_open,
    phone_link_close,
    phone_offer_take,
    phone_answer_put,
    phone_pose,
    vision_home,
    export_home_board,
    phone_camera_teach,
    phone_cameras,
    phone_camera_forget,
    phone_sheet_svg,
    stop_device,
    stop_all,
    log_query,
    log_clear,
    cell_state,
    cell_reset_fault,
    cell_recover_device,
    gscript_validate,
    dry_run,
    gscript_reference,
    list_programs,
    get_program,
    create_program,
    import_program,
    save_program,
    set_program_device,
    set_program_check,
    rename_program,
    delete_program,
    list_workers,
    run_program,
    finish_program,
    stop_program,
    stop_all_programs,
    project_start_list,
    set_project_start_list,
    run_project,
    operator_setup,
    set_operator_setup,
    set_operator_pin,
    check_operator_pin,
    operator_select_product,
    operator_run,
    operator_stop,
    operator_set_value,
    production_setup,
    set_production_setup,
    production_report,
    export_production,
    production_find_parts,
    production_picture,
    clear_production,
    line_setup,
    set_line_setup,
    line_status,
    file_problems,
    file_problem_seen,
    set_line_settings,
    set_device_signals,
    list_vars,
    set_var,
    rename_point,
    delete_var,
    project_info,
    recent_projects,
    new_project,
    open_project,
    rename_project,
    export_project,
    connect_project_devices,
    get_layout,
    set_layout,
    vision_state,
    vision_detectors,
    vision_allow_detector,
    vision_create_detector,
    vision_save_detector_sample,
    vision_run_detector,
    vision_save_job,
    vision_delete_job,
    vision_set_calibration,
    vision_frame,
    vision_teach,
    vision_learn_check,
    vision_add_kind_example,
    vision_train_kinds,
    vision_practice_layout,
    vision_detect,
    vision_practice,
    vision_depth_point,
    vision_find_board,
    vision_practice_board,
    vision_measure_belt,
    vision_belt_position,
    tracked_objects,
    cell_layout,
    practice_world,
    practice_world_reset,
    vision_find_cameras,
    vision_set_camera_settings,
    vision_add_practice_part,
    vision_remove_practice_part,
    vision_practice_part_file,
    vision_practice_part_top,
    vision_step_folder,
    vision_camera_take_address,
    plugin_list,
    plugin_inspect,
    plugin_install,
    plugin_set_enabled,
    plugin_uninstall,
    plugin_store,
    plugin_store_inspect,
    plugin_store_install,
    plugin_call,
    plugin_set_control,
    plugin_set_developer_mode,
];

#[cfg(test)]
mod tests;
