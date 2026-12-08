//! Data Matrix (ECC 200), square symbols 10 × 10 to 44 × 44 and the six oblong ones
//! (8 × 18 to 16 × 48): made (for the practice scene) and read from a grid of modules.
//! Placement and encodation follow ISO/IEC 16022.

use super::{rs, Grid};

/// A symbol size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    /// Modules down and across.
    pub rows: usize,
    pub cols: usize,
    /// Data modules of one region, down and across.
    pub region_rows: usize,
    pub region_cols: usize,
    /// Regions down and across.
    pub down: usize,
    pub across: usize,
    /// Data codewords and check codewords (one block each).
    pub data: usize,
    pub ecc: usize,
}

const fn square(n: usize, region: usize, regions: usize, data: usize, ecc: usize) -> Size {
    Size {
        rows: n,
        cols: n,
        region_rows: region,
        region_cols: region,
        down: regions,
        across: regions,
        data,
        ecc,
    }
}

const fn oblong(
    rows: usize,
    cols: usize,
    region_cols: usize,
    across: usize,
    data: usize,
    ecc: usize,
) -> Size {
    Size {
        rows,
        cols,
        region_rows: rows - 2,
        region_cols,
        down: 1,
        across,
        data,
        ecc,
    }
}

/// Every size read, squares first, each list from the smallest.
pub const SIZES: [Size; 19] = [
    square(10, 8, 1, 3, 5),
    square(12, 10, 1, 5, 7),
    square(14, 12, 1, 8, 10),
    square(16, 14, 1, 12, 12),
    square(18, 16, 1, 18, 14),
    square(20, 18, 1, 22, 18),
    square(22, 20, 1, 30, 20),
    square(24, 22, 1, 36, 24),
    square(26, 24, 1, 44, 28),
    square(32, 14, 2, 62, 36),
    square(36, 16, 2, 86, 42),
    square(40, 18, 2, 114, 48),
    square(44, 20, 2, 144, 56),
    oblong(8, 18, 16, 1, 5, 7),
    oblong(8, 32, 14, 2, 10, 11),
    oblong(12, 26, 24, 1, 16, 14),
    oblong(12, 36, 16, 2, 22, 18),
    oblong(16, 36, 16, 2, 32, 24),
    oblong(16, 48, 22, 2, 49, 28),
];

impl Size {
    pub fn is_square(&self) -> bool {
        self.rows == self.cols
    }

    /// Rows and columns of its mapping matrix (the data modules of all its regions).
    fn matrix(&self) -> (usize, usize) {
        (self.down * self.region_rows, self.across * self.region_cols)
    }
}

fn size_of(rows: usize, cols: usize) -> Option<Size> {
    SIZES
        .iter()
        .copied()
        .find(|s| s.rows == rows && s.cols == cols)
}

/// What a module of the symbol is: a fixed one, or (row, column) of the mapping matrix.
enum Module {
    Fixed(bool),
    Data(usize, usize),
}

fn module(size: &Size, r: usize, c: usize) -> Module {
    let (full_r, full_c) = (size.region_rows + 2, size.region_cols + 2);
    let (rr, ir) = (r / full_r, r % full_r);
    let (rc, ic) = (c / full_c, c % full_c);
    if ic == 0 || ir == full_r - 1 {
        Module::Fixed(true)
    } else if ir == 0 {
        Module::Fixed(ic % 2 == 0)
    } else if ic == full_c - 1 {
        Module::Fixed(ir % 2 == 1)
    } else {
        Module::Data(
            rr * size.region_rows + ir - 1,
            rc * size.region_cols + ic - 1,
        )
    }
}

/// Which codeword bit each module of a `rows` × `cols` mapping matrix holds: (codeword,
/// bit 0–7 from the most significant), or `None` for the fixed corner of some sizes.
fn placement(rows: usize, cols: usize) -> Vec<Option<(usize, u8)>> {
    let mut p = Placer {
        rows: rows as isize,
        cols: cols as isize,
        cells: vec![None; rows * cols],
        done: vec![false; rows * cols],
    };
    let (nrow, ncol) = (p.rows, p.cols);
    let (mut row, mut col, mut chr) = (4isize, 0isize, 0usize);
    loop {
        if row == nrow && col == 0 {
            p.corner(1, chr);
            chr += 1;
        }
        if row == nrow - 2 && col == 0 && ncol % 4 != 0 {
            p.corner(2, chr);
            chr += 1;
        }
        if row == nrow - 2 && col == 0 && ncol % 8 == 4 {
            p.corner(3, chr);
            chr += 1;
        }
        if row == nrow + 4 && col == 2 && ncol % 8 == 0 {
            p.corner(4, chr);
            chr += 1;
        }
        // Up and to the right.
        loop {
            if row < nrow && col >= 0 && !p.done[(row * ncol + col) as usize] {
                p.utah(row, col, chr);
                chr += 1;
            }
            row -= 2;
            col += 2;
            if !(row >= 0 && col < ncol) {
                break;
            }
        }
        row += 1;
        col += 3;
        // Down and to the left.
        loop {
            if row >= 0 && col < ncol && !p.done[(row * ncol + col) as usize] {
                p.utah(row, col, chr);
                chr += 1;
            }
            row += 2;
            col -= 2;
            if !(row < nrow && col >= 0) {
                break;
            }
        }
        row += 3;
        col += 1;
        if !(row < nrow || col < ncol) {
            break;
        }
    }
    p.cells
}

/// The mapping matrix as the placement fills it.
struct Placer {
    rows: isize,
    cols: isize,
    cells: Vec<Option<(usize, u8)>>,
    done: Vec<bool>,
}

impl Placer {
    /// Bit `bit` of codeword `chr` at (`row`, `col`), wrapped round the matrix's edges.
    fn put(&mut self, mut row: isize, mut col: isize, chr: usize, bit: u8) {
        let (rows, cols) = (self.rows, self.cols);
        if row < 0 {
            row += rows;
            col += 4 - ((rows + 4) % 8);
        }
        if col < 0 {
            col += cols;
            row += 4 - ((cols + 4) % 8);
        }
        let i = (row * cols + col) as usize;
        self.cells[i] = Some((chr, bit));
        self.done[i] = true;
    }

    /// The usual shape of a codeword, its last bit at (`row`, `col`).
    fn utah(&mut self, row: isize, col: isize, chr: usize) {
        self.put(row - 2, col - 2, chr, 0);
        self.put(row - 2, col - 1, chr, 1);
        self.put(row - 1, col - 2, chr, 2);
        self.put(row - 1, col - 1, chr, 3);
        self.put(row - 1, col, chr, 4);
        self.put(row, col - 2, chr, 5);
        self.put(row, col - 1, chr, 6);
        self.put(row, col, chr, 7);
    }

    /// One of the four corner shapes.
    fn corner(&mut self, which: u8, chr: usize) {
        let (r, c) = (self.rows, self.cols);
        let places: [(isize, isize); 8] = match which {
            1 => [
                (r - 1, 0),
                (r - 1, 1),
                (r - 1, 2),
                (0, c - 2),
                (0, c - 1),
                (1, c - 1),
                (2, c - 1),
                (3, c - 1),
            ],
            2 => [
                (r - 3, 0),
                (r - 2, 0),
                (r - 1, 0),
                (0, c - 4),
                (0, c - 3),
                (0, c - 2),
                (0, c - 1),
                (1, c - 1),
            ],
            3 => [
                (r - 3, 0),
                (r - 2, 0),
                (r - 1, 0),
                (0, c - 2),
                (0, c - 1),
                (1, c - 1),
                (2, c - 1),
                (3, c - 1),
            ],
            _ => [
                (r - 1, 0),
                (r - 1, c - 1),
                (0, c - 3),
                (0, c - 2),
                (0, c - 1),
                (1, c - 3),
                (1, c - 2),
                (1, c - 1),
            ],
        };
        for (bit, (pr, pc)) in places.into_iter().enumerate() {
            self.put(pr, pc, chr, bit as u8);
        }
    }
}

// ── reading ──

/// The text of a Data Matrix sampled as `grid` (the solid L at the left and the bottom).
pub fn read(grid: &Grid) -> Option<String> {
    let size = size_of(grid.rows, grid.cols)?;
    let (mr, mc) = size.matrix();
    let (data_len, ecc) = (size.data, size.ecc);
    let mut mapping = vec![false; mr * mc];
    for r in 0..size.rows {
        for c in 0..size.cols {
            if let Module::Data(r2, c2) = module(&size, r, c) {
                mapping[r2 * mc + c2] = grid.at(r, c);
            }
        }
    }
    let mut codewords = vec![0u8; data_len + ecc];
    for (i, cell) in placement(mr, mc).into_iter().enumerate() {
        if let Some((chr, bit)) = cell {
            if chr < codewords.len() && mapping[i] {
                codewords[chr] |= 0x80 >> bit;
            }
        }
    }
    rs::data_matrix().correct(&mut codewords, ecc)?;
    decode(&codewords[..data_len])
}

/// The text of a symbol's data codewords.
fn decode(cw: &[u8]) -> Option<String> {
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    let mut upper = false;
    let push = |out: &mut Vec<u8>, c: u8, upper: &mut bool| {
        out.push(if *upper { c.wrapping_add(128) } else { c });
        *upper = false;
    };
    while i < cw.len() {
        let c = cw[i];
        i += 1;
        match c {
            1..=128 => push(&mut out, c - 1, &mut upper),
            129 => break,
            130..=229 => out.extend_from_slice(format!("{:02}", c - 130).as_bytes()),
            230 | 239 => i = triples(cw, i, &mut out, if c == 230 { Set::C40 } else { Set::Text }),
            238 => i = triples(cw, i, &mut out, Set::X12),
            240 => i = edifact(cw, i, &mut out),
            231 => {
                // Base 256: a length, then the bytes, each randomised by its place.
                let un = |k: usize| -> u8 {
                    let r = ((149 * (k + 1)) % 255 + 1) as u8;
                    cw[k].wrapping_sub(r)
                };
                if i >= cw.len() {
                    break;
                }
                let d1 = un(i) as usize;
                i += 1;
                let len = match d1 {
                    0 => cw.len() - i,
                    1..=249 => d1,
                    _ => {
                        if i >= cw.len() {
                            return None;
                        }
                        let d2 = un(i) as usize;
                        i += 1;
                        250 * (d1 - 249) + d2
                    }
                };
                for _ in 0..len {
                    if i >= cw.len() {
                        return None;
                    }
                    out.push(un(i));
                    i += 1;
                }
            }
            232 => {
                if !out.is_empty() {
                    out.push(0x1D);
                }
            }
            235 => upper = true,
            236 => out.extend_from_slice(b"[)>\x1E05\x1D"),
            237 => out.extend_from_slice(b"[)>\x1E06\x1D"),
            241 => {
                // ECI: its number, skipped.
                let first = *cw.get(i)?;
                i += if first < 128 {
                    1
                } else if first < 192 {
                    2
                } else {
                    3
                };
            }
            233 | 234 => {}
            _ => return None,
        }
    }
    Some(match String::from_utf8(out) {
        Ok(text) => text,
        Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Set {
    C40,
    Text,
    X12,
}

/// C40, Text or X12: three values in each pair of codewords, until 254 or the end. Where
/// reading goes on.
fn triples(cw: &[u8], mut i: usize, out: &mut Vec<u8>, set: Set) -> usize {
    let mut shift = 0u8;
    let mut upper = false;
    while i + 1 < cw.len() {
        if cw[i] == 254 {
            return i + 1;
        }
        let v = (cw[i] as u32) * 256 + cw[i + 1] as u32 - 1;
        i += 2;
        for value in [v / 1600, (v / 40) % 40, v % 40] {
            let value = value as u8;
            let mut emit = |c: u8, out: &mut Vec<u8>| {
                out.push(if upper { c.wrapping_add(128) } else { c });
                upper = false;
            };
            if set == Set::X12 {
                match value {
                    0 => emit(b'\r', out),
                    1 => emit(b'*', out),
                    2 => emit(b'>', out),
                    3 => emit(b' ', out),
                    4..=13 => emit(b'0' + value - 4, out),
                    14..=39 => emit(b'A' + value - 14, out),
                    _ => {}
                }
                continue;
            }
            match shift {
                0 => match value {
                    0..=2 => shift = value + 1,
                    3 => emit(b' ', out),
                    4..=13 => emit(b'0' + value - 4, out),
                    14..=39 => emit(if set == Set::C40 { b'A' } else { b'a' } + value - 14, out),
                    _ => {}
                },
                1 => {
                    emit(value, out);
                    shift = 0;
                }
                2 => {
                    match value {
                        0..=14 => emit(b'!' + value, out),
                        15..=21 => emit(b':' + value - 15, out),
                        22..=26 => emit(b'[' + value - 22, out),
                        27 => out.push(0x1D),
                        30 => upper = true,
                        _ => {}
                    }
                    shift = 0;
                }
                _ => {
                    let c = 96 + value;
                    let c = match (set, value) {
                        (Set::Text, 1..=26) => b'A' + value - 1,
                        _ => c,
                    };
                    emit(c, out);
                    shift = 0;
                }
            }
        }
    }
    i
}

/// EDIFACT: four 6-bit values in each three codewords, until the value 31.
fn edifact(cw: &[u8], mut i: usize, out: &mut Vec<u8>) -> usize {
    while i < cw.len() {
        let bytes = [
            cw[i],
            *cw.get(i + 1).unwrap_or(&0),
            *cw.get(i + 2).unwrap_or(&0),
        ];
        let v = (bytes[0] as u32) << 16 | (bytes[1] as u32) << 8 | bytes[2] as u32;
        let taken = (cw.len() - i).min(3);
        for k in 0..4 {
            let value = (v >> (18 - 6 * k) & 0x3F) as u8;
            if value == 31 {
                // Back to ASCII from the next whole codeword.
                return i + (6 * (k + 1usize)).div_ceil(8);
            }
            out.push(if value < 32 { value + 64 } else { value });
        }
        i += taken;
    }
    i
}

// ── making ──

/// A Data Matrix of `text` (ASCII encodation), the smallest square that holds it; `None`
/// when it needs more than 44 × 44.
pub fn make(text: &str) -> Option<Grid> {
    make_in(text, true)
}

/// The same in the smallest oblong symbol that holds it; `None` when it needs more than
/// 16 × 48.
pub fn make_oblong(text: &str) -> Option<Grid> {
    make_in(text, false)
}

fn make_in(text: &str, square: bool) -> Option<Grid> {
    let bytes = text.as_bytes();
    let mut data = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_digit() && bytes.get(i + 1).is_some_and(|d| d.is_ascii_digit()) {
            data.push(130 + (c - b'0') * 10 + (bytes[i + 1] - b'0'));
            i += 2;
            continue;
        }
        if c >= 128 {
            data.push(235);
            data.push(c - 127);
        } else {
            data.push(c + 1);
        }
        i += 1;
    }
    let size = SIZES
        .iter()
        .copied()
        .find(|s| s.is_square() == square && s.data >= data.len())?;
    let (capacity, ecc) = (size.data, size.ecc);
    if data.len() < capacity {
        data.push(129);
    }
    while data.len() < capacity {
        let pos = data.len() + 1;
        let mut pad = 129 + ((149 * pos) % 253) as u32 + 1;
        if pad > 254 {
            pad -= 254;
        }
        data.push(pad as u8);
    }
    let mut codewords = data.clone();
    codewords.extend(rs::data_matrix().encode(&data, ecc));
    let (mr, mc) = size.matrix();
    let mut mapping = vec![false; mr * mc];
    let cells = placement(mr, mc);
    for (k, cell) in cells.iter().enumerate() {
        if let Some((chr, bit)) = *cell {
            mapping[k] = codewords[chr] & (0x80 >> bit) != 0;
        }
    }
    // The fixed pattern of an unfilled corner.
    if cells[mr * mc - 1].is_none() {
        mapping[mr * mc - 1] = true;
        mapping[(mr - 2) * mc + mc - 2] = true;
    }
    let mut grid = Grid::oblong(size.rows, size.cols);
    for r in 0..size.rows {
        for c in 0..size.cols {
            let dark = match module(&size, r, c) {
                Module::Fixed(d) => d,
                Module::Data(r2, c2) => mapping[r2 * mc + c2],
            };
            grid.set(r, c, dark);
        }
    }
    Some(grid)
}

/// How well `grid` shows the finder and timing of a Data Matrix of its size, 0–1.
pub fn likeness(grid: &Grid) -> f64 {
    let Some(size) = size_of(grid.rows, grid.cols) else {
        return 0.0;
    };
    let (mut same, mut all) = (0usize, 0usize);
    for r in 0..size.rows {
        for c in 0..size.cols {
            if let Module::Fixed(dark) = module(&size, r, c) {
                all += 1;
                same += (grid.at(r, c) == dark) as usize;
            }
        }
    }
    same as f64 / all.max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_places_its_codewords_once() {
        for size in &SIZES {
            let (mr, mc) = size.matrix();
            let cells = placement(mr, mc);
            let n = format!("{}×{}", size.rows, size.cols);
            let total = size.data + size.ecc;
            assert_eq!(mr * mc / 8, total, "{n}");
            let mut seen = vec![0u8; total];
            for (chr, _) in cells.iter().flatten() {
                assert!(*chr < total, "{n}: codeword {chr} of {total}");
                seen[*chr] += 1;
            }
            assert!(seen.iter().all(|&s| s == 8), "{n}: {seen:?}");
        }
    }

    #[test]
    fn a_made_symbol_reads_back_at_every_size() {
        for len in [1, 3, 8, 15, 30, 60, 120, 140] {
            let text: String = (0..len)
                .map(|i| (b'a' + (i * 5 % 26) as u8) as char)
                .collect();
            let grid = make(&text).unwrap();
            assert!((likeness(&grid) - 1.0).abs() < 1e-9);
            assert_eq!(read(&grid).as_deref(), Some(text.as_str()), "{len}");
        }
        let digits = make("0123456789012").unwrap();
        // Six digit pairs and one digit: seven codewords, a 14 × 14 symbol.
        assert_eq!(digits.cols, 14);
        assert_eq!(read(&digits).as_deref(), Some("0123456789012"));
    }

    #[test]
    fn an_oblong_symbol_reads_back_at_every_size() {
        let mut seen = Vec::new();
        for len in [1, 6, 12, 20, 30, 45] {
            let text: String = (0..len)
                .map(|i| (b'A' + (i * 3 % 26) as u8) as char)
                .collect();
            let grid = make_oblong(&text).unwrap();
            assert!(grid.rows < grid.cols);
            assert!((likeness(&grid) - 1.0).abs() < 1e-9);
            assert_eq!(read(&grid).as_deref(), Some(text.as_str()), "{len}");
            seen.push((grid.rows, grid.cols));
        }
        assert_eq!(
            seen,
            [(8, 18), (8, 32), (12, 26), (12, 36), (16, 36), (16, 48)]
        );
        // A damaged one still reads.
        let mut grid = make_oblong("2026-12-08 L17").unwrap();
        for (r, c) in [(3, 5), (4, 9), (6, 14)] {
            let v = grid.at(r, c);
            grid.set(r, c, !v);
        }
        assert_eq!(read(&grid).as_deref(), Some("2026-12-08 L17"));
    }

    #[test]
    fn a_damaged_symbol_still_reads() {
        let text = "LOT 4471-B";
        let mut grid = make(text).unwrap();
        for (r, c) in [(3, 4), (4, 4), (5, 9), (8, 2), (9, 10)] {
            let v = grid.at(r, c);
            grid.set(r, c, !v);
        }
        assert_eq!(read(&grid).as_deref(), Some(text));
    }

    #[test]
    fn c40_text_and_base256_are_read() {
        // "AIM" in C40: (14+1)·1600... values A=14, I=22, M=26.
        let v = 1600 * 14 + 40 * 22 + 26 + 1;
        let cw = [230, (v / 256) as u8, (v % 256) as u8, 254, b'1' + 1];
        assert_eq!(decode(&cw).as_deref(), Some("AIM1"));
        let v = 1600 * 14 + 40 * 22 + 26 + 1;
        assert_eq!(
            decode(&[239, (v / 256) as u8, (v % 256) as u8]).as_deref(),
            Some("aim")
        );
        // Base 256 of "ab" at codewords 2 to 4.
        let r = |k: usize| ((149 * k) % 255 + 1) as u8;
        let cw = [
            231,
            2u8.wrapping_add(r(2)),
            b'a'.wrapping_add(r(3)),
            b'b'.wrapping_add(r(4)),
        ];
        assert_eq!(decode(&cw).as_deref(), Some("ab"));
    }
}
