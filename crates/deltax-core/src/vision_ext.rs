//! Vision in programs: `detect` and `readDetection`, with the variables the legacy app's
//! programs read.
//!
//! ```text
//! detect("Job", "Parts")              takes a picture with vision job "Job" and fills
//!                                      #VisionLists.Parts.Count, .Status, .FrameId …
//!                                      #VisionLists.Parts.0.X  .Y  .A  .Type  .Label …
//! readDetection("Parts", #i, "P")     copies row #i to #VisionItems.P (.Found = 1 or 0)
//! ```
//!
//! The values live for the session only. A picture that cannot be taken, or a camera that
//! is not calibrated, empties the list and stops the program: a robot must never move to
//! the positions of an older picture.

use async_trait::async_trait;
use deltax_contract::*;
use deltax_device::DeviceManager;
use deltax_vision::{VisionService, SIM_CAMERA};
use std::collections::BTreeMap;
use std::sync::Arc;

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
}

/// Names programs call, lower-case.
pub(crate) const NAMES: [&str; 2] = ["detect", "readdetection"];

pub(crate) fn reference() -> Vec<ReferenceItem> {
    vec![
        ReferenceItem {
            name: "detect".into(),
            category: ReferenceCategory::Primitive,
            signature: "detect(\"job\", \"list\")".into(),
            summary: "Take a picture with a vision job and store the parts found, in robot coordinates, as #VisionLists.<list>: .Count, then .0.X, .0.Y, .0.A (angle), .0.Type, .0.Label … for each part in pick order. Without \"list\" the job's own list name is used.".into(),
            example: Some("detect(\"Practice\", \"Parts\")\n#n = #VisionLists.Parts.Count".into()),
            profile: None,
        },
        ReferenceItem {
            name: "readDetection".into(),
            category: ReferenceCategory::Primitive,
            signature: "readDetection(\"list\", index, \"item\")".into(),
            summary: "Copy part number index (from 0) of a detect list to #VisionItems.<item>: .Found is 1 when there is such a part, then .X, .Y, .A, .W, .L, .Type, .Label.".into(),
            example: Some("readDetection(\"Parts\", #i, \"P\")\nG01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]".into()),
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
                .is_some_and(|c| c == SIM_CAMERA || c.starts_with("file:"));
            vision.detect(&job_name, tool).map(|d| (d, practice))
        })
        .await;
        let list = asked_list
            .clone()
            .or_else(|| result.as_ref().ok().map(|(d, _)| d.list.clone()))
            .or_else(|| self.vision.job(&job).ok().map(|j| j.output.list))
            .unwrap_or_else(|| "Parts".to_string());
        let name = format!("VisionLists.{list}");
        let mut map = BTreeMap::new();
        match result {
            Ok((detection, practice)) => {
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
                    map.insert(index.to_string(), row(part));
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
            other => Err(Error::unsupported(format!(
                "{other} is not a vision command"
            ))),
        }
    }
}
