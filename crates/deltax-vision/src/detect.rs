//! Finding parts in a picture: a mask per part (colour or brightness), the connected blobs
//! of that mask, and the blobs whose size fits the part.
//!
//! Everything here is in pixels of the frame, except the size check on a calibrated camera
//! of a part whose size in mm is known (taught on it, or measured where it was taught): that
//! one is in mm, so a part far from a tilted camera, which looks smaller, is still the right
//! size. Robot coordinates are added by the service from the
//! camera's calibration.

use crate::calib::Mapping;
use crate::frame::{hsv, hue_distance, luma, Frame};
use crate::inspect;
use crate::shape;
use deltax_contract::{
    CodeKind, Finder, FoundPart, PartShape, Unclear, VisionJob, VisionPart, VisionRegion,
};

/// One connected area of a mask.
#[derive(Clone, Debug, PartialEq)]
pub struct Blob {
    /// Number of pixels.
    pub area: f64,
    pub cx: f64,
    pub cy: f64,
    /// Short and long side of the box along its main direction.
    pub width: f64,
    pub length: f64,
    /// Direction of the long side, degrees (−90, 90], counter-clockwise as seen on screen.
    pub angle: f64,
    /// Looks like a disc.
    pub round: bool,
    pub min_x: u32,
    pub min_y: u32,
    pub max_x: u32,
    pub max_y: u32,
}

/// The rectangle of the frame that is looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub x0: u32,
    pub y0: u32,
    /// Exclusive.
    pub x1: u32,
    pub y1: u32,
}

impl Window {
    pub fn whole(frame: &Frame) -> Self {
        Self {
            x0: 0,
            y0: 0,
            x1: frame.width,
            y1: frame.height,
        }
    }

    /// `region` (in pixels of an image `scale` times smaller than the frame) cut to the frame.
    pub fn of(frame: &Frame, region: Option<&VisionRegion>, scale: f64) -> Self {
        let Some(r) = region else {
            return Self::whole(frame);
        };
        let clamp = |v: f64, max: u32| v.round().clamp(0.0, max as f64) as u32;
        let x0 = clamp(r.x * scale, frame.width);
        let y0 = clamp(r.y * scale, frame.height);
        let x1 = clamp((r.x + r.width) * scale, frame.width);
        let y1 = clamp((r.y + r.height) * scale, frame.height);
        if x1 <= x0 + 1 || y1 <= y0 + 1 {
            return Self::whole(frame);
        }
        Self { x0, y0, x1, y1 }
    }

    pub fn width(&self) -> usize {
        (self.x1 - self.x0) as usize
    }

    pub fn height(&self) -> usize {
        (self.y1 - self.y0) as usize
    }
}

/// How much bigger the frame is than the image the job was taught on.
pub fn job_scale(frame: &Frame, job: &VisionJob) -> f64 {
    match job.image_size {
        Some([w, _]) if w > 0 => frame.width as f64 / w as f64,
        _ => 1.0,
    }
}

#[inline]
pub fn matches(finder: &Finder, pixel: [u8; 3]) -> bool {
    match *finder {
        Finder::Color {
            hue,
            hue_tolerance,
            saturation_min,
            value_min,
        } => {
            let (h, s, v) = hsv(pixel);
            s >= saturation_min && v >= value_min && hue_distance(h, hue) <= hue_tolerance
        }
        Finder::Brightness {
            brighter,
            threshold,
        } => {
            let level = luma(pixel) / 255.0;
            if brighter {
                level >= threshold
            } else {
                level <= threshold
            }
        }
        // Found by their outline, as codes, or by the job's external detector: not pixel by
        // pixel.
        Finder::Shape { .. }
        | Finder::Code { .. }
        | Finder::Text { .. }
        | Finder::External { .. }
        | Finder::Top => false,
    }
}

/// The pixels of `window` that `finder` accepts, with single-pixel noise smoothed away.
pub fn mask(frame: &Frame, finder: &Finder, window: Window) -> Vec<u8> {
    let (w, h) = (window.width(), window.height());
    let mut raw = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let pixel = frame.pixel(window.x0 + x as u32, window.y0 + y as u32);
            raw[y * w + x] = matches(finder, pixel) as u8;
        }
    }
    if w < 3 || h < 3 {
        return raw;
    }
    // A pixel stays (or joins) when most of its 3×3 neighbourhood agrees: removes specks
    // and closes pinholes without moving edges.
    let mut out = raw.clone();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let mut n = 0u8;
            for dy in 0..3 {
                let row = (y + dy - 1) * w + x - 1;
                n += raw[row] + raw[row + 1] + raw[row + 2];
            }
            out[y * w + x] = (n >= 5) as u8;
        }
    }
    out
}

/// The connected areas (8 neighbours) of a mask of `w × h` pixels with at least `min_area`
/// pixels. Coordinates are relative to the mask.
pub fn blobs(mask: &[u8], w: usize, h: usize, min_area: usize) -> Vec<Blob> {
    let mut seen = vec![false; mask.len()];
    let mut out = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    let mut pixels: Vec<u32> = Vec::new();
    for start in 0..mask.len() {
        if mask[start] == 0 || seen[start] {
            continue;
        }
        pixels.clear();
        stack.push(start as u32);
        seen[start] = true;
        while let Some(i) = stack.pop() {
            pixels.push(i);
            let (x, y) = ((i as usize % w) as i64, (i as usize / w) as i64);
            for dy in -1..=1i64 {
                for dx in -1..=1i64 {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let n = ny as usize * w + nx as usize;
                    if mask[n] != 0 && !seen[n] {
                        seen[n] = true;
                        stack.push(n as u32);
                    }
                }
            }
        }
        if pixels.len() >= min_area.max(1) {
            out.push(measure(&pixels, w));
        }
    }
    out
}

fn measure(pixels: &[u32], w: usize) -> Blob {
    let n = pixels.len() as f64;
    let (mut sx, mut sy) = (0.0f64, 0.0f64);
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for &i in pixels {
        let (x, y) = ((i as usize % w) as u32, (i as usize / w) as u32);
        sx += x as f64;
        sy += y as f64;
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let (cx, cy) = (sx / n, sy / n);
    let (mut uu, mut vv, mut uv) = (0.0f64, 0.0f64, 0.0f64);
    for &i in pixels {
        let (dx, dy) = ((i as usize % w) as f64 - cx, (i as usize / w) as f64 - cy);
        uu += dx * dx;
        vv += dy * dy;
        uv += dx * dy;
    }
    // Main direction, in image axes (v points down). A long shape shows it in its second
    // moments, to a fraction of a degree. A square or a disc has none there: for those the
    // tightest box around the outline decides.
    let stretch = ((uu - vv).powi(2) + 4.0 * uv * uv).sqrt() / (uu + vv).max(1e-9);
    let theta = if stretch > 0.15 {
        0.5 * (2.0 * uv).atan2(uu - vv)
    } else {
        tightest_box(pixels, w, min_y, max_y)
    };
    let (c, s) = (theta.cos(), theta.sin());
    let (mut a0, mut a1, mut b0, mut b1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for &i in pixels {
        let (dx, dy) = ((i as usize % w) as f64 - cx, (i as usize / w) as f64 - cy);
        let along = dx * c + dy * s;
        let across = -dx * s + dy * c;
        a0 = a0.min(along);
        a1 = a1.max(along);
        b0 = b0.min(across);
        b1 = b1.max(across);
    }
    // Pixel centres span one pixel less than the shape itself.
    let (mut length, mut width) = (a1 - a0 + 1.0, b1 - b0 + 1.0);
    let mut angle = -theta.to_degrees();
    if width > length {
        std::mem::swap(&mut width, &mut length);
        angle += 90.0;
    }
    let fill = n / (width * length);
    let round = width / length >= 0.82 && (0.68..=0.88).contains(&fill);
    Blob {
        area: n,
        cx,
        cy,
        width,
        length,
        angle: fold_angle(angle),
        round,
        min_x,
        min_y,
        max_x,
        max_y,
    }
}

/// The direction (radians, 0–90°) of the smallest box around the blob.
fn tightest_box(pixels: &[u32], w: usize, min_y: u32, max_y: u32) -> f64 {
    // The first and last pixel of every row are enough to know the outline.
    let rows = (max_y - min_y + 1) as usize;
    let mut ends = vec![(u32::MAX, 0u32); rows];
    for &i in pixels {
        let (x, y) = ((i as usize % w) as u32, (i as usize / w) as u32);
        let row = &mut ends[(y - min_y) as usize];
        row.0 = row.0.min(x);
        row.1 = row.1.max(x);
    }
    let outline: Vec<(f64, f64)> = ends
        .iter()
        .enumerate()
        .filter(|(_, e)| e.0 <= e.1)
        .flat_map(|(row, e)| {
            let y = (min_y as usize + row) as f64;
            [(e.0 as f64, y), (e.1 as f64, y)]
        })
        .collect();
    let area = |theta: f64| {
        let (c, s) = (theta.cos(), theta.sin());
        let (mut a0, mut a1, mut b0, mut b1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for &(x, y) in &outline {
            let (along, across) = (x * c + y * s, -x * s + y * c);
            a0 = a0.min(along);
            a1 = a1.max(along);
            b0 = b0.min(across);
            b1 = b1.max(across);
        }
        (a1 - a0 + 1.0) * (b1 - b0 + 1.0)
    };
    let best = |candidates: &mut dyn Iterator<Item = f64>| {
        candidates
            .map(|degrees| (area(degrees.to_radians()), degrees))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(0.0, |(_, degrees)| degrees)
    };
    let coarse = best(&mut (0..90).map(|k| k as f64));
    best(&mut (-10..=10).map(|k| coarse + k as f64 * 0.1)).to_radians()
}

/// An axis direction folded into (−90, 90].
pub fn fold_angle(degrees: f64) -> f64 {
    let mut a = degrees.rem_euclid(180.0);
    if a > 90.0 {
        a -= 180.0;
    }
    a
}

/// The parts of `job` on `frame`, clear ones and unclear ones, without robot coordinates.
pub fn find(frame: &Frame, job: &VisionJob, mapping: Option<&Mapping>) -> Vec<FoundPart> {
    let scale = job_scale(frame, job);
    let window = Window::of(frame, job.region.as_ref(), scale);
    let prepared = prepared(frame, job, scale, None);
    let frame: &Frame = &prepared;
    // Each find with whether its part was taught by colour.
    let mut found: Vec<(FoundPart, bool)> = Vec::new();
    let own = |p: &&VisionPart| p.enabled && !matches!(p.finder, Finder::External { .. });
    // The picture in grey, for the checks of parts found by their shape: made once.
    let mut picture: Option<shape::Gray> = None;
    // Printed codes: read once for every part that reads them, each code given to the
    // first part of its kind.
    let readers: Vec<&VisionPart> = job
        .parts
        .iter()
        .filter(own)
        .filter(|p| matches!(p.finder, Finder::Code { .. }))
        .collect();
    let mut codes = Vec::new();
    if !readers.is_empty() {
        let kinds: Vec<CodeKind> = CodeKind::ALL
            .into_iter()
            .filter(|&k| {
                readers
                    .iter()
                    .any(|p| matches!(p.finder, Finder::Code { kinds } if kinds.contains(k)))
            })
            .collect();
        let gray = shape::Gray::of(frame, window);
        for code in crate::codes::read(&gray, &kinds) {
            let Some(part) = readers
                .iter()
                .find(|p| matches!(p.finder, Finder::Code { kinds } if kinds.contains(code.kind)))
            else {
                continue;
            };
            codes.push(code_part(part, &code, window, mapping));
        }
    }
    // Printed text: each text part reads the lines of its own format.
    for part in job
        .parts
        .iter()
        .filter(own)
        .filter(|p| matches!(p.finder, Finder::Text { .. }))
    {
        let (Finder::Text { format, min_score }, Some(font)) = (&part.finder, &part.font) else {
            continue;
        };
        let font = crate::ocr::Font::of(font, scale);
        let gray = shape::Gray::of(frame, window);
        for line in crate::ocr::read(&gray, &font, format, *min_score) {
            codes.push(text_part(part, &line, window, mapping));
        }
    }
    for part in job
        .parts
        .iter()
        .filter(own)
        .filter(|p| !matches!(p.finder, Finder::Code { .. } | Finder::Text { .. }))
    {
        // A colour or an outline says more than brightness alone.
        let by_color = matches!(part.finder, Finder::Color { .. } | Finder::Shape { .. });
        let candidates = match part.finder {
            Finder::Shape { min_score } => {
                let checks = inspect::Inspector::new(part).map(|inspector| {
                    let picture =
                        picture.get_or_insert_with(|| shape::Gray::of(frame, Window::whole(frame)));
                    Checks {
                        inspector,
                        picture,
                        mapping,
                    }
                });
                find_shape(frame, part, window, scale, min_score, checks)
            }
            _ => {
                let mut parts = find_part(frame, part, window, scale, mapping, job.light.backlight);
                if part.checks.iter().any(|c| c.enabled) {
                    for p in parts.iter_mut().filter(|p| p.unclear.is_none()) {
                        let results = inspect::check_size(part, p, mapping);
                        inspect::passed(p, results);
                    }
                }
                parts
            }
        };
        for candidate in candidates {
            // Two parts may claim the same blob: the better fit keeps it.
            let near = found.iter().position(|(other, _)| {
                let reach = 0.5 * other.width.min(candidate.width);
                let ([ou, ov], [cu, cv]) = (middle(other), middle(&candidate));
                (ou - cu).hypot(ov - cv) < reach
            });
            let candidate = (candidate, by_color);
            match near {
                Some(i) if better(&candidate, &found[i]) => found[i] = candidate,
                Some(_) => {}
                None => found.push(candidate),
            }
        }
    }
    let mut all: Vec<FoundPart> = found.into_iter().map(|(part, _)| part).collect();
    all.extend(codes);
    all
}

/// A code read, as a part found: at its middle, turned the way it reads.
fn code_part(
    part: &VisionPart,
    code: &crate::codes::Code,
    window: Window,
    mapping: Option<&Mapping>,
) -> FoundPart {
    let shift = |p: [f64; 2]| [p[0] + window.x0 as f64, p[1] + window.y0 as f64];
    let corners = code.corners.map(shift);
    let [u, v] = shift(code.centre());
    let (along, across) = code.size();
    let angle = code.angle();
    let mut found = FoundPart {
        part: part.id,
        name: part.name.clone(),
        u,
        v,
        width: along.min(across),
        length: along.max(across),
        angle: Some(angle),
        angle_period: Some(360.0),
        score: 1.0,
        confidence: 1.0,
        text: Some(code.text.clone()),
        code: Some(code.kind),
        corners: Some(corners),
        ..Default::default()
    };
    if let Some(m) = mapping {
        // On the table: the corners where the robot sees them.
        let [a, b, _, d] = corners.map(|p| m.apply(p));
        let (top, side) = (
            (b[0] - a[0]).hypot(b[1] - a[1]),
            (d[0] - a[0]).hypot(d[1] - a[1]),
        );
        let [x, y] = m.apply([u, v]);
        found.x = Some(x);
        found.y = Some(y);
        found.width_mm = Some(top.min(side));
        found.length_mm = Some(top.max(side));
        found.angle_robot = Some((b[1] - a[1]).atan2(b[0] - a[0]).to_degrees());
    }
    found
}

/// A line of text read, as a part found: at its middle, turned the way it reads.
fn text_part(
    part: &VisionPart,
    line: &crate::ocr::Line,
    window: Window,
    mapping: Option<&Mapping>,
) -> FoundPart {
    let as_code = crate::codes::Code {
        kind: CodeKind::Qr,
        text: line.text.clone(),
        corners: line.corners,
    };
    let mut found = code_part(part, &as_code, window, mapping);
    found.code = None;
    found.score = line.score;
    found.confidence = line.score;
    found
}

/// The middle of a find's box (its pick point may be elsewhere).
fn middle(part: &FoundPart) -> [f64; 2] {
    part.box_centre.unwrap_or([part.u, part.v])
}

/// Of two finds on one blob: a clear one before an unclear one; then a part taught by its
/// colour before one taught by brightness (a red part is also bright, a bright part is not
/// red); then the closer size.
fn better(a: &(FoundPart, bool), b: &(FoundPart, bool)) -> bool {
    match (a.0.unclear.is_some(), b.0.unclear.is_some()) {
        (false, true) => true,
        (true, false) => false,
        _ if a.1 != b.1 => a.1,
        _ => a.0.score > b.0.score,
    }
}

/// What checking the parts of a kind found by their shape needs.
pub struct Checks<'a> {
    pub inspector: inspect::Inspector<'a>,
    /// The frame in grey.
    pub picture: &'a shape::Gray,
    pub mapping: Option<&'a Mapping>,
}

/// The parts like `part` (found by its outline) inside `window`, each checked when `checks`
/// is given. A part whose outline runs out of the window is unclear: what is outside was
/// not seen, so it is not checked either.
pub fn find_shape(
    frame: &Frame,
    part: &VisionPart,
    window: Window,
    scale: f64,
    min_score: f64,
    checks: Option<Checks>,
) -> Vec<FoundPart> {
    let Some(model) = &part.model else {
        return Vec::new();
    };
    // A damaged sample is refused when the job is saved; one that slipped through finds
    // nothing rather than stopping the others.
    let Ok(prepared) = shape::Prepared::new(model, model.pixel * scale) else {
        return Vec::new();
    };
    let period = (model.turns > 0).then(|| 360.0 / model.turns as f64);
    shape::search(frame, window, &prepared, min_score)
        .into_iter()
        .map(|m| {
            let pick = prepared.pick_at(&m);
            let mut found = FoundPart {
                part: part.id,
                name: part.name.clone(),
                u: pick.map_or(m.u, |p| p[0]),
                v: pick.map_or(m.v, |p| p[1]),
                box_centre: pick.map(|_| [m.u, m.v]),
                width: part.width * scale,
                length: part.length * scale,
                angle: period.map(|p| shape::fold(model.angle + m.turn, p)),
                angle_period: period,
                score: m.score,
                unclear: m.cut.then_some(Unclear::AtEdge),
                ..FoundPart::default()
            };
            if let (Some(checks), false) = (&checks, m.cut) {
                let pose = inspect::Pose::new(&m, model, scale);
                let results = checks
                    .inspector
                    .check_shape(checks.picture, &pose, checks.mapping);
                inspect::passed(&mut found, results);
            }
            found
        })
        .collect()
}

/// Short and long side in mm of `blob` (in `window`) through `mapping`.
pub fn blob_mm(blob: &Blob, window: Window, mapping: &Mapping) -> (f64, f64) {
    let at = [blob.cx + window.x0 as f64, blob.cy + window.y0 as f64];
    let a = mapping.length_mm(at, blob.angle, blob.length);
    let b = mapping.length_mm(at, blob.angle + 90.0, blob.width);
    (a.min(b), a.max(b))
}

/// A part's short and long side in mm: as taught on a calibrated camera, else its pixel size
/// measured through `mapping` where it was taught (`scale`: frame pixels per job pixel).
/// `None` for a part with neither: its size stays in pixels.
pub fn part_mm(part: &VisionPart, scale: f64, mapping: &Mapping) -> Option<[f64; 2]> {
    let size = match (part.size_mm, part.taught_at) {
        (Some(size), _) => size,
        (None, Some(at)) => {
            let p = [at.u * scale, at.v * scale];
            let a = mapping.length_mm(p, at.angle, part.length * scale);
            let b = mapping.length_mm(p, at.angle + 90.0, part.width * scale);
            [a.min(b), a.max(b)]
        }
        (None, None) => return None,
    };
    size.iter()
        .all(|s| s.is_finite() && *s > 0.0)
        .then_some(size)
}

/// The picture parts are looked for in: with the job's `light.glare`, small burnt-out spots
/// (reflections, smaller than a quarter of the smallest part, or of `sample` pixels) filled
/// in from what surrounds them.
pub fn prepared<'a>(
    frame: &'a Frame,
    job: &VisionJob,
    scale: f64,
    sample: Option<f64>,
) -> std::borrow::Cow<'a, Frame> {
    if !job.light.glare {
        return std::borrow::Cow::Borrowed(frame);
    }
    let smallest = job
        .parts
        .iter()
        .filter(|p| p.enabled && p.width > 0.0 && p.length > 0.0)
        .map(|p| p.width * p.length * scale * scale)
        .chain(sample)
        .fold(f64::INFINITY, f64::min);
    let spot = if smallest.is_finite() {
        smallest / 4.0
    } else {
        (frame.width as f64 * frame.height as f64) / 400.0
    };
    std::borrow::Cow::Owned(crate::light::deglare(frame, spot as usize))
}

/// The blobs of one part inside `window`. With `mapping` and the part's size in mm (taught,
/// or measured where it was taught), sizes are compared in mm. With `fill`, what a blob
/// encloses is part of it (clear parts on a backlight).
pub fn find_part(
    frame: &Frame,
    part: &VisionPart,
    window: Window,
    scale: f64,
    mapping: Option<&Mapping>,
    fill: bool,
) -> Vec<FoundPart> {
    let in_px = (
        (part.width * scale).max(1.0),
        (part.length * scale).max(1.0),
    );
    let sizing = mapping.and_then(|m| part_mm(part, scale, m).map(|size| (m, size)));
    let (want_w, want_l) = match sizing {
        Some((_, [w, l])) => (w, l),
        None => in_px,
    };
    let want_area = want_w * want_l;
    let tolerance = part.tolerance.clamp(0.02, 0.95);
    let min_area = ((in_px.0 * in_px.1 * 0.05) as usize).max(12);
    let mut mask = mask(frame, &part.finder, window);
    let (w, h) = (window.width(), window.height());
    if fill || part.shape == PartShape::Marked {
        crate::light::fill_holes(&mut mask, w, h);
    }
    let mut out = Vec::new();
    for blob in blobs(&mask, w, h, min_area) {
        let (blob_w, blob_l) = match sizing {
            Some((mapping, _)) => blob_mm(&blob, window, mapping),
            None => (blob.width, blob.length),
        };
        let size_error = ((blob_w - want_w).abs() / want_w).max((blob_l - want_l).abs() / want_l);
        let box_area = blob_w * blob_l;
        // Round as it lies on the table: a disc seen by a tilted camera is an ellipse on
        // screen, flatter towards the far side. With a calibration it is judged in mm.
        let fill = blob.area / (blob.width * blob.length).max(1.0);
        let round = match mapping {
            Some(mapping) => {
                let (w, l) = match sizing {
                    Some(_) => (blob_w, blob_l),
                    None => blob_mm(&blob, window, mapping),
                };
                w / l >= 0.82 && (0.68..=0.88).contains(&fill)
            }
            None => blob.round,
        };
        let at_edge = blob.min_x == 0
            || blob.min_y == 0
            || blob.max_x as usize + 1 >= w
            || blob.max_y as usize + 1 >= h;
        let shape_ok = part.shape != PartShape::Circle || round;
        let too_big_from = want_area * (1.0 + tolerance) * (1.0 + tolerance);
        // A blob the edge cuts is never a clear part, even when what is left still looks
        // the right size: its centre is off by what is missing (a part riding into view).
        let unclear = if at_edge && box_area >= want_area * 0.3 && box_area <= too_big_from {
            Some(Unclear::AtEdge)
        } else if box_area > too_big_from && box_area <= want_area * 8.0 {
            Some(Unclear::TooBig)
        } else if at_edge {
            continue;
        } else if size_error <= tolerance && shape_ok {
            None
        } else {
            continue;
        };
        let round = round && unclear.is_none();
        let marked = part.shape == PartShape::Marked;
        let direction = if marked {
            if unclear.is_some() || fill < 0.89 || blob.length < 1.35 * blob.width {
                continue;
            }
            let Some(angle) = marked_direction(frame, &blob, window) else {
                continue;
            };
            Some(angle)
        } else if round {
            None
        } else {
            Some(blob.angle)
        };
        out.push(FoundPart {
            part: part.id,
            name: part.name.clone(),
            u: blob.cx + window.x0 as f64,
            v: blob.cy + window.y0 as f64,
            width: blob.width,
            length: blob.length,
            // Only a round part has no direction. A square keeps the direction of one of
            // its sides: enough to draw it and to turn a gripper square to it.
            angle: direction,
            angle_period: marked.then_some(360.),
            score: (1.0 - size_error).clamp(0.0, 1.0),
            unclear,
            ..FoundPart::default()
        });
    }
    out
}

// Vote over both end patches of the measured rectangle. An ambiguous or
// missing print has no direction and must not become a track.
fn marked_direction(frame: &Frame, blob: &Blob, window: Window) -> Option<f64> {
    let (s, c) = blob.angle.to_radians().sin_cos();
    let mut votes = [0; 2];
    for (i, sign) in [-1., 1.].iter().enumerate() {
        for j in -3..=3 {
            for k in -2..=2 {
                let x = sign * blob.length * (0.30 + 0.02 * f64::from(j));
                let y = blob.width * 0.09 * f64::from(k);
                let u = (blob.cx + window.x0 as f64 + c * x + s * y).round();
                let v = (blob.cy + window.y0 as f64 - s * x + c * y).round();
                if u < 0. || v < 0. || u >= frame.width as f64 || v >= frame.height as f64 {
                    return None;
                }
                let rgb = frame.pixel(u as u32, v as u32);
                if rgb.into_iter().all(|n| n >= 200) {
                    votes[i] += 1;
                }
            }
        }
    }
    match votes {
        [0..=4, 24..=35] => Some(blob.angle),
        [24..=35, 0..=4] => Some(shape::fold(blob.angle + 180., 360.)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltax_contract::JobOutput;

    fn disc(frame: &mut Frame, cx: f64, cy: f64, r: f64, color: [u8; 3]) {
        for y in 0..frame.height {
            for x in 0..frame.width {
                if (x as f64 - cx).hypot(y as f64 - cy) <= r {
                    frame.set(x, y, color);
                }
            }
        }
    }

    fn bar(frame: &mut Frame, cx: f64, cy: f64, l: f64, w: f64, degrees: f64, color: [u8; 3]) {
        // `degrees` counter-clockwise on screen: v points down, so the sign flips.
        let (c, s) = ((-degrees).to_radians().cos(), (-degrees).to_radians().sin());
        for y in 0..frame.height {
            for x in 0..frame.width {
                let (dx, dy) = (x as f64 - cx, y as f64 - cy);
                let along = dx * c + dy * s;
                let across = -dx * s + dy * c;
                if along.abs() <= l / 2.0 && across.abs() <= w / 2.0 {
                    frame.set(x, y, color);
                }
            }
        }
    }

    const RED: Finder = Finder::Color {
        hue: 0.0,
        hue_tolerance: 20.0,
        saturation_min: 0.4,
        value_min: 0.3,
    };

    fn part(id: u32, finder: Finder, shape: PartShape, width: f64, length: f64) -> VisionPart {
        VisionPart {
            id,
            name: format!("Part {id}"),
            color: "#ff0000".into(),
            finder,
            shape,
            width,
            length,
            tolerance: 0.3,
            size_mm: None,
            taught_at: None,
            enabled: true,
            model: None,
            checks: Vec::new(),
            font: None,
            kinds: None,
        }
    }

    fn job(parts: Vec<VisionPart>) -> VisionJob {
        VisionJob {
            id: "job".into(),
            name: "Job".into(),
            camera: None,
            image_size: Some([320, 240]),
            region: None,
            parts,
            output: JobOutput::default(),
            belt: None,
            detector: None,
            light: Default::default(),
            bin: None,
            more_cameras: Vec::new(),
        }
    }

    #[test]
    fn discs_are_found_at_their_centres() {
        let mut frame = Frame::filled(320, 240, [40, 40, 40]);
        disc(&mut frame, 80.0, 60.0, 15.0, [210, 40, 30]);
        disc(&mut frame, 200.5, 150.5, 15.0, [210, 40, 30]);
        disc(&mut frame, 260.0, 60.0, 15.0, [40, 60, 200]);
        let found = find(
            &frame,
            &job(vec![part(1, RED, PartShape::Circle, 31.0, 31.0)]),
            None,
        );
        assert_eq!(found.len(), 2, "{found:?}");
        let mut centres: Vec<(f64, f64)> = found.iter().map(|f| (f.u, f.v)).collect();
        centres.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!((centres[0].0 - 80.0).abs() < 0.3 && (centres[0].1 - 60.0).abs() < 0.3);
        assert!((centres[1].0 - 200.5).abs() < 0.3 && (centres[1].1 - 150.5).abs() < 0.3);
        assert!(found
            .iter()
            .all(|f| f.angle.is_none() && f.unclear.is_none()));
        // Smoothing the mask takes the one-pixel tips off a drawn disc.
        assert!(found
            .iter()
            .all(|f| (f.width - 30.0).abs() < 1.6 && f.score > 0.9));
    }

    #[test]
    fn a_single_white_patch_resolves_the_half_turn() {
        let dark = Finder::Brightness {
            brighter: false,
            threshold: 0.4,
        };
        let job = job(vec![part(1, dark, PartShape::Marked, 40., 80.)]);
        for angle in [0_f64, 45., -45., 89., -170., 179., 180.] {
            let mut frame = Frame::filled(320, 240, [230; 3]);
            bar(&mut frame, 160., 120., 80., 40., angle, [20; 3]);
            assert!(find(&frame, &job, None).is_empty());
            let (s, c) = angle.to_radians().sin_cos();
            for side in [1., -1.] {
                bar(
                    &mut frame,
                    160. + side * c * 24.,
                    120. - side * s * 24.,
                    14.,
                    22.,
                    angle,
                    [242; 3],
                );
                let found = find(&frame, &job, None);
                if side < 0. {
                    assert!(found.is_empty());
                    continue;
                }
                assert_eq!(found.len(), 1, "{angle}");
                assert_eq!(found[0].angle_period, Some(360.));
                assert!(shape::fold(found[0].angle.unwrap() - angle, 360.).abs() < 2.);
            }
        }
    }

    #[test]
    fn a_bar_reports_the_direction_of_its_long_side() {
        for degrees in [0.0, 30.0, -45.0, 80.0] {
            let mut frame = Frame::filled(320, 240, [230, 230, 230]);
            bar(&mut frame, 160.0, 120.0, 80.0, 30.0, degrees, [20, 20, 20]);
            let dark = Finder::Brightness {
                brighter: false,
                threshold: 0.4,
            };
            let found = find(
                &frame,
                &job(vec![part(1, dark, PartShape::Any, 30.0, 80.0)]),
                None,
            );
            assert_eq!(found.len(), 1, "{degrees}: {found:?}");
            let angle = found[0].angle.expect("a bar has a direction");
            assert!(
                (fold_angle(angle - degrees)).abs() < 2.0,
                "{degrees}: {angle}"
            );
            assert!((found[0].u - 160.0).abs() < 0.6 && (found[0].v - 120.0).abs() < 0.6);
        }
    }

    #[test]
    fn a_part_taught_by_colour_keeps_its_blob_from_one_taught_by_brightness() {
        // A dark belt, a white square and a red one; "White" is taught by brightness, so it
        // sees the red square too, and its size fits the red one better than Red's does.
        let mut frame = Frame::filled(320, 240, [70, 74, 72]);
        bar(&mut frame, 90.0, 120.0, 40.0, 40.0, 0.0, [200, 200, 190]);
        bar(&mut frame, 220.0, 120.0, 36.0, 36.0, 0.0, [215, 60, 50]);
        let bright = Finder::Brightness {
            brighter: true,
            threshold: 0.35,
        };
        let parts = vec![
            part(1, bright, PartShape::Any, 37.0, 37.0),
            part(2, RED, PartShape::Any, 41.0, 41.0),
        ];
        let found = find(&frame, &job(parts), None);
        assert_eq!(found.len(), 2, "{found:?}");
        let at = |u: f64| found.iter().find(|f| (f.u - u).abs() < 3.0).unwrap().part;
        assert_eq!((at(90.0), at(220.0)), (1, 2), "{found:?}");
    }

    #[test]
    fn touching_parts_and_cut_parts_are_unclear() {
        let mut frame = Frame::filled(320, 240, [40, 40, 40]);
        // Two discs that touch read as one big blob.
        disc(&mut frame, 100.0, 100.0, 15.0, [210, 40, 30]);
        disc(&mut frame, 128.0, 100.0, 15.0, [210, 40, 30]);
        // One disc half out of the picture.
        disc(&mut frame, 318.0, 200.0, 15.0, [210, 40, 30]);
        disc(&mut frame, 220.0, 60.0, 15.0, [210, 40, 30]);
        let found = find(
            &frame,
            &job(vec![part(1, RED, PartShape::Circle, 31.0, 31.0)]),
            None,
        );
        let clear: Vec<_> = found.iter().filter(|f| f.unclear.is_none()).collect();
        assert_eq!(clear.len(), 1, "{found:?}");
        assert!(found.iter().any(|f| f.unclear == Some(Unclear::TooBig)));
        assert!(found.iter().any(|f| f.unclear == Some(Unclear::AtEdge)));
    }

    #[test]
    fn the_region_limits_the_search_and_a_bigger_frame_scales_the_job() {
        let mut frame = Frame::filled(640, 480, [40, 40, 40]);
        disc(&mut frame, 160.0, 120.0, 30.0, [210, 40, 30]);
        disc(&mut frame, 500.0, 360.0, 30.0, [210, 40, 30]);
        // Taught on a 320 × 240 image: sizes and region are in those pixels.
        let mut job = job(vec![part(1, RED, PartShape::Circle, 31.0, 31.0)]);
        assert_eq!(find(&frame, &job, None).len(), 2);
        job.region = Some(VisionRegion {
            x: 0.0,
            y: 0.0,
            width: 160.0,
            height: 240.0,
        });
        let found = find(&frame, &job, None);
        assert_eq!(found.len(), 1);
        assert!((found[0].u - 160.0).abs() < 0.5);
    }

    #[test]
    fn two_parts_do_not_both_claim_one_blob() {
        let mut frame = Frame::filled(320, 240, [40, 40, 40]);
        disc(&mut frame, 160.0, 120.0, 15.0, [210, 40, 30]);
        let bright = Finder::Brightness {
            brighter: true,
            threshold: 0.25,
        };
        let found = find(
            &frame,
            &job(vec![
                part(1, RED, PartShape::Circle, 31.0, 31.0),
                part(2, bright, PartShape::Any, 40.0, 40.0),
            ]),
            None,
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].part, 1);
    }
}
