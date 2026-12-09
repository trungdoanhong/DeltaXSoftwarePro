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
/// it), added to `font`. `reads` is the way the line reads on the picture; without it,
/// left to right along the line or, adding to a font, whichever way its characters match
/// the font's better.
pub fn teach(
    g: &Gray,
    text: &str,
    font: Option<&Font>,
    reads: Option<[f64; 2]>,
) -> Result<Font, String> {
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
    // Both ways along the line: from its start, and from its end.
    let ways = |dir: [f64; 2]| {
        let along = |p: &[f64; 2]| p[0] * dir[0] + p[1] * dir[1];
        let lo = line.points.iter().map(along).fold(f64::INFINITY, f64::min);
        let hi = line
            .points
            .iter()
            .map(along)
            .fold(f64::NEG_INFINITY, f64::max);
        let n = line.points.len() as f64;
        let mid = line
            .points
            .iter()
            .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        let start = |at: f64| {
            let off = at - along(&mid);
            [mid[0] + off * dir[0], mid[1] + off * dir[1]]
        };
        [
            (start(lo), dir, hi - lo),
            (start(hi), [-dir[0], -dir[1]], hi - lo),
        ]
    };
    let (_, axis, _) = line.axis();
    let short = line.elongation() < 2.0;
    let [ahead, back] = match reads {
        // Too short to tell its way: as it was said to read.
        Some(r) if short => ways(r),
        Some(r) => {
            if (axis[0] * r[0] + axis[1] * r[1]).abs() < 0.5 {
                return Err(
                    "The text in the box runs across the way chosen: pick the way it reads.".into(),
                );
            }
            let [a, b] = ways(axis);
            if a.1[0] * r[0] + a.1[1] * r[1] >= 0.0 {
                [a, b]
            } else {
                [b, a]
            }
        }
        // Too short to tell its way: as the box lies.
        None if short => ways([1.0, 0.0]),
        None => {
            let [a, b] = ways(axis);
            if a.1[0] >= 0.0 {
                [a, b]
            } else {
                [b, a]
            }
        }
    };
    let (height, cells) = sample_line(g, ahead, &line, wanted.len())?;
    let (height, cells) = match (reads, font) {
        (None, Some(f)) if !short => {
            // Whichever way round matches the characters already taught better.
            let likeness_to = |cells: &[Vec<f32>]| {
                let (mut sum, mut n) = (0.0, 0);
                for (c, v) in wanted.iter().zip(cells) {
                    if let Some(best) = f
                        .glyphs
                        .iter()
                        .filter(|(g, _)| g == c)
                        .map(|(_, g)| likeness(g, v))
                        .max_by(f64::total_cmp)
                    {
                        sum += best;
                        n += 1;
                    }
                }
                (n > 0).then(|| sum / n as f64)
            };
            match sample_line(g, back, &line, wanted.len()) {
                Ok((h2, other)) => match (likeness_to(&cells), likeness_to(&other)) {
                    (Some(a), Some(b)) if b > a => (h2, other),
                    _ => (height, cells),
                },
                Err(_) => (height, cells),
            }
        }
        _ => (height, cells),
    };
    let mut out = font.cloned().unwrap_or(Font {
        height,
        dark,
        glyphs: Vec::new(),
    });
    if font.is_some() {
        // The mean of the heights taught.
        out.height = 0.5 * (out.height + height);
    }
    for (c, cells) in wanted.into_iter().zip(cells) {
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

/// The line's height and the pictures of its `count` characters, read from `start`
/// along `dir` for `length`.
fn sample_line(
    g: &Gray,
    (start, dir, length): ([f64; 2], [f64; 2], f64),
    line: &Cloud,
    count: usize,
) -> Result<(f64, Vec<Vec<f32>>), String> {
    // Across the line: where its ink is, the extremes left out.
    let normal = [-dir[1], dir[0]];
    let mut offs: Vec<f64> = line
        .points
        .iter()
        .map(|p| (p[0] - start[0]) * normal[0] + (p[1] - start[1]) * normal[1])
        .collect();
    offs.sort_by(f64::total_cmp);
    let pick = |q: f64| offs[((offs.len() - 1) as f64 * q) as usize];
    let (lo, hi) = (pick(0.01), pick(0.99));
    let height = (hi - lo).max(4.0);
    let mid = 0.5 * (lo + hi);
    let start = [start[0] + normal[0] * mid, start[1] + normal[1] * mid];
    let strip = Strip::sample(g, start, dir, length, height);
    let mut found: Vec<Vec<f32>> = strip.cut().chars.into_iter().map(|c| c.cells).collect();
    // A box drawn a little wide may hold a piece of something else at an end (the edge
    // of the label, a smudge): it goes when it has much less ink than the characters.
    let mass = |v: &Vec<f32>| v.iter().sum::<f32>();
    while found.len() > count {
        let mut sizes: Vec<f32> = found.iter().map(mass).collect();
        sizes.sort_by(f32::total_cmp);
        let typical = sizes[sizes.len() / 2];
        let (first, last) = (mass(&found[0]), mass(&found[found.len() - 1]));
        if first.min(last) >= 0.5 * typical {
            break;
        }
        if first <= last {
            found.remove(0);
        } else {
            found.pop();
        }
    }
    if found.len() != count {
        return Err(format!(
            "{} characters were found in the box, the text has {}: draw the box round one line, with nothing else in it, and type exactly what it says.",
            found.len(),
            count
        ));
    }
    Ok((height, found))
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
    let inked = local_ink(g, (REACH * font.height).round().max(3.0) as usize);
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
            let strip = Strip::sample(g, o, d, length, font.height);
            // Levelled by its own ink: a line found from pieces lies a little askew.
            let (o, d) = strip.levelled(o, d);
            let strip = Strip::sample(g, o, d, length, font.height);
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

    /// How much like ink a grey level of a flattened picture (dark ink on white) is, 0–1:
    /// against the darkest and the lightest levels it shows, or the least contrast print
    /// has when it shows less (paper alone, its grain).
    fn ink(&self, v: f32) -> f32 {
        ((self.high - v) / (self.high - self.low).max(FAINTEST)).clamp(0.0, 1.0)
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
    // A way that meets the picture's edge within `radius` may hold no paper at all (a
    // stroke along the edge of a box drawn tight): it counts only when every way does.
    let mut paper = vec![f32::INFINITY; w * h];
    let mut short = vec![f32::INFINITY; w * h];
    let mut take = |i: usize, v: f32, cut: bool| {
        let to = if cut { &mut short[i] } else { &mut paper[i] };
        *to = to.min(v);
    };
    let mut line = Vec::new();
    for y in 0..h {
        line.clear();
        line.extend_from_slice(&px[y * w..(y + 1) * w]);
        let (back, ahead) = window_max(&line, radius);
        for x in 0..w {
            take(y * w + x, back[x], x < radius);
            take(y * w + x, ahead[x], x + radius >= w);
        }
    }
    for x in 0..w {
        line.clear();
        line.extend((0..h).map(|y| px[y * w + x]));
        let (back, ahead) = window_max(&line, radius);
        for y in 0..h {
            take(y * w + x, back[y], y < radius);
            take(y * w + x, ahead[y], y + radius >= h);
        }
    }
    for (p, s) in paper.iter_mut().zip(&short) {
        if p.is_infinite() {
            *p = *s;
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

/// The least contrast print has, grey levels of a flattened picture: less is the grain of
/// the paper.
const FAINTEST: f32 = 36.0;

/// How much like ink each pixel of a flattened picture is, 0–1, against the darkest ink
/// within `radius` pixels, or the faintest print that stands out from the grain of the
/// ground: a faint code is found beside bold print, the grain of the paper is not.
fn local_ink(g: &Gray, radius: usize) -> Vec<f32> {
    let (w, h) = (g.w, g.h);
    // Averaged over 3 × 3 pixels: the grain of the ground, a pixel or so, fades more
    // than a dot of print.
    let px: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (mut sum, mut n) = (0.0, 0.0);
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    sum += g.px[yy * w + xx];
                    n += 1.0;
                }
            }
            sum / n
        })
        .collect();
    let floor = FAINTEST.max(2.2 * grain(&px, w, h));
    // The darkest within the square: the greatest of the negated levels, rows then columns.
    let mut dark: Vec<f32> = px.iter().map(|v| -v).collect();
    let mut line = Vec::new();
    for y in 0..h {
        line.clear();
        line.extend_from_slice(&dark[y * w..(y + 1) * w]);
        let (back, ahead) = window_max(&line, radius);
        for x in 0..w {
            dark[y * w + x] = back[x].max(ahead[x]);
        }
    }
    for x in 0..w {
        line.clear();
        line.extend((0..h).map(|y| dark[y * w + x]));
        let (back, ahead) = window_max(&line, radius);
        for y in 0..h {
            dark[y * w + x] = back[y].max(ahead[y]);
        }
    }
    px.iter()
        .zip(&dark)
        .map(|(&v, &d)| ((255.0 - v) / (255.0 + d).max(floor)).clamp(0.0, 1.0))
        .collect()
}

/// How dark the grain of the ground of a flattened picture gets: in squares of 24
/// pixels, the level a tenth of each square is darker than; the middle of those (most
/// squares are ground).
fn grain(px: &[f32], w: usize, h: usize) -> f32 {
    const T: usize = 24;
    let mut tiles = Vec::new();
    let mut v = Vec::with_capacity(T * T);
    for ty in 0..h / T {
        for tx in 0..w / T {
            v.clear();
            v.extend((0..T * T).map(|k| 255.0 - px[(ty * T + k / T) * w + tx * T + k % T]));
            v.sort_by(f32::total_cmp);
            tiles.push(v[v.len() * 9 / 10]);
        }
    }
    if tiles.is_empty() {
        return 0.0;
    }
    tiles.sort_by(f32::total_cmp);
    tiles[tiles.len() / 2]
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

/// The blobs of `mask` and, for each pixel, the blob it is in (`u32::MAX` outside).
fn components_labelled(mask: &[bool], w: usize, h: usize, diagonal: bool) -> (Vec<Blob>, Vec<u32>) {
    let mut label = vec![u32::MAX; w * h];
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
            label[i] = out.len() as u32;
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
    (out, label)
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

/// The lines of characters about `height` pixels high on the picture. Ink near other
/// ink, within most of a line height, makes a block: a word, a line, or a few lines one
/// above the other. A block's lines run the way along which its ink, projected across,
/// gathers into the narrowest bands (the way of a block of lines whatever the gaps
/// between its characters and between its lines); each band is a line. Then the pieces
/// of a line a space or two apart (its words, a lone character, a full stop) join it.
fn find_lines(g: &Gray, ink: &[f32], height: f64) -> Vec<Found> {
    let (w, h) = (g.w, g.h);
    let clear: Vec<f32> = ink
        .iter()
        .map(|&v| if v >= 0.5 { 1.0 } else { 0.0 })
        .collect();
    let reach = ((0.9 * height).round() as usize).max(3);
    let (blocks, label) = components_labelled(&smeared_to(&clear, w, h, reach, 0.02), w, h, true);
    let mut points: Vec<Vec<[f64; 2]>> = vec![Vec::new(); blocks.len()];
    for (i, &v) in clear.iter().enumerate() {
        let l = label[i];
        if v > 0.0 && l != u32::MAX {
            points[l as usize].push([(i % w) as f64 + 0.5, (i / w) as f64 + 0.5]);
        }
    }
    // Each block's way, and how sure it is: how much more its ink gathers that way than
    // across it. A block of a few characters on two lines is about as gathered either way;
    // it takes the way of a surer block beside it (the rest of its lines) when that way
    // suits it nearly as well.
    struct Placed {
        block: Blob,
        pts: Vec<[f64; 2]>,
        deg: f64,
        sure: f64,
    }
    let mut found: Vec<Placed> = Vec::new();
    let mut segments: Vec<Segment> = Vec::new();
    for (block, pts) in blocks.into_iter().zip(points) {
        // Print fills much of the ground it spreads over; the grain of a table, little.
        if (pts.len() as f64) < 0.03 * height * height
            || (pts.len() as f64) < DENSITY * block.count as f64
        {
            continue;
        }
        let span = (block.x1 - block.x0).max(block.y1 - block.y0) as f64;
        if span < 1.3 * height {
            // A character or less: too short to tell a way.
            segments.push(Segment { pts, dir: None });
            continue;
        }
        let deg = block_way(&pts, height);
        let sure = gathered(&pts, height, deg) / gathered(&pts, height, deg + 90.0).max(1.0);
        found.push(Placed {
            block,
            pts,
            deg,
            sure,
        });
    }
    const SURE: f64 = 1.3;
    let near = |a: &Blob, b: &Blob| {
        let dx = (b.x0 as f64 - a.x1 as f64)
            .max(a.x0 as f64 - b.x1 as f64)
            .max(0.0);
        let dy = (b.y0 as f64 - a.y1 as f64)
            .max(a.y0 as f64 - b.y1 as f64)
            .max(0.0);
        dx.hypot(dy)
    };
    let ways: Vec<f64> = (0..found.len())
        .map(|i| {
            let Placed {
                block,
                pts,
                deg,
                sure,
            } = &found[i];
            let deg = *deg;
            if *sure >= SURE {
                return deg;
            }
            let neighbour = (0..found.len())
                .filter(|&j| j != i && found[j].sure >= SURE)
                .map(|j| (near(block, &found[j].block), found[j].deg))
                .filter(|&(d, _)| d < 2.4 * height)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match neighbour {
                Some((_, other))
                    if gathered(pts, height, other) >= 0.9 * gathered(pts, height, deg) =>
                {
                    other
                }
                _ => deg,
            }
        })
        .collect();
    for (Placed { pts, .. }, deg) in found.into_iter().zip(ways) {
        let (s, c) = deg.to_radians().sin_cos();
        segments.extend(block_lines(pts, [c, s], height));
    }
    joined(segments, height)
}

/// The least share of a block's ground (its ink grown by most of a line height) that
/// its ink fills, for print.
const DENSITY: f64 = 0.08;

/// Ink found together: a line (its way known) or a piece of one.
struct Segment {
    pts: Vec<[f64; 2]>,
    dir: Option<[f64; 2]>,
}

impl Segment {
    /// The least and greatest of its points along `dir`.
    fn extent(&self, dir: [f64; 2]) -> (f64, f64) {
        self.pts
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                let a = p[0] * dir[0] + p[1] * dir[1];
                (lo.min(a), hi.max(a))
            })
    }

    /// The middle of its points across `dir` (the median: a comma or a stray dot
    /// does not move it).
    fn across(&self, dir: [f64; 2]) -> f64 {
        let mut v: Vec<f64> = self
            .pts
            .iter()
            .map(|p| -p[0] * dir[1] + p[1] * dir[0])
            .collect();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    }
}

/// The lines, longest first, each with the segments that lie on it within a space or two
/// of its ends: a line running the same way, or a piece of any way.
fn joined(mut segments: Vec<Segment>, height: f64) -> Vec<Found> {
    let length = |s: &Segment| s.dir.map(|d| s.extent(d)).map_or(0.0, |(lo, hi)| hi - lo);
    segments.sort_by(|a, b| length(b).total_cmp(&length(a)));
    let same_way = 4f64.to_radians().cos();
    let mut out = Vec::new();
    let mut taken = vec![false; segments.len()];
    for i in 0..segments.len() {
        let Some(dir) = segments[i].dir else { continue };
        if taken[i] {
            continue;
        }
        taken[i] = true;
        let middle = segments[i].across(dir);
        let (mut lo, mut hi) = segments[i].extent(dir);
        loop {
            let mut grew = false;
            for j in 0..segments.len() {
                if taken[j] {
                    continue;
                }
                let s = &segments[j];
                if let Some(d) = s.dir {
                    if (d[0] * dir[0] + d[1] * dir[1]).abs() < same_way {
                        continue;
                    }
                }
                let (a, b) = s.extent(dir);
                let gap = (a - hi).max(lo - b);
                if gap > 2.4 * height || (s.across(dir) - middle).abs() > 0.35 * height {
                    continue;
                }
                taken[j] = true;
                (lo, hi) = (lo.min(a), hi.max(b));
                grew = true;
            }
            if !grew {
                break;
            }
        }
        if hi - lo >= 1.3 * height {
            let normal = [-dir[1], dir[0]];
            out.push(Found {
                origin: [
                    lo * dir[0] + middle * normal[0],
                    lo * dir[1] + middle * normal[1],
                ],
                dir,
                length: hi - lo,
            });
        }
    }
    out
}

/// How gathered the ink of a block is across the way `deg` (degrees): the sum of the
/// squares of its counts in bands a quarter of a line high across that way.
fn gathered(pts: &[[f64; 2]], height: f64, deg: f64) -> f64 {
    let bin = (0.25 * height).max(1.0);
    let (s, c) = deg.to_radians().sin_cos();
    let n = pts.len().max(1) as f64;
    let mid = pts
        .iter()
        .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
    let reach = pts
        .iter()
        .map(|p| (p[0] - mid[0]).abs() + (p[1] - mid[1]).abs())
        .fold(0.0, f64::max);
    let half = (reach / bin).ceil() as usize + 1;
    let mut counts = vec![0f64; 2 * half + 1];
    for p in pts {
        let across = -(p[0] - mid[0]) * s + (p[1] - mid[1]) * c;
        counts[((across / bin).floor() as isize + half as isize) as usize] += 1.0;
    }
    counts.iter().map(|c| c * c).sum::<f64>()
}

/// The way the lines of a block of ink run, degrees: the one across which its ink is the
/// most gathered, to a quarter of a degree.
fn block_way(pts: &[[f64; 2]], height: f64) -> f64 {
    let best = |from: f64, to: f64, step: f64| {
        let mut at = (from, f64::NEG_INFINITY);
        let mut deg = from;
        while deg <= to + 1e-9 {
            let v = gathered(pts, height, deg);
            if v > at.1 {
                at = (deg, v);
            }
            deg += step;
        }
        at.0
    };
    let coarse = best(0.0, 178.0, 2.0);
    best(coarse - 2.0, coarse + 2.0, 0.25)
}

/// The lines of a block whose lines run along `dir`: the bands of its ink across that
/// way.
fn block_lines(pts: Vec<[f64; 2]>, dir: [f64; 2], height: f64) -> Vec<Segment> {
    let normal = [-dir[1], dir[0]];
    let across: Vec<f64> = pts
        .iter()
        .map(|p| p[0] * normal[0] + p[1] * normal[1])
        .collect();
    let lo = across.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = across.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let rows = (hi - lo).ceil() as usize + 1;
    let mut profile = vec![0f64; rows];
    for &a in &across {
        profile[((a - lo) as usize).min(rows - 1)] += 1.0;
    }
    // Smoothed over a tenth of a line height: a row between the dots of a dot-matrix
    // line is not a gap between lines.
    let r = ((0.1 * height).round() as usize).max(1);
    let smooth: Vec<f64> = (0..rows)
        .map(|i| {
            let (a, b) = (i.saturating_sub(r), (i + r + 1).min(rows));
            profile[a..b].iter().sum::<f64>() / (b - a) as f64
        })
        .collect();
    let top = smooth.iter().copied().fold(0.0, f64::max);
    // The bands: rows with a tenth of the fullest row's ink or more; a band too high for
    // one line is cut at its emptiest row, nearest its middle, until each is one line.
    let mut bands: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < rows {
        if smooth[i] < 0.1 * top {
            i += 1;
            continue;
        }
        let start = i;
        while i < rows && smooth[i] >= 0.1 * top {
            i += 1;
        }
        bands.push((start, i));
    }
    let mut lines_across: Vec<(usize, usize)> = Vec::new();
    while let Some((a, b)) = bands.pop() {
        if ((b - a) as f64) <= 1.7 * height {
            lines_across.push((a, b));
            continue;
        }
        let margin = ((0.5 * height) as usize).min((b - a) / 3);
        let cut = (a + margin..b - margin)
            .min_by(|&x, &y| smooth[x].total_cmp(&smooth[y]))
            .unwrap_or((a + b) / 2);
        bands.push((a, cut));
        bands.push((cut + 1, b));
    }
    let mut out = Vec::new();
    for (a, b) in lines_across {
        if ((b - a) as f64) < 0.3 * height {
            continue;
        }
        let (from, to) = (lo + a as f64, lo + b as f64);
        let band: Vec<[f64; 2]> = pts
            .iter()
            .zip(&across)
            .filter(|(_, &x)| x >= from && x < to)
            .map(|(p, _)| *p)
            .collect();
        // Cut where the ink along the band leaves more than two spaces: a band across a
        // large block may pass other print far off.
        let mut band: Vec<(f64, [f64; 2])> = band
            .into_iter()
            .map(|p| (p[0] * dir[0] + p[1] * dir[1], p))
            .collect();
        band.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut piece: Vec<[f64; 2]> = Vec::new();
        for (k, &(a, p)) in band.iter().enumerate() {
            if k > 0 && a - band[k - 1].0 > 2.4 * height {
                out.push(Segment {
                    pts: std::mem::take(&mut piece),
                    dir: Some(dir),
                });
            }
            piece.push(p);
        }
        if !piece.is_empty() {
            out.push(Segment {
                pts: piece,
                dir: Some(dir),
            });
        }
    }
    out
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
    fn sample(g: &Gray, start: [f64; 2], dir: [f64; 2], length: f64, height: f64) -> Self {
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
        let mut px = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let p = [
                    origin[0] + (x as f64 + 0.5) * along[0] + (y as f64 + 0.5) * down[0],
                    origin[1] + (x as f64 + 0.5) * along[1] + (y as f64 + 0.5) * down[1],
                ];
                px[y * w + x] = gray_at(g, p);
            }
        }
        // The line's own ink and paper: a faint code beside bold print is read as well.
        let gray = Gray { w, h, px };
        let levels = Levels::of(&gray);
        let ink = gray.px.iter().map(|&v| levels.ink(v)).collect();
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
                    .filter(|&v| v >= 0.5)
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
            // Printed ink is as dark as the line's: a haze (the edge of a label, a shadow)
            // is lighter all through.
            let darkest = (y0..y1)
                .flat_map(|y| (start..=end).map(move |x| (x, y)))
                .map(|(x, y)| self.ink[y * w + x])
                .fold(0.0, f32::max);
            // A dash or a full stop has little ink; a speck of dirt less.
            if ink > 0.006 * line_h as f32 * line_h as f32 && darkest >= 0.6 {
                merged.push((start as f64, end as f64 + 1.0));
            }
        }
        // Pieces of one character: a dot-matrix character whose middle dots are faint (the
        // slant of an N, a slash) falls apart into narrow pieces a thin gap apart. Pieces
        // that together are no wider than the line's characters, and well short of the
        // step from one character to the next, are one character.
        let solid = |(a, b): (f64, f64)| b - a >= 0.45 * line_h && b - a <= 1.05 * line_h;
        let mut widths: Vec<f64> = merged
            .iter()
            .filter(|&&r| solid(r))
            .map(|(a, b)| b - a)
            .collect();
        let mut steps: Vec<f64> = merged
            .windows(2)
            .filter(|p| solid(p[0]) && solid(p[1]))
            .map(|p| 0.5 * (p[1].0 + p[1].1 - p[0].0 - p[0].1))
            .collect();
        if widths.len() >= 3 && !steps.is_empty() {
            widths.sort_by(f64::total_cmp);
            steps.sort_by(f64::total_cmp);
            let cw = widths[widths.len() / 2];
            let pitch = steps[steps.len() / 2];
            let narrow = |a: f64, b: f64| b - a < 0.7 * cw;
            let mut joined: Vec<(f64, f64)> = Vec::with_capacity(merged.len());
            for (x0, x1) in merged {
                if let Some(last) = joined.last_mut() {
                    if narrow(last.0, last.1)
                        && narrow(x0, x1)
                        && x0 - last.1 < 0.5 * cw
                        && x1 - last.0 <= (1.1 * cw).min(0.9 * pitch)
                    {
                        last.1 = x1;
                        continue;
                    }
                }
                joined.push((x0, x1));
            }
            merged = joined;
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

/// The grey level at a point of a flattened picture (pixel `x` covers `x` to `x` + 1),
/// bilinear; outside it paper (a box drawn tight round a line: what lies past it is not
/// the line's).
fn gray_at(g: &Gray, p: [f64; 2]) -> f32 {
    if p[0] < 0.0 || p[1] < 0.0 || p[0] > g.w as f64 || p[1] > g.h as f64 {
        return 255.0;
    }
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
            font = Some(teach(&crop(&g, 4, 12, 396, 68), text, font.as_ref(), None).unwrap());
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
    fn lines_set_close_and_read_top_to_bottom_are_taught_and_read() {
        // Three lines a little more than a line apart, reading down the picture, the
        // first printed fainter: as a code printed sideways on a sachet.
        let texts = ["B52299529C", "SH.NO.4", "MH/105568"];
        let line = |i: usize| Printed {
            text: texts[i],
            at: [60.0 + 32.0 * i as f64, 210.0],
            turn: -90.0,
            pitch: 3.0,
        };
        let bold = picture(&[line(1), line(2)], true, 200, 420);
        let faint = picture(&[line(0)], true, 200, 420);
        let px = bold
            .px
            .iter()
            .zip(&faint.px)
            .map(|(b, f)| b.min(232.0 - 0.6 * (232.0 - f)))
            .collect();
        let g = Gray { w: 200, h: 420, px };
        // Each taught from a box drawn tight round it, read top to bottom.
        let down = Some([0.0, 1.0]);
        let mut font: Option<Font> = None;
        for (i, text) in texts.iter().enumerate() {
            let x = 60 + 32 * i;
            let half = print::line(text).0 * 3 / 2 + 6;
            let boxed = crop(&g, x - 12, 210 - half, x + 12, 210 + half);
            font = Some(
                teach(&boxed, text, font.as_ref(), down).unwrap_or_else(|e| panic!("{text}: {e}")),
            );
        }
        let font = font.unwrap();
        let mut read_back: Vec<(String, f64)> = read(&g, &font, "", 0.75)
            .into_iter()
            .map(|l| (l.text.clone(), l.angle()))
            .collect();
        read_back.sort_by(|a, b| a.0.cmp(&b.0));
        let mut wanted: Vec<&str> = texts.to_vec();
        wanted.sort();
        assert_eq!(
            read_back.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(),
            wanted,
            "{read_back:?}"
        );
        for (text, angle) in &read_back {
            let off = (angle + 90.0 + 540.0).rem_euclid(360.0) - 180.0;
            assert!(off.abs() < 2.0, "{text}: read at {angle}°");
        }
        // A way across the line is not one it reads.
        let boxed = crop(&g, 80, 140, 104, 280);
        let err = teach(&boxed, "SH.NO.4", None, Some([1.0, 0.0])).unwrap_err();
        assert!(err.contains("runs across"), "{err}");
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
        let err = teach(&g, "LOT 447", None, None).unwrap_err();
        assert!(
            err.contains("7 characters") || err.contains("characters were found"),
            "{err}"
        );
        let font = teach(&g, "LOT 4471", None, None).unwrap();
        assert_eq!(font.chars(), ['L', 'O', 'T', '4', '7', '1']);
        assert!(font.dark);
        // Taught again, nothing alike is kept twice.
        let again = teach(&g, "LOT 4471", Some(&font), None).unwrap();
        assert_eq!(again.glyphs.len(), font.glyphs.len());
        // The format a sample suggests.
        assert_eq!(suggest_format("LOT 4471-B"), "LOT 9999-B");
        assert_eq!(format_needs("LOT 9999-A"), ['L', 'O', 'T', '-']);
        let cells = &font.glyphs[0].1;
        let back = decode(&encode(cells)).unwrap();
        assert!(back.iter().zip(cells).all(|(a, b)| (a - b).abs() <= 0.034));
    }
}
