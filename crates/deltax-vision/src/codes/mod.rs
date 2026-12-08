//! Printed codes: QR codes, Data Matrix and barcodes, found on a picture turned any way and
//! read with their text. Written here, in pure Rust: the error correction (`rs`), each kind
//! from its grid of modules or its runs (`qr`, `dm`, `linear`), and where codes are on a
//! picture (`locate`). The practice scene prints codes made by the same modules.

pub mod dm;
pub mod linear;
mod locate;
pub mod qr;
pub mod rs;

use crate::shape::Gray;
use deltax_contract::CodeKind;

/// A grid of modules, row 0 at the top, `true` for dark: square for a QR code, square or
/// oblong for a Data Matrix.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub rows: usize,
    pub cols: usize,
    pub dark: Vec<bool>,
}

impl Grid {
    /// A square grid, `n` modules across.
    pub fn new(n: usize) -> Self {
        Self::oblong(n, n)
    }

    pub fn oblong(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            dark: vec![false; rows * cols],
        }
    }

    /// Modules across a square grid; `None` for an oblong one.
    pub fn side(&self) -> Option<usize> {
        (self.rows == self.cols).then_some(self.cols)
    }

    #[inline]
    pub fn at(&self, r: usize, c: usize) -> bool {
        self.dark[r * self.cols + c]
    }

    #[inline]
    pub fn set(&mut self, r: usize, c: usize, dark: bool) {
        self.dark[r * self.cols + c] = dark;
    }
}

/// A code read on a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub kind: CodeKind,
    pub text: String,
    /// Pixels of the picture: the code's top left, top right, bottom right and bottom left
    /// corners as read (a barcode reads from left to right).
    pub corners: [[f64; 2]; 4],
}

impl Code {
    pub fn centre(&self) -> [f64; 2] {
        let c = &self.corners;
        [
            (c[0][0] + c[1][0] + c[2][0] + c[3][0]) / 4.0,
            (c[0][1] + c[1][1] + c[2][1] + c[3][1]) / 4.0,
        ]
    }

    /// The way it reads (its top left to its top right), degrees counter-clockwise on
    /// screen, in (−180, 180].
    pub fn angle(&self) -> f64 {
        let [a, b] = [self.corners[0], self.corners[1]];
        let deg = (-(b[1] - a[1])).atan2(b[0] - a[0]).to_degrees();
        if deg <= -180.0 {
            deg + 360.0
        } else {
            deg
        }
    }

    /// Length of its reading side and of the other side, pixels.
    pub fn size(&self) -> (f64, f64) {
        let d = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
        (
            d(self.corners[0], self.corners[1]),
            d(self.corners[0], self.corners[3]),
        )
    }
}

/// The codes of `kinds` on `picture`, each once.
pub fn read(picture: &Gray, kinds: &[CodeKind]) -> Vec<Code> {
    if kinds.is_empty() {
        return Vec::new();
    }
    locate::read(picture, kinds)
}
