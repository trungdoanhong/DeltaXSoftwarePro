//! The HTTP side of the remote door.
//!
//! | Request | Who | What |
//! |---|---|---|
//! | `GET /api/hello` | anyone | the app's name and version, and whether this browser is paired |
//! | `POST /api/pair` `{code, name}` | anyone with the code | pairs the browser: sets its cookie |
//! | `POST /api/lan-operator` | configured local network | opens an in-memory browser session |
//! | `POST /api/call` `{name, args}` | paired or LAN session | one call of the frontend contract |
//! | `GET /api/events` | paired or LAN session | the core's events, in batches (server-sent events) |
//! | `POST /api/forget` | paired or LAN session | forgets this browser |
//! | `GET /phone` | anyone | the page a phone's page opens to connect (stage 39) |
//! | `GET /phone/sheet.svg?square=` | anyone | the Delta X sheet to print, at true size |
//! | `POST /api/phone/offer?code=` | anyone with the phone link's code | a phone's WebRTC offer |
//! | `GET /api/phone/answer?code=&id=` | anyone with the phone link's code | the window's answer |
//! | `GET /…` | anyone | the interface itself (the same files the app's window shows) |
//!
//! Security, as far as plain HTTP on a local network goes:
//! - calls and events require the cookie of a paired browser or a temporary LAN
//!   session; the cookie is `HttpOnly` (a script cannot read it) and
//!   `SameSite=Strict`, and a request whose `Origin` is not this server is refused, so
//!   another web page cannot call the door with the browser's cookie;
//! - a paired browser is an operator. It becomes an engineer with the engineer password,
//!   for [`ENGINEER_MS`], in memory only: after a restart everyone is an operator again;
//! - every call has a row in the one table of rights (`deltax_core::policy`), asked here.
//!
//! What it does not do: encrypt. Anyone who can listen on the network can read the traffic,
//! the password included. The door is for a network you trust, not for the internet.

mod lan;
mod pendant;
mod wifi;

use crate::dispatch::{self, arg, reply};
use crate::store::Store;
use crate::{Asset, Assets};
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use deltax_core::policy::{self, needs_engineer, Caller};
use deltax_core::{
    now_ms, AccessDoor, AccessStatus, CoreEvent, DeviceGrant, Engine, Error, ErrorCode,
    PairedDevice, PairingCode, PairingLink, RemoteStatus, Result, Role,
};
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;

pub(crate) const COOKIE: &str = "dx_remote";
/// A browser stays paired this long without being asked again (the cookie's life).
const COOKIE_MAX_AGE_S: u64 = 365 * 24 * 3600;
/// How long a browser stays an engineer after the password.
pub(crate) const ENGINEER_MS: u64 = 8 * 3600 * 1000;
/// The largest request body: a long program is well below it.
const MAX_BODY: usize = 16 * 1024 * 1024;
/// How long the first event of a batch waits for company.
const FLUSH_INTERVAL: Duration = Duration::from_millis(40);
const MAX_BATCH: usize = 500;
/// A wrong pairing code is answered this late.
const WRONG_CODE_DELAY: Duration = Duration::from_millis(400);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

struct EngineerSession {
    until: u64,
    /// At most one outstanding review per browser. Locking discards it.
    elbot: Option<ElbotConfirmation>,
}

struct ElbotConfirmation {
    nonce: String,
    device: String,
    review: deltax_core::ElbotReview,
}

/// What the door knows, shared by every request.
pub(crate) struct Door {
    pub engine: Arc<Engine>,
    pub store: Store,
    lan: lan::Lan,
    pub assets: Assets,
    pub headless: bool,
    /// Paired browser id → authenticated engineer session.
    engineers: Mutex<HashMap<String, EngineerSession>>,
    /// Only a locally granted pairing may pulse or end its own operator Jog.
    pendant_hold: tokio::sync::Mutex<Option<(String, u64)>>,
    /// An Operator's one-use release review never creates an Engineer session.
    motor_review: Mutex<Option<(String, ElbotConfirmation)>>,
    /// The code this process made, to show it again while it waits.
    shown: Mutex<Option<PairingCode>>,
    /// The port the door listens on, while it does.
    listening: Mutex<Option<u16>>,
    last_error: Mutex<Option<String>>,
}

impl Door {
    pub fn new(engine: Arc<Engine>, assets: Assets, headless: bool) -> Self {
        let store = Store::load(engine.data_dir());
        let lan = lan::Lan::load(engine.data_dir(), headless);
        store.take_over_right_files();
        Self {
            engine,
            store,
            lan,
            assets,
            headless,
            engineers: Mutex::new(HashMap::new()),
            pendant_hold: tokio::sync::Mutex::new(None),
            motor_review: Mutex::new(None),
            shown: Mutex::new(None),
            listening: Mutex::new(None),
            last_error: Mutex::new(None),
        }
    }

    pub fn set_listening(&self, port: Option<u16>, error: Option<String>) {
        *self.listening.lock() = port;
        *self.last_error.lock() = error;
    }

    /// The door as it is now. `with_code`: for an engineer, who may see the waiting code.
    pub fn status(&self, with_code: bool) -> RemoteStatus {
        let settings = self.engine.get_settings().remote;
        let listening = *self.listening.lock();
        let port = listening.unwrap_or(settings.port);
        let waiting = self.store.pairing_expires();
        let mut shown = self.shown.lock();
        if shown
            .as_ref()
            .is_some_and(|code| Some(code.expires_at) != waiting)
        {
            // Used, cancelled, too old, or replaced by another process.
            *shown = None;
        }
        let urls = if listening.is_some() {
            addresses(port)
        } else {
            Vec::new()
        };
        let pairing = shown.clone().filter(|_| with_code).map(|mut waiting| {
            waiting.links = pairing_links(&urls, &waiting.code);
            waiting
        });
        RemoteStatus {
            enabled: self.headless || settings.enabled,
            running: listening.is_some(),
            port,
            urls,
            last_error: self.last_error.lock().clone(),
            devices: self.store.devices(),
            pairing,
            headless: self.headless,
        }
    }

    pub fn start_pairing(&self) -> Result<RemoteStatus> {
        let code = self.store.start_pairing()?;
        *self.shown.lock() = Some(code);
        Ok(self.status(true))
    }

    pub fn cancel_pairing(&self) -> Result<RemoteStatus> {
        self.store.cancel_pairing()?;
        *self.shown.lock() = None;
        Ok(self.status(true))
    }

    pub fn remove_device(&self, id: &str) -> Result<RemoteStatus> {
        self.store.remove_device(id)?;
        self.engineers.lock().remove(id);
        self.forget_motor_review(id);
        Ok(self.status(true))
    }

    /// Give a paired device these extra rights, and take the others away. What it reviewed
    /// before does not count any more; a jog it holds ends with its next pulse.
    pub fn set_grants(&self, id: &str, grants: Vec<DeviceGrant>) -> Result<RemoteStatus> {
        self.store.set_grants(id, grants)?;
        self.forget_reviews(id);
        tracing::info!(id, grants = ?self.store.grants(id), "extra rights changed");
        Ok(self.status(true))
    }

    /// Whether `device` may make the call `name` now. Not to be asked while `engineers` is
    /// locked.
    fn may(&self, device: &PairedDevice, name: &str) -> Result<()> {
        let caller = Caller::Paired {
            role: self.role_of(device),
            grants: &self.store.grants(&device.id),
        };
        policy::may(&caller, name)
    }

    /// Throw away every review `id` waits to confirm.
    fn forget_reviews(&self, id: &str) {
        self.forget_motor_review(id);
        if let Some(session) = self.engineers.lock().get_mut(id) {
            session.elbot = None;
        }
    }

    fn role_of(&self, device: &PairedDevice) -> Role {
        let mut engineers = self.engineers.lock();
        match engineers.get(&device.id) {
            Some(session) if session.until > now_ms() => Role::Engineer,
            Some(_) => {
                engineers.remove(&device.id);
                Role::Operator
            }
            None => Role::Operator,
        }
    }

    fn access(&self, device: &PairedDevice) -> AccessStatus {
        AccessStatus {
            door: AccessDoor::Remote,
            role: self.role_of(device),
            has_password: self.engine.access_has_password(),
            device: Some(device.name.clone()),
        }
    }
}

/// The link in a pairing picture. The code is after the `#`, which a browser keeps to itself:
/// it is in no request, so in no log. `?pair` asks for the pairing screen where a browser on
/// this network would become an operator without it.
fn pairing_links(urls: &[String], code: &str) -> Vec<PairingLink> {
    urls.iter()
        .filter_map(|url| {
            Some(PairingLink {
                qr_svg: deltax_core::phone::qr_svg(&format!("{url}/?pair#pair={code}"))?,
                url: url.clone(),
            })
        })
        .collect()
}

/// The address this computer uses towards other networks. Nothing is sent: connecting a UDP
/// socket only picks the route.
fn route_address() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) => Some(ip),
        std::net::IpAddr::V6(_) => None,
    }
}

/// The address a phone in the same room most likely reaches first: the network this computer
/// goes out by, then the others, and last those of a VPN (100.64.0.0/10), which need the VPN
/// on the phone too.
fn likeliest_first(found: &mut Vec<Ipv4Addr>, route: Option<Ipv4Addr>) {
    let vpn = |ip: &Ipv4Addr| ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64;
    found.sort_by_key(|ip| (vpn(ip), Some(*ip) != route, *ip));
    found.dedup();
}

/// `http://<address>:<port>` for every network this computer is on, the likeliest first.
fn addresses(port: u16) -> Vec<String> {
    let mut found: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|interface| !interface.is_loopback())
        .filter_map(|interface| match interface.ip() {
            std::net::IpAddr::V4(ip) if !ip.is_link_local() => Some(ip),
            _ => None,
        })
        .collect();
    likeliest_first(&mut found, route_address());
    found
        .into_iter()
        .map(|ip| format!("http://{ip}:{port}"))
        .collect()
}

// ───────────────────────────── the server ─────────────────────────────

/// A running door. Dropping it stops it without waiting.
pub(crate) struct Server {
    port: u16,
    cancel: CancellationToken,
    task: Option<JoinHandle<()>>,
}

impl Server {
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Stop accepting connections, end the event streams and free the port.
    pub async fn shutdown(mut self) {
        self.cancel.cancel();
        if let Some(mut task) = self.task.take() {
            if tokio::time::timeout(SHUTDOWN_GRACE, &mut task)
                .await
                .is_err()
            {
                task.abort();
                let _ = task.await;
            }
        }
        tracing::info!(port = self.port, "remote door closed");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

pub(crate) fn router(door: Arc<Door>, cancel: CancellationToken) -> axum::Router {
    axum::Router::new()
        .route("/api/hello", get(hello))
        .route("/api/lan-operator", post(lan::enter))
        .route("/api/pair", post(pair))
        .route("/api/call", post(call))
        .route("/api/events", get(events))
        .route("/api/forget", post(forget))
        .route("/phone", get(phone_page))
        .route("/phone/sheet.svg", get(phone_sheet))
        .route("/api/phone/offer", post(phone_offer))
        .route("/api/phone/answer", get(phone_answer))
        .fallback(asset)
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(Arc::new(Shared { door, cancel }))
}

struct Shared {
    door: Arc<Door>,
    /// Ends the event streams when the door closes.
    cancel: CancellationToken,
}

type Ctx = State<Arc<Shared>>;

/// Listen on every network of this computer (`port` 0: any free port, for tests).
pub(crate) async fn serve(door: Arc<Door>, port: u16) -> std::io::Result<Server> {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await?;
    let addr: SocketAddr = listener.local_addr()?;
    let cancel = CancellationToken::new();
    let app = router(door, cancel.clone());
    let stop = cancel.clone();
    let task = tokio::spawn(async move {
        let served = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move { stop.cancelled().await })
        .await;
        if let Err(e) = served {
            tracing::warn!("remote door ended: {e}");
        }
    });
    tracing::info!(%addr, "remote door open");
    Ok(Server {
        port: addr.port(),
        cancel,
        task: Some(task),
    })
}

// ───────────────────────────── answers ─────────────────────────────

fn json_response(status: StatusCode, body: &Value) -> Response {
    let mut response = (status, body.to_string()).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn error_response(status: StatusCode, error: &Error) -> Response {
    let body = serde_json::to_value(error).unwrap_or_else(|_| json!({ "code": "internal" }));
    json_response(status, &body)
}

fn not_paired() -> Response {
    error_response(
        StatusCode::UNAUTHORIZED,
        &Error::new(
            ErrorCode::PermissionDenied,
            "This browser is not paired with the app.",
        ),
    )
}

fn refused(error: &Error) -> Response {
    let status = match error.code {
        ErrorCode::PermissionDenied => StatusCode::FORBIDDEN,
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    error_response(status, error)
}

fn cookie_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, value)| value)
}

fn paired(door: &Door, headers: &HeaderMap) -> Option<PairedDevice> {
    door.store.device_for(cookie_token(headers)?)
}

/// A browser sends `Origin` with every request that changes something. It must be this
/// server: another page must not use the browser's cookie. A client that is not a browser
/// sends none, and has no cookie to steal.
fn same_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let (Ok(origin), Some(Ok(host))) = (
        origin.to_str(),
        headers.get(header::HOST).map(HeaderValue::to_str),
    ) else {
        return false;
    };
    origin
        .strip_prefix("http://")
        .is_some_and(|authority| authority.eq_ignore_ascii_case(host))
}

fn cross_origin() -> Response {
    error_response(
        StatusCode::FORBIDDEN,
        &Error::new(
            ErrorCode::PermissionDenied,
            "The request came from another web page.",
        ),
    )
}

// ───────────────────────────── a phone's link (stage 39) ─────────────────────────────

/// One `name=value` of the query (codes and ids: no escapes to undo).
fn query_value<'a>(uri: &'a Uri, name: &str) -> Option<&'a str> {
    uri.query()?
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}

async fn phone_page() -> Response {
    let mut response = (StatusCode::OK, include_str!("phone.html")).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

async fn phone_sheet(State(shared): Ctx, uri: Uri) -> Response {
    let square = query_value(&uri, "square")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(24.0);
    match shared.door.engine.phone_sheet_svg(square) {
        Ok(svg) => {
            let mut response = (StatusCode::OK, svg).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("image/svg+xml"),
            );
            response
        }
        Err(e) => refused(&e),
    }
}

async fn phone_offer(State(shared): Ctx, headers: HeaderMap, uri: Uri, body: Bytes) -> Response {
    if !same_origin(&headers) {
        return cross_origin();
    }
    let code = query_value(&uri, "code").unwrap_or_default();
    let sdp = String::from_utf8_lossy(&body);
    match shared.door.engine.phone_offer_put(code, &sdp) {
        Ok(id) => json_response(StatusCode::OK, &json!({ "id": id })),
        Err(e) => refused(&e),
    }
}

async fn phone_answer(State(shared): Ctx, uri: Uri) -> Response {
    let code = query_value(&uri, "code").unwrap_or_default();
    let id = query_value(&uri, "id")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    match shared.door.engine.phone_answer_get(code, id) {
        Ok(Some(sdp)) => {
            let mut response = (StatusCode::OK, sdp).into_response();
            let headers = response.headers_mut();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => refused(&e),
    }
}

fn body_object(body: &Bytes) -> Result<Map<String, Value>> {
    if body.is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(Error::invalid("The request must be a JSON object.")),
        Err(e) => Err(Error::invalid(format!("The request is not JSON: {e}"))),
    }
}

fn session_cookie(token: &str, max_age: u64) -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{COOKIE}={token}; Max-Age={max_age}; Path=/; HttpOnly; SameSite=Strict"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static(""))
}

// ───────────────────────────── handlers ─────────────────────────────

async fn hello(
    State(shared): Ctx,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let info = shared.door.engine.app_info();
    json_response(
        StatusCode::OK,
        &json!({
            "app": "Delta X Software Pro",
            "version": info.version,
            "paired": paired(&shared.door, &headers).is_some(),
            "lanOperator": shared.door.lan_peer(peer, &headers).is_some(),
        }),
    )
}

async fn pair(State(shared): Ctx, headers: HeaderMap, body: Bytes) -> Response {
    if !same_origin(&headers) {
        return cross_origin();
    }
    let door = &shared.door;
    let outcome = body_object(&body).and_then(|mut raw| {
        let code: String = arg(&mut raw, "code")?;
        let name: Option<String> = arg(&mut raw, "name")?;
        door.store.pair(&code, name.as_deref().unwrap_or_default())
    });
    match outcome {
        Ok((device, token)) => {
            tracing::info!(device = %device.name, id = %device.id, "a browser was paired");
            let mut response = json_response(
                StatusCode::OK,
                &serde_json::to_value(door.access(&device)).unwrap_or(Value::Null),
            );
            response
                .headers_mut()
                .insert(header::SET_COOKIE, session_cookie(&token, COOKIE_MAX_AGE_S));
            response
        }
        Err(error) => {
            if error.code == ErrorCode::PermissionDenied {
                tokio::time::sleep(WRONG_CODE_DELAY).await;
            }
            refused(&error)
        }
    }
}

async fn forget(
    State(shared): Ctx,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if !same_origin(&headers) {
        return cross_origin();
    }
    let Some(device) = shared.door.browser(peer, &headers) else {
        return not_paired();
    };
    if let Err(error) = shared.door.forget_browser(&device.id) {
        return refused(&error);
    }
    tracing::info!(device = %device.name, "a browser unpaired itself");
    let mut response = json_response(StatusCode::OK, &Value::Null);
    response
        .headers_mut()
        .insert(header::SET_COOKIE, session_cookie("", 0));
    response
}

async fn call(
    State(shared): Ctx,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !same_origin(&headers) {
        return cross_origin();
    }
    let door = &shared.door;
    let Some(device) = door.browser(peer, &headers) else {
        return not_paired();
    };
    let outcome = async {
        let mut raw = body_object(&body)?;
        let name: String = arg(&mut raw, "name")?;
        let args = match raw.remove("args") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(map)) => map,
            Some(_) => return Err(Error::invalid("\"args\" must be a JSON object.")),
        };
        answer(door, &device, &name, args).await
    }
    .await;
    match outcome {
        Ok(value) => json_response(StatusCode::OK, &value),
        Err(error) => refused(&error),
    }
}

/// One call of a paired browser: check its level, then make it.
async fn answer(
    door: &Door,
    device: &PairedDevice,
    name: &str,
    mut args: Map<String, Value>,
) -> Result<Value> {
    // An operator homes the robots from the operator screen, and sends no other action.
    let homes = name == "device_action"
        && args
            .get("action")
            .and_then(|action| action.get("type"))
            .and_then(Value::as_str)
            == Some("home");
    if let Err(refused) = door.may(device, if homes { "device_action/home" } else { name }) {
        // A refused motor call uses up the review, as a wrong one does.
        if matches!(
            name,
            "pendant_hold_motors" | "pendant_review_release" | "pendant_release"
        ) {
            door.forget_reviews(&device.id);
        }
        return Err(refused);
    }
    let role = door.role_of(device);
    match name {
        "wait_until_ready" => Ok(Value::Null),
        "access_status" => reply(Ok(door.access(device))),
        "pendant_read_mode" | "pendant_output" => door.pendant_io(device, name, args).await,
        "pendant_step" => door.pendant_call(device, name, args).await,
        "jog_start" | "jog_pulse" if role != Role::Engineer => {
            door.pendant_call(device, name, args).await
        }
        "pendant_finish" => door.pendant_finish(args),
        "pendant_teach" | "pendant_connect" | "pendant_disconnect" | "pendant_dry_run"
        | "pendant_run" => door.pendant_robot(device, name, args).await,
        "pendant_hold_motors" => door.pendant_motors(device, name, args).await,
        "pendant_review_release" | "pendant_release" if role != Role::Engineer => {
            door.pendant_motors(device, name, args).await
        }
        "review_elbot_home"
        | "review_elbot_drive_reset"
        | "review_elbot_output_mode"
        | "pendant_review_release" => {
            let target: String = arg(&mut args, "device")?;
            let nonce = crate::store::random_hex(24)?;
            let mut engineers = door.engineers.lock();
            let session = engineers
                .get_mut(&device.id)
                .filter(|s| s.until > now_ms())
                .ok_or_else(needs_engineer)?;
            session.elbot = None;
            let origin = deltax_core::CommandOrigin::Api;
            let review = match name {
                "pendant_review_release" => door.engine.review_elbot_release(&target, origin)?,
                "review_elbot_drive_reset" => {
                    let fault: String = arg(&mut args, "fault")?;
                    door.engine
                        .review_elbot_drive_reset(&target, &fault, origin)?
                }
                "review_elbot_output_mode" => {
                    let mode = arg(&mut args, "mode")?;
                    door.engine
                        .review_elbot_output_mode(&target, mode, origin)?
                }
                _ => door.engine.review_elbot_home(&target, origin)?,
            };
            if !args.is_empty() {
                return Err(Error::invalid("Unexpected review arguments"));
            }
            session.elbot = Some(ElbotConfirmation {
                nonce: nonce.clone(),
                device: target,
                review,
            });
            Ok(Value::String(nonce))
        }
        "save_elbot_home" | "reset_elbot_drive" | "set_elbot_output_mode" | "pendant_release" => {
            use deltax_core::ElbotOperation;
            // Consume before awaiting the broker, including on refusal. No raw command
            // text, alternate device or client-supplied origin can enter this operation.
            let pending = {
                let mut engineers = door.engineers.lock();
                let session = engineers
                    .get_mut(&device.id)
                    .filter(|s| s.until > now_ms())
                    .ok_or_else(needs_engineer)?;
                session.elbot.take()
            };
            let target: String = arg(&mut args, "device")?;
            let nonce: String = arg(&mut args, "nonce")?;
            let confirmed: bool = arg(&mut args, "confirmed")?;
            let operation = match name {
                "pendant_release" => {
                    if !arg::<bool>(&mut args, "supported")? {
                        return Err(Error::new(
                            ErrorCode::ConfirmRequired,
                            "Support the arm first",
                        ));
                    }
                    ElbotOperation::ReleaseMotors
                }
                "set_elbot_output_mode" => ElbotOperation::SetOutputMode(arg(&mut args, "mode")?),
                "reset_elbot_drive" => ElbotOperation::ResetDrive,
                _ => ElbotOperation::SaveHome,
            };
            let pending = pending
                .filter(|p| {
                    confirmed
                        && args.is_empty()
                        && p.nonce == nonce
                        && p.device == target
                        && p.review.operation() == operation
                })
                .ok_or_else(|| {
                    Error::new(
                        ErrorCode::ConfirmRequired,
                        "Confirm the current Elbot operation first",
                    )
                })?;
            let origin = deltax_core::CommandOrigin::Api;
            match operation {
                ElbotOperation::ReleaseMotors => {
                    reply(door.engine.release_elbot(pending.review, origin).await)
                }
                ElbotOperation::SetOutputMode(mode) => reply(
                    door.engine
                        .set_elbot_output_mode(pending.review, mode, origin)
                        .await,
                ),
                ElbotOperation::ResetDrive => {
                    reply(door.engine.reset_elbot_drive(pending.review, origin).await)
                }
                ElbotOperation::SaveHome => {
                    reply(door.engine.save_elbot_home(pending.review, origin).await)
                }
            }
        }
        "access_unlock" => {
            let password: String = arg(&mut args, "password")?;
            if !door.engine.access_has_password() {
                return Err(Error::new(
                    ErrorCode::PermissionDenied,
                    "No engineer password is set yet. Set one at the computer that runs the app first.",
                ));
            }
            // Checking a password takes a moment on purpose: not on a runtime worker.
            let engine = door.engine.clone();
            let right =
                tokio::task::spawn_blocking(move || engine.access_check_password(&password))
                    .await
                    .map_err(|e| Error::internal(format!("the check stopped: {e}")))??;
            if !right {
                return Err(Error::new(
                    ErrorCode::PermissionDenied,
                    "That is not the engineer password.",
                ));
            }
            door.forget_motor_review(&device.id);
            door.engineers.lock().insert(
                device.id.clone(),
                EngineerSession {
                    until: now_ms() + ENGINEER_MS,
                    elbot: None,
                },
            );
            tracing::info!(device = %device.name, "a paired browser became engineer");
            reply(Ok(door.access(device)))
        }
        "access_lock" => {
            door.engineers.lock().remove(&device.id);
            door.forget_motor_review(&device.id);
            let mut status = reply(Ok(door.access(device)))?;
            // What the pendant shows on its screen.
            for grant in door.store.grants(&device.id) {
                let shown = match grant {
                    DeviceGrant::Jog => "pendantJog",
                    DeviceGrant::Outputs => "pendantIo",
                    DeviceGrant::Motors => "pendantMotors",
                    DeviceGrant::Teach => "pendantTeach",
                    DeviceGrant::Link => "pendantLink",
                    DeviceGrant::Programs => "pendantPrograms",
                };
                status[shown] = Value::Bool(true);
            }
            Ok(status)
        }
        "access_set_password" => {
            let current: Option<String> = arg(&mut args, "current")?;
            let next: Option<String> = arg(&mut args, "next")?;
            door.engine.access_set_password(
                current.as_deref(),
                next.as_deref(),
                deltax_core::CommandOrigin::Api,
            )?;
            if next.is_none() {
                // Without a password nobody is an engineer through this door.
                door.engineers.lock().clear();
            }
            reply(Ok(door.access(device)))
        }
        "remote_status" => reply(Ok(door.status(true))),
        "phone_link_open" => reply(
            door.engine
                .phone_link_open(&door.status(true).urls, deltax_core::CommandOrigin::Api),
        ),
        "remote_start_pairing" => reply(door.start_pairing()),
        "remote_cancel_pairing" => reply(door.cancel_pairing()),
        "remote_remove_device" => {
            let id: String = arg(&mut args, "id")?;
            reply(door.remove_device(&id))
        }
        "remote_set_grants" => {
            let id: String = arg(&mut args, "id")?;
            let grants: Vec<DeviceGrant> = arg(&mut args, "grants")?;
            reply(door.set_grants(&id, grants))
        }
        _ => dispatch::dispatch(&door.engine, name, args).await,
    }
}

async fn events(
    State(shared): Ctx,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let Some(device) = shared.door.browser(peer, &headers) else {
        return not_paired();
    };
    let (tx, rx) = mpsc::channel::<std::result::Result<Event, Infallible>>(16);
    // Subscribed before the answer: the interface loads its first snapshot afterwards and
    // misses nothing in between.
    let bus = shared.door.engine.subscribe();
    // A browser that reconnects (the phone slept, the Wi-Fi dropped) says how far it got:
    // it gets the current state first.
    let resume = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    tokio::spawn(forward(
        shared.door.clone(),
        device.id,
        bus,
        tx,
        shared.cancel.clone(),
        resume,
    ));
    let mut response = Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Send the core's events to one browser, in batches, until it goes away, is unpaired or
/// the door closes. A browser that fell behind gets the current state instead of what it
/// lost.
async fn forward(
    door: Arc<Door>,
    device: String,
    mut bus: tokio::sync::broadcast::Receiver<CoreEvent>,
    tx: mpsc::Sender<std::result::Result<Event, Infallible>>,
    cancel: CancellationToken,
    resume: Option<u64>,
) {
    // Every message carries the newest device-log line it brought as its id: a browser that
    // reconnects sends it back (`Last-Event-ID`).
    let mut last_log_seq = resume.unwrap_or(0);
    let mut batch: Vec<CoreEvent> = Vec::new();
    // The first message tells the browser the stream is open; after a reconnect it is the
    // current state, in place of what was missed.
    let authorized = || door.store.is_paired(&device) || door.lan.active(&device);
    if resume.is_some() {
        let engine = door.engine.clone();
        match tokio::task::spawn_blocking(move || engine.resync_events(last_log_seq)).await {
            Ok(snapshot) => batch = snapshot,
            Err(e) => tracing::error!(error = %e, "resync failed"),
        }
        for event in &batch {
            if let CoreEvent::Log { line } = event {
                last_log_seq = last_log_seq.max(line.seq);
            }
        }
    }
    // Resync can take time. A link change or unpair may have revoked this session.
    if !authorized() {
        return;
    }
    let first = serde_json::to_string(&batch).unwrap_or_else(|_| "[]".into());
    batch.clear();
    let opened = Event::default().id(last_log_seq.to_string()).data(first);
    if tx.send(Ok(opened)).await.is_err() {
        return;
    }
    loop {
        let first = tokio::select! {
            _ = cancel.cancelled() => return,
            _ = tx.closed() => return,
            received = bus.recv() => received,
        };
        let mut lagged = false;
        match first {
            Ok(event) => batch.push(event),
            Err(RecvError::Lagged(_)) => lagged = true,
            Err(RecvError::Closed) => return,
        }
        let deadline = tokio::time::Instant::now() + FLUSH_INTERVAL;
        while !lagged && batch.len() < MAX_BATCH {
            match tokio::time::timeout_at(deadline, bus.recv()).await {
                Ok(Ok(event)) => batch.push(event),
                Ok(Err(RecvError::Lagged(_))) => lagged = true,
                Ok(Err(RecvError::Closed)) | Err(_) => break,
            }
        }
        if lagged {
            tracing::warn!(
                device,
                "a remote event stream fell behind; resending the current state"
            );
            // What is still queued is older than the snapshot taken next.
            bus = bus.resubscribe();
            batch.clear();
            let engine = door.engine.clone();
            match tokio::task::spawn_blocking(move || engine.resync_events(last_log_seq)).await {
                Ok(snapshot) => batch = snapshot,
                Err(e) => tracing::error!(error = %e, "resync failed"),
            }
        }
        if !authorized() {
            return;
        }
        for event in &batch {
            if let CoreEvent::Log { line } = event {
                last_log_seq = last_log_seq.max(line.seq);
            }
        }
        let Ok(text) = serde_json::to_string(&batch) else {
            batch.clear();
            continue;
        };
        batch.clear();
        let message = Event::default().id(last_log_seq.to_string()).data(text);
        if tx.send(Ok(message)).await.is_err() {
            return;
        }
    }
}

// ───────────────────────────── the interface's files ─────────────────────────────

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
                   img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; \
                   frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

/// What tells the interface that it runs in a browser behind the remote door.
const DOOR_MARK: &str = r#"<meta name="deltax-door" content="remote" />"#;

async fn asset(State(shared): Ctx, method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/")
        || path
            .split('/')
            .any(|part| part == ".." || part.contains('\\'))
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let assets = &shared.door.assets;
    let wanted = if path.is_empty() { "index.html" } else { path };
    let found = assets(wanted).map(|asset| (wanted, asset)).or_else(|| {
        // A page address of the interface (no file extension): the interface itself.
        let is_page = !wanted.rsplit('/').next().unwrap_or_default().contains('.');
        is_page
            .then(|| assets("index.html").map(|asset| ("index.html", asset)))
            .flatten()
    });
    let Some((name, Asset { bytes, mime })) = found else {
        return if assets("index.html").is_none() {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "Delta X Software Pro: the interface's files are not in this build. \
                 Start the door with --ui <folder of the built interface>.",
            )
                .into_response()
        } else {
            StatusCode::NOT_FOUND.into_response()
        };
    };
    let is_page = name == "index.html";
    let bytes = if is_page { mark_page(bytes) } else { bytes };
    let mut response = (StatusCode::OK, bytes).into_response();
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&mime) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        // Built files carry a hash in their name; the page must always be asked for again.
        HeaderValue::from_static(if name.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-store"
        }),
    );
    if is_page {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP),
        );
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
        headers.insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        );
    }
    response
}

/// Put [`DOOR_MARK`] into the page's head.
fn mark_page(bytes: Vec<u8>) -> Vec<u8> {
    let Ok(text) = String::from_utf8(bytes.clone()) else {
        return bytes;
    };
    match text.find("<head>") {
        Some(at) => {
            let at = at + "<head>".len();
            format!("{}{DOOR_MARK}{}", &text[..at], &text[at..]).into_bytes()
        }
        None => bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_address_is_the_one_a_phone_in_the_room_reaches() {
        let ip = |text: &str| text.parse::<Ipv4Addr>().unwrap();
        let sorted = |route: Option<&str>| {
            let mut found = vec![
                ip("192.168.50.140"),
                ip("100.107.96.75"),
                ip("172.17.0.1"),
                ip("192.168.50.140"),
            ];
            likeliest_first(&mut found, route.map(ip));
            found.iter().map(ToString::to_string).collect::<Vec<_>>()
        };
        let wifi_first = ["192.168.50.140", "172.17.0.1", "100.107.96.75"];
        assert_eq!(sorted(Some("192.168.50.140")), wifi_first);
        // A VPN that takes all the traffic is still last; so it is without a way out.
        for route in [Some("100.107.96.75"), None] {
            assert_eq!(
                sorted(route),
                ["172.17.0.1", "192.168.50.140", "100.107.96.75"]
            );
        }
        // Not every 100.x is a VPN's.
        let mut found = vec![ip("192.168.1.2"), ip("100.20.0.1")];
        likeliest_first(&mut found, None);
        assert_eq!(found[0], ip("100.20.0.1"));
    }

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                header::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    #[test]
    fn only_this_server_is_an_accepted_origin() {
        let ok = |pairs: &[(&str, &str)]| same_origin(&headers(pairs));
        assert!(ok(&[("host", "192.168.1.20:8787")]));
        assert!(ok(&[
            ("host", "192.168.1.20:8787"),
            ("origin", "http://192.168.1.20:8787")
        ]));
        assert!(ok(&[
            ("host", "Cell-1.local:8787"),
            ("origin", "http://cell-1.local:8787")
        ]));
        assert!(!ok(&[
            ("host", "192.168.1.20:8787"),
            ("origin", "http://evil.example")
        ]));
        assert!(!ok(&[
            ("host", "192.168.1.20:8787"),
            ("origin", "https://192.168.1.20:8787")
        ]));
        assert!(!ok(&[("host", "192.168.1.20:8787"), ("origin", "null")]));
        assert!(!ok(&[("origin", "http://192.168.1.20:8787")]));
    }

    #[test]
    fn the_token_is_read_from_the_cookies() {
        let map = headers(&[("cookie", "theme=dark; dx_remote=abc123; other=1")]);
        assert_eq!(cookie_token(&map), Some("abc123"));
        assert_eq!(cookie_token(&headers(&[("cookie", "dx_remote_x=1")])), None);
        assert_eq!(cookie_token(&HeaderMap::new()), None);
    }

    #[test]
    fn the_page_is_marked_as_remote() {
        let page = b"<!doctype html><html><head><title>x</title></head></html>".to_vec();
        let marked = String::from_utf8(mark_page(page)).unwrap();
        assert!(marked.contains(r#"<head><meta name="deltax-door" content="remote" />"#));
        assert_eq!(mark_page(vec![0xff, 0xfe]), vec![0xff, 0xfe]);
    }
}
