//! Checking parts: every part found by its shape is laid onto its good sample, then measured
//! there, the way industrial vision checks a part after it has found it.
//!
//! ```text
//!  part found (where, turned how far) ─▶ Pose: sample pixel → frame pixel
//!                                          │
//!   distance: edges along a line  ─────────┤
//!   circle:   edges along rays, fitted ────┤──▶ value (mm, %, mm²) ─▶ within limits?
//!   present:  likeness to the sample ──────┤
//!   compare:  spots that differ from it ───┘
//! ```
//!
//! A check is drawn on the sample, so it follows the part however it lies. Lengths are
//! measured in frame pixels and turned into millimetres through the calibration, point by
//! point: a tilted camera or a bent lens does not change them.

use crate::calib::Mapping;
use crate::shape::{Grad, Gray, Match};
use deltax_contract::{
    CheckFail, CheckKind, CheckResult, CheckUnit, Error, Finder, FoundPart, PartCheck, Result,
    ShapeModel, VisionPart, VisionRegion,
};

/// A pixel compared: sample x and y, the edge allowance, sample and frame brightness.
type Px = (usize, usize, f32, f32, f32);

/// Where the pixels of a part's sample land on the frame, for one part found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Frame pixel of the sample's centre.
    pub u: f64,
    pub v: f64,
    /// Turn, degrees counter-clockwise on screen.
    pub turn: f64,
    /// Frame pixels per sample pixel.
    pub k: f64,
    /// The sample's centre, sample pixels.
    pub centre: [f64; 2],
}

impl Pose {
    pub fn new(m: &Match, model: &ShapeModel, scale: f64) -> Self {
        Self {
            u: m.u,
            v: m.v,
            turn: m.turn,
            k: model.pixel * scale,
            centre: model.centre,
        }
    }

    /// The frame pixel of sample pixel `p` (as `shape::Prepared::pick_at` turns a point).
    pub fn frame(&self, p: [f64; 2]) -> [f64; 2] {
        let (s, c) = self.turn.to_radians().sin_cos();
        let dx = (p[0] - self.centre[0]) * self.k;
        let dy = (p[1] - self.centre[1]) * self.k;
        [self.u + dx * c + dy * s, self.v - dx * s + dy * c]
    }
}

/// A grey picture read between its pixels; `None` outside it.
trait Sampled {
    fn read(&self, x: f64, y: f64) -> Option<f32>;
}

impl Sampled for Gray {
    fn read(&self, x: f64, y: f64) -> Option<f32> {
        if !(x >= 0.0 && y >= 0.0 && x <= (self.w - 1) as f64 && y <= (self.h - 1) as f64) {
            return None;
        }
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let at = |x: usize, y: usize| self.px[y * self.w + x];
        let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
        let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
        Some(top * (1.0 - fy) + bottom * fy)
    }
}

// ───────────────────────────── edges along a line ─────────────────────────────

/// Steps along a line, pixels.
const STEP: f64 = 0.25;
/// An edge weaker than this, grey levels per pixel, is the sensor's noise.
const MIN_EDGE: f32 = 6.0;

/// The brightness slope along the line from `a` to `b` (pixels of `picture`), three lines
/// side by side averaged: one value every `STEP`, grey levels per pixel. `None` when the
/// line leaves the picture or is too short to measure.
fn slope_along(picture: &impl Sampled, a: [f64; 2], b: [f64; 2]) -> Option<Vec<f32>> {
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    if len < 3.0 {
        return None;
    }
    let (dx, dy) = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
    let n = (len / STEP) as usize + 1;
    let mut profile = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 * STEP;
        let mut sum = 0.0;
        for o in [-1.0, 0.0, 1.0] {
            sum += picture.read(a[0] + dx * t - dy * o, a[1] + dy * t + dx * o)?;
        }
        profile.push(sum / 3.0);
    }
    // Over one pixel: two steps each way.
    let mut slope = vec![0f32; n];
    for i in 2..n.saturating_sub(2) {
        slope[i] = (profile[i + 2] - profile[i - 2]) / (4.0 * STEP as f32);
    }
    Some(slope)
}

/// Where the strongest slope around index `i` peaks, to a fraction of a step.
fn peak(slope: &[f32], i: usize) -> f64 {
    if i == 0 || i + 1 >= slope.len() {
        return i as f64;
    }
    let (l, c, r) = (slope[i - 1].abs(), slope[i].abs(), slope[i + 1].abs());
    let d = l - 2.0 * c + r;
    if d.abs() < 1e-6 {
        return i as f64;
    }
    i as f64 + (0.5 * (l - r) / d).clamp(-0.5, 0.5) as f64
}

/// The first and the last edge met from `a` to `b`, as distances from `a` in pixels.
fn first_and_last(picture: &impl Sampled, a: [f64; 2], b: [f64; 2]) -> Option<(f64, f64)> {
    let slope = slope_along(picture, a, b)?;
    let strongest = slope.iter().fold(0f32, |m, s| m.max(s.abs()));
    let threshold = (strongest * 0.25).max(MIN_EDGE);
    let is_peak = |i: usize| {
        let s = slope[i].abs();
        s >= threshold && s >= slope[i - 1].abs() && s > slope[i + 1].abs()
    };
    let peaks: Vec<usize> = (1..slope.len().saturating_sub(1))
        .filter(|&i| is_peak(i))
        .collect();
    let (first, last) = (*peaks.first()?, *peaks.last()?);
    let (from, to) = (peak(&slope, first) * STEP, peak(&slope, last) * STEP);
    (to - from >= 1.0).then_some((from, to))
}

/// The first clear edge from `a` to `b` (at least half as strong as the strongest), as a
/// distance from `a` in pixels: going out from the middle of a hole, its own edge before a
/// chamfer or the rim around it.
fn first_clear(picture: &impl Sampled, a: [f64; 2], b: [f64; 2]) -> Option<f64> {
    let slope = slope_along(picture, a, b)?;
    let strongest = slope.iter().fold(0f32, |m, s| m.max(s.abs()));
    if strongest < MIN_EDGE {
        return None;
    }
    let threshold = strongest * 0.5;
    (1..slope.len().saturating_sub(1))
        .find(|&i| {
            let s = slope[i].abs();
            s >= threshold && s >= slope[i - 1].abs() && s > slope[i + 1].abs()
        })
        .map(|i| peak(&slope, i) * STEP)
}

// ───────────────────────────── circles ─────────────────────────────

/// Rays sent out from the middle of a circle's area.
const RAYS: usize = 72;

/// The circle inside a round area (centre `c`, radius `r`, pixels of `picture`): the
/// first clear edge on each ray out from the middle, fitted; points far off the circle are
/// dropped and it is fitted again. Centre and radius, pixels.
fn circle_in(picture: &impl Sampled, c: [f64; 2], r: f64) -> Option<([f64; 2], f64)> {
    if r < 3.0 {
        return None;
    }
    let mut points = Vec::with_capacity(RAYS);
    for i in 0..RAYS {
        let a = i as f64 / RAYS as f64 * std::f64::consts::TAU;
        let (s, k) = a.sin_cos();
        let from = [c[0] + k * r * 0.12, c[1] + s * r * 0.12];
        let to = [c[0] + k * r, c[1] + s * r];
        if let Some(t) = first_clear(picture, from, to) {
            points.push([from[0] + k * t, from[1] + s * t]);
        }
    }
    let mut fit = fit_circle(&points)?;
    for _ in 0..3 {
        let mut off: Vec<f64> = points
            .iter()
            .map(|p| ((p[0] - fit.0[0]).hypot(p[1] - fit.0[1]) - fit.1).abs())
            .collect();
        let mut sorted = off.clone();
        sorted.sort_by(f64::total_cmp);
        let limit = (sorted[sorted.len() / 2] * 3.0).max(0.75);
        let kept: Vec<[f64; 2]> = points
            .iter()
            .zip(off.drain(..))
            .filter(|(_, o)| *o <= limit)
            .map(|(p, _)| *p)
            .collect();
        if kept.len() == points.len() {
            break;
        }
        points = kept;
        fit = fit_circle(&points)?;
    }
    // Most of the way round must show, or it is not a circle.
    (points.len() >= RAYS / 2 && fit.1 > 1.0).then_some(fit)
}

/// The circle through `points` by least squares (x² + y² + Dx + Ey + F = 0).
fn fit_circle(points: &[[f64; 2]]) -> Option<([f64; 2], f64)> {
    if points.len() < 6 {
        return None;
    }
    let n = points.len() as f64;
    let (mx, my) = (
        points.iter().map(|p| p[0]).sum::<f64>() / n,
        points.iter().map(|p| p[1]).sum::<f64>() / n,
    );
    let mut a = [[0.0; 3]; 3];
    let mut b = [0.0; 3];
    for p in points {
        let (x, y) = (p[0] - mx, p[1] - my);
        let row = [x, y, 1.0];
        let rhs = -(x * x + y * y);
        for i in 0..3 {
            for j in 0..3 {
                a[i][j] += row[i] * row[j];
            }
            b[i] += row[i] * rhs;
        }
    }
    let [d, e, f] = crate::shape::solve3(a, b)?;
    let (cx, cy) = (-d / 2.0, -e / 2.0);
    let r2 = cx * cx + cy * cy - f;
    (r2 > 0.0).then(|| ([cx + mx, cy + my], r2.sqrt()))
}

// ───────────────────────────── the inspector ─────────────────────────────

/// What one check needs from the good sample, worked out once.
enum Prepared {
    None,
    /// The circle as it is on the sample: centre and radius, sample pixels.
    Circle(Option<([f64; 2], f64)>),
    /// The sample pixels of the area compared (`compare`) and the allowance at each.
    Pixels(Vec<(usize, usize, f32)>),
}

/// The checks of one part, made ready for its sample.
pub struct Inspector<'a> {
    part: &'a VisionPart,
    sample: Gray,
    prepared: Vec<Prepared>,
}

impl<'a> Inspector<'a> {
    /// `None` when the part checks nothing.
    pub fn new(part: &'a VisionPart) -> Option<Self> {
        if !part.checks.iter().any(|c| c.enabled) {
            return None;
        }
        let sample = match &part.model {
            Some(model) => Gray::from_base64_png(&model.sample).ok()?,
            None => Gray {
                w: 0,
                h: 0,
                px: Vec::new(),
            },
        };
        let mut inside: Option<Vec<bool>> = None;
        let mut allowance: Option<Vec<f32>> = None;
        let prepared = part
            .checks
            .iter()
            .map(|check| match (&check.kind, &part.model) {
                (CheckKind::Circle { area, .. }, Some(_)) => {
                    let (c, r) = round_area(area);
                    Prepared::Circle(circle_in(&sample, c, r))
                }
                (CheckKind::Compare { area, .. }, Some(model)) => {
                    let inside = inside.get_or_insert_with(|| part_inside(&sample, model));
                    let allowance = allowance.get_or_insert_with(|| edge_allowance(&sample));
                    let mut pixels = Vec::new();
                    for y in 0..sample.h {
                        for x in 0..sample.w {
                            let i = y * sample.w + x;
                            let here = (x as f64, y as f64);
                            let within = area.as_ref().is_none_or(|a| contains(a, here));
                            if inside[i] && within {
                                pixels.push((x, y, allowance[i]));
                            }
                        }
                    }
                    Prepared::Pixels(pixels)
                }
                _ => Prepared::None,
            })
            .collect();
        Some(Self {
            part,
            sample,
            prepared,
        })
    }

    /// Check a part found by its shape at `pose` on `picture` (the frame in grey).
    pub fn check_shape(
        &self,
        picture: &Gray,
        pose: &Pose,
        mapping: Option<&Mapping>,
    ) -> Vec<CheckResult> {
        let mut out = Vec::new();
        for (check, prepared) in self.part.checks.iter().zip(&self.prepared) {
            if !check.enabled {
                continue;
            }
            let result = match (&check.kind, prepared) {
                (CheckKind::Distance { from, to }, _) => {
                    self.distance(check, picture, pose, mapping, *from, *to)
                }
                (CheckKind::Circle { area, max_offset }, Prepared::Circle(taught)) => {
                    self.circle(check, picture, pose, mapping, area, *max_offset, *taught)
                }
                (CheckKind::Present { area }, _) => self.present(check, picture, pose, area),
                (CheckKind::Compare { threshold, .. }, Prepared::Pixels(pixels)) => {
                    self.compare(check, picture, pose, mapping, pixels, *threshold)
                }
                // Width and length are measured on parts found by colour or brightness.
                _ => continue,
            };
            out.push(result);
        }
        out
    }

    fn distance(
        &self,
        check: &PartCheck,
        picture: &Gray,
        pose: &Pose,
        mapping: Option<&Mapping>,
        from: [f64; 2],
        to: [f64; 2],
    ) -> CheckResult {
        let (a, b) = (pose.frame(from), pose.frame(to));
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut result = blank(check, length_unit(mapping));
        result.points = vec![a, b];
        let Some((t0, t1)) = first_and_last(picture, a, b) else {
            result.fail = Some(CheckFail::NotFound);
            return result;
        };
        let at = |t: f64| {
            [
                a[0] + (b[0] - a[0]) * t / len,
                a[1] + (b[1] - a[1]) * t / len,
            ]
        };
        let (p, q) = (at(t0), at(t1));
        result.points = vec![p, q];
        judge(check, &mut result, length(mapping, p, q));
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn circle(
        &self,
        check: &PartCheck,
        picture: &Gray,
        pose: &Pose,
        mapping: Option<&Mapping>,
        area: &VisionRegion,
        max_offset: Option<f64>,
        taught: Option<([f64; 2], f64)>,
    ) -> CheckResult {
        let (c, r) = round_area(area);
        let mut result = blank(check, length_unit(mapping));
        let centre = pose.frame(c);
        result.points = vec![centre];
        result.radius = Some(r * pose.k);
        let Some((found, radius)) = circle_in(picture, centre, r * pose.k) else {
            result.fail = Some(CheckFail::NotFound);
            return result;
        };
        result.points = vec![found];
        result.radius = Some(radius);
        let diameter = match mapping {
            Some(m) => {
                let across = |dx: f64, dy: f64| {
                    length(
                        Some(m),
                        [found[0] - dx, found[1] - dy],
                        [found[0] + dx, found[1] + dy],
                    )
                };
                (across(radius, 0.0) + across(0.0, radius)) / 2.0
            }
            None => 2.0 * radius,
        };
        judge(check, &mut result, diameter);
        if result.fail.is_none() {
            if let (Some(limit), Some((on_sample, _))) = (max_offset, taught) {
                let off = length(mapping, found, pose.frame(on_sample));
                if off > limit {
                    result.fail = Some(CheckFail::Moved);
                }
            }
        }
        result
    }

    fn present(
        &self,
        check: &PartCheck,
        picture: &Gray,
        pose: &Pose,
        area: &VisionRegion,
    ) -> CheckResult {
        let mut result = blank(check, CheckUnit::Percent);
        result.points = corners(area).map(|p| pose.frame(p)).to_vec();
        let (mut ours, mut theirs) = (Vec::new(), Vec::new());
        let (x0, y0) = (
            area.x.max(0.0).ceil() as usize,
            area.y.max(0.0).ceil() as usize,
        );
        let x1 = ((area.x + area.width).floor() as usize).min(self.sample.w);
        let y1 = ((area.y + area.height).floor() as usize).min(self.sample.h);
        for y in y0..y1 {
            for x in x0..x1 {
                let p = pose.frame([x as f64, y as f64]);
                let Some(f) = read_as_sample(picture, pose, p) else {
                    continue;
                };
                ours.push(self.sample.px[y * self.sample.w + x]);
                theirs.push(f);
            }
        }
        if ours.len() < 9 {
            result.fail = Some(CheckFail::NotFound);
            return result;
        }
        judge(check, &mut result, likeness(&ours, &theirs));
        result
    }

    fn compare(
        &self,
        check: &PartCheck,
        picture: &Gray,
        pose: &Pose,
        mapping: Option<&Mapping>,
        pixels: &[(usize, usize, f32)],
        threshold: f64,
    ) -> CheckResult {
        let unit = if mapping.is_some() {
            CheckUnit::Mm2
        } else {
            CheckUnit::Px2
        };
        let mut result = blank(check, unit);
        let mut values: Vec<Px> = Vec::with_capacity(pixels.len());
        for &(x, y, allow) in pixels {
            let p = pose.frame([x as f64, y as f64]);
            if let Some(f) = read_as_sample(picture, pose, p) {
                values.push((x, y, allow, self.sample.px[y * self.sample.w + x], f));
            }
        }
        if values.len() < 9 {
            result.fail = Some(CheckFail::NotFound);
            return result;
        }
        // The same part under another light: match brightness and contrast first.
        let n = values.len() as f32;
        let (ms, mf) = (
            values.iter().map(|v| v.3).sum::<f32>() / n,
            values.iter().map(|v| v.4).sum::<f32>() / n,
        );
        let spread = |m: f32, of: fn(&Px) -> f32| {
            (values.iter().map(|v| (of(v) - m).powi(2)).sum::<f32>() / n).sqrt()
        };
        let (ss, sf) = (spread(ms, |v| v.3), spread(mf, |v| v.4));
        let gain = if sf > 1.0 {
            (ss / sf).clamp(0.5, 2.0)
        } else {
            1.0
        };
        let (w, h) = (self.sample.w, self.sample.h);
        let mut bad = vec![false; w * h];
        for &(x, y, allow, s, f) in &values {
            let diff = ((f - mf) * gain + ms - s).abs();
            if diff > threshold as f32 + allow {
                bad[y * w + x] = true;
            }
        }
        let mut spots = Vec::new();
        for (pixels, sx, sy) in components(&bad, w, h) {
            // A pixel alone is noise.
            if pixels < 2 {
                continue;
            }
            let c = [sx / pixels as f64, sy / pixels as f64];
            let at = pose.frame(c);
            let frame_px = pixels as f64 * pose.k * pose.k;
            let area = match mapping {
                Some(m) => frame_px * m.mm_per_px(at).powi(2),
                None => frame_px,
            };
            spots.push((area, at, (frame_px / std::f64::consts::PI).sqrt().max(1.5)));
        }
        spots.sort_by(|a, b| b.0.total_cmp(&a.0));
        let largest = spots.first().map_or(0.0, |s| s.0);
        result.spots = spots
            .iter()
            .take(20)
            .map(|(_, at, r)| [at[0], at[1], *r])
            .collect();
        judge(check, &mut result, largest);
        result
    }
}

/// Refuse checks that cannot be measured on `part`, with what to do about it.
pub fn validate(part: &VisionPart) -> Result<()> {
    let by_shape = matches!(part.finder, Finder::Shape { .. });
    let external = matches!(part.finder, Finder::External { .. });
    if let Finder::Text { format, min_score } = &part.finder {
        let Some(font) = part.font.as_ref().filter(|f| !f.glyphs.is_empty()) else {
            return Err(Error::invalid(format!(
                "Part \"{}\": teach its characters first: draw a box around a line of text and type what it says.",
                part.name
            )));
        };
        let known: Vec<&str> = font.glyphs.iter().map(|g| g.ch.as_str()).collect();
        let missing: String = crate::ocr::format_needs(format)
            .into_iter()
            .filter(|c| !known.contains(&c.to_string().as_str()))
            .collect();
        if !missing.is_empty() {
            return Err(Error::invalid(format!(
                "Part \"{}\": the format names \"{missing}\", not taught yet: teach a sample that shows it, or put * there.",
                part.name
            )));
        }
        if !(0.3..=1.0).contains(min_score) {
            return Err(Error::invalid(format!(
                "Part \"{}\": the least likeness of a character is between 30 % and 100 %.",
                part.name
            )));
        }
        if !part.checks.is_empty() {
            return Err(Error::invalid(format!(
                "Part \"{}\": text is read, not checked.",
                part.name
            )));
        }
    }
    if let Finder::Code { kinds } = part.finder {
        if kinds.is_empty() {
            return Err(Error::invalid(format!(
                "Part \"{}\": choose at least one kind of code to read.",
                part.name
            )));
        }
        if !part.checks.is_empty() {
            return Err(Error::invalid(format!(
                "Part \"{}\": a code is read, not checked.",
                part.name
            )));
        }
    }
    let mut ids = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for check in &part.checks {
        let name = check.name.trim();
        let say = |what: &str| {
            Error::invalid(format!(
                "Part \"{}\", check \"{}\": {what}",
                part.name, check.name
            ))
        };
        if check.id == 0 || ids.contains(&check.id) {
            return Err(say("every check needs its own number above 0."));
        }
        ids.push(check.id);
        if name.is_empty() {
            return Err(Error::invalid(format!(
                "Part \"{}\": give every check a name.",
                part.name
            )));
        }
        if names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return Err(say("another check has this name."));
        }
        names.push(name.to_string());
        if let (Some(min), Some(max)) = (check.min, check.max) {
            if min > max {
                return Err(say("its smallest value is above its largest."));
            }
        }
        if [check.min, check.max]
            .iter()
            .flatten()
            .any(|v| !v.is_finite())
        {
            return Err(say("its limits must be numbers."));
        }
        if external {
            return Err(say(
                "parts found by an external detector are not checked by the app.",
            ));
        }
        let on_sample = !matches!(check.kind, CheckKind::Width | CheckKind::Length);
        if on_sample && !by_shape {
            return Err(say(
                "it is drawn on the part's outline: find the part by its shape to check it.",
            ));
        }
        if !on_sample && by_shape {
            return Err(say(
                "a part found by its shape keeps the size it was taught with: measure it with a distance.",
            ));
        }
        let fine = |r: &VisionRegion| {
            [r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite())
                && r.width >= 4.0
                && r.height >= 4.0
        };
        let ok = match &check.kind {
            CheckKind::Width | CheckKind::Length => true,
            CheckKind::Distance { from, to } => {
                from.iter().chain(to).all(|v| v.is_finite())
                    && (from[0] - to[0]).hypot(from[1] - to[1]) >= 3.0
            }
            CheckKind::Circle { area, max_offset } => {
                fine(area) && max_offset.is_none_or(|m| m.is_finite() && m >= 0.0)
            }
            CheckKind::Present { area } => fine(area),
            CheckKind::Compare { area, threshold } => {
                area.as_ref().is_none_or(fine) && threshold.is_finite() && *threshold > 0.0
            }
        };
        if !ok {
            return Err(say("draw it again on the part, a little larger."));
        }
    }
    Ok(())
}

/// The checks of a part found by colour or brightness: its width and length, measured in
/// mm through `mapping` when there is one.
pub fn check_size(
    part: &VisionPart,
    found: &FoundPart,
    mapping: Option<&Mapping>,
) -> Vec<CheckResult> {
    let at = [found.u, found.v];
    let angle = found.angle.unwrap_or(0.0);
    let measure = |pixels: f64, degrees: f64| match mapping {
        Some(m) => m.length_mm(at, degrees, pixels),
        None => pixels,
    };
    part.checks
        .iter()
        .filter(|c| c.enabled)
        .filter_map(|check| {
            let value = match check.kind {
                CheckKind::Width => measure(found.width, angle + 90.0),
                CheckKind::Length => measure(found.length, angle),
                _ => return None,
            };
            let mut result = blank(check, length_unit(mapping));
            judge(check, &mut result, value);
            Some(result)
        })
        .collect()
}

/// The part found, with the outcome of its checks.
pub fn passed(found: &mut FoundPart, results: Vec<CheckResult>) {
    if results.is_empty() {
        return;
    }
    found.pass = Some(results.iter().all(|r| r.fail.is_none()));
    found.checks = results;
}

fn blank(check: &PartCheck, unit: CheckUnit) -> CheckResult {
    CheckResult {
        check: check.id,
        name: check.name.clone(),
        value: None,
        unit,
        fail: None,
        points: Vec::new(),
        radius: None,
        spots: Vec::new(),
    }
}

/// Set the value and whether it is within the check's limits.
fn judge(check: &PartCheck, result: &mut CheckResult, value: f64) {
    let value = (value * 1000.0).round() / 1000.0;
    result.value = Some(value);
    result.fail = if check.min.is_some_and(|min| value < min) {
        Some(CheckFail::Low)
    } else if check.max.is_some_and(|max| value > max) {
        Some(CheckFail::High)
    } else {
        None
    };
}

fn length_unit(mapping: Option<&Mapping>) -> CheckUnit {
    if mapping.is_some() {
        CheckUnit::Mm
    } else {
        CheckUnit::Px
    }
}

/// From frame pixel `p` to `q`: mm through `mapping`, else pixels.
fn length(mapping: Option<&Mapping>, p: [f64; 2], q: [f64; 2]) -> f64 {
    match mapping {
        Some(m) => {
            let (a, b) = (m.apply(p), m.apply(q));
            (a[0] - b[0]).hypot(a[1] - b[1])
        }
        None => (p[0] - q[0]).hypot(p[1] - q[1]),
    }
}

/// The centre and radius of the circle inside an area.
fn round_area(area: &VisionRegion) -> ([f64; 2], f64) {
    (
        [area.x + area.width / 2.0, area.y + area.height / 2.0],
        area.width.min(area.height) / 2.0,
    )
}

fn corners(area: &VisionRegion) -> [[f64; 2]; 4] {
    let (x0, y0, x1, y1) = (area.x, area.y, area.x + area.width, area.y + area.height);
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn contains(area: &VisionRegion, (x, y): (f64, f64)) -> bool {
    x >= area.x && y >= area.y && x < area.x + area.width && y < area.y + area.height
}

/// The frame's grey at frame pixel `p`, averaged over what one sample pixel covers when it
/// covers more than one frame pixel.
fn read_as_sample(picture: &Gray, pose: &Pose, p: [f64; 2]) -> Option<f32> {
    if pose.k < 1.5 {
        return picture.read(p[0], p[1]);
    }
    let d = pose.k / 4.0;
    let mut sum = 0.0;
    for (ox, oy) in [(-d, -d), (d, -d), (-d, d), (d, d)] {
        sum += picture.read(p[0] + ox, p[1] + oy)?;
    }
    Some(sum / 4.0)
}

/// How alike two sets of grey levels are, 0–100 %: their correlation, so a lamp brighter
/// or dimmer does not matter. An area plain on the sample is judged by its brightness.
fn likeness(ours: &[f32], theirs: &[f32]) -> f64 {
    let n = ours.len() as f64;
    let mean = |v: &[f32]| v.iter().map(|&x| x as f64).sum::<f64>() / n;
    let (ma, mb) = (mean(ours), mean(theirs));
    let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
    for (&a, &b) in ours.iter().zip(theirs) {
        let (a, b) = (a as f64 - ma, b as f64 - mb);
        sab += a * b;
        saa += a * a;
        sbb += b * b;
    }
    let (sa, sb) = ((saa / n).sqrt(), (sbb / n).sqrt());
    if sa < 3.0 {
        // Plain on the sample: alike while it stays plain and about as bright.
        let plain = (1.0 - (sb - sa).max(0.0) / 20.0).clamp(0.0, 1.0);
        let bright = (1.0 - (mb - ma).abs() / 50.0).clamp(0.0, 1.0);
        return 100.0 * plain.min(bright);
    }
    if sb < 1e-6 {
        return 0.0;
    }
    100.0 * (sab / (saa.sqrt() * sbb.sqrt())).max(0.0)
}

/// The sample pixels that are the part: inside its outline, not left out. The outline's
/// edges close it; whatever the table around the box reaches without crossing an edge is
/// not the part. When the outline does not close, the whole box (without what is left out).
fn part_inside(sample: &Gray, model: &ShapeModel) -> Vec<bool> {
    let (w, h) = (sample.w, sample.h);
    let grad = Grad::of(sample);
    let threshold = (model.contrast as f32 * 0.8).max(4.0);
    let in_area = |x: usize, y: usize| contains(&model.area, (x as f64, y as f64));
    let left_out = |x: usize, y: usize| {
        model
            .ignore
            .iter()
            .any(|r| contains(r, (x as f64, y as f64)))
    };
    let in_box = |x: usize, y: usize| in_area(x, y) && !left_out(x, y);
    let mut wall = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            if grad.mag(y * w + x) >= threshold {
                // A wall two pixels thick, so a gap in a faint edge does not let the table in.
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (xx, yy) = ((x + dx).min(w - 1), (y + dy).min(h - 1));
                    wall[yy * w + xx] = true;
                }
            }
        }
    }
    // Flood the table in from the border of the box (what is left out is not a way in: it
    // may lie on the part).
    let mut outside = vec![false; w * h];
    let mut stack = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !in_area(x, y) {
                outside[i] = true;
                continue;
            }
            let border = x == 0
                || y == 0
                || x + 1 == w
                || y + 1 == h
                || !in_area(x - 1, y)
                || !in_area(x + 1, y)
                || !in_area(x, y - 1)
                || !in_area(x, y + 1);
            if border && !wall[i] {
                outside[i] = true;
                stack.push((x, y));
            }
        }
    }
    while let Some((x, y)) = stack.pop() {
        let mut visit = |xx: usize, yy: usize| {
            let i = yy * w + xx;
            if !outside[i] && !wall[i] {
                outside[i] = true;
                stack.push((xx, yy));
            }
        };
        if x > 0 {
            visit(x - 1, y);
        }
        if y > 0 {
            visit(x, y - 1);
        }
        if x + 1 < w {
            visit(x + 1, y);
        }
        if y + 1 < h {
            visit(x, y + 1);
        }
    }
    let mut inside: Vec<bool> = (0..w * h)
        .map(|i| !outside[i] && in_box(i % w, i / w))
        .collect();
    let box_pixels = (0..w * h).filter(|&i| in_box(i % w, i / w)).count();
    if inside.iter().filter(|&&b| b).count() * 30 < box_pixels {
        inside = (0..w * h).map(|i| in_box(i % w, i / w)).collect();
    }
    // Off its own border by two pixels: there the table may show beside it.
    for _ in 0..2 {
        inside = erode(&inside, w, h);
    }
    inside
}

fn erode(mask: &[bool], w: usize, h: usize) -> Vec<bool> {
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            mask[i]
                && x > 0
                && y > 0
                && x + 1 < w
                && y + 1 < h
                && mask[i - 1]
                && mask[i + 1]
                && mask[i - w]
                && mask[i + w]
        })
        .collect()
}

/// How much a pixel may differ from the sample because it lies on an edge: a part laid on
/// its sample to a fraction of a pixel still shifts a sharp edge a little.
fn edge_allowance(sample: &Gray) -> Vec<f32> {
    let (w, h) = (sample.w, sample.h);
    let grad = Grad::of(sample);
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut m = 0f32;
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    m = m.max(grad.mag(yy * w + xx));
                }
            }
            out[y * w + x] = 0.6 * m;
        }
    }
    out
}

/// The groups of touching `true` pixels: size, and the sums of x and of y.
fn components(mask: &[bool], w: usize, h: usize) -> Vec<(usize, f64, f64)> {
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !mask[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut n, mut sx, mut sy) = (0usize, 0.0, 0.0);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            n += 1;
            sx += x as f64;
            sy += y as f64;
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    let j = yy * w + xx;
                    if mask[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        out.push((n, sx, sy));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calib;
    use crate::detect::{self, Window};
    use crate::frame::Frame;
    use crate::scene::{Plate, Scene};
    use crate::shape;
    use deltax_contract::{Finder, JobOutput, VisionJob};

    /// A job finding the plates of the checking practice by the outline of a good one, with
    /// a length, a hole, the mark and the surface checked, in pixels.
    fn plates(scene: &Scene, frame: &Frame) -> VisionJob {
        let good = *scene.items.iter().find(|i| i.kind == "Good").unwrap();
        let [u, v] = scene.to_pixel(good.x, good.y);
        let half = good.shape.reach() / scene.mm_per_px + 8.0;
        let window = Window {
            x0: (u - half) as u32,
            y0: (v - half).max(0.0) as u32,
            x1: (u + half) as u32,
            y1: (v + half) as u32,
        };
        let taught = shape::teach(frame, window, &[]).unwrap();
        let model = taught.model;
        let crop = [
            window.x0 as f64 - model.area.x,
            window.y0 as f64 - model.area.y,
        ];
        let at = |along: f64, across: f64| {
            let (s, c) = good.angle.to_radians().sin_cos();
            let [u, v] = scene.to_pixel(
                good.x + along * c - across * s,
                good.y + along * s + across * c,
            );
            [u - crop[0], v - crop[1]]
        };
        let square = |along: f64, side: f64| {
            let [x, y] = at(along, 0.0);
            let h = side / 2.0 / scene.mm_per_px;
            VisionRegion {
                x: x - h,
                y: y - h,
                width: 2.0 * h,
                height: 2.0 * h,
            }
        };
        let px = 1.0 / scene.mm_per_px;
        let check = |id, name: &str, kind, min: Option<f64>, max: Option<f64>| PartCheck {
            id,
            name: name.into(),
            kind,
            min,
            max,
            enabled: true,
        };
        let checks = vec![
            check(
                1,
                "Length",
                CheckKind::Distance {
                    from: at(-24.0, -7.0),
                    to: at(24.0, -7.0),
                },
                Some(39.5 * px),
                Some(40.5 * px),
            ),
            check(
                2,
                "Hole",
                CheckKind::Circle {
                    area: square(Plate::HOLE_AT, 13.0),
                    max_offset: Some(2.0),
                },
                Some(7.6 * px),
                Some(8.4 * px),
            ),
            check(
                3,
                "Mark",
                CheckKind::Present {
                    area: square(-Plate::HOLE_AT, 9.0),
                },
                Some(70.0),
                None,
            ),
            check(
                4,
                "Surface",
                CheckKind::Compare {
                    area: None,
                    threshold: 40.0,
                },
                None,
                Some(5.0),
            ),
        ];
        VisionJob {
            name: "Plates".into(),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput::default(),
            parts: vec![VisionPart {
                id: 1,
                name: "Plate".into(),
                color: "#ffffff".into(),
                finder: Finder::Shape { min_score: 0.6 },
                width: taught.width,
                length: taught.length,
                tolerance: 0.3,
                enabled: true,
                model: Some(model),
                checks,
                ..VisionPart::default()
            }],
            ..VisionJob::default()
        }
    }

    fn good_and_bad(scene: &Scene, found: &[FoundPart]) -> (usize, usize) {
        let mut out = (0, 0);
        for item in &scene.items {
            let [u, v] = scene.to_pixel(item.x, item.y);
            let part = found
                .iter()
                .find(|p| {
                    let [x, y] = p.box_centre.unwrap_or([p.u, p.v]);
                    (x - u).hypot(y - v) < 10.0
                })
                .unwrap_or_else(|| panic!("{} not found", item.kind));
            let good = item.kind == "Good";
            assert_eq!(part.pass, Some(good), "{}: {:#?}", item.kind, part.checks);
            if good {
                out.0 += 1;
            } else {
                out.1 += 1;
            }
        }
        out
    }

    #[test]
    fn checks_in_pixels_tell_good_plates_from_bad_ones() {
        let scene = Scene::checks();
        let frame = scene.render(None);
        let job = plates(&scene, &frame);
        let found = detect::find(&frame, &job, None);
        assert_eq!(good_and_bad(&scene, &found), (4, 5));
        let unit = found[0].checks[0].unit;
        assert_eq!(
            unit,
            CheckUnit::Px,
            "without a calibration lengths are pixels"
        );
    }

    #[test]
    fn a_dimmer_lamp_fails_no_good_plate() {
        let scene = Scene::checks();
        let frame = scene.render(None);
        let job = plates(&scene, &frame);
        let mut dim = frame.clone();
        for y in 0..dim.height {
            for x in 0..dim.width {
                let p = dim.pixel(x, y);
                dim.set(x, y, p.map(|c| (c as f64 * 0.7 + 12.0) as u8));
            }
        }
        let found = detect::find(&dim, &job, None);
        assert_eq!(good_and_bad(&scene, &found), (4, 5));
    }

    #[test]
    fn width_and_length_are_checked_on_parts_found_by_colour() {
        let scene = Scene::new();
        let frame = scene.render(None);
        let mapping = calib::mapping(&scene.calibration()).unwrap();
        let bar = |min_w: f64, max_w: f64| VisionPart {
            id: 1,
            name: "Blue bar".into(),
            color: "#2c60ce".into(),
            finder: Finder::Color {
                hue: 220.0,
                hue_tolerance: 20.0,
                saturation_min: 0.4,
                value_min: 0.3,
            },
            width: 12.0 / scene.mm_per_px,
            length: 32.0 / scene.mm_per_px,
            tolerance: 0.3,
            enabled: true,
            checks: vec![
                PartCheck {
                    id: 1,
                    name: "Width".into(),
                    kind: CheckKind::Width,
                    min: Some(min_w),
                    max: Some(max_w),
                    enabled: true,
                },
                PartCheck {
                    id: 2,
                    name: "Length".into(),
                    kind: CheckKind::Length,
                    min: Some(31.0),
                    max: Some(33.0),
                    enabled: true,
                },
            ],
            ..VisionPart::default()
        };
        let job = |part| VisionJob {
            name: "Bars".into(),
            image_size: Some([frame.width, frame.height]),
            parts: vec![part],
            ..VisionJob::default()
        };
        // A blob is as wide as the pixels its edge touches: a pixel or two more than the
        // part.
        let found = detect::find(&frame, &job(bar(11.4, 12.6)), Some(&mapping));
        assert_eq!(found.len(), 3, "{found:?}");
        for part in &found {
            assert_eq!(part.pass, Some(true), "{:?}", part.checks);
            let width = part.checks[0].value.unwrap();
            assert!((width - 12.0).abs() < 0.6, "width {width}");
            assert_eq!(part.checks[0].unit, CheckUnit::Mm);
        }
        // Narrower limits than the bars: every one too wide.
        let found = detect::find(&frame, &job(bar(10.0, 11.0)), Some(&mapping));
        assert!(found
            .iter()
            .all(|p| p.pass == Some(false) && p.checks[0].fail == Some(CheckFail::High)));
    }

    #[test]
    fn a_circle_is_fitted_to_a_fraction_of_a_pixel() {
        let (w, h) = (120, 120);
        let mut gray = Gray {
            w,
            h,
            px: vec![200.0; w * h],
        };
        let (cx, cy, r) = (61.3, 58.7, 21.4);
        for y in 0..h {
            for x in 0..w {
                // Covered share of each pixel, for a smooth edge.
                let mut inside = 0.0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let (px, py) = (
                            x as f64 + (sx as f64 + 0.5) / 4.0 - 0.5,
                            y as f64 + (sy as f64 + 0.5) / 4.0 - 0.5,
                        );
                        if (px - cx).hypot(py - cy) < r {
                            inside += 1.0 / 16.0;
                        }
                    }
                }
                gray.px[y * w + x] = (200.0 - 140.0 * inside) as f32;
            }
        }
        let (c, radius) = circle_in(&gray, [60.0, 60.0], 32.0).unwrap();
        assert!((c[0] - cx).abs() < 0.1 && (c[1] - cy).abs() < 0.1, "{c:?}");
        assert!((radius - r).abs() < 0.15, "{radius}");
        // A plain area has none.
        let plain = Gray {
            w,
            h,
            px: vec![120.0; w * h],
        };
        assert!(circle_in(&plain, [60.0, 60.0], 32.0).is_none());
    }
}

#[cfg(test)]
mod validation {
    use super::*;

    fn part(finder: Finder, kind: CheckKind, name: &str) -> VisionPart {
        VisionPart {
            id: 1,
            name: "P".into(),
            finder,
            checks: vec![PartCheck {
                id: 1,
                name: name.into(),
                kind,
                min: None,
                max: None,
                enabled: true,
            }],
            ..VisionPart::default()
        }
    }

    #[test]
    fn a_check_that_cannot_be_measured_is_refused() {
        let shape = Finder::Shape { min_score: 0.7 };
        let look = Finder::Brightness {
            brighter: true,
            threshold: 0.5,
        };
        let line = CheckKind::Distance {
            from: [0.0, 0.0],
            to: [20.0, 0.0],
        };
        assert!(validate(&part(shape.clone(), line.clone(), "Length")).is_ok());
        assert!(validate(&part(look.clone(), line, "Length")).is_err());
        assert!(validate(&part(shape.clone(), CheckKind::Width, "Width")).is_err());
        assert!(validate(&part(look.clone(), CheckKind::Width, "Width")).is_ok());
        assert!(validate(&part(look.clone(), CheckKind::Width, "  ")).is_err());
        let tiny = CheckKind::Distance {
            from: [3.0, 3.0],
            to: [4.0, 3.0],
        };
        assert!(validate(&part(shape.clone(), tiny, "Gap")).is_err());
        let mut two = part(look.clone(), CheckKind::Width, "Size");
        two.checks.push(PartCheck {
            id: 2,
            name: "size".into(),
            ..two.checks[0].clone()
        });
        assert!(validate(&two).is_err(), "two checks with one name");
        let mut upside = part(look.clone(), CheckKind::Width, "Width");
        upside.checks[0].min = Some(5.0);
        upside.checks[0].max = Some(4.0);
        assert!(validate(&upside).is_err());
    }
}
