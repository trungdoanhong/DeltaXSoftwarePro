//! Industrial cameras: GigE Vision and USB3 Vision (GenICam), through `viva-genicam`, which
//! is written in Rust and needs no maker's SDK.
//!
//! The same shape as the cameras of the operating system: one thread per open camera keeps
//! it running free, throws away the pictures nobody asked for and answers every request
//! with a picture taken after the request arrived. A camera nobody used for a while is
//! closed again. The library runs small runtimes of its own, which may not run inside the
//! app's: everything here happens on threads of its own.
//!
//! A camera may instead wait for its input line (a sensor fires the exposure): its thread
//! then keeps every picture, numbered and stamped when it arrived, until a program reads it.
//!
//! The cameras on the network are searched for in the background (a GigE search is a
//! broadcast that takes most of a second); the list is what the last search found.

use crate::frame::Frame;
use crate::light;
use deltax_contract::{CameraInfo, CameraKind, CameraSettings, Error, ErrorCode, Result};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use viva_genicam::genapi::RegisterIo;
use viva_genicam::gige::{DeviceInfo, DiscoveryOptions, Iface};
use viva_genicam::{blocking, Camera, FrameStream, GenicamError, StandardFeature, StreamOptions};
use viva_genicam::{u3v, U3vFrameStream, U3vStreamOptions};

/// How long a GigE search listens for answers.
const SEARCH: Duration = Duration::from_millis(800);
/// The list is searched again when it is older than this and somebody looks at it.
const STALE: Duration = Duration::from_secs(15);
/// A camera is closed after this long without a request.
const IDLE: Duration = Duration::from_secs(20);
/// Longest wait for a request's picture (opening a camera takes a moment the first time,
/// longer when it is still held by a program that just quit: see `HELD_RETRY`).
const WAIT: Duration = Duration::from_secs(15);
/// How long a camera that refuses control is tried again. A GigE camera keeps control for a
/// program that quit without letting go until its heartbeat times out (about 3 s on a
/// Hikrobot): closing the app and opening it again at once would otherwise fail.
const HELD_RETRY: Duration = Duration::from_secs(6);
/// Longest wait for the next picture of a running camera.
const FRAME_WAIT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug)]
enum Device {
    Gige(DeviceInfo),
    U3v(u3v::U3vDeviceInfo),
}

#[derive(Clone, Debug)]
struct Found {
    info: CameraInfo,
    device: Device,
}

#[derive(Default)]
struct Search {
    found: Vec<Found>,
    at: Option<Instant>,
    running: bool,
}

/// What a camera takes, read when it opens: `[min, max]` of its exposure (µs) and gain.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limits {
    pub exposure: Option<[f64; 2]>,
    pub gain: Option<[f64; 2]>,
}

type LimitsOf = Arc<Mutex<HashMap<String, Limits>>>;

/// Pictures kept from a camera that waits for its input line.
const KEEP_TRIGGERED: usize = 64;
/// How often a camera that waits for its input line is looked at for new pictures.
const TRIGGER_POLL: Duration = Duration::from_millis(2);

/// The camera's input line fires the exposure; `strobe`, an output line, is on while it lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineTrigger {
    pub line: u8,
    pub falling: bool,
    pub strobe: Option<u8>,
}

/// A picture as the camera thread hands it over: its number on this camera, and when it
/// arrived.
#[derive(Clone, Debug)]
pub struct Taken {
    pub seq: u64,
    pub frame: Frame,
    pub at: Instant,
}

/// What a camera thread is asked: a picture taken with these settings now (no `trigger`),
/// or the pictures its input line fired after picture `after` (`None`: the newest only).
struct Request {
    settings: Option<CameraSettings>,
    trigger: Option<LineTrigger>,
    after: Option<u64>,
    reply: mpsc::Sender<Result<Vec<Taken>>>,
}

/// The pictures a camera's input line fired, newest last, the oldest dropped past
/// [`KEEP_TRIGGERED`].
#[derive(Default)]
struct Kept {
    next: u64,
    pictures: VecDeque<Taken>,
}

impl Kept {
    fn push(&mut self, frame: Frame, at: Instant) {
        self.next += 1;
        self.pictures.push_back(Taken {
            seq: self.next,
            frame,
            at,
        });
        while self.pictures.len() > KEEP_TRIGGERED {
            self.pictures.pop_front();
        }
    }

    /// The pictures after number `after`, or the newest one alone.
    fn after(&self, after: Option<u64>) -> Vec<Taken> {
        match after {
            Some(seen) => self
                .pictures
                .iter()
                .filter(|t| t.seq > seen)
                .cloned()
                .collect(),
            None => self.pictures.back().cloned().into_iter().collect(),
        }
    }
}

#[derive(Default)]
pub struct Industrial {
    search: Arc<Mutex<Search>>,
    open: Mutex<HashMap<String, mpsc::Sender<Request>>>,
    /// Search the loopback interface too (the tests' fake camera answers there).
    loopback: Arc<AtomicBool>,
    /// What each camera opened so far takes.
    limits: LimitsOf,
}

impl Industrial {
    /// Also look for cameras on the computer's own loopback address.
    pub fn search_loopback(&self, on: bool) {
        self.loopback.store(on, Ordering::Relaxed);
    }

    /// The cameras the last search found. A list older than a few seconds is searched again
    /// in the background: the next look shows the answer.
    pub fn list(&self) -> Vec<CameraInfo> {
        let mut search = self.search.lock();
        let stale = search.at.is_none_or(|at| at.elapsed() > STALE);
        if stale && !search.running {
            search.running = true;
            let (shared, loopback) = (self.search.clone(), self.loopback.load(Ordering::Relaxed));
            let spawned = std::thread::Builder::new()
                .name("vision-industrial-search".into())
                .spawn(move || {
                    let found = search_now(loopback);
                    let mut search = shared.lock();
                    search.found = found;
                    search.at = Some(Instant::now());
                    search.running = false;
                });
            if let Err(e) = spawned {
                search.running = false;
                tracing::error!(error = %e, "cannot start the camera search");
            }
        }
        let found = search.found.clone();
        drop(search);
        self.with_limits(found)
    }

    /// What camera `id` takes, when it has been opened.
    pub fn limits(&self, id: &str) -> Limits {
        self.limits.lock().get(id).copied().unwrap_or_default()
    }

    fn with_limits(&self, found: Vec<Found>) -> Vec<CameraInfo> {
        let limits = self.limits.lock();
        found
            .into_iter()
            .map(|f| {
                let known = limits.get(&f.info.id).copied().unwrap_or_default();
                CameraInfo {
                    exposure_range: known.exposure,
                    gain_range: known.gain,
                    ..f.info
                }
            })
            .collect()
    }

    /// Search now and wait for the answer.
    pub fn find_now(&self) -> Vec<CameraInfo> {
        let loopback = self.loopback.load(Ordering::Relaxed);
        let found = on_a_thread(move || Ok(search_now(loopback))).unwrap_or_default();
        let mut search = self.search.lock();
        search.found = found.clone();
        search.at = Some(Instant::now());
        drop(search);
        self.with_limits(found)
    }

    /// A fresh picture from camera `id`, taken with `settings` (set on the camera first when
    /// they changed).
    pub fn grab(&self, id: &str, settings: Option<CameraSettings>) -> Result<Frame> {
        self.ask(id, settings, None, None)?
            .pop()
            .map(|t| t.frame)
            .ok_or_else(|| unavailable("The camera sent no picture."))
    }

    /// The pictures camera `id` took when its input line fired, after picture `after`
    /// (`None`: the newest one, if any). The first call sets the camera to wait for the line;
    /// a call of [`Industrial::grab`] sets it running free again.
    pub fn triggered(
        &self,
        id: &str,
        settings: Option<CameraSettings>,
        trigger: LineTrigger,
        after: Option<u64>,
    ) -> Result<Vec<Taken>> {
        self.ask(id, settings, Some(trigger), after)
    }

    fn ask(
        &self,
        id: &str,
        settings: Option<CameraSettings>,
        trigger: Option<LineTrigger>,
        after: Option<u64>,
    ) -> Result<Vec<Taken>> {
        for attempt in 0..2 {
            let worker = self.worker(id);
            let (tx, rx) = mpsc::channel();
            let request = Request {
                settings: settings.clone(),
                trigger,
                after,
                reply: tx,
            };
            if worker.send(request).is_err() {
                // The thread closed the camera just now: start it again.
                self.open.lock().remove(id);
                continue;
            }
            return match rx.recv_timeout(WAIT) {
                Ok(result) => {
                    if matches!(&result, Err(e) if e.code != ErrorCode::InvalidArgument) {
                        self.open.lock().remove(id);
                    }
                    result
                }
                Err(mpsc::RecvTimeoutError::Disconnected) if attempt == 0 => {
                    self.open.lock().remove(id);
                    continue;
                }
                Err(_) => {
                    self.open.lock().remove(id);
                    Err(Error::timeout(
                        "The camera did not send a picture. Check its cable and power, and whether another program is using it.",
                    ))
                }
            };
        }
        Err(Error::internal("the camera could not be started"))
    }

    /// Give GigE camera `id`, which is outside the computer's network, a free address in that
    /// network until it is switched off (GigE Vision's FORCEIP). Answers the camera as it is
    /// found afterwards.
    pub fn take_address(&self, id: &str) -> Result<CameraInfo> {
        let found = self
            .search
            .lock()
            .found
            .iter()
            .find(|f| f.info.id == id)
            .cloned();
        let Some(Found {
            device: Device::Gige(device),
            ..
        }) = found
        else {
            return Err(Error::not_found(format!(
                "GigE camera \"{id}\" (search for cameras again)"
            )));
        };
        let (Some(local), Some(mask)) = (device.local_ip, device.local_netmask) else {
            return Err(Error::invalid(
                "This computer's network card that found the camera has no IPv4 address.",
            ));
        };
        let taken: Vec<Ipv4Addr> = self
            .search
            .lock()
            .found
            .iter()
            .filter_map(|f| match &f.device {
                Device::Gige(d) => Some(d.ip),
                Device::U3v(_) => None,
            })
            .collect();
        self.open.lock().remove(id);
        let mac = device.mac;
        on_a_thread(move || {
            let free = candidates(local, mask)
                .into_iter()
                .filter(|ip| !taken.contains(ip))
                // A camera answering there already: try the next one.
                .find(|ip| {
                    matches!(
                        blocking::discover_ip(*ip, Duration::from_millis(250)),
                        Ok(None)
                    )
                })
                .ok_or_else(|| Error::invalid("No free address found in this network."))?;
            let iface = Iface::from_ipv4(local).map_err(|e| {
                Error::new(ErrorCode::NotFound, format!("network card {local} ({e})"))
            })?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| Error::internal(format!("cannot start a runtime ({e})")))?;
            runtime
                .block_on(viva_genicam::gige::force_ip(
                    mac,
                    free,
                    mask,
                    Ipv4Addr::UNSPECIFIED,
                    Some(&iface),
                ))
                .map_err(|e| {
                    unavailable(format!(
                        "The camera did not take address {free} ({e}). Set its address with its maker's tool."
                    ))
                })?;
            tracing::info!(camera = %device.ip, address = %free, "camera given an address");
            Ok(())
        })?;
        // The camera answers from its new address after a moment.
        for _ in 0..6 {
            if let Some(info) = self.find_now().into_iter().find(|c| c.id == id) {
                if info.off_network.is_none() {
                    return Ok(info);
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        Err(Error::timeout(
            "The camera was given an address but did not answer from it. Search for cameras again in a moment.",
        ))
    }

    fn worker(&self, id: &str) -> mpsc::Sender<Request> {
        let mut open = self.open.lock();
        if let Some(tx) = open.get(id) {
            return tx.clone();
        }
        let (tx, rx) = mpsc::channel::<Request>();
        let (id_owned, search, loopback, limits) = (
            id.to_string(),
            self.search.clone(),
            self.loopback.load(Ordering::Relaxed),
            self.limits.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("vision-industrial".into())
            .spawn(move || run(&id_owned, &search, loopback, &limits, rx));
        if let Err(e) = spawned {
            tracing::error!(error = %e, "cannot start the camera thread");
        }
        open.insert(id.to_string(), tx.clone());
        tx
    }
}

/// Run `work` on a thread of its own (the library refuses to block inside a runtime).
fn on_a_thread<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    std::thread::Builder::new()
        .name("vision-industrial-call".into())
        .spawn(work)
        .map_err(|e| Error::internal(format!("cannot start a thread ({e})")))?
        .join()
        .map_err(|_| Error::internal("the camera call failed"))?
}

fn search_now(loopback: bool) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    match blocking::discover_with(SEARCH, &DiscoveryOptions::new().include_loopback(loopback)) {
        Ok(devices) => out.extend(devices.into_iter().map(gige_found)),
        Err(e) => tracing::warn!(error = %e, "searching for GigE cameras failed"),
    }
    match u3v::discover() {
        Ok(devices) => out.extend(devices.into_iter().map(u3v_found)),
        Err(e) => tracing::debug!(error = %e, "searching for USB3 Vision cameras failed"),
    }
    // A camera that answered on two network cards is listed once.
    let mut seen = Vec::new();
    out.retain(|f| {
        let new = !seen.contains(&f.info.id);
        seen.push(f.info.id.clone());
        new
    });
    out
}

fn text(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn display_name(maker: Option<&str>, model: Option<&str>, serial: Option<&str>) -> String {
    let mut name = [maker, model]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    if name.is_empty() {
        name = "Industrial camera".into();
    }
    match serial {
        Some(serial) => format!("{name} ({serial})"),
        None => name,
    }
}

fn gige_found(device: DeviceInfo) -> Found {
    let serial = text(&device.serial);
    let id = match serial {
        Some(serial) => format!("gige:{serial}"),
        None => format!(
            "gige:{}",
            device
                .mac
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join("-")
        ),
    };
    let off_network = match (device.local_ip, device.local_netmask) {
        (Some(local), Some(mask)) if !same_network(local, device.ip, mask) => {
            Some(format!("{local}/{}", u32::from(mask).count_ones()))
        }
        _ => None,
    };
    Found {
        info: CameraInfo {
            id,
            name: display_name(text(&device.manufacturer), text(&device.model), serial),
            kind: CameraKind::Industrial,
            address: Some(device.ip.to_string()),
            off_network,
            ..CameraInfo::default()
        },
        device: Device::Gige(device),
    }
}

fn u3v_found(device: u3v::U3vDeviceInfo) -> Found {
    let serial = text(&device.serial);
    let id = match serial {
        Some(serial) => format!("u3v:{serial}"),
        None => format!(
            "u3v:{:04x}-{:04x}-{}-{}",
            device.vendor_id, device.product_id, device.bus, device.address
        ),
    };
    Found {
        info: CameraInfo {
            id,
            name: display_name(text(&device.manufacturer), text(&device.model), serial),
            kind: CameraKind::Industrial,
            address: Some("USB".into()),
            ..CameraInfo::default()
        },
        device: Device::U3v(device),
    }
}

fn same_network(a: Ipv4Addr, b: Ipv4Addr, mask: Ipv4Addr) -> bool {
    let m = u32::from(mask);
    u32::from(a) & m == u32::from(b) & m
}

/// Addresses to offer a camera in the network of `local`: from the top of the network down,
/// skipping the computer's own. Most networks hand out addresses from the bottom.
fn candidates(local: Ipv4Addr, mask: Ipv4Addr) -> Vec<Ipv4Addr> {
    let m = u32::from(mask);
    let network = u32::from(local) & m;
    let broadcast = network | !m;
    if broadcast.saturating_sub(network) < 4 {
        return Vec::new();
    }
    (1..=50u32)
        .filter_map(|k| broadcast.checked_sub(k))
        .filter(|ip| *ip > network)
        .map(Ipv4Addr::from)
        .filter(|ip| *ip != local)
        .collect()
}

fn unavailable(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::Unsupported, message)
}

fn camera_error(what: &str, e: GenicamError) -> Error {
    match e {
        e if held_elsewhere(&e) => Error::new(
            ErrorCode::Busy,
            "Another program is using this camera (the maker's viewer, for example). Close it and try again.",
        ),
        GenicamError::Timeout(_) => Error::timeout(format!(
            "The camera did not answer ({what}). Check its cable and power."
        )),
        e => unavailable(format!("The camera could not {what} ({e}).")),
    }
}

/// The camera refused control: another program holds it, or held it until just now.
fn held_elsewhere(e: &GenicamError) -> bool {
    matches!(
        e,
        GenicamError::Gige {
            during: "claim control",
            ..
        }
    ) && e.to_string().contains("ACCESS_DENIED")
}

fn lookup(search: &Mutex<Search>, id: &str, loopback: bool) -> Result<Device> {
    let known = |search: &Search| {
        search
            .found
            .iter()
            .find(|f| f.info.id == id)
            .map(|f| (f.device.clone(), f.info.clone()))
    };
    let mut hit = known(&search.lock());
    if hit.is_none() {
        let found = search_now(loopback);
        let mut search = search.lock();
        search.found = found;
        search.at = Some(Instant::now());
        hit = known(&search);
    }
    let (device, info) = hit.ok_or_else(|| {
        Error::not_found(format!(
            "camera \"{}\" (is it switched on and plugged in?)",
            id.split_once(':').map_or(id, |(_, rest)| rest)
        ))
    })?;
    if let Some(network) = info.off_network {
        return Err(Error::new(
            ErrorCode::NotConnected,
            format!(
                "Camera {} has address {}, outside this computer's network {network}. Give it an address in the camera list (Vision, step Image).",
                info.name,
                info.address.unwrap_or_default()
            ),
        ));
    }
    Ok(device)
}

fn run(
    id: &str,
    search: &Mutex<Search>,
    loopback: bool,
    limits: &LimitsOf,
    requests: mpsc::Receiver<Request>,
) {
    let started = Instant::now();
    let opened = loop {
        // A refusal comes before any request is taken: the waiting ones are still queued.
        match open_and_serve(id, search, loopback, limits, &requests) {
            Err(e) if e.code == ErrorCode::Busy && started.elapsed() < HELD_RETRY => {
                tracing::info!(
                    camera = id,
                    "camera still held by another program; trying again"
                );
                std::thread::sleep(Duration::from_millis(500));
            }
            ended => break ended,
        }
    };
    if let Err(e) = opened {
        tracing::warn!(camera = id, error = %e.message, "industrial camera stopped");
        // Tell whoever is waiting, and whoever asks while this thread winds down.
        while let Ok(request) = requests.recv_timeout(Duration::from_millis(200)) {
            let _ = request.reply.send(Err(e.clone()));
        }
    }
}

fn open_and_serve(
    id: &str,
    search: &Mutex<Search>,
    loopback: bool,
    limits: &LimitsOf,
    requests: &mpsc::Receiver<Request>,
) -> Result<()> {
    lookup(search, id, loopback).and_then(|device| match device {
        Device::Gige(device) => {
            let camera = blocking::connect(&device).map_err(|e| camera_error("be opened", e))?;
            serve(
                id,
                camera,
                |c| c.open_stream(StreamOptions::new()),
                limits,
                requests,
            )
        }
        Device::U3v(device) => {
            let camera =
                viva_genicam::connect_u3v(&device).map_err(|e| camera_error("be opened", e))?;
            serve(
                id,
                camera,
                |c| c.open_stream(U3vStreamOptions::default()),
                limits,
                requests,
            )
        }
    })
}

/// The pictures of an open camera, GigE or USB3.
trait Frames {
    fn next(
        &mut self,
        timeout: Duration,
    ) -> std::result::Result<Option<viva_genicam::Frame>, GenicamError>;
}

impl Frames for FrameStream {
    fn next(
        &mut self,
        timeout: Duration,
    ) -> std::result::Result<Option<viva_genicam::Frame>, GenicamError> {
        self.next_frame_blocking(timeout)
    }
}

impl Frames for U3vFrameStream {
    fn next(
        &mut self,
        timeout: Duration,
    ) -> std::result::Result<Option<viva_genicam::Frame>, GenicamError> {
        self.next_frame_blocking(timeout)
    }
}

/// Keep the camera running until nobody has asked for a while, answering every request.
/// Returns an error when the camera stops sending pictures.
fn serve<T: RegisterIo, S: Frames>(
    id: &str,
    mut camera: Camera<T>,
    open: impl FnOnce(&mut Camera<T>) -> std::result::Result<S, GenicamError>,
    limits: &LimitsOf,
    requests: &mpsc::Receiver<Request>,
) -> Result<()> {
    // Free run: a camera left waiting for a trigger would never send a picture.
    let _ = camera.set_enum("TriggerMode", "Off");
    let takes = Limits {
        exposure: range(&camera, StandardFeature::ExposureTime),
        gain: range(&camera, StandardFeature::Gain),
    };
    tracing::info!(camera = id, exposure = ?takes.exposure, gain = ?takes.gain, "industrial camera limits");
    limits.lock().insert(id.to_string(), takes);
    let mut frames = open(&mut camera).map_err(|e| camera_error("start its pictures", e))?;
    camera
        .acquisition_start()
        .map_err(|e| camera_error("start taking pictures", e))?;
    tracing::info!(camera = id, "industrial camera open");
    let mut applied: Option<CameraSettings> = None;
    let mut armed: Option<LineTrigger> = None;
    let mut kept = Kept::default();
    let mut last_request = Instant::now();
    let ended = loop {
        let wait = if armed.is_some() {
            TRIGGER_POLL
        } else {
            Duration::from_millis(20)
        };
        match requests.recv_timeout(wait) {
            Ok(first) => {
                last_request = Instant::now();
                let mut waiting = vec![first];
                waiting.extend(requests.try_iter());
                let wanted = waiting.last().and_then(|r| r.settings.clone());
                let trigger = waiting.last().and_then(|r| r.trigger);
                let mut result = Ok(());
                if trigger != armed {
                    result = arm(&mut camera, trigger);
                    // A failed change leaves the camera running free.
                    armed = if result.is_ok() { trigger } else { None };
                    kept = Kept::default();
                    drain(&mut frames);
                }
                if let Some(settings) = wanted.as_ref().filter(|w| Some(*w) != applied.as_ref()) {
                    result = result.and_then(|()| apply(&mut camera, settings));
                    if result.is_ok() {
                        applied = wanted.clone();
                        if armed.is_none() {
                            // A picture already being exposed keeps the old values.
                            let _ = fresh(&mut frames);
                        }
                    }
                }
                if let Some(trigger) = armed {
                    let hdr = hdr_of(applied.as_ref(), trigger, &takes);
                    let collected =
                        result.and_then(|()| collect(&mut camera, &mut frames, &mut kept, hdr));
                    let failed =
                        matches!(&collected, Err(e) if e.code != ErrorCode::InvalidArgument);
                    for request in waiting {
                        let _ = request
                            .reply
                            .send(collected.clone().map(|()| kept.after(request.after)));
                    }
                    if failed {
                        break collected;
                    }
                    continue;
                }
                let result = result.and_then(|()| {
                    drain(&mut frames);
                    fresh(&mut frames)
                });
                let failed = matches!(&result, Err(e) if e.code != ErrorCode::InvalidArgument);
                let taken = result.map(|frame| {
                    vec![Taken {
                        seq: 0,
                        frame,
                        at: Instant::now(),
                    }]
                });
                for request in waiting {
                    let _ = request.reply.send(taken.clone());
                }
                if failed {
                    break taken.map(|_| ());
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(trigger) = armed {
                    let hdr = hdr_of(applied.as_ref(), trigger, &takes);
                    if let Err(e) = collect(&mut camera, &mut frames, &mut kept, hdr) {
                        // A camera that cannot take the two more exposures keeps waiting
                        // for its line; the program is told at its next picture.
                        if e.code != ErrorCode::InvalidArgument {
                            break Err(e);
                        }
                    }
                } else {
                    drain(&mut frames);
                }
                if last_request.elapsed() > IDLE {
                    break Ok(());
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
        }
    };
    let _ = camera.acquisition_stop();
    if armed.is_some() {
        let _ = camera.set_enum("TriggerMode", "Off");
    }
    tracing::info!(camera = id, "industrial camera closed");
    ended
}

/// Set the camera to wait for its input line (`Some`) or to run free (`None`). Taking
/// pictures stops meanwhile: some cameras refuse a trigger change while they run.
fn arm<T: RegisterIo>(camera: &mut Camera<T>, trigger: Option<LineTrigger>) -> Result<()> {
    let _ = camera.acquisition_stop();
    let set = (|| -> Result<()> {
        let Some(t) = trigger else {
            let _ = camera.set_enum("TriggerMode", "Off");
            return Ok(());
        };
        let line = format!("Line{}", t.line);
        let _ = camera.set_enum("TriggerSelector", "FrameStart");
        camera.set_enum("TriggerSource", &line).map_err(|e| {
            Error::invalid(format!(
                "The camera cannot take its trigger from {line} ({e}). See in its manual which line is its input."
            ))
        })?;
        let edge = if t.falling {
            "FallingEdge"
        } else {
            "RisingEdge"
        };
        let _ = camera.set_enum("TriggerActivation", edge);
        camera.set_enum("TriggerMode", "On").map_err(|e| {
            Error::invalid(format!("The camera refuses to wait for a trigger ({e})."))
        })?;
        if let Some(strobe) = t.strobe {
            let out = format!("Line{strobe}");
            let refused = |e: GenicamError| {
                Error::invalid(format!(
                    "The camera cannot use {out} as a strobe output ({e}). See in its manual which line is an output."
                ))
            };
            camera.set_enum("LineSelector", &out).map_err(refused)?;
            camera.set_enum("LineMode", "Output").map_err(refused)?;
            camera
                .set_enum("LineSource", "ExposureActive")
                .map_err(refused)?;
        }
        Ok(())
    })();
    if set.is_err() {
        let _ = camera.set_enum("TriggerMode", "Off");
    }
    camera
        .acquisition_start()
        .map_err(|e| camera_error("start taking pictures", e))?;
    set
}

/// HDR on a camera that waits for its input line: the exposure set (µs), what the camera
/// takes, and the line to wait for again after the two more exposures.
#[derive(Clone)]
struct TriggeredHdr {
    us: f64,
    range: Option<[f64; 2]>,
    line: String,
}

fn hdr_of(
    applied: Option<&CameraSettings>,
    trigger: LineTrigger,
    takes: &Limits,
) -> Option<TriggeredHdr> {
    let settings = applied.filter(|s| s.hdr)?;
    Some(TriggeredHdr {
        us: settings.exposure_us?,
        range: takes.exposure,
        line: format!("Line{}", trigger.line),
    })
}

/// Keep the pictures that arrived since the last look, stamped now. With `hdr`, the camera
/// takes two more exposures right after each (a quarter and four times the one set, fired by
/// software), merged with it: the parts must stay still for those few milliseconds.
fn collect<T: RegisterIo>(
    camera: &mut Camera<T>,
    frames: &mut impl Frames,
    kept: &mut Kept,
    hdr: Option<TriggeredHdr>,
) -> Result<()> {
    loop {
        match frames.next(Duration::ZERO) {
            Ok(Some(frame)) if frame.is_complete() && frame.width > 0 && frame.height > 0 => {
                let at = Instant::now();
                match frame.to_rgb8() {
                    Ok(rgb) => {
                        let fired = Frame::new(frame.width, frame.height, rgb)?;
                        let picture = match &hdr {
                            Some(hdr) => merged(camera, frames, fired, hdr)?,
                            None => fired,
                        };
                        kept.push(picture, at)
                    }
                    Err(e) => {
                        return Err(unavailable(format!(
                            "The camera sends pictures as {:?}, which the app cannot read ({e}). Choose another pixel format in its maker's tool, for example Mono8, BayerRG8 or RGB8.",
                            frame.pixel_format
                        )))
                    }
                }
            }
            // A picture with packets missing is lost: the next trigger brings another.
            Ok(Some(_)) => continue,
            Ok(None) | Err(GenicamError::Timeout(_)) => return Ok(()),
            Err(e) => return Err(camera_error("send a picture", e)),
        }
    }
}

/// The picture `fired` by the input line merged with two more exposures taken by software
/// right after it; the camera then waits for its line again at the exposure set. A trigger
/// that comes meanwhile is lost.
fn merged<T: RegisterIo>(
    camera: &mut Camera<T>,
    frames: &mut impl Frames,
    fired: Frame,
    hdr: &TriggeredHdr,
) -> Result<Frame> {
    let exposure = |k: f64| {
        let us = hdr.us * k;
        hdr.range.map_or(us, |[min, max]| us.clamp(min, max))
    };
    let mut more = || -> Result<Vec<Frame>> {
        trigger_source(camera, "Software").map_err(|e| {
            Error::invalid(format!(
                "HDR on a triggered camera takes two more exposures fired by software, and this camera cannot be fired by software ({e}). Turn HDR off, or leave out glare instead."
            ))
        })?;
        let mut taken = Vec::with_capacity(2);
        for k in [light::HDR_EXPOSURES[0], light::HDR_EXPOSURES[2]] {
            camera
                .set_exposure_time(exposure(k))
                .map_err(|e| camera_error("change its exposure", e))?;
            camera
                .execute_command("TriggerSoftware")
                .map_err(|e| camera_error("take a picture fired by software", e))?;
            taken.push(fresh(frames)?);
        }
        Ok(taken)
    };
    let taken = more();
    // Back to the line, at the exposure set, whatever happened.
    let _ = camera.set_exposure_time(hdr.us);
    trigger_source(camera, &hdr.line).map_err(|e| camera_error("wait for its line again", e))?;
    let mut taken = taken?;
    let four = taken.pop().expect("two exposures");
    let quarter = taken.pop().expect("two exposures");
    light::fuse(&[quarter, fired, four])
}

/// Take the trigger from `source`: at once, or, on a camera that refuses while it runs, with
/// its pictures stopped meanwhile.
fn trigger_source<T: RegisterIo>(
    camera: &mut Camera<T>,
    source: &str,
) -> std::result::Result<(), GenicamError> {
    if camera.set_enum("TriggerSource", source).is_ok() {
        return Ok(());
    }
    let _ = camera.acquisition_stop();
    let set = camera.set_enum("TriggerSource", source);
    camera.acquisition_start()?;
    set
}

/// Throw away the pictures that came before now.
fn drain(frames: &mut impl Frames) {
    while let Ok(Some(_)) = frames.next(Duration::ZERO) {}
}

/// The next whole picture, as RGB.
fn fresh(frames: &mut impl Frames) -> Result<Frame> {
    for _ in 0..5 {
        match frames.next(FRAME_WAIT) {
            Ok(Some(frame)) if frame.is_complete() && frame.width > 0 && frame.height > 0 => {
                let rgb = frame.to_rgb8().map_err(|e| {
                    unavailable(format!(
                        "The camera sends pictures as {:?}, which the app cannot read ({e}). Choose another pixel format in its maker's tool, for example Mono8, BayerRG8 or RGB8.",
                        frame.pixel_format
                    ))
                })?;
                return Frame::new(frame.width, frame.height, rgb);
            }
            // A picture with packets missing: wait for the next one.
            Ok(Some(_)) => continue,
            Ok(None) => return Err(unavailable("The camera stopped sending pictures.")),
            Err(GenicamError::Timeout(_)) => {
                return Err(Error::timeout(
                    "The camera sent no picture for 3 s. Is its exposure very long, or is it waiting for a trigger?",
                ))
            }
            Err(e) => return Err(camera_error("send a picture", e)),
        }
    }
    Err(unavailable(
        "The camera's pictures keep arriving with parts missing. Check the network cable, and that the network card allows large packets (jumbo frames).",
    ))
}

/// Set exposure and gain. A value the camera refuses is an [`ErrorCode::InvalidArgument`]:
/// the camera stays open, and the picture waits until the value is changed.
fn apply<T: RegisterIo>(camera: &mut Camera<T>, settings: &CameraSettings) -> Result<()> {
    if let Some(us) = settings.exposure_us {
        let _ = camera.set_enum("ExposureAuto", "Off");
        if let Err(e) = camera.set_exposure_time(us) {
            let takes = range(camera, StandardFeature::ExposureTime);
            return Err(refused("exposure", us, " µs", takes, e));
        }
    }
    if let Some(gain) = settings.gain {
        let _ = camera.set_enum("GainAuto", "Off");
        if let Err(e) = camera.set_gain(gain) {
            let takes = range(camera, StandardFeature::Gain);
            return Err(refused("gain", gain, "", takes, e));
        }
    }
    Ok(())
}

/// The `[min, max]` the camera takes for `feature` now, when it says.
fn range<T: RegisterIo>(camera: &Camera<T>, feature: StandardFeature) -> Option<[f64; 2]> {
    let name = camera.resolve(feature).ok()?.name;
    let bounds = camera.feature_state(name).ok()?.range?;
    Some([bounds.min, bounds.max])
}

/// A value the camera did not take, with what it takes when known.
pub fn refused(
    what: &str,
    value: f64,
    unit: &str,
    takes: Option<[f64; 2]>,
    e: impl std::fmt::Display,
) -> Error {
    match takes {
        Some([min, max]) => Error::invalid(format!(
            "The camera takes {what} from {min} to {max}{unit}, not {value}{unit}."
        )),
        None => Error::invalid(format!(
            "The camera did not take {what} {value}{unit} ({e}). Try another value."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_pictures_are_handed_over_once_each_in_order() {
        let mut kept = Kept::default();
        assert!(kept.after(None).is_empty());
        let frame = Frame::new(2, 1, vec![0; 6]).unwrap();
        for _ in 0..3 {
            kept.push(frame.clone(), Instant::now());
        }
        assert_eq!(
            kept.after(None).iter().map(|t| t.seq).collect::<Vec<_>>(),
            [3]
        );
        assert_eq!(
            kept.after(Some(1))
                .iter()
                .map(|t| t.seq)
                .collect::<Vec<_>>(),
            [2, 3]
        );
        assert!(kept.after(Some(3)).is_empty());
        for _ in 0..KEEP_TRIGGERED {
            kept.push(frame.clone(), Instant::now());
        }
        // Too many unread: the oldest are dropped, the numbers go on.
        let all = kept.after(Some(0));
        assert_eq!(all.len(), KEEP_TRIGGERED);
        assert_eq!(all.last().unwrap().seq, 3 + KEEP_TRIGGERED as u64);
    }

    #[test]
    fn addresses_offered_stay_in_the_network() {
        let local = Ipv4Addr::new(192, 168, 1, 250);
        let mask = Ipv4Addr::new(255, 255, 255, 0);
        let offered = candidates(local, mask);
        assert_eq!(offered[0], Ipv4Addr::new(192, 168, 1, 254));
        assert!(!offered.contains(&local));
        assert!(offered
            .iter()
            .all(|ip| same_network(*ip, local, mask) && ip.octets()[3] != 255));
        // A network too small to share.
        assert!(candidates(local, Ipv4Addr::new(255, 255, 255, 254)).is_empty());
    }

    #[test]
    fn a_camera_outside_the_network_says_so() {
        let mut device = DeviceInfo {
            ip: Ipv4Addr::new(169, 254, 7, 9),
            mac: [0, 1, 2, 3, 4, 5],
            model: Some("MV-CS050-10GC".into()),
            manufacturer: Some("Hikrobot".into()),
            version: None,
            serial: Some(" K1234 ".into()),
            user_name: None,
            local_ip: Some(Ipv4Addr::new(192, 168, 1, 10)),
            subnet: None,
            gateway: None,
            local_netmask: Some(Ipv4Addr::new(255, 255, 255, 0)),
        };
        let found = gige_found(device.clone());
        assert_eq!(found.info.id, "gige:K1234");
        assert_eq!(found.info.name, "Hikrobot MV-CS050-10GC (K1234)");
        assert_eq!(found.info.address.as_deref(), Some("169.254.7.9"));
        assert_eq!(found.info.off_network.as_deref(), Some("192.168.1.10/24"));
        device.ip = Ipv4Addr::new(192, 168, 1, 77);
        device.serial = None;
        let found = gige_found(device);
        assert_eq!(found.info.id, "gige:00-01-02-03-04-05");
        assert!(found.info.off_network.is_none());
    }
}
