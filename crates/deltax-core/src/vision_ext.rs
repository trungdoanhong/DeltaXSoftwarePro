//! Vision in programs: `detect` and `readDetection`, with the variables the legacy app's
//! programs read.
//!
//! ```text
//! detect("Job", "Parts")              takes a picture with vision job "Job" and fills
//!                                      #VisionLists.Parts.Count, .Status, .FrameId …
//!                                      #VisionLists.Parts.0.X  .Y  .A  .Type  .Label …
//!                                      checked parts: .Pass .Failed .Checks.<name>
//!                                      codes read: .Text .Code (QR, DataMatrix, Code128 …)
//! readDetection("Parts", #i, "P")     copies row #i to #VisionItems.P (.Found = 1 or 0)
//! waitForPart("P", "X", from[, to])   on a belt: waits until part P reaches `from`
//! logPart("P")                        writes part P down in the run's production journal
//! ```
//!
//! On a job whose parts ride a conveyor, a picture lists only the parts no earlier picture
//! listed (each one's position is carried along the belt and matched), and every part gets
//! `.Time`, the moment of the picture on the device clock, and `.Belt`, the belt velocity:
//! `SYNC #VisionItems.P.Belt AT #VisionItems.P.Time` then follows the part from where the
//! picture saw it.
//!
//! The values live for the session only. A picture that cannot be taken, or a camera that
//! is not calibrated, empties the list and stops the program: a robot must never move to
//! the positions of an older picture.

use async_trait::async_trait;
use deltax_contract::*;
use deltax_device::DeviceManager;
use deltax_vision::{is_practice_camera, VisionService};
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

/// A part a belt list gave already, until it is out of sight.
#[derive(Clone, Debug)]
struct Seen {
    part: u32,
    x: f64,
    y: f64,
    /// Device clock, s.
    at: f64,
    /// How far the belt had run then, mm.
    travel: f64,
    /// Pictures since it was last seen.
    misses: u32,
}

/// Pictures a listed part may be missing from (hidden by the robot, cut by the edge)
/// before it is forgotten.
const MISSES_TO_FORGET: u32 = 3;
/// How long `detect` waits for a camera that takes its pictures when its input line fires.
pub(crate) const FIRED_WAIT: Duration = Duration::from_secs(10);
/// How often `detect` looks for a picture the line fired meanwhile.
const FIRED_LOOK: Duration = Duration::from_millis(10);
/// Forgotten after this long anyway, s.
const SEEN_FOR_AT_MOST_S: f64 = 120.0;
/// `waitForPart` waits at most this long, s.
const LONGEST_WAIT_S: f64 = 120.0;
/// With an encoder, `waitForPart` looks again at least this often, s.
const ENCODER_LOOK_S: f64 = 0.02;
/// Automatic encoder reports asked for while vision follows a belt, ms.
const ENCODER_REPORT_MS: u32 = 50;
/// How long `detect` waits for the first encoder reports, s.
const ENCODER_FIRST_REPORT_S: f64 = 1.0;
/// Reports turned on just now are used once they span this long: the speed comes from them, s.
const ENCODER_SETTLE_S: f64 = 0.3;

/// How a belt is followed: its direction, and how far it has run.
#[derive(Clone, Debug)]
pub(crate) struct BeltRide {
    /// Unit vector in robot X, Y.
    pub direction: [f64; 2],
    pub ride: Ride,
    /// How long before the app gets a picture the camera took it, s.
    pub delay_s: f64,
    /// When the camera takes its pictures.
    pub pictures: PictureTrigger,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ride {
    /// No encoder: the belt runs steadily at this speed, mm/s.
    Steady { speed: f64 },
    /// An encoder reports the belt position: belt mm = `scale` × its value.
    Encoder { device: String, scale: f64 },
    /// No encoder, but the app runs the belt's X Conveyor: belt mm = `scale` × the run
    /// worked out from the speeds the app gave it.
    Commands { device: String, scale: f64 },
}

impl BeltRide {
    pub(crate) fn of(job: &str, belt: &Belt) -> Result<Self> {
        let speed = belt.velocity[0].hypot(belt.velocity[1]);
        if !(speed.is_finite() && speed > 1e-9) {
            return Err(Error::invalid(format!(
                "The belt of vision job \"{job}\" has no direction: give its speed along robot X and Y (Vision, step Output)."
            )));
        }
        let direction = [belt.velocity[0] / speed, belt.velocity[1] / speed];
        let scale = if belt.encoder_scale.is_finite() && belt.encoder_scale != 0.0 {
            belt.encoder_scale
        } else {
            1.0
        };
        let named = |d: &Option<String>| {
            d.as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .map(str::to_string)
        };
        let ride = match (named(&belt.encoder), named(&belt.conveyor)) {
            (Some(device), _) => Ride::Encoder { device, scale },
            (None, Some(device)) => Ride::Commands { device, scale },
            (None, None) => Ride::Steady { speed },
        };
        let delay_s = if belt.picture_delay_ms.is_finite() {
            belt.picture_delay_ms.max(0.0) / 1000.0
        } else {
            0.0
        };
        Ok(Self {
            direction,
            ride,
            delay_s,
            pictures: belt.pictures,
        })
    }

    /// The moment (device clock, s) a picture the app got at `got` shows.
    pub(crate) fn pictured(&self, got: f64) -> f64 {
        got - self.delay_s
    }

    /// The belt as a calibration with marks that rode it measured it: `way` is robot mm per
    /// belt mm. Its direction replaces the one typed in; its length corrects the belt mm.
    pub(crate) fn carried(mut self, way: Option<[f64; 2]>) -> Self {
        let Some(way) = way else {
            return self;
        };
        let length = way[0].hypot(way[1]);
        if !(length.is_finite() && length > 1e-6) {
            return self;
        }
        self.direction = [way[0] / length, way[1] / length];
        self.ride = match self.ride {
            Ride::Steady { speed } => Ride::Steady {
                speed: speed * length,
            },
            Ride::Encoder { device, scale } => Ride::Encoder {
                device,
                scale: scale * length,
            },
            Ride::Commands { device, scale } => Ride::Commands {
                device,
                scale: scale * length,
            },
        };
        self
    }
}

/// The practice belt rides on the encoder its job names (a simulated X Conveyor run from the
/// control panel moves it); without one, or before that encoder reports, it runs on the clock at the speed its camera
/// settings give.
pub(crate) fn practice_belt_drive(
    vision: &Arc<VisionService>,
    devices: &Arc<DeviceManager>,
) -> deltax_vision::BeltDrive {
    let (vision, devices) = (Arc::downgrade(vision), Arc::downgrade(devices));
    Arc::new(move |at| {
        let (vision, devices) = (vision.upgrade()?, devices.upgrade()?);
        let job = vision.job(deltax_vision::BELT_PRACTICE_JOB).ok()?;
        let belt = job.belt?;
        let encoder = belt.encoder.filter(|e| !e.trim().is_empty())?;
        let scale = if belt.encoder_scale.is_finite() && belt.encoder_scale != 0.0 {
            belt.encoder_scale
        } else {
            1.0
        };
        devices
            .encoder_at(&encoder, devices.clock_at(at))
            .map(|value| value * scale)
    })
}

/// Where a robot stands, for a camera on its arm: the robot named, or the only connected
/// one. Only a position the robot is sure of, standing still.
pub(crate) fn robot_position(devices: &Arc<DeviceManager>) -> deltax_vision::RobotAt {
    let devices = Arc::downgrade(devices);
    Arc::new(move |robot: Option<&str>| {
        let none = || Error::new(ErrorCode::NotFound, "No robot is connected.");
        let devices = devices.upgrade().ok_or_else(none)?;
        let robots: Vec<_> = devices
            .devices()
            .into_iter()
            .filter(|d| d.state.robot.is_some())
            .filter(|d| match robot {
                Some(id) => d.config.id == id,
                // Without a robot named, the one connected.
                None => d.connection == ConnectionState::Connected,
            })
            .collect();
        let device = match (robots.as_slice(), robot) {
            ([one], _) => one,
            ([], Some(id)) => {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("The robot {id} of the camera's calibration is not in the project."),
                ))
            }
            ([], None) => return Err(none()),
            (_, _) => return Err(Error::invalid(
                "Several robots are connected: calibrate the camera with the robot it rides on.",
            )),
        };
        let name = &device.config.name;
        if device.connection != ConnectionState::Connected {
            return Err(Error::new(
                ErrorCode::NotConnected,
                format!("{name} is not connected."),
            ));
        }
        let state = device.state.robot.as_ref().ok_or_else(none)?;
        let position = match (&state.position, state.position_trusted) {
            (Some(p), true) => p,
            _ => {
                return Err(Error::new(
                    ErrorCode::NotHomed,
                    format!("{name} does not know where it is: home it first."),
                ))
            }
        };
        if state.moving {
            return Err(Error::new(
                ErrorCode::Busy,
                format!("{name} is moving: take the picture once it stands still."),
            ));
        }
        Ok([position.x, position.y, position.z])
    })
}

/// Where the tool of a connected simulated robot is (X, Y): the practice camera shows it.
pub(crate) fn sim_tool(devices: &DeviceManager) -> Option<[f64; 2]> {
    devices.devices().into_iter().find_map(|device| {
        let simulated = matches!(device.config.link, LinkConfig::Simulated { .. });
        if !simulated || device.connection != ConnectionState::Connected {
            return None;
        }
        let position = device.state.robot?.position?;
        Some([position.x, position.y])
    })
}

/// Run a picture-taking call off the async threads: a camera may take seconds to answer.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| Error::internal(format!("vision task failed ({e})")))?
}

pub(crate) struct VisionExtension {
    pub vision: Arc<VisionService>,
    pub devices: Arc<DeviceManager>,
    pub vars: Arc<dyn VarStore>,
    /// Belt lists: the parts given already, by list (and job).
    seen: Mutex<HashMap<String, Vec<Seen>>>,
    /// The parts on each belt that programs share (`captureAndDetect`, `claimObject` …).
    pub(crate) tracking: Mutex<crate::tracking_ext::Trackings>,
    /// Where `logPart` writes.
    pub production: Arc<crate::production::ProductionStore>,
    /// Pictures of failed parts written so far this session (to prune the folder now and then).
    pictures: std::sync::atomic::AtomicU64,
    /// The products, and the Vision job each names for a role (`detect("Top camera")`).
    operator: Arc<crate::operator::OperatorStore>,
    /// The engine, for `selectProduct` (set once it exists).
    pub(crate) engine: std::sync::OnceLock<std::sync::Weak<crate::Engine>>,
    /// Where `detect` is in the pictures of each job whose camera waits for its input line.
    fired: Mutex<HashMap<String, deltax_vision::TriggerCursor>>,
}

impl VisionExtension {
    pub fn new(
        vision: Arc<VisionService>,
        devices: Arc<DeviceManager>,
        vars: Arc<dyn VarStore>,
        production: Arc<crate::production::ProductionStore>,
        operator: Arc<crate::operator::OperatorStore>,
    ) -> Self {
        Self {
            vision,
            devices,
            vars,
            seen: Mutex::new(HashMap::new()),
            tracking: Mutex::new(crate::tracking_ext::Trackings::default()),
            production,
            pictures: std::sync::atomic::AtomicU64::new(0),
            operator,
            engine: std::sync::OnceLock::new(),
            fired: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn set_engine(&self, engine: std::sync::Weak<crate::Engine>) {
        let _ = self.engine.set(engine);
    }

    /// The Vision job a program means by `asked`: the job the product chosen now names for
    /// that role, else the job of that name.
    pub(crate) fn job_named(&self, asked: &str) -> Result<String> {
        match self.operator.job_for(asked) {
            None => Ok(asked.to_string()),
            Some((id, product)) => self.vision.job(&id).map(|job| job.name).map_err(|_| {
                Error::not_found(format!(
                    "the Vision job “{product}” names for “{}”: it is no longer in the project",
                    asked.trim()
                ))
            }),
        }
    }

    /// `selectProduct(product)`: the product by its name, its code or its number (from 1, in
    /// the order of the operator setup).
    fn select_product(&self, args: &[VarValue]) -> Result<VarValue> {
        let usage = "selectProduct needs a product: its name, its code or its number (from 1): selectProduct(#VisionItems.P.Text)";
        let engine = self
            .engine
            .get()
            .and_then(|e| e.upgrade())
            .ok_or_else(|| Error::unsupported("products cannot be chosen here"))?;
        let product = match args.first() {
            Some(VarValue::Number(n)) if n.is_finite() && *n >= 1.0 && n.fract() == 0.0 => {
                engine.product_number(*n as usize)?
            }
            value => {
                let key = text(value).ok_or_else(|| Error::invalid(usage))?;
                self.operator.product_for(&key).ok_or_else(|| {
                    Error::invalid(format!("No product has the name or the code “{key}”."))
                })?
            }
        };
        engine.select_product(&product.id)?;
        Ok(VarValue::Text(product.name))
    }
}

/// Names programs call, lower-case.
const VISION_NAMES: [&str; 6] = [
    "practicefeed",
    "detect",
    "readdetection",
    "waitforpart",
    "logpart",
    "selectproduct",
];

/// The folder of the project where pictures of failed parts go, and how many it keeps.
pub(crate) const FAILED_PICTURES: &str = ".failed-parts";
const KEEP_PICTURES: usize = 2000;

/// Every name the vision extension handles: its own and the tracking commands.
pub(crate) fn names() -> Vec<String> {
    VISION_NAMES
        .iter()
        .chain(crate::tracking_ext::NAMES.iter())
        .chain(crate::arm_ext::NAMES.iter())
        .map(|n| n.to_string())
        .collect()
}

pub(crate) fn reference() -> Vec<ReferenceItem> {
    vec![
        ReferenceItem {
            summary_vi: None,
            name: "practiceFeed".into(),
            category: ReferenceCategory::Primitive,
            signature: "practiceFeed([\"keep\"])".into(),
            summary: "Refill the virtual feeder with three scattered bars and clear the output tray. Pass keep as a string to retain placed parts. Requires the simulated four-axis D600 and the Practice table. No hardware output.".into(),
            example: Some("practiceFeed()\ndelay(500)\ndetect(\"Practice\", \"Parts\")".into()),
            profile: None,
        },
        ReferenceItem {
            summary_vi: None,
            name: "detect".into(),
            category: ReferenceCategory::Primitive,
            signature: "detect(\"job\", \"list\")".into(),
            summary: "Take a picture with a vision job and store the parts found, in robot coordinates, as #VisionLists.<list>: .Count, then .0.X, .0.Y, .0.A (angle; for a part found by its shape, its direction over a whole turn when it has one), .0.Type, .0.Label … for each part in pick order. A part whose kind is checked also has .Pass (1 passed, 0 failed), .Failed (the names of the checks it failed) and .Checks.<name> (each value measured); a printed code read has .Text (what it says) and .Code (QR, DataMatrix, Code128, EAN13, UPCA or Code39). Without \"list\" the job's own list name is used. \"job\" may be a role the products name (operator setup): the job of the product chosen now. On a job whose parts ride a conveyor, only parts no earlier picture listed are given, each with .Time (when the picture was taken) and .Belt (the belt velocity) for SYNC … AT.".into(),
            example: Some("detect(\"Practice\", \"Parts\")\n#n = #VisionLists.Parts.Count".into()),
            profile: None,
        },
        ReferenceItem {
            summary_vi: None,
            name: "readDetection".into(),
            category: ReferenceCategory::Primitive,
            signature: "readDetection(\"list\", index, \"item\"[, \"own\"])".into(),
            summary: "Copy part number index (from 0) of a detect list to #VisionItems.<item>: .Found is 1 when there is such a part, then .X, .Y, .A, .W, .L, .Type, .Label, .Confidence (and .Z, the top of a part in a bin; .Time, .Belt on a conveyor). Positions are in the coordinates of the robot the camera was first calibrated with; when another robot takes the parts, add \"own\": they are then in the coordinates of the robot the program moves (calibrate the camera with it too).".into(),
            example: Some("readDetection(\"Parts\", #i, \"P\")\nG01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]".into()),
            profile: None,
        },
        ReferenceItem {
            summary_vi: None,
            name: "waitForPart".into(),
            category: ReferenceCategory::Primitive,
            signature: "waitForPart(\"item\", \"X\" | \"Y\", from[, to])".into(),
            summary: "On a conveyor: wait until part #VisionItems.<item> has ridden to `from` along robot X or Y (by the belt encoder when the job has one), then put where it is now into its X, Y and Time. #VisionItems.<item>.Missed becomes 1 when it is already past `to`: too late to pick.".into(),
            example: Some("waitForPart(\"P\", \"X\", -60, 40)\nIF #VisionItems.P.Missed == 0\n  SYNC #VisionItems.P.Belt AT #VisionItems.P.Time\n  G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]\nENDIF".into()),
            profile: None,
        },
        ReferenceItem {
            summary_vi: None,
            name: "logPart".into(),
            category: ReferenceCategory::Primitive,
            signature: "logPart(\"item\")".into(),
            summary: "Write part #VisionItems.<item> down in the production journal of the run: its kind, pass or fail and the checks it failed, the code's text, each value measured, where it was (and the picture of a failed part, when its job keeps them). Call it once for each part the program is done with. A program started from the editor is a test: nothing is written.".into(),
            example: Some("readDetection(\"Plates\", 0, \"P\")\nlogPart(\"P\")".into()),
            profile: None,
        },
        ReferenceItem {
            summary_vi: None,
            name: "selectProduct".into(),
            category: ReferenceCategory::Primitive,
            signature: "selectProduct(product)".into(),
            summary: "Choose the product the cell makes: its name, its code (set in the operator setup) or its number (from 1). From then on a Vision job asked for by a role of the products (detect(\"Top camera\")) is the new product's. While the cell runs, only a product that runs the same programs can be chosen: the run ends as a changeover and the next one goes on.".into(),
            example: Some("detect(\"Tray code\", \"Codes\")\nreadDetection(\"Codes\", 0, \"C\")\nIF #VisionItems.C.Found == 1\n  selectProduct(#VisionItems.C.Text)\nENDIF\ndetect(\"Parts camera\", \"Parts\")".into()),
            profile: None,
        },
    ]
}

pub(crate) fn text(value: Option<&VarValue>) -> Option<String> {
    match value? {
        VarValue::Text(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        VarValue::Number(n) => Some(format!("{n}")),
        _ => None,
    }
}

pub(crate) fn number(v: f64) -> VarValue {
    // Three decimals: a micrometre is beyond any camera, and the numbers stay readable.
    VarValue::Number((v * 1000.0).round() / 1000.0)
}

/// A belt velocity as a program uses it: `SYNC #…Belt`.
pub(crate) fn belt_value(velocity: [f64; 2]) -> VarValue {
    VarValue::Point3(Point3::at(velocity[0], velocity[1], 0.0))
}

/// A device-clock moment, to the tenth of a millisecond.
pub(crate) fn moment(seconds: f64) -> VarValue {
    VarValue::Number((seconds * 1e4).round() / 1e4)
}

pub(crate) fn number_of(value: Option<&VarValue>) -> Option<f64> {
    match value? {
        VarValue::Number(n) if n.is_finite() => Some(*n),
        VarValue::Text(s) => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

/// Where a part given before may be once the belt has run to `travel`, and how near a new
/// sighting must be to be it.
fn same_part(seen: &Seen, found: &FoundPart, direction: [f64; 2], travel: f64) -> Option<f64> {
    if seen.part != found.part {
        return None;
    }
    let (x, y) = (found.x?, found.y?);
    let ride = travel - seen.travel;
    let distance = (seen.x + direction[0] * ride - x).hypot(seen.y + direction[1] * ride - y);
    let size = found
        .width_mm
        .zip(found.length_mm)
        .map_or(10.0, |(w, l)| w.min(l));
    (distance <= (0.5 * size).max(3.0)).then_some(distance)
}

/// Keep only the parts `memory` has not given yet (in their order), and remember them.
fn only_new(
    memory: &mut Vec<Seen>,
    parts: Vec<FoundPart>,
    direction: [f64; 2],
    travel: f64,
    now: f64,
) -> (Vec<FoundPart>, usize) {
    let mut matched = vec![false; memory.len()];
    let mut fresh = Vec::new();
    let mut known = 0;
    for part in parts {
        let best = memory
            .iter()
            .enumerate()
            .filter(|(i, _)| !matched[*i])
            .filter_map(|(i, seen)| same_part(seen, &part, direction, travel).map(|d| (i, d)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((i, _)) => {
                matched[i] = true;
                known += 1;
                let seen = &mut memory[i];
                (seen.x, seen.y) = (part.x.unwrap_or(seen.x), part.y.unwrap_or(seen.y));
                (seen.at, seen.travel, seen.misses) = (now, travel, 0);
            }
            None => fresh.push(part),
        }
    }
    for (seen, matched) in memory.iter_mut().zip(&matched) {
        if !matched {
            seen.misses += 1;
        }
    }
    memory.retain(|s| s.misses <= MISSES_TO_FORGET && now - s.at <= SEEN_FOR_AT_MOST_S);
    memory.extend(fresh.iter().filter_map(|f| {
        Some(Seen {
            part: f.part,
            x: f.x?,
            y: f.y?,
            at: now,
            travel,
            misses: 0,
        })
    }));
    (fresh, known)
}

/// Everything a picture said of a part, as programs read it.
pub(crate) fn row(part: &FoundPart) -> BTreeMap<String, VarValue> {
    let mut map = BTreeMap::new();
    map.insert("Type".to_string(), VarValue::Number(part.part as f64));
    map.insert("Label".to_string(), VarValue::Text(part.name.clone()));
    map.insert("Confidence".to_string(), number(part.score));
    map.insert("X".to_string(), number(part.x.unwrap_or(0.0)));
    map.insert("Y".to_string(), number(part.y.unwrap_or(0.0)));
    // A part in a bin: the robot Z of its top.
    if let Some(z) = part.z {
        map.insert("Z".to_string(), number(z));
    }
    // A part in a bin: how far its top is tilted, and the way it faces.
    if let Some(tilt) = part.tilt {
        map.insert("Tilt".to_string(), number(tilt));
        map.insert("Lean".to_string(), number(part.lean.unwrap_or(0.0)));
    }
    map.insert("W".to_string(), number(part.width_mm.unwrap_or(0.0)));
    map.insert("L".to_string(), number(part.length_mm.unwrap_or(0.0)));
    map.insert("U".to_string(), number(part.u));
    map.insert("V".to_string(), number(part.v));
    let known = part.angle_robot.is_some();
    map.insert(
        "AngleKnown".to_string(),
        VarValue::Number(known as u8 as f64),
    );
    let directed = known && part.angle_period == Some(360.0);
    map.insert(
        "Directed".to_string(),
        VarValue::Number(directed as u8 as f64),
    );
    map.insert("A".to_string(), number(part.angle_robot.unwrap_or(0.0)));
    map.insert("Ignored".to_string(), VarValue::Number(0.0));
    // Checked parts: whether it passed, which checks failed, and each value by name.
    map.insert(
        "Pass".to_string(),
        VarValue::Number((part.pass != Some(false)) as u8 as f64),
    );
    map.insert(
        "Checked".to_string(),
        VarValue::Number(part.pass.is_some() as u8 as f64),
    );
    let failed: Vec<&str> = part
        .checks
        .iter()
        .filter(|c| c.fail.is_some())
        .map(|c| c.name.as_str())
        .collect();
    map.insert("Failed".to_string(), VarValue::Text(failed.join(", ")));
    if !part.checks.is_empty() {
        let values = part
            .checks
            .iter()
            .map(|c| (check_key(&c.name), number(c.value.unwrap_or(0.0))))
            .collect();
        map.insert("Checks".to_string(), VarValue::Map(values));
    }
    // A part sorted into kinds: its kind, and the share of the examples that agreed.
    if let Some(kind) = &part.kind {
        map.insert("Kind".to_string(), VarValue::Text(kind.clone()));
        map.insert(
            "KindScore".to_string(),
            number(part.kind_score.unwrap_or(0.0)),
        );
    }
    // A code read: its text and its kind.
    if let Some(text) = &part.text {
        map.insert("Text".to_string(), VarValue::Text(text.clone()));
        let kind = part.code.map(|k| k.name()).unwrap_or_default();
        map.insert("Code".to_string(), VarValue::Text(kind.to_string()));
    }
    map
}

impl VisionExtension {
    /// Replace a whole variable tree (fields stored one by one earlier must not show through).
    pub(crate) fn put(&self, name: &str, value: VarValue) -> Result<()> {
        for stale in self.vars.list(Some(&format!("{name}."))) {
            self.vars.remove(&stale.name);
        }
        self.vars.set(name, value, false)
    }

    /// How far the belt had run at device-clock moment `at`, mm.
    pub(crate) fn travel(&self, belt: &BeltRide, at: f64) -> Result<f64> {
        match &belt.ride {
            Ride::Steady { speed } => Ok(speed * at),
            Ride::Encoder { device, scale } => self
                .devices
                .encoder_at(device, at)
                .map(|value| value * scale)
                .ok_or_else(|| {
                    Error::invalid(format!(
                        "The encoder {device} has not reported its position lately: is it connected and its reports on?"
                    ))
                }),
            Ride::Commands { device, scale } => self
                .devices
                .conveyor_run_at(device, at)
                .map(|run| run * scale)
                .ok_or_else(|| {
                    Error::invalid(format!(
                        "The app does not know how fast the conveyor {device} runs: give it a speed (M311) before taking pictures of its belt."
                    ))
                }),
        }
    }

    /// Belt velocity around device-clock moment `at`, robot mm/s.
    pub(crate) fn velocity(&self, belt: &BeltRide, at: f64) -> [f64; 2] {
        let speed = match &belt.ride {
            Ride::Steady { speed } => *speed,
            Ride::Encoder { device, scale } => {
                self.devices.encoder_speed(device, at).unwrap_or(0.0) * scale
            }
            Ride::Commands { device, scale } => {
                self.devices.conveyor_speed_at(device, at).unwrap_or(0.0) * scale
            }
        };
        [belt.direction[0] * speed, belt.direction[1] * speed]
    }

    /// Make sure encoder `device` reports its position often, and has reported lately.
    async fn ready_encoder(&self, job: &str, device: &str, origin: CommandOrigin) -> Result<()> {
        let info = self.devices.device(device).map_err(|_| {
            Error::invalid(format!(
                "The encoder {device} of vision job \"{job}\" is not in this project."
            ))
        })?;
        if info.connection != ConnectionState::Connected {
            return Err(Error::invalid(format!(
                "The encoder {device} of vision job \"{job}\" is not connected."
            )));
        }
        let Some(encoder) = info.state.encoder else {
            return Err(Error::invalid(format!(
                "{device}, the encoder of vision job \"{job}\", is not an encoder."
            )));
        };
        let period = encoder.auto_report_ms.unwrap_or(0);
        let start = self.devices.clock_s();
        let turned_on = period == 0 || period > 2 * ENCODER_REPORT_MS;
        if turned_on {
            self.devices
                .act(
                    device,
                    DeviceAction::EncoderAutoReport {
                        interval_ms: ENCODER_REPORT_MS,
                    },
                    origin,
                )
                .await?;
        }
        let deadline = start + ENCODER_FIRST_REPORT_S;
        loop {
            let now = self.devices.clock_s();
            let settled = !turned_on || now - start >= ENCODER_SETTLE_S;
            if settled
                && self.devices.encoder_at(device, now).is_some()
                && self.devices.encoder_speed(device, now).is_some()
            {
                return Ok(());
            }
            if now > deadline {
                return Err(Error::invalid(format!(
                    "The encoder {device} does not report its position."
                )));
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// The way the belt of `job` carries parts (robot mm per belt mm), when its camera was
    /// calibrated with marks that rode the belt.
    pub(crate) fn belt_way(&self, job: &deltax_contract::VisionJob) -> Option<[f64; 2]> {
        let camera = job.camera.as_deref()?;
        self.vision.calibration(camera)?.fit?.belt
    }

    /// The belt of `job` as calibration marks on it are placed (belt mm as the job follows
    /// it, before any calibration correction), ready to say how far it has run: its encoder
    /// reporting. `None` without a belt, or when it cannot be followed now.
    pub(crate) async fn ready_belt(&self, job: &str) -> Option<BeltRide> {
        let found = self.vision.job(job).ok()?;
        let ride = BeltRide::of(&found.name, found.belt.as_ref()?).ok()?;
        match &ride.ride {
            Ride::Encoder { device, .. } => {
                self.ready_encoder(&found.name, device, CommandOrigin::Manual)
                    .await
                    .ok()?;
            }
            Ride::Commands { device, .. } => self.ready_conveyor(&found.name, device).ok()?,
            Ride::Steady { .. } => {}
        }
        Some(ride)
    }

    /// How far `ride` had run at `at`, belt mm; `None` when not known.
    pub(crate) fn run_at(&self, ride: &BeltRide, at: tokio::time::Instant) -> Option<f64> {
        self.travel(ride, self.devices.clock_at(at)).ok()
    }

    /// How far `ride` had run when the picture the app got at `at` was taken, belt mm.
    pub(crate) fn pictured_run(&self, ride: &BeltRide, at: tokio::time::Instant) -> Option<f64> {
        self.travel(ride, ride.pictured(self.devices.clock_at(at)))
            .ok()
    }

    /// Make sure the app runs conveyor `device` and knows how fast.
    fn ready_conveyor(&self, job: &str, device: &str) -> Result<()> {
        let info = self.devices.device(device).map_err(|_| {
            Error::invalid(format!(
                "The conveyor {device} of vision job \"{job}\" is not in this project."
            ))
        })?;
        if info.connection != ConnectionState::Connected {
            return Err(Error::invalid(format!(
                "The conveyor {device} of vision job \"{job}\" is not connected."
            )));
        }
        if info.state.conveyor.is_none() {
            return Err(Error::invalid(format!(
                "{device}, the conveyor of vision job \"{job}\", is not a conveyor."
            )));
        }
        if self
            .devices
            .conveyor_run_at(device, self.devices.clock_s())
            .is_none()
        {
            return Err(Error::invalid(format!(
                "The app does not know how fast the conveyor {device} runs: give it a speed (M311, or M311 0 to stop it) before vision job \"{job}\" follows its belt."
            )));
        }
        Ok(())
    }

    /// The belt of a job, ready to be followed.
    pub(crate) async fn belt_of(&self, job: &str, program: &str) -> Result<Option<BeltRide>> {
        let Ok(found) = self.vision.job(job) else {
            // `detect` itself says the job does not exist.
            return Ok(None);
        };
        let Some(belt) = &found.belt else {
            return Ok(None);
        };
        let ride = BeltRide::of(&found.name, belt)?.carried(self.belt_way(&found));
        match &ride.ride {
            Ride::Encoder { device, .. } => {
                let origin = CommandOrigin::Script {
                    program: program.to_string(),
                };
                self.ready_encoder(&found.name, device, origin).await?
            }
            Ride::Commands { device, .. } => self.ready_conveyor(&found.name, device)?,
            Ride::Steady { .. } => {}
        }
        Ok(Some(ride))
    }

    async fn detect(&self, program: &str, args: &[VarValue]) -> Result<VarValue> {
        let job = text(args.first()).ok_or_else(|| {
            Error::invalid("detect needs the name of a vision job: detect(\"Job\", \"Parts\")")
        })?;
        let job = self.job_named(&job)?;
        let asked_list = text(args.get(1));
        let tool = sim_tool(&self.devices);
        let result =
            match self.belt_of(&job, program).await {
                Err(error) => Err(error),
                Ok(ride) => self.picture_for(&job, tool).await.and_then(
                    |(detection, at, practice, found)| {
                        let got = self.devices.clock_at(at);
                        let time = ride.as_ref().map_or(got, |ride| ride.pictured(got));
                        let belt = match ride {
                            Some(ride) => {
                                let travel = self.travel(&ride, time)?;
                                let velocity = self.velocity(&ride, time);
                                Some((ride, travel, velocity))
                            }
                            None => None,
                        };
                        Ok((detection, time, practice, found, belt))
                    },
                ),
            };
        let list = asked_list
            .clone()
            .or_else(|| result.as_ref().ok().map(|(d, ..)| d.list.clone()))
            .or_else(|| self.vision.job(&job).ok().map(|j| j.output.list))
            .unwrap_or_else(|| "Parts".to_string());
        let name = format!("VisionLists.{list}");
        let mut map = BTreeMap::new();
        match result {
            Ok((mut detection, time, practice, found, belt)) => {
                map.insert("Time".to_string(), moment(time));
                if let Some((ride, travel, velocity)) = &belt {
                    let key = format!("{}\u{1f}{}", found.id, list.to_ascii_lowercase());
                    let mut seen = self.seen.lock();
                    let memory = seen.entry(key).or_default();
                    let parts = std::mem::take(&mut detection.parts);
                    let (mut fresh, known) = only_new(memory, parts, ride.direction, *travel, time);
                    if let Some(max) = found.output.max_parts {
                        fresh.truncate(max as usize);
                    }
                    detection.parts = fresh;
                    map.insert("Belt".to_string(), belt_value(*velocity));
                    map.insert("Travel".to_string(), number(*travel));
                    map.insert("Known".to_string(), VarValue::Number(known as f64));
                }
                map.insert("Status".to_string(), VarValue::Text("OK".into()));
                map.insert(
                    "Count".to_string(),
                    VarValue::Number(detection.parts.len() as f64),
                );
                let frame = VarValue::Number(detection.frame_id as f64);
                map.insert("FrameId".to_string(), frame.clone());
                map.insert("Frame".to_string(), frame.clone());
                map.insert(
                    "CaptureNs".to_string(),
                    VarValue::Number(detection.captured_ms as f64 * 1e6),
                );
                map.insert("Revision".to_string(), VarValue::Number(1.0));
                map.insert(
                    "TestMedia".to_string(),
                    VarValue::Number(practice as u8 as f64),
                );
                map.insert(
                    "Ambiguous".to_string(),
                    VarValue::Number(detection.unclear as f64),
                );
                let robot = self.job_robot(&found.name);
                for (index, part) in detection.parts.iter().enumerate() {
                    let mut fields = row(part);
                    if let Some(robot) = &robot {
                        fields.insert("Robot".to_string(), VarValue::Text(robot.clone()));
                    }
                    fields.insert("Time".to_string(), moment(time));
                    fields.insert("FrameId".to_string(), frame.clone());
                    fields.insert("JobName".to_string(), VarValue::Text(found.name.clone()));
                    if let Some((_, travel, velocity)) = &belt {
                        fields.insert("Belt".to_string(), belt_value(*velocity));
                        fields.insert("Travel".to_string(), number(*travel));
                        fields.insert("Job".to_string(), VarValue::Text(found.name.clone()));
                    }
                    map.insert(index.to_string(), VarValue::Map(fields));
                }
                self.put(&name, VarValue::Map(map))?;
                Ok(VarValue::Null)
            }
            Err(error) => {
                map.insert("Status".to_string(), VarValue::Text("Error".into()));
                map.insert("Count".to_string(), VarValue::Number(0.0));
                map.insert("Message".to_string(), VarValue::Text(error.message.clone()));
                let _ = self.put(&name, VarValue::Map(map));
                Err(error)
            }
        }
    }

    /// `readDetection("list", index, "item"[, "own"])`: one row of a list, in the coordinates
    /// the list is in (the camera's first robot), or with "own" in those of `robot`, the one
    /// the program moves.
    fn read_detection(&self, robot: Option<&str>, args: &[VarValue]) -> Result<VarValue> {
        let usage =
            "readDetection needs a list, a number and a name: readDetection(\"Parts\", #i, \"P\")";
        let own = match text(args.get(3)) {
            None => false,
            Some(word) if word.trim().eq_ignore_ascii_case("own") => true,
            Some(word) => {
                return Err(Error::invalid(format!(
                    "readDetection: \"{word}\" is not \"own\" (the coordinates of the robot this program moves)."
                )))
            }
        };
        let list = text(args.first()).ok_or_else(|| Error::invalid(usage))?;
        let index = match args.get(1) {
            Some(VarValue::Number(n)) if n.is_finite() && *n >= 0.0 => n.round() as usize,
            Some(VarValue::Text(s)) => s
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .map(|n| n.round() as usize)
                .ok_or_else(|| Error::invalid(usage))?,
            _ => return Err(Error::invalid(usage)),
        };
        let item = text(args.get(2)).ok_or_else(|| Error::invalid(usage))?;
        let found = match self.vars.get(&format!("VisionLists.{list}")) {
            Some(VarValue::Map(map)) => map.get(&index.to_string()).cloned(),
            _ => None,
        };
        let mut map = match found {
            Some(VarValue::Map(map)) => {
                let mut map = map;
                map.insert("Found".to_string(), VarValue::Number(1.0));
                if own {
                    self.to_own(&mut map, robot)?;
                }
                map
            }
            _ => BTreeMap::from([("Found".to_string(), VarValue::Number(0.0))]),
        };
        map.insert("Index".to_string(), VarValue::Number(index as f64));
        self.put(&format!("VisionItems.{item}"), VarValue::Map(map))?;
        Ok(VarValue::Null)
    }

    /// Turn a row of a list into the coordinates of `robot`.
    fn to_own(&self, row: &mut BTreeMap<String, VarValue>, robot: Option<&str>) -> Result<()> {
        let robot = robot.ok_or_else(|| {
            Error::invalid("readDetection(…, \"own\"): this program moves no robot. Choose one with SELECT, or as the program's device.")
        })?;
        let job = text(row.get("JobName")).unwrap_or_default();
        if let Some(plane) = self.plane_to(&job, robot)? {
            let at = |row: &BTreeMap<String, VarValue>, name| number_of(row.get(name));
            if let (Some(x), Some(y)) = (at(row, "X"), at(row, "Y")) {
                let [x, y] = plane.apply([x, y]);
                row.insert("X".to_string(), number(x));
                row.insert("Y".to_string(), number(y));
            }
            for name in ["A", "Lean"] {
                let known = name != "A" || at(row, "AngleKnown") == Some(1.0);
                if let Some(angle) = at(row, name).filter(|_| known) {
                    let turned = crate::tracking_ext::fold_degrees(angle + plane.degrees());
                    row.insert(name.to_string(), number(turned));
                }
            }
            if let Some(VarValue::Point3(v)) = row.get("Belt") {
                row.insert("Belt".to_string(), belt_value(plane.turn([v.x, v.y])));
            }
        }
        row.insert("Robot".to_string(), VarValue::Text(robot.to_string()));
        Ok(())
    }

    /// `logPart("P")`: write the part down in the journal of the run `program` belongs to.
    async fn log_part(&self, program: &str, args: &[VarValue]) -> Result<VarValue> {
        let usage = "logPart needs the name of a part read with readDetection: logPart(\"P\")";
        let item = text(args.first()).ok_or_else(|| Error::invalid(usage))?;
        let fields = match self.vars.get(&format!("VisionItems.{item}")) {
            Some(VarValue::Map(map)) if number_of(map.get("Found")) == Some(1.0) => map,
            _ => {
                return Err(Error::invalid(format!(
                    "there is no part #{item}: read one with readDetection first"
                )))
            }
        };
        // A program started from the editor is a test: nothing is written down.
        let Some(run) = self.production.run_of(program) else {
            return Ok(VarValue::Null);
        };
        let job_name = text(fields.get("JobName"))
            .or_else(|| text(fields.get("Job")))
            .unwrap_or_default();
        let job = self.vision.job(&job_name).ok();
        // A part sorted into kinds is written down by its kind.
        let label = text(fields.get("Kind"))
            .or_else(|| text(fields.get("Label")))
            .unwrap_or_default();
        let kind = number_of(fields.get("Type")).map(|n| n as u32);
        let checked = number_of(fields.get("Checked")) == Some(1.0);
        let pass = checked.then(|| number_of(fields.get("Pass")) == Some(1.0));
        let failed_text = text(fields.get("Failed")).unwrap_or_default();
        // The checks of the part's kind, for their names and limits.
        let checks = job
            .as_ref()
            .and_then(|j| j.parts.iter().find(|p| Some(p.id) == kind))
            .map(|p| p.checks.clone())
            .unwrap_or_default();
        let failed: Vec<String> = match checks.is_empty() {
            false => checks
                .iter()
                .filter(|c| failed_text.split(", ").any(|f| f == c.name))
                .map(|c| c.name.clone())
                .collect(),
            true if failed_text.is_empty() => Vec::new(),
            true => failed_text.split(", ").map(str::to_string).collect(),
        };
        let measured = match fields.get("Checks") {
            Some(VarValue::Map(map)) => map.clone(),
            _ => BTreeMap::new(),
        };
        let values = checks
            .iter()
            .filter_map(|c| {
                let value = number_of(measured.get(&check_key(&c.name)))?;
                Some(PartValue {
                    name: c.name.clone(),
                    value,
                    min: c.min,
                    max: c.max,
                })
            })
            .collect();
        let at = now_ms();
        let mut part = ProductionPart {
            at,
            run,
            job: job.as_ref().map_or(job_name, |j| j.name.clone()),
            label,
            pass,
            failed,
            code: text(fields.get("Code")),
            text: text(fields.get("Text")),
            values,
            x: number_of(fields.get("X")),
            y: number_of(fields.get("Y")),
            picture: None,
        };
        let keep = job.as_ref().is_some_and(|j| j.output.keep_failed);
        if let (Some(false), true, Some(dir), Some(frame)) = (
            pass,
            keep,
            self.production.dir(),
            number_of(fields.get("FrameId")),
        ) {
            let n = self
                .pictures
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let relative = format!("{FAILED_PICTURES}/run-{run}/{at}-{n}.jpg");
            let spot = [
                number_of(fields.get("U")).unwrap_or(0.0),
                number_of(fields.get("V")).unwrap_or(0.0),
            ];
            let (vision, dest) = (self.vision.clone(), dir.join(&relative));
            let saved = blocking(move || {
                let saved = vision.save_part_picture(frame as u64, spot, &dest)?;
                if n % 50 == 49 {
                    prune_pictures(&dir.join(FAILED_PICTURES), KEEP_PICTURES);
                }
                Ok(saved)
            })
            .await;
            match saved {
                Ok(true) => part.picture = Some(relative),
                Ok(false) => {}
                // A picture that cannot be written never stops the cell.
                Err(e) => {
                    tracing::warn!(error = %e.message, "a failed part's picture was not kept")
                }
            }
        }
        self.production.log_part(part);
        Ok(VarValue::Null)
    }

    /// `waitForPart("P", "X", from[, to])`: wait until the part has ridden to `from`, then
    /// put its position now (and the moment, and the belt velocity) into the item.
    async fn wait_for_part(&self, args: &[VarValue]) -> Result<VarValue> {
        let usage = "waitForPart needs a part, an axis and where to wait for it: waitForPart(\"P\", \"X\", -60, 40)";
        let item = text(args.first()).ok_or_else(|| Error::invalid(usage))?;
        let axis = match text(args.get(1)).map(|a| a.to_ascii_uppercase()).as_deref() {
            Some("X") => 0,
            Some("Y") => 1,
            _ => return Err(Error::invalid(usage)),
        };
        let axis_name = if axis == 0 { "X" } else { "Y" };
        let from = number_of(args.get(2)).ok_or_else(|| Error::invalid(usage))?;
        let to = match args.get(3) {
            None | Some(VarValue::Null) => None,
            value => Some(number_of(value).ok_or_else(|| Error::invalid(usage))?),
        };
        let name = format!("VisionItems.{item}");
        let Some(VarValue::Map(mut fields)) = self.vars.get(&name) else {
            return Err(Error::invalid(format!(
                "there is no part #{name}: read one with readDetection first"
            )));
        };
        let not_on_belt = || {
            Error::invalid(format!(
                "#{name} is not on a conveyor: its vision job has no belt speed"
            ))
        };
        let travel0 = number_of(fields.get("Travel")).ok_or_else(not_on_belt)?;
        let job = text(fields.get("Job")).ok_or_else(not_on_belt)?;
        let found = self.vision.job(&job)?;
        let belt = found.belt.clone().ok_or_else(not_on_belt)?;
        let mut belt = BeltRide::of(&job, &belt)?.carried(self.belt_way(&found));
        // A part read in another robot's coordinates rides the way that robot sees the belt.
        let plane = match text(fields.get("Robot")) {
            Some(robot) => self.plane_to(&found.name, &robot)?,
            None => None,
        };
        if let Some(plane) = plane {
            belt.direction = plane.turn(belt.direction);
        }
        let start = [
            number_of(fields.get("X")).unwrap_or(0.0),
            number_of(fields.get("Y")).unwrap_or(0.0),
        ];
        let along = belt.direction[axis];
        if along.abs() < 1e-6 {
            return Err(Error::invalid(format!(
                "the belt of #{name} does not move along {axis_name}"
            )));
        }
        let sign = along.signum();
        let at = |travel: f64| {
            [
                start[0] + belt.direction[0] * (travel - travel0),
                start[1] + belt.direction[1] * (travel - travel0),
            ]
        };
        let deadline = self.devices.clock_s() + LONGEST_WAIT_S;
        let (now, travel) = loop {
            let now = self.devices.clock_s();
            let travel = self.travel(&belt, now)?;
            // mm still to go along the axis (negative: past `from`).
            let left = (from - at(travel)[axis]) * sign;
            if left <= 1e-6 {
                break (now, travel);
            }
            let speed = (self.velocity(&belt, now)[axis] * sign).max(0.0);
            let eta = if speed > 1e-6 {
                left / speed
            } else {
                f64::INFINITY
            };
            if now + eta.min(LONGEST_WAIT_S) > deadline {
                return Err(Error::invalid(format!(
                    "#{name} would not reach {axis_name} = {from} within {LONGEST_WAIT_S:.0} s: is the belt running, and its speed right?"
                )));
            }
            let nap = match belt.ride {
                Ride::Steady { .. } => eta,
                Ride::Encoder { .. } | Ride::Commands { .. } => eta.min(ENCODER_LOOK_S),
            };
            tokio::time::sleep(Duration::from_secs_f64(nap.max(0.001))).await;
        };
        let position = at(travel);
        let missed = to.is_some_and(|to| (position[axis] - to) * sign > 0.0);
        fields.insert("Missed".to_string(), VarValue::Number(missed as u8 as f64));
        fields.insert("X".to_string(), number(position[0]));
        fields.insert("Y".to_string(), number(position[1]));
        fields.insert("Time".to_string(), moment(now));
        fields.insert("Travel".to_string(), number(travel));
        fields.insert("Belt".to_string(), belt_value(self.velocity(&belt, now)));
        self.put(&name, VarValue::Map(fields))?;
        Ok(VarValue::Null)
    }
}

impl VisionExtension {
    /// The picture `detect` takes: a new one, or, from a camera that waits for its input
    /// line, the newest the line fired since the job's last `detect` (the first: one fired a
    /// moment before), waiting up to [`FIRED_WAIT`] for one. With whether the camera is a
    /// practice one, and the job.
    async fn picture_for(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
    ) -> Result<(Detection, tokio::time::Instant, bool, VisionJob)> {
        let found = self.vision.job(job)?;
        let practice = found.camera.as_deref().is_some_and(|c| {
            is_practice_camera(c) || c.starts_with("file:") || c.starts_with("folder:")
        });
        if !self.vision.waits_for_line(job)? {
            let (vision, asked) = (self.vision.clone(), job.to_string());
            let taken = blocking(move || vision.detect_stamped(&asked, tool)).await;
            // A folder of pictures gives its next one to the program's next look, also when
            // this one could not be read.
            if let Some(camera) = found.camera.as_deref().filter(|c| c.starts_with("folder:")) {
                let _ = self.vision.turn_folder(camera, 1);
            }
            let (detection, at) = taken?;
            return Ok((detection, at, practice, found));
        }
        let until = tokio::time::Instant::now() + FIRED_WAIT;
        loop {
            let cursor = self
                .fired
                .lock()
                .get(&found.id)
                .copied()
                .unwrap_or_default();
            let (vision, asked) = (self.vision.clone(), job.to_string());
            let (seen, cursor) = blocking(move || {
                let mut cursor = cursor;
                vision
                    .sight_fired(&asked, tool, &mut cursor)
                    .map(|seen| (seen, cursor))
            })
            .await?;
            self.fired.lock().insert(found.id.clone(), cursor);
            if let Some(seen) = seen {
                return Ok((seen.detection, seen.at, practice, found));
            }
            if tokio::time::Instant::now() >= until {
                return Err(Error::timeout(format!(
                    "No picture in {} s: the camera of vision job \"{}\" takes one when its input line fires (a part passing its sensor).",
                    FIRED_WAIT.as_secs(),
                    found.name
                )));
            }
            tokio::time::sleep(FIRED_LOOK).await;
        }
    }
}

#[async_trait]
impl ScriptExtension for VisionExtension {
    fn names(&self) -> Vec<String> {
        names()
    }

    async fn call(&self, program: &str, name: &str, args: &[VarValue]) -> Result<VarValue> {
        self.call_in(program, None, name, args).await
    }

    async fn call_for(
        &self,
        program: &str,
        robot: &str,
        name: &str,
        args: &[VarValue],
    ) -> Result<VarValue> {
        self.call_in(program, Some(robot), name, args).await
    }
}

impl VisionExtension {
    async fn call_in(
        &self,
        program: &str,
        robot: Option<&str>,
        name: &str,
        args: &[VarValue],
    ) -> Result<VarValue> {
        match name.to_ascii_lowercase().as_str() {
            "practicefeed" => {
                let devices = self.devices.devices();
                let supported = matches!(devices.as_slice(), [d] if Some(d.config.id.as_str()) == robot
                    && d.config.profile == "delta-x-s-d600"
                    && matches!(&d.config.link, LinkConfig::Simulated {model} if model == "delta-x-s-d600?axes=4")
                    && d.connection == ConnectionState::Connected
                    && d.config.options.extra_axes == Some(1)
                    && d.config.options.table_z.is_some()
                    && self.devices.simulated_snapshot(&d.config.id)
                        .is_some_and(|s| s["outputs"]["digital"][0].as_bool() == Some(false)));
                let keep_tray = matches!(args, [VarValue::Text(mode)] if mode == "keep");
                if (!args.is_empty() && !keep_tray)
                    || !supported
                    || self.job_named("Practice")? != "Practice"
                {
                    return Err(Error::invalid("practiceFeed() requires the four-axis D600 simulator and its Practice job."));
                }
                self.vision.practice_feed(keep_tray)?;
                Ok(VarValue::Number(3.0))
            }
            "detect" => self.detect(program, args).await,
            "readdetection" => self.read_detection(robot, args),
            "waitforpart" => self.wait_for_part(args).await,
            "logpart" => self.log_part(program, args).await,
            "selectproduct" => self.select_product(args),
            other if crate::tracking_ext::NAMES.contains(&other) => {
                self.tracking_call(program, robot, other, args).await
            }
            other if crate::arm_ext::NAMES.contains(&other) => {
                self.arm_call(program, robot, other, args).await
            }
            other => Err(Error::unsupported(format!(
                "{other} is not a vision command"
            ))),
        }
    }
}

/// Keep the newest `keep` pictures under `folder` (one folder per run), deleting the rest.
pub(crate) fn prune_pictures(folder: &std::path::Path, keep: usize) {
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
    let Ok(runs) = std::fs::read_dir(folder) else {
        return;
    };
    for run in runs.flatten() {
        let Ok(entries) = std::fs::read_dir(run.path()) else {
            continue;
        };
        for entry in entries.flatten() {
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            files.push((modified, entry.path()));
        }
    }
    if files.len() <= keep {
        return;
    }
    files.sort();
    for (_, path) in &files[..files.len() - keep] {
        let _ = std::fs::remove_file(path);
    }
    // Run folders left empty go too.
    if let Ok(runs) = std::fs::read_dir(folder) {
        for run in runs.flatten() {
            let _ = std::fs::remove_dir(run.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(kind: u32, x: f64, y: f64) -> FoundPart {
        FoundPart {
            part: kind,
            x: Some(x),
            y: Some(y),
            width_mm: Some(20.0),
            length_mm: Some(20.0),
            ..FoundPart::default()
        }
    }

    #[test]
    fn a_belt_list_gives_each_part_once() {
        // Along +X at 30 mm/s: the belt has run 30 mm a second.
        let belt = [1.0, 0.0];
        let mut memory = Vec::new();
        let (fresh, known) = only_new(&mut memory, vec![part(1, -50.0, 0.0)], belt, 300.0, 10.0);
        assert_eq!((fresh.len(), known), (1, 0));
        // A second later it rode 30 mm: the same part. A new one came in behind it, and a
        // part of another kind where the first one would be is another part.
        let (fresh, known) = only_new(
            &mut memory,
            vec![
                part(1, -19.6, 0.3),
                part(1, -80.0, 10.0),
                part(2, -20.0, 0.0),
            ],
            belt,
            330.0,
            11.0,
        );
        assert_eq!(known, 1);
        let xs: Vec<f64> = fresh.iter().map(|f| f.x.unwrap()).collect();
        assert_eq!(xs, [-80.0, -20.0]);
        // Hidden for a few pictures, it is still known; after that it is forgotten.
        for t in [12.0, 13.0, 14.0] {
            assert!(only_new(&mut memory, Vec::new(), belt, 30.0 * t, t)
                .0
                .is_empty());
        }
        assert_eq!(memory.len(), 3);
        only_new(&mut memory, Vec::new(), belt, 450.0, 15.0);
        assert!(memory.is_empty());
    }
}
