//! The practice world played with the simulated robots.
//!
//! While a simulated robot is connected, its simulator is read every few milliseconds:
//! where its tool truly is and whether its vacuum is on. When the vacuum comes on, the
//! practice world (in `deltax-vision`) takes the part under the tool, if there is one; when
//! it goes off, the part lies where the tool is. A robot stands in the practice hall where
//! its `DeviceOptions::sim_place` says, whatever its calibrations make the app believe, so a
//! calibration that is off shows as misses. The counts are the variables `#Practice.Taken`,
//! `#Practice.Missed` and `#Practice.PutDown`, and `#Practice.Offset` the tool's mean distance
//! from the centre of the parts taken (mm): a calibration a few millimetres off still takes
//! the parts, and shows there. Each run of the production journal keeps what it saw.

use crate::Engine;
use deltax_contract::*;
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

/// How often the simulators are read: well within the dwell a program waits after switching
/// a vacuum on (a real cup needs it too), and light enough for a cell of several simulators.
const TICK: Duration = Duration::from_millis(20);

/// What was last seen of one simulated robot's tool.
#[derive(Clone, Copy)]
struct Tool {
    on: bool,
    /// Its W turn when the tool came on (a part turns with the tool).
    w_taken: f64,
}

/// Whether a simulated robot's vacuum is on, from its simulator's state: the tool output of
/// a Delta X 2 or 3, the first output of a Delta X S (its vacuum). The dry run asks it too.
pub(crate) fn vacuum_on(snapshot: &serde_json::Value) -> bool {
    let outputs = &snapshot["outputs"];
    if let Some(on) = outputs["tool"].as_bool() {
        return on;
    }
    outputs["digital"][0].as_bool().unwrap_or(false)
}

/// Read the simulators for as long as the engine lives; idle while no simulated robot is
/// connected (so a paused test clock jumps as before).
pub(crate) fn watch(engine: &Arc<Engine>) {
    let weak: Weak<Engine> = Arc::downgrade(engine);
    let mut events = engine.bus.subscribe();
    tokio::spawn(async move {
        let mut tools: HashMap<String, Tool> = HashMap::new();
        let mut counts = None;
        loop {
            let busy = {
                let Some(engine) = weak.upgrade() else { return };
                engine.practice_tick(&mut tools, &mut counts)
            };
            if busy {
                tokio::time::sleep(TICK).await;
            } else {
                // Nothing simulated to read: wait until something changes.
                match events.recv().await {
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                }
            }
        }
    });
}

/// How often the practice belt sensors are looked at: a carton at 120 mm/s runs 0.24 mm
/// meanwhile, well under what a PLC read every 20 ms adds anyway.
const SENSOR_TICK: Duration = Duration::from_millis(2);

/// Play the practice belt sensors for as long as the engine lives: each light barrier set
/// on a simulated device's input goes dark while a practice carton passes it, from the
/// belt's own travel (a stopped belt stops the cartons). Idle while there is none.
pub(crate) fn watch_sensors(engine: &Arc<Engine>) {
    let weak: Weak<Engine> = Arc::downgrade(engine);
    let mut events = engine.bus.subscribe();
    tokio::spawn(async move {
        let mut levels: HashMap<(String, String), f64> = HashMap::new();
        loop {
            let busy = {
                let Some(engine) = weak.upgrade() else { return };
                engine.practice_sensor_tick(&mut levels)
            };
            if busy {
                tokio::time::sleep(SENSOR_TICK).await;
            } else {
                match events.recv().await {
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                }
            }
        }
    });
}

impl Engine {
    /// Set each practice belt sensor's input to what the belt shows it now; answers
    /// whether there was one.
    fn practice_sensor_tick(&self, levels: &mut HashMap<(String, String), f64>) -> bool {
        let plays = self.scripts.practice_sensors();
        if plays.is_empty() {
            levels.clear();
            return false;
        }
        for (device, input, level) in plays {
            let key = (device, input);
            if levels.get(&key) == Some(&level) {
                continue;
            }
            if self
                .devices
                .simulated_set_input(&key.0, &key.1, level)
                .is_ok()
            {
                levels.insert(key, level);
            }
        }
        true
    }

    /// Read every connected simulated robot once; answers whether there was one.
    fn practice_tick(
        &self,
        tools: &mut HashMap<String, Tool>,
        counts: &mut Option<deltax_vision::world::WorldCounts>,
    ) -> bool {
        let mut seen: Vec<[f64; 2]> = Vec::new();
        let mut present: Vec<String> = Vec::new();
        for device in self.devices.devices() {
            let simulated = matches!(device.config.link, LinkConfig::Simulated { .. });
            if !simulated
                || device.config.kind != DeviceKind::Robot
                || device.connection != ConnectionState::Connected
            {
                continue;
            }
            let Some(snapshot) = self.devices.simulated_snapshot(&device.config.id) else {
                continue;
            };
            let p = &snapshot["position"];
            let (Some(x), Some(y), Some(z)) = (p["x"].as_f64(), p["y"].as_f64(), p["z"].as_f64())
            else {
                continue;
            };
            let w = p["w"].as_f64().unwrap_or(0.0);
            let place = device.config.options.sim_place.unwrap_or_default();
            let hall = place.to_hall([x, y]);
            seen.push(hall);
            let id = device.config.id.clone();
            present.push(id.clone());
            let on = vacuum_on(&snapshot);
            match tools.get(&id).copied() {
                // First seen: as it is, nothing switched.
                None => {
                    tools.insert(id, Tool { on, w_taken: w });
                }
                Some(was) if on && !was.on => {
                    self.vision.practice_grab(
                        &id,
                        [hall[0], hall[1], z],
                        device.config.options.table_z,
                    );
                    tools.insert(id, Tool { on, w_taken: w });
                }
                Some(was) if !on && was.on => {
                    self.vision.practice_release(&id, hall, w - was.w_taken);
                    tools.insert(
                        id,
                        Tool {
                            on,
                            w_taken: was.w_taken,
                        },
                    );
                }
                Some(_) => {}
            }
        }
        // A robot gone (removed, disconnected) starts afresh when it comes back.
        tools.retain(|id, _| present.contains(id));
        let busy = !present.is_empty();
        self.vision.set_practice_tools(busy.then_some(seen));
        let now = self.vision.practice_counts();
        // Switching projects clears transient variables even if the new world
        // has exactly the same counts. Publish a baseline before the first grip.
        let missing = busy && self.project.get("Practice.Taken").is_none();
        if missing || (*counts != Some(now) && (busy || counts.is_some())) {
            *counts = Some(now);
            for (name, value) in [
                ("Practice.Taken", now.taken as f64),
                ("Practice.Missed", now.missed as f64),
                ("Practice.PutDown", now.put_down as f64),
                (
                    "Practice.Offset",
                    (now.mean_offset_mm().unwrap_or(0.0) * 100.0).round() / 100.0,
                ),
            ] {
                let _ = self.project.set(name, VarValue::Number(value), false);
            }
        }
        // The journal counts a run's practice only while a simulated robot plays in it.
        self.production
            .practice_changed(now_ms(), busy.then_some(now));
        busy
    }

    /// What the practice world counted, its latest tool switches (each in the coordinates
    /// of the robot whose tool it was) and what each simulated robot holds.
    pub fn practice_world(&self) -> PracticeWorld {
        let (counts, events, holding) = self.vision.practice_world();
        let devices = self.devices.devices();
        let places: HashMap<String, SimPlace> = devices
            .iter()
            .map(|d| {
                (
                    d.config.id.clone(),
                    d.config.options.sim_place.unwrap_or_default(),
                )
            })
            .collect();
        let robots = if self.vision.practice_hall_open() {
            devices
                .iter()
                .filter(|d| {
                    matches!(d.config.link, LinkConfig::Simulated { .. })
                        && d.config.kind == DeviceKind::Robot
                        && d.connection == ConnectionState::Connected
                })
                .map(|d| d.config.id.clone())
                .collect()
        } else {
            Vec::new()
        };
        let own = |robot: &str, x: f64, y: f64| {
            places
                .get(robot)
                .map_or([x, y], |place| place.from_hall([x, y]))
        };
        let feeder = match robots.as_slice() {
            [id] => self.vision.feeder_bars(places[id]),
            _ => Vec::new(),
        };
        PracticeWorld {
            feeder,
            taken: counts.taken,
            missed: counts.missed,
            put_down: counts.put_down,
            events: events
                .into_iter()
                .map(|e| {
                    let [x, y] = own(&e.robot, e.x, e.y);
                    PracticeEvent {
                        robot: e.robot,
                        kind: match e.kind {
                            deltax_vision::world::WorldEventKind::Taken => PracticeEventKind::Taken,
                            deltax_vision::world::WorldEventKind::Missed => {
                                PracticeEventKind::Missed
                            }
                            deltax_vision::world::WorldEventKind::PutDown => {
                                PracticeEventKind::PutDown
                            }
                        },
                        x,
                        y,
                        at_ms: e.at_ms,
                        part: e.part,
                        off_mm: e.off_mm,
                        too_high: e.too_high,
                    }
                })
                .collect(),
            holding: holding
                .into_iter()
                .map(|(robot, item)| PracticeHeld {
                    robot,
                    part: item.kind.to_string(),
                    color: item.color,
                })
                .collect(),
            robots,
        }
    }

    /// Lay the practice parts out again and count from zero.
    pub fn practice_world_reset(&self, origin: CommandOrigin) -> Result<PracticeWorld> {
        self.ensure_control_allowed(&origin)?;
        self.vision.reset_practice_world();
        Ok(self.practice_world())
    }
}
