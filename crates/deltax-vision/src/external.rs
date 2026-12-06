//! External detectors: programs outside the app that find the parts (Python + YOLO, OpenCV,
//! C#…), over DXV1, the protocol of Delta X Software's External Vision. Detectors written
//! for Delta X Software connect unchanged.
//!
//! ```text
//!  app (TCP server, 127.0.0.1:8844)              detector (client)
//!    ── "deltax\n" ─────────────────────────────▶
//!    ◀──────────────── "ExternalVision DXV1[ job=<job>]\n" ──
//!    ── DXV1 <n>\n{"type":"image",…} ───────────▶   finds the objects
//!    ◀───────────── DXV1 <n>\n{"type":"objects",…} ──  (exactly one answer per picture)
//! ```
//!
//! The app sends the picture of the job's region; the detector answers in pixels of that
//! picture. Everything else (pixels → robot mm, pick order, belts) is the app's, as for parts
//! the app finds itself. A detector only reports what it sees: it never moves anything.
//!
//! Plain threads, no async: `detect` runs on a blocking thread already, and a detector is
//! one socket.

use crate::detect::{fold_angle, Window};
use deltax_contract::*;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The port Delta X Software listens on: its detectors connect without new arguments.
pub const DEFAULT_PORT: u16 = 8844;
const PROTOCOL: &str = "DXV1";
const MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 128;
const MAX_OBJECTS: usize = 10_000;
const MAX_TEXT: usize = 256;
const HANDSHAKE: Duration = Duration::from_secs(5);
/// How a program's picture is marked (`trackingId`), as in Delta X Software's detection
/// lists. The panel's pictures are previews: `-1` with request `0`.
const PROGRAM_TRACKING: i64 = -3;
const PREVIEW_TRACKING: i64 = -1;

/// One object an external detector reported, in pixels of the picture it was sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub class: i32,
    pub label: Option<String>,
    pub confidence: f64,
    pub x: f64,
    pub y: f64,
    /// Side along `angle`, and the side across it.
    pub w: f64,
    pub h: f64,
    /// Direction of side `w`, degrees clockwise on screen from the picture's +x (y points
    /// down): OpenCV's `RotatedRect` convention. 0 for axis-aligned boxes (YOLO).
    pub angle: f64,
}

/// A picture for a detector.
pub struct Request<'a> {
    /// Name of the job (a detector may serve one job only).
    pub job: &'a str,
    pub frame_id: u64,
    /// A program waits for the answer; otherwise the panel shows it (a preview).
    pub for_program: bool,
    pub jpeg: &'a [u8],
    pub width: u32,
    pub height: u32,
    /// The part of the raw frame that was sent (frame pixels), and how much it was scaled.
    pub region: Window,
    pub scale: f64,
    pub captured_ms: u64,
}

/// The DXV1 server and the detectors connected to it.
#[derive(Default)]
pub struct Hub {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<HubState>,
    next_client: AtomicU64,
    next_request: AtomicU64,
}

#[derive(Default)]
struct HubState {
    port: Option<u16>,
    error: Option<String>,
    clients: Vec<Arc<Client>>,
}

struct Client {
    id: u64,
    /// The job it serves, as it said (`job=`); `None`: every job without its own.
    job: Option<String>,
    writer: Mutex<TcpStream>,
    /// One picture at a time: the next is sent once the answer to the last one is in.
    turn: Mutex<()>,
    pending: Mutex<Option<Pending>>,
    info: Mutex<ExternalDetectorInfo>,
    closed: AtomicBool,
}

struct Pending {
    frame_id: String,
    request_id: String,
    answer: mpsc::SyncSender<Result<Vec<Object>>>,
}

impl Hub {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start listening on `127.0.0.1:port` (0: any free port, for tests). Once it runs,
    /// later calls do nothing. A port another program holds is reported in [`Self::state`].
    pub fn listen(&self, port: u16) -> Result<u16> {
        let mut state = self.shared.state.lock();
        if let Some(port) = state.port {
            return Ok(port);
        }
        let listener = match TcpListener::bind(("127.0.0.1", port)) {
            Ok(listener) => listener,
            Err(e) => {
                let message = format!(
                    "External detectors cannot connect: port {port} is in use by another program (is Delta X Software open?) ({e})."
                );
                state.error = Some(message.clone());
                return Err(Error::new(ErrorCode::PortBusy, message));
            }
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
        state.port = Some(port);
        state.error = None;
        drop(state);
        let shared = self.shared.clone();
        std::thread::Builder::new()
            .name("dxv1-server".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let shared = shared.clone();
                    let _ = std::thread::Builder::new()
                        .name("dxv1-detector".into())
                        .spawn(move || serve(&shared, stream));
                }
            })
            .map_err(|e| Error::internal(format!("cannot start the DXV1 server ({e})")))?;
        tracing::info!(
            port,
            "DXV1 server for external detectors listening on 127.0.0.1"
        );
        Ok(port)
    }

    /// The port the server listens on, while it runs.
    pub fn port(&self) -> Option<u16> {
        self.shared.state.lock().port
    }

    /// The address detectors connect to, while the server runs.
    pub fn address(&self) -> Option<String> {
        self.shared
            .state
            .lock()
            .port
            .map(|port| format!("127.0.0.1:{port}"))
    }

    pub fn state(&self) -> ExternalState {
        let state = self.shared.state.lock();
        ExternalState {
            address: state.port.map(|port| format!("127.0.0.1:{port}")),
            error: state.error.clone(),
            detectors: state
                .clients
                .iter()
                .filter(|c| !c.closed.load(Ordering::Relaxed))
                .map(|c| c.info.lock().clone())
                .collect(),
            runs: Vec::new(),
        }
    }

    /// Send `request` to the detector of its job and wait for the objects on it.
    pub fn ask(&self, request: &Request, timeout: Duration) -> Result<Vec<Object>> {
        let started = Instant::now();
        let client = self.pick(request.job)?;
        let _turn = client.turn.try_lock_for(timeout).ok_or_else(|| {
            Error::timeout(format!(
                "The external detector of vision job \"{}\" is still busy with an earlier picture.",
                request.job
            ))
        })?;
        let frame_id = request.frame_id.to_string();
        let request_id = if request.for_program {
            (self.shared.next_request.fetch_add(1, Ordering::Relaxed) + 1).to_string()
        } else {
            "0".to_string()
        };
        let (answer, answered) = mpsc::sync_channel(1);
        *client.pending.lock() = Some(Pending {
            frame_id: frame_id.clone(),
            request_id: request_id.clone(),
            answer,
        });
        let message = image_message(request, &frame_id, &request_id);
        if let Err(e) = write_message(&mut client.writer.lock(), &message) {
            client.pending.lock().take();
            return Err(Error::new(
                ErrorCode::Disconnected,
                format!(
                    "The external detector of vision job \"{}\" left ({e}).",
                    request.job
                ),
            ));
        }
        client.info.lock().sent += 1;
        let left = timeout.saturating_sub(started.elapsed());
        match answered.recv_timeout(left) {
            Ok(result) => {
                let mut info = client.info.lock();
                info.last_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                if result.is_ok() {
                    info.answered += 1;
                }
                result
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // An answer that comes now is for a picture nobody waits for: dropped.
                client.pending.lock().take();
                let message = format!(
                    "The external detector of vision job \"{}\" did not answer within {} ms.",
                    request.job,
                    timeout.as_millis()
                );
                client.info.lock().problem = Some(message.clone());
                Err(Error::timeout(message))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(Error::new(
                ErrorCode::Disconnected,
                format!(
                    "The external detector of vision job \"{}\" left before it answered.",
                    request.job
                ),
            )),
        }
    }

    /// The detector serving `job`: its own one, else the one serving every job.
    fn pick(&self, job: &str) -> Result<Arc<Client>> {
        let state = self.shared.state.lock();
        let open = || {
            state
                .clients
                .iter()
                .filter(|c| !c.closed.load(Ordering::Relaxed))
        };
        let own = open().find(|c| {
            c.job
                .as_deref()
                .is_some_and(|j| j.eq_ignore_ascii_case(job.trim()))
        });
        if let Some(client) = own.or_else(|| open().find(|c| c.job.is_none())) {
            return Ok(client.clone());
        }
        let message = match (state.port, &state.error) {
            (Some(port), _) => format!(
                "No external detector is connected for vision job \"{job}\". Start it so that it connects to 127.0.0.1:{port} (for example: python yolov8_detect.py --host 127.0.0.1 --port {port})."
            ),
            (None, Some(error)) => error.clone(),
            (None, None) => format!(
                "No external detector is connected for vision job \"{job}\": the app is not listening for detectors."
            ),
        };
        Err(Error::new(ErrorCode::NotConnected, message))
    }
}

/// One detector, from its greeting until it leaves.
fn serve(shared: &Shared, stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    if writer.write_all(b"deltax\n").is_err() {
        return;
    }
    let _ = stream.set_read_timeout(Some(HANDSHAKE));
    let mut reader = BufReader::new(stream);
    let job = match read_line(&mut reader, 256)
        .ok()
        .and_then(|line| handshake(&line))
    {
        Some(job) => job,
        None => {
            let _ = write_message(
                &mut writer,
                &json!({"type": "error", "protocol": PROTOCOL,
                        "message": "Expected the greeting \"ExternalVision DXV1\"."}),
            );
            let _ = writer.shutdown(Shutdown::Both);
            return;
        }
    };
    let _ = reader.get_ref().set_read_timeout(None);
    let client = {
        let mut state = shared.state.lock();
        state.clients.retain(|c| !c.closed.load(Ordering::Relaxed));
        let taken = state.clients.iter().any(|c| match (&c.job, &job) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            (None, None) => true,
            _ => false,
        });
        if taken {
            drop(state);
            let message = match &job {
                Some(job) => format!(
                    "Another external detector already serves vision job \"{job}\": stop it first."
                ),
                None => "Another External Vision detector is already active: stop it first. (To run several, give each its job: ExternalVision DXV1 job=<name>.)".to_string(),
            };
            let _ = write_message(
                &mut writer,
                &json!({"type": "error", "protocol": PROTOCOL, "message": message}),
            );
            let _ = writer.shutdown(Shutdown::Both);
            return;
        }
        let client = Arc::new(Client {
            id: shared.next_client.fetch_add(1, Ordering::Relaxed),
            job: job.clone(),
            writer: Mutex::new(writer),
            turn: Mutex::new(()),
            pending: Mutex::new(None),
            info: Mutex::new(ExternalDetectorInfo {
                job,
                connected_ms: now_ms(),
                ..Default::default()
            }),
            closed: AtomicBool::new(false),
        });
        state.clients.push(client.clone());
        client
    };
    tracing::info!(job = ?client.job, "external detector connected");
    loop {
        match read_message(&mut reader) {
            Ok(message) => receive(&client, &message),
            Err(e) => {
                tracing::info!(job = ?client.job, "external detector left: {e}");
                break;
            }
        }
    }
    client.closed.store(true, Ordering::Relaxed);
    // Whoever waits for an answer hears the detector left (dropping the sender).
    client.pending.lock().take();
    let mut state = shared.state.lock();
    state.clients.retain(|c| c.id != client.id);
}

/// `ExternalVision DXV1` (any detector) or `ExternalVision DXV1 job=<name>`.
fn handshake(line: &str) -> Option<Option<String>> {
    let rest = line.trim().strip_prefix("ExternalVision")?.trim_start();
    let rest = rest.strip_prefix(PROTOCOL)?;
    if rest.is_empty() {
        return Some(None);
    }
    let job = rest.trim().strip_prefix("job=")?.trim();
    Some((!job.is_empty()).then(|| job.to_string()))
}

fn receive(client: &Client, message: &Value) {
    match message.get("type").and_then(Value::as_str) {
        Some("objects") => {
            let frame_id = id_text(message.get("frameId"));
            let request_id = id_text(message.get("requestId"));
            let mut pending = client.pending.lock();
            let matches = pending.as_ref().is_some_and(|p| {
                Some(&p.frame_id) == frame_id.as_ref() && Some(&p.request_id) == request_id.as_ref()
            });
            if !matches {
                drop(pending);
                let mut info = client.info.lock();
                info.stale += 1;
                info.problem = Some(
                    "An answer came for a picture nobody waits for any more (too late, or with another frameId/requestId): it was dropped.".into(),
                );
                return;
            }
            let pending = pending.take().expect("checked above");
            let result = objects(message).map_err(|why| {
                Error::invalid(format!(
                    "The external detector's answer is not valid DXV1: {why}."
                ))
            });
            {
                let mut info = client.info.lock();
                match &result {
                    Ok(list) => {
                        info.problem = None;
                        for object in list {
                            learn(&mut info.classes, object.class, object.label.as_deref());
                        }
                    }
                    Err(e) => info.problem = Some(e.message.clone()),
                }
            }
            let _ = pending.answer.try_send(result);
        }
        Some("hello") => {
            let mut info = client.info.lock();
            if let Some(name) = message.get("name").and_then(Value::as_str) {
                info.name = Some(name.chars().take(MAX_TEXT).collect());
            }
            match message.get("classes") {
                Some(Value::Object(map)) => {
                    for (key, label) in map {
                        if let Ok(class) = key.trim().parse::<i32>() {
                            learn(&mut info.classes, class, label.as_str());
                        }
                    }
                }
                Some(Value::Array(labels)) => {
                    for (class, label) in labels.iter().enumerate() {
                        learn(&mut info.classes, class as i32, label.as_str());
                    }
                }
                _ => {}
            }
        }
        // Other messages are for future versions: ignored, as Delta X Software does.
        _ => {}
    }
}

fn learn(classes: &mut Vec<DetectorClass>, class: i32, label: Option<&str>) {
    let label = label
        .map(|l| l.trim().chars().take(MAX_TEXT).collect::<String>())
        .filter(|l| !l.is_empty());
    match classes.iter_mut().find(|c| c.class == class) {
        Some(known) => {
            if label.is_some() {
                known.label = label;
            }
        }
        None => {
            classes.push(DetectorClass { class, label });
            classes.sort_by_key(|c| c.class);
        }
    }
}

/// Ids are strings (64-bit numbers do not survive JSON in JavaScript); numbers are accepted.
fn id_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// The objects of an `objects` message, checked like Delta X Software checks them.
fn objects(message: &Value) -> std::result::Result<Vec<Object>, String> {
    if let Some(protocol) = message.get("protocol") {
        if protocol.as_str() != Some(PROTOCOL) {
            return Err(format!("protocol must be \"{PROTOCOL}\""));
        }
    }
    if let Some(schema) = message.get("schemaVersion") {
        if schema.as_f64() != Some(1.0) {
            return Err("schemaVersion must be 1".into());
        }
    }
    let space = message
        .get("coordinateSpace")
        .and_then(Value::as_str)
        .unwrap_or("image")
        .trim()
        .to_ascii_lowercase();
    if space != "image" {
        return Err(format!(
            "coordinateSpace \"{space}\" is not supported here: report pixels of the picture sent (\"image\"); the app turns them into robot mm with the camera's calibration"
        ));
    }
    let list = message
        .get("list")
        .and_then(Value::as_array)
        .ok_or("\"list\" must be an array (an empty one when nothing is seen)")?;
    if list.len() > MAX_OBJECTS {
        return Err(format!("more than {MAX_OBJECTS} objects"));
    }
    list.iter()
        .enumerate()
        .map(|(i, item)| object(item).map_err(|why| format!("object {i}: {why}")))
        .collect()
}

fn object(item: &Value) -> std::result::Result<Object, String> {
    let number = |key: &str| -> std::result::Result<f64, String> {
        item.get(key)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("\"{key}\" must be a number"))
    };
    let class = number("type")?;
    if class.fract() != 0.0 || class < i32::MIN as f64 || class > i32::MAX as f64 {
        return Err("\"type\" must be a whole number".into());
    }
    let (w, h) = (number("w")?, number("h")?);
    if w < 0.0 || h < 0.0 {
        return Err("\"w\" and \"h\" cannot be negative".into());
    }
    let confidence = match item.get("confidence") {
        None | Some(Value::Null) => 1.0,
        Some(value) => value
            .as_f64()
            .filter(|c| (0.0..=1.0).contains(c))
            .ok_or("\"confidence\" must be between 0 and 1")?,
    };
    let label = match item.get("label") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.len() <= MAX_TEXT => Some(s.clone()),
        Some(_) => return Err("\"label\" must be a short text".into()),
    };
    Ok(Object {
        class: class as i32,
        label,
        confidence,
        x: number("x")?,
        y: number("y")?,
        w,
        h,
        angle: number("angle")?,
    })
}

fn image_message(request: &Request, frame_id: &str, request_id: &str) -> Value {
    use base64::Engine as _;
    let region = request.region;
    json!({
        "type": "image",
        "protocol": PROTOCOL,
        "schemaVersion": 1,
        "frameId": frame_id,
        "requestId": request_id,
        "trackingId": if request.for_program { PROGRAM_TRACKING } else { PREVIEW_TRACKING },
        "source": "Delta X Software Pro",
        "encoding": "jpg",
        "width": request.width,
        "height": request.height,
        "channels": 3,
        "payload": base64::engine::general_purpose::STANDARD.encode(request.jpeg),
        // Delta X Software Pro only; older detectors ignore them.
        "job": request.job,
        "capturedMs": request.captured_ms,
        "region": {
            "x": region.x0,
            "y": region.y0,
            "width": region.width(),
            "height": region.height(),
        },
        "scale": request.scale,
    })
}

fn write_message(stream: &mut TcpStream, message: &Value) -> std::io::Result<()> {
    let payload = serde_json::to_vec(message)?;
    let mut bytes = format!("{PROTOCOL} {}\n", payload.len()).into_bytes();
    bytes.extend_from_slice(&payload);
    stream.write_all(&bytes)?;
    stream.flush()
}

fn read_line(reader: &mut impl BufRead, max: usize) -> std::io::Result<String> {
    let mut line = Vec::new();
    let read = reader.take(max as u64).read_until(b'\n', &mut line)?;
    if read == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    if line.last() != Some(&b'\n') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "line too long",
        ));
    }
    String::from_utf8(line).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// One `DXV1 <bytes>\n<JSON object>` message.
fn read_message(reader: &mut impl BufRead) -> std::io::Result<Value> {
    let invalid = |why: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, why.to_string());
    let header = read_line(reader, MAX_HEADER_BYTES)?;
    let size = header
        .trim()
        .strip_prefix(PROTOCOL)
        .and_then(|rest| rest.strip_prefix(' '))
        .and_then(|n| n.trim().parse::<usize>().ok())
        .filter(|n| *n <= MAX_MESSAGE_BYTES)
        .ok_or_else(|| invalid("bad DXV1 header"))?;
    let mut payload = vec![0; size];
    reader.read_exact(&mut payload)?;
    let value: Value = serde_json::from_slice(&payload).map_err(|_| invalid("not JSON"))?;
    if !value.is_object() {
        return Err(invalid("not a JSON object"));
    }
    Ok(value)
}

/// The detector's objects sorted out for `job`: found parts (frame pixels; `window` is the
/// part of the frame that was sent, scaled to `sent` pixels), and the objects no part takes.
pub fn to_found(
    objects: &[Object],
    job: &VisionJob,
    window: Window,
    sent: [u32; 2],
    min_confidence: f64,
) -> (Vec<FoundPart>, Vec<IgnoredObject>) {
    let kx = sent[0] as f64 / window.width().max(1) as f64;
    let ky = sent[1] as f64 / window.height().max(1) as f64;
    let k = 0.5 * (kx + ky);
    let mut found = Vec::new();
    let mut ignored = Vec::new();
    for object in objects {
        let (long, short, along) = if object.w >= object.h {
            (object.w, object.h, -object.angle)
        } else {
            (object.h, object.w, -object.angle + 90.0)
        };
        let (u, v) = (
            window.x0 as f64 + object.x / kx,
            window.y0 as f64 + object.y / ky,
        );
        let (width, length, angle) = (short / k, long / k, Some(fold_angle(along)));
        let typed = |p: &&VisionPart| matches!(p.finder, Finder::External { class } if class == object.class);
        let part = job.parts.iter().filter(typed).find(|p| p.enabled);
        let why = match part {
            None if job.parts.iter().any(|p| typed(&p)) => Some(IgnoredWhy::PartOff),
            None => Some(IgnoredWhy::NoPart),
            Some(_) if object.confidence < min_confidence => Some(IgnoredWhy::LowConfidence),
            Some(_) => None,
        };
        match (part, why) {
            (Some(part), None) => found.push(FoundPart {
                part: part.id,
                name: part.name.clone(),
                u,
                v,
                width,
                length,
                angle,
                score: object.confidence,
                confidence: object.confidence,
                unclear: cut_by_edge(object, sent).then_some(Unclear::AtEdge),
                ..Default::default()
            }),
            (_, why) => ignored.push(IgnoredObject {
                class: object.class,
                label: object.label.clone(),
                confidence: object.confidence,
                u,
                v,
                width,
                length,
                angle,
                why: why.unwrap_or_default(),
            }),
        }
    }
    (found, ignored)
}

/// Whether the box reaches the edge of the picture: the object may be cut, its centre wrong.
fn cut_by_edge(object: &Object, sent: [u32; 2]) -> bool {
    const MARGIN: f64 = 1.0;
    let (sin, cos) = object.angle.to_radians().sin_cos();
    let (hw, hh) = (object.w / 2.0, object.h / 2.0);
    // Half extents of the rotated box along x and y (image y down, angle clockwise).
    let ex = (hw * cos).abs() + (hh * sin).abs();
    let ey = (hw * sin).abs() + (hh * cos).abs();
    object.x - ex < MARGIN
        || object.y - ey < MARGIN
        || object.x + ex > sent[0] as f64 - MARGIN
        || object.y + ey > sent[1] as f64 - MARGIN
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> VisionJob {
        VisionJob {
            name: "Job".into(),
            parts: vec![VisionPart {
                id: 4,
                name: "Bottle".into(),
                finder: Finder::External { class: 0 },
                enabled: true,
                ..Default::default()
            }],
            detector: Some(Detector::External(ExternalDetector::default())),
            ..Default::default()
        }
    }

    fn object(w: f64, h: f64, angle: f64) -> Object {
        Object {
            class: 0,
            label: None,
            confidence: 0.8,
            x: 100.0,
            y: 50.0,
            w,
            h,
            angle,
        }
    }

    #[test]
    fn the_greeting_may_name_the_job() {
        assert_eq!(handshake("ExternalVision DXV1\n"), Some(None));
        assert_eq!(handshake("ExternalVision DXV1\r\n"), Some(None));
        assert_eq!(
            handshake("ExternalVision DXV1 job=Sort colours\n"),
            Some(Some("Sort colours".into()))
        );
        assert_eq!(handshake("ExternalVision DXV2\n"), None);
        assert_eq!(handshake("hello\n"), None);
    }

    #[test]
    fn boxes_come_back_to_frame_pixels_with_the_long_side_counter_clockwise() {
        // A 400 × 200 region at (40, 20), sent at half size.
        let window = Window {
            x0: 40,
            y0: 20,
            x1: 440,
            y1: 220,
        };
        let sent = [200, 100];
        let found = |o: Object| to_found(&[o], &job(), window, sent, 0.5).0.remove(0);
        // Long side along `w`, turned 30° clockwise on screen.
        let bar = found(object(40.0, 10.0, 30.0));
        assert_eq!((bar.u, bar.v), (240.0, 120.0));
        assert_eq!((bar.length, bar.width), (80.0, 20.0));
        assert!((bar.angle.unwrap() - -30.0).abs() < 1e-9);
        assert_eq!((bar.part, bar.name.as_str()), (4, "Bottle"));
        assert_eq!(bar.confidence, 0.8);
        assert!(bar.unclear.is_none());
        // An axis-aligned box (YOLO) taller than wide: its long side is vertical.
        let tall = found(object(10.0, 40.0, 0.0));
        assert!((tall.angle.unwrap() - 90.0).abs() < 1e-9);
        // A box reaching the edge of the picture sent.
        let cut = found(Object {
            x: 195.0,
            ..object(20.0, 10.0, 0.0)
        });
        assert_eq!(cut.unclear, Some(Unclear::AtEdge));
        // Unsure, or of a type no part has: left out.
        let unsure = Object {
            confidence: 0.4,
            ..object(20.0, 10.0, 0.0)
        };
        let other = Object {
            class: 3,
            ..object(20.0, 10.0, 0.0)
        };
        let mut off = job();
        off.parts.push(VisionPart {
            id: 5,
            finder: Finder::External { class: 7 },
            enabled: false,
            ..Default::default()
        });
        let switched_off = Object {
            class: 7,
            ..object(20.0, 10.0, 0.0)
        };
        let (found, ignored) = to_found(&[unsure, other, switched_off], &off, window, sent, 0.5);
        assert!(found.is_empty());
        let why: Vec<_> = ignored.iter().map(|i| (i.class, i.why)).collect();
        assert_eq!(
            why,
            [
                (0, IgnoredWhy::LowConfidence),
                (3, IgnoredWhy::NoPart),
                (7, IgnoredWhy::PartOff)
            ]
        );
        // Drawn where they are, like found parts.
        assert!((ignored[1].length - cut.length).abs() < 1e-9);
    }

    #[test]
    fn answers_are_checked_like_delta_x_software_checks_them() {
        let ok = json!({"type": "objects", "frameId": "1", "requestId": "2", "trackingId": -3,
            "list": [{"type": 2, "x": 1.5, "y": 2, "w": 3, "h": 4, "angle": 0, "label": "can"}]});
        let list = objects(&ok).unwrap();
        assert_eq!((list[0].class, list[0].confidence), (2, 1.0));
        assert_eq!(list[0].label.as_deref(), Some("can"));
        let broken = [
            json!({"type": "objects"}),
            json!({"type": "objects", "protocol": "DXV2", "list": []}),
            json!({"type": "objects", "coordinateSpace": "world", "list": []}),
            json!({"type": "objects", "list": [{"type": 1.5, "x": 0, "y": 0, "w": 1, "h": 1, "angle": 0}]}),
            json!({"type": "objects", "list": [{"type": 1, "y": 0, "w": 1, "h": 1, "angle": 0}]}),
            json!({"type": "objects", "list": [{"type": 1, "x": 0, "y": 0, "w": -1, "h": 1, "angle": 0}]}),
            json!({"type": "objects", "list": [{"type": 1, "x": 0, "y": 0, "w": 1, "h": 1, "angle": 0, "confidence": 1.2}]}),
        ];
        for message in broken {
            assert!(objects(&message).is_err(), "{message}");
        }
    }
}
