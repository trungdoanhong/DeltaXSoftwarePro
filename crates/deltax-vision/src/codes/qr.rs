//! QR codes, versions 1 to 40 (21 to 177 modules): made (for the practice scene) and read
//! from a grid of modules. Placement, masks and the format and version bits follow
//! ISO/IEC 18004.

use super::{rs, Grid};

/// Error correction levels in the order of `EC_PER_BLOCK`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    L = 0,
    M = 1,
    Q = 2,
    H = 3,
}

impl Level {
    /// The two bits the format information gives the level.
    fn bits(self) -> u32 {
        match self {
            Level::L => 1,
            Level::M => 0,
            Level::Q => 3,
            Level::H => 2,
        }
    }
}

/// The highest version read and made.
pub const MAX_VERSION: usize = 40;

/// Check codewords in each block, per level (L, M, Q, H) and version (ISO/IEC 18004,
/// table 9).
const EC_PER_BLOCK: [[u8; MAX_VERSION]; 4] = [
    [
        7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30,
        30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28,
        28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
    ],
    [
        13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30,
        30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
];

/// Blocks, per level and version.
const BLOCK_COUNT: [[u8; MAX_VERSION]; 4] = [
    [
        1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13,
        14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25,
    ],
    [
        1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23,
        25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49,
    ],
    [
        1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29,
        34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68,
    ],
    [
        1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35,
        37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81,
    ],
];

/// Centres of the alignment patterns along each side, per version: from 6 to the side
/// less 7, evenly spaced but for the first gap.
fn align(version: usize) -> &'static [usize] {
    static TABLE: std::sync::OnceLock<Vec<Vec<usize>>> = std::sync::OnceLock::new();
    &TABLE.get_or_init(|| {
        (1..=MAX_VERSION)
            .map(|v| {
                if v == 1 {
                    return Vec::new();
                }
                let count = v / 7 + 2;
                let step = (v * 8 + count * 3 + 5) / (count * 4 - 4) * 2;
                let mut out = vec![6];
                let last = size(v) - 7;
                for k in (0..count - 1).rev() {
                    out.push(last - k * step);
                }
                out
            })
            .collect()
    })[version - 1]
}

/// Codewords a symbol of `version` holds (its modules that are not fixed, by eight).
fn raw_codewords(version: usize) -> usize {
    let v = version;
    let mut modules = (16 * v + 128) * v + 64;
    if v >= 2 {
        let count = v / 7 + 2;
        modules -= (25 * count - 10) * count - 55;
        if v >= 7 {
            modules -= 36;
        }
    }
    modules / 8
}

const ALNUM: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

/// Modules across a symbol of `version`.
pub fn size(version: usize) -> usize {
    17 + 4 * version
}

/// The version of a symbol `n` modules across.
pub fn version_of(n: usize) -> Option<usize> {
    (n >= 21 && (n - 17).is_multiple_of(4))
        .then(|| (n - 17) / 4)
        .filter(|v| *v <= MAX_VERSION)
}

/// Whether (`r`, `c`) belongs to a fixed pattern of a symbol of `version`, not to data.
fn is_function(version: usize, r: usize, c: usize) -> bool {
    let n = size(version);
    let finder = (r < 9 && (c < 9 || c >= n - 8)) || (r >= n - 8 && c < 9);
    if finder || r == 6 || c == 6 {
        return true;
    }
    let align = align(version);
    for (i, &ar) in align.iter().enumerate() {
        for (j, &ac) in align.iter().enumerate() {
            let last = align.len() - 1;
            if (i == 0 && (j == 0 || j == last)) || (i == last && j == 0) {
                continue;
            }
            if r.abs_diff(ar) <= 2 && c.abs_diff(ac) <= 2 {
                return true;
            }
        }
    }
    version >= 7
        && ((r < 6 && (n - 11..n - 8).contains(&c)) || (c < 6 && (n - 11..n - 8).contains(&r)))
}

/// Where the 15 format bits go, most significant first: the copy round the top left
/// finder, and the copy split between the other two.
fn format_places(n: usize) -> [[(usize, usize); 15]; 2] {
    let mut first = [(0, 0); 15];
    let mut k = 0;
    for c in [0, 1, 2, 3, 4, 5, 7, 8] {
        first[k] = (8, c);
        k += 1;
    }
    for r in [7, 5, 4, 3, 2, 1, 0] {
        first[k] = (r, 8);
        k += 1;
    }
    let mut second = [(0, 0); 15];
    for (k, place) in second.iter_mut().enumerate() {
        *place = if k < 7 {
            (n - 1 - k, 8)
        } else {
            (8, n - 15 + k)
        };
    }
    [first, second]
}

/// Where the 18 version bits go (versions 7 and up), most significant first: left of the
/// top right finder, and the same turned over above the bottom left one.
fn version_places(n: usize) -> [[(usize, usize); 18]; 2] {
    let (mut top, mut left) = ([(0, 0); 18], [(0, 0); 18]);
    let mut k = 0;
    for j in (0..6).rev() {
        for i in (n - 11..=n - 9).rev() {
            top[k] = (j, i);
            left[k] = (i, j);
            k += 1;
        }
    }
    [top, left]
}

/// The 15 format bits of `level` and `mask`, with their check bits and the fixed XOR.
fn format_bits(level: Level, mask: u32) -> u32 {
    let data = (level.bits() << 3) | mask;
    (bch(data, 10, 0x537) | (data << 10)) ^ 0x5412
}

/// The 18 version bits of `version` with their check bits.
fn version_bits(version: usize) -> u32 {
    (version as u32) << 12 | bch(version as u32, 12, 0x1F25)
}

/// The remainder of `data` × x^`shift` divided by `poly`.
fn bch(data: u32, shift: u32, poly: u32) -> u32 {
    let degree = 31 - poly.leading_zeros();
    let mut value = data << shift;
    while value != 0 && 31 - value.leading_zeros() >= degree {
        value ^= poly << (31 - value.leading_zeros() - degree);
    }
    value
}

fn masked(mask: u32, r: usize, c: usize) -> bool {
    match mask {
        0 => (r + c).is_multiple_of(2),
        1 => r.is_multiple_of(2),
        2 => c.is_multiple_of(3),
        3 => (r + c).is_multiple_of(3),
        4 => (r / 2 + c / 3).is_multiple_of(2),
        5 => (r * c) % 2 + (r * c) % 3 == 0,
        6 => ((r * c) % 2 + (r * c) % 3).is_multiple_of(2),
        _ => ((r + c) % 2 + (r * c) % 3).is_multiple_of(2),
    }
}

/// The data modules in reading order: up and down two columns at a time from the bottom
/// right, stepping over the vertical timing pattern.
fn data_places(version: usize) -> Vec<(usize, usize)> {
    let n = size(version);
    let mut places = Vec::new();
    let mut up = true;
    let mut col = n as isize - 1;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for k in 0..n {
            let r = if up { n - 1 - k } else { k };
            for dc in 0..2 {
                let c = (col - dc) as usize;
                if !is_function(version, r, c) {
                    places.push((r, c));
                }
            }
        }
        up = !up;
        col -= 2;
    }
    places
}

/// Bits of a character count in `mode` (numeric, alphanumeric, byte, kanji) for `version`.
fn count_bits(mode: u32, version: usize) -> usize {
    let size = match version {
        1..=9 => 0,
        10..=26 => 1,
        _ => 2,
    };
    let bits = match mode {
        1 => [10, 12, 14],
        2 => [9, 11, 13],
        4 => [8, 16, 16],
        _ => [8, 10, 12],
    };
    bits[size]
}

/// Check codewords per block, and the data codewords of each block: the first blocks one
/// codeword shorter when they do not share the codewords out evenly.
fn block_sizes(version: usize, level: Level) -> (usize, Vec<usize>) {
    let ec = EC_PER_BLOCK[level as usize][version - 1] as usize;
    let blocks = BLOCK_COUNT[level as usize][version - 1] as usize;
    let raw = raw_codewords(version);
    let short = blocks - raw % blocks;
    let short_len = raw / blocks;
    let sizes = (0..blocks)
        .map(|b| {
            if b < short {
                short_len - ec
            } else {
                short_len + 1 - ec
            }
        })
        .collect();
    (ec, sizes)
}

// ── reading ──

/// The text of a QR code sampled as `grid` (row 0 at the top, read the right way round).
pub fn read(grid: &Grid) -> Option<String> {
    let n = grid.side()?;
    let version = version_of(n)?;
    // Format: the closest of the 32 valid patterns to either copy.
    let copies = format_places(n).map(|places| {
        places
            .iter()
            .fold(0u32, |acc, &(r, c)| acc << 1 | grid.at(r, c) as u32)
    });
    let (mut best, mut level, mut mask) = (u32::MAX, Level::M, 0);
    for l in [Level::L, Level::M, Level::Q, Level::H] {
        for m in 0..8 {
            let bits = format_bits(l, m);
            let d = copies
                .iter()
                .map(|c| (c ^ bits).count_ones())
                .min()
                .unwrap_or(99);
            if d < best {
                (best, level, mask) = (d, l, m);
            }
        }
    }
    if best > 3 {
        return None;
    }
    if version >= 7 {
        let read = version_places(n).map(|places| {
            places
                .iter()
                .fold(0u32, |acc, &(r, c)| acc << 1 | grid.at(r, c) as u32)
        });
        let near = read
            .iter()
            .map(|v| (v ^ version_bits(version)).count_ones())
            .min()
            .unwrap_or(99);
        if near > 3 {
            return None;
        }
    }
    let mut codewords = Vec::new();
    let (mut byte, mut bits) = (0u8, 0);
    for (r, c) in data_places(version) {
        byte = byte << 1 | (grid.at(r, c) ^ masked(mask, r, c)) as u8;
        bits += 1;
        if bits == 8 {
            codewords.push(byte);
            (byte, bits) = (0, 0);
        }
    }
    let (ec, sizes) = block_sizes(version, level);
    let total: usize = sizes.iter().map(|d| d + ec).sum();
    if codewords.len() < total {
        return None;
    }
    // Undo the interleaving, mend each block, and join their data.
    let mut blocks: Vec<Vec<u8>> = sizes.iter().map(|&d| Vec::with_capacity(d + ec)).collect();
    let mut k = 0;
    let most = sizes.iter().copied().max().unwrap_or(0);
    for i in 0..most {
        for (b, &d) in sizes.iter().enumerate() {
            if i < d {
                blocks[b].push(codewords[k]);
                k += 1;
            }
        }
    }
    for _ in 0..ec {
        for block in blocks.iter_mut() {
            block.push(codewords[k]);
            k += 1;
        }
    }
    let field = rs::qr();
    let mut data = Vec::new();
    for (block, &d) in blocks.iter_mut().zip(&sizes) {
        field.correct(block, ec)?;
        data.extend_from_slice(&block[..d]);
    }
    parse(&data, version)
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn left(&self) -> usize {
        self.data.len() * 8 - self.at
    }

    fn take(&mut self, n: usize) -> Option<u32> {
        if n > self.left() {
            return None;
        }
        let mut v = 0u32;
        for _ in 0..n {
            let bit = self.data[self.at / 8] >> (7 - self.at % 8) & 1;
            v = v << 1 | bit as u32;
            self.at += 1;
        }
        Some(v)
    }
}

/// The text of a QR code's data codewords.
fn parse(data: &[u8], version: usize) -> Option<String> {
    let mut bits = Bits { data, at: 0 };
    let mut bytes: Vec<u8> = Vec::new();
    while bits.left() >= 4 {
        match bits.take(4)? {
            0 => break,
            1 => {
                let mut count = bits.take(count_bits(1, version))? as usize;
                while count > 0 {
                    let take = count.min(3);
                    let v = bits.take([0, 4, 7, 10][take])?;
                    let digits = format!("{v:0take$}");
                    if digits.len() != take {
                        return None;
                    }
                    bytes.extend_from_slice(digits.as_bytes());
                    count -= take;
                }
            }
            2 => {
                let mut count = bits.take(count_bits(2, version))? as usize;
                while count >= 2 {
                    let v = bits.take(11)? as usize;
                    if v >= 45 * 45 {
                        return None;
                    }
                    bytes.push(ALNUM[v / 45]);
                    bytes.push(ALNUM[v % 45]);
                    count -= 2;
                }
                if count == 1 {
                    let v = bits.take(6)? as usize;
                    bytes.push(*ALNUM.get(v)?);
                }
            }
            4 => {
                let count = bits.take(count_bits(4, version))?;
                for _ in 0..count {
                    bytes.push(bits.take(8)? as u8);
                }
            }
            8 => {
                // Kanji: shown as one mark each (no Shift JIS table here).
                let count = bits.take(count_bits(8, version))?;
                for _ in 0..count {
                    bits.take(13)?;
                    bytes.push(b'?');
                }
            }
            7 => {
                // ECI: which character set follows; read as UTF-8 or Latin-1 anyway.
                let first = bits.take(8)?;
                if first & 0x80 != 0 {
                    bits.take(if first & 0x40 == 0 { 8 } else { 16 })?;
                }
            }
            3 => {
                bits.take(16)?;
            }
            5 => {}
            9 => {
                bits.take(8)?;
            }
            _ => return None,
        }
    }
    Some(match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
    })
}

// ── making ──

/// A QR code of `text` (byte mode) at `level`, the smallest version it fits; `None` when it
/// needs more than version 40.
pub fn make(text: &str, level: Level) -> Option<Grid> {
    let data = text.as_bytes();
    let version = (1..=MAX_VERSION).find(|&v| {
        let (_, sizes) = block_sizes(v, level);
        4 + count_bits(4, v) + 8 * data.len() <= sizes.iter().sum::<usize>() * 8
    })?;
    let (ec, sizes) = block_sizes(version, level);
    let capacity: usize = sizes.iter().sum();
    let mut bits: Vec<bool> = Vec::new();
    let put = |v: u32, n: usize, bits: &mut Vec<bool>| {
        for i in (0..n).rev() {
            bits.push(v >> i & 1 == 1);
        }
    };
    put(4, 4, &mut bits);
    put(data.len() as u32, count_bits(4, version), &mut bits);
    for &b in data {
        put(b as u32, 8, &mut bits);
    }
    let end = (capacity * 8 - bits.len()).min(4);
    put(0, end, &mut bits);
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }
    let mut codewords: Vec<u8> = bits
        .chunks(8)
        .map(|c| c.iter().fold(0u8, |acc, &b| acc << 1 | b as u8))
        .collect();
    for pad in [0xEC, 0x11].iter().cycle() {
        if codewords.len() >= capacity {
            break;
        }
        codewords.push(*pad);
    }
    // Blocks, their check codewords, interleaved.
    let field = rs::qr();
    let mut blocks = Vec::new();
    let mut at = 0;
    for &d in &sizes {
        let block = codewords[at..at + d].to_vec();
        at += d;
        let check = field.encode(&block, ec);
        blocks.push((block, check));
    }
    let mut stream = Vec::new();
    let most = sizes.iter().copied().max().unwrap_or(0);
    for i in 0..most {
        for (block, _) in &blocks {
            if let Some(&b) = block.get(i) {
                stream.push(b);
            }
        }
    }
    for i in 0..ec {
        for (_, check) in &blocks {
            stream.push(check[i]);
        }
    }

    let n = size(version);
    let mut grid = Grid::new(n);
    draw_fixed(&mut grid, version);
    let places = data_places(version);
    let bit_at = |k: usize| stream.get(k / 8).is_some_and(|b| b >> (7 - k % 8) & 1 == 1);
    // The mask with the fewest blots and runs.
    let mut best: Option<(u32, Grid)> = None;
    for mask in 0..8 {
        let mut g = grid.clone();
        for (k, &(r, c)) in places.iter().enumerate() {
            g.set(r, c, bit_at(k) ^ masked(mask, r, c));
        }
        let bits = format_bits(level, mask);
        for copy in format_places(n) {
            for (k, &(r, c)) in copy.iter().enumerate() {
                g.set(r, c, bits >> (14 - k) & 1 == 1);
            }
        }
        let score = penalty(&g);
        if best.as_ref().is_none_or(|(s, _)| score < *s) {
            best = Some((score, g));
        }
    }
    best.map(|(_, g)| g)
}

fn draw_fixed(grid: &mut Grid, version: usize) {
    let n = size(version);
    let finder = |grid: &mut Grid, r0: usize, c0: usize| {
        for dr in 0..7 {
            for dc in 0..7 {
                let ring = dr.min(dc).min(6 - dr).min(6 - dc);
                grid.set(r0 + dr, c0 + dc, ring != 1);
            }
        }
    };
    finder(grid, 0, 0);
    finder(grid, 0, n - 7);
    finder(grid, n - 7, 0);
    for i in 8..n - 8 {
        grid.set(6, i, i % 2 == 0);
        grid.set(i, 6, i % 2 == 0);
    }
    let align = align(version);
    let last = align.len().saturating_sub(1);
    for (i, &ar) in align.iter().enumerate() {
        for (j, &ac) in align.iter().enumerate() {
            // None where a finder is.
            if (i == 0 && (j == 0 || j == last)) || (i == last && j == 0) {
                continue;
            }
            for dr in 0..5 {
                for dc in 0..5 {
                    let ring = dr.min(dc).min(4 - dr).min(4 - dc);
                    grid.set(ar + dr - 2, ac + dc - 2, ring != 1);
                }
            }
        }
    }
    grid.set(n - 8, 8, true);
    if version >= 7 {
        let bits = version_bits(version);
        for copy in version_places(n) {
            for (k, &(r, c)) in copy.iter().enumerate() {
                grid.set(r, c, bits >> (17 - k) & 1 == 1);
            }
        }
    }
}

/// Runs of five or more alike, 2 × 2 blocks and an uneven share of dark (rules 1, 2, 4).
fn penalty(g: &Grid) -> u32 {
    let n = g.cols;
    let mut score = 0u32;
    for line in 0..n {
        for across in [false, true] {
            let (mut run, mut last) = (0, None);
            for i in 0..n {
                let v = if across { g.at(line, i) } else { g.at(i, line) };
                if Some(v) == last {
                    run += 1;
                } else {
                    if run >= 5 {
                        score += run - 2;
                    }
                    (run, last) = (1, Some(v));
                }
            }
            if run >= 5 {
                score += run - 2;
            }
        }
    }
    for r in 0..n - 1 {
        for c in 0..n - 1 {
            let v = g.at(r, c);
            if g.at(r, c + 1) == v && g.at(r + 1, c) == v && g.at(r + 1, c + 1) == v {
                score += 3;
            }
        }
    }
    let dark = g.dark.iter().filter(|&&d| d).count() as u32;
    let percent = dark * 100 / (n * n) as u32;
    score + percent.abs_diff(50) / 5 * 10
}

/// How well `grid` shows the fixed patterns of a QR code of its size, 0–1.
pub fn likeness(grid: &Grid) -> f64 {
    let Some(n) = grid.side().filter(|&n| version_of(n).is_some()) else {
        return 0.0;
    };
    let (mut same, mut all) = (0usize, 0usize);
    let mut check = |r: usize, c: usize, dark: bool| {
        all += 1;
        same += (grid.at(r, c) == dark) as usize;
    };
    for (r0, c0) in [(0, 0), (0, n - 7), (n - 7, 0)] {
        for dr in 0..7 {
            for dc in 0..7 {
                let ring = dr.min(dc).min(6 - dr).min(6 - dc);
                check(r0 + dr, c0 + dc, ring != 1);
            }
        }
    }
    for i in 0..8 {
        check(7, i, false);
        check(i, 7, false);
        check(7, n - 1 - i, false);
        check(i, n - 8, false);
        check(n - 8, i, false);
        check(n - 1 - i, 7, false);
    }
    for i in 8..n - 8 {
        check(6, i, i % 2 == 0);
        check(i, 6, i % 2 == 0);
    }
    same as f64 / all as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_and_version_bits_are_the_standard_ones() {
        // Level M, mask 0, and version 7, as printed in the standard.
        assert_eq!(format_bits(Level::M, 0), 0b101010000010010);
        assert_eq!(format_bits(Level::L, 4), 0b110011000101111);
        assert_eq!(version_bits(7), 0b000111110010010100);
        // Data codewords of the largest symbols, as the standard lists them.
        let data = |v, l| block_sizes(v, l).1.iter().sum::<usize>();
        assert_eq!(data(40, Level::L), 2956);
        assert_eq!(data(40, Level::M), 2334);
        assert_eq!(data(40, Level::Q), 1666);
        assert_eq!(data(40, Level::H), 1276);
        assert_eq!(data(15, Level::Q), 295);
        assert_eq!(data(10, Level::M), 216);
        assert_eq!(align(32), &[6, 34, 60, 86, 112, 138]);
        assert_eq!(align(36), &[6, 24, 50, 76, 102, 128, 154]);
        assert_eq!(version_bits(40), 0b101000110001101001);
        // Every version has as many data modules as its codewords need.
        for v in 1..=MAX_VERSION {
            let (ec, sizes) = block_sizes(v, Level::M);
            let codewords: usize = sizes.iter().map(|d| d + ec).sum();
            let modules = data_places(v).len();
            assert_eq!(codewords, modules / 8, "version {v}");
            assert!(
                modules >= codewords * 8 && modules - codewords * 8 < 8,
                "version {v}: {modules} modules for {codewords} codewords"
            );
        }
    }

    #[test]
    fn a_made_code_reads_back_at_every_level_and_length() {
        for level in [Level::L, Level::M, Level::Q, Level::H] {
            for len in [1, 5, 17, 40, 90, 300, 1200, 2900] {
                let text: String = (0..len)
                    .map(|i| (b'A' + (i * 7 % 26) as u8) as char)
                    .collect();
                if let Some(grid) = make(&text, level) {
                    assert!((likeness(&grid) - 1.0).abs() < 1e-9);
                    assert_eq!(
                        read(&grid).as_deref(),
                        Some(text.as_str()),
                        "{level:?} {len}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_damaged_code_still_reads() {
        let text = "https://deltaxrobot.com/p/A17";
        let mut grid = make(text, Level::M).unwrap();
        // A blot of nine modules in the data area.
        for r in 14..17 {
            for c in 14..17 {
                let v = grid.at(r, c);
                grid.set(r, c, !v);
            }
        }
        assert_eq!(read(&grid).as_deref(), Some(text));
    }

    #[test]
    fn numeric_and_alphanumeric_segments_are_read() {
        // 1-M "01234567" in numeric mode: mode, count, 012 345 67, then the end.
        let mut bits = String::from("0001");
        bits += &format!("{:010b}", 8);
        bits += &format!("{:010b}{:010b}{:07b}", 12, 345, 67);
        bits += "0010";
        bits += &format!("{:09b}", 3);
        bits += &format!("{:011b}{:06b}", 10 * 45 + 11, 12);
        bits += "0000";
        while bits.len() % 8 != 0 {
            bits.push('0');
        }
        let data: Vec<u8> = bits
            .as_bytes()
            .chunks(8)
            .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 2).unwrap())
            .collect();
        assert_eq!(parse(&data, 1).as_deref(), Some("01234567ABC"));
    }
}
