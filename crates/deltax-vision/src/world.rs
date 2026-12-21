//! The practice world: where every practice part truly is, in the practice hall, and what
//! the simulated robots did to them.
//!
//! The practice cameras used to draw the same parts whatever a robot did: a part taken stayed
//! on the picture, and nothing said that a tool switched on beside a part took nothing. Here
//! a simulated tool takes a part only when it is really on it (its point inside the part, low
//! enough when the robot's table height is known); a part let go lies where the tool was, and
//! rides on when it lies on the practice belt. The practice table and the practice belt are
//! grounds in the hall, each under its camera, placed where the camera truly hangs
//! (`CameraSettings::sim_place`); robots stand where `DeviceOptions::sim_place` puts them.
//! What the app believes comes from calibrations: a calibration that is off now shows as
//! misses.
//!
//! The world is plain state; the engine reads the simulators and calls [`World::grab`] and
//! [`World::release`] when a tool switches, the vision service draws [`World::items_on`].

use crate::belt;
use crate::scene::{Scene, SceneItem, Shape};
use deltax_contract::SimPlace;
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};

/// How thick the practice parts are, mm: their top is this far above the table.
pub const PART_HEIGHT: f64 = 3.0;
/// How far above a part's top the tool may be and still take it, mm (a vacuum cup's give).
pub const REACH_ABOVE: f64 = 3.0;
/// The most parts lying where a robot put them; the oldest go first.
const MAX_PLACED: usize = 500;
/// The most events kept for the 3D view and the report.
const MAX_EVENTS: usize = 100;

/// The practice grounds in the hall now: the table and the belt, each where its camera
/// hangs; `None` when no job looks with that camera.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grounds {
    pub table: Option<SimPlace>,
    /// The belt's place and how far it has run now, mm.
    pub belt: Option<(SimPlace, f64)>,
}

/// What happened to a tool.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WorldEventKind {
    /// The tool switched on over a part and took it.
    Taken,
    /// The tool switched on and nothing was under it (or it was too high).
    Missed,
    /// The tool let go of the part it held.
    PutDown,
}

/// A tool switching, in the hall.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorldEvent {
    /// The robot's device id.
    pub robot: String,
    pub kind: WorldEventKind,
    /// Where the tool was, hall mm.
    pub x: f64,
    pub y: f64,
    /// When, ms since the Unix epoch.
    pub at_ms: u64,
    /// The part's kind ("Red disc"), when one was taken or put down.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// Taken: how far the tool was from the part's centre, mm. Missed: how far from the
    /// nearest part, when there was one, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off_mm: Option<f64>,
    /// Missed: the tool was over a part but too high above it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub too_high: bool,
}

/// How many parts were taken, missed and put down since the world was laid out.
#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorldCounts {
    pub taken: u64,
    pub missed: u64,
    pub put_down: u64,
    /// How far the tool was from the centre of each part taken, added up, in µm: a
    /// calibration a few millimetres off still takes the parts, and shows here.
    pub offset_um: u64,
}

impl WorldCounts {
    /// The tool's mean distance from the centre of the parts taken, mm; `None`: none taken.
    pub fn mean_offset_mm(&self) -> Option<f64> {
        (self.taken > 0).then(|| self.offset_um as f64 / 1000.0 / self.taken as f64)
    }

    /// What was counted from `earlier` to now. Counts lower than then mean the world was laid
    /// out again in between: everything is counted from that moment.
    pub fn since(&self, earlier: &WorldCounts) -> WorldCounts {
        let restarted = self.taken < earlier.taken
            || self.missed < earlier.missed
            || self.put_down < earlier.put_down
            || self.offset_um < earlier.offset_um;
        if restarted {
            return *self;
        }
        WorldCounts {
            taken: self.taken - earlier.taken,
            missed: self.missed - earlier.missed,
            put_down: self.put_down - earlier.put_down,
            offset_um: self.offset_um - earlier.offset_um,
        }
    }
}

/// Where a part came from, to know which one to take off its ground.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Table(usize),
    Belt(u64),
    Placed(usize),
}

/// A part lying where a robot put it, hall coordinates and turn.
#[derive(Clone, Debug)]
struct Placed {
    item: SceneItem,
    /// On the belt: how far the belt had run when it was put down (it rides from there).
    rides_from: Option<f64>,
}

#[derive(Default)]
pub struct World {
    table_taken: HashSet<usize>,
    /// Settled pose of each component in a virtual feeder batch.
    feeder: Option<Vec<SceneItem>>,
    mirrored: bool,
    belt_taken: HashSet<u64>,
    /// What each robot holds, its turn in the hall.
    held: HashMap<String, SceneItem>,
    placed: Vec<Placed>,
    events: VecDeque<WorldEvent>,
    counts: WorldCounts,
    /// What the belt carries.
    recipe: std::sync::Arc<belt::Recipe>,
}

impl World {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lay the practice parts out again: every part back on its ground, nothing held, the
    /// counts at zero.
    pub fn reset(&mut self) {
        let recipe = self.recipe.clone();
        *self = Self {
            recipe,
            ..Self::default()
        };
    }

    /// Replace the practice table, optionally retaining placed parts. Alternate two
    /// settled layouts so a stale picture cannot work on the next batch.
    /// Keep cumulative pick counts for the production journal.
    pub fn feed(&mut self, parts: &[SceneItem], keep_tray: bool) -> bool {
        if !self.held.is_empty() {
            return false;
        }
        let sign = if self.mirrored { -1.0 } else { 1.0 };
        let poses = [(-56.0, 20.0, 25.0), (0.0, -10.0, -40.0), (54.0, 14.0, 80.0)];
        let batch: Vec<_> = parts
            .iter()
            .filter(|p| p.kind == "Blue bar")
            .zip(poses)
            .map(|(item, (x, y, angle))| SceneItem {
                x: sign * x,
                y,
                angle: sign * angle,
                ..*item
            })
            .collect();
        if batch.len() != poses.len() {
            return false;
        }
        self.mirrored = !self.mirrored;
        self.feeder = Some(batch);
        self.table_taken.clear();
        if !keep_tray {
            self.placed.clear();
        }
        true
    }

    pub(crate) fn feeding(&self) -> bool {
        self.feeder.is_some()
    }

    /// The belt carries other parts from now on: laid out anew.
    pub fn set_recipe(&mut self, recipe: std::sync::Arc<belt::Recipe>) {
        *self = Self {
            recipe,
            ..Self::default()
        };
    }

    /// What the belt carries.
    pub fn recipe(&self) -> &belt::Recipe {
        &self.recipe
    }

    /// What the belt carries, to keep.
    pub fn recipe_arc(&self) -> std::sync::Arc<belt::Recipe> {
        self.recipe.clone()
    }

    pub fn counts(&self) -> WorldCounts {
        self.counts
    }

    /// The latest tool switches, oldest first.
    pub fn events(&self) -> Vec<WorldEvent> {
        self.events.iter().cloned().collect()
    }

    /// What `robot` holds now (its kind), if anything.
    pub fn held_by(&self, robot: &str) -> Option<&SceneItem> {
        self.held.get(robot)
    }

    /// Every robot holding a part, with the part.
    pub fn holding(&self) -> Vec<(String, SceneItem)> {
        let mut all: Vec<_> = self
            .held
            .iter()
            .map(|(r, item)| (r.clone(), *item))
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    /// The tool of `robot` switched on at `tool` (hall X, Y and the robot's own Z): it takes
    /// the part under it, if there is one and it is low enough. `surface_z` is the table
    /// under the robot in its Z (`None`: heights are not checked). `table` holds the practice
    /// table's parts, in its camera's coordinates.
    pub fn grab(
        &mut self,
        robot: &str,
        tool: [f64; 3],
        surface_z: Option<f64>,
        table: &[SceneItem],
        grounds: &Grounds,
        at_ms: u64,
    ) -> WorldEventKind {
        if self.held.contains_key(robot) {
            // Already holding: switching on again takes nothing more.
            return WorldEventKind::Taken;
        }
        let parts = self.parts_in_hall(table, grounds);
        // The part under the tool, how far the tool is from its middle and how high its top
        // is there.
        let mut under: Option<(Source, SceneItem, f64, f64)> = None;
        let mut nearest: Option<f64> = None;
        for (source, item) in parts {
            let (dx, dy) = (tool[0] - item.x, tool[1] - item.y);
            let off = dx.hypot(dy);
            nearest = Some(nearest.map_or(off, |n: f64| n.min(off)));
            let (s, c) = item.angle.to_radians().sin_cos();
            let (along, across) = (dx * c + dy * s, -dx * s + dy * c);
            let inside = item.shape.depth(along, across).is_some();
            if inside && under.as_ref().is_none_or(|(_, _, best, _)| off < *best) {
                let top = match item.shape {
                    Shape::Model(n) => crate::model::get(n)
                        .and_then(|m| m.height_at(along, across))
                        .unwrap_or(PART_HEIGHT),
                    _ => PART_HEIGHT,
                };
                under = Some((source, item, off, top));
            }
        }
        let top = under.as_ref().map_or(PART_HEIGHT, |u| u.3);
        let high = surface_z.is_some_and(|z| tool[2] > z + top + REACH_ABOVE);
        let event = |kind, part: Option<&SceneItem>, off: Option<f64>, too_high| WorldEvent {
            robot: robot.to_string(),
            kind,
            x: tool[0],
            y: tool[1],
            at_ms,
            part: part.map(|p| p.kind.to_string()),
            off_mm: off,
            too_high,
        };
        match under {
            Some((source, item, off, _)) if !high => {
                match source {
                    Source::Table(i) => {
                        self.table_taken.insert(i);
                    }
                    Source::Belt(index) => {
                        self.belt_taken.insert(index);
                    }
                    Source::Placed(i) => {
                        self.placed.remove(i);
                    }
                }
                self.held.insert(robot.to_string(), item);
                self.counts.taken += 1;
                self.counts.offset_um += (off * 1000.0).round() as u64;
                self.push(event(WorldEventKind::Taken, Some(&item), Some(off), false));
                WorldEventKind::Taken
            }
            Some((_, item, _, _)) => {
                self.counts.missed += 1;
                self.push(event(WorldEventKind::Missed, Some(&item), None, true));
                WorldEventKind::Missed
            }
            None => {
                self.counts.missed += 1;
                self.push(event(WorldEventKind::Missed, None, nearest, false));
                WorldEventKind::Missed
            }
        }
    }

    /// The tool of `robot` switched off at `tool` (hall X, Y): the part it held lies there,
    /// turned `turned` degrees more than when it was taken. On the belt it rides on.
    pub fn release(
        &mut self,
        robot: &str,
        tool: [f64; 2],
        turned: f64,
        grounds: &Grounds,
        at_ms: u64,
    ) {
        let Some(mut item) = self.held.remove(robot) else {
            return;
        };
        item.x = tool[0];
        item.y = tool[1];
        item.angle += turned;
        let rides_from = grounds.belt.and_then(|(place, run)| {
            let [_, across] = place.from_hall(tool);
            (belt::EDGES_Y[0]..=belt::EDGES_Y[1])
                .contains(&across)
                .then_some(run)
        });
        self.placed.push(Placed { item, rides_from });
        if self.placed.len() > MAX_PLACED {
            self.placed.remove(0);
        }
        self.counts.put_down += 1;
        self.push(WorldEvent {
            robot: robot.to_string(),
            kind: WorldEventKind::PutDown,
            x: tool[0],
            y: tool[1],
            at_ms,
            part: Some(item.kind.to_string()),
            off_mm: None,
            too_high: false,
        });
    }

    /// The parts lying on the table's or the belt's camera picture now, in that camera's
    /// own coordinates: what is still where it was laid out, and what robots put down.
    pub fn items_on(
        &self,
        belt_camera: bool,
        table: &[SceneItem],
        grounds: &Grounds,
    ) -> Vec<SceneItem> {
        let place = if belt_camera {
            grounds.belt.map(|(p, _)| p)
        } else {
            grounds.table
        };
        let Some(place) = place else {
            return Vec::new();
        };
        let mut items: Vec<SceneItem> = if belt_camera {
            let run = grounds.belt.map_or(0.0, |(_, run)| run);
            belt::parts_after(&self.recipe, run)
                .into_iter()
                .filter(|p| !self.belt_taken.contains(&p.index))
                .map(|p| p.item)
                .collect()
        } else {
            self.feeder
                .as_deref()
                .unwrap_or(table)
                .iter()
                .enumerate()
                .filter(|(i, _)| !self.table_taken.contains(i))
                .map(|(_, item)| *item)
                .collect()
        };
        for placed in &self.placed {
            let hall = self.placed_now(placed, grounds);
            let [x, y] = place.from_hall([hall.x, hall.y]);
            items.push(SceneItem {
                x,
                y,
                angle: hall.angle - place.turn,
                ..hall
            });
        }
        items
    }

    /// Every part that can be taken now, in the hall.
    fn parts_in_hall(&self, table: &[SceneItem], grounds: &Grounds) -> Vec<(Source, SceneItem)> {
        let to_hall = |place: &SimPlace, item: &SceneItem| {
            let [x, y] = place.to_hall([item.x, item.y]);
            SceneItem {
                x,
                y,
                angle: item.angle + place.turn,
                ..*item
            }
        };
        let mut parts = Vec::new();
        if let Some(place) = grounds.table {
            for (i, item) in self.feeder.as_deref().unwrap_or(table).iter().enumerate() {
                if !self.table_taken.contains(&i) {
                    parts.push((Source::Table(i), to_hall(&place, item)));
                }
            }
        }
        if let Some((place, run)) = grounds.belt {
            // The whole belt, not only what the camera sees: the robots stand downstream.
            for part in belt::parts_along(&self.recipe, run, belt::HALL_LENGTH) {
                if !self.belt_taken.contains(&part.index) {
                    parts.push((Source::Belt(part.index), to_hall(&place, &part.item)));
                }
            }
        }
        for (i, placed) in self.placed.iter().enumerate() {
            parts.push((Source::Placed(i), self.placed_now(placed, grounds)));
        }
        parts
    }

    /// Where a part put down is now, in the hall (carried on when it lies on the belt).
    fn placed_now(&self, placed: &Placed, grounds: &Grounds) -> SceneItem {
        let mut item = placed.item;
        if let (Some(from), Some((place, run))) = (placed.rides_from, grounds.belt) {
            let (s, c) = place.turn.to_radians().sin_cos();
            let ridden = run - from;
            item.x += c * ridden;
            item.y += s * ridden;
        }
        item
    }

    fn push(&mut self, event: WorldEvent) {
        self.events.push_back(event);
        while self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
    }
}

/// The parts of the practice table, for tests and the service.
pub fn practice_table() -> Vec<SceneItem> {
    Scene::new().items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_only() -> Grounds {
        Grounds {
            table: Some(SimPlace::default()),
            belt: None,
        }
    }

    #[test]
    fn a_tool_on_a_part_takes_it_and_a_tool_beside_it_takes_nothing() {
        let table = practice_table();
        let grounds = table_only();
        let mut world = World::new();
        let part = table[0];
        // 15 mm beside a 20 mm disc: nothing.
        let kind = world.grab(
            "r",
            [part.x + 15.0, part.y, -100.0],
            None,
            &table,
            &grounds,
            1,
        );
        assert_eq!(kind, WorldEventKind::Missed);
        assert_eq!(world.counts().missed, 1);
        assert!(world.held_by("r").is_none());
        // 4 mm off its centre: taken, and gone from the table's picture.
        let kind = world.grab(
            "r",
            [part.x + 4.0, part.y, -100.0],
            None,
            &table,
            &grounds,
            2,
        );
        assert_eq!(kind, WorldEventKind::Taken);
        assert_eq!(world.held_by("r").map(|p| p.kind), Some(part.kind));
        let shown = world.items_on(false, &table, &grounds);
        assert_eq!(shown.len(), table.len() - 1);
        assert!(!shown.iter().any(|p| p.x == part.x && p.y == part.y));
        // Let go elsewhere: it lies there.
        world.release("r", [0.0, -60.0], 0.0, &grounds, 3);
        let shown = world.items_on(false, &table, &grounds);
        assert_eq!(shown.len(), table.len());
        assert!(shown.iter().any(|p| p.x == 0.0 && p.y == -60.0));
        let counts = world.counts();
        assert_eq!(
            (counts.taken, counts.missed, counts.put_down),
            (1, 1, 1),
            "{counts:?}"
        );
    }

    #[test]
    fn a_tool_too_high_above_a_part_misses_it() {
        let table = practice_table();
        let grounds = table_only();
        let mut world = World::new();
        let part = table[0];
        // The table is at Z −400: the part's top at −397, the tool may be up to −394.
        let kind = world.grab(
            "r",
            [part.x, part.y, -390.0],
            Some(-400.0),
            &table,
            &grounds,
            1,
        );
        assert_eq!(kind, WorldEventKind::Missed);
        assert!(world.events()[0].too_high);
        let kind = world.grab(
            "r",
            [part.x, part.y, -395.0],
            Some(-400.0),
            &table,
            &grounds,
            2,
        );
        assert_eq!(kind, WorldEventKind::Taken);
    }

    #[test]
    fn the_hall_places_the_camera_and_the_robot() {
        // The table's camera hangs 450 mm along the hall's X: its parts are there.
        let table = practice_table();
        let place = SimPlace {
            x: -450.0,
            y: 0.0,
            turn: 0.0,
        };
        let grounds = Grounds {
            table: Some(place),
            belt: None,
        };
        let part = table[0];
        let mut world = World::new();
        assert_eq!(
            world.grab("r", [part.x, part.y, 0.0], None, &table, &grounds, 1),
            WorldEventKind::Missed
        );
        assert_eq!(
            world.grab(
                "r",
                [part.x - 450.0, part.y, 0.0],
                None,
                &table,
                &grounds,
                2
            ),
            WorldEventKind::Taken
        );
        // Turned a quarter: the camera's +X is the hall's +Y.
        let turned = Grounds {
            table: Some(SimPlace {
                x: 0.0,
                y: 0.0,
                turn: 90.0,
            }),
            belt: None,
        };
        let mut world = World::new();
        assert_eq!(
            world.grab("r", [-part.y, part.x, 0.0], None, &table, &turned, 1),
            WorldEventKind::Taken
        );
    }

    #[test]
    fn a_belt_part_taken_is_gone_and_one_put_on_the_belt_rides_on() {
        let table = practice_table();
        let run = 500.0;
        let grounds = |run| Grounds {
            table: None,
            belt: Some((SimPlace::default(), run)),
        };
        let mut world = World::new();
        let before = world.items_on(true, &table, &grounds(run));
        let part = before[0];
        assert_eq!(
            world.grab("r", [part.x, part.y, 0.0], None, &table, &grounds(run), 1),
            WorldEventKind::Taken
        );
        let after = world.items_on(true, &table, &grounds(run));
        assert_eq!(after.len(), before.len() - 1);
        // Put back on the belt, it rides 40 mm with 40 mm of belt.
        world.release("r", [0.0, 0.0], 0.0, &grounds(run), 2);
        let later = world.items_on(true, &table, &grounds(run + 40.0));
        assert!(
            later
                .iter()
                .any(|p| (p.x - 40.0).abs() < 1e-9 && p.y.abs() < 1e-9),
            "{later:?}"
        );
        // Off the belt (beside its edge), it lies still.
        let part = later[0];
        world.grab(
            "r",
            [part.x, part.y, 0.0],
            None,
            &table,
            &grounds(run + 40.0),
            3,
        );
        world.release("r", [0.0, 100.0], 0.0, &grounds(run + 40.0), 4);
        let still = world.items_on(true, &table, &grounds(run + 200.0));
        assert!(still.iter().any(|p| p.x == 0.0 && p.y == 100.0));
    }

    #[test]
    fn belt_parts_ride_past_the_camera_to_a_robot_downstream() {
        // The camera hangs 450 mm upstream of the hall's origin; a robot stands 1000 mm
        // downstream of it. A part the camera saw long ago is under that robot now.
        let table = practice_table();
        let place = SimPlace {
            x: -450.0,
            y: 0.0,
            turn: 0.0,
        };
        let run = 3000.0;
        let grounds = Grounds {
            table: None,
            belt: Some((place, run)),
        };
        let far = belt::parts_along(&belt::Recipe::default(), run, belt::HALL_LENGTH)
            .into_iter()
            .map(|p| place.to_hall([p.item.x, p.item.y]))
            .find(|[x, _]| (900.0..1100.0).contains(x))
            .expect("a part downstream");
        let mut world = World::new();
        assert_eq!(
            world.grab("r", [far[0], far[1], 0.0], None, &table, &grounds, 1),
            WorldEventKind::Taken
        );
    }

    #[test]
    fn counts_since_an_earlier_moment_start_over_when_laid_out_again() {
        let earlier = WorldCounts {
            taken: 3,
            missed: 1,
            put_down: 3,
            offset_um: 1_500,
        };
        let now = WorldCounts {
            taken: 5,
            missed: 1,
            put_down: 4,
            offset_um: 11_500,
        };
        let seen = now.since(&earlier);
        assert_eq!((seen.taken, seen.missed, seen.put_down), (2, 0, 1));
        assert_eq!(seen.mean_offset_mm(), Some(5.0));
        // Laid out again since: what is counted now is all from then.
        let fresh = WorldCounts {
            taken: 1,
            missed: 0,
            put_down: 1,
            offset_um: 4_000,
        };
        assert_eq!(fresh.since(&earlier), fresh);
        assert_eq!(WorldCounts::default().mean_offset_mm(), None);
    }
}
