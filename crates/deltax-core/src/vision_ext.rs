//! Vision in programs: `detect` and `readDetection`, with the variables the legacy app's
//! programs read.
//!
//! ```text
//! detect("Job", "Parts")              takes a picture with vision job "Job" and fills
//!                                      #VisionLists.Parts.Count, .Status, .FrameId …
//!                                      #VisionLists.Parts.0.X  .Y  .A  .Type  .Label …
//! readDetection("Parts", #i, "P")     copies row #i to #VisionItems.P (.Found = 1 or 0)
//! waitForPart("P", "X", from[, to])   on a belt: waits until part P reaches `from`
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
    /// Pictures since it was last seen.
    misses: u32,
}

/// Pictures a listed part may be missing from (hidden by the robot, cut by the edge)
/// before it is forgotten.
const MISSES_TO_FORGET: u32 = 3;
/// Forgotten after this long anyway, s.
const SEEN_FOR_AT_MOST_S: f64 = 120.0;
/// `waitForPart` waits at most this long, s.
const LONGEST_WAIT_S: f64 = 120.0;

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
}

impl VisionExtension {
    pub fn new(
        vision: Arc<VisionService>,
        devices: Arc<DeviceManager>,
        vars: Arc<dyn VarStore>,
    ) -> Self {
        Self {
            vision,
            devices,
            vars,
            seen: Mutex::new(HashMap::new()),
        }
    }
}

/// Names programs call, lower-case.
pub(crate) const NAMES: [&str; 3] = ["detect", "readdetection", "waitforpart"];

pub(crate) fn reference() -> Vec<ReferenceItem> {
    vec![
        ReferenceItem {
            name: "detect".into(),
            category: ReferenceCategory::Primitive,
            signature: "detect(\"job\", \"list\")".into(),
            summary: "Take a picture with a vision job and store the parts found, in robot coordinates, as #VisionLists.<list>: .Count, then .0.X, .0.Y, .0.A (angle), .0.Type, .0.Label … for each part in pick order. Without \"list\" the job's own list name is used. On a job whose parts ride a conveyor, only parts no earlier picture listed are given, each with .Time (when the picture was taken) and .Belt (the belt velocity) for SYNC … AT.".into(),
            example: Some("detect(\"Practice\", \"Parts\")\n#n = #VisionLists.Parts.Count".into()),
            profile: None,
        },
        ReferenceItem {
            name: "readDetection".into(),
            category: ReferenceCategory::Primitive,
            signature: "readDetection(\"list\", index, \"item\")".into(),
            summary: "Copy part number index (from 0) of a detect list to #VisionItems.<item>: .Found is 1 when there is such a part, then .X, .Y, .A, .W, .L, .Type, .Label (and .Time, .Belt on a conveyor).".into(),
            example: Some("readDetection(\"Parts\", #i, \"P\")\nG01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]".into()),
            profile: None,
        },
        ReferenceItem {
            name: "waitForPart".into(),
            category: ReferenceCategory::Primitive,
            signature: "waitForPart(\"item\", \"X\" | \"Y\", from[, to])".into(),
            summary: "On a conveyor: wait until part #VisionItems.<item> has ridden to `from` along robot X or Y. #VisionItems.<item>.Missed becomes 1 when it is already past `to`: too late to pick.".into(),
            example: Some("waitForPart(\"P\", \"X\", -60, 40)\nIF #VisionItems.P.Missed == 0\n  SYNC #VisionItems.P.Belt AT #VisionItems.P.Time\n  G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]\nENDIF".into()),
            profile: None,
        },
    ]
}

fn text(value: Option<&VarValue>) -> Option<String> {
    match value? {
        VarValue::Text(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        VarValue::Number(n) => Some(format!("{n}")),
        _ => None,
    }
}

fn number(v: f64) -> VarValue {
    // Three decimals: a micrometre is beyond any camera, and the numbers stay readable.
    VarValue::Number((v * 1000.0).round() / 1000.0)
}

/// A belt velocity as a program uses it: `SYNC #…Belt`.
fn belt_value(velocity: [f64; 2]) -> VarValue {
    VarValue::Point3(Point3 {
        x: velocity[0],
        y: velocity[1],
        z: 0.0,
    })
}

/// A device-clock moment, to the tenth of a millisecond.
fn moment(seconds: f64) -> VarValue {
    VarValue::Number((seconds * 1e4).round() / 1e4)
}

fn number_of(value: Option<&VarValue>) -> Option<f64> {
    match value? {
        VarValue::Number(n) if n.is_finite() => Some(*n),
        VarValue::Text(s) => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

/// Where a part given before may be by `now`, and how near a new sighting must be to be it.
fn same_part(seen: &Seen, found: &FoundPart, velocity: [f64; 2], now: f64) -> Option<f64> {
    if seen.part != found.part {
        return None;
    }
    let (x, y) = (found.x?, found.y?);
    let ride = now - seen.at;
    let distance = (seen.x + velocity[0] * ride - x).hypot(seen.y + velocity[1] * ride - y);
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
    velocity: [f64; 2],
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
            .filter_map(|(i, seen)| same_part(seen, &part, velocity, now).map(|d| (i, d)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((i, _)) => {
                matched[i] = true;
                known += 1;
                let seen = &mut memory[i];
                (seen.x, seen.y) = (part.x.unwrap_or(seen.x), part.y.unwrap_or(seen.y));
                (seen.at, seen.misses) = (now, 0);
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
            misses: 0,
        })
    }));
    (fresh, known)
}

fn row(part: &FoundPart) -> VarValue {
    let mut map = BTreeMap::new();
    map.insert("Type".to_string(), VarValue::Number(part.part as f64));
    map.insert("Label".to_string(), VarValue::Text(part.name.clone()));
    map.insert("X".to_string(), number(part.x.unwrap_or(0.0)));
    map.insert("Y".to_string(), number(part.y.unwrap_or(0.0)));
    map.insert("W".to_string(), number(part.width_mm.unwrap_or(0.0)));
    map.insert("L".to_string(), number(part.length_mm.unwrap_or(0.0)));
    map.insert("U".to_string(), number(part.u));
    map.insert("V".to_string(), number(part.v));
    let known = part.angle_robot.is_some();
    map.insert(
        "AngleKnown".to_string(),
        VarValue::Number(known as u8 as f64),
    );
    map.insert("A".to_string(), number(part.angle_robot.unwrap_or(0.0)));
    map.insert("Ignored".to_string(), VarValue::Number(0.0));
    VarValue::Map(map)
}

impl VisionExtension {
    /// Replace a whole variable tree (fields stored one by one earlier must not show through).
    fn put(&self, name: &str, value: VarValue) -> Result<()> {
        for stale in self.vars.list(Some(&format!("{name}."))) {
            self.vars.remove(&stale.name);
        }
        self.vars.set(name, value, false)
    }

    async fn detect(&self, args: &[VarValue]) -> Result<VarValue> {
        let job = text(args.first()).ok_or_else(|| {
            Error::invalid("detect needs the name of a vision job: detect(\"Job\", \"Parts\")")
        })?;
        let asked_list = text(args.get(1));
        let (vision, tool) = (self.vision.clone(), sim_tool(&self.devices));
        let job_name = job.clone();
        let result = blocking(move || {
            let found = vision.job(&job_name)?;
            let practice = found
                .camera
                .as_deref()
                .is_some_and(|c| is_practice_camera(c) || c.starts_with("file:"));
            vision
                .detect_stamped(&job_name, tool)
                .map(|(d, at)| (d, at, practice, found))
        })
        .await;
        let list = asked_list
            .clone()
            .or_else(|| result.as_ref().ok().map(|(d, ..)| d.list.clone()))
            .or_else(|| self.vision.job(&job).ok().map(|j| j.output.list))
            .unwrap_or_else(|| "Parts".to_string());
        let name = format!("VisionLists.{list}");
        let mut map = BTreeMap::new();
        match result {
            Ok((mut detection, at, practice, found)) => {
                let time = self.devices.clock_at(at);
                map.insert("Time".to_string(), moment(time));
                if let Some(belt) = found.belt {
                    let key = format!("{}\u{1f}{}", found.id, list.to_ascii_lowercase());
                    let mut seen = self.seen.lock();
                    let memory = seen.entry(key).or_default();
                    let parts = std::mem::take(&mut detection.parts);
                    let (mut fresh, known) = only_new(memory, parts, belt.velocity, time);
                    if let Some(max) = found.output.max_parts {
                        fresh.truncate(max as usize);
                    }
                    detection.parts = fresh;
                    map.insert("Belt".to_string(), belt_value(belt.velocity));
                    map.insert("Known".to_string(), VarValue::Number(known as f64));
                }
                map.insert("Status".to_string(), VarValue::Text("OK".into()));
                map.insert(
                    "Count".to_string(),
                    VarValue::Number(detection.parts.len() as f64),
                );
                let frame = VarValue::Number(detection.frame_id as f64);
                map.insert("FrameId".to_string(), frame.clone());
                map.insert("Frame".to_string(), frame);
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
                for (index, part) in detection.parts.iter().enumerate() {
                    let VarValue::Map(mut fields) = row(part) else {
                        unreachable!("a row is a map")
                    };
                    fields.insert("Time".to_string(), moment(time));
                    if let Some(belt) = found.belt {
                        fields.insert("Belt".to_string(), belt_value(belt.velocity));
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

    fn read_detection(&self, args: &[VarValue]) -> Result<VarValue> {
        let usage =
            "readDetection needs a list, a number and a name: readDetection(\"Parts\", #i, \"P\")";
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
                map
            }
            _ => BTreeMap::from([("Found".to_string(), VarValue::Number(0.0))]),
        };
        map.insert("Index".to_string(), VarValue::Number(index as f64));
        self.put(&format!("VisionItems.{item}"), VarValue::Map(map))?;
        Ok(VarValue::Null)
    }

    /// `waitForPart("P", "X", from[, to])`: wait until the part has ridden to `from`.
    async fn wait_for_part(&self, args: &[VarValue]) -> Result<VarValue> {
        let usage = "waitForPart needs a part, an axis and where to wait for it: waitForPart(\"P\", \"X\", -60, 40)";
        let item = text(args.first()).ok_or_else(|| Error::invalid(usage))?;
        let axis = match text(args.get(1)).map(|a| a.to_ascii_uppercase()).as_deref() {
            Some("X") => 0,
            Some("Y") => 1,
            _ => return Err(Error::invalid(usage)),
        };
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
        let (Some(time), Some(VarValue::Point3(belt))) =
            (number_of(fields.get("Time")), fields.get("Belt"))
        else {
            return Err(Error::invalid(format!(
                "#{name} is not on a conveyor: its vision job has no belt speed"
            )));
        };
        let speed = if axis == 0 { belt.x } else { belt.y };
        let start = number_of(fields.get(if axis == 0 { "X" } else { "Y" })).unwrap_or(0.0);
        if speed.abs() < 1e-9 {
            return Err(Error::invalid(format!(
                "the belt of #{name} does not move along {}",
                if axis == 0 { "X" } else { "Y" }
            )));
        }
        let at = |now: f64| start + speed * (now - time);
        // Seconds until it gets to `from` (negative: it is past it).
        let wait = (from - at(self.devices.clock_s())) / speed;
        if wait > LONGEST_WAIT_S {
            return Err(Error::invalid(format!(
                "#{name} would take {wait:.0} s to reach {from}: is the belt speed right?"
            )));
        }
        if wait > 0.0 {
            tokio::time::sleep(Duration::from_secs_f64(wait)).await;
        }
        let now = at(self.devices.clock_s());
        let missed = to.is_some_and(|to| (now - to) * speed.signum() > 0.0);
        fields.insert("Missed".to_string(), VarValue::Number(missed as u8 as f64));
        self.put(&name, VarValue::Map(fields))?;
        Ok(VarValue::Null)
    }
}

#[async_trait]
impl ScriptExtension for VisionExtension {
    fn names(&self) -> Vec<String> {
        NAMES.iter().map(|n| n.to_string()).collect()
    }

    async fn call(&self, _program: &str, name: &str, args: &[VarValue]) -> Result<VarValue> {
        match name.to_ascii_lowercase().as_str() {
            "detect" => self.detect(args).await,
            "readdetection" => self.read_detection(args),
            "waitforpart" => self.wait_for_part(args).await,
            other => Err(Error::unsupported(format!(
                "{other} is not a vision command"
            ))),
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
        let belt = [30.0, 0.0];
        let mut memory = Vec::new();
        let (fresh, known) = only_new(&mut memory, vec![part(1, -50.0, 0.0)], belt, 10.0);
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
            11.0,
        );
        assert_eq!(known, 1);
        let xs: Vec<f64> = fresh.iter().map(|f| f.x.unwrap()).collect();
        assert_eq!(xs, [-80.0, -20.0]);
        // Hidden for a few pictures, it is still known; after that it is forgotten.
        for t in [12.0, 13.0, 14.0] {
            assert!(only_new(&mut memory, Vec::new(), belt, t).0.is_empty());
        }
        assert_eq!(memory.len(), 3);
        only_new(&mut memory, Vec::new(), belt, 15.0);
        assert!(memory.is_empty());
    }
}
