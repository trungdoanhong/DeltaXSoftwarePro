//! The practice camera: a picture of a table with parts on it, drawn from positions known
//! in robot millimetres. It lets a user learn Vision — and lets tests measure it — without
//! a camera: what the app finds can be compared with where the parts really are.
//!
//! The camera looks straight down, a little turned and off-centre like a real one. When a
//! simulated robot is connected its tool shows as a yellow ring, so calibration works the
//! way it does on a real cell: jog the robot, click its tool on the picture.

use crate::frame::Frame;
use deltax_contract::{Calibration, CalibrationPoint};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Diameter, mm.
    Disc(f64),
    /// Long side and short side, mm.
    Bar(f64, f64),
    /// An L: long arm, short arm and the width of both, mm. Its box is centred on the item:
    /// the long arm lies along the item's direction on its right-hand side, the short arm
    /// stands at its back end. Front and back differ: a part to place facing one way.
    Bracket(f64, f64, f64),
    /// A plate, long side and short side, mm, with a round hole of the given diameter
    /// halfway from its centre to its front end.
    Tab(f64, f64, f64),
    /// A plate to check, good or with something wrong.
    Plate(Plate),
    /// A white label with a printed code: number `n` of [`printed_codes`].
    Label(u8),
    /// A clear disc on a backlight, diameter mm: a dark rim, the light passing through
    /// inside (its colour).
    Clear(f64),
    /// A white label with a lot line and a date line printed on it: number `n` of
    /// [`printed_texts`].
    Printed(u8),
    /// A brass disc, [`LOOK_DISC`] mm across, with a darker mark pressed into it: kinds that
    /// look alike.
    Look(Look),
    /// A part read from a 3D file: number `n` of [`crate::model`], drawn from above.
    Model(u32),
}

/// The marks of the look-alike practice discs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// No mark.
    Blank,
    /// A round dimple in the middle.
    Dimple,
    /// A groove round the middle.
    Ring,
    /// A small dot off the middle.
    Dot,
    /// A slot across the middle.
    Slot,
    /// Two dots: a kind nobody taught.
    Twin,
}

impl Look {
    /// The kinds taught in the practice, in order.
    pub const TAUGHT: [Look; 5] = [Look::Blank, Look::Dimple, Look::Ring, Look::Dot, Look::Slot];

    pub fn name(self) -> &'static str {
        match self {
            Look::Blank => "Blank",
            Look::Dimple => "Dimple",
            Look::Ring => "Ring",
            Look::Dot => "Dot",
            Look::Slot => "Slot",
            Look::Twin => "Twin",
        }
    }

    /// Whether the mark covers the point (`along`, `across`) mm from the middle.
    fn marked(self, along: f64, across: f64) -> bool {
        let r = along.hypot(across);
        match self {
            Look::Blank => false,
            Look::Dimple => r <= 3.2,
            Look::Ring => (6.0..=7.8).contains(&r),
            Look::Dot => (along - 6.0).hypot(across) <= 2.0,
            Look::Slot => along.abs() <= 6.5 && across.abs() <= 1.0,
            Look::Twin => (along - 6.0).hypot(across) <= 2.0 || (along + 6.0).hypot(across) <= 2.0,
        }
    }
}

/// Diameter of the look-alike practice discs, mm.
pub const LOOK_DISC: f64 = 24.0;
/// The look-alike discs: brass.
pub(crate) const BRASS: [u8; 3] = [198, 160, 82];

/// A practice label with two lines printed in 5 × 7 dots, as an inkjet coder prints them.
pub struct PrintedText {
    /// The lot line and the date line; an empty line is not printed (a misprint).
    pub lines: [&'static str; 2],
    /// Pitch of the dots, mm.
    pub dot: f64,
    /// A light scratch across the date line: where along it it starts, and how long it
    /// is, mm.
    pub scratch: Option<(f64, f64)>,
}

/// Margin round the text of a printed label, mm.
const TEXT_MARGIN: f64 = 3.0;

/// The dots of every line of the practice labels, made once: a label is painted point by
/// point, and making a line's dots for each point made the text practice take seconds to
/// build (and the app as long to start).
fn printed_dots(text: &'static str) -> &'static (usize, Vec<bool>) {
    static DOTS: std::sync::OnceLock<std::collections::HashMap<&'static str, (usize, Vec<bool>)>> =
        std::sync::OnceLock::new();
    let dots = DOTS.get_or_init(|| {
        printed_texts()
            .iter()
            .flat_map(|label| label.lines)
            .map(|line| (line, crate::print::line(line)))
            .collect()
    });
    &dots[text]
}

impl PrintedText {
    /// The longest line, in dots.
    fn cols(&self) -> usize {
        self.lines
            .iter()
            .map(|l| printed_dots(l).0)
            .max()
            .unwrap_or(0)
    }

    /// Length and width of the label, mm.
    pub fn label(&self) -> (f64, f64) {
        let rows = 2 * crate::print::ROWS + 3;
        (
            self.cols() as f64 * self.dot + 2.0 * TEXT_MARGIN,
            rows as f64 * self.dot + 2.0 * TEXT_MARGIN,
        )
    }

    /// The middle of line `n` from the middle of the label, mm (along, across; across is
    /// up).
    pub fn line_centre(&self, n: usize) -> (f64, f64) {
        let (cols, _) = *printed_dots(self.lines[n]);
        let width = self.cols() as f64 * self.dot;
        let along = -width / 2.0 + cols as f64 * self.dot / 2.0;
        let rows = (2 * crate::print::ROWS + 3) as f64 * self.dot;
        let top =
            rows / 2.0 - (n as f64 * 10.0 * self.dot) - crate::print::ROWS as f64 * self.dot / 2.0;
        (along, top)
    }

    /// Ink at (`along`, `across`) mm from the middle of the label (across is up).
    fn dark_at(&self, along: f64, across: f64) -> bool {
        let width = self.cols() as f64 * self.dot;
        let rows = (2 * crate::print::ROWS + 3) as f64 * self.dot;
        let (x, y) = (along + width / 2.0, rows / 2.0 - across);
        if x < 0.0 || y < 0.0 {
            return false;
        }
        let (col, row) = ((x / self.dot) as usize, (y / self.dot) as usize);
        // Where in its dot's cell the point is.
        let (fx, fy) = (
            x / self.dot - col as f64 - 0.5,
            y / self.dot - row as f64 - 0.5,
        );
        let (n, row) = match row {
            r if r < crate::print::ROWS => (0, r),
            r if (10..10 + crate::print::ROWS).contains(&r) => (1, r - 10),
            _ => return false,
        };
        if n == 1 {
            if let Some((from, length)) = self.scratch {
                let a = along - (-width / 2.0);
                let mid = rows / 2.0 - 13.5 * self.dot;
                if a >= from && a <= from + length && (across - mid - 0.15 * (a - from)).abs() < 1.1
                {
                    return false;
                }
            }
        }
        let (cols, dark) = printed_dots(self.lines[n]);
        let cols = *cols;
        if col >= cols || !dark[row * cols + col] {
            return false;
        }
        // A round dot in its cell, nearly touching the next.
        fx.hypot(fy) < 0.48
    }
}

/// The labels of the text practice: two batches, a later one, a date scratched away and a
/// date not printed.
pub fn printed_texts() -> &'static [PrintedText] {
    const DOT: f64 = 0.75;
    static TEXTS: [PrintedText; 6] = [
        PrintedText {
            lines: ["LOT 4471-B", "EXP 2027-03-18"],
            dot: DOT,
            scratch: None,
        },
        PrintedText {
            lines: ["LOT 4471-B", "EXP 2027-03-18"],
            dot: DOT,
            scratch: None,
        },
        PrintedText {
            lines: ["LOT 4472-A", "EXP 2027-04-02"],
            dot: DOT,
            scratch: None,
        },
        PrintedText {
            lines: ["LOT 4472-A", "EXP 2027-04-02"],
            dot: DOT,
            scratch: Some((14.0, 12.0)),
        },
        PrintedText {
            lines: ["LOT 5509-C", "EXP 2026-11-30"],
            dot: DOT,
            scratch: None,
        },
        PrintedText {
            lines: ["LOT 5509-C", ""],
            dot: DOT,
            scratch: None,
        },
    ];
    &TEXTS
}

/// A code printed on a practice label.
pub struct PrintedCode {
    pub kind: deltax_contract::CodeKind,
    pub text: &'static str,
    /// Modules across (along the label) and down (1 for a barcode).
    pub cols: usize,
    pub rows: usize,
    /// Row by row from the top, `true` for dark.
    pub dark: Vec<bool>,
    /// Side of one module, mm.
    pub module: f64,
    /// Height of the bars of a barcode, mm.
    pub bars: f64,
    /// Damage: a dark blot (`true`) or a light scratch along the label, at (`along`,
    /// `across`) mm from the middle, `size` mm (the blot's radius, the scratch's length).
    pub damage: Option<(f64, f64, f64, bool)>,
}

impl PrintedCode {
    /// The light margin round the code, mm: four modules for QR and Data Matrix, eight for
    /// a barcode at its ends (2 mm above and below).
    fn margin(&self) -> (f64, f64) {
        if self.rows == 1 {
            (8.0 * self.module, 2.0)
        } else {
            (4.0 * self.module, 4.0 * self.module)
        }
    }

    /// Length and width of the label, mm.
    pub fn label(&self) -> (f64, f64) {
        let (ma, mb) = self.margin();
        let height = if self.rows == 1 {
            self.bars
        } else {
            self.rows as f64 * self.module
        };
        (self.cols as f64 * self.module + 2.0 * ma, height + 2.0 * mb)
    }

    /// Dark or light at (`along`, `across`) mm from the middle of the label (across is up).
    fn dark_at(&self, along: f64, across: f64) -> bool {
        if let Some((a, b, size, dark)) = self.damage {
            if dark && (along - a).hypot(across - b) <= size {
                return true;
            }
            if !dark && (along - a).abs() <= size / 2.0 && (across - b).abs() <= 0.3 {
                return false;
            }
        }
        let width = self.cols as f64 * self.module;
        let height = if self.rows == 1 {
            self.bars
        } else {
            self.rows as f64 * self.module
        };
        let (x, y) = (along + width / 2.0, height / 2.0 - across);
        if x < 0.0 || y < 0.0 || x >= width || y >= height {
            return false;
        }
        let col = (x / self.module) as usize;
        let row = if self.rows == 1 {
            0
        } else {
            (y / self.module) as usize
        };
        self.dark[row.min(self.rows - 1) * self.cols + col.min(self.cols - 1)]
    }
}

/// The codes of the practice labels, made once.
pub fn printed_codes() -> &'static [PrintedCode] {
    use crate::codes::{dm, linear, qr};
    use deltax_contract::CodeKind;
    static CODES: std::sync::OnceLock<Vec<PrintedCode>> = std::sync::OnceLock::new();
    CODES.get_or_init(|| {
        let square = |kind, text: &'static str, module, damage| {
            let grid = match kind {
                CodeKind::Qr => qr::make(text, qr::Level::M),
                _ => dm::make(text),
            }
            .expect("a practice code fits");
            PrintedCode {
                kind,
                text,
                cols: grid.cols,
                rows: grid.rows,
                dark: grid.dark,
                module,
                bars: 0.0,
                damage,
            }
        };
        let bars = |kind, text: &'static str, module, bars| {
            let dark = linear::make(kind, text).expect("a practice barcode fits");
            PrintedCode {
                kind,
                text,
                cols: dark.len(),
                rows: 1,
                dark,
                module,
                bars,
                damage: None,
            }
        };
        vec![
            square(CodeKind::Qr, "DX-2026-0001", 0.8, None),
            square(CodeKind::Qr, "https://deltaxrobot.com/p/A17", 0.6, None),
            square(CodeKind::DataMatrix, "LOT 4471-B", 0.75, None),
            bars(CodeKind::Code128, "DX0815", 0.45, 12.0),
            square(
                CodeKind::Qr,
                "BOX 17 / 240 PCS",
                0.75,
                Some((1.5, -1.0, 1.4, true)),
            ),
            square(
                CodeKind::DataMatrix,
                "SN 000123456",
                0.7,
                Some((0.0, 1.2, 6.0, false)),
            ),
            bars(CodeKind::Ean13, "4006381333931", 0.4, 14.0),
            bars(CodeKind::Code39, "DX42", 0.45, 10.0),
            bars(CodeKind::UpcA, "036000291452", 0.4, 14.0),
        ]
    })
}

/// A plate of the checking practice: a hole `HOLE_AT` mm in front of its centre, a dark
/// printed mark as far behind it, one back corner cut off; a bad one misses something or
/// has a scratch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate {
    /// Long side and short side, mm.
    pub length: f64,
    pub width: f64,
    /// Diameter of the hole, mm; 0: none.
    pub hole: f64,
    /// The printed mark is there.
    pub mark: bool,
    /// A scratch runs across it.
    pub scratch: bool,
}

impl Plate {
    /// A good plate: 40 × 24 mm, an 8 mm hole, its mark.
    pub const GOOD: Plate = Plate {
        length: 40.0,
        width: 24.0,
        hole: 8.0,
        mark: true,
        scratch: false,
    };
    /// Side of the square printed mark, mm.
    pub const MARK: f64 = 7.0;
    /// How far the hole is in front of the centre, and the mark behind it, mm.
    pub const HOLE_AT: f64 = 10.0;
    /// How much of the back left corner is cut off, mm along each side.
    pub const CORNER: f64 = 6.0;
}

impl Shape {
    /// How far inside the shape a point is, mm from its nearest edge (`along` the item's
    /// direction and `across` it, from its centre); `None` outside.
    pub fn depth(&self, along: f64, across: f64) -> Option<f64> {
        let rect = |a: f64, b: f64, a0: f64, a1: f64, b0: f64, b1: f64| {
            let d = (a - a0).min(a1 - a).min(b - b0).min(b1 - b);
            (d >= 0.0).then_some(d)
        };
        match *self {
            Shape::Disc(d) | Shape::Clear(d) => {
                let left = d / 2.0 - along.hypot(across);
                (left >= 0.0).then_some(left)
            }
            Shape::Look(_) => {
                let left = LOOK_DISC / 2.0 - along.hypot(across);
                (left >= 0.0).then_some(left)
            }
            Shape::Model(n) => crate::model::get(n)?.depth(along, across),
            Shape::Bar(l, w) => rect(along, across, -l / 2.0, l / 2.0, -w / 2.0, w / 2.0),
            Shape::Bracket(long, short, arm) => {
                let (a0, b0) = (-long / 2.0, -short / 2.0);
                let lying = rect(along, across, a0, long / 2.0, b0, b0 + arm);
                let standing = rect(along, across, a0, a0 + arm, b0, short / 2.0);
                match (lying, standing) {
                    (Some(x), Some(y)) => Some(x.max(y)),
                    (x, y) => x.or(y),
                }
            }
            Shape::Tab(l, w, hole) => {
                let plate = rect(along, across, -l / 2.0, l / 2.0, -w / 2.0, w / 2.0)?;
                let rim = (along - l / 4.0).hypot(across) - hole / 2.0;
                (rim >= 0.0).then_some(plate.min(rim))
            }
            Shape::Label(n) => {
                let (l, w) = printed_codes()[n as usize].label();
                rect(along, across, -l / 2.0, l / 2.0, -w / 2.0, w / 2.0)
            }
            Shape::Printed(n) => {
                let (l, w) = printed_texts()[n as usize].label();
                rect(along, across, -l / 2.0, l / 2.0, -w / 2.0, w / 2.0)
            }
            Shape::Plate(p) => {
                let (l, w) = (p.length, p.width);
                let mut plate = rect(along, across, -l / 2.0, l / 2.0, -w / 2.0, w / 2.0)?;
                // The cut corner: what is left of the line from 6 mm along the back side to
                // 6 mm along the left side.
                let cut = ((along + l / 2.0) + (w / 2.0 - across) - Plate::CORNER)
                    / std::f64::consts::SQRT_2;
                if cut < 0.0 {
                    return None;
                }
                plate = plate.min(cut);
                if p.hole <= 0.0 {
                    return Some(plate);
                }
                let rim = (along - Plate::HOLE_AT).hypot(across) - p.hole / 2.0;
                (rim >= 0.0).then_some(plate.min(rim))
            }
        }
    }

    /// What colour the shape shows at a point (`along` its direction and `across` it, mm
    /// from its centre), drawn in `color`; `None` outside it.
    pub fn look(&self, along: f64, across: f64, color: [u8; 3]) -> Option<[u8; 3]> {
        if let Shape::Model(n) = *self {
            return crate::model::get(n)?.look(along, across);
        }
        let depth = self.depth(along, across)?;
        let base = self.color_at(color, depth);
        if let Shape::Label(n) = *self {
            return Some(if printed_codes()[n as usize].dark_at(along, across) {
                INK
            } else {
                base
            });
        }
        if let Shape::Printed(n) = *self {
            return Some(if printed_texts()[n as usize].dark_at(along, across) {
                INK
            } else {
                base
            });
        }
        if let Shape::Look(look) = *self {
            // Pressed in: darker, the same colour.
            return Some(if look.marked(along, across) {
                base.map(|c| (c as f64 * 0.72) as u8)
            } else {
                base
            });
        }
        let Shape::Plate(p) = self else {
            return Some(base);
        };
        let dark = |k: f64| color.map(|c| (c as f64 * k) as u8);
        let half = Plate::MARK / 2.0;
        if p.mark && (along + Plate::HOLE_AT).abs() <= half && across.abs() <= half {
            return Some(dark(0.32));
        }
        if p.scratch {
            // From near one long side to near the other, between the mark and the hole.
            let (a, b) = ([-1.5, -p.width / 2.0 + 3.0], [5.0, p.width / 2.0 - 3.0]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((along - a[0]) * dx + (across - a[1]) * dy) / (dx * dx + dy * dy))
                .clamp(0.0, 1.0);
            let off = (along - a[0] - t * dx).hypot(across - a[1] - t * dy);
            if off <= 0.3 {
                return Some(dark(0.5));
            }
        }
        Some(base)
    }

    /// Farthest any of it is from its centre, mm.
    pub fn reach(&self) -> f64 {
        match *self {
            Shape::Disc(d) | Shape::Clear(d) => d / 2.0,
            Shape::Look(_) => LOOK_DISC / 2.0,
            Shape::Model(n) => crate::model::get(n).map_or(0.0, |m| m.reach()),
            Shape::Bar(l, w) | Shape::Bracket(l, w, _) | Shape::Tab(l, w, _) => {
                (l / 2.0).hypot(w / 2.0)
            }
            Shape::Plate(p) => (p.length / 2.0).hypot(p.width / 2.0),
            Shape::Label(n) => {
                let (l, w) = printed_codes()[n as usize].label();
                (l / 2.0).hypot(w / 2.0)
            }
            Shape::Printed(n) => {
                let (l, w) = printed_texts()[n as usize].label();
                (l / 2.0).hypot(w / 2.0)
            }
        }
    }

    /// The colour at a point `depth` mm inside: brackets and tabs have a dark rim (the
    /// edge of a sheet catches less light), which is all that shows of one the colour of
    /// the table.
    pub fn color_at(&self, color: [u8; 3], depth: f64) -> [u8; 3] {
        match self {
            Shape::Bracket(..) | Shape::Tab(..) | Shape::Plate(..) if depth < RIM_MM => {
                color.map(|c| (c as f64 * 0.62) as u8)
            }
            // The edge of a clear part bends the light away: dark, fading inwards.
            Shape::Clear(_) if depth < CLEAR_RIM_MM => {
                let k = 0.3 + 0.7 * (depth / CLEAR_RIM_MM).powi(2);
                color.map(|c| (c as f64 * k) as u8)
            }
            _ => color,
        }
    }
}

/// Printer's ink on a practice label.
const INK: [u8; 3] = [28, 30, 36];
/// A practice label.
pub(crate) const PAPER: [u8; 3] = [236, 236, 230];

/// Width of the dark rim of brackets and tabs, mm.
const RIM_MM: f64 = 0.6;
/// Width of the dark rim of a clear part on a backlight, mm.
const CLEAR_RIM_MM: f64 = 1.6;

/// A reflection on a glossy part: brighter than the camera can show at the usual exposure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glint {
    /// The part it is on (index into `Scene::items`): it shows only on the part.
    pub item: usize,
    /// Where on the part, mm along its direction and across it from its centre.
    pub along: f64,
    pub across: f64,
    /// Radius, mm.
    pub radius: f64,
    /// Light added at its middle, in pixel levels at the usual exposure.
    pub peak: f64,
}

/// The practice chessboard: inner corners across, down, and the square side in mm.
pub const PRACTICE_BOARD: (u32, u32, f64) = (9, 6, 15.0);

#[derive(Clone, Copy, Debug, PartialEq)]

pub struct SceneItem {
    pub kind: &'static str,
    pub shape: Shape,
    /// Centre in robot coordinates, mm.
    pub x: f64,
    pub y: f64,
    /// Direction of the long side, degrees from robot +X towards +Y.
    pub angle: f64,
    pub color: [u8; 3],
    /// Touches a neighbour: one blob for two parts, which must not be picked.
    pub touching: bool,
}

/// A lamp over a practice camera other than the one it was set up with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// Brighter (above 1) or dimmer.
    pub gain: f64,
    /// How much brighter at the right and at the bottom edge than in the middle, a share
    /// (negative: darker).
    pub slope: [f64; 2],
}

impl Lamp {
    /// The lamp the practice was set up with.
    pub const SAME: Lamp = Lamp {
        gain: 1.0,
        slope: [0.0, 0.0],
    };
}

pub struct Scene {
    pub width: u32,
    pub height: u32,
    /// Size of one pixel on the table, mm.
    pub mm_per_px: f64,
    /// How far the camera is turned, degrees.
    pub turn: f64,
    /// Robot position under the middle of the picture, mm.
    pub centre: [f64; 2],
    pub items: Vec<SceneItem>,
    /// Colour of the table.
    table_color: [u8; 3],
    /// The empty table.
    table: Frame,
    /// The table and the parts, without the tool.
    base: Frame,
    /// Reflections on glossy parts, added to the picture as the exposure says.
    pub glints: Vec<Glint>,
}

pub(crate) const RED: [u8; 3] = [208, 52, 44];
pub(crate) const POUCH: &str = "Marked pouch";
pub(crate) const BLUE: [u8; 3] = [44, 96, 206];
pub(crate) const GREEN: [u8; 3] = [52, 168, 84];
pub(crate) const WHITE: [u8; 3] = [232, 232, 226];
const TABLE: [u8; 3] = [58, 60, 64];
/// The table of the shapes practice, and its parts: 6 grey levels apart.
const LIGHT_TABLE: [u8; 3] = [150, 152, 155];
const SHEET: [u8; 3] = [156, 158, 161];
/// The plates of the checking practice: light metal on the dark table.
const METAL: [u8; 3] = [184, 186, 182];
const TOOL: [u8; 3] = [250, 204, 21];
/// The backlight of the clear practice, what shows through a clear part, and an opaque one.
const BACKLIGHT: [u8; 3] = [236, 238, 240];
const THROUGH: [u8; 3] = [212, 216, 220];
const OPAQUE: [u8; 3] = [64, 66, 70];

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    pub fn new() -> Self {
        let item = |kind, shape, x, y, angle, color| SceneItem {
            kind,
            shape,
            x,
            y,
            angle,
            color,
            touching: false,
        };
        let mut items = vec![
            item("Red disc", Shape::Disc(20.0), -65.0, 40.0, 0.0, RED),
            item("Red disc", Shape::Disc(20.0), -30.0, 48.0, 0.0, RED),
            item("Red disc", Shape::Disc(20.0), 10.0, 42.0, 0.0, RED),
            item("Red disc", Shape::Disc(20.0), 50.0, 45.0, 0.0, RED),
            item("Blue bar", Shape::Bar(32.0, 12.0), -20.0, 12.0, 25.0, BLUE),
            item("Blue bar", Shape::Bar(32.0, 12.0), 22.0, 8.0, -40.0, BLUE),
            item("Blue bar", Shape::Bar(32.0, 12.0), 62.0, 12.0, 80.0, BLUE),
            item("Green disc", Shape::Disc(14.0), -60.0, -35.0, 0.0, GREEN),
            item("Green disc", Shape::Disc(14.0), -28.0, -30.0, 0.0, GREEN),
            item(
                "White block",
                Shape::Bar(18.0, 18.0),
                10.0,
                -38.0,
                15.0,
                WHITE,
            ),
            item(
                "White block",
                Shape::Bar(18.0, 18.0),
                45.0,
                -32.0,
                0.0,
                WHITE,
            ),
        ];
        for x in [-75.0, -56.5] {
            items.push(SceneItem {
                touching: true,
                ..item("Red disc", Shape::Disc(20.0), x, 8.0, 0.0, RED)
            });
        }
        let mut scene = Self {
            width: 800,
            height: 600,
            mm_per_px: 0.25,
            turn: 2.0,
            centre: [6.0, -4.0],
            items,
            table_color: TABLE,
            table: Frame::filled(1, 1, TABLE),
            base: Frame::filled(1, 1, TABLE),
            glints: Vec::new(),
        };
        scene.draw();
        scene
    }

    /// A table wider than one picture: discs and bars from X −150 to 150 and Y −50 to 40, mm.
    /// A camera sees 200 × 150 mm of it at a time ([`Self::seen_from`]): a camera on the arm
    /// looks from several places, two cameras side by side see it whole.
    pub fn wide() -> Self {
        let item = |kind, shape, x, y, angle, color| SceneItem {
            kind,
            shape,
            x,
            y,
            angle,
            color,
            touching: false,
        };
        let disc = Shape::Disc(20.0);
        let bar = Shape::Bar(32.0, 12.0);
        let small = Shape::Disc(14.0);
        let items = vec![
            item("Red disc", disc, -140.0, 30.0, 0.0, RED),
            item("Red disc", disc, -60.0, -40.0, 0.0, RED),
            item("Red disc", disc, 10.0, 25.0, 0.0, RED),
            item("Red disc", disc, 95.0, -35.0, 0.0, RED),
            item("Red disc", disc, 140.0, 35.0, 0.0, RED),
            item("Blue bar", bar, -140.0, -35.0, 30.0, BLUE),
            item("Blue bar", bar, -95.0, 10.0, -20.0, BLUE),
            item("Blue bar", bar, -20.0, -5.0, 70.0, BLUE),
            item("Blue bar", bar, 55.0, 15.0, 10.0, BLUE),
            item("Blue bar", bar, 130.0, -10.0, -45.0, BLUE),
            item("Green disc", small, -100.0, -45.0, 0.0, GREEN),
            item("Green disc", small, -45.0, 35.0, 0.0, GREEN),
            item("Green disc", small, 15.0, -40.0, 0.0, GREEN),
            item("Green disc", small, 60.0, -50.0, 0.0, GREEN),
            item("Green disc", small, 90.0, 40.0, 0.0, GREEN),
        ];
        let mut scene = Self {
            width: 800,
            height: 600,
            mm_per_px: 0.25,
            turn: 0.0,
            centre: [0.0, 0.0],
            items,
            table_color: TABLE,
            table: Frame::filled(1, 1, TABLE),
            base: Frame::filled(1, 1, TABLE),
            glints: Vec::new(),
        };
        scene.draw();
        scene
    }

    /// The same table seen by a camera whose picture's middle is over robot `centre`, turned
    /// `turn` degrees: a camera on the arm, or one of several cameras over a large table.
    pub fn seen_from(&self, centre: [f64; 2], turn: f64) -> Self {
        let mut scene = Self {
            width: self.width,
            height: self.height,
            mm_per_px: self.mm_per_px,
            turn,
            centre,
            items: self.items.clone(),
            table_color: self.table_color,
            table: Frame::filled(1, 1, self.table_color),
            base: Frame::filled(1, 1, self.table_color),
            glints: self.glints.clone(),
        };
        scene.draw();
        scene
    }

    /// Whether the whole of `item` is on the picture, `margin` pixels inside its edge.
    pub fn shows(&self, item: &SceneItem, margin: f64) -> bool {
        let inside = |[u, v]: [f64; 2], r: f64| {
            u - r >= 0.0
                && v - r >= 0.0
                && u + r <= self.width as f64
                && v + r <= self.height as f64
        };
        match item.shape {
            Shape::Disc(d) => inside(
                self.to_pixel(item.x, item.y),
                d / 2.0 / self.mm_per_px + margin,
            ),
            // The corners of a bar.
            Shape::Bar(long, short) => {
                let (c, s) = (item.angle.to_radians().cos(), item.angle.to_radians().sin());
                [[1.0, 1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, -1.0]]
                    .iter()
                    .all(|[a, b]| {
                        let (x, y) = (a * long / 2.0, b * short / 2.0);
                        let corner = self.to_pixel(item.x + x * c - y * s, item.y + x * s + y * c);
                        inside(corner, margin)
                    })
            }
            _ => inside(
                self.to_pixel(item.x, item.y),
                item.shape.reach() / self.mm_per_px + margin,
            ),
        }
    }

    /// The look-alike practice: twelve brass discs of the same size and colour, each with
    /// one of the marks of [`Look::TAUGHT`], laid out anew for every `layout` (turned any
    /// way, a little off a grid, each a little lighter or darker). A colour finds them all;
    /// only examples tell their kinds apart.
    pub fn kinds(layout: u64) -> Self {
        let mut seed = layout
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(0x2545_F491_4F6C_DD1D);
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        // Two of each kind, two more drawn at random, in a shuffled order.
        let mut looks: Vec<Look> = Look::TAUGHT.iter().flat_map(|&l| [l, l]).collect();
        for _ in 0..2 {
            looks.push(Look::TAUGHT[(next() * 5.0) as usize % 5]);
        }
        for i in (1..looks.len()).rev() {
            let j = (next() * (i + 1) as f64) as usize % (i + 1);
            looks.swap(i, j);
        }
        let mut items = Vec::new();
        for (i, look) in looks.into_iter().enumerate() {
            let (col, row) = ((i % 4) as f64, (i / 4) as f64);
            let x = -67.5 + 45.0 * col + (next() - 0.5) * 10.0;
            let y = 40.0 - 40.0 * row + (next() - 0.5) * 8.0;
            let shade = 0.94 + 0.12 * next();
            items.push(SceneItem {
                kind: look.name(),
                shape: Shape::Look(look),
                x,
                y,
                angle: next() * 360.0 - 180.0,
                color: BRASS.map(|c| (c as f64 * shade).min(255.0) as u8),
                touching: false,
            });
        }
        let mut scene = Self {
            width: 800,
            height: 600,
            mm_per_px: 0.25,
            turn: 2.0,
            centre: [0.0, 0.0],
            items,
            table_color: TABLE,
            table: Frame::filled(1, 1, TABLE),
            base: Frame::filled(1, 1, TABLE),
            glints: Vec::new(),
        };
        scene.draw();
        scene
    }

    /// The same camera over `items` instead (a scene drawn anew).
    pub fn with_items(&self, items: Vec<SceneItem>) -> Self {
        let mut scene = self.seen_from(self.centre, self.turn);
        scene.items = items;
        scene.draw();
        scene
    }

    /// The practice camera over glossy parts on the table: red discs and blue bars whose
    /// reflections burn out at the usual exposure, some in the middle, some on the edge, and
    /// matte ones of the same kinds to compare. To practise leaving glare out, and HDR.
    pub fn glossy() -> Self {
        let item = |kind, shape, x, y, angle, color| SceneItem {
            kind,
            shape,
            x,
            y,
            angle,
            color,
            touching: false,
        };
        let disc = Shape::Disc(20.0);
        let bar = Shape::Bar(32.0, 12.0);
        let items = vec![
            item("Red disc", disc, -70.0, 42.0, 0.0, RED),
            item("Red disc", disc, -30.0, 48.0, 0.0, RED),
            item("Red disc", disc, 12.0, 40.0, 0.0, RED),
            item("Red disc", disc, 55.0, 45.0, 0.0, RED),
            item("Blue bar", bar, -62.0, -2.0, 30.0, BLUE),
            item("Blue bar", bar, 0.0, 2.0, -55.0, BLUE),
            // Matte, to compare.
            item("Red disc", disc, -60.0, -45.0, 0.0, RED),
            item("Red disc", disc, 50.0, -42.0, 0.0, RED),
            item("Blue bar", bar, 45.0, 0.0, 75.0, BLUE),
            item("Blue bar", bar, -10.0, -44.0, 10.0, BLUE),
        ];
        let glint = |item, along, across, radius| Glint {
            item,
            along,
            across,
            radius,
            peak: 520.0,
        };
        let glints = vec![
            glint(0, 0.0, 0.0, 2.5),
            glint(1, 4.0, 3.0, 3.0),
            // On the edge: the reflection cuts into the outline.
            glint(2, 8.0, 0.0, 3.0),
            glint(3, -5.0, 5.5, 3.5),
            glint(4, 9.0, 2.0, 3.0),
            glint(5, -13.0, 0.0, 3.0),
        ];
        let mut scene = Self {
            items,
            glints,
            ..Self::new()
        };
        scene.draw();
        scene
    }

    /// The practice camera over a backlight: clear discs, seen only by their dark rim
    /// around the light that passes through them, and opaque discs of the same size to
    /// compare. To practise finding clear parts.
    pub fn clear() -> Self {
        let item = |kind, shape, x, y| SceneItem {
            kind,
            shape,
            x,
            y,
            angle: 0.0,
            color: THROUGH,
            touching: false,
        };
        let clear = Shape::Clear(18.0);
        let mut items = vec![
            item("Clear disc", clear, -65.0, 40.0),
            item("Clear disc", clear, -20.0, 45.0),
            item("Clear disc", clear, 30.0, 38.0),
            item("Clear disc", clear, 70.0, 0.0),
            item("Clear disc", clear, -45.0, -10.0),
            item("Clear disc", clear, 10.0, -42.0),
        ];
        for (x, y, angle) in [
            (15.0, 5.0, 20.0),
            (-75.0, -45.0, -40.0),
            (60.0, -45.0, 90.0),
        ] {
            items.push(SceneItem {
                shape: Shape::Bar(30.0, 10.0),
                color: OPAQUE,
                angle,
                ..item("Dark bar", clear, x, y)
            });
        }
        let mut scene = Self {
            items,
            table_color: BACKLIGHT,
            ..Self::new()
        };
        scene.draw();
        scene
    }

    /// The picture as the camera shows it at `exposure` times the usual one: the parts, and
    /// the reflections that burn out at the usual exposure.
    pub fn render_exposed(&self, tool: Option<[f64; 2]>, exposure: f64) -> Frame {
        let mut frame = self.base.clone();
        if (exposure - 1.0).abs() > 1e-9 || !self.glints.is_empty() {
            let mut light: Vec<f32> = frame.rgb.iter().map(|&c| c as f32).collect();
            self.add_glints(&mut light);
            for (out, value) in frame.rgb.iter_mut().zip(light) {
                *out = (value as f64 * exposure).round().clamp(0.0, 255.0) as u8;
            }
        }
        self.paint_tool(&mut frame, tool);
        frame
    }

    fn add_glints(&self, light: &mut [f32]) {
        for glint in &self.glints {
            let Some(item) = self.items.get(glint.item) else {
                continue;
            };
            let (c, s) = (item.angle.to_radians().cos(), item.angle.to_radians().sin());
            let (gx, gy) = (
                item.x + glint.along * c - glint.across * s,
                item.y + glint.along * s + glint.across * c,
            );
            let [u, v] = self.to_pixel(gx, gy);
            let reach = 2.0 * glint.radius / self.mm_per_px;
            let (x0, x1) = (
                (u - reach).floor().max(0.0) as u32,
                (u + reach).ceil() as u32,
            );
            let (y0, y1) = (
                (v - reach).floor().max(0.0) as u32,
                (v + reach).ceil() as u32,
            );
            for py in y0..y1.min(self.height) {
                for px in x0..x1.min(self.width) {
                    let [rx, ry] = self.to_robot(px as f64, py as f64);
                    let (dx, dy) = (rx - item.x, ry - item.y);
                    if item
                        .shape
                        .depth(dx * c + dy * s, -dx * s + dy * c)
                        .is_none()
                    {
                        continue;
                    }
                    let d = (rx - gx).hypot(ry - gy) / glint.radius;
                    let add = (glint.peak * (-2.0 * d * d).exp()) as f32;
                    let i = (py as usize * self.width as usize + px as usize) * 3;
                    for k in 0..3 {
                        light[i + k] += add;
                    }
                }
            }
        }
    }

    /// The practice camera over a light table with parts of nearly its colour that only
    /// their outline tells apart: brackets (an L) and tabs (a plate with a hole off its
    /// middle), turned every way, two brackets nested into each other. To practise finding
    /// parts by their shape.
    pub fn shapes() -> Self {
        let item = |kind, shape, x, y, angle| SceneItem {
            kind,
            shape,
            x,
            y,
            angle,
            color: SHEET,
            touching: false,
        };
        let bracket = Shape::Bracket(32.0, 20.0, 8.0);
        let tab = Shape::Tab(30.0, 14.0, 6.0);
        let items = vec![
            item("Bracket", bracket, -60.0, 40.0, 0.0),
            item("Bracket", bracket, -15.0, 45.0, 120.0),
            item("Bracket", bracket, 35.0, 40.0, -35.0),
            item("Bracket", bracket, 75.0, 30.0, -160.0),
            item("Bracket", bracket, 15.0, -48.0, 10.0),
            item("Bracket", bracket, 38.0, -46.0, 190.0),
            item("Tab", tab, -60.0, -10.0, 90.0),
            item("Tab", tab, -10.0, 0.0, 15.0),
            item("Tab", tab, 40.0, -5.0, -100.0),
            item("Tab", tab, -45.0, -50.0, 180.0),
        ];
        let mut scene = Self {
            items,
            table_color: LIGHT_TABLE,
            ..Self::new()
        };
        scene.draw();
        scene
    }

    /// The practice camera over plates to check, nine of them, turned every way: four
    /// good ones, and one each without its hole, with a small hole, too short, scratched,
    /// without its mark. To practise checking parts.
    pub fn checks() -> Self {
        let item = |kind, plate, x, y, angle| SceneItem {
            kind,
            shape: Shape::Plate(plate),
            x,
            y,
            angle,
            color: METAL,
            touching: false,
        };
        let good = Plate::GOOD;
        let items = vec![
            item("Good", good, -60.0, 45.0, 0.0),
            item("Good", good, 0.0, 45.0, 140.0),
            item("Good", good, 60.0, 45.0, -30.0),
            item("Good", good, 0.0, 0.0, 95.0),
            item("No hole", Plate { hole: 0.0, ..good }, -60.0, 0.0, 20.0),
            item("Small hole", Plate { hole: 6.5, ..good }, 60.0, 0.0, -110.0),
            item(
                "Short",
                Plate {
                    length: 36.0,
                    ..good
                },
                -60.0,
                -45.0,
                200.0,
            ),
            item(
                "Scratched",
                Plate {
                    scratch: true,
                    ..good
                },
                0.0,
                -45.0,
                60.0,
            ),
            item(
                "No mark",
                Plate {
                    mark: false,
                    ..good
                },
                60.0,
                -45.0,
                -15.0,
            ),
        ];
        let mut scene = Self {
            items,
            ..Self::new()
        };
        scene.draw();
        scene
    }

    /// The practice camera over printed labels, nine of them turned every way: QR codes (one
    /// small, one with a blot), Data Matrix (one scratched), Code 128, EAN-13, UPC-A and
    /// Code 39. To practise reading codes.
    /// The text practice: six labels, three lying straight (to teach from) and three
    /// turned.
    pub fn texts() -> Self {
        let places = [
            // Straight on the picture (the camera is turned 2°): the samples to teach.
            (-45.0, 45.0, 2.0),
            (50.0, 45.0, 25.0),
            (-45.0, 0.0, 2.0),
            (50.0, 0.0, 180.0),
            (-45.0, -45.0, 2.0),
            (50.0, -45.0, -140.0),
        ];
        let items = printed_texts()
            .iter()
            .enumerate()
            .map(|(n, label)| SceneItem {
                kind: label.lines[0],
                shape: Shape::Printed(n as u8),
                x: places[n].0,
                y: places[n].1,
                angle: places[n].2,
                color: PAPER,
                touching: false,
            })
            .collect();
        let mut scene = Self {
            items,
            ..Self::new()
        };
        scene.draw();
        scene
    }

    pub fn codes() -> Self {
        let turns = [20.0, -35.0, 70.0, 8.0, 110.0, -150.0, 183.0, 60.0, -100.0];
        let places = [
            (-62.0, 45.0),
            (0.0, 45.0),
            (62.0, 45.0),
            (0.0, 0.0),
            (-62.0, 0.0),
            (62.0, 0.0),
            (0.0, -45.0),
            (-62.0, -45.0),
            (62.0, -45.0),
        ];
        let items = printed_codes()
            .iter()
            .enumerate()
            .map(|(n, code)| SceneItem {
                kind: code.text,
                shape: Shape::Label(n as u8),
                x: places[n].0,
                y: places[n].1,
                angle: turns[n],
                color: PAPER,
                touching: false,
            })
            .collect();
        let mut scene = Self {
            items,
            ..Self::new()
        };
        scene.draw();
        scene
    }

    /// Draw the table and the parts again (after changing them).
    fn draw(&mut self) {
        self.table = self.draw_table();
        let mut base = self.table.clone();
        self.paint_items(&mut base, &self.items);
        self.base = base;
    }

    /// Robot position (mm) of a pixel.
    pub fn to_robot(&self, u: f64, v: f64) -> [f64; 2] {
        let a = (u - self.width as f64 / 2.0) * self.mm_per_px;
        let b = -(v - self.height as f64 / 2.0) * self.mm_per_px;
        let (c, s) = (self.turn.to_radians().cos(), self.turn.to_radians().sin());
        [
            a * c - b * s + self.centre[0],
            a * s + b * c + self.centre[1],
        ]
    }

    /// Pixel of a robot position.
    pub fn to_pixel(&self, x: f64, y: f64) -> [f64; 2] {
        let (dx, dy) = (x - self.centre[0], y - self.centre[1]);
        let (c, s) = (self.turn.to_radians().cos(), self.turn.to_radians().sin());
        let (a, b) = (dx * c + dy * s, -dx * s + dy * c);
        [
            a / self.mm_per_px + self.width as f64 / 2.0,
            -b / self.mm_per_px + self.height as f64 / 2.0,
        ]
    }

    /// The direction on screen (degrees counter-clockwise) of a robot direction.
    pub fn angle_on_screen(&self, robot_degrees: f64) -> f64 {
        robot_degrees - self.turn
    }

    /// The picture, with the robot's tool at `tool` (robot X, Y) when given and in view.
    pub fn render(&self, tool: Option<[f64; 2]>) -> Frame {
        if !self.glints.is_empty() {
            return self.render_exposed(tool, 1.0);
        }
        let mut frame = self.base.clone();
        self.paint_tool(&mut frame, tool);
        frame
    }

    /// The picture under another lamp: brighter or dimmer by `lamp.gain`, and brighter
    /// towards one side by `lamp.slope` (the share it changes by from the middle of the
    /// picture to its right and its bottom edge). To practise checking when the light
    /// changes.
    pub fn render_lit(&self, tool: Option<[f64; 2]>, lamp: Lamp) -> Frame {
        let mut frame = self.render(tool);
        let (hw, hh) = (self.width as f64 / 2.0, self.height as f64 / 2.0);
        for y in 0..self.height {
            for x in 0..self.width {
                let k = lamp.gain
                    * (1.0
                        + lamp.slope[0] * (x as f64 - hw) / hw
                        + lamp.slope[1] * (y as f64 - hh) / hh);
                let c = frame.pixel(x, y);
                frame.set(
                    x,
                    y,
                    c.map(|c| (c as f64 * k).round().clamp(0.0, 255.0) as u8),
                );
            }
        }
        frame
    }

    /// The same camera over other parts: the table with `items` on it (the practice belt).
    pub fn render_items(&self, items: &[SceneItem], tool: Option<[f64; 2]>) -> Frame {
        let mut frame = self.table.clone();
        self.paint_items(&mut frame, items);
        self.paint_tool(&mut frame, tool);
        frame
    }

    /// The practice chessboard (9 × 6 inner corners, 15 mm squares) lying on the table, a
    /// little turned, with the tool when given: to try calibrating with a board.
    pub fn render_board(&self, tool: Option<[f64; 2]>) -> Frame {
        let (cols, rows, square) = PRACTICE_BOARD;
        let (c, s) = (4f64.to_radians().cos(), 4f64.to_radians().sin());
        let middle = [
            (cols - 1) as f64 * square / 2.0,
            (rows - 1) as f64 * square / 2.0,
        ];
        let to_pixel = |b: [f64; 2]| {
            let (dx, dy) = (b[0] - middle[0], b[1] - middle[1]);
            self.to_pixel(
                self.centre[0] + dx * c - dy * s,
                self.centre[1] + dx * s + dy * c,
            )
        };
        let mut frame = crate::board::render(
            cols,
            rows,
            square,
            &to_pixel,
            crate::board::Lens::default(),
            [self.width, self.height],
        );
        self.paint_tool(&mut frame, tool);
        frame
    }

    /// Draw more tools on a picture of this camera (several simulated robots in view).
    pub fn paint_tools(&self, frame: &mut Frame, tools: &[[f64; 2]]) {
        for &tool in tools {
            self.paint_tool(frame, Some(tool));
        }
    }

    fn paint_tool(&self, frame: &mut Frame, tool: Option<[f64; 2]>) {
        if let Some([x, y]) = tool {
            // A ring with a dot: the dot is the point to click.
            let ring = 5.0;
            self.paint(frame, x, y, ring + 1.0, |dx, dy| {
                let r = dx.hypot(dy);
                (r <= 1.0 || (r >= ring - 0.9 && r <= ring)).then_some(TOOL)
            });
        }
    }

    /// The calibration a careful user would get: four robot positions and their pixels.
    pub fn calibration(&self) -> Calibration {
        self.calibration_around([0.0, 0.0])
    }

    /// [`Self::calibration`] with the four marks around `middle` (robot mm).
    pub fn calibration_around(&self, middle: [f64; 2]) -> Calibration {
        let points = [[-60.0, -40.0], [60.0, -40.0], [60.0, 40.0], [-60.0, 40.0]]
            .iter()
            .map(|&[x, y]| CalibrationPoint {
                image: self.to_pixel(middle[0] + x, middle[1] + y),
                robot: [middle[0] + x, middle[1] + y],
                check: false,
                ..Default::default()
            })
            .collect();
        crate::calib::solved(Calibration {
            points,
            image_size: Some([self.width, self.height]),
            ..Calibration::default()
        })
    }

    fn draw_table(&self) -> Frame {
        let mut frame = Frame::filled(self.width, self.height, self.table_color);
        let (w, h) = (self.width as f64, self.height as f64);
        for y in 0..self.height {
            for x in 0..self.width {
                frame.set(x, y, lit(self.table_color, x, y, w, h));
            }
        }
        frame
    }

    fn paint_items(&self, frame: &mut Frame, items: &[SceneItem]) {
        for item in items {
            let (c, s) = (item.angle.to_radians().cos(), item.angle.to_radians().sin());
            if let Shape::Model(n) = item.shape {
                // Looked up once: a part is sampled nine times a pixel.
                let Some(model) = crate::model::get(n) else {
                    continue;
                };
                self.paint(frame, item.x, item.y, model.reach(), |dx, dy| {
                    model.look(dx * c + dy * s, -dx * s + dy * c)
                });
                continue;
            }
            self.paint(frame, item.x, item.y, item.shape.reach(), |dx, dy| {
                let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
                if item.kind == POUCH {
                    if let Shape::Bar(length, width) = item.shape {
                        if (u - length * 0.30).abs() < length * 0.08 && v.abs() < width * 0.26 {
                            return Some([246, 246, 246]);
                        }
                    }
                }
                item.shape.look(u, v, item.color)
            });
        }
    }

    /// Paint around robot position (x, y): `color_at` gets the offset from it in mm and says
    /// what is there. Edges are smoothed by sampling every pixel 3 × 3 times.
    fn paint(
        &self,
        frame: &mut Frame,
        x: f64,
        y: f64,
        reach_mm: f64,
        color_at: impl Fn(f64, f64) -> Option<[u8; 3]>,
    ) {
        let [u, v] = self.to_pixel(x, y);
        let reach = reach_mm / self.mm_per_px + 2.0;
        let (x0, x1) = ((u - reach).floor().max(0.0), (u + reach).ceil());
        let (y0, y1) = ((v - reach).floor().max(0.0), (v + reach).ceil());
        let (w, h) = (self.width as f64, self.height as f64);
        for py in y0 as u32..(y1.min(h - 1.0).max(0.0) as u32 + 1).min(self.height) {
            for px in x0 as u32..(x1.min(w - 1.0).max(0.0) as u32 + 1).min(self.width) {
                let (mut sum, mut hits) = ([0u32; 3], 0u32);
                for sy in 0..3 {
                    for sx in 0..3 {
                        let p = self.to_robot(
                            px as f64 + (sx as f64 - 1.0) / 3.0,
                            py as f64 + (sy as f64 - 1.0) / 3.0,
                        );
                        if let Some(color) = color_at(p[0] - x, p[1] - y) {
                            hits += 1;
                            for k in 0..3 {
                                sum[k] += color[k] as u32;
                            }
                        }
                    }
                }
                if hits == 0 {
                    continue;
                }
                let over = [
                    (sum[0] / hits) as u8,
                    (sum[1] / hits) as u8,
                    (sum[2] / hits) as u8,
                ];
                let over = lit(over, px, py, w, h);
                let under = frame.pixel(px, py);
                let mix =
                    |k: usize| ((over[k] as u32 * hits + under[k] as u32 * (9 - hits)) / 9) as u8;
                frame.set(px, py, [mix(0), mix(1), mix(2)]);
            }
        }
    }
}

/// A colour as the camera would see it at pixel (x, y): darker towards the corners, with a
/// little sensor noise (the same on every picture, so tests repeat).
pub(crate) fn lit(color: [u8; 3], x: u32, y: u32, w: f64, h: f64) -> [u8; 3] {
    let (dx, dy) = (
        (x as f64 - w / 2.0) / (w / 2.0),
        (y as f64 - h / 2.0) / (h / 2.0),
    );
    let light = 1.0 - 0.07 * (dx * dx + dy * dy);
    let mut n = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    n ^= n >> 15;
    n = n.wrapping_mul(0x2C1B_3C6D);
    n ^= n >> 12;
    let noise = (n % 9) as f64 - 4.0;
    let channel = |c: u8| (c as f64 * light + noise).round().clamp(0.0, 255.0) as u8;
    [channel(color[0]), channel(color[1]), channel(color[2])]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_and_robot_positions_convert_both_ways() {
        let scene = Scene::new();
        for p in [[0.0, 0.0], [-65.0, 40.0], [62.0, 12.0], [6.0, -4.0]] {
            let [u, v] = scene.to_pixel(p[0], p[1]);
            let back = scene.to_robot(u, v);
            assert!((back[0] - p[0]).abs() < 1e-9 && (back[1] - p[1]).abs() < 1e-9);
        }
        assert_eq!(scene.to_pixel(6.0, -4.0), [400.0, 300.0]);
        // Robot +Y is up on the picture.
        assert!(scene.to_pixel(6.0, 20.0)[1] < 300.0);
    }

    #[test]
    fn parts_are_drawn_where_they_are_and_everything_is_in_view() {
        let scene = Scene::new();
        let frame = scene.render(None);
        assert_eq!((frame.width, frame.height), (800, 600));
        for item in &scene.items {
            let [u, v] = scene.to_pixel(item.x, item.y);
            assert!(u > 40.0 && u < 760.0 && v > 40.0 && v < 560.0, "{item:?}");
            let p = frame.pixel(u.round() as u32, v.round() as u32);
            let off = (0..3)
                .map(|k| (p[k] as i32 - item.color[k] as i32).abs())
                .max()
                .unwrap();
            assert!(off < 28, "{item:?} drawn as {p:?}");
        }
        let corner = frame.pixel(5, 5);
        assert!(corner[0] < 75, "{corner:?}");
    }

    #[test]
    fn the_tool_shows_only_when_given() {
        let scene = Scene::new();
        let [u, v] = scene.to_pixel(30.0, -15.0);
        let (u, v) = (u.round() as u32, v.round() as u32);
        assert!(scene.render(None).pixel(u, v)[0] < 90);
        let with = scene.render(Some([30.0, -15.0]));
        let p = with.pixel(u, v);
        assert!(p[0] > 200 && p[1] > 160 && p[2] < 90, "{p:?}");
        // Out of view: nothing to draw, nothing breaks.
        assert_eq!(scene.render(Some([900.0, 900.0])), scene.render(None));
    }

    #[test]
    fn the_built_in_calibration_is_exact() {
        let scene = Scene::new();
        let fit = scene.calibration().fit.expect("fit");
        assert!(fit.max_mm < 1e-6);
        assert!((fit.mm_per_px - 0.25).abs() < 1e-6);
    }
}
