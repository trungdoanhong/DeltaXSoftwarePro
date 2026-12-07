//! Calibrating a camera onto a flat plane (a conveyor belt or a table) from ONE picture of a
//! printed chessboard.
//!
//! ```text
//!  picture ──▶ find_corners ──▶ inner corners (sub-pixel, in a fixed order)
//!                                   │
//!                                   ▼
//!                                  fit ──▶ lens (k1, k2) + matrix: undistorted pixel → board mm
//! ```
//!
//! * [`find_corners`] finds the saddle points where four squares meet (the ChESS detector of
//!   Bennett & Lasenby), links them into a grid by walking from square to square, checks
//!   that the squares between them really alternate dark and light, and sharpens each corner
//!   to a fraction of a pixel (the gradient method OpenCV's `cornerSubPix` uses).
//! * [`fit`] finds the radial lens distortion that makes the corners fall on a perfect
//!   perspective view of the board, and the 3×3 matrix of that view.
//! * [`render`] draws a board seen through any camera, for tests and the practice camera.
//!
//! Pixel coordinates: the centre of pixel (x, y) is the point (x, y); v points down.
//!
//! OWNER: vision.

use crate::calib::{self, Matrix};
use crate::frame::{luma, Frame};
use std::collections::BTreeMap;

/// Radial lens distortion about the picture centre: a pixel at normalised radius r
/// (distance from centre / half the picture diagonal) seen at r·(1 + k1·r² + k2·r⁴).
///
/// The centre is the middle of the picture, ((w − 1) / 2, (h − 1) / 2). k1 < 0 is barrel
/// distortion (straight lines bow outwards, the usual wide-angle lens), k1 > 0 pincushion.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Lens {
    pub k1: f64,
    pub k2: f64,
}

/// The fitted coefficients stay within ±this: [`Lens::undistort`] is only sure to converge
/// there.
pub const LENS_LIMIT: f64 = 0.5;
/// The board must span at least this share of the picture diagonal before k1 is fitted.
pub const K1_COVERAGE: f64 = 0.35;
/// … and at least this share before k2 is fitted too.
pub const K2_COVERAGE: f64 = 0.6;

impl Lens {
    /// Where an ideal (undistorted) pixel appears in a picture of `size` [w, h].
    pub fn distort(&self, p: [f64; 2], size: [u32; 2]) -> [f64; 2] {
        let (c, half) = lens_frame(size);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let r2 = (dx * dx + dy * dy) / (half * half);
        let f = 1.0 + self.k1 * r2 + self.k2 * r2 * r2;
        [c[0] + dx * f, c[1] + dy * f]
    }

    /// The ideal pixel of a seen pixel (inverse of distort; iterate, must converge for |k| ≤ 0.5).
    ///
    /// Newton's method on the radius. Exact (to 1e-12 px) wherever the distortion still
    /// grows with the radius, which is the whole useful picture for |k1|, |k2| ≤ 0.5.
    pub fn undistort(&self, p: [f64; 2], size: [u32; 2]) -> [f64; 2] {
        if self.k1 == 0.0 && self.k2 == 0.0 {
            return p;
        }
        let (c, half) = lens_frame(size);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let seen = dx.hypot(dy) / half;
        if seen < 1e-12 {
            return p;
        }
        let mut r = seen;
        for _ in 0..60 {
            let r2 = r * r;
            let miss = r * (1.0 + self.k1 * r2 + self.k2 * r2 * r2) - seen;
            // The slope only goes to zero where the lens folds over (past the useful picture).
            let slope = (1.0 + 3.0 * self.k1 * r2 + 5.0 * self.k2 * r2 * r2).max(0.05);
            let step = miss / slope;
            r = (r - step).max(0.0);
            if step.abs() < 1e-14 {
                break;
            }
        }
        let f = r / seen;
        [c[0] + dx * f, c[1] + dy * f]
    }
}

/// Centre of the distortion and the length that is radius 1.
fn lens_frame(size: [u32; 2]) -> ([f64; 2], f64) {
    let (w, h) = (size[0] as f64, size[1] as f64);
    (
        [(w - 1.0) / 2.0, (h - 1.0) / 2.0],
        (w.hypot(h) / 2.0).max(1.0),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub enum BoardError {
    /// Fewer corners found than the board has (board cut off, blurred, too small, glare).
    NotFound { found: usize, wanted: usize },
    /// Corners found but they do not form a cols × rows grid.
    NoGrid,
    /// No size was given and no chessboard of 3 × 3 inner corners or more shows.
    NoBoard { found: usize },
}

impl std::fmt::Display for BoardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BoardError::NotFound { found, wanted } => write!(
                f,
                "only {found} of the {wanted} chessboard corners were found: show the whole \
                 board, sharp, without glare"
            ),
            BoardError::NoGrid => write!(
                f,
                "the corners found do not form the chessboard given: check its number of \
                 corners"
            ),
            BoardError::NoBoard { found } => write!(
                f,
                "no chessboard shows ({found} corners seen): show the whole board, sharp, \
                 without glare, with 3 × 3 inner corners or more"
            ),
        }
    }
}

impl std::error::Error for BoardError {}

/// The inner corners of a chessboard with `cols` × `rows` INNER corners (a board of
/// (cols+1) × (rows+1) squares), row by row: `corners[r * cols + c]`, sub-pixel.
/// Order: corner 0 is the grid corner nearest the picture's top-left; along a row the
/// direction is chosen so that, on screen (v pointing down), turning from the row
/// direction to the column direction is COUNTER-clockwise — i.e. the board frame
/// (x along rows, y along columns) is right-handed seen from above when the camera
/// looks down. If the board looks square-symmetric, any of the valid orders that meets
/// that rule is fine, but it must be deterministic.
///
/// The board needs a light margin around its outer squares (printed boards have one) and
/// squares of at least about 8 pixels. Every corner must be in the picture: a board cut by
/// the picture edge gives [`BoardError::NotFound`], never a partial or shifted grid.
pub fn find_corners(frame: &Frame, cols: u32, rows: u32) -> Result<Vec<[f64; 2]>, BoardError> {
    let wanted = cols as usize * rows as usize;
    if cols < 2 || rows < 2 {
        return Err(BoardError::NoGrid);
    }
    let grey = Grey::of(frame).blurred();
    let mut worst = BoardError::NotFound { found: 0, wanted };
    // Radius 5 suits most boards; 3 catches small squares, 9 blurred big ones.
    for radius in [5, 3, 9] {
        match find_with_radius(&grey, cols, rows, radius) {
            Ok(corners) => return Ok(corners),
            // `NoBoard` is only said when no size is given.
            Err(BoardError::NoGrid | BoardError::NoBoard { .. }) => worst = BoardError::NoGrid,
            Err(BoardError::NotFound { found, .. }) => {
                if let BoardError::NotFound { found: best, .. } = worst {
                    worst = BoardError::NotFound {
                        found: found.max(best),
                        wanted,
                    };
                }
            }
        }
    }
    Err(worst)
}

/// A board whose size is not given needs this many inner corners each way: fewer is too
/// easily something else in the picture.
pub const MIN_ANY: usize = 3;

/// Candidates looked at when the size is not given (a board of 20 × 14 has 280 corners).
const ANY_CANDIDATES: usize = 900;

/// The inner corners of a chessboard whose size is NOT given: the biggest full grid of
/// corners in the picture, with squares that alternate dark and light. Returns
/// `(cols, rows, corners)`, the corners in the order of [`find_corners`]; `cols` is counted
/// along the side of the board that lies nearer the picture's horizontal.
///
/// It needs [`MIN_ANY`] corners each way. A board cut by the picture's edge, or with a row
/// hidden by glare, is found as the smaller board that shows: the corners are still corners
/// of one flat grid, which is all the fit needs.
pub fn find_any(frame: &Frame) -> Result<(u32, u32, Vec<[f64; 2]>), BoardError> {
    let grey = Grey::of(frame).blurred();
    let mut seen = 0;
    let mut best: Option<(usize, usize, Vec<[f64; 2]>)> = None;
    for radius in [5, 3, 9] {
        let (found, board) = any_with_radius(&grey, radius);
        seen = seen.max(found);
        if let Some(board) = board {
            if best.as_ref().is_none_or(|b| board.2.len() > b.2.len()) {
                best = Some(board);
            }
        }
    }
    best.map(|(cols, rows, corners)| (cols as u32, rows as u32, corners))
        .ok_or(BoardError::NoBoard { found: seen })
}

/// How many corners one radius saw, and the board it made of them.
#[allow(clippy::type_complexity)]
fn any_with_radius(grey: &Grey, radius: usize) -> (usize, Option<(usize, usize, Vec<[f64; 2]>)>) {
    let response = chess_response(grey, radius);
    let candidates = peaks(&response, grey.w, grey.h, radius, ANY_CANDIDATES);
    if candidates.len() < MIN_ANY * MIN_ANY {
        return (candidates.len(), None);
    }
    let grid = biggest_grid(&candidates);
    let seen = grid.len();
    let Some(mut points) = biggest_rectangle(&grid, &candidates) else {
        return (seen, None);
    };
    let (na, nb) = (points.len(), points[0].len());
    if na < MIN_ANY || nb < MIN_ANY || !unfolded(&points) || !squares_alternate(grey, &points) {
        return (seen, None);
    }
    sharpen(grey, &mut points);
    // Columns run along the side that lies nearer the picture's horizontal.
    let along_a = sub(points[na - 1][0], points[0][0]);
    let (cols, rows) = if along_a[0].abs() >= along_a[1].abs() {
        (na, nb)
    } else {
        (nb, na)
    };
    let board = order(&points, cols, rows).map(|corners| (cols, rows, corners));
    (seen, board)
}

fn find_with_radius(
    grey: &Grey,
    cols: u32,
    rows: u32,
    radius: usize,
) -> Result<Vec<[f64; 2]>, BoardError> {
    let wanted = cols as usize * rows as usize;
    let response = chess_response(grey, radius);
    let candidates = peaks(&response, grey.w, grey.h, radius, 3 * wanted + 64);
    if candidates.len() < wanted {
        return Err(BoardError::NotFound {
            found: candidates.len(),
            wanted,
        });
    }
    let grid = best_grid(&candidates, wanted);
    if grid.len() < wanted {
        return Err(BoardError::NotFound {
            found: grid.len(),
            wanted,
        });
    }
    if grid.len() > wanted {
        return Err(BoardError::NoGrid);
    }
    let mut points = rectangle(&grid, &candidates).ok_or(BoardError::NoGrid)?;
    let (na, nb) = (points.len(), points[0].len());
    let fits =
        (na, nb) == (cols as usize, rows as usize) || (na, nb) == (rows as usize, cols as usize);
    if !fits || !unfolded(&points) || !squares_alternate(grey, &points) {
        return Err(BoardError::NoGrid);
    }
    sharpen(grey, &mut points);
    order(&points, cols as usize, rows as usize).ok_or(BoardError::NoGrid)
}

// ---------------------------------------------------------------------------------------
// The picture as grey levels.

pub(crate) struct Grey {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) px: Vec<f32>,
}

impl Grey {
    pub(crate) fn of(frame: &Frame) -> Self {
        let px = frame
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| luma(*p) as f32)
            .collect();
        Self {
            w: frame.width as usize,
            h: frame.height as usize,
            px,
        }
    }

    /// A light Gaussian blur (σ ≈ 1 px, binomial 1-4-6-4-1): takes sensor noise off.
    pub(crate) fn blurred(&self) -> Self {
        const K: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
        let (w, h) = (self.w, self.h);
        let along = |get: &dyn Fn(usize) -> f32, i: usize, n: usize| -> f32 {
            K.iter()
                .enumerate()
                .map(|(k, wk)| wk * get((i + k).saturating_sub(2).min(n - 1)))
                .sum()
        };
        let mut rows = vec![0.0f32; w * h];
        for y in 0..h {
            let line = &self.px[y * w..(y + 1) * w];
            for x in 0..w {
                rows[y * w + x] = along(&|i| line[i], x, w);
            }
        }
        let mut px = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                px[y * w + x] = along(&|i| rows[i * w + x], y, h);
            }
        }
        Self { w, h, px }
    }

    /// Grey level at a point between pixels (bilinear), clamped to the picture.
    pub(crate) fn at(&self, x: f64, y: f64) -> f64 {
        let x = x.clamp(0.0, (self.w - 1) as f64);
        let y = y.clamp(0.0, (self.h - 1) as f64);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let p = |x: usize, y: usize| self.px[y * self.w + x] as f64;
        let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
        let bottom = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

// ---------------------------------------------------------------------------------------
// Corner candidates.

/// The ChESS response (Bennett & Lasenby 2014) at every pixel, on a ring of 16 samples of
/// `radius`: high where four squares meet, low on edges, plain areas and single corners.
fn chess_response(g: &Grey, radius: usize) -> Vec<f32> {
    let (w, h) = (g.w, g.h);
    let mut out = vec![0.0f32; w * h];
    if w <= 2 * radius + 2 || h <= 2 * radius + 2 {
        return out;
    }
    let ring: [isize; 16] = std::array::from_fn(|n| {
        let a = n as f64 * std::f64::consts::PI / 8.0;
        let dx = (radius as f64 * a.cos()).round() as isize;
        let dy = (radius as f64 * a.sin()).round() as isize;
        dy * w as isize + dx
    });
    for y in radius..h - radius {
        for x in radius..w - radius {
            let i = y * w + x;
            let s: [f32; 16] = std::array::from_fn(|n| g.px[(i as isize + ring[n]) as usize]);
            // Opposite samples alike, samples a quarter turn apart unlike: a saddle.
            let sum: f32 = (0..4)
                .map(|n| (s[n] + s[n + 8] - s[n + 4] - s[n + 12]).abs())
                .sum();
            // Opposite samples unlike: an edge.
            let diff: f32 = (0..8).map(|n| (s[n] - s[n + 8]).abs()).sum();
            let ring_mean = s.iter().sum::<f32>() / 16.0;
            let local = (g.px[i] + g.px[i - 1] + g.px[i + 1] + g.px[i - w] + g.px[i + w]) / 5.0;
            out[i] = sum - diff - 16.0 * (ring_mean - local).abs();
        }
    }
    out
}

/// The local maxima of the response that are strong enough, strongest first, at most `cap`.
fn peaks(response: &[f32], w: usize, h: usize, radius: usize, cap: usize) -> Vec<[f64; 2]> {
    let strongest = response.iter().cloned().fold(0.0f32, f32::max);
    if strongest <= 0.0 {
        return Vec::new();
    }
    let threshold = (strongest * 0.08).max(10.0);
    let mut found: Vec<(f32, [f64; 2])> = Vec::new();
    for (i, &r) in response.iter().enumerate() {
        if r <= threshold {
            continue;
        }
        let (x, y) = (i % w, i / w);
        if is_local_max(response, w, h, x, y, radius) {
            found.push((r, centroid(response, w, h, x, y)));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.truncate(cap);
    found.into_iter().map(|(_, p)| p).collect()
}

fn is_local_max(response: &[f32], w: usize, h: usize, x: usize, y: usize, radius: usize) -> bool {
    let i = y * w + x;
    let r = response[i];
    for yy in y.saturating_sub(radius)..=(y + radius).min(h - 1) {
        for xx in x.saturating_sub(radius)..=(x + radius).min(w - 1) {
            let j = yy * w + xx;
            if j != i && (response[j] > r || (response[j] == r && j < i)) {
                return false;
            }
        }
    }
    true
}

/// Response-weighted middle of the 3 × 3 pixels around a maximum: a start within a pixel.
fn centroid(response: &[f32], w: usize, h: usize, x: usize, y: usize) -> [f64; 2] {
    let (mut sx, mut sy, mut sw) = (0.0, 0.0, 0.0);
    for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
        for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
            let r = response[yy * w + xx].max(0.0) as f64;
            sx += r * xx as f64;
            sy += r * yy as f64;
            sw += r;
        }
    }
    if sw > 0.0 {
        [sx / sw, sy / sw]
    } else {
        [x as f64, y as f64]
    }
}

// ---------------------------------------------------------------------------------------
// From candidates to a grid.

type Cell = (i32, i32);

/// The biggest grid grown from a few seeds near the middle of the candidates.
fn best_grid(candidates: &[[f64; 2]], wanted: usize) -> BTreeMap<Cell, usize> {
    let median = |k: usize| {
        let mut v: Vec<f64> = candidates.iter().map(|p| p[k]).collect();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let middle = [median(0), median(1)];
    let mut seeds: Vec<usize> = (0..candidates.len()).collect();
    seeds.sort_by(|&a, &b| dist2(candidates[a], middle).total_cmp(&dist2(candidates[b], middle)));
    let mut best = BTreeMap::new();
    for &seed in seeds.iter().take(8) {
        let grid = grow(candidates, seed);
        if grid.len() > best.len() {
            best = grid;
        }
        if best.len() >= wanted {
            break;
        }
    }
    best
}

/// The biggest grid in the picture when its size is not known: grown from seeds near the
/// middle of the candidates, from the strongest corners and from some spread over the rest
/// (the board need not be in the middle, nor alone in the picture).
fn biggest_grid(candidates: &[[f64; 2]]) -> BTreeMap<Cell, usize> {
    let n = candidates.len();
    let median = |k: usize| {
        let mut v: Vec<f64> = candidates.iter().map(|p| p[k]).collect();
        v.sort_by(f64::total_cmp);
        v[n / 2]
    };
    let middle = [median(0), median(1)];
    let mut near: Vec<usize> = (0..n).collect();
    near.sort_by(|&a, &b| dist2(candidates[a], middle).total_cmp(&dist2(candidates[b], middle)));
    // `candidates` come strongest first.
    let seeds = near
        .into_iter()
        .take(8)
        .chain(0..n.min(8))
        .chain((0..n).step_by((n / 8).max(1)));
    let mut best: BTreeMap<Cell, usize> = BTreeMap::new();
    for seed in seeds {
        // A corner of the grid already found would only grow that grid again.
        if best.values().any(|&k| k == seed) {
            continue;
        }
        let grid = grow(candidates, seed);
        if grid.len() > best.len() {
            best = grid;
        }
    }
    best
}

/// The biggest full table inside the grid, `points[a][b]`: a stray point caught beside the
/// board, or a row cut short by the picture's edge, does not spoil the rest.
fn biggest_rectangle(grid: &BTreeMap<Cell, usize>, c: &[[f64; 2]]) -> Option<Vec<Vec<[f64; 2]>>> {
    let (i0, i1) = (
        grid.keys().map(|k| k.0).min()?,
        grid.keys().map(|k| k.0).max()?,
    );
    let (j0, j1) = (
        grid.keys().map(|k| k.1).min()?,
        grid.keys().map(|k| k.1).max()?,
    );
    let (na, nb) = ((i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize);
    let has = |a: usize, b: usize| grid.contains_key(&(i0 + a as i32, j0 + b as i32));
    // (corners, a0, a1, b0, b1), ends included.
    let mut best: Option<(usize, usize, usize, usize, usize)> = None;
    for a0 in 0..na {
        let mut full = vec![true; nb];
        for a1 in a0..na {
            let mut run = 0;
            for (b, full) in full.iter_mut().enumerate() {
                *full = *full && has(a1, b);
                run = if *full { run + 1 } else { 0 };
                let corners = (a1 - a0 + 1) * run;
                if run >= 2 && a1 > a0 && best.is_none_or(|(most, ..)| corners > most) {
                    best = Some((corners, a0, a1, b + 1 - run, b));
                }
            }
        }
    }
    let (_, a0, a1, b0, b1) = best?;
    Some(
        (a0..=a1)
            .map(|a| {
                (b0..=b1)
                    .map(|b| c[grid[&(i0 + a as i32, j0 + b as i32)]])
                    .collect()
            })
            .collect(),
    )
}

/// Grow a grid from `seed`: its nearest neighbour gives the first direction, the nearest
/// one across gives the second; then every next corner is predicted from the last two
/// (p₂ ≈ 2p₁ − p₀, which follows perspective and mild lens bending) or from a square
/// already found, and taken when a candidate lies close to the prediction.
fn grow(c: &[[f64; 2]], seed: usize) -> BTreeMap<Cell, usize> {
    let mut grid = BTreeMap::new();
    grid.insert((0, 0), seed);
    let mut near: Vec<usize> = (0..c.len()).filter(|&k| k != seed).collect();
    near.sort_by(|&a, &b| dist2(c[a], c[seed]).total_cmp(&dist2(c[b], c[seed])));
    near.truncate(8);
    let Some(&first) = near.first() else {
        return grid;
    };
    let d1 = sub(c[first], c[seed]);
    let l1 = norm(d1);
    let across = near.iter().skip(1).copied().find(|&k| {
        let d = sub(c[k], c[seed]);
        let l = norm(d);
        (dot(d, d1) / (l * l1)).abs() < 0.6 && l < 2.5 * l1
    });
    let Some(second) = across else {
        return grid;
    };
    grid.insert((1, 0), first);
    grid.insert((0, 1), second);
    let mut used = vec![false; c.len()];
    for &k in grid.values() {
        used[k] = true;
    }
    loop {
        let mut grew = false;
        let cells: Vec<Cell> = grid.keys().copied().collect();
        for at in cells {
            for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let target = (at.0 + d.0, at.1 + d.1);
                if grid.contains_key(&target) {
                    continue;
                }
                let Some((p, spacing)) = predict(&grid, c, at, d) else {
                    continue;
                };
                if let Some(k) = nearest_free(c, &used, p, 0.3 * spacing) {
                    grid.insert(target, k);
                    used[k] = true;
                    grew = true;
                }
            }
        }
        if !grew {
            return grid;
        }
    }
}

/// Where the corner next to `at` in direction `d` should be, and the local corner spacing.
fn predict(
    grid: &BTreeMap<Cell, usize>,
    c: &[[f64; 2]],
    at: Cell,
    d: Cell,
) -> Option<([f64; 2], f64)> {
    let p = c[grid[&at]];
    if let Some(&k) = grid.get(&(at.0 - d.0, at.1 - d.1)) {
        let q = c[k];
        return Some(([2.0 * p[0] - q[0], 2.0 * p[1] - q[1]], norm(sub(p, q))));
    }
    // Only one corner on this line so far: complete a square with a neighbouring line.
    for e in [(d.1, d.0), (-d.1, -d.0)] {
        let side = (at.0 + e.0, at.1 + e.1);
        let diagonal = (side.0 + d.0, side.1 + d.1);
        if let (Some(&s), Some(&g)) = (grid.get(&side), grid.get(&diagonal)) {
            let (s, g) = (c[s], c[g]);
            return Some(([p[0] + g[0] - s[0], p[1] + g[1] - s[1]], norm(sub(g, s))));
        }
    }
    None
}

fn nearest_free(c: &[[f64; 2]], used: &[bool], p: [f64; 2], within: f64) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (k, &q) in c.iter().enumerate() {
        let d = dist2(q, p);
        if !used[k] && d <= within * within && best.is_none_or(|(b, _)| d < b) {
            best = Some((d, k));
        }
    }
    best.map(|(_, k)| k)
}

/// The grid as a full table `points[a][b]`, or `None` when it has holes.
fn rectangle(grid: &BTreeMap<Cell, usize>, c: &[[f64; 2]]) -> Option<Vec<Vec<[f64; 2]>>> {
    let (i0, i1) = (
        grid.keys().map(|k| k.0).min()?,
        grid.keys().map(|k| k.0).max()?,
    );
    let (j0, j1) = (
        grid.keys().map(|k| k.1).min()?,
        grid.keys().map(|k| k.1).max()?,
    );
    let (na, nb) = ((i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize);
    if na < 2 || nb < 2 || na * nb != grid.len() {
        return None;
    }
    Some(
        (0..na)
            .map(|a| {
                (0..nb)
                    .map(|b| c[grid[&(i0 + a as i32, j0 + b as i32)]])
                    .collect()
            })
            .collect(),
    )
}

/// Every square of the grid turns the same way (the grid does not fold over itself).
pub(crate) fn unfolded(points: &[Vec<[f64; 2]>]) -> bool {
    let mut sign = 0.0f64;
    for a in 0..points.len() - 1 {
        for b in 0..points[0].len() - 1 {
            let p = points[a][b];
            let turn = cross(sub(points[a + 1][b], p), sub(points[a][b + 1], p));
            if turn == 0.0 || (sign != 0.0 && turn.signum() != sign) {
                return false;
            }
            sign = turn.signum();
        }
    }
    true
}

/// The squares between the corners alternate dark and light, as on a chessboard: rules out
/// grids that picked up stray points.
fn squares_alternate(g: &Grey, points: &[Vec<[f64; 2]>]) -> bool {
    let (mut even, mut odd) = (Vec::new(), Vec::new());
    for a in 0..points.len() - 1 {
        for b in 0..points[0].len() - 1 {
            let q = [
                points[a][b],
                points[a + 1][b],
                points[a][b + 1],
                points[a + 1][b + 1],
            ];
            let x = q.iter().map(|p| p[0]).sum::<f64>() / 4.0;
            let y = q.iter().map(|p| p[1]).sum::<f64>() / 4.0;
            if (a + b) % 2 == 0 {
                even.push(g.at(x, y));
            } else {
                odd.push(g.at(x, y));
            }
        }
    }
    if even.is_empty() || odd.is_empty() {
        return true;
    }
    let range = |v: &[f64]| {
        (
            v.iter().cloned().fold(f64::INFINITY, f64::min),
            v.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
        )
    };
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let ((e0, e1), (o0, o1)) = (range(&even), range(&odd));
    (e1 < o0 || o1 < e0) && (mean(&even) - mean(&odd)).abs() > 15.0
}

// ---------------------------------------------------------------------------------------
// Sub-pixel corners.

/// Sharpen every grid corner, with a window a quarter of the local corner spacing.
fn sharpen(g: &Grey, points: &mut [Vec<[f64; 2]>]) {
    let (na, nb) = (points.len(), points[0].len());
    let rough: Vec<Vec<[f64; 2]>> = points.to_vec();
    for a in 0..na {
        for b in 0..nb {
            let p = rough[a][b];
            let neighbours = [
                (a.wrapping_sub(1), b),
                (a + 1, b),
                (a, b.wrapping_sub(1)),
                (a, b + 1),
            ];
            let spacing = neighbours
                .iter()
                .filter(|&&(x, y)| x < na && y < nb)
                .map(|&(x, y)| norm(sub(rough[x][y], p)))
                .fold(f64::INFINITY, f64::min);
            let half = (spacing * 0.25).round().clamp(2.0, 10.0) as i32;
            if let Some(q) = subpixel(g, p, half) {
                points[a][b] = q;
            }
        }
    }
}

/// The point q where every image gradient in the window is at right angles to the line
/// towards q: at a saddle each edge runs through the corner. Minimises
/// Σ w·(∇I(p)·(q − p))² and repeats on the moved window until it moves < 0.005 px.
pub(crate) fn subpixel(g: &Grey, start: [f64; 2], half: i32) -> Option<[f64; 2]> {
    let sigma = half as f64 * 0.6;
    let mut q = start;
    for _ in 0..30 {
        let (mut a, mut b, mut c, mut bx, mut by) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for dy in -half..=half {
            for dx in -half..=half {
                let (x, y) = (q[0] + dx as f64, q[1] + dy as f64);
                let gx = (g.at(x + 1.0, y) - g.at(x - 1.0, y)) / 2.0;
                let gy = (g.at(x, y + 1.0) - g.at(x, y - 1.0)) / 2.0;
                let w = (-((dx * dx + dy * dy) as f64) / (2.0 * sigma * sigma)).exp();
                let (gxx, gxy, gyy) = (w * gx * gx, w * gx * gy, w * gy * gy);
                a += gxx;
                b += gxy;
                c += gyy;
                bx += gxx * x + gxy * y;
                by += gxy * x + gyy * y;
            }
        }
        let det = a * c - b * b;
        if det.abs() < 1e-9 * (a + c).powi(2).max(1e-12) {
            return None;
        }
        let next = [(c * bx - b * by) / det, (a * by - b * bx) / det];
        let moved = norm(sub(next, q));
        q = next;
        if norm(sub(q, start)) > half as f64 {
            return None;
        }
        if moved < 0.005 {
            break;
        }
    }
    Some(q)
}

// ---------------------------------------------------------------------------------------
// Order.

/// The grid in the documented order: of the corners where a row of `cols` can start with the
/// column direction counter-clockwise from it, the one nearest the picture's top-left.
pub(crate) fn order(points: &[Vec<[f64; 2]>], cols: usize, rows: usize) -> Option<Vec<[f64; 2]>> {
    let (na, nb) = (points.len(), points[0].len());
    let mut best: Option<(f64, Vec<[f64; 2]>)> = None;
    for flip_a in [false, true] {
        for flip_b in [false, true] {
            for row_along_a in [true, false] {
                let (len_row, len_col) = if row_along_a { (na, nb) } else { (nb, na) };
                if (len_row, len_col) != (cols, rows) {
                    continue;
                }
                let at = |c: usize, r: usize| {
                    let (a, b) = if row_along_a { (c, r) } else { (r, c) };
                    let a = if flip_a { na - 1 - a } else { a };
                    let b = if flip_b { nb - 1 - b } else { b };
                    points[a][b]
                };
                let p0 = at(0, 0);
                // v points down: counter-clockwise on screen is a negative cross product.
                if cross(sub(at(1, 0), p0), sub(at(0, 1), p0)) >= 0.0 {
                    continue;
                }
                let d = p0[0] * p0[0] + p0[1] * p0[1];
                if best.as_ref().is_none_or(|(b, _)| d < *b) {
                    let list = (0..rows)
                        .flat_map(|r| (0..cols).map(move |c| (c, r)))
                        .map(|(c, r)| at(c, r))
                        .collect();
                    best = Some((d, list));
                }
            }
        }
    }
    best.map(|(_, list)| list)
}

// ---------------------------------------------------------------------------------------
// Fit.

#[derive(Clone, Debug, PartialEq)]
pub struct BoardFit {
    pub lens: Lens,
    /// Undistorted pixels → board mm (origin at corner 0, x along a row, y along a column).
    pub matrix: Matrix,
    /// Corner errors after the fit, mm, same order as the corners.
    pub residuals_mm: Vec<f64>,
    pub rms_mm: f64,
    pub max_mm: f64,
    /// mm per pixel at the board centre.
    pub mm_per_px: f64,
    /// Share (0..1) of the picture diagonal the board's corner hull spans — small boards
    /// cannot tell lens distortion apart; then k1 = k2 = 0 is kept.
    pub coverage: f64,
}

/// Fit the lens and the plane mapping. `lens: false` keeps k1 = k2 = 0.
/// Fit k1 (and k2 only when the board covers enough of the picture, say coverage > 0.6)
/// by minimising the corner errors of the homography fitted on undistorted corners
/// (e.g. Nelder–Mead or Gauss–Newton over k1, k2; with the homography refitted inside).
///
/// Here: Levenberg–Marquardt over (k1) or (k1, k2), k1 only from a coverage of
/// [`K1_COVERAGE`], k2 from [`K2_COVERAGE`], both kept within ±[`LENS_LIMIT`]. `None` when
/// the corners do not match `cols × rows` or do not span a plane.
pub fn fit(
    corners: &[[f64; 2]],
    cols: u32,
    rows: u32,
    square_mm: f64,
    size: [u32; 2],
    lens: bool,
) -> Option<BoardFit> {
    let n = cols as usize * rows as usize;
    let valid = cols >= 2 && rows >= 2 && corners.len() == n && square_mm > 0.0;
    if !valid || size[0] == 0 || size[1] == 0 || corners.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    let board = board_points(cols, rows, square_mm);
    let coverage = coverage(corners, cols as usize, rows as usize, size);
    let free = match (lens, coverage) {
        (false, _) => 0,
        (true, c) if c > K2_COVERAGE => 2,
        (true, c) if c > K1_COVERAGE => 1,
        _ => 0,
    };
    let lens = fit_lens(corners, &board, size, free);
    let ideal: Vec<[f64; 2]> = corners.iter().map(|&p| lens.undistort(p, size)).collect();
    let matrix = homography(&ideal, &board)?;
    let residuals_mm: Vec<f64> = ideal
        .iter()
        .zip(&board)
        .map(|(&p, &b)| norm(sub(calib::apply(&matrix, p), b)))
        .collect();
    let rms_mm = (residuals_mm.iter().map(|e| e * e).sum::<f64>() / n as f64).sqrt();
    let max_mm = residuals_mm.iter().cloned().fold(0.0, f64::max);
    let centre = [
        ideal.iter().map(|p| p[0]).sum::<f64>() / n as f64,
        ideal.iter().map(|p| p[1]).sum::<f64>() / n as f64,
    ];
    Some(BoardFit {
        lens,
        matrix,
        residuals_mm,
        rms_mm,
        max_mm,
        mm_per_px: calib::mm_per_px(&matrix, centre),
        coverage,
    })
}

/// Board mm of every inner corner, in corner order.
fn board_points(cols: u32, rows: u32, square_mm: f64) -> Vec<[f64; 2]> {
    (0..rows)
        .flat_map(|r| (0..cols).map(move |c| [c as f64 * square_mm, r as f64 * square_mm]))
        .collect()
}

/// The longest distance between two outer corners of the grid, over the picture diagonal.
fn coverage(corners: &[[f64; 2]], cols: usize, rows: usize, size: [u32; 2]) -> f64 {
    let outer = [
        corners[0],
        corners[cols - 1],
        corners[(rows - 1) * cols],
        corners[rows * cols - 1],
    ];
    let mut span = 0.0f64;
    for (i, &p) in outer.iter().enumerate() {
        for &q in &outer[i + 1..] {
            span = span.max(norm(sub(p, q)));
        }
    }
    span / (size[0] as f64).hypot(size[1] as f64)
}

/// The corner errors (x and y, mm) of the best plane mapping after undoing `lens`.
fn plane_errors(
    corners: &[[f64; 2]],
    board: &[[f64; 2]],
    size: [u32; 2],
    lens: Lens,
) -> Option<Vec<f64>> {
    let ideal: Vec<[f64; 2]> = corners.iter().map(|&p| lens.undistort(p, size)).collect();
    let m = homography(&ideal, board)?;
    Some(
        ideal
            .iter()
            .zip(board)
            .flat_map(|(&p, &b)| {
                let at = calib::apply(&m, p);
                [at[0] - b[0], at[1] - b[1]]
            })
            .collect(),
    )
}

/// Levenberg–Marquardt over the first `free` lens coefficients, the plane mapping refitted
/// at every step.
fn fit_lens(corners: &[[f64; 2]], board: &[[f64; 2]], size: [u32; 2], free: usize) -> Lens {
    let lens_of = |k: [f64; 2]| Lens { k1: k[0], k2: k[1] };
    let errors = |k: [f64; 2]| plane_errors(corners, board, size, lens_of(k));
    let cost = |e: &[f64]| e.iter().map(|v| v * v).sum::<f64>();
    let mut k = [0.0; 2];
    let Some(mut e) = errors(k) else {
        return Lens::default();
    };
    if free == 0 {
        return Lens::default();
    }
    let mut now = cost(&e);
    let mut lambda = 1e-3;
    for _ in 0..100 {
        // Slopes of the errors along each coefficient (central differences).
        let h = 1e-6;
        let mut slopes: Vec<Vec<f64>> = Vec::with_capacity(free);
        for j in 0..free {
            let (mut up, mut down) = (k, k);
            up[j] += h;
            down[j] -= h;
            let (Some(a), Some(b)) = (errors(up), errors(down)) else {
                return lens_of(k);
            };
            slopes.push(a.iter().zip(&b).map(|(a, b)| (a - b) / (2.0 * h)).collect());
        }
        let mut jtj = [[0.0; 2]; 2];
        let mut jte = [0.0; 2];
        for i in 0..free {
            for j in 0..free {
                jtj[i][j] = dot_n(&slopes[i], &slopes[j]);
            }
            jte[i] = dot_n(&slopes[i], &e);
        }
        let mut stepped = false;
        while lambda < 1e12 {
            let Some(step) = damped_step(jtj, jte, lambda, free) else {
                lambda *= 10.0;
                continue;
            };
            let trial = [
                (k[0] + step[0]).clamp(-LENS_LIMIT, LENS_LIMIT),
                (k[1] + step[1]).clamp(-LENS_LIMIT, LENS_LIMIT),
            ];
            if let Some(te) = errors(trial) {
                let tc = cost(&te);
                if tc < now {
                    let gain = now - tc;
                    k = trial;
                    e = te;
                    now = tc;
                    lambda = (lambda * 0.3).max(1e-12);
                    stepped = gain > 1e-14 * now.max(1e-30) && step[0].hypot(step[1]) > 1e-12;
                    break;
                }
            }
            lambda *= 10.0;
        }
        if !stepped {
            break;
        }
    }
    lens_of(k)
}

/// Solve (JᵀJ + λ·diag(JᵀJ)) δ = −Jᵀe in 1 or 2 unknowns.
fn damped_step(jtj: [[f64; 2]; 2], jte: [f64; 2], lambda: f64, free: usize) -> Option<[f64; 2]> {
    let a = jtj[0][0] * (1.0 + lambda);
    if free == 1 {
        return (a > 0.0).then(|| [-jte[0] / a, 0.0]);
    }
    let d = jtj[1][1] * (1.0 + lambda);
    let (b, c) = (jtj[0][1], jtj[1][0]);
    let det = a * d - b * c;
    if det.abs() < 1e-300 {
        return None;
    }
    Some([
        -(d * jte[0] - b * jte[1]) / det,
        -(a * jte[1] - c * jte[0]) / det,
    ])
}

// ---------------------------------------------------------------------------------------
// Plane to plane mapping (as in calib, which keeps its own helpers private).

/// Least-squares homography taking `from` onto `to` (normalised DLT, h33 = 1).
pub(crate) fn homography(from: &[[f64; 2]], to: &[[f64; 2]]) -> Option<Matrix> {
    if from.len() < 4 || from.len() != to.len() {
        return None;
    }
    let (a, b) = (Normalizer::of(from)?, Normalizer::of(to)?);
    let mut ata = vec![vec![0.0; 8]; 8];
    let mut atb = vec![0.0; 8];
    for (&p, &q) in from.iter().zip(to) {
        let ([u, v], [x, y]) = (a.to(p), b.to(q));
        let rows = [
            ([u, v, 1.0, 0.0, 0.0, 0.0, -x * u, -x * v], x),
            ([0.0, 0.0, 0.0, u, v, 1.0, -y * u, -y * v], y),
        ];
        for (row, rhs) in rows {
            for (i, ri) in row.iter().enumerate() {
                for (j, rj) in row.iter().enumerate() {
                    ata[i][j] += ri * rj;
                }
                atb[i] += ri * rhs;
            }
        }
    }
    let h = linear_solve(ata, atb)?;
    let inner = [[h[0], h[1], h[2]], [h[3], h[4], h[5]], [h[6], h[7], 1.0]];
    Some(mul(&b.back(), &mul(&inner, &a.matrix())))
}

fn mul(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// `[[dx/du, dx/dv], [dy/du, dy/dv]]` of the mapping at `p`.
pub(crate) fn jacobian(m: &Matrix, p: [f64; 2]) -> [[f64; 2]; 2] {
    let w = m[2][0] * p[0] + m[2][1] * p[1] + m[2][2];
    let at = calib::apply(m, p);
    [
        [
            (m[0][0] - at[0] * m[2][0]) / w,
            (m[0][1] - at[0] * m[2][1]) / w,
        ],
        [
            (m[1][0] - at[1] * m[2][0]) / w,
            (m[1][1] - at[1] * m[2][1]) / w,
        ],
    ]
}

/// Shift and scale that bring a set of points around the origin with a mean distance of √2.
struct Normalizer {
    cx: f64,
    cy: f64,
    scale: f64,
}

impl Normalizer {
    fn of(points: &[[f64; 2]]) -> Option<Self> {
        let n = points.len() as f64;
        let cx = points.iter().map(|p| p[0]).sum::<f64>() / n;
        let cy = points.iter().map(|p| p[1]).sum::<f64>() / n;
        let spread = points
            .iter()
            .map(|p| (p[0] - cx).hypot(p[1] - cy))
            .sum::<f64>()
            / n;
        if !spread.is_finite() || spread < 1e-9 {
            return None;
        }
        Some(Self {
            cx,
            cy,
            scale: std::f64::consts::SQRT_2 / spread,
        })
    }

    fn to(&self, p: [f64; 2]) -> [f64; 2] {
        [(p[0] - self.cx) * self.scale, (p[1] - self.cy) * self.scale]
    }

    fn matrix(&self) -> Matrix {
        [
            [self.scale, 0.0, -self.cx * self.scale],
            [0.0, self.scale, -self.cy * self.scale],
            [0.0, 0.0, 1.0],
        ]
    }

    fn back(&self) -> Matrix {
        [
            [1.0 / self.scale, 0.0, self.cx],
            [0.0, 1.0 / self.scale, self.cy],
            [0.0, 0.0, 1.0],
        ]
    }
}

/// Gaussian elimination with partial pivoting. `None` when the system has no single answer.
fn linear_solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let (top, below) = a.split_at_mut(col + 1);
        let pivot_row = &top[col];
        for (offset, row) in below.iter_mut().enumerate() {
            let factor = row[col] / pivot_row[col];
            if factor == 0.0 {
                continue;
            }
            for (cell, above) in row.iter_mut().zip(pivot_row).skip(col) {
                *cell -= factor * above;
            }
            b[col + 1 + offset] -= factor * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let sum: f64 = (row + 1..n).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - sum) / a[row][row];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

// ---------------------------------------------------------------------------------------
// Drawing a board.

const BLACK: u8 = 30;
const PAPER: u8 = 225;
const TABLE: u8 = 80;

/// For tests and the practice camera: draw a chessboard of (cols+1)×(rows+1) squares of
/// `square_mm`, white border around it, seen through `to_pixel` (board mm → ideal pixel)
/// and then `lens`, into a `size` picture (anti-aliased by supersampling, e.g. 4×4 per pixel).
/// Board mm (0,0) is inner corner 0.
///
/// The white border is one square wide; around it is a darker table. `to_pixel` should be a
/// perspective view (a camera seeing a flat board): it is inverted through a homography
/// fitted to it plus one Newton step, so a mapping close to perspective is drawn right too.
/// Pixels whose four corners fall on one colour are filled plainly; the others are averaged
/// over 4 × 4 samples.
pub fn render(
    cols: u32,
    rows: u32,
    square_mm: f64,
    to_pixel: &dyn Fn([f64; 2]) -> [f64; 2],
    lens: Lens,
    size: [u32; 2],
) -> Frame {
    if cols == 0 || rows == 0 || square_mm.is_nan() || square_mm <= 0.0 {
        return Frame::filled(size[0].max(1), size[1].max(1), [TABLE; 3]);
    }
    let sheet = Sheet {
        cols: cols as f64,
        rows: rows as f64,
        square: square_mm,
    };
    let s = square_mm;
    render_sheet(
        [-2.0 * s, -2.0 * s],
        [(cols as f64 + 1.0) * s, (rows as f64 + 1.0) * s],
        &|mm| sheet.shade(mm),
        to_pixel,
        lens,
        size,
    )
}

/// Draw any flat sheet: `shade` gives the grey level at a point of the sheet (mm), the
/// sheet spans `from`..`to` (outside it the table shows through), seen through `to_pixel`
/// and `lens` as in [`render`].
pub(crate) fn render_sheet(
    from: [f64; 2],
    to: [f64; 2],
    shade_at: &dyn Fn([f64; 2]) -> u8,
    to_pixel: &dyn Fn([f64; 2]) -> [f64; 2],
    lens: Lens,
    size: [u32; 2],
) -> Frame {
    let (w, h) = (size[0].max(1), size[1].max(1));
    let size = [w, h];
    let mut frame = Frame::filled(w, h, [TABLE; 3]);
    // Sheet mm → ideal pixel, sampled over the whole sheet, then turned around.
    let mut on_board = Vec::new();
    for i in 0..=6 {
        for j in 0..=6 {
            on_board.push([
                from[0] + (to[0] - from[0]) * i as f64 / 6.0,
                from[1] + (to[1] - from[1]) * j as f64 / 6.0,
            ]);
        }
    }
    let in_picture: Vec<[f64; 2]> = on_board.iter().map(|&p| to_pixel(p)).collect();
    let Some(back) = homography(&in_picture, &on_board) else {
        return frame;
    };
    let middle = in_picture[on_board.len() / 2];
    let facing = (back[2][0] * middle[0] + back[2][1] * middle[1] + back[2][2]).signum();
    let shade = |seen: [f64; 2]| -> u8 {
        let ideal = lens.undistort(seen, size);
        // Beyond the horizon of the board's plane: no board there.
        if (back[2][0] * ideal[0] + back[2][1] * ideal[1] + back[2][2]) * facing <= 1e-9 {
            return TABLE;
        }
        let mm = calib::apply(&back, ideal);
        let miss = sub(ideal, to_pixel(mm));
        let j = jacobian(&back, ideal);
        let mm = [
            mm[0] + j[0][0] * miss[0] + j[0][1] * miss[1],
            mm[1] + j[1][0] * miss[0] + j[1][1] * miss[1],
        ];
        if (from[0]..=to[0]).contains(&mm[0]) && (from[1]..=to[1]).contains(&mm[1]) {
            shade_at(mm)
        } else {
            TABLE
        }
    };
    let (gw, gh) = (w as usize + 1, h as usize + 1);
    let mut corner = vec![0u8; gw * gh];
    for gy in 0..gh {
        for gx in 0..gw {
            corner[gy * gw + gx] = shade([gx as f64 - 0.5, gy as f64 - 0.5]);
        }
    }
    for y in 0..h as usize {
        for x in 0..w as usize {
            let c = corner[y * gw + x];
            let plain = corner[y * gw + x + 1] == c
                && corner[(y + 1) * gw + x] == c
                && corner[(y + 1) * gw + x + 1] == c;
            let grey = if plain {
                c
            } else {
                let mut sum = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let p = [
                            x as f64 - 0.5 + (sx as f64 + 0.5) / 4.0,
                            y as f64 - 0.5 + (sy as f64 + 0.5) / 4.0,
                        ];
                        sum += shade(p) as u32;
                    }
                }
                ((sum + 8) / 16) as u8
            };
            frame.set(x as u32, y as u32, [grey; 3]);
        }
    }
    frame
}

/// The printed sheet in board mm: squares from −1 to `cols` squares across, a border one
/// square wide around them.
struct Sheet {
    cols: f64,
    rows: f64,
    square: f64,
}

impl Sheet {
    fn shade(&self, p: [f64; 2]) -> u8 {
        let (x, y) = (p[0] / self.square, p[1] / self.square);
        if !(-2.0..=self.cols + 1.0).contains(&x) || !(-2.0..=self.rows + 1.0).contains(&y) {
            return TABLE;
        }
        if !(-1.0..self.cols).contains(&x) || !(-1.0..self.rows).contains(&y) {
            return PAPER;
        }
        let (i, j) = ((x + 1.0).floor() as i64, (y + 1.0).floor() as i64);
        if (i + j) % 2 == 0 {
            BLACK
        } else {
            PAPER
        }
    }
}

// ---------------------------------------------------------------------------------------
// Small vector helpers.

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn norm(a: [f64; 2]) -> f64 {
    a[0].hypot(a[1])
}

fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = sub(a, b);
    dot(d, d)
}

fn dot_n(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLS: u32 = 9;
    const ROWS: u32 = 6;
    const SQUARE: f64 = 25.0;
    const SIZE: [u32; 2] = [1280, 720];

    /// A pinhole camera over the board: straight down, or tilted so the far side (board +y)
    /// leans away, then turned about its axis. Board x is to the right and y up on the
    /// picture before the turn, so the board frame is right-handed seen from above.
    struct Camera {
        focal: f64,
        distance: f64,
        /// Board point under the middle of the picture, mm.
        aim: [f64; 2],
        tilt: f64,
        turn: f64,
    }

    impl Camera {
        fn down(mm_per_px: f64, turn: f64) -> Self {
            Self {
                focal: 1000.0 / mm_per_px,
                distance: 1000.0,
                aim: middle(),
                tilt: 0.0,
                turn,
            }
        }

        fn to_pixel(&self, p: [f64; 2]) -> [f64; 2] {
            let (dx, dy) = (p[0] - self.aim[0], p[1] - self.aim[1]);
            let (t, r) = (self.tilt.to_radians(), self.turn.to_radians());
            let (x, y, z) = (dx, -dy * t.cos(), self.distance + dy * t.sin());
            let (x, y) = (x * r.cos() - y * r.sin(), x * r.sin() + y * r.cos());
            [
                (SIZE[0] as f64 - 1.0) / 2.0 + self.focal * x / z,
                (SIZE[1] as f64 - 1.0) / 2.0 + self.focal * y / z,
            ]
        }

        fn picture(&self, lens: Lens) -> Frame {
            render(COLS, ROWS, SQUARE, &|p| self.to_pixel(p), lens, SIZE)
        }

        /// Where the corners really are in the picture, in board order.
        fn truth(&self, lens: Lens) -> Vec<[f64; 2]> {
            board_points(COLS, ROWS, SQUARE)
                .into_iter()
                .map(|p| lens.distort(self.to_pixel(p), SIZE))
                .collect()
        }
    }

    fn middle() -> [f64; 2] {
        [
            (COLS - 1) as f64 * SQUARE / 2.0,
            (ROWS - 1) as f64 * SQUARE / 2.0,
        ]
    }

    /// Worst distance, px, between the corners found and the true ones. The truth is in a
    /// valid order; the board turned half a turn is the only other one for cols ≠ rows.
    /// Also says whether the found order is the reversed one.
    fn worst_miss(found: &[[f64; 2]], truth: &[[f64; 2]]) -> (f64, bool) {
        assert_eq!(found.len(), truth.len());
        let n = truth.len();
        let worst = |k: &dyn Fn(usize) -> usize| {
            (0..n)
                .map(|i| norm(sub(found[i], truth[k(i)])))
                .fold(0.0, f64::max)
        };
        let (direct, reversed) = (worst(&|i| i), worst(&|i| n - 1 - i));
        (direct.min(reversed), reversed < direct)
    }

    fn follows_order_rule(found: &[[f64; 2]], cols: usize) {
        let n = found.len();
        let turn = cross(sub(found[1], found[0]), sub(found[cols], found[0]));
        assert!(turn < 0.0, "the column direction must be counter-clockwise");
        assert!(
            norm(found[0]) <= norm(found[n - 1]),
            "corner 0 must be the valid start nearest the top-left"
        );
    }

    /// Deterministic sensor noise of ±`amount` grey levels, then a 3 × 3 box blur.
    fn noisy_and_soft(frame: &Frame, amount: i32) -> Frame {
        let (w, h) = (frame.width, frame.height);
        let mut noisy = frame.clone();
        for y in 0..h {
            for x in 0..w {
                let mut n = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
                n ^= n >> 15;
                n = n.wrapping_mul(0x2C1B_3C6D);
                n ^= n >> 12;
                let noise = (n % (2 * amount as u32 + 1)) as i32 - amount;
                let v = (frame.pixel(x, y)[0] as i32 + noise).clamp(0, 255) as u8;
                noisy.set(x, y, [v; 3]);
            }
        }
        let mut soft = noisy.clone();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let mut sum = 0u32;
                for dy in 0..3 {
                    for dx in 0..3 {
                        sum += noisy.pixel(x + dx - 1, y + dy - 1)[0] as u32;
                    }
                }
                soft.set(x, y, [((sum + 4) / 9) as u8; 3]);
            }
        }
        soft
    }

    #[test]
    fn lens_round_trip() {
        let size = [1280, 720];
        for k1 in [-0.5, -0.2, -0.08, 0.0, 0.1, 0.5] {
            for k2 in [-0.5, -0.1, 0.0, 0.2, 0.5] {
                let lens = Lens { k1, k2 };
                for p in [
                    [0.0, 0.0],
                    [639.5, 359.5],
                    [100.0, 650.0],
                    [1279.0, 20.0],
                    [900.0, 300.0],
                ] {
                    let r = norm(sub(p, [639.5, 359.5])) / 734.3;
                    // Barrel lenses fold over towards the picture corners when strong:
                    // only points before the fold have one ideal pixel.
                    let r2 = r * r;
                    if 1.0 + 3.0 * k1 * r2 + 5.0 * k2 * r2 * r2 <= 0.1 {
                        continue;
                    }
                    let back = lens.undistort(lens.distort(p, size), size);
                    assert!(norm(sub(back, p)) < 1e-9, "{lens:?} {p:?} → {back:?}");
                }
            }
        }
        let barrel = Lens { k1: -0.1, k2: 0.0 };
        let corner = barrel.distort([0.0, 0.0], size);
        assert!(
            corner[0] > 0.0 && corner[1] > 0.0,
            "barrel pulls corners in"
        );
        assert_eq!(barrel.distort([639.5, 359.5], size), [639.5, 359.5]);
    }

    #[test]
    fn straight_down_corners_are_sub_pixel_exact() {
        let camera = Camera::down(0.4, 3.0);
        let frame = camera.picture(Lens::default());
        let truth = camera.truth(Lens::default());
        let found = find_corners(&frame, COLS, ROWS).expect("board");
        let (miss, reversed) = worst_miss(&found, &truth);
        println!("straight down: worst corner {miss:.4} px");
        assert!(miss < 0.1, "{miss}");
        assert!(
            !reversed,
            "the bottom-left start is nearer the top-left here"
        );
        follows_order_rule(&found, COLS as usize);

        // The same board asked as 6 × 9: the same corners, ordered for rows of 6.
        let swapped = find_corners(&frame, ROWS, COLS).expect("board");
        assert_eq!(swapped.len(), found.len());
        follows_order_rule(&swapped, ROWS as usize);
        for p in &swapped {
            let nearest = truth
                .iter()
                .map(|&t| norm(sub(*p, t)))
                .fold(f64::INFINITY, f64::min);
            assert!(nearest < 0.1);
        }

        let fit = fit(&found, COLS, ROWS, SQUARE, SIZE, true).expect("fit");
        println!(
            "straight down: rms {:.4} mm, max {:.4} mm, {:.4} mm/px, coverage {:.2}, {:?}",
            fit.rms_mm, fit.max_mm, fit.mm_per_px, fit.coverage, fit.lens
        );
        assert!(fit.rms_mm < 0.03 && (fit.mm_per_px - 0.4).abs() < 0.005);
        assert!(fit.lens.k1.abs() < 0.02);
    }

    #[test]
    fn tilted_camera_with_lens_is_calibrated() {
        let lens = Lens { k1: -0.08, k2: 0.0 };
        let camera = Camera {
            focal: 3000.0,
            distance: 1000.0,
            aim: middle(),
            tilt: 25.0,
            turn: 170.0,
        };
        let frame = camera.picture(lens);
        let truth = camera.truth(lens);
        let found = find_corners(&frame, COLS, ROWS).expect("board");
        let (miss, reversed) = worst_miss(&found, &truth);
        println!("tilted 25° + lens: worst corner {miss:.4} px, reversed {reversed}");
        assert!(miss < 0.1, "{miss}");
        follows_order_rule(&found, COLS as usize);

        let with = fit(&found, COLS, ROWS, SQUARE, SIZE, true).expect("fit");
        let without = fit(&found, COLS, ROWS, SQUARE, SIZE, false).expect("fit");
        println!(
            "tilted: coverage {:.2}, {:?}, rms {:.4} mm (max {:.4}); without lens rms {:.4} mm (max {:.4})",
            with.coverage, with.lens, with.rms_mm, with.max_mm, without.rms_mm, without.max_mm
        );
        assert!((with.lens.k1 + 0.08).abs() < 0.02, "{:?}", with.lens);
        assert_eq!(with.lens.k2, 0.0, "a board this size fits k1 only");
        assert!(with.rms_mm < 0.1, "{}", with.rms_mm);
        // Ignoring the lens leaves errors about 50 times larger (measured 0.36 mm rms,
        // 0.82 mm worst, against 0.007 mm rms, 0.013 mm worst with the lens).
        assert!(without.rms_mm > 0.2 && without.rms_mm > 10.0 * with.rms_mm);
        assert!(without.max_mm > 0.5);

        // Any point of the board, not only the corners: picture → undistort → matrix.
        let span = [(COLS - 1) as f64 * SQUARE, (ROWS - 1) as f64 * SQUARE];
        for (k, &corner) in found.iter().enumerate() {
            let board = calib::apply(&with.matrix, with.lens.undistort(corner, SIZE));
            let want = [
                (k % COLS as usize) as f64 * SQUARE,
                (k / COLS as usize) as f64 * SQUARE,
            ];
            assert!(norm(sub(board, want)) < 0.1, "corner {k}");
        }
        for p in [[37.5, 81.2], [180.0, 10.0], [-20.0, 120.0], [100.0, 62.5]] {
            let seen = lens.distort(camera.to_pixel(p), SIZE);
            let mut board = calib::apply(&with.matrix, with.lens.undistort(seen, SIZE));
            if reversed {
                board = [span[0] - board[0], span[1] - board[1]];
            }
            let off = norm(sub(board, p));
            assert!(off < 0.15, "{p:?} off by {off} mm");
        }
    }

    #[test]
    fn noise_and_blur_are_tolerated() {
        let camera = Camera {
            focal: 2500.0,
            distance: 1000.0,
            aim: middle(),
            tilt: 15.0,
            turn: -8.0,
        };
        let lens = Lens { k1: -0.05, k2: 0.0 };
        let frame = noisy_and_soft(&camera.picture(lens), 8);
        let truth = camera.truth(lens);
        let found = find_corners(&frame, COLS, ROWS).expect("board");
        let (miss, _) = worst_miss(&found, &truth);
        println!("noise ±8 and blur: worst corner {miss:.4} px");
        assert!(miss < 0.15, "{miss}");
        follows_order_rule(&found, COLS as usize);
    }

    #[test]
    fn a_board_cut_by_the_picture_edge_is_not_found() {
        // Two columns off the left edge; the top row off; a corner of the board off.
        for aim in [[300.0, 62.5], [100.0, -40.0], [-90.0, 150.0]] {
            let camera = Camera {
                aim,
                ..Camera::down(0.4, 3.0)
            };
            let frame = camera.picture(Lens::default());
            let result = find_corners(&frame, COLS, ROWS);
            println!("aim {aim:?}: {result:?}");
            assert!(
                matches!(
                    result,
                    Err(BoardError::NotFound { .. }) | Err(BoardError::NoGrid)
                ),
                "{result:?}"
            );
        }
        // A plain picture, and a board with more corners than asked.
        let flat = Frame::filled(320, 240, [120, 120, 120]);
        assert_eq!(
            find_corners(&flat, COLS, ROWS),
            Err(BoardError::NotFound {
                found: 0,
                wanted: 54
            })
        );
        let frame = Camera::down(0.4, 3.0).picture(Lens::default());
        assert!(find_corners(&frame, 7, 5).is_err());
    }

    #[test]
    fn a_board_is_found_without_its_size() {
        // Straight down; tilted through a bent lens; noisy and soft.
        let tilted = Camera {
            focal: 3000.0,
            distance: 1000.0,
            aim: middle(),
            tilt: 25.0,
            turn: 170.0,
        };
        let soft = Camera {
            focal: 2500.0,
            distance: 1000.0,
            aim: middle(),
            tilt: 15.0,
            turn: -8.0,
        };
        let bent = Lens { k1: -0.08, k2: 0.0 };
        let pictures = [
            ("straight", Camera::down(0.4, 3.0).picture(Lens::default())),
            ("tilted", tilted.picture(bent)),
            ("soft", noisy_and_soft(&soft.picture(bent), 8)),
        ];
        for (name, frame) in pictures {
            let (cols, rows, found) = find_any(&frame).expect(name);
            assert_eq!((cols, rows), (COLS, ROWS), "{name}");
            // The very corners, in the very order, that the size given finds.
            assert_eq!(
                found,
                find_corners(&frame, COLS, ROWS).expect(name),
                "{name}"
            );
        }

        // A board standing upright in the picture: columns are counted across the picture.
        let upright = Camera::down(0.4, 93.0);
        let frame = upright.picture(Lens::default());
        let (cols, rows, found) = find_any(&frame).expect("upright");
        assert_eq!((cols, rows), (ROWS, COLS));
        follows_order_rule(&found, ROWS as usize);
        let truth = upright.truth(Lens::default());
        for p in &found {
            let nearest = truth
                .iter()
                .map(|&t| norm(sub(*p, t)))
                .fold(f64::INFINITY, f64::min);
            assert!(nearest < 0.1);
        }
    }

    #[test]
    fn without_its_size_a_cut_board_is_found_as_the_part_that_shows() {
        // Two columns off the left edge; the top row off; a corner of the board off.
        for aim in [[300.0, 62.5], [100.0, -40.0], [-90.0, 150.0]] {
            let camera = Camera {
                aim,
                ..Camera::down(0.4, 3.0)
            };
            let frame = camera.picture(Lens::default());
            let truth = camera.truth(Lens::default());
            let (cols, rows, found) = find_any(&frame).expect("part of the board");
            println!("aim {aim:?}: {cols} × {rows}");
            assert_eq!(found.len(), (cols * rows) as usize);
            assert!(cols as usize >= MIN_ANY && rows as usize >= MIN_ANY);
            assert!(found.len() < truth.len());
            follows_order_rule(&found, cols as usize);
            // Every corner found is a true corner of the board, each one once.
            let mut taken = vec![false; truth.len()];
            for p in &found {
                let (k, miss) = truth
                    .iter()
                    .enumerate()
                    .map(|(k, &t)| (k, norm(sub(*p, t))))
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
                assert!(miss < 0.1 && !taken[k], "{p:?} misses by {miss}");
                taken[k] = true;
            }
            // And the part that shows fits a flat board as well as the whole one.
            let fit = fit(&found, cols, rows, SQUARE, SIZE, true).expect("fit");
            assert!(fit.rms_mm < 0.03, "{}", fit.rms_mm);
        }
    }

    #[test]
    fn without_its_size_nothing_else_passes_for_a_board() {
        let flat = Frame::filled(320, 240, [120, 120, 120]);
        assert_eq!(find_any(&flat), Err(BoardError::NoBoard { found: 0 }));
        let noise = noisy_and_soft(&Frame::filled(640, 480, [120, 120, 120]), 40);
        assert!(matches!(find_any(&noise), Err(BoardError::NoBoard { .. })));
        // A board of 2 × 2 inner corners is too little to go by.
        let small = render(
            2,
            2,
            40.0,
            &|p| [p[0] * 2.0 + 300.0, 400.0 - p[1] * 2.0],
            Lens::default(),
            SIZE,
        );
        assert!(matches!(find_any(&small), Err(BoardError::NoBoard { .. })));
        // A stray point beside a grid does not spoil it: the full table inside is taken.
        let mut grid = BTreeMap::new();
        let mut c = Vec::new();
        for a in 0..4 {
            for b in 0..3 {
                grid.insert((a, b), c.len());
                c.push([a as f64 * 10.0, b as f64 * 10.0]);
            }
        }
        grid.insert((4, 1), c.len());
        c.push([40.0, 10.0]);
        assert!(rectangle(&grid, &c).is_none());
        let table = biggest_rectangle(&grid, &c).expect("table");
        assert_eq!((table.len(), table[0].len()), (4, 3));
    }

    #[test]
    fn without_its_size_a_board_is_found_among_other_things() {
        // The board in the left half of the picture; the rest strewn with small checkered
        // patches, each a true corner of four squares, more of them than the board has.
        let camera = Camera {
            aim: [230.0, 62.5],
            ..Camera::down(0.4, 7.0)
        };
        let mut frame = camera.picture(Lens::default());
        let truth = camera.truth(Lens::default());
        let right = truth.iter().map(|p| p[0]).fold(0.0, f64::max) + 60.0;
        let mut seed = 12345u32;
        let mut next = |span: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) % span
        };
        let mut patches = 0;
        for _ in 0..90 {
            let (x, y) = (
                right as u32 + next(SIZE[0] - right as u32 - 40),
                10 + next(SIZE[1] - 50),
            );
            let half = 9 + next(8);
            for v in 0..2 * half {
                for u in 0..2 * half {
                    let dark = (u < half) != (v < half);
                    frame.set(x + u, y + v, if dark { [35; 3] } else { [220; 3] });
                }
            }
            patches += 1;
        }
        assert!(patches > truth.len());
        let (cols, rows, found) = find_any(&frame).expect("board");
        assert_eq!((cols, rows), (COLS, ROWS));
        let (miss, _) = worst_miss(&found, &truth);
        assert!(miss < 0.1, "{miss}");
    }

    #[test]
    fn fit_recovers_both_coefficients_from_a_big_board() {
        // Exact corners, board filling most of the picture: k1 and k2 both come back.
        let lens = Lens {
            k1: -0.12,
            k2: 0.04,
        };
        let camera = Camera {
            focal: 1000.0 / 0.21,
            distance: 1000.0,
            aim: middle(),
            tilt: 10.0,
            turn: 0.0,
        };
        let corners = camera.truth(lens);
        let fit = fit(&corners, COLS, ROWS, SQUARE, SIZE, true).expect("fit");
        println!(
            "big board: coverage {:.2} {:?} rms {:.2e}",
            fit.coverage, fit.lens, fit.rms_mm
        );
        assert!(fit.coverage > K2_COVERAGE);
        assert!((fit.lens.k1 + 0.12).abs() < 1e-4 && (fit.lens.k2 - 0.04).abs() < 1e-4);
        assert!(fit.max_mm < 1e-4);
        // A small board far in the middle cannot tell the lens: none is fitted.
        let small = Camera::down(1.5, 0.0).truth(lens);
        let fit = super::fit(&small, COLS, ROWS, SQUARE, SIZE, true).expect("fit");
        assert!(fit.coverage < K1_COVERAGE);
        assert_eq!(fit.lens, Lens::default());
        // Wrong sizes are refused.
        assert!(super::fit(&corners[1..], COLS, ROWS, SQUARE, SIZE, true).is_none());
        assert!(super::fit(&corners, COLS, ROWS, 0.0, SIZE, true).is_none());
    }

    #[test]
    fn find_corners_time() {
        let frame = Camera::down(0.4, 3.0).picture(Lens::default());
        let start = std::time::Instant::now();
        let runs = 5;
        for _ in 0..runs {
            find_corners(&frame, COLS, ROWS).expect("board");
        }
        let each = start.elapsed().as_secs_f64() * 1000.0 / runs as f64;
        println!("find_corners on 1280×720: {each:.1} ms (debug build is much slower)");
        let start = std::time::Instant::now();
        find_any(&frame).expect("board");
        let any = start.elapsed().as_secs_f64() * 1000.0;
        println!("find_any on 1280×720: {any:.1} ms");
    }
}
