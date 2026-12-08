//! Barcodes: Code 128, EAN-13 / UPC-A and Code 39. Made as a row of modules (for the
//! practice scene) and read from the widths of the light and dark runs along a line.

use deltax_contract::CodeKind;

/// Widths of bar, space, bar, space, bar, space of the 107 Code 128 symbols (106 is the
/// stop, whose last bar of 2 follows).
const C128: [[u8; 6]; 107] = [
    [2, 1, 2, 2, 2, 2],
    [2, 2, 2, 1, 2, 2],
    [2, 2, 2, 2, 2, 1],
    [1, 2, 1, 2, 2, 3],
    [1, 2, 1, 3, 2, 2],
    [1, 3, 1, 2, 2, 2],
    [1, 2, 2, 2, 1, 3],
    [1, 2, 2, 3, 1, 2],
    [1, 3, 2, 2, 1, 2],
    [2, 2, 1, 2, 1, 3],
    [2, 2, 1, 3, 1, 2],
    [2, 3, 1, 2, 1, 2],
    [1, 1, 2, 2, 3, 2],
    [1, 2, 2, 1, 3, 2],
    [1, 2, 2, 2, 3, 1],
    [1, 1, 3, 2, 2, 2],
    [1, 2, 3, 1, 2, 2],
    [1, 2, 3, 2, 2, 1],
    [2, 2, 3, 2, 1, 1],
    [2, 2, 1, 1, 3, 2],
    [2, 2, 1, 2, 3, 1],
    [2, 1, 3, 2, 1, 2],
    [2, 2, 3, 1, 1, 2],
    [3, 1, 2, 1, 3, 1],
    [3, 1, 1, 2, 2, 2],
    [3, 2, 1, 1, 2, 2],
    [3, 2, 1, 2, 2, 1],
    [3, 1, 2, 2, 1, 2],
    [3, 2, 2, 1, 1, 2],
    [3, 2, 2, 2, 1, 1],
    [2, 1, 2, 1, 2, 3],
    [2, 1, 2, 3, 2, 1],
    [2, 3, 2, 1, 2, 1],
    [1, 1, 1, 3, 2, 3],
    [1, 3, 1, 1, 2, 3],
    [1, 3, 1, 3, 2, 1],
    [1, 1, 2, 3, 1, 3],
    [1, 3, 2, 1, 1, 3],
    [1, 3, 2, 3, 1, 1],
    [2, 1, 1, 3, 1, 3],
    [2, 3, 1, 1, 1, 3],
    [2, 3, 1, 3, 1, 1],
    [1, 1, 2, 1, 3, 3],
    [1, 1, 2, 3, 3, 1],
    [1, 3, 2, 1, 3, 1],
    [1, 1, 3, 1, 2, 3],
    [1, 1, 3, 3, 2, 1],
    [1, 3, 3, 1, 2, 1],
    [3, 1, 3, 1, 2, 1],
    [2, 1, 1, 3, 3, 1],
    [2, 3, 1, 1, 3, 1],
    [2, 1, 3, 1, 1, 3],
    [2, 1, 3, 3, 1, 1],
    [2, 1, 3, 1, 3, 1],
    [3, 1, 1, 1, 2, 3],
    [3, 1, 1, 3, 2, 1],
    [3, 3, 1, 1, 2, 1],
    [3, 1, 2, 1, 1, 3],
    [3, 1, 2, 3, 1, 1],
    [3, 3, 2, 1, 1, 1],
    [3, 1, 4, 1, 1, 1],
    [2, 2, 1, 4, 1, 1],
    [4, 3, 1, 1, 1, 1],
    [1, 1, 1, 2, 2, 4],
    [1, 1, 1, 4, 2, 2],
    [1, 2, 1, 1, 2, 4],
    [1, 2, 1, 4, 2, 1],
    [1, 4, 1, 1, 2, 2],
    [1, 4, 1, 2, 2, 1],
    [1, 1, 2, 2, 1, 4],
    [1, 1, 2, 4, 1, 2],
    [1, 2, 2, 1, 1, 4],
    [1, 2, 2, 4, 1, 1],
    [1, 4, 2, 1, 1, 2],
    [1, 4, 2, 2, 1, 1],
    [2, 4, 1, 2, 1, 1],
    [2, 2, 1, 1, 1, 4],
    [4, 1, 3, 1, 1, 1],
    [2, 4, 1, 1, 1, 2],
    [1, 3, 4, 1, 1, 1],
    [1, 1, 1, 2, 4, 2],
    [1, 2, 1, 1, 4, 2],
    [1, 2, 1, 2, 4, 1],
    [1, 1, 4, 2, 1, 2],
    [1, 2, 4, 1, 1, 2],
    [1, 2, 4, 2, 1, 1],
    [4, 1, 1, 2, 1, 2],
    [4, 2, 1, 1, 1, 2],
    [4, 2, 1, 2, 1, 1],
    [2, 1, 2, 1, 4, 1],
    [2, 1, 4, 1, 2, 1],
    [4, 1, 2, 1, 2, 1],
    [1, 1, 1, 1, 4, 3],
    [1, 1, 1, 3, 4, 1],
    [1, 3, 1, 1, 4, 1],
    [1, 1, 4, 1, 1, 3],
    [1, 1, 4, 3, 1, 1],
    [4, 1, 1, 1, 1, 3],
    [4, 1, 1, 3, 1, 1],
    [1, 1, 3, 1, 4, 1],
    [1, 1, 4, 1, 3, 1],
    [3, 1, 1, 1, 4, 1],
    [4, 1, 1, 1, 3, 1],
    [2, 1, 1, 4, 1, 2],
    [2, 1, 1, 2, 1, 4],
    [2, 1, 1, 2, 3, 2],
    [2, 3, 3, 1, 1, 1],
];
const START_A: usize = 103;
const START_B: usize = 104;
const START_C: usize = 105;
const STOP: usize = 106;

/// Space, bar, space, bar widths of the EAN digits on the left, odd parity (L); the even
/// ones (G) are these backwards, and the right digits (R) are bar, space, bar, space.
const EAN_L: [[u8; 4]; 10] = [
    [3, 2, 1, 1],
    [2, 2, 2, 1],
    [2, 1, 2, 2],
    [1, 4, 1, 1],
    [1, 1, 3, 2],
    [1, 2, 3, 1],
    [1, 1, 1, 4],
    [1, 3, 1, 2],
    [1, 2, 1, 3],
    [3, 1, 1, 2],
];
/// Which of the six left digits are even (G), per first digit, bit 5 for the first.
const EAN_FIRST: [u8; 10] = [
    0b000000, 0b001011, 0b001101, 0b001110, 0b010011, 0b011001, 0b011100, 0b010101, 0b010110,
    0b011010,
];

/// Code 39: the characters, and which of their nine elements (bar first) are wide.
const C39_CHARS: &[u8; 44] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%*";
const C39: [u16; 44] = [
    0x034, 0x121, 0x061, 0x160, 0x031, 0x130, 0x070, 0x025, 0x124, 0x064, 0x109, 0x049, 0x148,
    0x019, 0x118, 0x058, 0x00D, 0x10C, 0x04C, 0x01C, 0x103, 0x043, 0x142, 0x013, 0x112, 0x052,
    0x007, 0x106, 0x046, 0x016, 0x181, 0x0C1, 0x1C0, 0x091, 0x190, 0x0D0, 0x085, 0x184, 0x0C4,
    0x0A8, 0x0A2, 0x08A, 0x02A, 0x094,
];

// ── making ──

/// The modules of a barcode, `true` for a bar, without its quiet zones; `None` when the
/// text cannot be put in that kind.
pub fn make(kind: CodeKind, text: &str) -> Option<Vec<bool>> {
    let mut widths: Vec<u8> = Vec::new();
    match kind {
        CodeKind::Code128 => {
            let bytes = text.as_bytes();
            if bytes.iter().any(|&b| !(32..127).contains(&b)) {
                return None;
            }
            let digits = !bytes.is_empty()
                && bytes.len().is_multiple_of(2)
                && bytes.iter().all(u8::is_ascii_digit);
            let mut values = vec![if digits { START_C } else { START_B }];
            if digits {
                values.extend(
                    bytes
                        .chunks(2)
                        .map(|p| ((p[0] - b'0') * 10 + p[1] - b'0') as usize),
                );
            } else {
                values.extend(bytes.iter().map(|&b| (b - 32) as usize));
            }
            let check = values
                .iter()
                .enumerate()
                .map(|(i, &v)| v * i.max(1))
                .sum::<usize>()
                % 103;
            values.push(check);
            values.push(STOP);
            for v in values {
                widths.extend_from_slice(&C128[v]);
            }
            widths.push(2);
        }
        CodeKind::Ean13 | CodeKind::UpcA => {
            let mut digits: Vec<u8> = text.bytes().map(|b| b.wrapping_sub(b'0')).collect();
            if digits.iter().any(|&d| d > 9) {
                return None;
            }
            if kind == CodeKind::UpcA {
                digits.insert(0, 0);
            }
            if digits.len() == 12 {
                digits.push(ean_check(&digits));
            }
            if digits.len() != 13 || ean_check(&digits[..12]) != digits[12] {
                return None;
            }
            widths.extend_from_slice(&[1, 1, 1]);
            let parity = EAN_FIRST[digits[0] as usize];
            for (k, &d) in digits[1..7].iter().enumerate() {
                let mut w = EAN_L[d as usize];
                if parity >> (5 - k) & 1 == 1 {
                    w.reverse();
                }
                widths.extend_from_slice(&w);
            }
            widths.extend_from_slice(&[1, 1, 1, 1, 1]);
            for &d in &digits[7..] {
                widths.extend_from_slice(&EAN_L[d as usize]);
            }
            widths.extend_from_slice(&[1, 1, 1]);
        }
        CodeKind::Code39 => {
            let text = format!("*{}*", text.to_ascii_uppercase());
            for (k, c) in text.bytes().enumerate() {
                let i = C39_CHARS.iter().position(|&x| x == c)?;
                if c == b'*' && k != 0 && k != text.len() - 1 {
                    return None;
                }
                if k > 0 {
                    widths.push(1);
                }
                for e in 0..9 {
                    widths.push(if C39[i] >> (8 - e) & 1 == 1 { 3 } else { 1 });
                }
            }
        }
        CodeKind::Qr | CodeKind::DataMatrix => return None,
    }
    // Widths alternate bar, space, … from the first bar.
    let mut modules = Vec::new();
    for (k, &w) in widths.iter().enumerate() {
        modules.extend(std::iter::repeat_n(k % 2 == 0, w as usize));
    }
    Some(modules)
}

fn ean_check(digits: &[u8]) -> u8 {
    let sum: u32 = digits
        .iter()
        .take(12)
        .enumerate()
        .map(|(i, &d)| d as u32 * if i % 2 == 0 { 1 } else { 3 })
        .sum();
    ((10 - sum % 10) % 10) as u8
}

// ── reading ──

/// How far `runs` are from `pattern` (in modules): the summed error in modules, and the
/// largest one; the runs are scaled so they fill the pattern.
fn fit(runs: &[f64], pattern: &[u8]) -> (f64, f64) {
    let modules: u32 = pattern.iter().map(|&p| p as u32).sum();
    let total: f64 = runs.iter().sum();
    if total <= 0.0 {
        return (f64::MAX, f64::MAX);
    }
    let unit = total / modules as f64;
    let (mut sum, mut most) = (0.0, 0.0f64);
    for (r, &p) in runs.iter().zip(pattern) {
        let e = (r / unit - p as f64).abs();
        sum += e;
        most = most.max(e);
    }
    (sum, most)
}

/// The best of `patterns` for `runs`, if it fits well enough.
fn best<const N: usize>(
    runs: &[f64],
    patterns: impl Iterator<Item = (usize, [u8; N])>,
) -> Option<usize> {
    let mut found: Option<(usize, f64, f64)> = None;
    for (i, p) in patterns {
        let (sum, most) = fit(runs, &p);
        if found.is_none_or(|(_, s, _)| sum < s) {
            found = Some((i, sum, most));
        }
    }
    found
        .filter(|&(_, sum, most)| sum < 0.25 * N as f64 + 0.5 && most < 0.7)
        .map(|(i, ..)| i)
}

/// The text of a barcode of one of `kinds` along a line: `runs` are the widths of its runs,
/// light first (the quiet zone), light and dark after each other.
pub fn read(runs: &[f64], kinds: &[CodeKind]) -> Option<(CodeKind, String)> {
    for &kind in kinds {
        let found = match kind {
            CodeKind::Code128 => code128(runs).map(|t| (kind, t)),
            CodeKind::Ean13 | CodeKind::UpcA => ean13(runs).map(|digits| {
                // A UPC-A is an EAN-13 that starts with 0.
                if digits.starts_with('0') && kinds.contains(&CodeKind::UpcA) {
                    (CodeKind::UpcA, digits[1..].to_string())
                } else {
                    (CodeKind::Ean13, digits)
                }
            }),
            CodeKind::Code39 => code39(runs).map(|t| (kind, t)),
            CodeKind::Qr | CodeKind::DataMatrix => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// True when the light run before `at` is a quiet zone: at least `modules` wide, `unit`
/// pixels each.
fn quiet(runs: &[f64], at: usize, unit: f64, modules: f64) -> bool {
    at >= 1 && runs[at - 1] >= modules * unit
}

fn code128(runs: &[f64]) -> Option<String> {
    let mut start = 1;
    while start + 6 <= runs.len() {
        let group = &runs[start..start + 6];
        let unit = group.iter().sum::<f64>() / 11.0;
        let begin = best(
            group,
            [START_A, START_B, START_C]
                .into_iter()
                .map(|i| (i, C128[i])),
        );
        if let (Some(first), true) = (begin, quiet(runs, start, unit, 4.0)) {
            if let Some(text) = code128_from(runs, start, first) {
                return Some(text);
            }
        }
        start += 2;
    }
    None
}

fn code128_from(runs: &[f64], start: usize, first: usize) -> Option<String> {
    let mut values = vec![first];
    let mut at = start + 6;
    loop {
        let group = runs.get(at..at + 6)?;
        let v = best(group, C128.iter().copied().enumerate())?;
        at += 6;
        if v == STOP {
            break;
        }
        if v >= START_A {
            return None;
        }
        values.push(v);
    }
    if values.len() < 2 {
        return None;
    }
    let check = values.pop()?;
    let sum = values
        .iter()
        .enumerate()
        .map(|(i, &v)| v * i.max(1))
        .sum::<usize>()
        % 103;
    if sum != check {
        return None;
    }
    let mut out = String::new();
    let mut set = match first {
        START_A => 'A',
        START_B => 'B',
        _ => 'C',
    };
    let mut shift = false;
    for (k, &v) in values.iter().enumerate().skip(1) {
        let current = if shift {
            if set == 'A' {
                'B'
            } else {
                'A'
            }
        } else {
            set
        };
        shift = false;
        match (current, v) {
            ('C', 0..=99) => out.push_str(&format!("{v:02}")),
            ('A', 0..=63) | ('B', 0..=95) => out.push((v as u8 + 32) as char),
            ('A', 64..=95) => out.push((v as u8 - 64) as char),
            (_, 102) => {
                // FNC1: a GS1 code when it comes first, a separator after.
                if k > 1 {
                    out.push('\u{1D}');
                }
            }
            ('A' | 'B', 98) => shift = true,
            ('A' | 'B', 99) => set = 'C',
            ('A', 100) | ('C', 100) => set = 'B',
            ('B', 101) | ('C', 101) => set = 'A',
            _ => {}
        }
    }
    Some(out)
}

fn ean13(runs: &[f64]) -> Option<String> {
    let mut s = 1;
    while s + 59 <= runs.len() {
        let unit = (runs[s] + runs[s + 1] + runs[s + 2]) / 3.0;
        let guard = best(&runs[s..s + 3], [(0usize, [1u8, 1, 1])].into_iter()).is_some();
        if guard && quiet(runs, s, unit, 3.0) {
            if let Some(digits) = ean13_from(runs, s + 3) {
                return Some(digits);
            }
        }
        s += 2;
    }
    None
}

fn ean13_from(runs: &[f64], mut at: usize) -> Option<String> {
    let mut digits = Vec::with_capacity(13);
    let mut parity = 0u8;
    for _ in 0..6 {
        let group = runs.get(at..at + 4)?;
        let odd = EAN_L.iter().copied().enumerate();
        let even = EAN_L
            .iter()
            .map(|w| [w[3], w[2], w[1], w[0]])
            .enumerate()
            .map(|(i, w)| (i + 10, w));
        let d = best(group, odd.chain(even))?;
        parity = parity << 1 | (d >= 10) as u8;
        digits.push((d % 10) as u8);
        at += 4;
    }
    best(
        runs.get(at..at + 5)?,
        [(0usize, [1u8, 1, 1, 1, 1])].into_iter(),
    )?;
    at += 5;
    for _ in 0..6 {
        let group = runs.get(at..at + 4)?;
        digits.push(best(group, EAN_L.iter().copied().enumerate())? as u8);
        at += 4;
    }
    best(runs.get(at..at + 3)?, [(0usize, [1u8, 1, 1])].into_iter())?;
    let first = EAN_FIRST.iter().position(|&p| p == parity)? as u8;
    digits.insert(0, first);
    (ean_check(&digits) == digits[12]).then(|| digits.iter().map(|d| (b'0' + d) as char).collect())
}

/// The Code 39 character of nine runs: the three widest are wide.
fn c39_char(group: &[f64]) -> Option<u8> {
    let mut sorted: Vec<f64> = group.to_vec();
    sorted.sort_by(f64::total_cmp);
    let (narrow, wide) = (sorted[5], sorted[6]);
    if wide < 1.5 * narrow {
        return None;
    }
    let cut = (narrow + wide) / 2.0;
    let bits = group
        .iter()
        .fold(0u16, |acc, &w| acc << 1 | (w > cut) as u16);
    C39.iter().position(|&p| p == bits).map(|i| C39_CHARS[i])
}

fn code39(runs: &[f64]) -> Option<String> {
    let mut s = 1;
    while s + 9 <= runs.len() {
        let group = &runs[s..s + 9];
        let unit = group.iter().sum::<f64>() / 15.0;
        if c39_char(group) == Some(b'*') && quiet(runs, s, unit, 4.0) {
            let mut at = s + 10;
            let mut text = String::new();
            while let Some(group) = runs.get(at..at + 9) {
                match c39_char(group)? {
                    b'*' => return (!text.is_empty()).then_some(text),
                    c => text.push(c as char),
                }
                at += 10;
            }
        }
        s += 2;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The runs a line across `modules` sees, `unit` pixels per module, light first.
    fn runs_of(modules: &[bool], unit: f64) -> Vec<f64> {
        let mut runs = vec![12.0 * unit];
        let mut last = false;
        for &m in modules {
            if m == last {
                *runs.last_mut().unwrap() += unit;
            } else {
                runs.push(unit);
                last = m;
            }
        }
        if last {
            runs.push(12.0 * unit);
        } else {
            *runs.last_mut().unwrap() += 12.0 * unit;
        }
        runs
    }

    #[test]
    fn the_tables_hold_together() {
        for (i, p) in C128.iter().enumerate() {
            let sum: u8 = p.iter().sum();
            let bars = p[0] + p[2] + p[4];
            assert_eq!(sum, 11, "Code 128 symbol {i}");
            if i != STOP {
                assert_eq!(
                    bars % 2,
                    0,
                    "Code 128 symbol {i} has an even number of bar modules"
                );
            }
            assert!(!C128[..i].contains(p), "Code 128 symbol {i} is unique");
        }
        for (i, p) in C39.iter().enumerate() {
            assert_eq!(p.count_ones(), 3, "Code 39 {}", C39_CHARS[i] as char);
            assert!(!C39[..i].contains(p));
        }
        assert_eq!(
            EAN_L
                .iter()
                .map(|w| w.iter().sum::<u8>())
                .collect::<Vec<_>>(),
            vec![7; 10]
        );
    }

    #[test]
    fn made_codes_read_back_both_ways() {
        let all = [
            CodeKind::Code128,
            CodeKind::Ean13,
            CodeKind::UpcA,
            CodeKind::Code39,
        ];
        for (kind, text, want) in [
            (CodeKind::Code128, "DX0815", "DX0815"),
            (CodeKind::Code128, "20261208", "20261208"),
            (CodeKind::Code128, "a b/c-9", "a b/c-9"),
            (CodeKind::Ean13, "400638133393", "4006381333931"),
            (CodeKind::Ean13, "9780201379624", "9780201379624"),
            (CodeKind::UpcA, "03600029145", "036000291452"),
            (CodeKind::Code39, "DX42", "DX42"),
            (CodeKind::Code39, "A-1 $/+%.", "A-1 $/+%."),
        ] {
            let modules = make(kind, text).unwrap_or_else(|| panic!("{kind:?} {text}"));
            for unit in [1.6, 2.3, 4.0] {
                let mut runs = runs_of(&modules, unit);
                assert_eq!(
                    read(&runs, &all),
                    Some((kind, want.to_string())),
                    "{kind:?} {text} at {unit}"
                );
                runs.reverse();
                let reversed: Vec<f64> = runs;
                let back = read(&reversed, &all).map(|(_, t)| t);
                // Read backwards, the start pattern is not there: only the right order reads.
                assert!(back.is_none() || back.as_deref() == Some(want));
            }
        }
        // A wrong check digit is refused.
        assert_eq!(make(CodeKind::Ean13, "4006381333932"), None);
    }

    #[test]
    fn uneven_printing_still_reads() {
        // Bars printed a quarter of a module too fat, with some noise.
        let modules = make(CodeKind::Code128, "PART-7").unwrap();
        let mut runs = runs_of(&modules, 2.0);
        for (k, r) in runs.iter_mut().enumerate().skip(1) {
            let fat = if k % 2 == 1 { 0.5 } else { -0.5 };
            *r += fat + 0.2 * ((k * 7 % 5) as f64 - 2.0) / 2.0;
        }
        assert_eq!(
            read(&runs, &[CodeKind::Code128]),
            Some((CodeKind::Code128, "PART-7".into()))
        );
    }
}
