//! The cell laid out once, in one robot's coordinates, for every view that draws it (the
//! cell map, the 3D view): where the other robots stand, what each calibrated camera sees,
//! and every belt. The same placement the programs use (`claimObject` hands each robot its
//! parts through the same planes), so a drawing cannot disagree with a run. Pure: worked out
//! from the vision jobs, the calibrations and the lists of the jobs without a camera.

use std::collections::BTreeMap;

use deltax_contract::{
    BeltDrawing, Calibration, CameraSetup, CellLayout, LayoutBelt, LayoutCamera, PlacedRobot,
    VarValue, VisionJob,
};
use deltax_vision::calib;

use crate::tracking_ext::{plane_between, plane_through_cameras};
use crate::tracks::Plane;

/// A robot of the project, in the project's order, and how far it reaches from its axis.
#[derive(Clone, Debug)]
pub(crate) struct LayoutRobot {
    pub id: String,
    pub reach: f64,
}

/// A robot's reach when neither its model nor its settings give one, mm.
pub(crate) const USUAL_REACH: f64 = 200.0;
/// Room left on each side of what a belt without a set width carries, mm.
const MARGIN: f64 = 40.0;
/// Rails and a gap between two belts side by side, mm: what the drawing keeps free.
pub(crate) const BELT_GAP: f64 = 2.0 * 18.0 + 12.0;
/// A belt is never drawn shorter than this, mm.
const SHORTEST: f64 = 100.0;

/// The calibrations of every camera, the camera's first one first.
fn by_camera(setups: &[CameraSetup]) -> BTreeMap<String, Vec<Calibration>> {
    let mut out: BTreeMap<String, Vec<Calibration>> = BTreeMap::new();
    for setup in setups {
        out.entry(setup.camera.clone())
            .or_default()
            .push(setup.calibration.clone());
    }
    out
}

/// The calibration of a camera made with `robot`: its own, or the camera's first one when
/// that was made before robots were named and `robot` is the project's first (the rule the
/// tracking follows). Only one with a fit.
fn own<'a>(all: &'a [Calibration], robot: &str, first: &str) -> Option<&'a Calibration> {
    all.iter()
        .enumerate()
        .find(|(n, c)| match c.robot.as_deref() {
            Some(r) => r.eq_ignore_ascii_case(robot),
            None => *n == 0 && robot.eq_ignore_ascii_case(first),
        })
        .map(|(_, c)| c)
        .filter(|c| c.fit.is_some())
}

/// The border of a rectangle of a `width`-pixel frame, robot mm (curved by the lens).
fn border(calibration: &Calibration, width: u32, [x, y, w, h]: [f64; 4]) -> Option<Vec<[f64; 2]>> {
    const STEPS: usize = 6;
    let mapping = calib::mapping(calibration)?.for_width(width);
    let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    let mut out = Vec::with_capacity(4 * STEPS);
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        for n in 0..STEPS {
            let k = n as f64 / STEPS as f64;
            let p = mapping.apply([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
            if !p.iter().all(|v| v.is_finite()) {
                return None;
            }
            out.push(p);
        }
    }
    Some(out)
}

fn unit(v: [f64; 2]) -> Option<[f64; 2]> {
    let length = v[0].hypot(v[1]);
    (length > 1e-9).then(|| [v[0] / length, v[1] / length])
}

/// Along and across a belt running `u`.
fn along(u: [f64; 2], p: [f64; 2]) -> f64 {
    p[0] * u[0] + p[1] * u[1]
}
fn across(u: [f64; 2], p: [f64; 2]) -> f64 {
    -p[0] * u[1] + p[1] * u[0]
}
fn at(u: [f64; 2], a: f64, c: f64) -> [f64; 2] {
    [a * u[0] - c * u[1], a * u[1] + c * u[0]]
}

/// The strip of a belt running `u` that carries `outline` across it (or `width` wide about
/// its middle, when set), along it past what is `seen` and `k` times every robot's reach
/// (`stands`: where each stands, how far it reaches, this robot first): the same strip
/// whichever robot's coordinates it is drawn in. `drawn` moves it sideways and says where it
/// starts and ends, measured from `origin`.
#[allow(clippy::too_many_arguments)]
fn band(
    u: [f64; 2],
    outline: &[[f64; 2]],
    seen: &[[f64; 2]],
    width: Option<f64>,
    k: f64,
    stands: &[([f64; 2], f64)],
    drawn: Option<BeltDrawing>,
    origin: [f64; 2],
) -> Vec<[f64; 2]> {
    let cross: Vec<f64> = outline.iter().map(|&p| across(u, p)).collect();
    let (mut low, mut high) = (
        cross.iter().copied().fold(f64::INFINITY, f64::min),
        cross.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    );
    if let Some(w) = width.filter(|w| w.is_finite() && *w > 0.0) {
        let middle = (low + high) / 2.0;
        (low, high) = (middle - w / 2.0, middle + w / 2.0);
    }
    let (mut from, mut to) = (f64::INFINITY, f64::NEG_INFINITY);
    for &p in seen {
        from = from.min(along(u, p));
        to = to.max(along(u, p));
    }
    for &(p, r) in stands {
        from = from.min(along(u, p) - k * r);
        to = to.max(along(u, p) + k * r);
    }
    if let Some(drawn) = drawn {
        if drawn.shift.is_finite() {
            low += drawn.shift;
            high += drawn.shift;
        }
        let zero = along(u, origin);
        let set = |v: Option<f64>| v.filter(|v| v.is_finite()).map(|v| zero + v);
        let (first, last) = (set(drawn.from), set(drawn.to));
        from = first.unwrap_or(from);
        to = last.unwrap_or(to);
        if to - from < SHORTEST {
            if first.is_none() {
                from = to - SHORTEST;
            } else {
                to = from + SHORTEST;
            }
        }
    }
    vec![
        at(u, from, low),
        at(u, to, low),
        at(u, to, high),
        at(u, from, high),
    ]
}

/// Belts running the same way side by side: one whose width is guessed gives up room where
/// it meets another, until each has its rails and a gap ([`BELT_GAP`]). Two guessed belts
/// share it in proportion to their widths; a belt whose width is set keeps it.
fn keep_apart(belts: &mut [LayoutBelt]) {
    for i in 0..belts.len() {
        for j in i + 1..belts.len() {
            let u = belts[i].direction;
            let same = u[0] * belts[j].direction[0] + u[1] * belts[j].direction[1];
            if same.abs() < 0.99 {
                continue;
            }
            let span = |b: &LayoutBelt| {
                let a: Vec<f64> = b.band.iter().map(|&p| along(u, p)).collect();
                let c: Vec<f64> = b.band.iter().map(|&p| across(u, p)).collect();
                let min = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
                let max = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                (min(&a), max(&a), min(&c), max(&c))
            };
            let (af, at_, al, ah) = span(&belts[i]);
            let (bf, bt, bl, bh) = span(&belts[j]);
            if af.max(bf) >= at_.min(bt) {
                continue; // not side by side
            }
            let a_lower = (al + ah) <= (bl + bh);
            let gap = if a_lower { bl - ah } else { al - bh };
            let short = BELT_GAP - gap;
            if short <= 0.0 {
                continue;
            }
            let (wa, wb) = (ah - al, bh - bl);
            let (fa, fb) = match (belts[i].width_set, belts[j].width_set) {
                (true, true) => continue, // both set: as the engineer said
                (true, false) => (0.0, 1.0),
                (false, true) => (1.0, 0.0),
                (false, false) => (wa / (wa + wb), wb / (wa + wb)),
            };
            let (ga, gb) = (short * fa, short * fb);
            let (al, ah) = if a_lower {
                (al, ah - ga)
            } else {
                (al + ga, ah)
            };
            let (bl, bh) = if a_lower {
                (bl + gb, bh)
            } else {
                (bl, bh - gb)
            };
            belts[i].band = vec![at(u, af, al), at(u, at_, al), at(u, at_, ah), at(u, af, ah)];
            belts[j].band = vec![at(u, bf, bl), at(u, bt, bl), at(u, bt, bh), at(u, bf, bh)];
        }
    }
}

fn number(row: &BTreeMap<String, VarValue>, name: &str) -> Option<f64> {
    match row.get(name) {
        Some(VarValue::Number(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

/// The cell in `robot`'s coordinates (`None`: the project's first robot's). `lists`: the
/// value of the list each job without a camera fills, by list name.
pub(crate) fn layout(
    robots: &[LayoutRobot],
    robot: Option<&str>,
    setups: &[CameraSetup],
    jobs: &[VisionJob],
    list: &dyn Fn(&str) -> Option<VarValue>,
) -> CellLayout {
    let Some(first) = robots.first() else {
        return CellLayout::default();
    };
    let me = robot
        .and_then(|r| robots.iter().find(|x| x.id.eq_ignore_ascii_case(r)))
        .unwrap_or(first);
    let cameras = by_camera(setups);
    let calibrations: Vec<Vec<Calibration>> = cameras.values().cloned().collect();

    // Where each other robot stands: its coordinates taken into mine through a camera
    // both of us are calibrated with.
    let mut placed = Vec::new();
    for other in robots.iter().filter(|r| r.id != me.id) {
        let plane = cameras.values().find_map(|all| {
            let (theirs, mine) = (
                own(all, &other.id, &first.id)?,
                own(all, &me.id, &first.id)?,
            );
            plane_between(theirs, mine)
        });
        if let Some(plane) = plane {
            let [x, y] = plane.apply([0.0, 0.0]);
            placed.push((
                PlacedRobot {
                    id: other.id.clone(),
                    x,
                    y,
                    turn: plane.degrees(),
                },
                other.reach,
            ));
        }
    }
    let stands: Vec<([f64; 2], f64)> = std::iter::once(([0.0, 0.0], me.reach))
        .chain(placed.iter().map(|(p, r)| ([p.x, p.y], *r)))
        .collect();

    let mut out_cameras: Vec<LayoutCamera> = Vec::new();
    let mut belts: Vec<LayoutBelt> = Vec::new();
    // The plane from the first robot's coordinates to mine (None: I am the first).
    let from_first: Option<Plane> = plane_through_cameras(&calibrations, &first.id, &me.id);
    for job in jobs {
        let width = job.belt.as_ref().and_then(|b| b.width);
        match job.camera.as_deref().filter(|c| !c.is_empty()) {
            Some(camera) => {
                let Some(all) = cameras.get(camera) else {
                    continue;
                };
                let Some(mine) = own(all, &me.id, &first.id) else {
                    continue;
                };
                let Some(size) = job.image_size.or(mine.image_size) else {
                    continue;
                };
                if size[0] == 0 || size[1] == 0 {
                    continue;
                }
                let full = [0.0, 0.0, size[0] as f64, size[1] as f64];
                let Some(outline) = border(mine, size[0], full) else {
                    continue;
                };
                let at = match out_cameras.iter().position(|c| c.camera == camera) {
                    Some(at) => at,
                    None => {
                        out_cameras.push(LayoutCamera {
                            camera: camera.to_string(),
                            jobs: Vec::new(),
                            outline: outline.clone(),
                            regions: Vec::new(),
                        });
                        out_cameras.len() - 1
                    }
                };
                out_cameras[at].jobs.push(job.name.clone());
                // The belt is as wide as what its job looks at: the picture may show the
                // floor on both sides of it.
                let mut carried = None;
                if let Some(r) = job.region.as_ref() {
                    let whole = r.x <= 0.0
                        && r.y <= 0.0
                        && r.width >= size[0] as f64
                        && r.height >= size[1] as f64;
                    if !whole {
                        if let Some(region) = border(mine, size[0], [r.x, r.y, r.width, r.height]) {
                            carried = Some(region.clone());
                            out_cameras[at].regions.push(region);
                        }
                    }
                }
                let Some(belt) = job.belt.as_ref() else {
                    continue;
                };
                // The belt's velocity is in the coordinates of the camera's first
                // calibration: turned into mine when mine is another.
                let turned = all
                    .first()
                    .filter(|listed| !std::ptr::eq(*listed, mine))
                    .and_then(|listed| plane_between(listed, mine));
                let velocity = turned
                    .as_ref()
                    .map_or(belt.velocity, |p| p.turn(belt.velocity));
                let origin = turned.as_ref().map_or([0.0; 2], |p| p.apply([0.0; 2]));
                let Some(u) = unit(velocity) else {
                    continue;
                };
                belts.push(LayoutBelt {
                    job: job.name.clone(),
                    list: job.output.list.clone(),
                    camera: true,
                    direction: u,
                    speed: belt
                        .encoder
                        .is_none()
                        .then(|| velocity[0].hypot(velocity[1])),
                    band: band(
                        u,
                        carried.as_deref().unwrap_or(&outline),
                        &outline,
                        width,
                        1.0,
                        &stands,
                        belt.drawn,
                        origin,
                    ),
                    width_set: width.is_some(),
                    drawn: belt.drawn,
                    origin,
                });
            }
            None => {
                let Some(belt) = job.belt.as_ref() else {
                    continue;
                };
                // Its places are in the first robot's coordinates.
                let into = |p: [f64; 2]| from_first.as_ref().map_or(p, |m| m.apply(p));
                let velocity = from_first
                    .as_ref()
                    .map_or(belt.velocity, |m| m.turn(belt.velocity));
                let Some(u) = unit(velocity) else {
                    continue;
                };
                let Some(VarValue::Map(rows)) = list(&job.output.list) else {
                    continue;
                };
                // Only how wide the places lie across the belt counts: along it the strip
                // runs through the cell wherever they have got to.
                let mut outline = Vec::new();
                for (key, row) in &rows {
                    if !key.bytes().all(|b| b.is_ascii_digit()) {
                        continue;
                    }
                    let VarValue::Map(row) = row else { continue };
                    let (Some(x), Some(y)) = (number(row, "X"), number(row, "Y")) else {
                        continue;
                    };
                    let half = number(row, "W")
                        .unwrap_or(0.0)
                        .max(number(row, "L").unwrap_or(0.0))
                        / 2.0
                        + if width.is_some() { 0.0 } else { MARGIN };
                    let c = across(u, into([x, y]));
                    outline.push(at(u, 0.0, c - half));
                    outline.push(at(u, 0.0, c + half));
                }
                if outline.is_empty() {
                    continue; // nothing says where it runs yet
                }
                let origin = into([0.0; 2]);
                belts.push(LayoutBelt {
                    job: job.name.clone(),
                    list: job.output.list.clone(),
                    camera: false,
                    direction: u,
                    speed: belt
                        .encoder
                        .is_none()
                        .then(|| velocity[0].hypot(velocity[1])),
                    band: band(
                        u, &outline, &outline, width, 2.0, &stands, belt.drawn, origin,
                    ),
                    width_set: width.is_some(),
                    drawn: belt.drawn,
                    origin,
                });
            }
        }
    }
    keep_apart(&mut belts);
    CellLayout {
        robot: Some(me.id.clone()),
        robots: placed.into_iter().map(|(p, _)| p).collect(),
        cameras: out_cameras,
        belts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltax_contract::{Belt, CalibrationPoint, JobOutput, VisionRegion};

    /// A camera 800 × 600 px seen by a robot standing `dx` mm further down X (0.3 mm/px).
    fn calibration(robot: Option<&str>, dx: f64) -> Calibration {
        let px = [
            [100.0, 100.0],
            [700.0, 120.0],
            [680.0, 500.0],
            [90.0, 480.0],
        ];
        let points = px
            .iter()
            .map(|&[u, v]| CalibrationPoint {
                image: [u, v],
                robot: [0.3 * u - 125.0 + dx, -0.3 * v + 90.0],
                ..CalibrationPoint::default()
            })
            .collect();
        calib::solved(Calibration {
            points,
            robot: robot.map(str::to_string),
            image_size: Some([800, 600]),
            ..Calibration::default()
        })
    }

    fn robots() -> Vec<LayoutRobot> {
        vec![
            LayoutRobot {
                id: "robot0".into(),
                reach: 220.0,
            },
            LayoutRobot {
                id: "robot1".into(),
                reach: 220.0,
            },
        ]
    }

    fn setups() -> Vec<CameraSetup> {
        vec![
            CameraSetup {
                camera: "cam".into(),
                calibration: calibration(None, 0.0),
            },
            CameraSetup {
                camera: "cam".into(),
                calibration: calibration(Some("robot1"), -1000.0),
            },
        ]
    }

    fn jobs() -> Vec<VisionJob> {
        vec![
            VisionJob {
                name: "Parts".into(),
                camera: Some("cam".into()),
                belt: Some(Belt {
                    velocity: [30.0, 0.0],
                    ..Belt::default()
                }),
                output: JobOutput {
                    list: "Parts".into(),
                    ..JobOutput::default()
                },
                ..VisionJob::default()
            },
            VisionJob {
                name: "Cartons".into(),
                belt: Some(Belt {
                    velocity: [40.0, 0.0],
                    ..Belt::default()
                }),
                output: JobOutput {
                    list: "Cartons".into(),
                    ..JobOutput::default()
                },
                ..VisionJob::default()
            },
        ]
    }

    fn cartons(name: &str) -> Option<VarValue> {
        (name == "Cartons").then(|| {
            let row = |x: f64| {
                VarValue::Map(BTreeMap::from([
                    ("X".to_string(), VarValue::Number(x)),
                    ("Y".to_string(), VarValue::Number(-150.0)),
                    ("W".to_string(), VarValue::Number(30.0)),
                    ("L".to_string(), VarValue::Number(30.0)),
                ]))
            };
            VarValue::Map(BTreeMap::from([
                ("0".to_string(), row(-300.0)),
                ("1".to_string(), row(-220.0)),
                ("Count".to_string(), VarValue::Number(2.0)),
            ]))
        })
    }

    #[test]
    fn places_each_robot_through_the_camera_they_share_both_ways() {
        let a = layout(&robots(), Some("robot0"), &setups(), &jobs(), &cartons);
        assert_eq!(a.robots.len(), 1);
        assert!((a.robots[0].x - 1000.0).abs() < 0.01, "{:?}", a.robots);
        assert!(a.robots[0].y.abs() < 0.01 && a.robots[0].turn.abs() < 0.01);
        let b = layout(&robots(), Some("robot1"), &setups(), &jobs(), &cartons);
        assert!((b.robots[0].x + 1000.0).abs() < 0.01, "{:?}", b.robots);
    }

    #[test]
    fn draws_the_belts_through_both_robots_and_keeps_them_apart() {
        let a = layout(&robots(), Some("robot0"), &setups(), &jobs(), &cartons);
        assert_eq!(a.cameras.len(), 1);
        assert_eq!(a.belts.len(), 2);
        let parts = &a.belts[0];
        let boxes = &a.belts[1];
        assert!(parts.camera && !boxes.camera);
        assert_eq!(parts.direction, [1.0, 0.0]);
        let xs = |b: &LayoutBelt| {
            b.band
                .iter()
                .map(|p| p[0])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| {
                    (l.min(x), h.max(x))
                })
        };
        let ys = |b: &LayoutBelt| {
            b.band
                .iter()
                .map(|p| p[1])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), y| {
                    (l.min(y), h.max(y))
                })
        };
        // Past the second robot's reach, 1000 mm down the belt.
        assert!(xs(parts).1 >= 1220.0 - 1e-6 && xs(boxes).1 >= 1220.0 - 1e-6);
        // The same strips whichever robot's coordinates they are in.
        let b = layout(&robots(), Some("robot1"), &setups(), &jobs(), &cartons);
        for (mine, theirs) in a.belts.iter().zip(&b.belts) {
            assert!((xs(theirs).0 - (xs(mine).0 - 1000.0)).abs() < 0.01);
            assert!((xs(theirs).1 - (xs(mine).1 - 1000.0)).abs() < 0.01);
            assert!((ys(theirs).0 - ys(mine).0).abs() < 0.01);
        }
        // The cartons' belt (places at Y −150 ± 15, a margin) and the parts' (the picture,
        // Y −90..90) keep their rails and a gap between them.
        assert!(
            ys(parts).0 - ys(boxes).1 >= BELT_GAP - 1e-6,
            "{:?} {:?}",
            ys(parts),
            ys(boxes)
        );
        assert!(ys(boxes).0 <= -150.0 - 15.0);
    }

    #[test]
    fn a_set_width_is_kept_and_the_other_belt_gives_way() {
        let mut jobs = jobs();
        jobs[1].belt.as_mut().unwrap().width = Some(120.0);
        let a = layout(&robots(), Some("robot0"), &setups(), &jobs, &cartons);
        let boxes = &a.belts[1];
        assert!(boxes.width_set);
        let ys: Vec<f64> = boxes.band.iter().map(|p| p[1]).collect();
        let (low, high) = (
            ys.iter().copied().fold(f64::INFINITY, f64::min),
            ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        );
        assert!((high - low - 120.0).abs() < 1e-6, "{low} {high}");
        let parts_low = a.belts[0]
            .band
            .iter()
            .map(|p| p[1])
            .fold(f64::INFINITY, f64::min);
        assert!(parts_low - high >= BELT_GAP - 1e-6);
    }

    #[test]
    fn a_belt_is_as_wide_as_the_area_its_job_looks_in() {
        let setups = [CameraSetup {
            camera: "cam".into(),
            calibration: calibration(None, 0.0),
        }];
        let mut jobs = jobs();
        jobs.truncate(1);
        let whole = layout(&robots(), Some("robot0"), &setups, &jobs, &cartons);
        jobs[0].region = Some(VisionRegion {
            x: 100.0,
            y: 200.0,
            width: 300.0,
            height: 200.0,
        });
        let a = layout(&robots(), Some("robot0"), &setups, &jobs, &cartons);
        let span = |l: &CellLayout, axis: usize| {
            let v: Vec<f64> = l.belts[0].band.iter().map(|p| p[axis]).collect();
            (
                v.iter().copied().fold(f64::INFINITY, f64::min),
                v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            )
        };
        let (low, high) = span(&a, 1);
        assert!((low + 30.0).abs() < 0.01 && (high - 30.0).abs() < 0.01);
        // Along the belt nothing changes: the whole picture lies on it.
        let (x, y) = (span(&a, 0), span(&whole, 0));
        assert!((x.0 - y.0).abs() < 0.01 && (x.1 - y.1).abs() < 0.01);
    }

    #[test]
    fn a_belt_is_drawn_where_it_was_put() {
        let mut jobs = jobs();
        jobs.truncate(1);
        let extent = |l: &CellLayout, axis: usize| {
            let v: Vec<f64> = l.belts[0].band.iter().map(|p| p[axis]).collect();
            (
                v.iter().copied().fold(f64::INFINITY, f64::min),
                v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            )
        };
        let near = |a: (f64, f64), b: (f64, f64)| {
            assert!(
                (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01,
                "{a:?} {b:?}"
            );
        };
        let draw = |jobs: &mut Vec<VisionJob>, drawn: BeltDrawing, robot: &str| {
            jobs[0].belt.as_mut().unwrap().drawn = Some(drawn);
            layout(&robots(), Some(robot), &setups(), jobs, &cartons)
        };
        let auto = layout(&robots(), Some("robot0"), &setups(), &jobs, &cartons);
        let (x, y) = (extent(&auto, 0), extent(&auto, 1));
        // Sideways: to the left of a belt that runs along +X is +Y. Its length stays.
        let moved = BeltDrawing {
            shift: 25.0,
            ..BeltDrawing::default()
        };
        let a = draw(&mut jobs, moved, "robot0");
        near(extent(&a, 1), (y.0 + 25.0, y.1 + 25.0));
        near(extent(&a, 0), x);
        assert_eq!(a.belts[0].drawn, Some(moved));
        // One end set: the other stays where the app draws it.
        let start = BeltDrawing {
            from: Some(-500.0),
            ..BeltDrawing::default()
        };
        near(extent(&draw(&mut jobs, start, "robot0"), 0), (-500.0, x.1));
        // Both, seen by the robot 1000 mm down the belt: the same strip.
        let both = BeltDrawing {
            shift: -10.0,
            from: Some(-300.0),
            to: Some(400.0),
        };
        let mine = draw(&mut jobs, both, "robot0");
        near(extent(&mine, 0), (-300.0, 400.0));
        let theirs = draw(&mut jobs, both, "robot1");
        near(extent(&theirs, 0), (-1300.0, -600.0));
        near(extent(&theirs, 1), extent(&mine, 1));
        assert!((theirs.belts[0].origin[0] + 1000.0).abs() < 0.01);
        // An end before the start never turns the strip round.
        let wrong = BeltDrawing {
            shift: 0.0,
            from: Some(400.0),
            to: Some(-300.0),
        };
        near(
            extent(&draw(&mut jobs, wrong, "robot0"), 0),
            (400.0, 400.0 + SHORTEST),
        );
    }

    #[test]
    fn a_robot_without_a_camera_in_common_is_not_placed() {
        let setups = vec![CameraSetup {
            camera: "cam".into(),
            calibration: calibration(None, 0.0),
        }];
        let a = layout(&robots(), Some("robot0"), &setups, &jobs(), &cartons);
        assert!(a.robots.is_empty());
        // The second robot has no calibration of its own: no camera is drawn for it.
        let b = layout(&robots(), Some("robot1"), &setups, &jobs(), &cartons);
        assert!(b.cameras.is_empty());
    }
}
