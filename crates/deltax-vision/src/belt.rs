//! The practice belt: the practice camera over a conveyor that carries parts across the
//! picture, left to right, at a known speed. It lets a user learn picking from a moving
//! belt — and lets tests measure it — without a conveyor: where every part is at any
//! moment is known exactly.
//!
//! Time is tokio's clock (the one the devices plan on), counted from when the belt started,
//! so a test that pauses time sees the belt stop too.

use crate::frame::Frame;
use crate::scene::{Scene, SceneItem, Shape, BLUE, GREEN, RED, WHITE};

/// Belt velocity in robot coordinates, mm/s.
pub const BELT_VELOCITY: [f64; 2] = [30.0, 0.0];
/// A new part comes every this many seconds.
pub const BELT_SPACING_S: f64 = 2.5;
/// Where a part starts (robot X, mm): just left of the picture.
const START_X: f64 = -125.0;
/// Where it is gone (robot X, mm): past the right edge.
const END_X: f64 = 140.0;
/// The belt's dark edges (robot Y, mm).
const EDGES_Y: [f64; 2] = [-62.0, 62.0];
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

/// One part on the belt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeltPart {
    /// 0 for the first part the belt brought, then 1, 2 …
    pub index: u64,
    pub item: SceneItem,
}

/// The parts on the belt `t` seconds after it started, first come first.
pub fn parts_at(t: f64) -> Vec<BeltPart> {
    if !t.is_finite() || t < 0.0 {
        return Vec::new();
    }
    let travel = (END_X - START_X) / BELT_VELOCITY[0];
    let last = (t / BELT_SPACING_S).floor() as u64;
    let first = ((t - travel) / BELT_SPACING_S).ceil().max(0.0) as u64;
    (first..=last)
        .map(|index| {
            let (kind, shape, y, angle, color) = SEQUENCE[(index % SEQUENCE.len() as u64) as usize];
            let age = t - index as f64 * BELT_SPACING_S;
            BeltPart {
                index,
                item: SceneItem {
                    kind,
                    shape,
                    x: START_X + BELT_VELOCITY[0] * age,
                    y: y + BELT_VELOCITY[1] * age,
                    angle,
                    color,
                    touching: false,
                },
            }
        })
        .collect()
}

/// The picture of the belt `t` seconds after it started, with the tool when given.
pub fn render(scene: &Scene, t: f64, tool: Option<[f64; 2]>) -> Frame {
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
    items.extend(parts_at(t).into_iter().map(|p| p.item));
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
    fn the_picture_shows_the_parts_where_they_are() {
        let scene = Scene::new();
        let t = 6.0;
        let frame = render(&scene, t, None);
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
}
