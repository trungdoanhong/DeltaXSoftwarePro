//! Printed text (lot numbers, dates, serials) read with a font taught from samples: the
//! user draws a box round one line on a picture and types what it says; each character's
//! picture is kept. Reading finds lines of characters turned any way, straightens each,
//! cuts it into characters and gives each the taught character it looks most like, only
//! among those the line's format allows at its place (a digit where the format has `9`):
//! `8` and `B`, `0` and `O` are then never confused. Solid print and dot-matrix (inkjet)
//! print are both read: the dots of a character are joined before it is cut out.

use crate::shape::Gray;
use deltax_contract::{TextFont, TextGlyph};

/// Columns and rows of a character's picture.
pub const GW: usize = 12;
pub const GH: usize = 16;
/// Width of a character's cell, in line heights: wide enough for the widest capital.
const CELL: f64 = 0.8;
/// Gap between two characters that is a space, in line heights.
const SPACE: f64 = 0.5;
/// Samples kept for one character.
const SAMPLES: usize = 3;
/// Pixels of the straightened line per line height.
const STRIP_H: f64 = 32.0;

/// A taught font: a picture of each character seen on the samples.
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    /// Height of a line of capitals, pixels.
    pub height: f64,
    /// The ink is darker than the label.
    pub dark: bool,
    /// Each character with its picture: `GW` × `GH` darkness, 0–1, row by row.
    pub glyphs: Vec<(char, Vec<f32>)>,
}

impl Font {
    /// The characters it knows, each once, in the order taught.
    pub fn chars(&self) -> Vec<char> {
        let mut out: Vec<char> = Vec::new();
        for (c, _) in &self.glyphs {
            if !out.contains(c) {
                out.push(*c);
            }
        }
        out
    }
}

/// A line of text read.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    /// How much its least clear character looks like the one it was read as, 0–1.
    pub score: f64,
    /// Pixels of the picture: top left, top right, bottom right, bottom left, as it reads.
    pub corners: [[f64; 2]; 4],
}

impl Line {
    pub fn centre(&self) -> [f64; 2] {
        let c = &self.corners;
        [
            (c[0][0] + c[1][0] + c[2][0] + c[3][0]) / 4.0,
            (c[0][1] + c[1][1] + c[2][1] + c[3][1]) / 4.0,
        ]
    }

    /// The way it reads, degrees counter-clockwise on screen, in (−180, 180].
    pub fn angle(&self) -> f64 {
        let [a, b] = [self.corners[0], self.corners[1]];
        let deg = (-(b[1] - a[1])).atan2(b[0] - a[0]).to_degrees();
        if deg <= -180.0 {
            deg + 360.0
        } else {
            deg
        }
    }

    /// Its length and its height, pixels.
    pub fn size(&self) -> (f64, f64) {
        let d = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
        (
            d(self.corners[0], self.corners[1]),
            d(self.corners[0], self.corners[3]),
        )
    }
}

/// What a format allows at one place.
#[derive(Clone, Debug, PartialEq)]
enum Slot {
    Digit,
    Letter,
    Any,
    Exactly(char),
}

impl Slot {
    fn allows(&self, c: char) -> bool {
        match self {
            Slot::Digit => c.is_ascii_digit(),
            Slot::Letter => c.is_alphabetic(),
            Slot::Any => true,
            Slot::Exactly(x) => *x == c,
        }
    }
}

/// A format: `9` a digit, `A` a letter, `*` any character, a space a space, `\` before a
/// character that character itself, any other character itself. The places, and after
/// which of them a space comes.
fn parse_format(format: &str) -> (Vec<Slot>, Vec<usize>) {
    let mut slots = Vec::new();
    let mut spaces = Vec::new();
    let mut chars = format.trim().chars();
    while let Some(c) = chars.next() {
        let slot = match c {
            ' ' => {
                if !slots.is_empty() && spaces.last() != Some(&slots.len()) {
                    spaces.push(slots.len());
                }
                continue;
            }
            '9' => Slot::Digit,
            'A' => Slot::Letter,
            '*' => Slot::Any,
            '\\' => match chars.next() {
                Some(x) => Slot::Exactly(x),
                None => break,
            },
            x => Slot::Exactly(x),
        };
        slots.push(slot);
    }
    (slots, spaces)
}

/// The characters a format needs taught: those it names itself.
pub fn format_needs(format: &str) -> Vec<char> {
    let (slots, _) = parse_format(format);
    let mut out = Vec::new();
    for slot in slots {
        if let Slot::Exactly(c) = slot {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

/// The format a sample's text suggests: each digit a `9`, everything else itself.
pub fn suggest_format(text: &str) -> String {
    let mut out = String::new();
    for c in text.trim().chars() {
        match c {
            '0'..='9' => out.push('9'),
            'A' | '*' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

impl Font {
    /// A stored font, its height `scale` times larger (frame pixels for the job's image
    /// pixels); characters stored wrongly are left out.
    pub fn of(font: &TextFont, scale: f64) -> Self {
        Self {
            height: font.height * scale,
            dark: font.dark,
            glyphs: font
                .glyphs
                .iter()
                .filter_map(|g| {
                    let mut chars = g.ch.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) => decode(&g.cells).map(|v| (c, v)),
                        _ => None,
                    }
                })
                .collect(),
        }
    }

    /// The font to store, its height divided by `scale`.
    pub fn stored(&self, scale: f64) -> TextFont {
        TextFont {
            height: self.height / scale,
            dark: self.dark,
            glyphs: self
                .glyphs
                .iter()
                .map(|(c, v)| TextGlyph {
                    ch: c.to_string(),
                    cells: encode(v),
                })
                .collect(),
        }
    }
}

// ── teaching ──

/// Teach the characters of `text` from the one line of text on `g` (a box drawn round
/// it, reading left to right, turned less than a quarter turn), added to `font`.
pub fn teach(g: &Gray, text: &str, font: Option<&Font>) -> Result<Font, String> {
    let wanted: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if wanted.is_empty() {
        return Err("Type what the sample says.".into());
    }
    // The ink: darker or lighter than the label, the smaller share of the box.
    let dark = font
        .map(|f| f.dark)
        .unwrap_or(Levels::of(g).dark_share < 0.5);
    // As reading sees it: dark ink on white, against the paper round each pixel within
    // the same reach.
    let radius = REACH * rough_height(g, dark).unwrap_or(0.5 * g.w.min(g.h) as f64);
    let g = &flattened(g, radius.round().max(3.0) as usize, dark);
    let levels = Levels::of(g);
    let mask = ink(g, &levels, true);
    // The line from all its ink: the way it runs, and its height across.
    let points: Vec<[f64; 2]> = (0..g.w * g.h)
        .filter(|&i| mask[i])
        .map(|i| [(i % g.w) as f64 + 0.5, (i / g.w) as f64 + 0.5])
        .collect();
    if points.len() < 20 {
        return Err("No text in the box.".into());
    }
    let line = Cloud { points };
    let (mut origin, mut dir, length) = line.axis();
    if line.elongation() < 2.0 {
        // Too short to tell its way: as the box lies.
        let (xs, ys): (Vec<f64>, Vec<f64>) = line.points.iter().map(|p| (p[0], p[1])).unzip();
        let lo = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mid = ys.iter().sum::<f64>() / ys.len() as f64;
        (origin, dir) = ([lo, mid], [1.0, 0.0]);
        return teach_on(g, font, &levels, dark, origin, dir, hi - lo, &line, wanted);
    }
    if dir[0] < 0.0 {
        // A sample reads left to right.
        origin = [origin[0] + dir[0] * length, origin[1] + dir[1] * length];
        dir = [-dir[0], -dir[1]];
    }
    teach_on(g, font, &levels, dark, origin, dir, length, &line, wanted)
}

/// The height of the one line of ink on `g`, roughly: its spread across the way it
/// runs, the extremes left out.
fn rough_height(g: &Gray, dark: bool) -> Option<f64> {
    let mask = ink(g, &Levels::of(g), dark);
    let points: Vec<[f64; 2]> = (0..g.w * g.h)
        .filter(|&i| mask[i])
        .map(|i| [(i % g.w) as f64 + 0.5, (i / g.w) as f64 + 0.5])
        .collect();
    if points.len() < 20 {
        return None;
    }
    let line = Cloud { points };
    let (origin, dir, _) = line.axis();
    let normal = if line.elongation() < 2.0 {
        [0.0, 1.0]
    } else {
        [-dir[1], dir[0]]
    };
    let mut offs: Vec<f64> = line
        .points
        .iter()
        .map(|p| (p[0] - origin[0]) * normal[0] + (p[1] - origin[1]) * normal[1])
        .collect();
    offs.sort_by(f64::total_cmp);
    let pick = |q: f64| offs[((offs.len() - 1) as f64 * q) as usize];
    Some((pick(0.99) - pick(0.01)).max(4.0))
}

/// Teaching once the line's way is known.
#[allow(clippy::too_many_arguments)]
fn teach_on(
    g: &Gray,
    font: Option<&Font>,
    levels: &Levels,
    dark: bool,
    origin: [f64; 2],
    dir: [f64; 2],
    length: f64,
    line: &Cloud,
    wanted: Vec<char>,
) -> Result<Font, String> {
    // Across the line: where its ink is, the extremes left out.
    let normal = [-dir[1], dir[0]];
    let mut offs: Vec<f64> = line
        .points
        .iter()
        .map(|p| (p[0] - origin[0]) * normal[0] + (p[1] - origin[1]) * normal[1])
        .collect();
    offs.sort_by(f64::total_cmp);
    let pick = |q: f64| offs[((offs.len() - 1) as f64 * q) as usize];
    let (lo, hi) = (pick(0.01), pick(0.99));
    let height = (hi - lo).max(4.0);
    let mid = 0.5 * (lo + hi);
    let start = [origin[0] + normal[0] * mid, origin[1] + normal[1] * mid];
    let strip = Strip::sample(g, start, dir, length, height, levels, true);
    let cut = strip.cut();
    let found: Vec<Vec<f32>> = cut.chars.into_iter().map(|c| c.cells).collect();
    if found.len() != wanted.len() {
        return Err(format!(
            "{} characters were found in the box, the text has {}: draw the box round one line, with nothing else in it, and type exactly what it says.",
            found.len(),
            wanted.len()
        ));
    }
    let mut out = font.cloned().unwrap_or(Font {
        height,
        dark,
        glyphs: Vec::new(),
    });
    if font.is_some() {
        // The mean of the heights taught.
        out.height = 0.5 * (out.height + height);
    }
    for (c, cells) in wanted.into_iter().zip(found) {
        let same: Vec<&Vec<f32>> = out
            .glyphs
            .iter()
            .filter(|(g, _)| *g == c)
            .map(|(_, v)| v)
            .collect();
        if same.len() >= SAMPLES || same.iter().any(|v| likeness(v, &cells) > 0.97) {
            continue;
        }
        out.glyphs.push((c, cells));
    }
    Ok(out)
}

// ── reading ──

/// The lines on `g` that read in `format` (any line of taught characters when it is
/// empty), each read whichever way round it lies, with every character at least
/// `min_score` like its taught one.
pub fn read(g: &Gray, font: &Font, format: &str, min_score: f64) -> Vec<Line> {
    if font.glyphs.is_empty() {
        return Vec::new();
    }
    // Labels on a darker or busier ground: each pixel against the paper round it, far
    // enough to pass a whole stroke.
    let g = &flattened(
        g,
        (REACH * font.height).round().max(3.0) as usize,
        font.dark,
    );
    let levels = Levels::of(g);
    // Lines are found from clear ink: the grain of the ground stays out.
    let inked: Vec<f32> =
        g.px.iter()
            .map(|&v| {
                ((levels.threshold - v) / (levels.threshold - levels.low).max(1.0)).clamp(0.0, 1.0)
            })
            .collect();
    let (slots, spaces) = parse_format(format);
    let prepared: Vec<(char, Vec<f32>)> = font
        .glyphs
        .iter()
        .map(|(c, v)| (*c, normalised(v)))
        .collect();
    let mut out = Vec::new();
    for line in find_lines(g, &inked, font.height) {
        let Found {
            origin,
            dir,
            length,
        } = line;
        let mut best: Option<Line> = None;
        for turn in [false, true] {
            let (o, d) = if turn {
                (
                    [origin[0] + dir[0] * length, origin[1] + dir[1] * length],
                    [-dir[0], -dir[1]],
                )
            } else {
                (origin, dir)
            };
            let strip = Strip::sample(g, o, d, length, font.height, &levels, true);
            // Levelled by its own ink: a line found from pieces lies a little askew.
            let (o, d) = strip.levelled(o, d);
            let strip = Strip::sample(g, o, d, length, font.height, &levels, true);
            let Some(read) = strip.read(&prepared, &slots, &spaces) else {
                continue;
            };
            if best.as_ref().is_none_or(|b| read.score > b.score) {
                best = Some(read);
            }
        }
        if let Some(line) = best.filter(|l| l.score >= min_score) {
            out.push(line);
        }
    }
    out
}

// ── the picture ──

/// The grey levels of a picture's ink and label (Otsu), and the share of dark pixels.
struct Levels {
    threshold: f32,
    low: f32,
    high: f32,
    dark_share: f64,
}

impl Levels {
    fn of(g: &Gray) -> Self {
        let mut hist = [0u32; 256];
        for &p in &g.px {
            hist[p.clamp(0.0, 255.0) as usize] += 1;
        }
        let total = g.px.len().max(1) as f64;
        let sum: f64 = hist
            .iter()
            .enumerate()
            .map(|(i, &n)| i as f64 * n as f64)
            .sum();
        let (mut w0, mut s0, mut best, mut t) = (0f64, 0f64, -1f64, 128usize);
        for (i, &n) in hist.iter().enumerate() {
            w0 += n as f64;
            s0 += i as f64 * n as f64;
            let w1 = total - w0;
            if w0 == 0.0 || w1 == 0.0 {
                continue;
            }
            let (m0, m1) = (s0 / w0, (sum - s0) / w1);
            let between = w0 * w1 * (m0 - m1) * (m0 - m1);
            if between > best {
                (best, t) = (between, i);
            }
        }
        let (mut lo, mut nlo, mut hi, mut nhi) = (0f64, 0f64, 0f64, 0f64);
        for (i, &n) in hist.iter().enumerate() {
            if i <= t {
                lo += i as f64 * n as f64;
                nlo += n as f64;
            } else {
                hi += i as f64 * n as f64;
                nhi += n as f64;
            }
        }
        let low = (lo / nlo.max(1.0)) as f32;
        let high = if nhi > 0.0 { (hi / nhi) as f32 } else { 255.0 };
        Self {
            threshold: t as f32 + 0.5,
            low,
            high: high.max(low + 1.0),
            dark_share: nlo / total,
        }
    }

    /// How much like ink a grey level is, 0–1.
    fn ink(&self, v: f32, dark: bool) -> f32 {
        let k = (v - self.low) / (self.high - self.low);
        (if dark { 1.0 - k } else { k }).clamp(0.0, 1.0)
    }
}

/// `g` with dark ink on white whatever it was: each pixel over the paper round it, the
/// paper being the lightest (the darkest for light ink) within `radius` pixels in each of
/// the four ways, the least of the four. Ink is closed in by paper on every side; the
/// ground beside a label is not, so it stays light.
fn flattened(g: &Gray, radius: usize, dark: bool) -> Gray {
    let px: Vec<f32> = if dark {
        g.px.clone()
    } else {
        g.px.iter().map(|v| 255.0 - v).collect()
    };
    let (w, h) = (g.w, g.h);
    let mut paper = vec![f32::INFINITY; w * h];
    let mut line = Vec::new();
    for y in 0..h {
        line.clear();
        line.extend_from_slice(&px[y * w..(y + 1) * w]);
        let (back, ahead) = window_max(&line, radius);
        for x in 0..w {
            paper[y * w + x] = back[x].min(ahead[x]);
        }
    }
    for x in 0..w {
        line.clear();
        line.extend((0..h).map(|y| px[y * w + x]));
        let (back, ahead) = window_max(&line, radius);
        for y in 0..h {
            let p = &mut paper[y * w + x];
            *p = p.min(back[y]).min(ahead[y]);
        }
    }
    Gray {
        w,
        h,
        px: px
            .iter()
            .zip(&paper)
            .map(|(&v, &p)| 255.0 * (v / p.max(1.0)).min(1.0))
            .collect(),
    }
}

/// The greatest of `v` over the `r` before each place and over the `r` after it, each
/// with the place itself.
fn window_max(v: &[f32], r: usize) -> (Vec<f32>, Vec<f32>) {
    let pass = |order: &mut dyn Iterator<Item = usize>| {
        let mut out = vec![0f32; v.len()];
        let mut queue = std::collections::VecDeque::<usize>::new();
        for i in order {
            while queue.back().is_some_and(|&j| v[j] <= v[i]) {
                queue.pop_back();
            }
            queue.push_back(i);
            // Positions in visiting order: the front leaves once it is more than r back.
            while queue.front().is_some_and(|&j| j.abs_diff(i) > r) {
                queue.pop_front();
            }
            out[i] = v[*queue.front().unwrap()];
        }
        out
    };
    let back = pass(&mut (0..v.len()));
    let ahead = pass(&mut (0..v.len()).rev());
    (back, ahead)
}

fn ink(g: &Gray, levels: &Levels, dark: bool) -> Vec<bool> {
    g.px.iter()
        .map(|&v| (v < levels.threshold) == dark)
        .collect()
}

/// Where the ink is once smeared over `width` × `width` pixels (a box blur), a pixel kept
/// where at least `share` of its box is ink.
fn smeared_to(ink: &[f32], w: usize, h: usize, width: usize, share: f32) -> Vec<bool> {
    if width <= 1 {
        return ink.iter().map(|&v| v >= 0.5).collect();
    }
    let r = width / 2;
    let mut rows = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (x.saturating_sub(r), (x + r + 1).min(w));
            rows[y * w + x] = ink[y * w + a..y * w + b].iter().sum::<f32>() / width as f32;
        }
    }
    let mut out = vec![false; w * h];
    for y in 0..h {
        let (a, b) = (y.saturating_sub(r), (y + r + 1).min(h));
        for x in 0..w {
            let sum: f32 = (a..b).map(|yy| rows[yy * w + x]).sum();
            out[y * w + x] = sum / width as f32 >= share;
        }
    }
    out
}

/// A connected blob of a mask.
#[derive(Clone, Debug)]
struct Blob {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    count: usize,
    sx: f64,
    sy: f64,
    sxx: f64,
    sxy: f64,
    syy: f64,
}

impl Blob {
    /// The way it runs (a unit vector), its length and its thickness, taking it for an
    /// even rectangle with the same spread.
    fn axis(&self) -> ([f64; 2], f64, f64) {
        let n = self.count as f64;
        let (mx, my) = (self.sx / n, self.sy / n);
        let (vxx, vxy, vyy) = (
            self.sxx / n - mx * mx,
            self.sxy / n - mx * my,
            self.syy / n - my * my,
        );
        let angle = 0.5 * (2.0 * vxy).atan2(vxx - vyy);
        let tr = vxx + vyy;
        let disc = ((vxx - vyy) * (vxx - vyy) / 4.0 + vxy * vxy).sqrt();
        let (l1, l2) = (tr / 2.0 + disc, (tr / 2.0 - disc).max(0.0));
        (
            [angle.cos(), angle.sin()],
            (12.0 * l1).sqrt(),
            (12.0 * l2).sqrt(),
        )
    }
}

/// The blobs of `mask`, 8-connected, or 4-connected when `diagonal` is not set (two
/// characters a thin gap apart, at a slant, would join corner to corner).
fn components(mask: &[bool], w: usize, h: usize, diagonal: bool) -> Vec<Blob> {
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !mask[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut b = Blob {
            x0: usize::MAX,
            y0: usize::MAX,
            x1: 0,
            y1: 0,
            count: 0,
            sx: 0.0,
            sy: 0.0,
            sxx: 0.0,
            sxy: 0.0,
            syy: 0.0,
        };
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            b.x0 = b.x0.min(x);
            b.y0 = b.y0.min(y);
            b.x1 = b.x1.max(x);
            b.y1 = b.y1.max(y);
            b.count += 1;
            let (fx, fy) = (x as f64, y as f64);
            b.sx += fx;
            b.sy += fy;
            b.sxx += fx * fx;
            b.sxy += fx * fy;
            b.syy += fy * fy;
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    if !diagonal && dx != 0 && dy != 0 {
                        continue;
                    }
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if mask[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        out.push(b);
    }
    out
}

/// A line of characters found on the picture.
struct Found {
    /// Where it starts and the way it runs (a unit vector), and its length: from the
    /// middle of its first character to that of its last, about.
    origin: [f64; 2],
    dir: [f64; 2],
    length: f64,
}

/// A cloud of points: the way it runs, how long, and how much longer than wide.
struct Cloud {
    points: Vec<[f64; 2]>,
}

impl Cloud {
    /// Where it starts, the way it runs (a unit vector) and its length, from its first
    /// point along that way to its last.
    fn axis(&self) -> ([f64; 2], [f64; 2], f64) {
        let n = self.points.len() as f64;
        let mean = self
            .points
            .iter()
            .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
        for p in &self.points {
            let (dx, dy) = (p[0] - mean[0], p[1] - mean[1]);
            sxx += dx * dx;
            sxy += dx * dy;
            syy += dy * dy;
        }
        let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
        let dir = [angle.cos(), angle.sin()];
        let along: Vec<f64> = self
            .points
            .iter()
            .map(|p| (p[0] - mean[0]) * dir[0] + (p[1] - mean[1]) * dir[1])
            .collect();
        let lo = along.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = along.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        ([mean[0] + lo * dir[0], mean[1] + lo * dir[1]], dir, hi - lo)
    }

    /// How much longer than wide the points lie (the square root of the ratio of the
    /// spreads along and across).
    fn elongation(&self) -> f64 {
        let n = self.points.len() as f64;
        let mean = self
            .points
            .iter()
            .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
        for p in &self.points {
            let (dx, dy) = (p[0] - mean[0], p[1] - mean[1]);
            sxx += dx * dx;
            sxy += dx * dy;
            syy += dy * dy;
        }
        let tr = sxx + syy;
        let det = sxx * syy - sxy * sxy;
        let disc = (tr * tr / 4.0 - det).max(0.0).sqrt();
        let (l1, l2) = (tr / 2.0 + disc, (tr / 2.0 - disc).max(1e-9));
        (l1 / l2).sqrt()
    }
}

/// A word: the ink of characters a gap apart smeared into one blob.
struct Word {
    blob: Blob,
    centre: [f64; 2],
    dir: [f64; 2],
    length: f64,
    thick: f64,
}

impl Word {
    /// Half its extent along `dir`.
    fn half_along(&self, dir: [f64; 2]) -> f64 {
        let cos = (self.dir[0] * dir[0] + self.dir[1] * dir[1]).abs();
        let sin = (1.0 - cos * cos).max(0.0).sqrt();
        0.5 * (self.length * cos + self.thick * sin)
    }
}

/// The lines of characters about `height` pixels high on the picture. The ink is smeared
/// half a line height: the characters of a word run together into one long blob
/// (dot-matrix ones too), a space or the next line stays apart. The longest word gives
/// the way; words that lie along it, a space or two apart, join its line, and the way is
/// taken again from all of them.
/// Words gathered into a line: which, the way, the middle, and the ends along the way.
type Grown = (Vec<usize>, [f64; 2], [f64; 2], f64, f64);

fn find_lines(g: &Gray, ink: &[f32], height: f64) -> Vec<Found> {
    // Dots of a character run together; characters and lines stay apart.
    let width = ((0.2 * height).round() as usize).max(3);
    let blobs = components(&smeared_to(ink, g.w, g.h, width, 0.2), g.w, g.h, true);
    let words: Vec<Word> = blobs
        .iter()
        .filter_map(|b| {
            let (dir, length, thick) = b.axis();
            let (length, thick) = (
                (length - 0.8 * width as f64).max(0.0),
                (thick - 0.8 * width as f64).max(0.0),
            );
            // A character, a piece of one, or characters run together on one line.
            (thick <= 1.8 * height && b.count as f64 >= 0.02 * height * height).then(|| Word {
                blob: b.clone(),
                centre: [
                    0.5 * (b.x0 + b.x1) as f64 + 0.5,
                    0.5 * (b.y0 + b.y1) as f64 + 0.5,
                ],
                dir,
                length,
                thick,
            })
        })
        .collect();
    // A character's size: these start lines.
    let whole = |w: &Word| {
        w.length.max(w.thick) >= 0.45 * height && w.blob.count as f64 > 0.1 * height * height
    };
    let mut order: Vec<usize> = (0..words.len()).filter(|&i| whole(&words[i])).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(words[i].blob.count));
    // The way, the middle and the ends of some words: the way through the middles of the
    // whole characters (a character's box, not its ink, is on the line), `way` until two.
    let fit = |members: &[usize], way: [f64; 2]| {
        let centres: Vec<[f64; 2]> = members
            .iter()
            .filter(|&&j| whole(&words[j]))
            .map(|&j| words[j].centre)
            .collect();
        let n = centres.len().max(1) as f64;
        let c0 = centres
            .iter()
            .fold([0.0, 0.0], |a, c| [a[0] + c[0] / n, a[1] + c[1] / n]);
        let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
        for c in &centres {
            let (dx, dy) = (c[0] - c0[0], c[1] - c0[1]);
            sxx += dx * dx;
            sxy += dx * dy;
            syy += dy * dy;
        }
        let mut dir = way;
        if centres.len() > 4 {
            // A long line: the way of all its ink, which pieces of characters hardly turn.
            let mut all = words[members[0]].blob.clone();
            for &j in &members[1..] {
                let b = &words[j].blob;
                all.count += b.count;
                all.sx += b.sx;
                all.sy += b.sy;
                all.sxx += b.sxx;
                all.sxy += b.sxy;
                all.syy += b.syy;
            }
            dir = all.axis().0;
            if dir[0] * way[0] + dir[1] * way[1] < 0.0 {
                dir = [-dir[0], -dir[1]];
            }
        } else if centres.len() > 2 {
            let t = 0.5 * (2.0 * sxy).atan2(sxx - syy);
            dir = [t.cos(), t.sin()];
            if dir[0] * way[0] + dir[1] * way[1] < 0.0 {
                dir = [-dir[0], -dir[1]];
            }
        }
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &j in members {
            let (dx, dy) = (words[j].centre[0] - c0[0], words[j].centre[1] - c0[1]);
            let along = dx * dir[0] + dy * dir[1];
            let half = words[j].half_along(dir);
            lo = lo.min(along - half);
            hi = hi.max(along + half);
        }
        (dir, c0, lo, hi)
    };
    let mut used = vec![false; words.len()];
    let mut lines = Vec::new();
    for &i in &order {
        if used[i] {
            continue;
        }
        // The way from the word to one of its nearest: the one that makes the longest line.
        // Nearest by the gap between them, so words run together count as near.
        let mut near: Vec<(f64, f64, usize)> = order
            .iter()
            .filter(|&&j| j != i && !used[j])
            .map(|&j| {
                let (dx, dy) = (
                    words[j].centre[0] - words[i].centre[0],
                    words[j].centre[1] - words[i].centre[1],
                );
                let d = dx.hypot(dy);
                let way = [dx / d.max(1e-9), dy / d.max(1e-9)];
                let gap = d - words[i].half_along(way) - words[j].half_along(way);
                (gap, d, j)
            })
            .filter(|&(gap, ..)| gap < 2.4 * height)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best: Option<Grown> = None;
        let seed = &words[i];
        for &(_, d, j) in near.iter().take(4) {
            let way = [
                (words[j].centre[0] - words[i].centre[0]) / d,
                (words[j].centre[1] - words[i].centre[1]) / d,
            ];
            // Characters run together lie along their line.
            if seed.length > 1.5 * height
                && (seed.dir[0] * way[0] + seed.dir[1] * way[1]).abs() < 0.94
            {
                continue;
            }
            let mut members = vec![i, j];
            let (mut dir, mut c0, mut lo, mut hi) = fit(&members, way);
            loop {
                let next = (0..words.len()).find(|&k| {
                    if used[k] || members.contains(&k) {
                        return false;
                    }
                    let (dx, dy) = (words[k].centre[0] - c0[0], words[k].centre[1] - c0[1]);
                    let along = dx * dir[0] + dy * dir[1];
                    let off = (-dx * dir[1] + dy * dir[0]).abs();
                    let half = words[k].half_along(dir);
                    let gap = (lo - (along + half)).max((along - half) - hi).max(0.0);
                    off < 0.5 * height && gap < 2.4 * height
                });
                let Some(k) = next else {
                    break;
                };
                members.push(k);
                (dir, c0, lo, hi) = fit(&members, way);
            }
            let ink = |m: &[usize]| m.iter().map(|&k| words[k].blob.count).sum::<usize>();
            if best.as_ref().is_none_or(|b| ink(&members) > ink(&b.0)) {
                best = Some((members, dir, c0, lo, hi));
            }
        }
        let Some((members, dir, c0, lo, hi)) = best else {
            continue;
        };
        if hi - lo < 1.3 * height {
            continue;
        }
        for &k in &members {
            used[k] = true;
        }
        lines.push(Found {
            origin: [c0[0] + lo * dir[0], c0[1] + lo * dir[1]],
            dir,
            length: hi - lo,
        });
    }
    lines
}

/// How far round a pixel the paper is looked for, in line heights: past the end of a
/// stroke as long as a character is high.
const REACH: f64 = 1.3;

/// The small shifts, strip pixels, a character is matched at: one is never cut out
/// exactly where it was taught.
const SHIFTS: [(f64, f64); 13] = [
    (0.0, 0.0),
    (-1.0, 0.0),
    (1.0, 0.0),
    (0.0, -1.0),
    (0.0, 1.0),
    (-1.0, -1.0),
    (1.0, -1.0),
    (-1.0, 1.0),
    (1.0, 1.0),
    (-2.0, 0.0),
    (2.0, 0.0),
    (0.0, -2.0),
    (0.0, 2.0),
];

/// A line of text straightened: `STRIP_H` pixels per line height, the line's middle on
/// the middle row, reading left to right.
struct Strip {
    w: usize,
    h: usize,
    /// How much like ink each pixel is, 0–1.
    ink: Vec<f32>,
    /// Where strip pixel (0, 0) is on the picture, and the picture's step for one strip
    /// pixel along and down.
    origin: [f64; 2],
    along: [f64; 2],
    down: [f64; 2],
}

/// A character cut out of a strip.
struct Cut {
    x0: f64,
    x1: f64,
    cells: Vec<f32>,
}

/// The characters of a strip and the height of its line.
struct Cuts {
    chars: Vec<Cut>,
    /// Its top and bottom rows on the strip.
    top: f64,
    bottom: f64,
}

impl Strip {
    #[allow(clippy::too_many_arguments)]
    fn sample(
        g: &Gray,
        start: [f64; 2],
        dir: [f64; 2],
        length: f64,
        height: f64,
        levels: &Levels,
        dark: bool,
    ) -> Self {
        let step = height / STRIP_H;
        let pad = CELL * height;
        let w = ((length + 2.0 * pad) / step).ceil() as usize + 1;
        let h = (1.8 * STRIP_H) as usize;
        let normal = [-dir[1], dir[0]];
        let origin = [
            start[0] - dir[0] * pad - normal[0] * 0.9 * height,
            start[1] - dir[1] * pad - normal[1] * 0.9 * height,
        ];
        let along = [dir[0] * step, dir[1] * step];
        let down = [normal[0] * step, normal[1] * step];
        let mut ink = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let p = [
                    origin[0] + (x as f64 + 0.5) * along[0] + (y as f64 + 0.5) * down[0],
                    origin[1] + (x as f64 + 0.5) * along[1] + (y as f64 + 0.5) * down[1],
                ];
                ink[y * w + x] = levels.ink(gray_at(g, p), dark);
            }
        }
        Self {
            w,
            h,
            ink,
            origin,
            along,
            down,
        }
    }

    /// The start and the way of the line sampled from `start` along `dir`, set straight
    /// by where the ink of its first and last thirds lies across the strip.
    fn levelled(&self, start: [f64; 2], dir: [f64; 2]) -> ([f64; 2], [f64; 2]) {
        let middle = |cols: std::ops::Range<usize>| {
            let (mut sum, mut sx, mut sy) = (0.0, 0.0, 0.0);
            for y in 0..self.h {
                for x in cols.clone() {
                    let v = self.ink[y * self.w + x];
                    if v >= 0.35 {
                        sum += v as f64;
                        sx += v as f64 * (x as f64 + 0.5);
                        sy += v as f64 * (y as f64 + 0.5);
                    }
                }
            }
            (sum > 0.0).then(|| [sx / sum, sy / sum])
        };
        let third = self.w / 3;
        let (Some(a), Some(b)) = (middle(0..third), middle(self.w - third..self.w)) else {
            return (start, dir);
        };
        if b[0] - a[0] < 1.0 {
            return (start, dir);
        }
        let slope = (b[1] - a[1]) / (b[0] - a[0]);
        // Small turns only: a big one is not a line that was found askew.
        if slope.abs() > 0.1 {
            return (start, dir);
        }
        let step = self.along[0].hypot(self.along[1]);
        let way = [
            self.along[0] + slope * self.down[0],
            self.along[1] + slope * self.down[1],
        ];
        let n = way[0].hypot(way[1]);
        let way = [way[0] / n, way[1] / n];
        // Where the start was along the strip, put on the levelled line.
        let x = ((start[0] - self.origin[0]) * self.along[0]
            + (start[1] - self.origin[1]) * self.along[1])
            / (step * step);
        let y = a[1] + slope * (x - a[0]);
        (self.point(x, y), way)
    }

    /// The picture point of strip point (`x`, `y`).
    fn point(&self, x: f64, y: f64) -> [f64; 2] {
        [
            self.origin[0] + x * self.along[0] + y * self.down[0],
            self.origin[1] + x * self.along[1] + y * self.down[1],
        ]
    }

    /// The characters, left to right: blobs of ink near the middle row, those above one
    /// another (a colon) one character, one too wide for a character split where it has
    /// least ink.
    fn cut(&self) -> Cuts {
        let (w, h) = (self.w, self.h);
        // The line's top and bottom: the band one line high with the most ink. Rows, not
        // blobs: a faint print breaks characters into pieces, it does not empty a row.
        let rows: Vec<f64> = (0..h)
            .map(|y| {
                self.ink[y * w..(y + 1) * w]
                    .iter()
                    .filter(|&&v| v >= 0.35)
                    .map(|&v| v as f64)
                    .sum()
            })
            .collect();
        let band = (STRIP_H.round() as usize).min(h);
        let (mut top, mut most) = (h as f64 / 2.0 - STRIP_H / 2.0, 0.0);
        for y in 0..=h - band {
            let sum: f64 = rows[y..y + band].iter().sum();
            // Nearer the middle wins a tie.
            if sum > most + 1e-9 {
                (top, most) = (y as f64, sum);
            }
        }
        // Trim rows of the band's ends that are emptier than a tenth of the fullest.
        let full = rows.iter().cloned().fold(0.0, f64::max);
        let mut bottom = top + band as f64;
        while bottom - top > 0.7 * STRIP_H && rows[top as usize] < 0.1 * full {
            top += 1.0;
        }
        while bottom - top > 0.7 * STRIP_H && rows[bottom as usize - 1] < 0.1 * full {
            bottom -= 1.0;
        }
        let line_h = bottom - top;
        // Columns with ink between the line's top and bottom; a gap of empty columns
        // wider than the gaps between the dots of one character ends a character.
        let (y0, y1) = (
            (top - 0.12 * line_h).max(0.0) as usize,
            ((bottom + 0.12 * line_h) as usize).min(h),
        );
        // Clear ink only: the grain of the label adds up over a column.
        let profile: Vec<f32> = (0..w)
            .map(|x| {
                (y0..y1)
                    .map(|y| self.ink[y * w + x])
                    .filter(|&v| v >= 0.35)
                    .sum()
            })
            .collect();
        let empty = |x: usize| (profile[x] as f64) < 0.04 * line_h;
        let min_gap = (0.1 * line_h).max(1.5);
        let mut merged: Vec<(f64, f64)> = Vec::new();
        let mut x = 0;
        while x < w {
            if empty(x) {
                x += 1;
                continue;
            }
            let start = x;
            let mut end = x;
            // Run on over gaps narrower than `min_gap`.
            while x < w {
                if !empty(x) {
                    end = x;
                    x += 1;
                    continue;
                }
                let gap_start = x;
                while x < w && empty(x) {
                    x += 1;
                }
                if ((x - gap_start) as f64) >= min_gap || x >= w {
                    break;
                }
            }
            let ink: f32 = profile[start..=end].iter().sum();
            // A dash or a full stop has little ink; a speck of dirt less.
            if ink > 0.006 * line_h as f32 * line_h as f32 {
                merged.push((start as f64, end as f64 + 1.0));
            }
        }
        // Too wide for one character: split at the emptiest columns.
        let mut chars = Vec::new();
        for (x0, x1) in merged {
            let width = x1 - x0;
            let pieces = if width > 1.05 * line_h {
                (width / (0.8 * line_h)).round().max(2.0) as usize
            } else {
                1
            };
            let mut cuts = vec![x0];
            for k in 1..pieces {
                let guess = x0 + width * k as f64 / pieces as f64;
                let (from, to) = (
                    (guess - 0.15 * line_h).max(x0) as usize,
                    (guess + 0.15 * line_h).min(x1) as usize,
                );
                let column = |x: usize| -> f32 {
                    (top as usize..(bottom as usize).min(h))
                        .map(|y| self.ink[y * w + x.min(w - 1)])
                        .sum()
                };
                let best = (from..=to.max(from))
                    .min_by(|a, b| column(*a).total_cmp(&column(*b)))
                    .unwrap_or(guess as usize);
                cuts.push(best as f64);
            }
            cuts.push(x1);
            for pair in cuts.windows(2) {
                chars.push((pair[0], pair[1]));
            }
        }
        let chars = chars
            .into_iter()
            .map(|(x0, x1)| Cut {
                x0,
                x1,
                cells: self.cells(0.5 * (x0 + x1), top, line_h, 0.0, 0.0),
            })
            .collect();
        Cuts { chars, top, bottom }
    }

    /// A character's picture: the cell `CELL` line heights wide round `mid`, from the
    /// line's top to its bottom, moved by (`dx`, `dy`) cells, blurred a little so that
    /// dots and strokes look alike.
    fn cells(&self, mid: f64, top: f64, line_h: f64, dx: f64, dy: f64) -> Vec<f32> {
        let cw = CELL * line_h;
        let x0 = mid - cw / 2.0 + dx * cw / GW as f64;
        let y0 = top + dy * line_h / GH as f64;
        let mut out = vec![0f32; GW * GH];
        for (r, row) in out.chunks_mut(GW).enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                // Four points in each cell, and around it.
                let mut sum = 0.0;
                let mut n = 0.0;
                for (fx, fy) in [
                    (0.25, 0.25),
                    (0.75, 0.25),
                    (0.25, 0.75),
                    (0.75, 0.75),
                    (0.5, -0.25),
                    (0.5, 1.25),
                    (-0.25, 0.5),
                    (1.25, 0.5),
                ] {
                    let x = x0 + (c as f64 + fx) * cw / GW as f64;
                    let y = y0 + (r as f64 + fy) * line_h / GH as f64;
                    sum += self.ink_at(x, y);
                    n += 1.0;
                }
                *cell = sum / n;
            }
        }
        out
    }

    fn ink_at(&self, x: f64, y: f64) -> f32 {
        if x < 0.0 || y < 0.0 {
            return 0.0;
        }
        let (xi, yi) = (x as usize, y as usize);
        if xi >= self.w || yi >= self.h {
            return 0.0;
        }
        self.ink[yi * self.w + xi]
    }

    /// The line read in `slots` (any taught characters when there are none), its spaces
    /// where the format puts them or, without a format, where the gaps are wide.
    fn read(&self, glyphs: &[(char, Vec<f32>)], slots: &[Slot], spaces: &[usize]) -> Option<Line> {
        let cuts = self.cut();
        let n = cuts.chars.len();
        if n == 0 || (!slots.is_empty() && n != slots.len()) {
            return None;
        }
        let line_h = cuts.bottom - cuts.top;
        let mut text = String::new();
        let mut worst = f64::INFINITY;
        for (i, cut) in cuts.chars.iter().enumerate() {
            let space = if slots.is_empty() {
                i > 0 && cut.x0 - cuts.chars[i - 1].x1 > SPACE * line_h
            } else {
                spaces.contains(&i)
            };
            if space {
                text.push(' ');
            }
            let slot = slots.get(i).cloned().unwrap_or(Slot::Any);
            let mid = 0.5 * (cut.x0 + cut.x1);
            // The best of a few small shifts: a character is never cut out exactly.
            let mut best: Option<(char, f64)> = None;
            for (dx, dy) in SHIFTS {
                let cells = normalised(&self.cells(mid, cuts.top, line_h, dx, dy));
                for (c, glyph) in glyphs.iter().filter(|(c, _)| slot.allows(*c)) {
                    let score = dot(&cells, glyph);
                    if best.is_none_or(|b| score > b.1) {
                        best = Some((*c, score));
                    }
                }
            }
            let (c, score) = best?;
            text.push(c);
            worst = worst.min(score);
        }
        let first = &cuts.chars[0];
        let last = &cuts.chars[n - 1];
        let pad = 0.1 * line_h;
        let (x0, x1) = (first.x0 - pad, last.x1 + pad);
        let (y0, y1) = (cuts.top - pad, cuts.bottom + pad);
        Some(Line {
            text,
            score: worst.max(0.0),
            corners: [
                self.point(x0, y0),
                self.point(x1, y0),
                self.point(x1, y1),
                self.point(x0, y1),
            ],
        })
    }
}

/// `v` less its mean, of length 1 (all zero when it is flat).
fn normalised(v: &[f32]) -> Vec<f32> {
    let mean = v.iter().sum::<f32>() / v.len().max(1) as f32;
    let mut out: Vec<f32> = v.iter().map(|x| x - mean).collect();
    let norm = out.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 1e-6 {
        for x in &mut out {
            *x /= norm;
        }
    }
    out
}

fn dot(a: &[f32], b: &[f32]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x * y) as f64).sum()
}

/// How alike two character pictures are, −1 to 1.
fn likeness(a: &[f32], b: &[f32]) -> f64 {
    dot(&normalised(a), &normalised(b))
}

/// The grey level at a point of the picture (pixel `x` covers `x` to `x` + 1), bilinear;
/// outside it the nearest edge.
fn gray_at(g: &Gray, p: [f64; 2]) -> f32 {
    let x = (p[0] - 0.5).clamp(0.0, (g.w - 1) as f64);
    let y = (p[1] - 0.5).clamp(0.0, (g.h - 1) as f64);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(g.w - 1), (y0 + 1).min(g.h - 1));
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let at = |x: usize, y: usize| g.px[y * g.w + x];
    let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
    let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// A font's characters for the project file: each picture as hexadecimal darkness 0–f,
/// row by row.
pub fn encode(cells: &[f32]) -> String {
    cells
        .iter()
        .map(|v| {
            let d = (v.clamp(0.0, 1.0) * 15.0).round() as u32;
            char::from_digit(d, 16).unwrap_or('0')
        })
        .collect()
}

/// A character's picture from the project file; `None` when it is not one.
pub fn decode(text: &str) -> Option<Vec<f32>> {
    if text.len() != GW * GH {
        return None;
    }
    text.chars()
        .map(|c| c.to_digit(16).map(|d| d as f32 / 15.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::print;

    /// A printed line: its text, its middle, its turn (degrees counter-clockwise on
    /// screen) and the pitch of its dots, pixels.
    struct Printed<'a> {
        text: &'a str,
        at: [f64; 2],
        turn: f64,
        pitch: f64,
    }

    /// A white label `w` × `h` with `lines` printed on it, in dots or solid.
    fn picture(lines: &[Printed], dots: bool, w: usize, h: usize) -> Gray {
        let mut px = vec![232f32; w * h];
        for line in lines {
            let (cols, dark) = print::line(line.text);
            let (c, s) = (line.turn.to_radians().cos(), line.turn.to_radians().sin());
            let (half_w, half_h) = (cols as f64 / 2.0, print::ROWS as f64 / 2.0);
            for y in 0..h {
                for x in 0..w {
                    let mut ink = 0.0;
                    for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                        let (dx, dy) = (x as f64 + sx - line.at[0], y as f64 + sy - line.at[1]);
                        // Into the line's own axes, in dots: along it, and down.
                        let a = (dx * c - dy * s) / line.pitch + half_w;
                        let b = (dx * s + dy * c) / line.pitch + half_h;
                        if a < 0.0 || b < 0.0 || a >= cols as f64 || b >= print::ROWS as f64 {
                            continue;
                        }
                        let (col, row) = (a as usize, b as usize);
                        if !dark[row * cols + col] {
                            continue;
                        }
                        let inside = if dots {
                            (a.fract() - 0.5).hypot(b.fract() - 0.5) < 0.42
                        } else {
                            true
                        };
                        if inside {
                            ink += 0.25;
                        }
                    }
                    let i = y * w + x;
                    px[i] = px[i].min(232.0 - 200.0 * ink as f32);
                }
            }
        }
        Gray { w, h, px }
    }

    fn crop(g: &Gray, x0: usize, y0: usize, x1: usize, y1: usize) -> Gray {
        let mut px = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                px.push(g.px[y * g.w + x]);
            }
        }
        Gray {
            w: x1 - x0,
            h: y1 - y0,
            px,
        }
    }

    /// A font taught from three upright samples: every digit and the letters of the lot
    /// and date lines.
    fn taught(dots: bool) -> Font {
        let mut font: Option<Font> = None;
        for text in ["LOT 4471-B", "EXP 2027-03-18", "0123456789", "12/03 10:45."] {
            let g = picture(
                &[Printed {
                    text,
                    at: [200.0, 40.0],
                    turn: 0.0,
                    pitch: 3.5,
                }],
                dots,
                400,
                80,
            );
            font = Some(teach(&crop(&g, 4, 12, 396, 68), text, font.as_ref()).unwrap());
        }
        font.unwrap()
    }

    #[test]
    fn taught_characters_are_read_on_lines_turned_any_way() {
        for dots in [false, true] {
            let font = taught(dots);
            assert!((font.height - 24.5).abs() < 2.5, "height {}", font.height);
            let lines = [
                ("LOT 4472-K", [180.0, 90.0], 0.0),
                ("EXP 2028-11-30", [420.0, 130.0], 33.0),
                ("LOT 1093-B", [200.0, 300.0], 180.0),
                ("EXP 2027-06-05", [560.0, 300.0], -71.0),
            ];
            let printed: Vec<Printed> = lines
                .iter()
                .map(|&(text, at, turn)| Printed {
                    text,
                    at,
                    turn,
                    pitch: 3.6,
                })
                .collect();
            let g = picture(&printed, dots, 640, 480);
            // `K` was never taught: a lot line reads only where every letter is known.
            let lots = read(&g, &font, r"LOT 9999-A", 0.75);
            assert_eq!(
                lots.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
                ["LOT 1093-B"],
                "dots {dots}: {lots:?}"
            );
            let dates = read(&g, &font, "EXP 9999-99-99", 0.75);
            let mut texts: Vec<&str> = dates.iter().map(|l| l.text.as_str()).collect();
            texts.sort();
            assert_eq!(texts, ["EXP 2027-06-05", "EXP 2028-11-30"], "dots {dots}");
            for line in &dates {
                let (text, at, turn) = lines.iter().find(|l| l.0 == line.text).unwrap();
                let off = (line.angle() - turn + 540.0).rem_euclid(360.0) - 180.0;
                assert!(off.abs() < 2.0, "{text}: read at {}°", line.angle());
                let c = line.centre();
                assert!((c[0] - at[0]).hypot(c[1] - at[1]) < 4.0, "{text}: {c:?}");
                assert!(line.score > 0.8, "{text}: {}", line.score);
            }
        }
    }

    #[test]
    fn the_format_tells_alike_characters_apart() {
        let font = taught(true);
        // `B` and `8`, `O` and `0`: by the format, each where it belongs.
        let g = picture(
            &[Printed {
                text: "B80O",
                at: [120.0, 50.0],
                turn: 12.0,
                pitch: 3.5,
            }],
            true,
            240,
            100,
        );
        assert_eq!(read(&g, &font, "A99A", 0.5)[0].text, "B80O");
        // A format that cannot fit reads nothing.
        assert!(read(&g, &font, "9999", 0.5)
            .iter()
            .all(|l| l.score < 0.75 || l.text != "B80O"));
        assert!(read(&g, &font, "A99", 0.5).is_empty());
    }

    #[test]
    fn teaching_needs_the_text_the_box_holds() {
        let g = picture(
            &[Printed {
                text: "LOT 4471",
                at: [120.0, 40.0],
                turn: 4.0,
                pitch: 3.0,
            }],
            false,
            240,
            80,
        );
        let err = teach(&g, "LOT 447", None).unwrap_err();
        assert!(
            err.contains("7 characters") || err.contains("characters were found"),
            "{err}"
        );
        let font = teach(&g, "LOT 4471", None).unwrap();
        assert_eq!(font.chars(), ['L', 'O', 'T', '4', '7', '1']);
        assert!(font.dark);
        // Taught again, nothing alike is kept twice.
        let again = teach(&g, "LOT 4471", Some(&font)).unwrap();
        assert_eq!(again.glyphs.len(), font.glyphs.len());
        // The format a sample suggests.
        assert_eq!(suggest_format("LOT 4471-B"), "LOT 9999-B");
        assert_eq!(format_needs("LOT 9999-A"), ['L', 'O', 'T', '-']);
        let cells = &font.glyphs[0].1;
        let back = decode(&encode(cells)).unwrap();
        assert!(back.iter().zip(cells).all(|(a, b)| (a - b).abs() <= 0.034));
    }
}
