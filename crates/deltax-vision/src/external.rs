//! External detectors: programs outside the app that find the parts (Python + YOLO, OpenCV,
//! C#…). A detector is a small web server, the **Delta X Detector API**:
//!
//! ```text
//!  app                                                detector (http://host:port)
//!    ── GET /info ─────────────────────────────────▶
//!    ◀──────────── {"name": "...", "classes": {"0": "bottle"}} ──  (optional)
//!    ── POST /detect?job=<job>&width=<w>&height=<h> ─▶   finds the objects
//!       Content-Type: image/jpeg, the picture
//!    ◀──── {"objects": [{"class": 0, "box": [x1, y1, x2, y2], "confidence": 0.9}]} ──
//! ```
//!
//! The app sends the picture of the job's region; the detector answers in pixels of that
//! picture. Everything else (pixels → robot mm, pick order, belts) is the app's, as for parts
//! the app finds itself. A detector only reports what it sees: it never moves anything.
//!
//! Plain threads, no async: `detect` runs on a blocking thread already, and asking is one
//! request.

use crate::detect::{fold_angle, Window};
use crate::http::{self, Failure, Url};
use deltax_contract::*;
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_OBJECTS: usize = 10_000;
const MAX_TEXT: usize = 256;
/// How long `GET /info` may take.
const INFO_TIMEOUT: Duration = Duration::from_secs(2);
/// How often a detector that does not answer is asked again, and one that does.
const RETRY: Duration = Duration::from_secs(1);
const REFRESH: Duration = Duration::from_secs(15);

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
    pub job: &'a str,
    pub jpeg: &'a [u8],
    pub width: u32,
    pub height: u32,
}

/// The detector of one job, where the app asks it, as last heard from.
pub struct Job {
    pub id: String,
    pub name: String,
    pub url: Option<Url>,
}

/// What the app knows of the external detectors of the open project's jobs.
#[derive(Default)]
pub struct Detectors {
    entries: Mutex<HashMap<String, Arc<Entry>>>,
}

struct Entry {
    url: Option<Url>,
    /// One picture at a time: a detector may be single-threaded.
    turn: Mutex<()>,
    info: Mutex<ExternalDetectorInfo>,
    /// When `/info` was last asked, and whether it is being asked now.
    checked: Mutex<Option<Instant>>,
    probing: AtomicBool,
}

impl Entry {
    fn new(job: &Job) -> Self {
        Self {
            url: job.url.clone(),
            turn: Mutex::new(()),
            info: Mutex::new(ExternalDetectorInfo {
                job: job.id.clone(),
                job_name: job.name.clone(),
                url: job.url.as_ref().map(Url::to_string),
                problem: job.url.is_none().then(no_address),
                ..Default::default()
            }),
            checked: Mutex::new(None),
            probing: AtomicBool::new(false),
        }
    }
}

fn no_address() -> String {
    "The job has no detector yet: give the address of its detector, or a command for the app to start it.".to_string()
}

impl Detectors {
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep one entry per job of `jobs`; a job whose address changed starts afresh.
    pub fn sync(&self, jobs: &[Job]) {
        let mut entries = self.entries.lock();
        entries.retain(|id, entry| jobs.iter().any(|j| &j.id == id && j.url == entry.url));
        for job in jobs {
            let entry = entries
                .entry(job.id.clone())
                .or_insert_with(|| Arc::new(Entry::new(job)));
            entry.info.lock().job_name = job.name.clone();
        }
    }

    /// The detectors of `jobs`, in their order. Asks those due for it (`GET /info`) in the
    /// background: the answer shows the next time.
    pub fn state(&self, jobs: &[Job]) -> Vec<ExternalDetectorInfo> {
        self.sync(jobs);
        let entries = self.entries.lock();
        jobs.iter()
            .filter_map(|job| entries.get(&job.id))
            .map(|entry| {
                probe_if_due(entry);
                entry.info.lock().clone()
            })
            .collect()
    }

    /// Send `request` to the detector of `job` and wait for the objects on it.
    pub fn ask(&self, job: &Job, request: &Request, timeout: Duration) -> Result<Vec<Object>> {
        self.sync(std::slice::from_ref(job));
        let entry = self
            .entries
            .lock()
            .get(&job.id)
            .cloned()
            .ok_or_else(|| Error::internal("the job's detector was not kept"))?;
        let Some(url) = entry.url.clone() else {
            return Err(Error::new(
                ErrorCode::NotConnected,
                format!("Vision job \"{}\": {}", job.name, no_address()),
            ));
        };
        let started = Instant::now();
        let _turn = entry.turn.try_lock_for(timeout).ok_or_else(|| {
            Error::timeout(format!(
                "The external detector of vision job \"{}\" is still busy with an earlier picture.",
                job.name
            ))
        })?;
        let path = format!(
            "/detect?job={}&width={}&height={}",
            http::encode(request.job),
            request.width,
            request.height
        );
        entry.info.lock().sent += 1;
        let answer = http::request(
            &url,
            "POST",
            &path,
            Some(("image/jpeg", request.jpeg)),
            timeout.saturating_sub(started.elapsed()),
        );
        let result = match answer {
            Err(Failure::Connect(why)) => Err(Error::new(
                ErrorCode::NotConnected,
                format!(
                    "The external detector of vision job \"{}\" does not answer at {url}: is it running? ({why})",
                    job.name
                ),
            )),
            Err(Failure::Timeout) => Err(Error::timeout(format!(
                "The external detector of vision job \"{}\" did not answer within {} ms.",
                job.name,
                timeout.as_millis()
            ))),
            Err(Failure::Protocol(why)) => Err(Error::invalid(format!(
                "The external detector of vision job \"{}\" answered in a way the app cannot read: {why}.",
                job.name
            ))),
            Ok(answer) if answer.status != 200 => Err(Error::invalid(format!(
                "The external detector of vision job \"{}\" could not search the picture: {}",
                job.name,
                error_text(answer.status, &answer.body)
            ))),
            Ok(answer) => serde_json::from_slice::<Value>(&answer.body)
                .map_err(|_| "it is not JSON".to_string())
                .and_then(|value| objects(&value))
                .map_err(|why| {
                    Error::invalid(format!(
                        "The answer of the external detector of vision job \"{}\" is not valid: {why}.",
                        job.name
                    ))
                }),
        };
        let mut info = entry.info.lock();
        match &result {
            Ok(list) => {
                info.answered += 1;
                info.ready = true;
                info.problem = None;
                info.last_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                for object in list {
                    learn(&mut info.classes, object.class, object.label.as_deref());
                }
            }
            Err(e) => {
                info.failed += 1;
                if e.code == ErrorCode::NotConnected {
                    info.ready = false;
                }
                info.problem = Some(e.message.clone());
            }
        }
        result
    }
}

/// Ask `/info` in the background when it is time.
fn probe_if_due(entry: &Arc<Entry>) {
    let Some(url) = entry.url.clone() else {
        return;
    };
    let ready = entry.info.lock().ready;
    {
        let mut checked = entry.checked.lock();
        let due = match *checked {
            None => true,
            Some(at) => at.elapsed() >= if ready { REFRESH } else { RETRY },
        };
        if !due || entry.probing.swap(true, Ordering::AcqRel) {
            return;
        }
        *checked = Some(Instant::now());
    }
    // Counted before the thread starts, so a picture refused meanwhile is seen as newer.
    let before = {
        let info = entry.info.lock();
        info.answered + info.failed
    };
    let asking = entry.clone();
    let entry = entry.clone();
    let spawned = std::thread::Builder::new()
        .name("detector-info".into())
        .spawn(move || {
            let answer = http::request(&url, "GET", "/info", None, INFO_TIMEOUT);
            let mut info = entry.info.lock();
            // A picture answered or refused while `/info` was asked is newer news: its
            // reason (an HTTP 500, a broken answer) stays shown.
            if info.answered + info.failed != before {
                if let Ok(answer) = &answer {
                    if answer.status == 200 {
                        if let Ok(value) = serde_json::from_slice::<Value>(&answer.body) {
                            read_info(&mut info, &value);
                        }
                    }
                }
                drop(info);
                entry.probing.store(false, Ordering::Release);
                return;
            }
            match answer {
                Ok(answer) if answer.status == 200 => {
                    info.ready = true;
                    info.problem = None;
                    if let Ok(value) = serde_json::from_slice::<Value>(&answer.body) {
                        read_info(&mut info, &value);
                    }
                }
                // A detector without `/info` still answers pictures.
                Ok(answer) if answer.status == 404 => {
                    info.ready = true;
                    info.problem = None;
                }
                Ok(answer) => {
                    info.ready = false;
                    info.problem = Some(format!(
                        "The detector at {url} answered its /info with {}",
                        error_text(answer.status, &answer.body)
                    ));
                }
                Err(Failure::Connect(_)) => {
                    info.ready = false;
                    info.problem = Some(format!(
                        "Nothing answers at {url} yet: the detector is not running, or still starting."
                    ));
                }
                Err(Failure::Timeout) => {
                    info.ready = false;
                    info.problem = Some(format!(
                        "The detector at {url} does not answer its /info within {} s.",
                        INFO_TIMEOUT.as_secs()
                    ));
                }
                Err(Failure::Protocol(why)) => {
                    info.ready = false;
                    info.problem = Some(format!(
                        "Something at {url} answers, but not as a detector: {why}."
                    ));
                }
            }
            drop(info);
            entry.probing.store(false, Ordering::Release);
        });
    if spawned.is_err() {
        // Asked again the next time.
        asking.probing.store(false, Ordering::Release);
    }
}

/// `{"name": "...", "classes": {"0": "bottle"} | ["bottle", ...]}`.
fn read_info(info: &mut ExternalDetectorInfo, value: &Value) {
    if let Some(name) = value.get("name").and_then(Value::as_str) {
        let name = name.trim();
        info.name = (!name.is_empty()).then(|| name.chars().take(MAX_TEXT).collect());
    }
    match value.get("classes") {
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

/// A detector's error in words: its `{"error": "..."}`, else the start of what it said.
fn error_text(status: u16, body: &[u8]) -> String {
    let said = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .or_else(|| v.get("detail"))
                .and_then(|e| e.as_str().map(str::to_string))
        })
        .unwrap_or_else(|| {
            String::from_utf8_lossy(body)
                .trim()
                .chars()
                .take(300)
                .collect()
        });
    if said.is_empty() {
        format!("HTTP {status}.")
    } else {
        format!("HTTP {status}: {said}")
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

/// The objects of a `/detect` answer.
fn objects(answer: &Value) -> std::result::Result<Vec<Object>, String> {
    let list = answer
        .get("objects")
        .and_then(Value::as_array)
        .ok_or("\"objects\" must be a list (an empty one when nothing is seen)")?;
    if list.len() > MAX_OBJECTS {
        return Err(format!("more than {MAX_OBJECTS} objects"));
    }
    list.iter()
        .enumerate()
        .map(|(i, item)| object(item).map_err(|why| format!("object {i}: {why}")))
        .collect()
}

fn object(item: &Value) -> std::result::Result<Object, String> {
    let class = item
        .get("class")
        .and_then(Value::as_f64)
        .ok_or("\"class\" must be a whole number")?;
    if class.fract() != 0.0 || class < i32::MIN as f64 || class > i32::MAX as f64 {
        return Err("\"class\" must be a whole number".into());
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
    let numbers = |value: &Value, n: usize, what: &str| -> std::result::Result<Vec<f64>, String> {
        let list: Option<Vec<f64>> = value.as_array().filter(|a| a.len() == n).and_then(|a| {
            a.iter()
                .map(|v| v.as_f64().filter(|f| f.is_finite()))
                .collect()
        });
        list.ok_or_else(|| format!("\"{what}\" must be {n} numbers"))
    };
    let (x, y, w, h, angle) = match (item.get("box"), item.get("rbox")) {
        (Some(b), None) => {
            let b = numbers(b, 4, "box")?;
            let (x1, y1, x2, y2) = (b[0], b[1], b[2], b[3]);
            if x2 < x1 || y2 < y1 {
                return Err("\"box\" is [x1, y1, x2, y2] with x2 ≥ x1 and y2 ≥ y1".into());
            }
            ((x1 + x2) / 2.0, (y1 + y2) / 2.0, x2 - x1, y2 - y1, 0.0)
        }
        (None, Some(r)) => {
            let r = match r {
                Value::Object(_) => {
                    let get = |key: &str| {
                        r.get(key)
                            .and_then(Value::as_f64)
                            .filter(|f| f.is_finite())
                            .ok_or_else(|| format!("\"rbox.{key}\" must be a number"))
                    };
                    vec![get("cx")?, get("cy")?, get("w")?, get("h")?, get("angle")?]
                }
                _ => numbers(r, 5, "rbox")?,
            };
            if r[2] < 0.0 || r[3] < 0.0 {
                return Err("the sides of \"rbox\" cannot be negative".into());
            }
            (r[0], r[1], r[2], r[3], r[4])
        }
        (Some(_), Some(_)) => return Err("give \"box\" or \"rbox\", not both".into()),
        (None, None) => return Err("give its \"box\" [x1, y1, x2, y2] or its \"rbox\"".into()),
    };
    Ok(Object {
        class: class as i32,
        label,
        confidence,
        x,
        y,
        w,
        h,
        angle,
    })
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
    use serde_json::json;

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
    fn answers_are_checked_with_the_reason() {
        let ok = json!({"objects": [
            {"class": 2, "box": [10, 20, 30, 60], "label": "can"},
            {"class": 1, "rbox": {"cx": 5, "cy": 6, "w": 8, "h": 2, "angle": 30}, "confidence": 0.7},
            {"class": 0, "rbox": [5, 6, 8, 2, -10]}
        ]});
        let list = objects(&ok).unwrap();
        assert_eq!((list[0].class, list[0].confidence), (2, 1.0));
        assert_eq!(
            (list[0].x, list[0].y, list[0].w, list[0].h, list[0].angle),
            (20.0, 40.0, 20.0, 40.0, 0.0)
        );
        assert_eq!(list[0].label.as_deref(), Some("can"));
        assert_eq!(
            (list[1].w, list[1].angle, list[1].confidence),
            (8.0, 30.0, 0.7)
        );
        assert_eq!(list[2].angle, -10.0);
        assert!(objects(&json!({"objects": []})).unwrap().is_empty());
        let broken = [
            json!({}),
            json!({"objects": {}}),
            json!({"objects": [{"class": 1.5, "box": [0, 0, 1, 1]}]}),
            json!({"objects": [{"box": [0, 0, 1, 1]}]}),
            json!({"objects": [{"class": 1}]}),
            json!({"objects": [{"class": 1, "box": [0, 0, 1]}]}),
            json!({"objects": [{"class": 1, "box": [5, 0, 1, 1]}]}),
            json!({"objects": [{"class": 1, "box": [0, 0, 1, 1], "rbox": [0, 0, 1, 1, 0]}]}),
            json!({"objects": [{"class": 1, "rbox": {"cx": 0, "cy": 0, "w": -1, "h": 1, "angle": 0}}]}),
            json!({"objects": [{"class": 1, "box": [0, 0, 1, 1], "confidence": 1.2}]}),
        ];
        for answer in broken {
            assert!(objects(&answer).is_err(), "{answer}");
        }
    }

    #[test]
    fn info_names_the_detector_and_lists_its_types() {
        let mut info = ExternalDetectorInfo::default();
        read_info(
            &mut info,
            &json!({"name": " YOLO ", "classes": {"1": "can", "0": "bottle", "x": "?"}}),
        );
        assert_eq!(info.name.as_deref(), Some("YOLO"));
        let classes: Vec<_> = info
            .classes
            .iter()
            .map(|c| (c.class, c.label.clone().unwrap()))
            .collect();
        assert_eq!(classes, [(0, "bottle".to_string()), (1, "can".to_string())]);
        let mut listed = ExternalDetectorInfo::default();
        read_info(&mut listed, &json!({"classes": ["a", "b"]}));
        assert_eq!(listed.classes.len(), 2);
        assert_eq!(listed.classes[1].label.as_deref(), Some("b"));
    }

    #[test]
    fn errors_say_what_the_detector_said() {
        assert_eq!(
            error_text(500, br#"{"error": "CUDA out of memory"}"#),
            "HTTP 500: CUDA out of memory"
        );
        assert_eq!(error_text(422, br#"{"detail": "bad"}"#), "HTTP 422: bad");
        assert_eq!(error_text(404, b"Not Found"), "HTTP 404: Not Found");
        assert_eq!(error_text(502, b""), "HTTP 502.");
    }
}
