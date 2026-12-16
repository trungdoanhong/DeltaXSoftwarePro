//! The Delta X calibration sheet: a ChArUco board (a chessboard whose light squares hold
//! ArUco markers of the 4 × 4 bit dictionary, `DICT_4X4_50`), 4 × 4 or 8 × 8 squares, as
//! printed for Delta X Software. The markers say where the board is and which way it turns,
//! so the sheet needs no corner count; its inner corners are then sharpened like a plain
//! chessboard's.
//!
//! ```text
//!  picture ─▶ dark blobs ─▶ four-sided ones ─▶ read 6 × 6 cells ─▶ marker ids + centres
//!                                                                     │
//!  inner corners ◀─ sharpen ◀─ predict from the markers around ◀─ board layout that fits
//! ```
//!
//! Layout: squares are numbered row by row; the markers sit on the squares where
//! (column + row) is even (or odd, on older sheets: both are tried) and marker `k` sits on
//! the k-th of those squares.
//!
//! OWNER: vision.

use crate::board::{self, Grey};
use crate::calib;
use crate::frame::Frame;

/// `DICT_4X4_50` of OpenCV's ArUco module: 16 bits per marker, row by row, the first bit
/// the highest; 1 is white.
const CODES: [u16; 50] = [
    0xb532, 0x0f9a, 0x332d, 0x9946, 0x549e, 0x79cd, 0x9e2e, 0xc4f2, 0xfeda, 0xcf56, 0xf991, 0x11a7,
    0x0eb7, 0x2a0f, 0x24b1, 0x263e, 0x4665, 0x6600, 0x6c5e, 0x76af, 0x868b, 0xb02b, 0xccd5, 0xdd82,
    0xfe47, 0x9471, 0xace4, 0xa554, 0x2123, 0x346f, 0x4415, 0x57b2, 0x9ecf, 0xf0cb, 0x08ae, 0x0929,
    0x1875, 0x04ff, 0x0df6, 0x1c5a, 0x1718, 0x2a28, 0x328c, 0x38b2, 0x24e8, 0x2eeb, 0x2d3f, 0x4b64,
    0x502e, 0x5013,
];

/// Board sizes (squares each way) printed by Delta X, and how many markers each must show.
const LAYOUTS: [(u32, usize); 2] = [(4, 5), (8, 12)];

/// A Delta X board found in a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Squares each way (4 or 8): the board has `squares − 1` inner corners each way.
    pub squares: u32,
    /// Markers read and in place.
    pub markers: u32,
    /// The inner corners in [`board::find_corners`]' order, sub-pixel.
    pub corners: Vec<[f64; 2]>,
}

/// A marker and its place on the board (squares).
type Placed = ([f64; 2], Seen);

/// One marker read in the picture.
#[derive(Clone, Copy, Debug)]
struct Seen {
    id: usize,
    centre: [f64; 2],
    /// Length of a side, pixels.
    side: f64,
}

/// The Delta X board in `frame`. `Err` says in plain words what is missing; it starts with
/// "no marker" when the picture shows no marker at all (then it is not a ChArUco sheet).
pub fn find(frame: &Frame) -> Result<Found, String> {
    let (squares, _, markers, grid) = find_grid(frame)?;
    let n = squares as usize - 1;
    let corners = board::order(&grid, n, n)
        .ok_or("the corners of the Delta X calibration sheet do not form a grid")?;
    Ok(Found {
        squares,
        markers,
        corners,
    })
}

/// A Delta X board found in a picture, its corners named by their place on the sheet (not
/// by how the picture is turned): what tracking needs to tell where the camera is.
#[derive(Clone, Debug, PartialEq)]
pub struct OnSheet {
    /// Squares each way (4 or 8).
    pub squares: u32,
    /// The squares that hold the markers: (column + row) % 2 == parity.
    pub parity: u32,
    /// Markers read and in place.
    pub markers: u32,
    /// Each inner corner: its place on the sheet in squares (column, row from the printed
    /// sheet's top left outer corner, 1 to squares − 1) and its pixel, sub-pixel.
    pub corners: Vec<([u32; 2], [f64; 2])>,
}

/// The Delta X board in `frame`, each corner with its place on the sheet. Errors as
/// [`find`].
pub fn find_on_sheet(frame: &Frame) -> Result<OnSheet, String> {
    let (squares, parity, markers, grid) = find_grid(frame)?;
    let mut corners = Vec::new();
    for row in 0..grid[0].len() {
        for (column, list) in grid.iter().enumerate() {
            corners.push(([column as u32 + 1, row as u32 + 1], list[row]));
        }
    }
    Ok(OnSheet {
        squares,
        parity,
        markers,
        corners,
    })
}

/// The board's size, the parity of its marker squares, the markers in place and its inner
/// corners as `grid[column][row]` (corner (column + 1, row + 1) of the sheet in squares).
type Grid = (u32, u32, u32, Vec<Vec<[f64; 2]>>);

fn find_grid(frame: &Frame) -> Result<Grid, String> {
    let grey = Grey::of(frame);
    let seen = markers(&grey);
    if seen.is_empty() {
        return Err("no marker of a Delta X calibration sheet was found".into());
    }
    let mut best: Option<(Vec<Placed>, u32, u32)> = None;
    for (squares, least) in LAYOUTS {
        for parity in [0, 1] {
            let Some(placed) = place(&seen, squares, parity, least) else {
                continue;
            };
            if best.as_ref().is_none_or(|(b, _, _)| placed.len() > b.len()) {
                best = Some((placed, squares, parity));
            }
        }
    }
    let Some((placed, squares, parity)) = best else {
        return Err(format!(
            "{} markers of a Delta X calibration sheet were read, too few or out of place: \
             show the whole sheet, sharp, without glare",
            seen.len()
        ));
    };
    let blurred = grey.blurred();
    let n = squares as usize - 1;
    let mut grid = vec![vec![[0.0; 2]; n]; n];
    for (a, column) in grid.iter_mut().enumerate() {
        for (b, slot) in column.iter_mut().enumerate() {
            let at = [(a + 1) as f64, (b + 1) as f64];
            *slot = sharpen(&blurred, &placed, at).ok_or_else(|| {
                "a corner of the Delta X calibration sheet is not sharp or is hidden: show \
                 the whole sheet, sharp, without glare"
                    .to_string()
            })?;
        }
    }
    if !board::unfolded(&grid) {
        return Err("the corners of the Delta X calibration sheet do not form a grid".into());
    }
    Ok((squares, parity, placed.len() as u32, grid))
}

// ---------------------------------------------------------------------------------------
// Markers.

/// Every marker the picture shows, each id once.
fn markers(g: &Grey) -> Vec<Seen> {
    let mut out: Vec<Seen> = Vec::new();
    let short = g.w.min(g.h);
    // A small window keeps markers apart under uneven light; a large one fills big markers.
    for window in [short / 20, short / 8] {
        let dark = threshold(g, window.max(7) | 1, 8.0);
        for blob in blobs(&dark, g.w, g.h) {
            let Some(quad) = quad(&blob) else {
                continue;
            };
            let Some(id) = read(g, &quad) else {
                continue;
            };
            let centre = diagonals(&quad);
            let side = (0..4)
                .map(|i| norm(sub(quad[(i + 1) % 4], quad[i])))
                .sum::<f64>()
                / 4.0;
            match out.iter().position(|s| s.id == id) {
                Some(i) if norm(sub(out[i].centre, centre)) < 0.5 * side => {}
                // The same id in two places: neither can be trusted.
                Some(i) => out[i].side = f64::NAN,
                None => out.push(Seen { id, centre, side }),
            }
        }
    }
    out.retain(|s| s.side.is_finite());
    out
}

/// Dark pixels: darker by `margin` than the mean of the `window` × `window` around them.
fn threshold(g: &Grey, window: usize, margin: f32) -> Vec<bool> {
    let (w, h) = (g.w, g.h);
    let mut sum = vec![0.0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0.0;
        for x in 0..w {
            row += g.px[y * w + x] as f64;
            sum[(y + 1) * (w + 1) + x + 1] = sum[y * (w + 1) + x + 1] + row;
        }
    }
    let r = window / 2;
    let mut dark = vec![false; w * h];
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(r), (y + r + 1).min(h));
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(w));
            let total = sum[y1 * (w + 1) + x1] - sum[y0 * (w + 1) + x1] - sum[y1 * (w + 1) + x0]
                + sum[y0 * (w + 1) + x0];
            let mean = total / ((y1 - y0) * (x1 - x0)) as f64;
            dark[y * w + x] = (g.px[y * w + x] as f64) < mean - margin as f64;
        }
    }
    dark
}

/// The outline pixels (x, y) of every dark blob of a plausible marker size.
fn blobs(dark: &[bool], w: usize, h: usize) -> Vec<Vec<[usize; 2]>> {
    let mut label = vec![u32::MAX; w * h];
    let mut out = Vec::new();
    let largest = (w.min(h) / 2) as isize;
    for start in 0..w * h {
        if !dark[start] || label[start] != u32::MAX {
            continue;
        }
        let id = out.len() as u32;
        let mut stack = vec![start];
        label[start] = id;
        let mut members = Vec::new();
        while let Some(i) = stack.pop() {
            members.push(i);
            let (x, y) = (i % w, i / w);
            let mut visit = |j: usize| {
                if dark[j] && label[j] == u32::MAX {
                    label[j] = id;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        let (mut x0, mut x1, mut y0, mut y1) = (isize::MAX, 0isize, isize::MAX, 0isize);
        for &i in &members {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
        let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
        let fits = members.len() >= 60
            && bw >= 12
            && bh >= 12
            && bw <= largest
            && bh <= largest
            // Touching the picture edge: maybe cut off.
            && x0 > 0
            && y0 > 0
            && x1 < w as isize - 1
            && y1 < h as isize - 1;
        let outline = if fits {
            members
                .iter()
                // Not on the picture edge (checked above): every neighbour exists.
                .filter(|&&i| [i - 1, i + 1, i - w, i + w].iter().any(|&j| label[j] != id))
                .map(|&i| [i % w, i / w])
                .collect()
        } else {
            Vec::new()
        };
        out.push(outline);
    }
    out.retain(|o| !o.is_empty());
    out
}

/// The four corners of a four-sided outline, clockwise on screen, or `None` when the
/// outline is not four-sided.
fn quad(outline: &[[usize; 2]]) -> Option<[[f64; 2]; 4]> {
    let pts: Vec<[f64; 2]> = outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    let n = pts.len() as f64;
    let c = [
        pts.iter().map(|p| p[0]).sum::<f64>() / n,
        pts.iter().map(|p| p[1]).sum::<f64>() / n,
    ];
    let far = |from: [f64; 2]| {
        pts.iter()
            .cloned()
            .max_by(|a, b| dist2(*a, from).total_cmp(&dist2(*b, from)))
    };
    let p1 = far(c)?;
    let p2 = far(p1)?;
    let d = sub(p2, p1);
    let span = norm(d);
    if span < 10.0 {
        return None;
    }
    let side = |p: &[f64; 2]| cross(d, sub(*p, p1)) / span;
    let p3 = pts
        .iter()
        .cloned()
        .max_by(|a, b| side(a).total_cmp(&side(b)))?;
    let p4 = pts
        .iter()
        .cloned()
        .min_by(|a, b| side(a).total_cmp(&side(b)))?;
    // A square seen at a slant still has its other corners well off the diagonal.
    if side(&p3) < 0.25 * span || -side(&p4) < 0.25 * span {
        return None;
    }
    let mut q = [p1, p3, p2, p4];
    // Clockwise on screen (v down): positive turn.
    if cross(sub(q[1], q[0]), sub(q[2], q[0])) < 0.0 {
        q.swap(1, 3);
    }
    // The outline must hug the four sides: few outline pixels far from every side.
    let off = pts
        .iter()
        .filter(|p| {
            (0..4)
                .map(|i| segment_distance(**p, q[i], q[(i + 1) % 4]))
                .fold(f64::INFINITY, f64::min)
                > 0.08 * span + 1.5
        })
        .count();
    // Holes inside the marker have outlines too: allow them, but not a ragged shape.
    let near = pts.len() - off;
    let perimeter: f64 = (0..4).map(|i| norm(sub(q[(i + 1) % 4], q[i]))).sum();
    (near as f64 > 0.6 * perimeter).then_some(q)
}

/// The marker id in the quad, reading its 6 × 6 cells (a black border round 4 × 4 bits).
fn read(g: &Grey, q: &[[f64; 2]; 4]) -> Option<usize> {
    let unit = [[0.0, 0.0], [6.0, 0.0], [6.0, 6.0], [0.0, 6.0]];
    let h = board::homography(&unit, q)?;
    let mut cells = [0.0f64; 36];
    for r in 0..6 {
        for c in 0..6 {
            let mut sum = 0.0;
            for (dx, dy) in [(0.5, 0.5), (0.3, 0.3), (0.7, 0.3), (0.3, 0.7), (0.7, 0.7)] {
                let p = calib::apply(&h, [c as f64 + dx, r as f64 + dy]);
                sum += g.at(p[0], p[1]);
            }
            cells[r * 6 + c] = sum / 5.0;
        }
    }
    let split = otsu(&cells)?;
    let border = |i: usize| {
        let (r, c) = (i / 6, i % 6);
        r == 0 || r == 5 || c == 0 || c == 5
    };
    let light_border = (0..36).filter(|&i| border(i) && cells[i] > split).count();
    if light_border > 1 {
        return None;
    }
    let mut bits = 0u16;
    for r in 0..4 {
        for c in 0..4 {
            bits <<= 1;
            if cells[(r + 1) * 6 + c + 1] > split {
                bits |= 1;
            }
        }
    }
    identify(bits)
}

/// The split between dark and light cells (Otsu), `None` without enough contrast.
fn otsu(v: &[f64]) -> Option<f64> {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let (mut best, mut at) = (0.0, None);
    for k in 1..s.len() {
        let (a, b) = (&s[..k], &s[k..]);
        let (ma, mb) = (
            a.iter().sum::<f64>() / a.len() as f64,
            b.iter().sum::<f64>() / b.len() as f64,
        );
        let score = a.len() as f64 * b.len() as f64 * (mb - ma).powi(2);
        if score > best && mb - ma > 30.0 {
            best = score;
            at = Some((ma + mb) / 2.0);
        }
    }
    at
}

/// The id of a 4 × 4 bit pattern seen in any turn: exact, or one bit wrong (different
/// markers differ in at least 4 bits); seen mirrored, exact only.
fn identify(bits: u16) -> Option<usize> {
    let turned = |mut b: u16| {
        let mut out = [0u16; 4];
        for slot in &mut out {
            *slot = b;
            b = turn(b);
        }
        out
    };
    let plain = turned(bits);
    let mirrored = turned(mirror(bits));
    let mut found = None;
    for (id, &code) in CODES.iter().enumerate() {
        let near = plain.iter().any(|&b| (b ^ code).count_ones() <= 1) || mirrored.contains(&code);
        if near {
            if found.is_some() {
                return None;
            }
            found = Some(id);
        }
    }
    found
}

fn bit(b: u16, r: usize, c: usize) -> u16 {
    (b >> (15 - (r * 4 + c))) & 1
}

/// A quarter turn.
fn turn(b: u16) -> u16 {
    let mut out = 0u16;
    for r in 0..4 {
        for c in 0..4 {
            out = (out << 1) | bit(b, 3 - c, r);
        }
    }
    out
}

fn mirror(b: u16) -> u16 {
    let mut out = 0u16;
    for r in 0..4 {
        for c in 0..4 {
            out = (out << 1) | bit(b, r, 3 - c);
        }
    }
    out
}

/// Where the diagonals of a quad cross: its centre seen in perspective.
fn diagonals(q: &[[f64; 2]; 4]) -> [f64; 2] {
    let (a, b) = (sub(q[2], q[0]), sub(q[3], q[1]));
    let d = cross(a, b);
    if d.abs() < 1e-9 {
        return [
            q.iter().map(|p| p[0]).sum::<f64>() / 4.0,
            q.iter().map(|p| p[1]).sum::<f64>() / 4.0,
        ];
    }
    let t = cross(sub(q[1], q[0]), b) / d;
    [q[0][0] + t * a[0], q[0][1] + t * a[1]]
}

// ---------------------------------------------------------------------------------------
// The board.

/// Board position (squares) of every marker that fits the layout, or `None` when too few
/// fit or they do not reach all four edges of the board.
fn place(seen: &[Seen], squares: u32, parity: u32, least: usize) -> Option<Vec<Placed>> {
    let layout: Vec<[f64; 2]> = (0..squares)
        .flat_map(|y| (0..squares).map(move |x| (x, y)))
        .filter(|(x, y)| (x + y) % 2 == parity)
        .map(|(x, y)| [x as f64 + 0.5, y as f64 + 0.5])
        .collect();
    let mut placed: Vec<Placed> = seen
        .iter()
        .filter(|s| s.id < layout.len())
        .map(|s| (layout[s.id], *s))
        .collect();
    // Drop the worst marker until the rest fit one view of the board.
    loop {
        if placed.len() < least {
            return None;
        }
        let from: Vec<[f64; 2]> = placed.iter().map(|p| p.0).collect();
        let to: Vec<[f64; 2]> = placed.iter().map(|p| p.1.centre).collect();
        let h = board::homography(&from, &to)?;
        let misses: Vec<f64> = placed
            .iter()
            .map(|(b, s)| norm(sub(calib::apply(&h, *b), s.centre)) / s.side)
            .collect();
        let (worst, miss) = misses
            .iter()
            .cloned()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        if miss <= 0.15 {
            break;
        }
        placed.remove(worst);
    }
    // Every edge of the board held by a marker: nothing is guessed beyond them.
    let last = squares as f64 - 1.0;
    let reach = |f: &dyn Fn(&[f64; 2]) -> bool| placed.iter().any(|(b, _)| f(b));
    let edges = reach(&|b| b[0] < 1.0)
        && reach(&|b| b[0] > last)
        && reach(&|b| b[1] < 1.0)
        && reach(&|b| b[1] > last);
    edges.then_some(placed)
}

/// The inner corner at board position `at` (squares): predicted from the markers nearest
/// to it (which follow the lens bend there), then sharpened in the light margin round the
/// markers.
fn sharpen(g: &Grey, placed: &[Placed], at: [f64; 2]) -> Option<[f64; 2]> {
    let mut near: Vec<&Placed> = placed.iter().collect();
    near.sort_by(|a, b| dist2(a.0, at).total_cmp(&dist2(b.0, at)));
    near.truncate(6);
    let from: Vec<[f64; 2]> = near.iter().map(|p| p.0).collect();
    let to: Vec<[f64; 2]> = near.iter().map(|p| p.1.centre).collect();
    let h = board::homography(&from, &to)?;
    let guess = calib::apply(&h, at);
    // Pixels per square here.
    let j = board::jacobian(&h, at);
    let square = (j[0][0] * j[1][1] - j[0][1] * j[1][0]).abs().sqrt();
    // A small window first (the markers' borders lie close to the corner); a corner that
    // does not settle in it, under grey squares or a slanted view, gets a wider one.
    let small = (0.07 * square).round().clamp(2.0, 12.0) as i32;
    let wide = (0.12 * square).round().clamp(3.0, 12.0) as i32;
    [small, wide].into_iter().find_map(|half| {
        board::subpixel(g, guess, half).filter(|sharp| norm(sub(*sharp, guess)) < 0.2 * square)
    })
}

// ---------------------------------------------------------------------------------------
// Drawing a sheet.

/// For tests: draw a Delta X sheet of `squares` × `squares` squares of `square_mm`, markers
/// taking `marker_share` of their square, on squares of `parity`, seen through `to_pixel`
/// (sheet mm, origin at the board's outer corner → ideal pixel) and `lens`.
pub fn render(
    squares: u32,
    parity: u32,
    square_mm: f64,
    marker_share: f64,
    to_pixel: &dyn Fn([f64; 2]) -> [f64; 2],
    lens: board::Lens,
    size: [u32; 2],
) -> Frame {
    const INK: u8 = 25;
    const PAPER: u8 = 230;
    let n = squares as i64;
    let shade = |p: [f64; 2]| -> u8 {
        let (x, y) = (p[0] / square_mm, p[1] / square_mm);
        if x < 0.0 || y < 0.0 || x >= n as f64 || y >= n as f64 {
            return PAPER;
        }
        let (i, j) = (x.floor() as i64, y.floor() as i64);
        if (i + j) % 2 != parity as i64 {
            return INK;
        }
        let k = (0..n * n)
            .filter(|s| (s % n + s / n) % 2 == parity as i64)
            .position(|s| s == j * n + i)
            .unwrap_or(0);
        // Inside the square: margin, then the 6 × 6 cells of the marker.
        let margin = (1.0 - marker_share) / 2.0;
        let (u, v) = (
            (x - i as f64 - margin) / marker_share,
            (y - j as f64 - margin) / marker_share,
        );
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return PAPER;
        }
        let (c, r) = ((u * 6.0).floor() as usize, (v * 6.0).floor() as usize);
        if r == 0 || r == 5 || c == 0 || c == 5 || k >= CODES.len() {
            return INK;
        }
        if bit(CODES[k], r - 1, c - 1) == 1 {
            PAPER
        } else {
            INK
        }
    };
    let s = square_mm;
    board::render_sheet(
        [-s, -s],
        [(n + 1) as f64 * s, (n + 1) as f64 * s],
        &shade,
        to_pixel,
        lens,
        size,
    )
}

/// Every black square of a printable board, in mm from its upper left corner.
/// Share the same dictionary, border and marker order across vector formats.
pub fn sheet_ink(
    squares: u32,
    parity: u32,
    s: f64,
    marker_share: f64,
    mut rect: impl FnMut(f64, f64, f64),
) {
    let n = squares as usize;
    let mut k = 0;
    for j in 0..n {
        for i in 0..n {
            let (x, y) = (i as f64 * s, j as f64 * s);
            if (i + j) % 2 != parity as usize {
                rect(x, y, s);
                continue;
            }
            let cell = s * marker_share / 6.0;
            let start = s * (1.0 - marker_share) / 2.0;
            for r in 0..6 {
                for c in 0..6 {
                    let border = r == 0 || r == 5 || c == 0 || c == 5;
                    if border || k >= CODES.len() || bit(CODES[k], r - 1, c - 1) == 0 {
                        rect(
                            x + start + c as f64 * cell,
                            y + start + r as f64 * cell,
                            cell,
                        );
                    }
                }
            }
            k += 1;
        }
    }
}

/// A Delta X sheet to print at true size: an SVG page in millimetres, `squares` × `squares`
/// squares of `square_mm`, markers taking `marker_share` of their square on the squares of
/// `parity`, with a line under it saying its size (to check the print with a ruler).
pub fn sheet_svg(squares: u32, parity: u32, square_mm: f64, marker_share: f64) -> String {
    let n = squares as usize;
    let s = square_mm;
    let margin = 10.0;
    let side = n as f64 * s;
    let (w, h) = (side + 2.0 * margin, side + 2.0 * margin + 12.0);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" \
         viewBox=\"0 0 {w} {h}\">\n<rect width=\"{w}\" height=\"{h}\" fill=\"#fff\"/>\n\
         <g fill=\"#000\" shape-rendering=\"crispEdges\">\n"
    );
    sheet_ink(squares, parity, s, marker_share, |x, y, a| {
        out.push_str(&format!(
            "<rect x=\"{:.3}\" y=\"{:.3}\" width=\"{a:.3}\" height=\"{a:.3}\"/>\n",
            margin + x,
            margin + y
        ));
    });
    out.push_str(&format!(
        "</g>\n<text x=\"{margin}\" y=\"{:.1}\" font-family=\"sans-serif\" font-size=\"4\">\
         Delta X sheet {n} × {n}, squares {s} mm: measure one square after printing.</text>\n</svg>\n",
        margin + side + 8.0
    ));
    out
}

// ---------------------------------------------------------------------------------------
// Small vector helpers.

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn norm(a: [f64; 2]) -> f64 {
    a[0].hypot(a[1])
}

fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = sub(a, b);
    d[0] * d[0] + d[1] * d[1]
}

fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = sub(b, a);
    let len2 = d[0] * d[0] + d[1] * d[1];
    let t = if len2 > 0.0 {
        ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2
    } else {
        0.0
    }
    .clamp(0.0, 1.0);
    norm(sub(p, [a[0] + t * d[0], a[1] + t * d[1]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_turn_four_times_is_no_turn() {
        for &code in &CODES {
            assert_eq!(turn(turn(turn(turn(code)))), code);
            assert_eq!(mirror(mirror(code)), code);
            assert_eq!(identify(code), CODES.iter().position(|&c| c == code));
            assert_eq!(
                identify(turn(code ^ 0x0100)),
                CODES.iter().position(|&c| c == code)
            );
        }
    }

    /// A camera straight above, turned and a little slanted.
    fn view(p: [f64; 2]) -> [f64; 2] {
        let (c, s) = (0.3f64.cos(), 0.3f64.sin());
        let (x, y) = (p[0] - 50.0, p[1] - 50.0);
        let (x, y) = (x * c - y * s, x * s + y * c);
        let z = 1000.0 + 0.15 * y;
        [640.0 + 3000.0 * x / z, 360.0 + 3000.0 * y / z]
    }

    #[test]
    fn the_delta_x_sheet_is_found_with_its_corners_where_the_squares_meet() {
        for (squares, parity) in [(4, 0), (4, 1), (8, 0)] {
            let square = 100.0 / squares as f64;
            let lens = board::Lens { k1: -0.05, k2: 0.0 };
            let size = [1280, 720];
            let frame = render(squares, parity, square, 0.8, &view, lens, size);
            let found = find(&frame).unwrap_or_else(|e| panic!("{squares} {parity}: {e}"));
            assert_eq!(found.squares, squares);
            let n = squares as usize - 1;
            assert_eq!(found.corners.len(), n * n);
            // Every corner lies on a true corner of the sheet.
            for c in &found.corners {
                let best = (1..squares)
                    .flat_map(|i| (1..squares).map(move |j| (i, j)))
                    .map(|(i, j)| {
                        let truth =
                            lens.distort(view([i as f64 * square, j as f64 * square]), size);
                        norm(sub(*c, truth))
                    })
                    .fold(f64::INFINITY, f64::min);
                assert!(
                    best < 0.15,
                    "{squares} {parity}: corner {c:?} is {best:.3} px off"
                );
            }
            // And they fit the board as a plain chessboard of that size would.
            let fit = board::fit(&found.corners, n as u32, n as u32, square, size, true).unwrap();
            assert!(fit.rms_mm < 0.05, "{fit:?}");
        }
    }

    #[test]
    fn a_plain_picture_has_no_marker() {
        let frame = board::render(9, 6, 15.0, &view, board::Lens::default(), [1280, 720]);
        assert!(find(&frame).unwrap_err().starts_with("no marker"));
    }
}
