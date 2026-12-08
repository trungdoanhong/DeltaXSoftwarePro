//! Where codes are on a picture, and reading each. A code is busy with edges where the rest
//! of a picture is not: cells of the picture full of strong edges are joined into areas;
//! in each, the dark modules (those inside the area, apart from what runs out of it) give
//! the tightest turned rectangle around the code. A QR code or a Data Matrix is then
//! sampled as a grid of every size and way round it may be, its fixed patterns pick the
//! likeliest, and the grid is read; a barcode is read along lines across its bars.

use super::{dm, linear, qr, Code, Grid};
use crate::shape::Gray;
use deltax_contract::CodeKind;

type Pt = [f64; 2];

/// Side of the cells counted for edges, pixels.
const CELL: usize = 16;
/// Share of a cell's pixels on a strong edge for it to be part of a code.
const BUSY: f64 = 0.3;
/// The smallest module read, pixels.
const MIN_MODULE: f64 = 1.3;

/// A turned rectangle around a code candidate, and the grey level between its dark and
/// light.
struct Candidate {
    corners: [Pt; 4],
    threshold: f32,
}

pub fn read(g: &Gray, kinds: &[CodeKind]) -> Vec<Code> {
    candidates(g)
        .iter()
        .filter_map(|c| read_candidate(g, c, kinds))
        .collect()
}

fn candidates(g: &Gray) -> Vec<Candidate> {
    let (w, h) = (g.w, g.h);
    if w < 3 * CELL || h < 3 * CELL {
        return Vec::new();
    }
    // Edge strength (Sobel), and how strong a strong edge is on this picture.
    let mut mag = vec![0f32; w * h];
    let mut hist = vec![0u32; 2048];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let p = |dx: isize, dy: isize| {
                g.px[(y as isize + dy) as usize * w + (x as isize + dx) as usize]
            };
            let gx = p(1, -1) + 2.0 * p(1, 0) + p(1, 1) - p(-1, -1) - 2.0 * p(-1, 0) - p(-1, 1);
            let gy = p(-1, 1) + 2.0 * p(0, 1) + p(1, 1) - p(-1, -1) - 2.0 * p(0, -1) - p(1, -1);
            let m = gx.abs() + gy.abs();
            mag[y * w + x] = m;
            hist[(m as usize).min(2047)] += 1;
        }
    }
    let total: u32 = hist.iter().sum();
    let (mut seen, mut high) = (0u32, 0usize);
    for (i, &n) in hist.iter().enumerate().rev() {
        seen += n;
        if seen as f64 >= total as f64 * 0.005 {
            high = i;
            break;
        }
    }
    let strong = (0.2 * high as f32).max(80.0);
    // Busy cells, closed so the inside of a large module does not split a code.
    let (cw, ch) = (w / CELL, h / CELL);
    let mut busy = vec![false; cw * ch];
    for cy in 0..ch {
        for cx in 0..cw {
            let mut n = 0;
            for y in cy * CELL..(cy + 1) * CELL {
                for x in cx * CELL..(cx + 1) * CELL {
                    n += (mag[y * w + x] > strong) as usize;
                }
            }
            busy[cy * cw + cx] = n as f64 >= BUSY * (CELL * CELL) as f64;
        }
    }
    let busy = erode(&dilate(&busy, cw, ch), cw, ch);
    let mut out = Vec::new();
    for cells in components(&busy, cw, ch) {
        if cells.len() < 3 {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for &(cx, cy) in &cells {
            x0 = x0.min(cx);
            y0 = y0.min(cy);
            x1 = x1.max(cx + 1);
            y1 = y1.max(cy + 1);
        }
        let grow = CELL + CELL / 2;
        let (x0, y0) = (
            (x0 * CELL).saturating_sub(grow),
            (y0 * CELL).saturating_sub(grow),
        );
        let (x1, y1) = ((x1 * CELL + grow).min(w), (y1 * CELL + grow).min(h));
        if let Some(c) = candidate_in(g, x0, y0, x1, y1) {
            out.push(c);
        }
    }
    out
}

/// The code inside the box (`x0`, `y0`)–(`x1`, `y1`): the dark that does not touch the
/// box's sides, and the tightest rectangle around it.
fn candidate_in(g: &Gray, x0: usize, y0: usize, x1: usize, y1: usize) -> Option<Candidate> {
    let (bw, bh) = (x1 - x0, y1 - y0);
    let mut hist = [0u32; 256];
    for y in y0..y1 {
        for x in x0..x1 {
            hist[g.px[y * g.w + x].clamp(0.0, 255.0) as usize] += 1;
        }
    }
    let threshold = otsu(&hist) as f32;
    let mut dark = vec![false; bw * bh];
    for y in 0..bh {
        for x in 0..bw {
            dark[y * bw + x] = g.px[(y0 + y) * g.w + x0 + x] < threshold;
        }
    }
    let mut points: Vec<Pt> = Vec::new();
    let mut count = 0;
    for blob in components(&dark, bw, bh) {
        if blob
            .iter()
            .any(|&(x, y)| x == 0 || y == 0 || x == bw - 1 || y == bh - 1)
        {
            continue;
        }
        count += blob.len();
        for &(x, y) in &blob {
            let edge = [(0isize, -1isize), (0, 1), (-1, 0), (1, 0)]
                .iter()
                .any(|&(dx, dy)| {
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    !dark[ny as usize * bw + nx as usize]
                });
            if edge {
                let (px, py) = ((x0 + x) as f64, (y0 + y) as f64);
                points.extend([
                    [px, py],
                    [px + 1.0, py],
                    [px, py + 1.0],
                    [px + 1.0, py + 1.0],
                ]);
            }
        }
    }
    if count < 30 {
        return None;
    }
    let hull = hull(points);
    let corners = min_rect(&hull)?;
    Some(Candidate { corners, threshold })
}

fn read_candidate(g: &Gray, c: &Candidate, kinds: &[CodeKind]) -> Option<Code> {
    let [p0, p1, _, p3] = c.corners;
    let (a, b) = (dist(p0, p1), dist(p0, p3));
    let square = a.min(b) / a.max(b) > 0.75;
    let want = |k: CodeKind| kinds.contains(&k);
    if square && want(CodeKind::Qr) {
        let sizes: Vec<(usize, usize)> = (1..=qr::MAX_VERSION)
            .map(|v| (qr::size(v), qr::size(v)))
            .collect();
        if let Some(code) = read_grid(g, c, &sizes, qr::likeness, qr::read, CodeKind::Qr) {
            return Some(code);
        }
    }
    if want(CodeKind::DataMatrix) {
        // A square candidate tries the square sizes, an oblong one the oblong sizes.
        let sizes: Vec<(usize, usize)> = dm::SIZES
            .iter()
            .filter(|s| s.is_square() == square)
            .map(|s| (s.rows, s.cols))
            .collect();
        if let Some(code) = read_grid(g, c, &sizes, dm::likeness, dm::read, CodeKind::DataMatrix) {
            return Some(code);
        }
    }
    let linear: Vec<CodeKind> = kinds
        .iter()
        .copied()
        .filter(|k| !matches!(k, CodeKind::Qr | CodeKind::DataMatrix))
        .collect();
    if linear.is_empty() {
        return None;
    }
    read_bars(g, c, &linear)
}

/// The four ways round a rectangle can be read: a corner, the way along its top (columns)
/// and the way down its left side (rows), never mirrored.
fn ways(corners: &[Pt; 4]) -> [(Pt, Pt, Pt); 4] {
    std::array::from_fn(|k| {
        let o = corners[k];
        let mut u = sub(corners[(k + 1) % 4], o);
        let mut v = sub(corners[(k + 3) % 4], o);
        // On a picture (y down) the top runs clockwise from the left side.
        if u[0] * v[1] - u[1] * v[0] < 0.0 {
            std::mem::swap(&mut u, &mut v);
        }
        (o, u, v)
    })
}

/// The likeliest of `sizes` (rows, columns) and ways round, read. The columns run along
/// the top: an oblong symbol only the ways round whose top is its long side, about as
/// much longer as the size is.
fn read_grid(
    g: &Gray,
    c: &Candidate,
    sizes: &[(usize, usize)],
    likeness: fn(&Grid) -> f64,
    read: fn(&Grid) -> Option<String>,
    kind: CodeKind,
) -> Option<Code> {
    let mut tries: Vec<(f64, Grid, (Pt, Pt, Pt))> = Vec::new();
    for &(rows, cols) in sizes {
        for way in ways(&c.corners) {
            let (top, side) = (dist([0.0, 0.0], way.1), dist([0.0, 0.0], way.2));
            if top / (cols as f64) < MIN_MODULE || side / (rows as f64) < MIN_MODULE {
                continue;
            }
            if rows != cols {
                let (seen, wanted) = (top / side, cols as f64 / rows as f64);
                if (seen / wanted - 1.0).abs() > 0.25 {
                    continue;
                }
            }
            let grid = sample(g, way, rows, cols, c.threshold);
            let score = likeness(&grid);
            if score >= 0.8 {
                tries.push((score, grid, way));
            }
        }
    }
    tries.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, grid, (o, u, v)) in tries.into_iter().take(6) {
        if let Some(text) = read(&grid) {
            return Some(Code {
                kind,
                text,
                corners: [o, add(o, u), add(add(o, u), v), add(o, v)],
            });
        }
    }
    None
}

/// The grid of `rows` × `cols` modules of the rectangle `o` + `u` (along the columns),
/// `v` (down the rows): each module from five points around its middle.
fn sample(g: &Gray, (o, u, v): (Pt, Pt, Pt), rows: usize, cols: usize, threshold: f32) -> Grid {
    let mut grid = Grid::oblong(rows, cols);
    let (kc, kr) = (1.0 / cols as f64, 1.0 / rows as f64);
    for r in 0..rows {
        for col in 0..cols {
            let mut sum = 0.0;
            for (dc, dr) in [(0.0, 0.0), (-0.2, 0.0), (0.2, 0.0), (0.0, -0.2), (0.0, 0.2)] {
                let (fc, fr) = ((col as f64 + 0.5 + dc) * kc, (r as f64 + 0.5 + dr) * kr);
                sum += gray_at(
                    g,
                    [o[0] + fc * u[0] + fr * v[0], o[1] + fc * u[1] + fr * v[1]],
                );
            }
            grid.set(r, col, sum / 5.0 < threshold as f64);
        }
    }
    grid
}

/// A barcode in the rectangle: lines along each side, at a few heights, both ways.
fn read_bars(g: &Gray, c: &Candidate, kinds: &[CodeKind]) -> Option<Code> {
    for (o, u, v) in [ways(&c.corners)[0], ways(&c.corners)[1]] {
        let length = dist([0.0, 0.0], u);
        let margin = (14.0 / length).max(0.15);
        for t in [0.5, 0.3, 0.7, 0.15, 0.85] {
            let at = |s: f64| [o[0] + s * u[0] + t * v[0], o[1] + s * u[1] + t * v[1]];
            let (from, to) = (at(-margin), at(1.0 + margin));
            let runs = runs_along(g, from, to, c.threshold);
            let mut back = runs.clone();
            back.reverse();
            if back.len().is_multiple_of(2) {
                back.insert(0, 0.0);
            }
            for (runs, forward) in [(runs, true), (back, false)] {
                if let Some((kind, text)) = linear::read(&runs, kinds) {
                    let corners = if forward {
                        [o, add(o, u), add(add(o, u), v), add(o, v)]
                    } else {
                        let (o2, u2) = (add(add(o, u), v), [-u[0], -u[1]]);
                        let v2 = [-v[0], -v[1]];
                        [o2, add(o2, u2), add(add(o2, u2), v2), add(o2, v2)]
                    };
                    return Some(Code {
                        kind,
                        text,
                        corners,
                    });
                }
            }
        }
    }
    None
}

/// The widths of the light and dark runs from `from` to `to`, light first (an empty light
/// run when the line starts on dark), edges placed between pixels.
fn runs_along(g: &Gray, from: Pt, to: Pt, threshold: f32) -> Vec<f64> {
    const STEP: f64 = 0.5;
    let length = dist(from, to);
    let n = (length / STEP) as usize + 1;
    let t = threshold as f64;
    let samples: Vec<f64> = (0..n)
        .map(|i| {
            let s = i as f64 / (n - 1).max(1) as f64;
            gray_at(
                g,
                [
                    from[0] + s * (to[0] - from[0]),
                    from[1] + s * (to[1] - from[1]),
                ],
            )
        })
        .collect();
    let step = length / (n - 1).max(1) as f64;
    let mut edges = vec![0.0];
    for i in 0..n.saturating_sub(1) {
        let (a, b) = (samples[i], samples[i + 1]);
        if (a < t) != (b < t) {
            edges.push((i as f64 + (t - a) / (b - a)) * step);
        }
    }
    edges.push((n - 1) as f64 * step);
    let mut runs: Vec<f64> = edges.windows(2).map(|e| e[1] - e[0]).collect();
    if samples.first().is_some_and(|&s| s < t) {
        runs.insert(0, 0.0);
    }
    runs
}

/// The grey level at a point of the picture (pixel `x` covers `x` to `x` + 1), bilinear.
fn gray_at(g: &Gray, p: Pt) -> f64 {
    let (x, y) = (p[0] - 0.5, p[1] - 0.5);
    let (x, y) = (
        x.clamp(0.0, (g.w - 1) as f64),
        y.clamp(0.0, (g.h - 1) as f64),
    );
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(g.w - 1), (y0 + 1).min(g.h - 1));
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let at = |x: usize, y: usize| g.px[y * g.w + x] as f64;
    let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
    let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// Otsu's threshold of a histogram of grey levels.
fn otsu(hist: &[u32; 256]) -> u8 {
    let total: f64 = hist.iter().map(|&n| n as f64).sum();
    let sum: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, &n)| i as f64 * n as f64)
        .sum();
    let (mut weight, mut below, mut best, mut at) = (0.0, 0.0, -1.0, 128u8);
    for (i, &n) in hist.iter().enumerate() {
        weight += n as f64;
        below += i as f64 * n as f64;
        let rest = total - weight;
        if weight == 0.0 || rest == 0.0 {
            continue;
        }
        let (m0, m1) = (below / weight, (sum - below) / rest);
        let between = weight * rest * (m0 - m1).powi(2);
        if between > best {
            best = between;
            at = i as u8;
        }
    }
    at.saturating_add(1)
}

fn dilate(map: &[bool], w: usize, h: usize) -> Vec<bool> {
    neighbourhood(map, w, h, true)
}

fn erode(map: &[bool], w: usize, h: usize) -> Vec<bool> {
    neighbourhood(map, w, h, false)
}

/// Each cell set when any (`any`) or every (`!any`) cell of its 3 × 3 neighbourhood is.
fn neighbourhood(map: &[bool], w: usize, h: usize, any: bool) -> Vec<bool> {
    let mut out = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut hit = !any;
            for ny in y.saturating_sub(1)..(y + 2).min(h) {
                for nx in x.saturating_sub(1)..(x + 2).min(w) {
                    if any {
                        hit |= map[ny * w + nx];
                    } else {
                        hit &= map[ny * w + nx];
                    }
                }
            }
            out[y * w + x] = hit;
        }
    }
    out
}

/// Groups of set cells touching each other (also at a corner).
fn components(map: &[bool], w: usize, h: usize) -> Vec<Vec<(usize, usize)>> {
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    for start in 0..w * h {
        if !map[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut group = Vec::new();
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            group.push((x, y));
            for ny in y.saturating_sub(1)..(y + 2).min(h) {
                for nx in x.saturating_sub(1)..(x + 2).min(w) {
                    let j = ny * w + nx;
                    if map[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        out.push(group);
    }
    out
}

/// The convex hull of points, anticlockwise on paper.
fn hull(mut points: Vec<Pt>) -> Vec<Pt> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let cross = |o: Pt, a: Pt, b: Pt| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lower: Vec<Pt> = Vec::new();
    for &p in &points {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<Pt> = Vec::new();
    for &p in points.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The smallest rectangle around a convex hull: one of its sides lies along a side of the
/// hull. Corners in turn round it.
fn min_rect(hull: &[Pt]) -> Option<[Pt; 4]> {
    if hull.len() < 3 {
        return None;
    }
    let mut best: Option<(f64, [Pt; 4])> = None;
    for i in 0..hull.len() {
        let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
        let len = dist(a, b);
        if len < 1e-9 {
            continue;
        }
        let d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let n = [-d[1], d[0]];
        let (mut s0, mut s1, mut t0, mut t1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in hull {
            let s = p[0] * d[0] + p[1] * d[1];
            let t = p[0] * n[0] + p[1] * n[1];
            s0 = s0.min(s);
            s1 = s1.max(s);
            t0 = t0.min(t);
            t1 = t1.max(t);
        }
        let area = (s1 - s0) * (t1 - t0);
        if best.as_ref().is_none_or(|(a, _)| area < *a) {
            let at = |s: f64, t: f64| [s * d[0] + t * n[0], s * d[1] + t * n[1]];
            best = Some((area, [at(s0, t0), at(s1, t0), at(s1, t1), at(s0, t1)]));
        }
    }
    best.map(|(_, c)| c)
}

fn dist(a: Pt, b: Pt) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture `w` × `h` of a mid-grey table with a white label holding `grid`, `module`
    /// pixels per module, its middle at `centre`, turned `turn` degrees on screen.
    fn picture(grid: &Grid, module: f64, centre: Pt, turn: f64, w: usize, h: usize) -> Gray {
        let (nc, nr) = (grid.cols as f64, grid.rows as f64);
        let quiet = 4.0;
        let (c, s) = (turn.to_radians().cos(), turn.to_radians().sin());
        let mut px = vec![60f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0.0;
                for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let (dx, dy) = (x as f64 + sx - centre[0], y as f64 + sy - centre[1]);
                    // Into the code's own axes (turned back).
                    let a = (dx * c - dy * s) / module + nc / 2.0;
                    let b = (dx * s + dy * c) / module + nr / 2.0;
                    sum += if a < -quiet || b < -quiet || a >= nc + quiet || b >= nr + quiet {
                        60.0
                    } else if a < 0.0 || b < 0.0 || a >= nc || b >= nr {
                        235.0
                    } else if grid.at(b as usize, a as usize) {
                        25.0
                    } else {
                        235.0
                    };
                }
                px[y * w + x] = (sum / 4.0) as f32;
            }
        }
        Gray { w, h, px }
    }

    #[test]
    fn qr_and_data_matrix_are_read_turned_any_way() {
        let qr = qr::make("DX-2026-0001", qr::Level::M).unwrap();
        let dm = dm::make("LOT 4471-B").unwrap();
        for turn in [0.0, 17.0, 90.0, 133.0, -61.0, 180.0] {
            for (grid, kind, text, module) in [
                (&qr, CodeKind::Qr, "DX-2026-0001", 3.0),
                (&dm, CodeKind::DataMatrix, "LOT 4471-B", 3.5),
            ] {
                let g = picture(grid, module, [100.0, 90.0], turn, 200, 180);
                let codes = read(&g, &CodeKind::ALL);
                assert_eq!(codes.len(), 1, "{kind:?} at {turn}°: {codes:?}");
                assert_eq!((codes[0].kind, codes[0].text.as_str()), (kind, text));
                let off = (codes[0].angle() - turn + 540.0).rem_euclid(360.0) - 180.0;
                assert!(
                    off.abs() < 3.0,
                    "{kind:?} at {turn}° read at {}°",
                    codes[0].angle()
                );
            }
        }
    }

    #[test]
    fn large_qr_codes_and_oblong_data_matrix_are_read() {
        // Version 23 and version 40 QR codes (105 and 177 modules), 2.6 and 2.2 pixels a
        // module.
        let long: String = (0..1000)
            .map(|i| (b'A' + (i * 11 % 26) as u8) as char)
            .collect();
        let longest: String = (0..2900)
            .map(|i| (b'a' + (i * 7 % 26) as u8) as char)
            .collect();
        for (text, module, turn, size) in [
            (long.as_str(), 2.6, 21.0, 460),
            (longest.as_str(), 2.2, -8.0, 520),
        ] {
            let grid = qr::make(text, qr::Level::L).unwrap();
            assert_eq!(grid.cols, if text.len() == 2900 { 177 } else { 105 });
            let g = picture(&grid, module, [size as f64 / 2.0; 2], turn, size, size);
            let codes = read(&g, &[CodeKind::Qr]);
            assert_eq!(codes.len(), 1, "{} modules: {codes:?}", grid.cols);
            assert_eq!(codes[0].text, text, "{} modules", grid.cols);
        }
        // Oblong Data Matrix, turned every way, read the right way round.
        for text in ["L17", "2026-12-08 L17", "SN 000123456789AB"] {
            let grid = dm::make_oblong(text).unwrap();
            for turn in [0.0, 35.0, 90.0, -120.0, 180.0] {
                let g = picture(&grid, 3.0, [110.0, 100.0], turn, 220, 200);
                let codes = read(&g, &CodeKind::ALL);
                assert_eq!(codes.len(), 1, "{text} at {turn}°: {codes:?}");
                assert_eq!(
                    (codes[0].kind, codes[0].text.as_str()),
                    (CodeKind::DataMatrix, text)
                );
                let off = (codes[0].angle() - turn + 540.0).rem_euclid(360.0) - 180.0;
                assert!(
                    off.abs() < 3.0,
                    "{text} at {turn}° read at {}°",
                    codes[0].angle()
                );
            }
        }
    }
}
