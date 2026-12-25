//! Tracking in programs: the parts on a belt, shared by every program that runs.
//!
//! ```text
//! captureAndDetect(t)                     takes a picture with vision job t and brings the
//!                                          table of its parts up to date
//! claimObject(t, #P, "owner", x0, x1, y0, y1[, type[, leaseMs[, which]]])
//!                                          gives one part inside the area to "owner":
//!                                          #P.Found, .UID, .X, .Y, .A, .Time, .Belt …
//! completeObject(t, #P.UID, "owner")      it was picked
//! releaseObject(t, #P.UID, "owner")       it was not: someone else may take it
//! waitSensor(t, #S[, timeoutMs])          the next moment the sensor of the job's belt
//!                                          switched: #S.Found, .Time, .Travel …
//! addCarton(t, #S, #Places[, type])       a tray's places on the list, as one carton the
//!                                          sensor saw at #S
//! ```
//!
//! `t` is a vision job: its name in quotes, or its number (0 is the first job in the Vision
//! panel), which is how programs of Delta X Software 2 say it. One program takes the
//! pictures; any number of programs (one per robot) claim parts from the same table, and no
//! two of them ever get the same part, also when their jobs are two and watch one belt. A part
//! that failed a check is only given to who asks for it (`which`). The table also shows as variables, as in the old
//! app: `#<list>.Count`, `#<list>.0.X` … (the job's list name) and `#Tracking.<n>.State` ….
//!
//! Positions are where the part is at the moment of the command (`.Time`, device clock), in
//! the coordinates of the job's calibration: `SYNC #P.Belt AT #P.Time` follows it from
//! there. The camera takes no pictures by itself: `pauseCamera` and `resumeCamera` are
//! accepted and do nothing. A belt job may say when its pictures are taken
//! (`Belt::pictures`): every so many mm of belt travel (`captureAndDetect` waits for it), or
//! when the camera's input line fires (`captureAndDetect` takes in every picture the line
//! fired since its last call, each where the belt had the parts at that moment).

use crate::tracks::{Area, CartonEnd, Plane, Reach, Sighted, Table, Taken, Track, View, Which};
use crate::vision_ext::{
    belt_value, blocking, moment, number, number_of, row, sim_tool, text, BeltRide, Ride,
    VisionExtension,
};
use deltax_contract::*;
use deltax_vision::{calib, Sighting, TriggerCursor};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::Duration;

/// Names programs call, lower-case.
pub(crate) const NAMES: [&str; 18] = [
    "captureanddetect",
    "updatetracking",
    "claimobject",
    "releaseobject",
    "completeobject",
    "removeobject",
    "objectsinarea",
    "getobjectinarea",
    "setobjectoffset",
    "addobject",
    "clearobjects",
    "deletefirstobject",
    "deleteobject",
    "pausecamera",
    "capturecamera",
    "resumecamera",
    "waitsensor",
    "addcarton",
];

/// A claim is refused when the last picture is older than this, s: a camera that stopped
/// must stop the picking too.
const MAX_VISION_AGE_S: f64 = 2.0;
/// How long a claim lasts when the program does not say, ms.
const DEFAULT_LEASE_MS: f64 = 30_000.0;
/// How long `captureAndDetect` waits for a camera's input line to fire before it returns
/// with no picture.
const TRIGGER_WAIT: Duration = Duration::from_millis(200);
/// How often meanwhile it looks.
const TRIGGER_LOOK: Duration = Duration::from_millis(5);
/// The longest `captureAndDetect` waits for the belt to run its travel between pictures: a
/// standing belt still gets a picture this often.
const TRAVEL_WAIT_AT_MOST: Duration = Duration::from_secs(1);
/// The moments a belt's sensor switched that are kept until a program asks, at most.
const MAX_SENSOR_HITS: usize = 64;
/// How long the list of the jobs' sensors is used before it is looked up again, s.
const SENSOR_SETUP_AGE_S: f64 = 0.5;

/// Two jobs' belts whose directions are at least this alike (the cosine between them) may be
/// one belt.
const SAME_WAY: f64 = 0.9;

/// One moment a belt's sensor switched.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hit {
    /// Device clock, s.
    at: f64,
    /// How far the belt had run then, when its encoder said.
    travel: Option<f64>,
}

/// What the app knows of one belt's sensor.
#[derive(Default)]
struct SensorWatch {
    signal: String,
    falling: bool,
    /// What it read last.
    value: Option<f64>,
    /// The moments it switched that no program has asked for yet, oldest first.
    hits: VecDeque<Hit>,
    /// How often it switched since the app began to watch it.
    count: u64,
    /// Why it cannot be read now.
    problem: Option<String>,
}

/// A job whose belt has a sensor: its id, name, list and the sensor.
type SensorJob = (String, String, String, BeltSensor);

/// Which table a command means.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Source {
    /// The parts of a vision job.
    Job {
        id: String,
        name: String,
        /// Its place in the Vision panel's list, from 0: its tracking number.
        index: usize,
        /// The job's list name: the table shows as `#<list>`.
        list: String,
    },
    /// A list a program filled by hand (`addObject`) that belongs to no job.
    Hand { list: String },
}

impl Source {
    fn key(&self) -> String {
        match self {
            Source::Job { id, .. } => format!("job\u{1f}{id}"),
            Source::Hand { list } => format!("list\u{1f}{}", list.to_ascii_lowercase()),
        }
    }

    fn list(&self) -> &str {
        match self {
            Source::Job { list, .. } | Source::Hand { list } => list,
        }
    }
}

#[derive(Default)]
struct Entry {
    table: Table,
    /// How its belt was followed when the table was last used: another belt empties it.
    belt: String,
    /// The encoder has said how far the belt has run at least once.
    encoder_seen: bool,
    /// When the newest picture taken in was taken, device clock, s.
    newest: Option<f64>,
    /// The name of a list made by hand, as the program wrote it.
    list: String,
    /// The pictures of a camera that waits for its input line handed over so far.
    cursor: TriggerCursor,
    /// How far the belt had run when the newest picture was taken, belt mm.
    pictured_travel: Option<f64>,
}

/// Every table, and the one each program used last.
#[derive(Default)]
pub(crate) struct Trackings {
    tables: HashMap<String, Entry>,
    /// `deleteObject` and `captureCamera` name no table: they mean the program's last one.
    current: HashMap<String, Source>,
    /// The sensor of each job's belt that has one, by job id.
    sensors: HashMap<String, SensorWatch>,
    /// The jobs with a sensor, and when that was looked up (device clock, s).
    sensor_jobs: Option<(f64, Vec<SensorJob>)>,
}

/// How a belt is followed, as one word: another word is another belt, or another speed.
fn belt_word(ride: &Option<BeltRide>) -> String {
    match ride {
        Some(ride) => format!("{:.6?} {:?}", ride.direction, ride.ride),
        None => String::new(),
    }
}

fn entry<'a>(all: &'a mut Trackings, source: &Source, ride: &Option<BeltRide>) -> &'a mut Entry {
    let entry = all.tables.entry(source.key()).or_default();
    let belt = belt_word(ride);
    if entry.belt != belt {
        // Positions on another belt (or at another speed) mean nothing on this one.
        if !entry.belt.is_empty() || ride.is_some() {
            entry.table.reset();
            entry.newest = None;
        }
        entry.belt = belt;
        entry.encoder_seen = false;
    }
    entry
        .table
        .set_direction(ride.as_ref().map_or([0.0; 2], |r| r.direction));
    if let Source::Hand { list } = source {
        entry.list = list.clone();
    }
    entry
}

fn sighted(part: &FoundPart) -> Option<Sighted> {
    Some(Sighted {
        kind: part.part,
        label: part.name.clone(),
        x: part.x?,
        y: part.y?,
        width: part.width_mm.unwrap_or(0.0),
        length: part.length_mm.unwrap_or(0.0),
        angle: part.angle_robot,
        directed: part.angle_period == Some(360.),
        confidence: part.score,
        part: part.clone(),
    })
}

fn flag(value: bool) -> VarValue {
    VarValue::Bool(value)
}

fn count(value: usize) -> VarValue {
    VarValue::Number(value as f64)
}

fn wall_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

/// `-1` (or nothing) means any kind.
fn kind_of(value: Option<&VarValue>) -> Option<u32> {
    number_of(value)
        .filter(|n| *n >= 0.0)
        .map(|n| n.round() as u32)
}

/// The last word of `claimObject` and `objectsInArea`: which parts are asked for.
fn which_of(command: &str, value: Option<&VarValue>) -> Result<Which> {
    let Some(word) = text(value) else {
        return Ok(Which::Good);
    };
    match word.trim().to_ascii_lowercase().as_str() {
        "good" => Ok(Which::Good),
        "failed" => Ok(Which::Failed),
        "any" => Ok(Which::Any),
        _ => Err(Error::invalid(format!(
            "{command}: \"{word}\" is not \"good\", \"failed\" or \"any\"."
        ))),
    }
}

fn uid_of(value: Option<&VarValue>) -> Option<u64> {
    number_of(value)
        .filter(|n| *n >= 0.0)
        .map(|n| n.round() as u64)
}

/// One part as programs read it. `travel`: how far the belt has run now (`None`: not known,
/// the part is given where it was last seen).
fn fields(
    table: &Table,
    track: &Track,
    travel: Option<f64>,
    now: f64,
    plane: Option<Plane>,
) -> BTreeMap<String, VarValue> {
    let [x, y, z] = table.pick_point(track, travel);
    let [x, y] = plane.map_or([x, y], |p| p.apply([x, y]));
    let turned = plane.map_or(0.0, |p| p.degrees());
    let wall = wall_ms();
    // Everything `detect` says of a part, so that a program reads the same fields whichever
    // way it got it; what the table knows better replaces it below.
    let mut map = row(&track.part);
    for name in ["Kind", "Text", "Code"] {
        map.entry(name.to_string())
            .or_insert_with(|| VarValue::Text(String::new()));
    }
    if let Some(lean) = track.part.lean {
        map.insert("Lean".to_string(), number(fold_degrees(lean + turned)));
    }
    let mut put = |name: &str, value: VarValue| {
        map.insert(name.to_string(), value);
    };
    put("UID", VarValue::Number(track.uid as f64));
    put("Type", VarValue::Number(track.kind as f64));
    put("Label", VarValue::Text(track.label.clone()));
    put("Confidence", number(track.confidence));
    put("ExternalId", VarValue::Text(String::new()));
    put("X", number(x));
    put("Y", number(y));
    put("Z", number(z));
    put("W", number(track.width));
    put("L", number(track.length));
    put("A", number(fold_degrees(track.pick_angle() + turned)));
    put("AngleKnown", flag(track.angle_known));
    put("Directed", flag(track.directed));
    put("IsPicked", flag(track.picked));
    put("IsClaimed", flag(track.owner.is_some()));
    put(
        "ClaimOwner",
        VarValue::Text(track.owner.clone().unwrap_or_default()),
    );
    put(
        "ClaimExpiresAt",
        VarValue::Number(match track.owner {
            Some(_) => (wall + (track.lease_until - now) * 1000.0).round(),
            None => 0.0,
        }),
    );
    put("State", VarValue::Text(track.state().to_string()));
    put("Confirmed", flag(track.confirmed));
    put("HitCount", VarValue::Number(track.hits as f64));
    put("MissedFrames", VarValue::Number(track.misses as f64));
    put(
        "LastSeenAt",
        VarValue::Number((wall - (now - track.seen_at) * 1000.0).round()),
    );
    map
}

/// What a claim that found nothing gives: every field a program may read, empty.
fn nothing(status: &str, frame_id: u64) -> BTreeMap<String, VarValue> {
    let mut map = BTreeMap::new();
    let mut put = |name: &str, value: VarValue| {
        map.insert(name.to_string(), value);
    };
    for name in ["Failed", "Kind", "Text", "Code"] {
        put(name, VarValue::Text(String::new()));
    }
    for name in ["Pass", "Checked", "U", "V", "Ignored"] {
        put(name, VarValue::Number(0.0));
    }
    put("Found", flag(false));
    put("Directed", flag(false));
    put("AngleKnown", flag(false));
    put("UID", VarValue::Number(-1.0));
    put("Type", VarValue::Number(-1.0));
    put("Label", VarValue::Text(String::new()));
    put("Confidence", VarValue::Number(0.0));
    put("ExternalId", VarValue::Text(String::new()));
    for name in ["X", "Y", "Z", "W", "L", "A", "ClaimExpiresAt"] {
        put(name, VarValue::Number(0.0));
    }
    put("ClaimOwner", VarValue::Text(String::new()));
    put("Status", VarValue::Text(status.to_string()));
    put("TrackState", VarValue::Text(String::new()));
    put("FrameId", VarValue::Number(frame_id as f64));
    map
}

/// An angle brought back to (−180, 180] degrees.
pub(crate) fn fold_degrees(a: f64) -> f64 {
    let a = a % 360.0;
    if a > 180.0 {
        a - 360.0
    } else if a <= -180.0 {
        a + 360.0
    } else {
        a
    }
}

/// The cartons of a table as programs read them: `#<list>.Cartons.Seen`, `.Full`, `.Short`,
/// `.Open` and `.Last` (the last that ended).
fn cartons_value(table: &Table) -> VarValue {
    let c = table.carton_count;
    let mut map = BTreeMap::from([
        ("Seen".to_string(), VarValue::Number(c.seen as f64)),
        ("Full".to_string(), VarValue::Number(c.full as f64)),
        ("Short".to_string(), VarValue::Number(c.short as f64)),
        ("Open".to_string(), count(table.open_cartons())),
    ]);
    if let Some((id, end, places, empty)) = c.last {
        map.insert(
            "Last".to_string(),
            VarValue::Map(BTreeMap::from([
                ("Id".to_string(), VarValue::Number(id as f64)),
                ("Full".to_string(), flag(end == CartonEnd::Full)),
                ("Places".to_string(), count(places)),
                ("Empty".to_string(), count(empty)),
            ])),
        );
    }
    VarValue::Map(map)
}

/// A place at `p` (a table's coordinates), carried along `way`, has gone out of the reach of
/// every robot: it is past each one's reach and moving away. Never with no robot known.
fn gone_from_all(reaches: &[(Option<Plane>, f64)], p: [f64; 2], way: [f64; 2]) -> bool {
    !reaches.is_empty()
        && reaches.iter().all(|(plane, radius)| {
            let q = plane.map_or(p, |pl| pl.apply(p));
            let v = plane.map_or(way, |pl| pl.turn(way));
            q[0].hypot(q[1]) > *radius && q[0] * v[0] + q[1] * v[1] > 0.0
        })
}

/// The points of a tray (a list of points) as places of a carton, with their heights.
fn carton_places(value: &VarValue, kind: u32) -> Option<Vec<(Sighted, f64)>> {
    let VarValue::List(items) = value else {
        return None;
    };
    let place = |x: f64, y: f64| Sighted {
        kind,
        x,
        y,
        angle: Some(0.0),
        confidence: 1.0,
        ..Sighted::default()
    };
    let places: Option<Vec<(Sighted, f64)>> = items
        .iter()
        .map(|item| match item {
            VarValue::Point3(p) => Some((place(p.x, p.y), p.z)),
            VarValue::Point2(p) => Some((place(p.x, p.y), 0.0)),
            VarValue::Map(m) => {
                let n = |k: &str| m.get(k).and_then(VarValue::as_number);
                Some((place(n("X")?, n("Y")?), n("Z").unwrap_or(0.0)))
            }
            _ => None,
        })
        .collect();
    places.filter(|p| {
        !p.is_empty()
            && p.iter()
                .all(|(s, z)| s.x.is_finite() && s.y.is_finite() && z.is_finite())
    })
}

/// The affine map that best takes the first calibration's coordinates to the second's, over
/// the picture both were made on: two robots' frames on one plane differ by a turn and a
/// shift (and a hair of scale). `None` when either has no fit.
pub(crate) fn plane_between(first: &Calibration, other: &Calibration) -> Option<Plane> {
    let size = first.image_size.or(other.image_size)?;
    let (w, h) = (size[0] as f64, size[1] as f64);
    if w < 2.0 || h < 2.0 {
        return None;
    }
    let a = calib::mapping(first)?.for_width(size[0]);
    let b = calib::mapping(other)?.for_width(size[0]);
    let mut pairs = Vec::new();
    for i in 0..7 {
        for j in 0..7 {
            let pixel = [
                w * (0.1 + 0.8 * i as f64 / 6.0),
                h * (0.1 + 0.8 * j as f64 / 6.0),
            ];
            let (p, q) = (a.apply(pixel), b.apply(pixel));
            if p.iter().chain(&q).all(|v| v.is_finite()) {
                pairs.push((p, q));
            }
        }
    }
    if pairs.len() < 3 {
        return None;
    }
    let n = pairs.len() as f64;
    let mean = [
        pairs.iter().map(|(p, _)| p[0]).sum::<f64>() / n,
        pairs.iter().map(|(p, _)| p[1]).sum::<f64>() / n,
    ];
    // Least squares on centred coordinates, one output at a time.
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for (p, _) in &pairs {
        let (x, y) = (p[0] - mean[0], p[1] - mean[1]);
        sxx += x * x;
        sxy += x * y;
        syy += y * y;
    }
    let det = sxx * syy - sxy * sxy;
    if det.abs() < 1e-9 {
        return None;
    }
    let mut m = [[0.0; 3]; 2];
    for (k, row) in m.iter_mut().enumerate() {
        let (mut sxt, mut syt, mut st) = (0.0, 0.0, 0.0);
        for (p, q) in &pairs {
            let (x, y) = (p[0] - mean[0], p[1] - mean[1]);
            sxt += x * q[k];
            syt += y * q[k];
            st += q[k];
        }
        let a = (sxt * syy - syt * sxy) / det;
        let b = (syt * sxx - sxt * sxy) / det;
        let c = st / n - a * mean[0] - b * mean[1];
        *row = [a, b, c];
    }
    Some(Plane(m))
}

/// From `first`'s coordinates to `robot`'s, through the first camera (each entry: the
/// calibrations of one camera, the camera's first one first) that both robots are calibrated
/// with. A camera's first calibration made before robots were named is `first`'s. `None` for
/// `first` itself, and when no camera is calibrated with both.
pub(crate) fn plane_through_cameras(
    cameras: &[Vec<Calibration>],
    first: &str,
    robot: &str,
) -> Option<Plane> {
    if robot.eq_ignore_ascii_case(first) {
        return None;
    }
    cameras.iter().find_map(|all| {
        let of = |id: &str| {
            all.iter()
                .enumerate()
                .find(|(n, c)| match c.robot.as_deref() {
                    Some(r) => r.eq_ignore_ascii_case(id),
                    None => *n == 0 && id.eq_ignore_ascii_case(first),
                })
        };
        let ((_, a), (_, b)) = (of(first)?, of(robot)?);
        plane_between(a, b)
    })
}

impl VisionExtension {
    /// The table a program means by `id`: a job's number or name, or a list made by hand.
    fn tracking_source(&self, id: Option<&VarValue>) -> Result<Source> {
        let jobs = self.vision.jobs();
        let of_job = |index: usize, job: &VisionJob| Source::Job {
            id: job.id.clone(),
            name: job.name.clone(),
            index,
            list: job.output.list.clone(),
        };
        match id {
            Some(VarValue::Number(n)) if n.is_finite() && *n >= 0.0 => {
                let index = n.round() as usize;
                jobs.get(index).map(|job| of_job(index, job)).ok_or_else(|| {
                    Error::invalid(match jobs.len() {
                        0 => format!(
                            "There is no tracking {index}: this project has no vision job yet. Make one in the Vision panel (tracking 0 is the first job in its list)."
                        ),
                        n => format!(
                            "There is no tracking {index}: this project has {n} vision job(s), numbered from 0 in the order of the Vision panel. A job can also be called by its name in quotes."
                        ),
                    })
                })
            }
            Some(VarValue::Text(name)) if !name.trim().is_empty() => {
                let name = self.job_named(name)?;
                let name = name.trim();
                let job = jobs
                    .iter()
                    .position(|j| j.id == name)
                    .or_else(|| jobs.iter().position(|j| j.name.eq_ignore_ascii_case(name)));
                if let Some(index) = job {
                    return Ok(of_job(index, &jobs[index]));
                }
                let hand = Source::Hand {
                    list: name.to_string(),
                };
                match self.tracking.lock().tables.get(&hand.key()) {
                    Some(entry) => Ok(Source::Hand {
                        list: entry.list.clone(),
                    }),
                    None => Err(Error::invalid(format!(
                        "There is no vision job called \"{name}\", and no list of that name made with addObject."
                    ))),
                }
            }
            _ => Err(Error::invalid(
                "A tracking command needs a vision job: its name in quotes, or its number (0 is the first job in the Vision panel).",
            )),
        }
    }

    /// The table a list name means (`addObject`, `clearObjects`): the job that publishes
    /// that list, else a list made by hand.
    fn list_source(&self, list: &str) -> Source {
        let jobs = self.vision.jobs();
        match jobs
            .iter()
            .position(|j| j.output.list.eq_ignore_ascii_case(list))
        {
            Some(index) => Source::Job {
                id: jobs[index].id.clone(),
                name: jobs[index].name.clone(),
                index,
                list: jobs[index].output.list.clone(),
            },
            None => Source::Hand {
                list: list.to_string(),
            },
        }
    }

    /// The table a command without one means: the program's last, else tracking 0.
    fn current_source(&self, program: &str) -> Result<Source> {
        let last = self.tracking.lock().current.get(program).cloned();
        match last {
            Some(source) => Ok(source),
            None => self.tracking_source(Some(&VarValue::Number(0.0))),
        }
    }

    /// How the belt of a table is followed, without touching a device.
    fn ride_of(&self, source: &Source) -> Result<Option<BeltRide>> {
        match source {
            Source::Job { id, name, .. } => {
                let job = self.vision.job(id)?;
                match &job.belt {
                    Some(belt) => {
                        BeltRide::of(name, belt).map(|ride| Some(ride.carried(self.belt_way(&job))))
                    }
                    None => Ok(None),
                }
            }
            Source::Hand { .. } => Ok(None),
        }
    }

    /// Whether parts may be handed out now (`READY`, or why not), and how far the belt has
    /// run (`None`: its encoder does not say).
    fn health(
        &self,
        entry: &mut Entry,
        ride: &Option<BeltRide>,
        now: f64,
    ) -> (&'static str, Option<f64>) {
        let travel = match ride {
            Some(ride) => self.travel(ride, now).ok(),
            None => Some(0.0),
        };
        let by_encoder = matches!(
            ride,
            Some(BeltRide {
                ride: Ride::Encoder { .. },
                ..
            })
        );
        entry.encoder_seen |= by_encoder && travel.is_some();
        let table = &entry.table;
        let status = match table.pictured_at {
            None if !table.by_hand => "VISION_NOT_READY",
            Some(at) if now - at > MAX_VISION_AGE_S => "VISION_STALE",
            _ if travel.is_none() && entry.encoder_seen => "ENCODER_STALE",
            _ if travel.is_none() => "ENCODER_NOT_READY",
            _ => "READY",
        };
        (status, travel)
    }

    /// From the table's coordinates to `robot`'s, when `robot` has a calibration of its own
    /// with the job's camera. The table is in the coordinates of the robot of the camera's
    /// first calibration: for that one, and for a robot without its own, `None`.
    ///
    /// A job without a camera (its places put on its list by a sensor's program) has them in
    /// the coordinates of the project's first robot: another robot gets them in its own
    /// through a camera both robots are calibrated with.
    fn robot_plane(&self, source: &Source, robot: Option<&str>) -> Option<Plane> {
        let robot = robot?;
        let Source::Job { id, .. } = source else {
            return None;
        };
        let job = self.vision.job(id).ok()?;
        let Some(camera) = job.camera.as_deref().filter(|c| !c.is_empty()) else {
            let first = self
                .devices
                .configs()
                .into_iter()
                .find(|c| c.kind == DeviceKind::Robot)?;
            return plane_through_cameras(&self.every_calibration(), &first.id, robot);
        };
        let all = self.vision.calibrations(camera);
        let is = |c: &Calibration| {
            c.robot
                .as_deref()
                .is_some_and(|r| r.eq_ignore_ascii_case(robot))
        };
        let first = all.first()?;
        if is(first) {
            return None;
        }
        plane_between(first, all.iter().find(|c| is(c))?)
    }

    /// The robot whose coordinates the parts of `job` come in.
    pub(crate) fn job_robot(&self, job: &str) -> Option<String> {
        let source = self
            .tracking_source(Some(&VarValue::Text(job.to_string())))
            .ok()?;
        self.table_robot(&source)
    }

    /// From the coordinates the parts of `job` come in to those of `robot`: `None` when they
    /// are the same, an error when the app does not know how the two stand.
    pub(crate) fn plane_to(&self, job: &str, robot: &str) -> Result<Option<Plane>> {
        let source = self.tracking_source(Some(&VarValue::Text(job.to_string())))?;
        let same = self
            .table_robot(&source)
            .is_none_or(|own| own.eq_ignore_ascii_case(robot));
        if same {
            return Ok(None);
        }
        self.robot_plane(&source, Some(robot))
            .map(Some)
            .ok_or_else(|| {
                Error::invalid(format!(
                    "The camera of vision job \"{job}\" is not calibrated with {robot}: calibrate it with that robot too (Vision, step Calibration)."
                ))
            })
    }

    /// The calibrations of every camera a job uses, each camera's first one first.
    fn every_calibration(&self) -> Vec<Vec<Calibration>> {
        let mut cameras: Vec<String> = self
            .vision
            .jobs()
            .into_iter()
            .filter_map(|j| j.camera)
            .filter(|c| !c.is_empty())
            .collect();
        cameras.sort_unstable();
        cameras.dedup();
        cameras
            .iter()
            .map(|c| self.vision.calibrations(c))
            .collect()
    }

    /// What robots hold or took off `source`'s belt through the other jobs that watch it, in
    /// `source`'s coordinates, where the belt has it now. Two jobs are taken to watch one belt
    /// when their belts run the same way; a part is then known by its place, so nothing has
    /// to be set. A job whose place against this one is not known counts as another belt.
    fn taken_elsewhere(
        &self,
        all: &Trackings,
        source: &Source,
        ride: &Option<BeltRide>,
        now: f64,
    ) -> Vec<Taken> {
        let (Source::Job { id: own, .. }, Some(ride)) = (source, ride) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut calibrations = None;
        let mut mine = None;
        for (index, job) in self.vision.jobs().into_iter().enumerate() {
            let seen = job.camera.as_deref().is_some_and(|c| !c.is_empty());
            if job.id == *own || !seen || job.belt.is_none() {
                continue;
            }
            let other = Source::Job {
                id: job.id,
                name: job.name,
                index,
                list: job.output.list,
            };
            let Some(entry) = all.tables.get(&other.key()) else {
                continue;
            };
            let Some(its) = self.ride_of(&other).ok().flatten() else {
                continue;
            };
            let Ok(travel) = self.travel(&its, now) else {
                continue;
            };
            let its = Some(its);
            if entry.belt != belt_word(&its) {
                continue;
            }
            let taken = entry.table.taken(travel, now);
            if taken.is_empty() {
                continue;
            }
            let mine = mine.get_or_insert_with(|| self.table_robot(source));
            let plane = match (self.table_robot(&other), mine.as_deref()) {
                (Some(from), Some(to)) if !from.eq_ignore_ascii_case(to) => {
                    let known = calibrations.get_or_insert_with(|| self.every_calibration());
                    match plane_through_cameras(known, &from, to) {
                        Some(plane) => Some(plane),
                        None => continue,
                    }
                }
                _ => None,
            };
            let way = entry.table.direction();
            let way = plane.map_or(way, |p| p.turn(way));
            let own_way = ride.direction;
            let along = way[0] * own_way[0] + way[1] * own_way[1];
            if along < SAME_WAY * way[0].hypot(way[1]) * own_way[0].hypot(own_way[1]) {
                continue;
            }
            out.extend(taken.into_iter().map(|t| Taken {
                at: plane.map_or(t.at, |p| p.apply(t.at)),
                ..t
            }));
        }
        out
    }

    /// The robot a table's coordinates are in: the one of the first calibration of the job's
    /// camera, else the project's first robot.
    fn table_robot(&self, source: &Source) -> Option<String> {
        let first = || {
            self.devices
                .configs()
                .into_iter()
                .find(|c| c.kind == DeviceKind::Robot)
                .map(|c| c.id)
        };
        let Source::Job { id, .. } = source else {
            return first();
        };
        let job = self.vision.job(id).ok()?;
        match job.camera.as_deref().filter(|c| !c.is_empty()) {
            Some(camera) => self
                .vision
                .calibrations(camera)
                .first()
                .and_then(|c| c.robot.clone())
                .or_else(first),
            None => first(),
        }
    }

    /// Every robot that can work a table, with its frame (from the table's) and how far it
    /// reaches: the table's own robot and those placed through a shared camera.
    fn reaches(&self, source: &Source) -> Vec<(Option<Plane>, f64)> {
        let Some(engine) = self.engine.get().and_then(|e| e.upgrade()) else {
            return Vec::new();
        };
        let own = self.table_robot(source);
        self.devices
            .configs()
            .into_iter()
            .filter(|c| c.kind == DeviceKind::Robot)
            .filter_map(|c| {
                let plane = self.robot_plane(source, Some(&c.id));
                let mine = own
                    .as_deref()
                    .is_some_and(|o| o.eq_ignore_ascii_case(&c.id));
                if plane.is_none() && !mine {
                    return None;
                }
                Some((plane, engine.robot_reach(&c.id)?))
            })
            .collect()
    }

    /// Where robot `id`'s tool is (X, Y), how fast it moves and how far it reaches, when the
    /// app knows all three.
    fn robot_reach(&self, id: &str) -> Option<([f64; 2], f64, f64)> {
        let engine = self.engine.get().and_then(|e| e.upgrade())?;
        let radius = engine.robot_reach(id)?;
        let info = self.devices.device(id).ok()?;
        let robot = info.state.robot.as_ref()?;
        let at = robot.position?;
        let feed = robot.motion.feed.unwrap_or(crate::tracks::USUAL_FEED);
        Some(([at.x, at.y], feed, radius))
    }

    /// The jobs whose belt has a sensor, looked up again every [`SENSOR_SETUP_AGE_S`].
    fn sensor_jobs(&self, now: f64) -> Vec<SensorJob> {
        if let Some((at, jobs)) = &self.tracking.lock().sensor_jobs {
            if (now - at).abs() < SENSOR_SETUP_AGE_S {
                return jobs.clone();
            }
        }
        let jobs: Vec<SensorJob> = self
            .vision
            .jobs()
            .into_iter()
            .filter_map(|job| {
                let sensor = job.belt.as_ref()?.sensor.clone()?;
                (!sensor.signal.trim().is_empty()).then_some((
                    job.id,
                    job.name,
                    job.output.list,
                    sensor,
                ))
            })
            .collect();
        self.tracking.lock().sensor_jobs = Some((now, jobs.clone()));
        jobs
    }

    /// The belt sensors the practice world plays now: for each belt job whose sensor is an
    /// input of a connected simulated device and has a practice pattern, that device, the
    /// simulator's name for the input and the level the input has with the belt where it is
    /// now. A signal that is an output (a coil, a holding register) is not played.
    pub(crate) fn practice_sensors(&self) -> Vec<(String, String, f64)> {
        let now = self.devices.clock_s();
        let jobs = self.sensor_jobs(now);
        if !jobs.iter().any(|(.., s)| s.practice.is_some()) {
            return Vec::new();
        }
        let devices = self.devices.devices();
        let mut out = Vec::new();
        for (id, name, list, sensor) in jobs {
            let Some(practice) = sensor.practice else {
                continue;
            };
            let signal = sensor.signal.trim().trim_start_matches('#');
            let Some((device, input)) = signal.split_once('.') else {
                continue;
            };
            let Some(info) = devices.iter().find(|d| {
                d.config.id.eq_ignore_ascii_case(device.trim())
                    && matches!(d.config.link, LinkConfig::Simulated { .. })
                    && d.connection == ConnectionState::Connected
            }) else {
                continue;
            };
            let input = input.trim();
            let wired = if info.config.kind == DeviceKind::Io {
                let defs = info
                    .config
                    .options
                    .signals
                    .as_ref()
                    .map(|t| t.signals.as_slice())
                    .unwrap_or_default();
                defs.iter()
                    .find(|d| d.name.eq_ignore_ascii_case(input))
                    .and_then(|d| match d.area {
                        SignalArea::DiscreteInput => Some(format!("DI{}", d.address)),
                        SignalArea::InputRegister => Some(format!("IR{}", d.address)),
                        SignalArea::Coil | SignalArea::HoldingRegister => None,
                    })
            } else {
                Some(input.to_ascii_uppercase())
            };
            let Some(wired) = wired else {
                continue;
            };
            let source = Source::Job {
                id,
                name,
                index: 0,
                list,
            };
            let Some(travel) = self
                .ride_of(&source)
                .ok()
                .flatten()
                .and_then(|ride| self.travel(&ride, now).ok())
            else {
                continue;
            };
            let dark = practice.dark(travel);
            let level = if dark != sensor.falling { 1.0 } else { 0.0 };
            out.push((info.config.id.clone(), wired, level));
        }
        out
    }

    /// `changed` devices have new readings: keep the moments the belts' sensors on them
    /// switched, and where each belt was then. A signal read by polling (a PLC's) switched
    /// at some moment between two reads: the middle of that time is kept.
    pub(crate) fn sensor_look(&self, changed: &[DeviceInfo]) {
        let now = self.devices.clock_s();
        // A sensor whose level the app has not read yet: learn it from its device as it is,
        // so that its first switch is told (a device sends nothing while nothing changes).
        let mut all_devices: Option<Vec<DeviceInfo>> = None;
        for (id, name, list, sensor) in self.sensor_jobs(now) {
            let signal = sensor.signal.trim().trim_start_matches('#');
            let Some((device, _)) = signal.split_once('.') else {
                continue;
            };
            let Some(info) = changed
                .iter()
                .find(|d| d.config.id.eq_ignore_ascii_case(device.trim()))
            else {
                let unknown = self.tracking.lock().sensors.get(&id).is_none_or(|w| {
                    w.value.is_none() || w.signal != signal || w.falling != sensor.falling
                });
                if unknown {
                    let devices = all_devices.get_or_insert_with(|| self.devices.devices());
                    if let Some(info) = devices
                        .iter()
                        .find(|d| d.config.id.eq_ignore_ascii_case(device.trim()))
                    {
                        let input = crate::line::read_signal(std::slice::from_ref(info), signal);
                        let mut all = self.tracking.lock();
                        let watch = all.sensors.entry(id.clone()).or_default();
                        if watch.signal != signal || watch.falling != sensor.falling {
                            *watch = SensorWatch {
                                signal: signal.to_string(),
                                falling: sensor.falling,
                                ..SensorWatch::default()
                            };
                        }
                        watch.problem = input.problem.clone();
                        watch.value = input.value;
                    }
                }
                continue;
            };
            let input = crate::line::read_signal(std::slice::from_ref(info), signal);
            let edge = {
                let mut all = self.tracking.lock();
                let watch = all.sensors.entry(id.clone()).or_default();
                if watch.signal != signal || watch.falling != sensor.falling {
                    *watch = SensorWatch {
                        signal: signal.to_string(),
                        falling: sensor.falling,
                        ..SensorWatch::default()
                    };
                }
                watch.problem = input.problem.clone();
                let before = std::mem::replace(&mut watch.value, input.value);
                match (before, input.value) {
                    (Some(b), Some(v)) if sensor.falling => b != 0.0 && v == 0.0,
                    (Some(b), Some(v)) => b == 0.0 && v != 0.0,
                    _ => false,
                }
            };
            if !edge {
                continue;
            }
            // When the line that told it came in (events about it may come later), less
            // half the time between two reads of a polled signal.
            let lag = info
                .config
                .options
                .signals
                .as_ref()
                .map_or(0.0, |t| t.poll_ms as f64 / 2000.0);
            let input_name = signal.split_once('.').map_or("", |(_, n)| n);
            let at = self
                .devices
                .input_changed_at(&info.config.id, input_name)
                .unwrap_or(now)
                - lag;
            let source = Source::Job {
                id: id.clone(),
                name,
                index: 0,
                list,
            };
            let travel = self
                .ride_of(&source)
                .ok()
                .flatten()
                .and_then(|ride| self.travel(&ride, at).ok());
            let mut all = self.tracking.lock();
            let watch = all.sensors.entry(id).or_default();
            watch.count += 1;
            watch.hits.push_back(Hit { at, travel });
            while watch.hits.len() > MAX_SENSOR_HITS {
                watch.hits.pop_front();
            }
        }
    }

    /// `waitSensor(t, #S[, timeoutMs])`, one look: the oldest moment the sensor of job t's
    /// belt switched that no program has had yet. The waiting is the program's.
    async fn wait_sensor(&self, program: &str, args: &[VarValue]) -> Result<VarValue> {
        let source = self.tracking_source(args.first())?;
        let Source::Job { id, name, .. } = &source else {
            return Err(Error::invalid(format!(
                "\"{}\" is a list made by hand: waitSensor needs a vision job whose belt has a sensor.",
                source.list()
            )));
        };
        let job = self.vision.job(id)?;
        let sensor = job
            .belt
            .as_ref()
            .and_then(|b| b.sensor.as_ref())
            .filter(|s| !s.signal.trim().is_empty());
        let Some(sensor) = sensor else {
            return Err(Error::invalid(format!(
                "The vision job \"{name}\" has no sensor: give its belt one in the Vision panel (step Output, Belt)."
            )));
        };
        // The encoder reports from now on, so that each moment has the belt's position.
        let ride = self.belt_of(id, program).await?;
        let now = self.devices.clock_s();
        let travel_now = ride.as_ref().and_then(|r| self.travel(r, now).ok());
        let mut all = self.tracking.lock();
        if !program.is_empty() {
            all.current.insert(program.to_string(), source.clone());
        }
        let watch = all.sensors.entry(id.clone()).or_default();
        // A carton seen so long ago that it has ridden past every robot is not handed out.
        while watch.hits.front().is_some_and(|h| {
            matches!((h.travel, travel_now), (Some(then), Some(now))
                if (now - then).abs() > crate::tracks::RIDE_AT_MOST_MM)
        }) {
            watch.hits.pop_front();
        }
        let hit = watch.hits.pop_front();
        let mut map = BTreeMap::new();
        let mut put = |key: &str, value: VarValue| {
            map.insert(key.to_string(), value);
        };
        put("Found", flag(hit.is_some()));
        put("Count", VarValue::Number(watch.count as f64));
        put("Waiting", count(watch.hits.len()));
        put("Signal", VarValue::Text(sensor.signal.trim().to_string()));
        put(
            "Status",
            VarValue::Text(match &watch.problem {
                Some(problem) => problem.clone(),
                None => "READY".to_string(),
            }),
        );
        put("Job", VarValue::Text(name.clone()));
        drop(all);
        if let Some(hit) = hit {
            let travel = hit
                .travel
                .or_else(|| ride.as_ref().and_then(|r| self.travel(r, hit.at).ok()));
            map.insert("Time".to_string(), moment(hit.at));
            if let Some(travel) = travel {
                map.insert("Travel".to_string(), number(travel));
            }
        }
        Ok(VarValue::Map(map))
    }

    /// `addCarton(t, #S, #Places[, type])`: the places of a tray, where they were when the
    /// sensor saw the carton (`#S` from `waitSensor`), on job t's list as one carton.
    async fn add_carton(&self, program: &str, args: &[VarValue]) -> Result<VarValue> {
        let usage = "addCarton needs a vision job, what waitSensor gave and the carton's places: addCarton(\"Cartons\", #Seen, #Box)";
        let source = self.tracking_source(args.first())?;
        let Some(VarValue::Map(seen)) = args.get(1) else {
            return Err(Error::invalid(usage));
        };
        if seen.get("Found").and_then(VarValue::as_number) != Some(1.0) {
            return Err(Error::invalid(
                "addCarton: the sensor saw nothing (its .Found is 0): look at .Found after waitSensor first.",
            ));
        }
        let Some(travel_seen) = number_of(seen.get("Travel")) else {
            return Err(Error::invalid(
                "addCarton: where the belt was when the sensor switched is not known: is its encoder connected and reporting?",
            ));
        };
        let kind = number_of(args.get(3)).unwrap_or(0.0).max(0.0).round() as u32;
        let places = args
            .get(2)
            .and_then(|value| carton_places(value, kind))
            .ok_or_else(|| {
                Error::invalid(
                    "addCarton: the places must be a list of points, as the Tray helper of the Program panel makes them.",
                )
            })?;
        if let Source::Job { id, .. } = &source {
            self.belt_of(id, program).await?;
        }
        self.with_table(program, &source, |table, _, travel, _, now| {
            travel.map(|_| table.add_carton(&places, travel_seen, now))
        })?
        .map(|_| VarValue::Null)
        .ok_or_else(|| {
            Error::invalid(format!(
                "addCarton: the encoder of the belt of \"{}\" does not say where the belt is, so the carton cannot be placed on it.",
                source.list()
            ))
        })
    }

    fn belt_velocity(&self, ride: &Option<BeltRide>, now: f64) -> [f64; 2] {
        ride.as_ref().map_or([0.0; 2], |r| self.velocity(r, now))
    }

    /// Show a table as variables: `#<list>` and, for a job, `#Tracking.<n>`.
    fn publish(
        &self,
        source: &Source,
        entry: &Entry,
        status: &str,
        travel: Option<f64>,
        velocity: [f64; 2],
        now: f64,
    ) -> Result<()> {
        let table = &entry.table;
        let mut list = BTreeMap::new();
        let mut shown = 0usize;
        for (index, track) in table.visible().enumerate() {
            let mut row = fields(table, track, travel, now, None);
            row.insert("Time".to_string(), moment(now));
            list.insert(index.to_string(), VarValue::Map(row));
            shown = index + 1;
        }
        list.insert("Count".to_string(), count(shown));
        list.insert("Status".to_string(), VarValue::Text(status.to_string()));
        list.insert("Time".to_string(), moment(now));
        list.insert("Belt".to_string(), belt_value(velocity));
        if table.carton_count.seen > 0 {
            list.insert("Cartons".to_string(), cartons_value(table));
        }
        self.put(source.list(), VarValue::Map(list))?;

        let Source::Job {
            index, name, list, ..
        } = source
        else {
            return Ok(());
        };
        let direction = table.direction();
        let belt = BTreeMap::from([
            ("DirectionX".to_string(), number(direction[0])),
            ("DirectionY".to_string(), number(direction[1])),
            ("DirectionZ".to_string(), VarValue::Number(0.0)),
            ("VelocityX".to_string(), number(velocity[0])),
            ("VelocityY".to_string(), number(velocity[1])),
            (
                "SpeedMmPerSec".to_string(),
                number(velocity[0].hypot(velocity[1])),
            ),
        ]);
        let age = |at: Option<f64>| match at {
            Some(at) => ((now - at) * 1000.0).round().max(0.0),
            None => -1.0,
        };
        let state = BTreeMap::from([
            ("State".to_string(), VarValue::Text(status.to_string())),
            ("LastFault".to_string(), VarValue::Text(table.fault.clone())),
            ("ObjectCount".to_string(), count(shown)),
            (
                "LastCommittedFrameId".to_string(),
                VarValue::Number(table.frame_id as f64),
            ),
            (
                "FramesCommitted".to_string(),
                VarValue::Number(table.frames as f64),
            ),
            (
                "FramesSkipped".to_string(),
                VarValue::Number(table.skipped as f64),
            ),
            (
                "LastCommitLatencyMs".to_string(),
                VarValue::Number(table.latency_ms.round().max(0.0)),
            ),
            (
                "VisionAgeMs".to_string(),
                VarValue::Number(age(table.pictured_at)),
            ),
            (
                "EncoderAgeMs".to_string(),
                VarValue::Number(if travel.is_some() { 0.0 } else { -1.0 }),
            ),
            ("Belt".to_string(), VarValue::Map(belt)),
            ("Job".to_string(), VarValue::Text(name.clone())),
            ("List".to_string(), VarValue::Text(list.clone())),
        ]);
        self.put(&format!("Tracking.{index}"), VarValue::Map(state))
    }

    /// Do something to a table that takes no picture, then show it. `work` gets the table,
    /// whether parts may be handed out, and how far the belt has run.
    fn with_table<T>(
        &self,
        program: &str,
        source: &Source,
        work: impl FnOnce(&mut Table, &'static str, Option<f64>, [f64; 2], f64) -> T,
    ) -> Result<T> {
        let ride = self.ride_of(source)?;
        let now = self.devices.clock_s();
        let velocity = self.belt_velocity(&ride, now);
        // Where the robots reach, for the cartons still open (only looked up for those).
        let open = self
            .tracking
            .lock()
            .tables
            .get(&source.key())
            .is_some_and(|e| e.table.open_cartons() > 0);
        let reaches = if open {
            self.reaches(source)
        } else {
            Vec::new()
        };
        let mut all = self.tracking.lock();
        if !program.is_empty() {
            all.current.insert(program.to_string(), source.clone());
        }
        let elsewhere = self.taken_elsewhere(&all, source, &ride, now);
        let entry = entry(&mut all, source, &ride);
        entry.table.elsewhere = elsewhere;
        let (status, travel) = self.health(entry, &ride, now);
        if let Some(travel) = travel {
            entry.table.leave(travel);
        }
        entry.table.expire(now);
        let result = work(&mut entry.table, status, travel, velocity, now);
        if let Some(travel) = travel {
            let way = entry.table.direction();
            entry
                .table
                .settle_cartons(travel, &|p| gone_from_all(&reaches, p, way));
        }
        self.publish(source, entry, status, travel, velocity, now)?;
        Ok(result)
    }

    /// Write the variables of every vision job's table (`#Tracking.<n>`, `#<list>`) as they
    /// stand now. Called when a program starts, so that it can read them before its first
    /// tracking command.
    pub(crate) fn show_trackings(&self) {
        for (index, job) in self.vision.jobs().into_iter().enumerate() {
            let source = Source::Job {
                id: job.id,
                name: job.name,
                index,
                list: job.output.list,
            };
            // A job whose belt is not set up yet says so when a program uses it.
            let _ = self.with_table("", &source, |_, _, _, _, _| ());
        }
    }

    /// What every table holds now, in `robot`'s coordinates (`None`: the tables' own), for
    /// drawing the cell. Reads only: no table, variable or device changes.
    pub(crate) fn tracked(&self, robot: Option<&str>) -> Vec<TrackedList> {
        let now = self.devices.clock_s();
        let jobs = self.vision.jobs();
        let all = self.tracking.lock();
        let mut out = Vec::new();
        for (key, entry) in &all.tables {
            let source = match key.split_once('\u{1f}') {
                Some(("job", id)) => match jobs.iter().position(|j| j.id == id) {
                    Some(index) => Source::Job {
                        id: jobs[index].id.clone(),
                        name: jobs[index].name.clone(),
                        index,
                        list: jobs[index].output.list.clone(),
                    },
                    None => continue,
                },
                _ => Source::Hand {
                    list: entry.list.clone(),
                },
            };
            let camera = match &source {
                Source::Job { index, .. } => jobs[*index]
                    .camera
                    .as_deref()
                    .is_some_and(|c| !c.is_empty()),
                Source::Hand { .. } => false,
            };
            let ride = self.ride_of(&source).ok().flatten();
            let travel = ride.as_ref().and_then(|r| self.travel(r, now).ok());
            let plane = self.robot_plane(&source, robot);
            let turn = |v: [f64; 2]| plane.map_or(v, |p| p.turn(v));
            let mut table = entry.table.clone();
            table.elsewhere = self.taken_elsewhere(&all, &source, &ride, now);
            let objects = table
                .all()
                .map(|track| {
                    let [x, y, z] = table.pick_point(track, travel);
                    let [x, y] = plane.map_or([x, y], |p| p.apply([x, y]));
                    TrackedObject {
                        uid: track.uid,
                        kind: track.kind,
                        label: track.label.clone(),
                        x,
                        y,
                        z,
                        width: track.width,
                        length: track.length,
                        angle: fold_degrees(
                            track.pick_angle() + plane.map_or(0.0, |p| p.degrees()),
                        ),
                        state: match travel {
                            Some(travel) if table.taken_elsewhere(track, travel) => "PICKED",
                            _ => track.state(),
                        }
                        .to_string(),
                        owner: track.owner.clone(),
                    }
                })
                .collect();
            out.push(TrackedList {
                job: match &source {
                    Source::Job { name, .. } => Some(name.clone()),
                    Source::Hand { .. } => None,
                },
                list: source.list().to_string(),
                camera,
                direction: turn(table.direction()),
                velocity: turn(self.belt_velocity(&ride, now)),
                objects,
            });
        }
        out.sort_by(|a, b| a.list.cmp(&b.list));
        out
    }

    /// Forget every table: another project is open, with other jobs.
    pub(crate) fn forget_trackings(&self) {
        *self.tracking.lock() = Trackings::default();
    }

    /// `captureAndDetect(t)`: one picture, and the table of the job's parts brought up to
    /// date with it.
    async fn capture(&self, program: &str, source: &Source) -> Result<VarValue> {
        let Source::Job { id, .. } = source else {
            return Err(Error::invalid(format!(
                "\"{}\" is a list made by hand (addObject): it has no camera to take a picture with.",
                source.list()
            )));
        };
        self.tracking
            .lock()
            .current
            .insert(program.to_string(), source.clone());
        match self.capture_into(program, source, id).await {
            Ok(()) => Ok(VarValue::Null),
            Err(error) => {
                // The table says why it is no longer fed; the program stops.
                if let Ok(ride) = self.ride_of(source) {
                    let now = self.devices.clock_s();
                    let velocity = self.belt_velocity(&ride, now);
                    let mut all = self.tracking.lock();
                    let entry = entry(&mut all, source, &ride);
                    entry.table.fault = error.message.clone();
                    let (status, travel) = self.health(entry, &ride, now);
                    let _ = self.publish(source, entry, status, travel, velocity, now);
                }
                Err(error)
            }
        }
    }

    async fn capture_into(&self, program: &str, source: &Source, job: &str) -> Result<()> {
        // Turns the encoder's reports on when the belt has one.
        let ride = self.belt_of(job, program).await?;
        let tool = sim_tool(&self.devices);
        let pictures = ride.as_ref().map_or(PictureTrigger::Asked, |r| r.pictures);
        let sightings = match (pictures, &ride) {
            (PictureTrigger::Line { .. }, Some(_)) => self.triggered(source, job, tool).await?,
            (PictureTrigger::Travel { mm }, Some(ride)) => {
                self.wait_travel(source, ride, mm).await?;
                vec![self.sight_now(job, tool).await?]
            }
            _ => vec![self.sight_now(job, tool).await?],
        };
        // Each picture where the belt had the parts when it was taken.
        let mut pictured = Vec::with_capacity(sightings.len());
        let mut skipped = 0;
        for sighting in sightings {
            let got = self.devices.clock_at(sighting.at);
            let taken = ride.as_ref().map_or(got, |ride| ride.pictured(got));
            let travel = match &ride {
                Some(ride) => match self.travel(ride, taken) {
                    Ok(travel) => travel,
                    // The encoder said nothing around the moment the picture was taken (its
                    // reports came late: the computer was held up for a moment), so where its
                    // parts are now is not known: the picture is left out. The encoder reports
                    // again (`belt_of` waited for it), so the next picture counts; one that
                    // has gone quiet stops the program there.
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                },
                None => 0.0,
            };
            pictured.push((sighting, taken, travel));
        }
        let now = self.devices.clock_s();
        let velocity = self.belt_velocity(&ride, now);
        let mut all = self.tracking.lock();
        let entry = entry(&mut all, source, &ride);
        for (sighting, taken, travel) in pictured {
            let seen: Vec<Sighted> = sighting
                .detection
                .parts
                .iter()
                .filter_map(sighted)
                .collect();
            // Two programs taking pictures of one belt: an older picture that comes late
            // would move the parts back.
            if entry.newest.is_none_or(|newest| taken >= newest) {
                entry.newest = Some(taken);
                entry.pictured_travel = Some(travel);
                let table = &mut entry.table;
                table.observe(&seen, travel, now, Some(&View(sighting.view)));
                table.frame_id = sighting.detection.frame_id;
                table.frames += 1;
                table.pictured_at = Some(now);
                table.latency_ms = (now - taken) * 1000.0;
                table.fault.clear();
            }
        }
        entry.table.skipped += skipped;
        if matches!(pictures, PictureTrigger::Line { .. }) && skipped == 0 {
            // The camera listened: no picture only means no part passed its sensor.
            entry.table.pictured_at = Some(now);
            entry.table.fault.clear();
        }
        let (status, travel) = self.health(entry, &ride, now);
        self.publish(source, entry, status, travel, velocity, now)
    }

    /// A picture taken now.
    async fn sight_now(&self, job: &str, tool: Option<[f64; 2]>) -> Result<Sighting> {
        let (vision, asked) = (self.vision.clone(), job.to_string());
        blocking(move || vision.sight(&asked, tool)).await
    }

    /// The pictures the camera's input line fired since the table's last look, oldest
    /// first. Waits a moment for one when none came.
    async fn triggered(
        &self,
        source: &Source,
        job: &str,
        tool: Option<[f64; 2]>,
    ) -> Result<Vec<Sighting>> {
        let key = source.key();
        let until = tokio::time::Instant::now() + TRIGGER_WAIT;
        loop {
            let cursor = self
                .tracking
                .lock()
                .tables
                .get(&key)
                .map_or_else(TriggerCursor::default, |e| e.cursor);
            let (vision, asked) = (self.vision.clone(), job.to_string());
            let (found, cursor) = blocking(move || {
                let mut cursor = cursor;
                vision
                    .sight_triggered(&asked, tool, &mut cursor)
                    .map(|found| (found, cursor))
            })
            .await?;
            self.tracking
                .lock()
                .tables
                .entry(key.clone())
                .or_default()
                .cursor = cursor;
            if !found.is_empty() || tokio::time::Instant::now() >= until {
                return Ok(found);
            }
            tokio::time::sleep(TRIGGER_LOOK).await;
        }
    }

    /// Wait until the belt has run `mm` since the table's newest picture, or
    /// [`TRAVEL_WAIT_AT_MOST`] when it stands.
    async fn wait_travel(&self, source: &Source, ride: &BeltRide, mm: f64) -> Result<()> {
        let key = source.key();
        let started = tokio::time::Instant::now();
        loop {
            let last = self
                .tracking
                .lock()
                .tables
                .get(&key)
                .and_then(|e| e.pictured_travel);
            let Some(last) = last else {
                return Ok(());
            };
            let now = self.devices.clock_s();
            // The encoder said nothing lately: take the picture now.
            let Ok(run) = self.travel(ride, now) else {
                return Ok(());
            };
            let left = mm - (run - last).abs();
            if left <= 0.0 || started.elapsed() >= TRAVEL_WAIT_AT_MOST {
                return Ok(());
            }
            let v = self.velocity(ride, now);
            let speed = v[0].hypot(v[1]);
            let wait = if speed > 1e-6 { left / speed } else { 0.05 };
            tokio::time::sleep(Duration::from_secs_f64(wait.clamp(0.001, 0.05))).await;
        }
    }

    /// `claimObject(t, #result, owner, minX, maxX, minY, maxY[, type[, leaseMs[, which]]])`.
    fn claim(&self, program: &str, robot: Option<&str>, args: &[VarValue]) -> Result<VarValue> {
        let usage = "claimObject needs a vision job, a result, an owner and an area: claimObject(0, #P, \"robot0\", -100, 100, -60, 60)";
        let source = self.tracking_source(args.first())?;
        let owner = text(args.get(2)).ok_or_else(|| Error::invalid(usage))?;
        let mut bounds = [0.0f64; 4];
        for (slot, value) in bounds.iter_mut().zip(args.iter().skip(3)) {
            *slot = number_of(Some(value)).ok_or_else(|| Error::invalid(usage))?;
        }
        if args.len() < 7 {
            return Err(Error::invalid(usage));
        }
        let plane = self.robot_plane(&source, robot);
        let mut area = Area {
            x: [bounds[0], bounds[1]],
            y: [bounds[2], bounds[3]],
            to_robot: plane,
            reach: None,
            which: which_of("claimObject", args.get(9))?,
        };
        let robot_reach = robot.and_then(|r| self.robot_reach(r));
        let kind = kind_of(args.get(7));
        let lease_s = number_of(args.get(8)).unwrap_or(DEFAULT_LEASE_MS) / 1000.0;
        let job = match &source {
            Source::Job { name, .. } => name.clone(),
            Source::Hand { .. } => String::new(),
        };
        self.with_table(program, &source, |table, status, travel, velocity, now| {
            // On a moving belt, a part the robot would not get to before it leaves its reach
            // is left for another robot.
            if table.direction() != [0.0; 2] {
                area.reach = robot_reach.map(|(tool, feed, radius)| Reach {
                    tool,
                    feed,
                    radius,
                    velocity: plane.map_or(velocity, |p| p.turn(velocity)),
                });
            }
            let claimed = match travel {
                Some(travel) if status == "READY" => {
                    table.claim(&owner, &area, kind, lease_s, travel, now)
                }
                _ => None,
            };
            let Some(track) = claimed else {
                return VarValue::Map(nothing(status, table.frame_id));
            };
            let mut map = fields(table, &track, travel, now, plane);
            map.insert("Found".to_string(), flag(true));
            map.insert("Status".to_string(), VarValue::Text(status.to_string()));
            map.insert(
                "TrackState".to_string(),
                VarValue::Text(track.state().to_string()),
            );
            map.insert(
                "FrameId".to_string(),
                VarValue::Number(table.frame_id as f64),
            );
            map.insert("Time".to_string(), moment(now));
            let velocity = plane.map_or(velocity, |p| p.turn(velocity));
            map.insert("Belt".to_string(), belt_value(velocity));
            map.insert("Travel".to_string(), number(travel.unwrap_or(0.0)));
            map.insert("Job".to_string(), VarValue::Text(job.clone()));
            map.insert("JobName".to_string(), VarValue::Text(job.clone()));
            VarValue::Map(map)
        })
    }

    /// `releaseObject`, `completeObject`, `removeObject`, `setObjectOffset`: only the
    /// holder may; anyone else stops with an error, so a robot never carries on with a part
    /// that is no longer its own.
    fn settle(&self, program: &str, name: &str, args: &[VarValue]) -> Result<VarValue> {
        let display = match name {
            "releaseobject" => "releaseObject",
            "completeobject" => "completeObject",
            "removeobject" => "removeObject",
            _ => "setObjectOffset",
        };
        let usage = || {
            Error::invalid(format!(
                "{display} needs a vision job, the part's UID and its owner: {display}(0, #P.UID, \"robot0\")"
            ))
        };
        let source = self.tracking_source(args.first())?;
        let uid = uid_of(args.get(1)).ok_or_else(usage)?;
        let owner = text(args.get(2)).ok_or_else(usage)?;
        let mut shift = [0.0f64; 4];
        for (slot, value) in shift.iter_mut().zip(args.iter().skip(3)) {
            *slot = number_of(Some(value)).ok_or_else(usage)?;
        }
        let done = self.with_table(program, &source, |table, _, _, _, now| match name {
            "releaseobject" => table.release(uid, &owner, now),
            "completeobject" => table.complete(uid, &owner, false, now),
            "removeobject" => table.complete(uid, &owner, true, now),
            _ => table.set_offset(uid, &owner, [shift[0], shift[1], shift[2]], shift[3], now),
        })?;
        if done {
            Ok(VarValue::Null)
        } else {
            Err(Error::invalid(format!(
                "{display}: part {uid} is not held by \"{owner}\". It was never claimed by that owner, was given back or picked already, or its claim ran out."
            )))
        }
    }

    /// `objectsInArea(t, #result, minX, maxX, minY, maxY[, type[, which]])` and the older
    /// `#GetObjectInArea(t, X_MIN=…, X_MAX=…)`: the parts a program could claim there. It
    /// reserves nothing.
    fn in_area(
        &self,
        program: &str,
        robot: Option<&str>,
        name: &str,
        args: &[VarValue],
    ) -> Result<VarValue> {
        let source = self.tracking_source(args.first())?;
        let plane = self.robot_plane(&source, robot);
        let older = name == "getobjectinarea";
        let (area, kind) = if older {
            let usage = || {
                Error::invalid("GetObjectInArea needs a tracking and a range: #GetObjectInArea(0, X_MIN=-100, X_MAX=100)")
            };
            let from = number_of(args.get(2)).ok_or_else(usage)?;
            let to = number_of(args.get(3)).ok_or_else(usage)?;
            let mut area = Area {
                to_robot: plane,
                ..Area::everywhere()
            };
            match text(args.get(1)).map(|a| a.to_ascii_uppercase()).as_deref() {
                Some("X") => area.x = [from, to],
                Some("Y") => area.y = [from, to],
                _ => return Err(usage()),
            }
            (area, None)
        } else {
            let usage = || {
                Error::invalid("objectsInArea needs a vision job, a result and an area: objectsInArea(0, #Zone, -100, 100, -60, 60)")
            };
            let mut bounds = [0.0f64; 4];
            if args.len() < 6 {
                return Err(usage());
            }
            for (slot, value) in bounds.iter_mut().zip(args.iter().skip(2)) {
                *slot = number_of(Some(value)).ok_or_else(usage)?;
            }
            let area = Area {
                x: [bounds[0], bounds[1]],
                y: [bounds[2], bounds[3]],
                to_robot: plane,
                reach: None,
                which: which_of("objectsInArea", args.get(7))?,
            };
            (area, kind_of(args.get(6)))
        };
        self.with_table(program, &source, |table, status, travel, _, now| {
            // The older query answers whatever the state of the camera, as it always did.
            let parts = match travel {
                Some(travel) if status == "READY" || older => {
                    table.in_area(&area, kind, travel, now)
                }
                _ => Vec::new(),
            };
            let mut map = BTreeMap::new();
            for (index, track) in parts.iter().enumerate() {
                let mut row = fields(table, track, travel, now, plane);
                row.insert("Time".to_string(), moment(now));
                map.insert(index.to_string(), VarValue::Map(row));
            }
            map.insert("Status".to_string(), VarValue::Text(status.to_string()));
            map.insert("Found".to_string(), flag(!parts.is_empty()));
            map.insert("Count".to_string(), count(parts.len()));
            map.insert("Time".to_string(), moment(now));
            VarValue::Map(map)
        })
    }

    /// `addObject(list, type, x, y, z, width, length, angle)`: a part put in by hand, into
    /// the job that publishes `list` or into a list of its own.
    fn add(&self, program: &str, args: &[VarValue]) -> Result<VarValue> {
        let usage = || {
            Error::invalid("addObject needs a list and seven numbers: addObject(\"Parts\", type, x, y, z, width, length, angle)")
        };
        let list = text(args.first()).ok_or_else(usage)?;
        let numbers: Vec<f64> = args
            .iter()
            .skip(1)
            .map(|value| number_of(Some(value)).ok_or_else(usage))
            .collect::<Result<_>>()?;
        // The old app also took six numbers, without the height.
        let (kind, x, y, z, width, length, angle) = match numbers.as_slice() {
            [kind, x, y, z, w, l, a] => (*kind, *x, *y, *z, *w, *l, *a),
            [kind, x, y, w, l, a] => (*kind, *x, *y, 0.0, *w, *l, *a),
            _ => return Err(usage()),
        };
        if kind < 0.0 {
            return Err(usage());
        }
        let source = self.list_source(&list);
        let part = Sighted {
            kind: kind.round() as u32,
            label: String::new(),
            x,
            y,
            width: width.abs().min(length.abs()),
            length: width.abs().max(length.abs()),
            angle: Some(angle),
            directed: false,
            confidence: 1.0,
            ..Sighted::default()
        };
        let added = self.with_table(program, &source, |table, _, travel, _, now| {
            travel.map(|travel| table.add(&part, z, travel, now))
        })?;
        match added {
            Some(_) => Ok(VarValue::Null),
            None => Err(Error::invalid(format!(
                "addObject: the encoder of the belt of list \"{list}\" does not say where the belt is, so the part cannot be placed on it."
            ))),
        }
    }

    /// `clearObjects(list)`: empty one list; without a name, every list. A belt's sensor
    /// forgets the moments it switched that no program has had yet: a line started afresh
    /// does not get the cartons that passed while nothing ran.
    fn clear(&self, program: &str, args: &[VarValue]) -> Result<VarValue> {
        match text(args.first()) {
            Some(list) => {
                let source = self.list_source(&list);
                self.with_table(program, &source, |table, _, _, _, _| table.clear())?;
                if let Source::Job { id, .. } = &source {
                    if let Some(watch) = self.tracking.lock().sensors.get_mut(id) {
                        watch.hits.clear();
                    }
                }
            }
            None => {
                let mut all = self.tracking.lock();
                for entry in all.tables.values_mut() {
                    entry.table.clear();
                }
                for watch in all.sensors.values_mut() {
                    watch.hits.clear();
                }
            }
        }
        Ok(VarValue::Null)
    }

    pub(crate) async fn tracking_call(
        &self,
        program: &str,
        robot: Option<&str>,
        name: &str,
        args: &[VarValue],
    ) -> Result<VarValue> {
        match name {
            "captureanddetect" => {
                let source = self.tracking_source(args.first())?;
                self.capture(program, &source).await
            }
            "capturecamera" => {
                let source = self.current_source(program)?;
                self.capture(program, &source).await
            }
            "updatetracking" => {
                let source = self.tracking_source(args.first())?;
                // Turns the encoder on: a program that fills a list from a sensor calls it
                // once first, so that its first addObject does not wait for the encoder.
                if let Source::Job { id, .. } = &source {
                    self.belt_of(id, program).await?;
                }
                self.with_table(program, &source, |_, _, _, _, _| VarValue::Null)
            }
            "claimobject" => self.claim(program, robot, args),
            "releaseobject" | "completeobject" | "removeobject" | "setobjectoffset" => {
                self.settle(program, name, args)
            }
            "objectsinarea" | "getobjectinarea" => self.in_area(program, robot, name, args),
            "addobject" => {
                // A list of a job with no camera (filled by a sensor's program) has had no
                // picture to turn its encoder on: turn it on before the part is placed.
                if let Some(list) = text(args.first()) {
                    if let Source::Job { id, .. } = self.list_source(&list) {
                        self.belt_of(&id, program).await?;
                    }
                }
                self.add(program, args)
            }
            "clearobjects" => self.clear(program, args),
            "waitsensor" => self.wait_sensor(program, args).await,
            "addcarton" => self.add_carton(program, args).await,
            "deletefirstobject" | "deleteobject" => {
                let index = match name {
                    "deleteobject" => uid_of(args.first()).ok_or_else(|| {
                        Error::invalid("deleteObject needs the number of a part in the list, from 0: deleteObject(0)")
                    })? as usize,
                    _ => 0,
                };
                let source = self.current_source(program)?;
                // Nothing at that place is not an error: the list may have emptied meanwhile.
                self.with_table(program, &source, |table, _, _, _, _| table.delete(index))?;
                Ok(VarValue::Null)
            }
            // The camera takes no pictures by itself here, so there is nothing to pause.
            "pausecamera" | "resumecamera" => Ok(VarValue::Null),
            other => Err(Error::unsupported(format!(
                "{other} is not a tracking command"
            ))),
        }
    }
}

fn item(name: &str, signature: &str, summary: &str, example: &str) -> ReferenceItem {
    ReferenceItem {
        summary_vi: None,
        name: name.into(),
        category: ReferenceCategory::Primitive,
        signature: signature.into(),
        summary: summary.into(),
        example: Some(example.into()),
        profile: None,
    }
}

/// The tracking commands as this app runs them (they replace the language's own entries,
/// which only say that a feature is needed).
pub(crate) fn reference() -> Vec<ReferenceItem> {
    const T: &str = "t is a vision job: its name in quotes, or its number (0 is the first job in the Vision panel).";
    vec![
        item(
            "captureAndDetect",
            "captureAndDetect(t)",
            &format!("Take a picture with a vision job and bring the table of its parts up to date: each part gets a number (UID) it keeps while the belt carries it, and may be claimed once two pictures in a row have shown it. The table shows as #<list>.Count, #<list>.0.X, .Y, .A, .UID, .Type, .State … (the job's list name) and #Tracking.<n>.State, .LastCommittedFrameId …. Run it in a loop, in one program only. A job set to take its pictures every so many mm of belt waits for the belt to run that far; one set to take them when a sensor fires takes in every picture since the last call (it waits up to 0.2 s for one). A picture taken while the belt's encoder said nothing (its reports came late) is left out and counted in #Tracking.<n>.FramesSkipped; the program stops only when the encoder stops reporting. {T}"),
            "LABEL LOOK\ncaptureAndDetect(\"Belt practice\")\ndelay(20)\nJUMP LOOK",
        ),
        item(
            "claimObject",
            "claimObject(t, #result, \"owner\", minX, maxX, minY, maxY[, type[, leaseMs[, which]]])",
            &format!("Give one part inside the area to an owner (one name per robot): the part furthest along the belt that nobody holds. #result.Found is 1 when there is one, with .UID, .X, .Y, .A, .Directed (1 for a measured 360-degree direction), .Type, .Time (now) and .Belt (the belt velocity): SYNC #result.Belt AT #result.Time follows it. Two programs never get the same part. The claim lasts leaseMs (30 s when not given); asking again renews it. #result.Status says why nothing is given (VISION_STALE: no picture for 2 s). type -1 or left out: any kind. On a moving belt a part the robot would not get to and take before it leaves its reach (from where its tool is, its speed and the belt's) is left for a robot further on, so the area can be the robot's whole reach. which: \"good\" (default) gives parts that passed or have no checks, \"failed\" the others, \"any\" both. {T}"),
            "claimObject(\"Belt practice\", #P, \"robot0\", -60, 40, -70, 70)\nIF #P.Found == 1\n    SYNC #P.Belt AT #P.Time\n    G01 X[#P.X] Y[#P.Y] Z-300\n    SYNC OFF\n    completeObject(\"Belt practice\", #P.UID, \"robot0\")\nENDIF",
        ),
        item(
            "completeObject",
            "completeObject(t, uid, \"owner\")",
            "The claimed part was picked: nobody is given it again. On a belt it stays in the list as PICKED until it has ridden away. The program stops with an error when the owner does not hold the part (its claim ran out).",
            "completeObject(0, #P.UID, \"robot0\")",
        ),
        item(
            "releaseObject",
            "releaseObject(t, uid, \"owner\")",
            "Give a claimed part back, not picked: another owner may take it. The program stops with an error when the owner does not hold the part.",
            "releaseObject(0, #P.UID, \"robot0\")",
        ),
        item(
            "removeObject",
            "removeObject(t, uid, \"owner\")",
            "Like completeObject, and the part also leaves the list programs see.",
            "removeObject(0, #P.UID, \"robot0\")",
        ),
        item(
            "objectsInArea",
            "objectsInArea(t, #result, minX, maxX, minY, maxY[, type[, which]])",
            "List the parts inside an area that could be claimed now: #result.Count, #result.0.UID, .X, .Y …. It reserves nothing; use claimObject to take one. which: \"good\" (default) gives parts that passed or have no checks, \"failed\" the others, \"any\" both.",
            "objectsInArea(0, #Zone, -100, 100, -60, 60)\nlogMessage(#Zone.Count)",
        ),
        item(
            "setObjectOffset",
            "setObjectOffset(t, uid, \"owner\", dx, dy, dz[, angle])",
            "Shift where a claimed part is picked (mm, and degrees): every later position of that part has the shift added. Only its holder may.",
            "setObjectOffset(0, #P.UID, \"robot0\", 0, 5, 0)",
        ),
        item(
            "updateTracking",
            "updateTracking(t)",
            "Write the list variables again with where the parts are now (#<list>.0.X … and #<list>.Time). The parts ride with the belt between pictures whether this is called or not.",
            "updateTracking(0)\n#x = #BeltParts.0.X",
        ),
        item(
            "addObject",
            "addObject(list, type, x, y, z, width, length, angle)",
            "Put a part into a list by hand, ready to be claimed: into the vision job that publishes that list (it then rides with the job's belt), or into a list of its own, which claimObject(\"list\", …) reads. For trying a program without a camera, or for parts another program found.",
            "addObject(\"Bin\", 0, 10, 20, -300, 20, 20, 0)\nclaimObject(\"Bin\", #P, \"robot0\", -100, 100, -100, 100)",
        ),
        item(
            "waitSensor",
            "waitSensor(t, #result[, timeoutMs])",
            "Wait for the next time the sensor of job t's belt saw something (Vision, step Output, Belt → Sensor). The app keeps every moment the sensor switched and where the belt was then, so a program that comes late misses nothing and places what the sensor saw from that moment, not from when it asked. #result.Found is 1 with .Time and .Travel (the belt's run then), .Count (how often it switched so far) and .Waiting (moments still kept); 0 when the timeout (60 s if not given) passed first. .Status says why the sensor cannot be read.",
            "updateTracking(\"Cartons\")\nWHILE 1\n    waitSensor(\"Cartons\", #Seen, 60000)\n    IF #Seen.Found == 1\n        addCarton(\"Cartons\", #Seen, #Box)\n    ENDIF\nENDWHILE",
        ),
        item(
            "addCarton",
            "addCarton(t, #seen, #places[, type])",
            "Put the places of a carton the sensor saw (#seen from waitSensor) on job t's list, where the belt has carried them since: one place per point of #places, a tray taught with a carton standing where the sensor saw it (its front at the sensor), in the coordinates of the job (a job without a camera: the project's first robot). The places are claimed like parts (claimObject, completeObject). The list counts the cartons: #<list>.Cartons.Seen, .Full, .Short (gone out of every robot's reach with places still empty), .Open, and .Last (.Id, .Full, .Places, .Empty) for the last that ended.",
            "addCarton(\"Cartons\", #Seen, #Box)\nclaimObject(\"Cartons\", #S, \"robot0\", -300, 300, -300, 300)",
        ),
        item(
            "clearObjects",
            "clearObjects(list)",
            "Take every part out of a list. On a belt with a sensor, the moments it switched that no program has had yet are forgotten too: a line started afresh with it does not get the cartons that passed while nothing ran.",
            "clearObjects(\"Bin\")",
        ),
        item(
            "deleteObject",
            "deleteObject(index)",
            "Take one part out of the list this program used last, by its place in the list (from 0).",
            "deleteObject(0)",
        ),
        item(
            "deleteFirstObject",
            "deleteFirstObject",
            "Take the first part out of the list this program used last.",
            "deleteFirstObject",
        ),
        item(
            "captureCamera",
            "captureCamera",
            "Take one picture for the tracking this program used last (tracking 0 when none yet): the same as captureAndDetect.",
            "captureCamera",
        ),
        item(
            "pauseCamera",
            "pauseCamera",
            "Kept so that programs of Delta X Software 2 run: it does nothing. Here the camera only takes a picture when a program asks (captureAndDetect).",
            "pauseCamera",
        ),
        item(
            "resumeCamera",
            "resumeCamera",
            "Kept so that programs of Delta X Software 2 run: it does nothing. Take pictures with captureAndDetect in a loop.",
            "resumeCamera",
        ),
        ReferenceItem {
            summary_vi: None,
            name: "GetObjectInArea".into(),
            category: ReferenceCategory::Function,
            signature: "#GetObjectInArea(t, X_MIN=minimum, X_MAX=maximum)".into(),
            summary: format!("The older way to ask which parts lie between two X (or Y_MIN, Y_MAX) limits: the answer has .Count and .0.UID, .0.X, .0.Y … like objectsInArea, which new programs use. It reserves nothing. {T}"),
            example: Some("#Zone = #GetObjectInArea(0, X_MIN=-100, X_MAX=100)\nlogMessage(#Zone.Count)".into()),
            profile: None,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A calibration of a camera looking straight down (0.25 mm per pixel) for a robot whose
    /// frame is turned `turn` degrees and shifted by `shift` from the first robot's.
    fn calibration(robot: &str, turn: f64, shift: [f64; 2]) -> Calibration {
        let (c, s) = (turn.to_radians().cos(), turn.to_radians().sin());
        let points = [
            [100.0, 100.0],
            [700.0, 120.0],
            [680.0, 500.0],
            [90.0, 480.0],
        ]
        .map(|[u, v]| {
            let p = [0.25 * u - 100.0, -0.25 * v + 75.0];
            CalibrationPoint {
                image: [u, v],
                robot: [
                    c * p[0] - s * p[1] + shift[0],
                    s * p[0] + c * p[1] + shift[1],
                ],
                ..Default::default()
            }
        })
        .to_vec();
        calib::solved(Calibration {
            points,
            robot: Some(robot.into()),
            image_size: Some([800, 600]),
            ..Default::default()
        })
    }

    #[test]
    fn a_second_robot_gets_the_parts_in_its_own_frame() {
        let first = calibration("robot0", 0.0, [0.0, 0.0]);
        let other = calibration("robot1", 180.0, [400.0, 0.0]);
        let plane = plane_between(&first, &other).expect("a plane");
        let p = plane.apply([10.0, 20.0]);
        assert!(
            (p[0] - 390.0).abs() < 1e-6 && (p[1] + 20.0).abs() < 1e-6,
            "{p:?}"
        );
        let v = plane.turn([30.0, 0.0]);
        assert!((v[0] + 30.0).abs() < 1e-6 && v[1].abs() < 1e-6, "{v:?}");
        assert!((plane.degrees().abs() - 180.0).abs() < 1e-6);
        // The area a robot gives is in its own coordinates.
        let area = Area {
            x: [380.0, 400.0],
            y: [-30.0, -10.0],
            to_robot: Some(plane),
            reach: None,
            which: Which::Good,
        };
        assert!(area.holds_for_test([10.0, 20.0]));
        assert!(!area.holds_for_test([-10.0, 20.0]));
        assert_eq!(fold_degrees(190.0), -170.0);
    }

    #[test]
    fn a_list_without_a_camera_reaches_a_second_robot_through_a_shared_camera() {
        let first = calibration("robot0", 0.0, [0.0, 0.0]);
        let other = calibration("robot1", 90.0, [-250.0, 30.0]);
        let elsewhere = calibration("robot2", 0.0, [0.0, 0.0]);
        let cameras = vec![vec![elsewhere], vec![first.clone(), other]];
        // The first robot takes the list as it is.
        assert!(plane_through_cameras(&cameras, "robot0", "robot0").is_none());
        // The second gets it turned and shifted like its calibration of the shared camera.
        let plane = plane_through_cameras(&cameras, "robot0", "robot1").expect("a plane");
        let p = plane.apply([10.0, 20.0]);
        assert!(
            (p[0] + 270.0).abs() < 1e-6 && (p[1] - 40.0).abs() < 1e-6,
            "{p:?}"
        );
        // A robot calibrated with no camera the first one has: nothing to go by.
        assert!(plane_through_cameras(&cameras, "robot0", "robot2").is_none());
        // A camera's first calibration made before robots were named is the first robot's.
        let unnamed = Calibration {
            robot: None,
            ..first
        };
        let other = calibration("robot1", 0.0, [-250.0, 0.0]);
        let plane = plane_through_cameras(&[vec![unnamed, other]], "robot0", "robot1").unwrap();
        let p = plane.apply([0.0, 0.0]);
        assert!((p[0] + 250.0).abs() < 1e-6 && p[1].abs() < 1e-6, "{p:?}");
    }
}
