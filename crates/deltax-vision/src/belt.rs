//! The practice belt: the practice camera over a conveyor that carries parts across the
//! picture, left to right, at a known speed. It lets a user learn picking from a moving
//! belt — and lets tests measure it — without a conveyor: where every part is at any
//! moment is known exactly.
//!
//! The belt is described by how far it has run (mm). By default it runs at
//! [`BELT_VELOCITY`] on tokio's clock (the one the devices plan on), counted from when the
//! belt started, so a test that pauses time sees the belt stop too; the service can instead
//! drive it from an encoder (a simulated conveyor), at whatever speed that one runs.

use crate::frame::Frame;
use crate::scene::{Scene, SceneItem, Shape, BLUE, GREEN, RED, WHITE};

/// Belt velocity in robot coordinates, mm/s.
pub const BELT_VELOCITY: [f64; 2] = [30.0, 0.0];
/// A new part comes every this many seconds at [`BELT_VELOCITY`].
pub const BELT_SPACING_S: f64 = 2.5;
/// Belt run between two parts, mm.
const SPACING_MM: f64 = BELT_SPACING_S * BELT_VELOCITY[0];
/// Where a part starts (robot X, mm): just left of the picture.
const START_X: f64 = -125.0;
/// Where it is gone (robot X, mm): past the right edge.
pub(crate) const END_X: f64 = 140.0;
/// The belt's dark edges (robot Y, mm).
pub(crate) const EDGES_Y: [f64; 2] = [-62.0, 62.0];
const EDGE: [u8; 3] = [40, 42, 46];

/// The parts, in the order they come, again and again: kind, shape, Y, direction.
const SEQUENCE: [(&str, Shape, f64, f64, [u8; 3]); 8] = [
    ("Red disc", Shape::Disc(20.0), -30.0, 0.0, RED),
    ("Blue bar", Shape::Bar(32.0, 12.0), 25.0, 30.0, BLUE),
    ("Green disc", Shape::Disc(14.0), -5.0, 0.0, GREEN),
    ("White block", Shape::Bar(18.0, 18.0), 40.0, 15.0, WHITE),
    ("Red disc", Shape::Disc(20.0), 10.0, 0.0, RED),
    ("Blue bar", Shape::Bar(32.0, 12.0), -40.0, -50.0, BLUE),
    ("Green disc", Shape::Disc(14.0), 35.0, 0.0, GREEN),
    ("White block", Shape::Bar(18.0, 18.0), -20.0, 0.0, WHITE),
];

/// What the belt carries: its parts in the order they come, again and again, and how far
/// apart. The parts built into the app ([`Recipe::default`]) or the project's own
/// (stage 33).
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub parts: Vec<RecipePart>,
    /// Belt run between two parts, mm.
    pub spacing: f64,
    /// How fast the belt runs without an encoder, mm/s.
    pub speed: f64,
}

/// One part of a [`Recipe`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecipePart {
    pub kind: &'static str,
    pub shape: Shape,
    pub color: [u8; 3],
    /// Where across the belt it lies (robot Y, mm); `None`: anywhere it fits, by its number.
    pub y: Option<f64>,
    /// Which way it lies, degrees; `None`: turned at random, by its number.
    pub angle: Option<f64>,
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            parts: SEQUENCE
                .iter()
                .map(|&(kind, shape, y, angle, color)| RecipePart {
                    kind,
                    shape,
                    color,
                    y: Some(y),
                    angle: Some(angle),
                })
                .collect(),
            spacing: SPACING_MM,
            speed: BELT_VELOCITY[0],
        }
    }
}

/// A number from 0 to 1 for part `index` and a purpose `salt`: the same every time.
fn chance(index: u64, salt: u64) -> f64 {
    let mut n = index
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(salt.wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
    n ^= n >> 31;
    n = n.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    n ^= n >> 29;
    (n >> 11) as f64 / (1u64 << 53) as f64
}

impl Recipe {
    /// Part `index` of the belt, where it lies across it and which way.
    fn part(&self, index: u64) -> Option<(RecipePart, f64, f64)> {
        if self.parts.is_empty() {
            return None;
        }
        let part = self.parts[(index % self.parts.len() as u64) as usize];
        let y = part.y.unwrap_or_else(|| {
            // Anywhere across the belt that keeps it 4 mm off the edges.
            let room = (EDGES_Y[1] - EDGES_Y[0]) / 2.0 - part.shape.reach() - 4.0;
            if room <= 0.0 {
                0.0
            } else {
                (chance(index, 1) * 2.0 - 1.0) * room
            }
        });
        let angle = part
            .angle
            .unwrap_or_else(|| chance(index, 2) * 360.0 - 180.0);
        Some((part, y, angle))
    }
}

/// One part on the belt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeltPart {
    /// 0 for the first part the belt brought, then 1, 2 …
    pub index: u64,
    pub item: SceneItem,
}

/// The parts on the belt `t` seconds after it started at [`BELT_VELOCITY`], first come first.
pub fn parts_at(t: f64) -> Vec<BeltPart> {
    parts_after(&Recipe::default(), t * BELT_VELOCITY[0])
}

/// How far the practice belt runs on past where its parts come in, mm: the practice hall's
/// belt carries its parts past the camera to the robots downstream, as a real belt does.
pub(crate) const HALL_LENGTH: f64 = 4000.0;

/// The parts on the belt once it has run `run` mm (along +X), first come first: those
/// under the camera.
pub fn parts_after(recipe: &Recipe, run: f64) -> Vec<BeltPart> {
    parts_along(recipe, run, END_X - START_X)
}

/// The parts on the first `length` mm of the belt once it has run `run` mm, first come first.
pub(crate) fn parts_along(recipe: &Recipe, run: f64, length: f64) -> Vec<BeltPart> {
    if !run.is_finite() || run < 0.0 || recipe.parts.is_empty() || recipe.spacing <= 0.0 {
        return Vec::new();
    }
    let spacing = recipe.spacing;
    let last = (run / spacing).floor() as u64;
    let first = ((run - length) / spacing).ceil().max(0.0) as u64;
    (first..=last)
        .filter_map(|index| {
            let (part, y, angle) = recipe.part(index)?;
            let ridden = run - index as f64 * spacing;
            Some(BeltPart {
                index,
                item: SceneItem {
                    kind: part.kind,
                    shape: part.shape,
                    x: START_X + ridden,
                    y,
                    angle,
                    color: part.color,
                    touching: false,
                },
            })
        })
        .collect()
}

/// Belt runs (mm) in `(from, to]` at which a part's centre passes robot X `x`: where a
/// sensor across the belt there fires.
pub fn crossings(recipe: &Recipe, x: f64, from: f64, to: f64) -> Vec<f64> {
    let spacing = recipe.spacing;
    if !(from.is_finite() && to.is_finite()) || to <= from || spacing <= 0.0 {
        return Vec::new();
    }
    // Part i is at x once the belt has run x − START_X + i × spacing.
    let first = x - START_X;
    let i0 = ((from - first) / spacing).floor().max(0.0) as u64;
    (i0..)
        .map(|i| first + i as f64 * spacing)
        .skip_while(|&r| r <= from)
        .take_while(|&r| r <= to)
        .collect()
}

/// The picture of the belt once it has run `run` mm, with the tool when given.
pub fn render(scene: &Scene, recipe: &Recipe, run: f64, tool: Option<[f64; 2]>) -> Frame {
    let parts: Vec<SceneItem> = parts_after(recipe, run)
        .into_iter()
        .map(|p| p.item)
        .collect();
    render_items(scene, &parts, tool)
}

/// The picture of the belt carrying `parts` (where they are now), with the tool when given.
pub fn render_items(scene: &Scene, parts: &[SceneItem], tool: Option<[f64; 2]>) -> Frame {
    let mut items: Vec<SceneItem> = EDGES_Y
        .iter()
        .map(|&y| SceneItem {
            kind: "edge",
            shape: Shape::Bar(260.0, 3.0),
            x: scene.centre[0],
            y,
            angle: 0.0,
            color: EDGE,
            touching: false,
        })
        .collect();
    items.extend_from_slice(parts);
    scene.render_items(&items, tool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_come_one_after_another_and_ride_along() {
        assert!(parts_at(-1.0).is_empty());
        let start = parts_at(0.0);
        assert_eq!(start.len(), 1);
        assert_eq!(start[0].item.x, START_X);
        let later = parts_at(3.0);
        assert_eq!(later.iter().map(|p| p.index).collect::<Vec<_>>(), [0, 1]);
        assert!((later[0].item.x - (START_X + 90.0)).abs() < 1e-9);
        // Long after: only the parts still on the picture's side of the end.
        let much = parts_at(100.0);
        assert!(much
            .iter()
            .all(|p| p.item.x <= END_X && p.item.x >= START_X));
        assert!(much.len() >= 3 && much.len() <= 4, "{}", much.len());
    }

    #[test]
    fn a_sensor_fires_once_for_each_part_as_its_centre_passes() {
        let runs = crossings(&Recipe::default(), 0.0, 0.0, 400.0);
        // The first part reaches X 0 after 125 mm, then one every 75 mm.
        assert_eq!(runs, [125.0, 200.0, 275.0, 350.0]);
        for &r in &runs {
            let at: Vec<_> = parts_after(&Recipe::default(), r)
                .into_iter()
                .filter(|p| p.item.x.abs() < 1e-9)
                .collect();
            assert_eq!(at.len(), 1, "{r}");
        }
        // Split in two, the same crossings: none twice, none lost.
        let mut halves = crossings(&Recipe::default(), 0.0, 0.0, 200.0);
        halves.extend(crossings(&Recipe::default(), 0.0, 200.0, 400.0));
        assert_eq!(halves, runs);
        assert!(crossings(&Recipe::default(), 0.0, 50.0, 50.0).is_empty());
    }

    #[test]
    fn the_picture_shows_the_parts_where_they_are() {
        let scene = Scene::new();
        let t = 6.0;
        let frame = render(&scene, &Recipe::default(), t * BELT_VELOCITY[0], None);
        let mut seen = 0;
        for part in parts_at(t) {
            let [u, v] = scene.to_pixel(part.item.x, part.item.y);
            if !(20.0..780.0).contains(&u) {
                continue;
            }
            let p = frame.pixel(u.round() as u32, v.round() as u32);
            let off = (0..3)
                .map(|k| (p[k] as i32 - part.item.color[k] as i32).abs())
                .max()
                .unwrap();
            assert!(off < 28, "{part:?} drawn as {p:?}");
            seen += 1;
        }
        assert!(seen >= 2, "{seen}");
    }

    #[test]
    fn a_recipe_of_the_projects_parts_comes_at_its_spacing_turned_and_inside_the_belt() {
        let part = RecipePart {
            kind: "Gear",
            shape: Shape::Disc(30.0),
            color: [200, 200, 40],
            y: None,
            angle: None,
        };
        let recipe = Recipe {
            parts: vec![part],
            spacing: 120.0,
            ..Recipe::default()
        };
        let parts = parts_along(&recipe, 2400.0, 4000.0);
        assert_eq!(parts.len(), 21);
        let angles: Vec<f64> = parts.iter().map(|p| p.item.angle).collect();
        assert!(
            angles.windows(2).any(|w| (w[0] - w[1]).abs() > 1.0),
            "{angles:?}"
        );
        for p in &parts {
            assert_eq!(p.item.kind, "Gear");
            assert!(p.item.y.abs() + 15.0 <= EDGES_Y[1] - 4.0 + 1e-9, "{p:?}");
        }
        // The same part again, where it was.
        assert_eq!(parts_along(&recipe, 2400.0, 4000.0), parts);
        assert_eq!(crossings(&recipe, 0.0, 0.0, 400.0), [125.0, 245.0, 365.0]);
    }
}
