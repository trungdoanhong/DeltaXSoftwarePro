//! Reed–Solomon codes over GF(256): what QR codes and Data Matrix use to survive damage.
//! QR uses the field of x⁸+x⁴+x³+x²+1 with roots from α⁰, Data Matrix x⁸+x⁵+x³+x²+1 with
//! roots from α¹.

/// GF(256) built on one primitive polynomial.
pub struct Field {
    exp: [u8; 512],
    log: [u8; 256],
    /// The power of α of the generator's first root.
    first_root: usize,
}

/// The field of QR codes.
pub fn qr() -> &'static Field {
    static F: std::sync::OnceLock<Field> = std::sync::OnceLock::new();
    F.get_or_init(|| Field::new(0x11D, 0))
}

/// The field of Data Matrix.
pub fn data_matrix() -> &'static Field {
    static F: std::sync::OnceLock<Field> = std::sync::OnceLock::new();
    F.get_or_init(|| Field::new(0x12D, 1))
}

impl Field {
    fn new(poly: u32, first_root: usize) -> Self {
        let (mut exp, mut log) = ([0u8; 512], [0u8; 256]);
        let mut x = 1u32;
        for (i, slot) in exp.iter_mut().take(255).enumerate() {
            *slot = x as u8;
            log[x as usize] = i as u8;
            x <<= 1;
            if x & 0x100 != 0 {
                x ^= poly;
            }
        }
        for i in 255..512 {
            exp[i] = exp[i - 255];
        }
        Self {
            exp,
            log,
            first_root,
        }
    }

    #[inline]
    fn mul(&self, a: u8, b: u8) -> u8 {
        if a == 0 || b == 0 {
            0
        } else {
            self.exp[self.log[a as usize] as usize + self.log[b as usize] as usize]
        }
    }

    #[inline]
    fn div(&self, a: u8, b: u8) -> u8 {
        debug_assert!(b != 0);
        if a == 0 {
            0
        } else {
            self.exp[(self.log[a as usize] as usize + 255 - self.log[b as usize] as usize) % 255]
        }
    }

    /// α to the power `n` (any sign).
    #[inline]
    fn pow(&self, n: isize) -> u8 {
        self.exp[n.rem_euclid(255) as usize]
    }

    /// The generator of `n` check codewords, highest power first (monic).
    fn generator(&self, n: usize) -> Vec<u8> {
        let mut g = vec![1u8];
        for i in 0..n {
            let a = self.pow((self.first_root + i) as isize);
            let mut next = g.clone();
            next.push(0);
            for j in 1..next.len() {
                next[j] ^= self.mul(g[j - 1], a);
            }
            g = next;
        }
        g
    }

    /// The `n` check codewords of `data`.
    pub fn encode(&self, data: &[u8], n: usize) -> Vec<u8> {
        let g = self.generator(n);
        let mut ecc = vec![0u8; n];
        for &d in data {
            let factor = d ^ ecc[0];
            ecc.rotate_left(1);
            ecc[n - 1] = 0;
            for j in 0..n {
                ecc[j] ^= self.mul(g[j + 1], factor);
            }
        }
        ecc
    }

    /// Corrects `block` (data then `n` check codewords) in place. The number of codewords
    /// changed, or `None` when there are more errors than the code can mend.
    pub fn correct(&self, block: &mut [u8], n: usize) -> Option<usize> {
        let len = block.len();
        if n == 0 || len > 255 || n >= len {
            return (n == 0).then_some(0);
        }
        // Syndromes: the block, read as a polynomial, at each root.
        let syndromes: Vec<u8> = (0..n)
            .map(|j| {
                let x = self.pow((self.first_root + j) as isize);
                block.iter().fold(0u8, |acc, &c| self.mul(acc, x) ^ c)
            })
            .collect();
        if syndromes.iter().all(|&s| s == 0) {
            return Some(0);
        }
        // Berlekamp–Massey: the error locator, lowest power first.
        let (mut c, mut b) = (vec![1u8], vec![1u8]);
        let (mut l, mut m, mut bb) = (0usize, 1usize, 1u8);
        for k in 0..n {
            let mut d = syndromes[k];
            for i in 1..=l.min(c.len() - 1) {
                d ^= self.mul(c[i], syndromes[k - i]);
            }
            if d == 0 {
                m += 1;
                continue;
            }
            let coef = self.div(d, bb);
            let t = c.clone();
            if c.len() < b.len() + m {
                c.resize(b.len() + m, 0);
            }
            for (i, &bi) in b.iter().enumerate() {
                c[i + m] ^= self.mul(coef, bi);
            }
            if 2 * l <= k {
                l = k + 1 - l;
                b = t;
                bb = d;
                m = 1;
            } else {
                m += 1;
            }
        }
        c.truncate(l + 1);
        if l == 0 || 2 * l > n {
            return None;
        }
        // Chien search: where the locator has its roots.
        let eval = |p: &[u8], x: u8| p.iter().rev().fold(0u8, |acc, &a| self.mul(acc, x) ^ a);
        let mut places = Vec::new();
        for i in 0..len {
            if eval(&c, self.pow(-(i as isize))) == 0 {
                places.push(i);
            }
        }
        if places.len() != l {
            return None;
        }
        // Forney: the size of each error.
        let mut omega = vec![0u8; n];
        for (i, &s) in syndromes.iter().enumerate() {
            for (j, &cj) in c.iter().enumerate() {
                if i + j < n {
                    omega[i + j] ^= self.mul(s, cj);
                }
            }
        }
        let derivative: Vec<u8> = c
            .iter()
            .enumerate()
            .skip(1)
            .map(|(i, &a)| if i % 2 == 1 { a } else { 0 })
            .collect();
        for &i in &places {
            let x_inv = self.pow(-(i as isize));
            let denominator = eval(&derivative, x_inv);
            if denominator == 0 {
                return None;
            }
            // X^(1 − first root), X = α^i.
            let scale = self.pow((1 - self.first_root as isize) * i as isize);
            let e = self.mul(self.div(eval(&omega, x_inv), denominator), scale);
            block[len - 1 - i] ^= e;
        }
        Some(places.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(field: &Field, data: &[u8], n: usize, errors: &[usize]) -> Option<Vec<u8>> {
        let mut block = data.to_vec();
        block.extend(field.encode(data, n));
        for (k, &at) in errors.iter().enumerate() {
            block[at] ^= 0x5A ^ (k as u8 * 37);
        }
        field.correct(&mut block, n)?;
        Some(block[..data.len()].to_vec())
    }

    #[test]
    fn mends_up_to_half_its_check_codewords() {
        let data: Vec<u8> = (0..20u8)
            .map(|i| i.wrapping_mul(29).wrapping_add(7))
            .collect();
        for field in [qr(), data_matrix()] {
            assert_eq!(roundtrip(field, &data, 10, &[]).as_deref(), Some(&data[..]));
            assert_eq!(
                roundtrip(field, &data, 10, &[0, 7, 13, 22, 29]).as_deref(),
                Some(&data[..])
            );
            // Six errors are one too many for ten check codewords.
            let six = roundtrip(field, &data, 10, &[0, 3, 7, 13, 22, 29]);
            assert_ne!(six.as_deref(), Some(&data[..]));
        }
    }

    #[test]
    fn a_known_qr_block_has_its_check_codewords() {
        // "HELLO WORLD" as a 1-M QR code: the 16 data codewords and their 10 check codewords.
        let data = [
            0x20, 0x5B, 0x0B, 0x78, 0xD1, 0x72, 0xDC, 0x4D, 0x43, 0x40, 0xEC, 0x11, 0xEC, 0x11,
            0xEC, 0x11,
        ];
        let ecc = qr().encode(&data, 10);
        assert_eq!(
            ecc,
            [0xC4, 0x23, 0x27, 0x77, 0xEB, 0xD7, 0xE7, 0xE2, 0x5D, 0x17]
        );
    }
}
