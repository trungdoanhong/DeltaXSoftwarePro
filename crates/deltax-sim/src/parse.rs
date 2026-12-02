//! G-code word parsing and number formatting shared by the device models.

/// One `<letter><number>` word.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Word {
    pub letter: char,
    pub value: f64,
}

/// A robot G/M line: the command word and its parameters in order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GLine {
    /// `'G'` or `'M'`.
    pub letter: char,
    pub code: u32,
    pub words: Vec<Word>,
}

impl GLine {
    /// First value given for `letter`.
    pub fn get(&self, letter: char) -> Option<f64> {
        self.words
            .iter()
            .find(|w| w.letter == letter)
            .map(|w| w.value)
    }

    pub fn has(&self, letter: char) -> bool {
        self.words.iter().any(|w| w.letter == letter)
    }

    /// Every value given for `letter`, in order (`M07 I0 I3`).
    pub fn all(&self, letter: char) -> Vec<f64> {
        self.words
            .iter()
            .filter(|w| w.letter == letter)
            .map(|w| w.value)
            .collect()
    }

    /// True when every parameter letter is one of `allowed`.
    pub fn only(&self, allowed: &str) -> bool {
        self.words.iter().all(|w| allowed.contains(w.letter))
    }

    /// True when no parameter letter other than those in `repeatable` appears twice.
    pub fn no_duplicates_except(&self, repeatable: &str) -> bool {
        let mut seen = [false; 26];
        for w in &self.words {
            if repeatable.contains(w.letter) {
                continue;
            }
            let i = (w.letter as u8 - b'A') as usize;
            if seen[i] {
                return false;
            }
            seen[i] = true;
        }
        true
    }
}

/// Parse a robot G/M line. Words are separated by whitespace, every word is an upper-case
/// letter directly followed by a finite number, and the first word is the only `G`/`M` word,
/// with a non-negative integer code.
// ASSUMPTION: `;` comments are not accepted on the wire (the firmware review says comments
// are not supported; the site only shows them in listings), so a comment makes the line
// malformed.
pub(crate) fn parse_gline(line: &str) -> Option<GLine> {
    let mut tokens = line.split_whitespace();
    let (letter, value) = parse_word(tokens.next()?)?;
    if (letter != 'G' && letter != 'M') || value < 0.0 || value.fract() != 0.0 || value > 1e6 {
        return None;
    }
    let mut words = Vec::new();
    for token in tokens {
        let (l, v) = parse_word(token)?;
        if l == 'G' || l == 'M' {
            return None;
        }
        words.push(Word {
            letter: l,
            value: v,
        });
    }
    Some(GLine {
        letter,
        code: value as u32,
        words,
    })
}

fn parse_word(token: &str) -> Option<(char, f64)> {
    let mut chars = token.chars();
    let letter = chars.next()?;
    if !letter.is_ascii_uppercase() {
        return None;
    }
    let number = chars.as_str();
    // Only plain decimal numbers: no exponents, no `inf`/`nan`.
    if number.is_empty()
        || !number
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
    {
        return None;
    }
    let value: f64 = number.parse().ok()?;
    value.is_finite().then_some((letter, value))
}

/// True when `v` is a whole number in `lo..=hi`.
pub(crate) fn int_in(v: f64, lo: f64, hi: f64) -> bool {
    v.fract() == 0.0 && v >= lo && v <= hi
}

/// Fixed decimals without a negative zero (`-0.00` is printed as `0.00`).
pub(crate) fn fixed(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == '.') {
        s[1..].to_string()
    } else {
        s
    }
}

/// Two decimals: `31.00`.
pub(crate) fn fmt2(v: f64) -> String {
    fixed(v, 2)
}

/// Up to two decimals, trailing zeros removed: `30.4`, `90`, `-800`.
pub(crate) fn fmt_short(v: f64) -> String {
    let s = fixed(v, 2);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_words_and_leading_zeros() {
        let g = parse_gline("G01 X10 Y-2.5 Z-360 F100").unwrap();
        assert_eq!((g.letter, g.code), ('G', 1));
        assert_eq!(g.get('Y'), Some(-2.5));
        assert!(g.has('F') && !g.has('A'));
        let m = parse_gline("M07 I0 I3").unwrap();
        assert_eq!(m.all('I'), vec![0.0, 3.0]);
        assert!(m.no_duplicates_except("I"));
        assert!(!parse_gline("G1 X1 X2").unwrap().no_duplicates_except(""));
    }

    #[test]
    fn rejects_malformed_lines() {
        for bad in [
            "",
            "X10",
            "G",
            "G1 x10",
            "G1 X",
            "G1 X1e3",
            "G1 Xnan",
            "G1.5",
            "G1 G2",
            "g28",
            "G-1",
            "G1 X1 ; comment",
            "G1 X1 ;comment",
        ] {
            assert!(parse_gline(bad).is_none(), "{bad:?} should not parse");
        }
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(fmt2(31.0), "31.00");
        assert_eq!(fmt2(-0.001), "0.00");
        assert_eq!(fmt2(-360.456), "-360.46");
        assert_eq!(fmt_short(30.4), "30.4");
        assert_eq!(fmt_short(90.0), "90");
        assert_eq!(fmt_short(-800.0), "-800");
        assert_eq!(fmt_short(-0.0001), "0");
        assert_eq!(fixed(1234.5, 3), "1234.500");
    }
}
