//! Finding a part by its outline (shape-based matching, the way industrial vision does it).
//!
//! The edges of one sample become a set of points, each with the direction its edge runs.
//! A place in the picture scores how well those points land on edges running the same way
//! (0–1). Only directions count, not how bright an edge is, so a part looks the same under
//! another lamp, partly hidden, touching a neighbour, or the colour of the table, as long as
//! its outline shows. The score does not care whether the part is darker or lighter than
//! the table, as long as the whole part is.
//!
//! ```text
//!  sample ─▶ edges per pyramid level ─┐
//!                                     ├─▶ every place × every turn on the smallest level
//!  picture ─▶ edge directions per level┘        │ best places
//!                                     follow them down, level by level, to full size
//!                                               │
//!                least squares: the outline onto the edges, to a fraction of a pixel and
//!                of a degree
//! ```
//!
//! Turns are counter-clockwise on screen, like every angle of Vision.

use crate::detect::Window;
use crate::frame::{luma, Frame};
use base64::Engine as _;
use deltax_contract::{Error, Result, ShapeModel, VisionRegion};

// ───────────────────────────── grey pictures ─────────────────────────────

/// A grey picture, grey levels 0–255.
#[derive(Clone, Debug, PartialEq)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>,
}

impl Gray {
    /// The window of a frame.
    pub fn of(frame: &Frame, window: Window) -> Self {
        let (w, h) = (window.width(), window.height());
        let mut px = Vec::with_capacity(w * h);
        for y in window.y0..window.y1 {
            for x in window.x0..window.x1 {
                px.push(luma(frame.pixel(x, y)) as f32);
            }
        }
        Self { w, h, px }
    }

    #[inline]
    fn at(&self, x: usize, y: usize) -> f32 {
        self.px[y * self.w + x]
    }

    /// Every `d` × `d` pixels averaged into one (what is left over at the right and the
    /// bottom is dropped).
    pub fn shrink(&self, d: usize) -> Self {
        if d <= 1 {
            return self.clone();
        }
        let (w, h) = ((self.w / d).max(1), (self.h / d).max(1));
        let mut px = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0f32;
                let mut n = 0f32;
                for sy in y * d..((y + 1) * d).min(self.h) {
                    for sx in x * d..((x + 1) * d).min(self.w) {
                        sum += self.at(sx, sy);
                        n += 1.0;
                    }
                }
                px[y * w + x] = sum / n.max(1.0);
            }
        }
        Self { w, h, px }
    }

    /// The picture `k` times as large (bilinear). Pixel centres stay where they were: pixel
    /// `x` of the result is at `(x + 0.5) / k − 0.5` here.
    pub fn resample(&self, k: f64) -> Self {
        if (k - 1.0).abs() < 1e-9 {
            return self.clone();
        }
        let w = ((self.w as f64 * k).round() as usize).max(1);
        let h = ((self.h as f64 * k).round() as usize).max(1);
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let sx = ((x as f64 + 0.5) / k - 0.5).clamp(0.0, (self.w - 1) as f64);
                let sy = ((y as f64 + 0.5) / k - 0.5).clamp(0.0, (self.h - 1) as f64);
                px.push(self.bilinear(sx, sy));
            }
        }
        Self { w, h, px }
    }

    fn bilinear(&self, x: f64, y: f64) -> f32 {
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let top = self.at(x0, y0) * (1.0 - fx) + self.at(x1, y0) * fx;
        let bottom = self.at(x0, y1) * (1.0 - fx) + self.at(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }

    /// Smoothed with a 1-2-1 kernel each way: takes the sensor's noise off the edges.
    fn smooth(&self) -> Self {
        let (w, h) = (self.w, self.h);
        let mut across = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let l = self.at(x.saturating_sub(1), y);
                let r = self.at((x + 1).min(w - 1), y);
                across[y * w + x] = (l + 2.0 * self.at(x, y) + r) / 4.0;
            }
        }
        let mut px = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let u = across[y.saturating_sub(1) * w + x];
                let d = across[(y + 1).min(h - 1) * w + x];
                px[y * w + x] = (u + 2.0 * across[y * w + x] + d) / 4.0;
            }
        }
        Self { w, h, px }
    }

    /// As a grey PNG, base64.
    pub fn to_base64_png(&self) -> Result<String> {
        let bytes: Vec<u8> = self
            .px
            .iter()
            .map(|v| v.round().clamp(0.0, 255.0) as u8)
            .collect();
        let mut out = Vec::new();
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut out),
            &bytes,
            self.w as u32,
            self.h as u32,
            image::ExtendedColorType::L8,
        )
        .map_err(|e| Error::internal(format!("cannot keep the sample ({e})")))?;
        Ok(base64::engine::general_purpose::STANDARD.encode(out))
    }

    pub fn from_base64_png(text: &str) -> Result<Self> {
        let broken = |e: String| {
            Error::invalid(format!(
                "the part's sample is damaged ({e}): teach it again"
            ))
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(text)
            .map_err(|e| broken(e.to_string()))?;
        let image = image::load_from_memory(&bytes)
            .map_err(|e| broken(e.to_string()))?
            .to_luma8();
        let (w, h) = image.dimensions();
        Ok(Self {
            w: w as usize,
            h: h as usize,
            px: image.into_raw().into_iter().map(f32::from).collect(),
        })
    }
}

// ───────────────────────────── edges ─────────────────────────────

/// The brightness slope of every pixel (Sobel, scaled so a sharp step of H grey levels
/// gives about H). Border pixels have none.
pub(crate) struct Grad {
    w: usize,
    h: usize,
    gx: Vec<f32>,
    gy: Vec<f32>,
}

impl Grad {
    /// Of the picture smoothed first.
    pub(crate) fn of(gray: &Gray) -> Self {
        let g = gray.smooth();
        let (w, h) = (g.w, g.h);
        let mut gx = vec![0f32; w * h];
        let mut gy = vec![0f32; w * h];
        if w >= 3 && h >= 3 {
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    let p = |dx: isize, dy: isize| {
                        g.px[(y as isize + dy) as usize * w + (x as isize + dx) as usize]
                    };
                    gx[y * w + x] = (p(1, -1) + 2.0 * p(1, 0) + p(1, 1)
                        - p(-1, -1)
                        - 2.0 * p(-1, 0)
                        - p(-1, 1))
                        / 4.0;
                    gy[y * w + x] = (p(-1, 1) + 2.0 * p(0, 1) + p(1, 1)
                        - p(-1, -1)
                        - 2.0 * p(0, -1)
                        - p(1, -1))
                        / 4.0;
                }
            }
        }
        Self { w, h, gx, gy }
    }

    #[inline]
    pub(crate) fn mag(&self, i: usize) -> f32 {
        self.gx[i].hypot(self.gy[i])
    }

    /// The slope at a point between pixels; `None` outside the picture.
    fn sample(&self, x: f64, y: f64) -> Option<(f32, f32)> {
        if !(x >= 0.0 && y >= 0.0 && x <= (self.w - 1) as f64 && y <= (self.h - 1) as f64) {
            return None;
        }
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let mix = |v: &[f32]| {
            let top = v[y0 * self.w + x0] * (1.0 - fx) + v[y0 * self.w + x1] * fx;
            let bottom = v[y1 * self.w + x0] * (1.0 - fx) + v[y1 * self.w + x1] * fx;
            top * (1.0 - fy) + bottom * fy
        };
        Some((mix(&self.gx), mix(&self.gy)))
    }

    /// The edge pixels (thinned to one pixel across, placed to a fraction of a pixel along
    /// their slope) at least `contrast` strong for which `keep(x, y)` holds:
    /// `(x, y, unit slope x, unit slope y, strength)`.
    fn edges(&self, contrast: f32, keep: impl Fn(f64, f64) -> bool) -> Vec<Edge> {
        let mut out = Vec::new();
        if self.w < 5 || self.h < 5 {
            return out;
        }
        for y in 2..self.h - 2 {
            for x in 2..self.w - 2 {
                let i = y * self.w + x;
                let m = self.mag(i);
                if m < contrast || m <= 1e-6 {
                    continue;
                }
                let (nx, ny) = (self.gx[i] / m, self.gy[i] / m);
                // The strongest pixel across the edge is the edge.
                let ahead = self.mag_at(x as f64 + nx as f64, y as f64 + ny as f64);
                let behind = self.mag_at(x as f64 - nx as f64, y as f64 - ny as f64);
                if !(m > behind && m >= ahead) {
                    continue;
                }
                let curve = behind - 2.0 * m + ahead;
                let shift = if curve < -1e-6 {
                    (0.5 * (behind - ahead) / curve).clamp(-0.5, 0.5)
                } else {
                    0.0
                };
                let (ex, ey) = (
                    x as f64 + (shift * nx) as f64,
                    y as f64 + (shift * ny) as f64,
                );
                if keep(ex, ey) {
                    out.push(Edge {
                        x: ex,
                        y: ey,
                        nx,
                        ny,
                        strength: m,
                    });
                }
            }
        }
        out
    }

    fn mag_at(&self, x: f64, y: f64) -> f32 {
        self.sample(x, y).map_or(0.0, |(gx, gy)| gx.hypot(gy))
    }
}

#[derive(Clone, Copy, Debug)]
struct Edge {
    x: f64,
    y: f64,
    nx: f32,
    ny: f32,
    strength: f32,
}

/// Edge directions of a picture, unit length; none where the slope is weaker than noise.
struct Field {
    w: usize,
    h: usize,
    /// Interleaved x, y.
    n: Vec<[f32; 2]>,
}

impl Field {
    fn of(grad: &Grad, min_strength: f32) -> Self {
        let n = (0..grad.w * grad.h)
            .map(|i| {
                let m = grad.mag(i);
                if m >= min_strength {
                    [grad.gx[i] / m, grad.gy[i] / m]
                } else {
                    [0.0, 0.0]
                }
            })
            .collect();
        Self {
            w: grad.w,
            h: grad.h,
            n,
        }
    }
}

// ───────────────────────────── the model ─────────────────────────────

/// One point of the outline, from the part's centre, in pixels of its level.
#[derive(Clone, Copy, Debug)]
struct Point {
    x: f32,
    y: f32,
    nx: f32,
    ny: f32,
}

#[derive(Clone, Debug)]
struct Level {
    points: Vec<Point>,
    /// Farthest point from the centre, pixels of the level.
    radius: f32,
}

/// A part's outline made ready to look for at a given size: one point set per pyramid
/// level, level 0 at the size of the picture as searched (the frame shrunk by `shrink`).
#[derive(Clone, Debug)]
pub struct Prepared {
    levels: Vec<Level>,
    /// The frame is searched `shrink` times smaller.
    shrink: usize,
    /// Edges weaker than this in the picture are noise.
    min_strength: f32,
    turns: u32,
    /// Short side of the part, pixels of level 0.
    short: f64,
    /// The pick point from the middle of the box, frame pixels, as the sample lay; `None`:
    /// the middle.
    pick: Option<[f64; 2]>,
}

/// At most this many outline points per level: enough for a fraction of a pixel.
const MAX_POINTS: [usize; 2] = [600, 240];
/// Search no level with fewer points than this, or smaller than this radius (pixels).
const MIN_POINTS: usize = 14;
const MIN_RADIUS: f32 = 4.5;
const MAX_LEVELS: usize = 6;

impl Prepared {
    /// `model` for a frame in which one sample pixel is `frame_px` pixels.
    pub fn new(model: &ShapeModel, frame_px: f64) -> Result<Self> {
        if !(frame_px.is_finite() && frame_px > 0.0) {
            return Err(Error::invalid("the part's sample has no size"));
        }
        let sample = Gray::from_base64_png(&model.sample)?;
        let pick = match model.pick {
            // A round part has no direction to turn a point off its middle with.
            Some(_) if model.turns == 0 => None,
            Some([x, y]) => {
                let on_sample = x.is_finite()
                    && y.is_finite()
                    && (-0.5..sample.w as f64 - 0.5).contains(&x)
                    && (-0.5..sample.h as f64 - 0.5).contains(&y);
                if !on_sample {
                    return Err(Error::invalid(
                        "the pick point is outside the sample: place it on the part again",
                    ));
                }
                let [cx, cy] = model.centre;
                Some([(x - cx) * frame_px, (y - cy) * frame_px])
            }
            None => None,
        };
        // Search a frame much larger than the sample a whole number of times smaller, then
        // bring the sample to that size.
        let shrink = ((frame_px + 0.25).floor() as usize).max(1);
        let k = frame_px / shrink as f64;
        let sample = sample.resample(k);
        let to_here = |p: [f64; 2]| [(p[0] + 0.5) * k - 0.5, (p[1] + 0.5) * k - 0.5];
        let centre = to_here(model.centre);
        let area = scaled(model.area, k);
        let ignore: Vec<VisionRegion> = model.ignore.iter().map(|r| scaled(*r, k)).collect();
        let contrast = model.contrast.max(1.0) as f32;
        let mut levels = Vec::new();
        let mut gray = sample;
        for level in 0..MAX_LEVELS {
            let size = (1usize << level) as f64;
            // Pixel x of this level covers sample pixels x·size … (x + 1)·size − 1.
            let at0 = |x: f64| x * size + (size - 1.0) / 2.0;
            let keep = |x: f64, y: f64| {
                let p = (at0(x), at0(y));
                inside(&area, p) && !ignore.iter().any(|r| inside(r, p))
            };
            let threshold = if level == 0 {
                contrast
            } else {
                contrast * 0.75
            };
            let edges = Grad::of(&gray).edges(threshold, keep);
            let points: Vec<Point> = edges
                .iter()
                .map(|e| Point {
                    x: ((at0(e.x) - centre[0]) / size) as f32,
                    y: ((at0(e.y) - centre[1]) / size) as f32,
                    nx: e.nx,
                    ny: e.ny,
                })
                .collect();
            let points = thin(points, MAX_POINTS[level.min(1)]);
            let radius = points.iter().map(|p| p.x.hypot(p.y)).fold(0f32, f32::max);
            if level > 0 && (points.len() < MIN_POINTS || radius < MIN_RADIUS) {
                break;
            }
            levels.push(Level { points, radius });
            if gray.w < 10 || gray.h < 10 {
                break;
            }
            gray = gray.shrink(2);
        }
        if levels.first().is_none_or(|l| l.points.len() < MIN_POINTS) {
            return Err(Error::invalid(
                "the part's sample shows no clear outline: teach it again",
            ));
        }
        let short = extent(&levels[0].points);
        Ok(Self {
            levels,
            shrink,
            min_strength: (contrast * 0.35).max(3.0),
            turns: model.turns,
            short,
            pick,
        })
    }

    /// Where the robot picks the part found at `m`, frame pixels: the pick point taught,
    /// turned with the part. `None`: the middle of its box, `m` itself.
    pub fn pick_at(&self, m: &Match) -> Option<[f64; 2]> {
        let [dx, dy] = self.pick?;
        // As the outline's points are laid on the picture (see `exact_score`).
        let (s, c) = m.turn.to_radians().sin_cos();
        Some([m.u + dx * c + dy * s, m.v - dx * s + dy * c])
    }
}

fn scaled(r: VisionRegion, k: f64) -> VisionRegion {
    VisionRegion {
        x: r.x * k,
        y: r.y * k,
        width: r.width * k,
        height: r.height * k,
    }
}

fn inside(r: &VisionRegion, (x, y): (f64, f64)) -> bool {
    x >= r.x - 0.5 && y >= r.y - 0.5 && x < r.x + r.width - 0.5 && y < r.y + r.height - 0.5
}

/// At most `max` points spread over the whole outline, in an order that visits every part
/// of it early (so a place that does not fit is given up after a few points).
fn thin(points: Vec<Point>, max: usize) -> Vec<Point> {
    let mut points = if points.len() > max {
        let step = points.len() as f64 / max as f64;
        (0..max)
            .map(|i| points[(i as f64 * step) as usize])
            .collect()
    } else {
        points
    };
    let n = points.len();
    let mut keyed: Vec<(u32, Point)> = points
        .drain(..)
        .enumerate()
        .map(|(i, p)| ((i as u32).wrapping_mul(2_654_435_761).rotate_left(13), p))
        .collect();
    keyed.sort_by_key(|(k, _)| *k);
    debug_assert_eq!(keyed.len(), n);
    keyed.into_iter().map(|(_, p)| p).collect()
}

/// Short side of the box around the points along their main direction.
fn extent(points: &[Point]) -> f64 {
    let pts: Vec<[f64; 2]> = points.iter().map(|p| [p.x as f64, p.y as f64]).collect();
    let (a0, a1, b0, b1) = spans(&pts, tightest(&pts));
    (a1 - a0).min(b1 - b0)
}

/// The direction (radians, image axes, 0–90°) of the smallest box around the points.
fn tightest(points: &[[f64; 2]]) -> f64 {
    let area = |degrees: f64| {
        let (a0, a1, b0, b1) = spans(points, degrees.to_radians());
        (a1 - a0) * (b1 - b0)
    };
    let best = |candidates: &mut dyn Iterator<Item = f64>| {
        candidates
            .map(|d| (area(d), d))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(0.0, |(_, d)| d)
    };
    let coarse = best(&mut (0..90).map(f64::from));
    let fine = best(&mut (-10..=10).map(|k| coarse + f64::from(k) * 0.1));
    best(&mut (-10..=10).map(|k| fine + f64::from(k) * 0.01)).to_radians()
}

/// Least and most of the points along `theta` and across it.
fn spans(points: &[[f64; 2]], theta: f64) -> (f64, f64, f64, f64) {
    let (c, s) = (theta.cos(), theta.sin());
    let (mut a0, mut a1, mut b0, mut b1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for p in points {
        let (a, b) = (p[0] * c + p[1] * s, -p[0] * s + p[1] * c);
        a0 = a0.min(a);
        a1 = a1.max(a);
        b0 = b0.min(b);
        b1 = b1.max(b);
    }
    (a0, a1, b0, b1)
}

// ───────────────────────────── scoring ─────────────────────────────

/// The points turned by `degrees` (counter-clockwise on screen), rounded to whole pixels.
fn turned(points: &[Point], degrees: f64) -> Vec<(i32, i32, f32, f32)> {
    let (s, c) = (
        degrees.to_radians().sin() as f32,
        degrees.to_radians().cos() as f32,
    );
    points
        .iter()
        .map(|p| {
            let (x, y) = (p.x * c + p.y * s, -p.x * s + p.y * c);
            let (nx, ny) = (p.nx * c + p.ny * s, -p.nx * s + p.ny * c);
            (x.round() as i32, y.round() as i32, nx, ny)
        })
        .collect()
}

/// Score (0–1) of the turned points around pixel (x, y). Gives up early, answering 0, once
/// the place cannot reach `min` — sooner with more `greed` (0–1), which assumes the points
/// still to come fit about as well as needed rather than perfectly.
#[inline]
fn score(
    field: &Field,
    points: &[(i32, i32, f32, f32)],
    x: i32,
    y: i32,
    min: f32,
    greed: f32,
) -> f32 {
    let n = points.len() as f32;
    let need = min * n;
    let rest = 1.0 - greed * (1.0 - min);
    let (w, h) = (field.w as i32, field.h as i32);
    let mut sum = 0f32;
    for (j, &(dx, dy, nx, ny)) in points.iter().enumerate() {
        let (px, py) = (x + dx, y + dy);
        if px >= 0 && py >= 0 && px < w && py < h {
            let f = field.n[(py * w + px) as usize];
            sum += nx * f[0] + ny * f[1];
        }
        if j % 8 == 7 && sum.abs() + (n - j as f32 - 1.0) * rest < need {
            return 0.0;
        }
    }
    sum.abs() / n
}

// ───────────────────────────── the search ─────────────────────────────

/// One part found: where (frame pixels), turned how far from the sample, how well it fits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match {
    pub u: f64,
    pub v: f64,
    /// Degrees counter-clockwise on screen from the sample, in (−180/turns, 180/turns]
    /// (0 for a round part).
    pub turn: f64,
    pub score: f64,
    /// Part of its outline is outside the window.
    pub cut: bool,
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    x: f64,
    y: f64,
    turn: f64,
    score: f32,
}

/// The parts like `model` in `window` of `frame` that score at least `min_score`.
pub fn search(frame: &Frame, window: Window, model: &Prepared, min_score: f64) -> Vec<Match> {
    let gray = Gray::of(frame, window).shrink(model.shrink);
    search_gray(&gray, model, min_score)
        .into_iter()
        .map(|m| {
            let d = model.shrink as f64;
            Match {
                u: window.x0 as f64 + m.u * d + (d - 1.0) / 2.0,
                v: window.y0 as f64 + m.v * d + (d - 1.0) / 2.0,
                ..m
            }
        })
        .collect()
}

/// [`search`] on a grey picture already at the model's size; positions in its pixels.
fn search_gray(gray: &Gray, model: &Prepared, min_score: f64) -> Vec<Match> {
    let min_score = min_score.clamp(0.1, 0.99) as f32;
    // The pyramid of the picture, as deep as the model's.
    let mut grays = vec![gray.clone()];
    while grays.len() < model.levels.len() {
        let last = grays.last().unwrap();
        if last.w < 8 || last.h < 8 {
            break;
        }
        grays.push(last.shrink(2));
    }
    let top = grays.len() - 1;
    let grads: Vec<Grad> = grays.iter().map(Grad::of).collect();
    let fields: Vec<Field> = grads
        .iter()
        .map(|g| Field::of(g, model.min_strength))
        .collect();
    let span = if model.turns == 0 {
        0.0
    } else {
        360.0 / model.turns as f64
    };
    let step = |level: usize| -> f64 {
        let r = model.levels[level].radius.max(1.0) as f64;
        (1.0 / r).to_degrees().clamp(0.4, 12.0)
    };

    // Every place and every turn on the smallest level.
    let field = &fields[top];
    let level = &model.levels[top];
    let rough = (min_score - 0.2).max(0.3);
    let turns: Vec<f64> = if span == 0.0 {
        vec![0.0]
    } else {
        let s = step(top) * 1.3;
        let n = (span / s).ceil().max(1.0) as usize;
        (0..n)
            .map(|i| -span / 2.0 + i as f64 * span / n as f64)
            .collect()
    };
    // Per place, the best turn and the best one far from it: a part may look alike turned
    // half round on the smallest level (a hole at one end, a mark at the other) and only
    // the full size tells them apart, so both are followed down.
    let far = |a: usize, b: usize| span > 0.0 && fold(turns[a] - turns[b], span).abs() > 45.0;
    let mut best = vec![(0f32, 0usize); field.w * field.h];
    let mut rival = vec![(0f32, 0usize); field.w * field.h];
    for (ti, &turn) in turns.iter().enumerate() {
        let points = turned(&level.points, turn);
        for y in 0..field.h {
            for x in 0..field.w {
                let s = score(field, &points, x as i32, y as i32, rough, 0.8);
                let i = y * field.w + x;
                let (top_score, top_turn) = best[i];
                if s > top_score {
                    if far(ti, top_turn) && top_score > rival[i].0 {
                        rival[i] = (top_score, top_turn);
                    }
                    best[i] = (s, ti);
                    if !far(ti, rival[i].1) {
                        rival[i] = (0.0, 0);
                    }
                } else if far(ti, top_turn) && s > rival[i].0 {
                    rival[i] = (s, ti);
                }
            }
        }
    }
    let mut found: Vec<Candidate> = Vec::new();
    for y in 0..field.h {
        for x in 0..field.w {
            let (s, ti) = best[y * field.w + x];
            if s < rough {
                continue;
            }
            let peak = (-1i32..=1).all(|dy| {
                (-1i32..=1).all(|dx| {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if (dx == 0 && dy == 0)
                        || nx < 0
                        || ny < 0
                        || nx >= field.w as i32
                        || ny >= field.h as i32
                    {
                        return true;
                    }
                    best[ny as usize * field.w + nx as usize].0 <= s
                })
            });
            if peak {
                found.push(Candidate {
                    x: x as f64,
                    y: y as f64,
                    turn: turns[ti],
                    score: s,
                });
                let (rs, rt) = rival[y * field.w + x];
                if rs >= rough {
                    found.push(Candidate {
                        x: x as f64,
                        y: y as f64,
                        turn: turns[rt],
                        score: rs,
                    });
                }
            }
        }
    }
    let scale_top = (1usize << top) as f64;
    found = apart(found, (model.short * 0.5 / scale_top).max(1.5), span, 500);

    // Follow each one down to full size.
    for lv in (0..top).rev() {
        let field = &fields[lv];
        let level = &model.levels[lv];
        let (wide, fine) = (step(lv + 1), step(lv));
        let keep = (min_score - 0.1 * lv as f32 / top.max(1) as f32 - 0.08).max(0.25);
        for c in &mut found {
            *c = refine(field, level, *c, wide, fine, span == 0.0);
        }
        found.retain(|c| c.score >= keep);
        found = apart(
            found,
            (model.short * 0.5 / (1usize << lv) as f64).max(1.5),
            span,
            500,
        );
    }

    // To a fraction of a pixel and of a degree.
    let grad = &grads[0];
    let level = &model.levels[0];
    let mut out: Vec<Match> = Vec::new();
    for c in found {
        let (x, y, turn) = fit(grad, level, c, model.min_strength, span == 0.0);
        let (score, cut) = exact_score(grad, level, x, y, turn, model.min_strength);
        if score >= min_score as f64 {
            out.push(Match {
                u: x,
                v: y,
                turn: if span == 0.0 { 0.0 } else { fold(turn, span) },
                score,
                cut,
            });
        }
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    // Best first. A match whose edges are mostly those of better ones is not a part: two
    // parts that touch can make the outline of a third between them.
    let reach = (model.short * 0.5).max(2.0);
    let (w, h) = (gray.w as i32, gray.h as i32);
    let mut taken = vec![false; gray.w * gray.h];
    let mut kept: Vec<Match> = Vec::new();
    for m in out {
        if kept.iter().any(|k| (k.u - m.u).hypot(k.v - m.v) < reach) {
            continue;
        }
        let (u, v) = (m.u.round() as i32, m.v.round() as i32);
        let points = turned(&level.points, m.turn);
        let shared = points
            .iter()
            .filter(|p| {
                let (x, y) = (u + p.0, v + p.1);
                x >= 0 && y >= 0 && x < w && y < h && taken[(y * w + x) as usize]
            })
            .count() as f64
            / points.len().max(1) as f64;
        if shared >= 0.5 * m.score {
            continue;
        }
        for p in &points {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (x, y) = (u + p.0 + dx, v + p.1 + dy);
                    if x >= 0 && y >= 0 && x < w && y < h {
                        taken[(y * w + x) as usize] = true;
                    }
                }
            }
        }
        kept.push(m);
    }
    kept
}

/// The best of `found` with none of the others within `reach` turned about the same way
/// (turns repeat every `span` degrees; 0: round), at most `max`.
fn apart(mut found: Vec<Candidate>, reach: f64, span: f64, max: usize) -> Vec<Candidate> {
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Candidate> = Vec::new();
    for c in found {
        if kept.len() >= max {
            break;
        }
        let same = |k: &Candidate| {
            (k.x - c.x).hypot(k.y - c.y) < reach
                && (span == 0.0 || fold(k.turn - c.turn, span).abs() <= 45.0)
        };
        if !kept.iter().any(same) {
            kept.push(c);
        }
    }
    kept
}

/// A candidate of the level above, looked for around its place on this level.
fn refine(
    field: &Field,
    level: &Level,
    c: Candidate,
    wide: f64,
    fine: f64,
    round: bool,
) -> Candidate {
    let (cx, cy) = (c.x * 2.0 + 0.5, c.y * 2.0 + 0.5);
    let turns: Vec<f64> = if round {
        vec![0.0]
    } else {
        let n = (wide / fine).ceil().max(1.0) as i32;
        (-n..=n)
            .map(|i| c.turn + i as f64 * wide / n as f64)
            .collect()
    };
    let mut best = Candidate { score: 0.0, ..c };
    let (x0, y0) = (cx.round() as i32, cy.round() as i32);
    for &turn in &turns {
        let points = turned(&level.points, turn);
        for y in y0 - 2..=y0 + 2 {
            for x in x0 - 2..=x0 + 2 {
                if x < 0 || y < 0 || x >= field.w as i32 || y >= field.h as i32 {
                    continue;
                }
                let s = score(field, &points, x, y, best.score, 0.0);
                if s > best.score {
                    best = Candidate {
                        x: x as f64,
                        y: y as f64,
                        turn,
                        score: s,
                    };
                }
            }
        }
    }
    best
}

/// The outline fitted onto the edges near it by least squares: each point moves along its
/// slope to the nearest edge running the same way, and the place and turn that best explain
/// those moves are taken, a few times over.
fn fit(
    grad: &Grad,
    level: &Level,
    c: Candidate,
    min_strength: f32,
    round: bool,
) -> (f64, f64, f64) {
    let (mut x, mut y, mut turn) = (c.x, c.y, c.turn);
    for _ in 0..8 {
        let (s, co) = turn.to_radians().sin_cos();
        let mut a = [[0f64; 3]; 3];
        let mut b = [0f64; 3];
        let mut used = 0;
        for p in &level.points {
            let (px, py) = (p.x as f64, p.y as f64);
            let (rx, ry) = (px * co + py * s, -px * s + py * co);
            let (nx, ny) = (
                p.nx as f64 * co + p.ny as f64 * s,
                -(p.nx as f64) * s + p.ny as f64 * co,
            );
            let Some(off) = edge_along(grad, x + rx, y + ry, nx, ny, min_strength) else {
                continue;
            };
            let weight = {
                let r = off / 2.0;
                (1.0 - r * r).max(0.0).powi(2)
            };
            if weight <= 0.0 {
                continue;
            }
            used += 1;
            let row = [nx, ny, nx * ry - ny * rx];
            for i in 0..3 {
                b[i] += weight * row[i] * off;
                for j in 0..3 {
                    a[i][j] += weight * row[i] * row[j];
                }
            }
        }
        if used < 6 {
            break;
        }
        if round {
            // Only the place: the turn of a round part means nothing.
            let det = a[0][0] * a[1][1] - a[0][1] * a[1][0];
            if det.abs() < 1e-9 {
                break;
            }
            let dx = (b[0] * a[1][1] - b[1] * a[0][1]) / det;
            let dy = (a[0][0] * b[1] - a[1][0] * b[0]) / det;
            x += dx.clamp(-1.5, 1.5);
            y += dy.clamp(-1.5, 1.5);
            if dx.hypot(dy) < 1e-3 {
                break;
            }
            continue;
        }
        let Some(d) = solve3(a, b) else {
            break;
        };
        x += d[0].clamp(-1.5, 1.5);
        y += d[1].clamp(-1.5, 1.5);
        turn += d[2].to_degrees().clamp(-3.0, 3.0);
        if d[0].hypot(d[1]) < 1e-3 && d[2].abs() < 1e-5 {
            break;
        }
    }
    (x, y, turn)
}

/// How far along (nx, ny) from (x, y), within 3 pixels, the nearest edge running that way
/// lies, to a fraction of a pixel.
fn edge_along(grad: &Grad, x: f64, y: f64, nx: f64, ny: f64, min_strength: f32) -> Option<f64> {
    let mut mags = [0f32; 9];
    for (k, m) in mags.iter_mut().enumerate() {
        let t = k as f64 * 0.75 - 3.0;
        let (gx, gy) = grad.sample(x + t * nx, y + t * ny)?;
        let strength = gx.hypot(gy);
        let along = (gx as f64 * nx + gy as f64 * ny).abs() / strength.max(1e-6) as f64;
        *m = if along >= 0.8 { strength } else { 0.0 };
    }
    let mut best: Option<(usize, f32)> = None;
    for k in 1..mags.len() - 1 {
        let m = mags[k];
        if m < min_strength || m < mags[k - 1] || m < mags[k + 1] {
            continue;
        }
        let t = k as f64 * 0.75 - 3.0;
        let closer = best.is_none_or(|(b, _)| t.abs() < (b as f64 * 0.75 - 3.0).abs());
        if closer {
            best = Some((k, m));
        }
    }
    let (k, m) = best?;
    let (l, r) = (mags[k - 1], mags[k + 1]);
    let curve = l - 2.0 * m + r;
    let shift = if curve < -1e-6 {
        (0.5 * (l - r) / curve).clamp(-0.5, 0.5) as f64
    } else {
        0.0
    };
    Some((k as f64 + shift) * 0.75 - 3.0)
}

pub(crate) fn solve3(a: [[f64; 3]; 3], b: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(a);
    if d.abs() < 1e-12 {
        return None;
    }
    let mut out = [0f64; 3];
    for (k, slot) in out.iter_mut().enumerate() {
        let mut m = a;
        for i in 0..3 {
            m[i][k] = b[i];
        }
        *slot = det(m) / d;
    }
    Some(out)
}

/// The score at a place between pixels, and whether part of the outline is off the picture.
fn exact_score(
    grad: &Grad,
    level: &Level,
    x: f64,
    y: f64,
    turn: f64,
    min_strength: f32,
) -> (f64, bool) {
    let (s, c) = turn.to_radians().sin_cos();
    let mut sum = 0f64;
    let mut cut = false;
    for p in &level.points {
        let (px, py) = (p.x as f64, p.y as f64);
        let (rx, ry) = (px * c + py * s, -px * s + py * c);
        let (nx, ny) = (
            p.nx as f64 * c + p.ny as f64 * s,
            -(p.nx as f64) * s + p.ny as f64 * c,
        );
        match grad.sample(x + rx, y + ry) {
            Some((gx, gy)) => {
                let m = gx.hypot(gy);
                if m >= min_strength {
                    sum += (gx as f64 * nx + gy as f64 * ny) / m as f64;
                }
            }
            None => cut = true,
        }
    }
    (sum.abs() / level.points.len().max(1) as f64, cut)
}

/// An angle folded into (−span / 2, span / 2].
pub fn fold(degrees: f64, span: f64) -> f64 {
    let mut a = degrees.rem_euclid(span);
    if a > span / 2.0 {
        a -= span;
    }
    a
}

// ───────────────────────────── teaching ─────────────────────────────

/// What a sample taught: the model, and the size of the part in frame pixels.
#[derive(Clone, Debug)]
pub struct Taught {
    pub model: ShapeModel,
    /// Short and long side of the box around the outline, frame pixels.
    pub width: f64,
    pub length: f64,
    /// The outline's centre, frame pixels.
    pub centre: [f64; 2],
    /// Points of the outline taught, frame pixels.
    pub edges: Vec<[f64; 2]>,
}

/// Largest sample kept, pixels: a larger one is kept smaller.
const MAX_SAMPLE: usize = 400;

/// The outline inside `sample` (frame pixels) without what is in `ignore` (frame pixels).
pub fn teach(frame: &Frame, sample: Window, ignore: &[VisionRegion]) -> Result<Taught> {
    let margin = 4;
    let crop = Window {
        x0: sample.x0.saturating_sub(margin),
        y0: sample.y0.saturating_sub(margin),
        x1: (sample.x1 + margin).min(frame.width),
        y1: (sample.y1 + margin).min(frame.height),
    };
    let keep = crop.width().max(crop.height()).div_ceil(MAX_SAMPLE);
    let gray = Gray::of(frame, crop).shrink(keep);
    let k = keep as f64;
    // A rectangle of frame pixels as sample pixels: sample pixel s covers frame pixels
    // crop + s·k … crop + (s + 1)·k − 1.
    let rect = |x: f64, y: f64, w: f64, h: f64| VisionRegion {
        x: (x - crop.x0 as f64) / k,
        y: (y - crop.y0 as f64) / k,
        width: w / k,
        height: h / k,
    };
    let area = rect(
        sample.x0 as f64,
        sample.y0 as f64,
        sample.width() as f64,
        sample.height() as f64,
    );
    let ignore: Vec<VisionRegion> = ignore
        .iter()
        .map(|r| rect(r.x, r.y, r.width, r.height))
        .collect();
    let grad = Grad::of(&gray);
    let keep_at =
        |x: f64, y: f64| inside(&area, (x, y)) && !ignore.iter().any(|r| inside(r, (x, y)));
    // How strong the edges of this sample are decides what counts as one.
    let mut strengths: Vec<f32> = grad
        .edges(2.0, keep_at)
        .iter()
        .map(|e| e.strength)
        .collect();
    if strengths.len() < MIN_POINTS {
        return Err(no_outline());
    }
    strengths.sort_by(|a, b| a.total_cmp(b));
    let strong = strengths[(strengths.len() as f64 * 0.9) as usize];
    let contrast = (strong * 0.3).max(5.0);
    let edges = grad.edges(contrast, keep_at);
    if edges.len() < MIN_POINTS {
        return Err(no_outline());
    }
    let pts: Vec<[f64; 2]> = edges.iter().map(|e| [e.x, e.y]).collect();
    // The part's box is the smallest one around its outline: along the sides of a bar,
    // around both arms of an L.
    let theta = tightest(&pts);
    let (a0, a1, b0, b1) = spans(&pts, theta);
    let (c, s) = (theta.cos(), theta.sin());
    let (am, bm) = ((a0 + a1) / 2.0, (b0 + b1) / 2.0);
    let centre = [am * c - bm * s, am * s + bm * c];
    let (mut along, mut across) = (a1 - a0, b1 - b0);
    let mut angle = -theta.to_degrees();
    if across > along {
        std::mem::swap(&mut along, &mut across);
        angle += 90.0;
    }
    let mut model = ShapeModel {
        sample: gray.to_base64_png()?,
        pixel: k,
        area,
        ignore,
        contrast: (contrast as f64 * 10.0).round() / 10.0,
        centre,
        angle: crate::detect::fold_angle(angle),
        turns: 1,
        pick: None,
    };
    model.turns = symmetry(&gray, &model)?;
    let to_frame = |p: [f64; 2]| {
        [
            p[0] * k + (k - 1.0) / 2.0 + crop.x0 as f64,
            p[1] * k + (k - 1.0) / 2.0 + crop.y0 as f64,
        ]
    };
    let step = (edges.len() / 500).max(1);
    Ok(Taught {
        width: across * k,
        length: along * k,
        centre: to_frame(centre),
        edges: edges
            .iter()
            .step_by(step)
            .map(|e| to_frame([e.x, e.y]))
            .collect(),
        model,
    })
}

fn no_outline() -> Error {
    Error::invalid(
        "The box shows no clear outline: draw it around one whole part, with a little of the table around it.",
    )
}

/// How many times in a turn the sample looks the same: its outline laid on itself, turned.
fn symmetry(gray: &Gray, model: &ShapeModel) -> Result<u32> {
    let level = Prepared::new(
        &ShapeModel {
            turns: 1,
            ..model.clone()
        },
        1.0,
    )?
    .levels
    .swap_remove(0);
    let grad = Grad::of(gray);
    let strength = (model.contrast as f32 * 0.35).max(3.0);
    let [cx, cy] = model.centre;
    let fits = |turn: f64| {
        let c = Candidate {
            x: cx,
            y: cy,
            turn,
            score: 0.0,
        };
        // Only the place may move: the turn is the question.
        let (x, y, _) = fit(&grad, &level, c, strength, true);
        // A fit that wanders far found something else.
        if (x - cx).hypot(y - cy) > 3.0 {
            return false;
        }
        exact_score(&grad, &level, x, y, turn, strength).0 >= SAME
    };
    if [30.0, 50.0, 75.0, 110.0, 140.0, 165.0]
        .into_iter()
        .all(fits)
    {
        return Ok(0);
    }
    if fits(90.0) && fits(180.0) {
        return Ok(4);
    }
    if fits(180.0) {
        return Ok(2);
    }
    Ok(1)
}

/// The share of the outline that must fit for a part turned to look the same.
const SAME: f64 = 0.9;

#[cfg(test)]
mod tests {
    use super::*;

    /// A filled polygon (corners in pixels), smoothed edges (4 × 4 samples a pixel).
    fn polygon(frame: &mut Frame, corners: &[[f64; 2]], color: [u8; 3]) {
        let inside = |x: f64, y: f64| {
            let mut odd = false;
            let n = corners.len();
            for i in 0..n {
                let (a, b) = (corners[i], corners[(i + 1) % n]);
                if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                {
                    odd = !odd;
                }
            }
            odd
        };
        let (x0, x1) = corners
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
        let (y0, y1) = corners
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        for py in (y0.floor().max(0.0) as u32)..=(y1.ceil() as u32).min(frame.height - 1) {
            for px in (x0.floor().max(0.0) as u32)..=(x1.ceil() as u32).min(frame.width - 1) {
                let mut hits = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let (x, y) = (
                            px as f64 - 0.375 + sx as f64 * 0.25,
                            py as f64 - 0.375 + sy as f64 * 0.25,
                        );
                        hits += inside(x, y) as u32;
                    }
                }
                if hits == 0 {
                    continue;
                }
                let under = frame.pixel(px, py);
                let mix = |k: usize| {
                    ((color[k] as u32 * hits + under[k] as u32 * (16 - hits)) / 16) as u8
                };
                frame.set(px, py, [mix(0), mix(1), mix(2)]);
            }
        }
    }

    /// An L: arms `long` and `short` pixels, `thick` wide, its box centred on (cx, cy),
    /// turned `turn` degrees counter-clockwise on screen.
    fn ell(cx: f64, cy: f64, turn: f64) -> Vec<[f64; 2]> {
        let (long, short, thick) = (60.0, 36.0, 14.0);
        let local = [
            [0.0, 0.0],
            [long, 0.0],
            [long, thick],
            [thick, thick],
            [thick, short],
            [0.0, short],
        ];
        let (s, c) = turn.to_radians().sin_cos();
        local
            .iter()
            .map(|p| {
                let (x, y) = (p[0] - long / 2.0, p[1] - short / 2.0);
                [cx + x * c + y * s, cy - x * s + y * c]
            })
            .collect()
    }

    fn noise(frame: &mut Frame) {
        for y in 0..frame.height {
            for x in 0..frame.width {
                let mut n = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
                n ^= n >> 15;
                n = n.wrapping_mul(0x2C1B_3C6D);
                n ^= n >> 12;
                let d = (n % 9) as i32 - 4;
                let p = frame.pixel(x, y);
                let ch = |v: u8| (v as i32 + d).clamp(0, 255) as u8;
                frame.set(x, y, [ch(p[0]), ch(p[1]), ch(p[2])]);
            }
        }
    }

    fn box_around(cx: f64, cy: f64, r: f64) -> Window {
        Window {
            x0: (cx - r) as u32,
            y0: (cy - r) as u32,
            x1: (cx + r) as u32,
            y1: (cy + r) as u32,
        }
    }

    fn taught(frame: &Frame, cx: f64, cy: f64) -> (Taught, Prepared) {
        let taught = teach(frame, box_around(cx, cy, 42.0), &[]).expect("taught");
        let prepared = Prepared::new(&taught.model, taught.model.pixel).expect("prepared");
        (taught, prepared)
    }

    #[test]
    fn the_pick_point_taught_on_an_arm_turns_with_the_part() {
        let mut sample = Frame::filled(200, 200, [150, 150, 150]);
        polygon(&mut sample, &ell(100.0, 100.0, 0.0), [70, 70, 70]);
        noise(&mut sample);
        let (mut taught, middle) = taught(&sample, 100.0, 100.0);
        // The corner where the arms meet, off the middle of the L's box (which is not on
        // the L at all).
        let corner = [-23.0, -11.0];
        let at = |c: [f64; 2]| {
            let k = taught.model.pixel;
            [
                taught.model.centre[0] + (100.0 + c[0] - taught.centre[0]) / k,
                taught.model.centre[1] + (100.0 + c[1] - taught.centre[1]) / k,
            ]
        };
        taught.model.pick = Some(at(corner));
        let model = Prepared::new(&taught.model, taught.model.pixel).expect("prepared");

        let truth = [
            (150.0, 120.0, 0.0),
            (330.0, 130.0, 72.0),
            (230.0, 300.0, -150.0),
        ];
        let mut frame = Frame::filled(460, 420, [150, 150, 150]);
        for &(x, y, turn) in &truth {
            polygon(&mut frame, &ell(x, y, turn), [70, 70, 70]);
        }
        noise(&mut frame);
        let found = search(&frame, Window::whole(&frame), &model, 0.7);
        assert_eq!(found.len(), truth.len(), "{found:?}");
        for &(x, y, turn) in &truth {
            let (s, c) = turn.to_radians().sin_cos();
            let [px, py] = corner;
            let want = [x + px * c + py * s, y - px * s + py * c];
            let picks: Vec<[f64; 2]> = found.iter().filter_map(|m| model.pick_at(m)).collect();
            let near = picks
                .iter()
                .map(|p| (p[0] - want[0]).hypot(p[1] - want[1]))
                .fold(f64::INFINITY, f64::min);
            assert!(
                near < 0.3,
                "{x},{y} turned {turn}: {near} px off, {picks:?}"
            );
        }
        // Without one, the part is picked at the middle of its box.
        assert!(found.iter().all(|m| middle.pick_at(m).is_none()));

        // A round part has no direction: its pick point stays in the middle.
        let round = ShapeModel {
            turns: 0,
            ..taught.model.clone()
        };
        let round = Prepared::new(&round, round.pixel).expect("prepared");
        assert!(found.iter().all(|m| round.pick_at(m).is_none()));
        // A point off the sample is refused.
        let off = ShapeModel {
            pick: Some([-40.0, 10.0]),
            ..taught.model.clone()
        };
        assert!(Prepared::new(&off, off.pixel).is_err());
    }

    #[test]
    fn an_l_is_found_turned_any_way_to_a_fraction_of_a_pixel() {
        let mut sample = Frame::filled(200, 200, [150, 150, 150]);
        polygon(&mut sample, &ell(100.0, 100.0, 0.0), [70, 70, 70]);
        noise(&mut sample);
        let (taught, model) = taught(&sample, 100.0, 100.0);
        assert_eq!(taught.model.turns, 1, "an L has a front and a back");
        assert!(
            (taught.centre[0] - 100.0).abs() < 0.6 && (taught.centre[1] - 100.0).abs() < 0.6,
            "{:?}",
            taught.centre
        );

        let truth = [
            (120.3, 140.7, 0.0),
            (300.0, 150.2, 37.5),
            (480.6, 130.0, 91.0),
            (140.0, 330.4, 180.0),
            (320.5, 340.0, -123.4),
            (500.0, 345.5, -60.0),
        ];
        let mut frame = Frame::filled(620, 460, [150, 150, 150]);
        for &(x, y, turn) in &truth {
            polygon(&mut frame, &ell(x, y, turn), [70, 70, 70]);
        }
        noise(&mut frame);
        let window = Window::whole(&frame);
        let found = search(&frame, window, &model, 0.7);
        assert_eq!(found.len(), truth.len(), "{found:?}");
        // Where the sample's box centre lies: the outline's centre was taught there.
        let (dx, dy) = (taught.centre[0] - 100.0, taught.centre[1] - 100.0);
        for &(x, y, turn) in &truth {
            let (s, c) = turn.to_radians().sin_cos();
            let (ex, ey) = (x + dx * c + dy * s, y - dx * s + dy * c);
            let m = found
                .iter()
                .find(|m| (m.u - ex).hypot(m.v - ey) < 5.0)
                .unwrap_or_else(|| panic!("{x},{y} not found: {found:?}"));
            assert!(
                (m.u - ex).hypot(m.v - ey) < 0.12,
                "{x},{y}: at {},{}",
                m.u,
                m.v
            );
            assert!(
                fold(m.turn - turn, 360.0).abs() < 0.15,
                "{x},{y}: turned {} not {turn}",
                m.turn
            );
            assert!(m.score > 0.9 && !m.cut, "{m:?}");
        }
    }

    #[test]
    fn the_light_may_change_and_the_part_may_be_the_colour_of_the_table() {
        // Taught dark on light; looked for faint (only 18 grey levels from the table, a third
        // of the contrast), and lighter than the table.
        let mut sample = Frame::filled(200, 200, [150, 150, 150]);
        polygon(&mut sample, &ell(100.0, 100.0, 0.0), [90, 90, 90]);
        noise(&mut sample);
        let (_, model) = taught(&sample, 100.0, 100.0);
        let mut frame = Frame::filled(400, 300, [120, 122, 118]);
        polygon(&mut frame, &ell(110.0, 150.0, 20.0), [102, 104, 100]);
        polygon(&mut frame, &ell(290.0, 150.0, -70.0), [140, 142, 138]);
        noise(&mut frame);
        let found = search(&frame, Window::whole(&frame), &model, 0.7);
        assert_eq!(found.len(), 2, "{found:?}");
        for (x, turn) in [(110.0, 20.0), (290.0, -70.0)] {
            let m = found
                .iter()
                .find(|m| (m.u - x).abs() < 12.0)
                .expect("found");
            assert!(fold(m.turn - turn, 360.0).abs() < 0.4, "{m:?}");
        }
    }

    #[test]
    fn a_part_partly_hidden_or_touching_another_is_still_found() {
        let mut sample = Frame::filled(200, 200, [150, 150, 150]);
        polygon(&mut sample, &ell(100.0, 100.0, 0.0), [70, 70, 70]);
        let (_, model) = taught(&sample, 100.0, 100.0);
        let mut frame = Frame::filled(420, 260, [150, 150, 150]);
        // Two Ls touching, and one with a quarter of it under a white card.
        polygon(&mut frame, &ell(90.0, 130.0, 10.0), [70, 70, 70]);
        polygon(&mut frame, &ell(140.0, 138.0, 190.0), [70, 70, 70]);
        polygon(&mut frame, &ell(320.0, 130.0, -30.0), [70, 70, 70]);
        polygon(
            &mut frame,
            &[[335.0, 60.0], [420.0, 60.0], [420.0, 200.0], [335.0, 200.0]],
            [235, 235, 235],
        );
        noise(&mut frame);
        let found = search(&frame, Window::whole(&frame), &model, 0.6);
        assert_eq!(found.len(), 3, "{found:?}");
        let hidden = found.iter().find(|m| m.u > 250.0).expect("the hidden one");
        assert!(fold(hidden.turn + 30.0, 360.0).abs() < 1.0, "{hidden:?}");
        assert!(hidden.score < 0.9);
    }

    #[test]
    fn a_bar_looks_the_same_after_half_a_turn_and_a_disc_always() {
        let mut frame = Frame::filled(300, 200, [40, 40, 40]);
        polygon(
            &mut frame,
            &[[40.0, 80.0], [120.0, 80.0], [120.0, 110.0], [40.0, 110.0]],
            [220, 220, 220],
        );
        let disc: Vec<[f64; 2]> = (0..64)
            .map(|i| {
                let a = i as f64 / 64.0 * std::f64::consts::TAU;
                [220.0 + 25.0 * a.cos(), 100.0 + 25.0 * a.sin()]
            })
            .collect();
        polygon(&mut frame, &disc, [220, 220, 220]);
        noise(&mut frame);
        let bar = teach(&frame, box_around(80.0, 95.0, 50.0), &[]).unwrap();
        assert_eq!(bar.model.turns, 2);
        assert!(
            bar.model.angle.abs() < 1.0
                && (bar.length - 80.0).abs() < 2.0
                && (bar.width - 30.0).abs() < 2.0,
            "{bar:?}"
        );
        let round = teach(&frame, box_around(220.0, 100.0, 36.0), &[]).unwrap();
        assert_eq!(round.model.turns, 0);
        let model = Prepared::new(&round.model, 1.0).unwrap();
        let found = search(&frame, Window::whole(&frame), &model, 0.7);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            (found[0].u - 220.0).abs() < 0.1 && (found[0].v - 100.0).abs() < 0.1,
            "{found:?}"
        );
    }

    #[test]
    fn what_is_ignored_is_not_part_of_the_outline() {
        // A mark on the table inside the box: left out, it is not looked for.
        let mut sample = Frame::filled(200, 200, [150, 150, 150]);
        polygon(&mut sample, &ell(90.0, 100.0, 0.0), [70, 70, 70]);
        polygon(
            &mut sample,
            &[
                [128.0, 125.0],
                [138.0, 125.0],
                [138.0, 135.0],
                [128.0, 135.0],
            ],
            [20, 20, 20],
        );
        let with = teach(&sample, box_around(100.0, 100.0, 42.0), &[]).unwrap();
        let ignore = [VisionRegion {
            x: 124.0,
            y: 121.0,
            width: 18.0,
            height: 18.0,
        }];
        let without = teach(&sample, box_around(100.0, 100.0, 42.0), &ignore).unwrap();
        assert!(without.edges.len() + 20 < with.edges.len());
        assert!(without
            .edges
            .iter()
            .all(|p| !(p[0] > 124.0 && p[1] > 121.0)));
        let model = Prepared::new(&without.model, 1.0).unwrap();
        let mut frame = Frame::filled(260, 200, [150, 150, 150]);
        polygon(&mut frame, &ell(130.0, 100.0, 45.0), [70, 70, 70]);
        let found = search(&frame, Window::whole(&frame), &model, 0.8);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].score > 0.95, "{found:?}");
    }

    #[test]
    fn a_larger_picture_finds_the_part_taught_on_a_smaller_one() {
        let mut sample = Frame::filled(200, 200, [150, 150, 150]);
        polygon(&mut sample, &ell(100.0, 100.0, 0.0), [70, 70, 70]);
        let (taught, _) = taught(&sample, 100.0, 100.0);
        // The same part twice as large: a camera at twice the resolution.
        let big: Vec<[f64; 2]> = ell(0.0, 0.0, 25.0)
            .iter()
            .map(|p| [300.0 + 2.0 * p[0], 260.0 + 2.0 * p[1]])
            .collect();
        let mut frame = Frame::filled(600, 500, [150, 150, 150]);
        polygon(&mut frame, &big, [70, 70, 70]);
        noise(&mut frame);
        let model = Prepared::new(&taught.model, 2.0).unwrap();
        let found = search(&frame, Window::whole(&frame), &model, 0.7);
        assert_eq!(found.len(), 1, "{found:?}");
        let (dx, dy) = (
            2.0 * (taught.centre[0] - 100.0),
            2.0 * (taught.centre[1] - 100.0),
        );
        let (s, c) = 25f64.to_radians().sin_cos();
        let (ex, ey) = (300.0 + dx * c + dy * s, 260.0 - dx * s + dy * c);
        assert!(
            (found[0].u - ex).hypot(found[0].v - ey) < 0.5,
            "{found:?} vs {ex},{ey}"
        );
        assert!(fold(found[0].turn - 25.0, 360.0).abs() < 0.3, "{found:?}");
    }

    #[test]
    fn an_empty_box_teaches_nothing_and_a_sample_survives_its_png() {
        let frame = Frame::filled(100, 100, [120, 120, 120]);
        assert!(teach(&frame, box_around(50.0, 50.0, 30.0), &[]).is_err());
        let gray = Gray {
            w: 3,
            h: 2,
            px: vec![0.0, 10.0, 20.0, 30.0, 250.0, 255.0],
        };
        assert_eq!(
            Gray::from_base64_png(&gray.to_base64_png().unwrap()).unwrap(),
            gray
        );
        assert!(Gray::from_base64_png("not a picture").is_err());
    }
}
