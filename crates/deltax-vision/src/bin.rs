//! Picking from a bin with a depth camera.
//!
//! - [`DepthMap`]: what a depth camera gives, how far each pixel's surface is along the
//!   camera's axis, with the lens that turns a pixel into a ray. From the practice bin, a
//!   16-bit depth picture file, or a 3D camera's own program (the Delta X 3D API).
//! - [`fit`]: where the camera sits on the robot, from three or more points touched with the
//!   tool and seen by the camera (a rigid fit, Horn's quaternion method).
//! - [`find`]: the parts on top of the pile, by the size of their top: the heights of the
//!   bin on a grid in the bin's own frame, split into surfaces at height steps, each surface
//!   that is a part's top and that nothing lies on, with where the tool takes it and whether
//!   it reaches it without touching the walls or a higher part. Highest first.
//! - [`Pile`]: the practice bin, a pile of boxes drawn as a depth camera sees it.

use crate::frame::Frame;
use deltax_contract::*;
use serde_json::Value;
use std::collections::VecDeque;

/// A depth picture.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthMap {
    pub width: u32,
    pub height: u32,
    /// Distance along the camera's axis, mm, row by row from the top; 0 where nothing was
    /// measured.
    pub depth: Vec<f32>,
    pub lens: DepthLens,
}

impl DepthMap {
    pub fn new(width: u32, height: u32, depth: Vec<f32>, lens: DepthLens) -> Result<Self> {
        if width == 0 || height == 0 || depth.len() != width as usize * height as usize {
            return Err(Error::invalid("the depth picture has the wrong size"));
        }
        check_lens(&lens)?;
        Ok(Self {
            width,
            height,
            depth,
            lens,
        })
    }

    /// The depth of pixel (u, v), mm; 0 where nothing was measured.
    pub fn at(&self, u: u32, v: u32) -> f32 {
        self.depth[v as usize * self.width as usize + u as usize]
    }

    /// The camera point of a pixel seen at depth `d`, mm.
    pub fn ray(&self, u: f64, v: f64, d: f64) -> [f64; 3] {
        let l = &self.lens;
        [(u - l.cx) * d / l.fx, (v - l.cy) * d / l.fy, d]
    }

    /// The pixel a camera point shows at.
    pub fn pixel(&self, p: [f64; 3]) -> [f64; 2] {
        let l = &self.lens;
        let z = p[2].max(1e-6);
        [p[0] / z * l.fx + l.cx, p[1] / z * l.fy + l.cy]
    }

    /// The camera point at pixel (u, v), mm: the middle depth around it (5 × 5 pixels), so
    /// one wrong pixel does not move it. `None` when nothing was measured there.
    pub fn point(&self, u: f64, v: f64) -> Option<[f64; 3]> {
        let (cu, cv) = (u.round() as i64, v.round() as i64);
        let mut near: Vec<f32> = Vec::with_capacity(25);
        for y in cv - 2..=cv + 2 {
            for x in cu - 2..=cu + 2 {
                if x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height {
                    let d = self.at(x as u32, y as u32);
                    if d > 0.0 {
                        near.push(d);
                    }
                }
            }
        }
        if near.len() < 5 {
            return None;
        }
        near.sort_by(f32::total_cmp);
        Some(self.ray(u, v, near[near.len() / 2] as f64))
    }

    /// A 16-bit grey depth picture (PNG), each unit `lens.mm_per_unit` mm.
    pub fn decode_png(bytes: &[u8], lens: DepthLens) -> Result<Self> {
        check_lens(&lens)?;
        let picture = image::load_from_memory(bytes)
            .map_err(|e| Error::invalid(format!("not a depth picture the app can read: {e}")))?;
        let gray = match picture {
            image::DynamicImage::ImageLuma16(g) => g,
            _ => {
                return Err(Error::invalid(
                    "a depth picture is a 16-bit grey PNG (each unit a depth); this picture has colours or 8 bits",
                ))
            }
        };
        let (width, height) = gray.dimensions();
        let depth = gray
            .into_raw()
            .into_iter()
            .map(|d| (d as f64 * lens.mm_per_unit) as f32)
            .collect();
        Self::new(width, height, depth, lens)
    }

    /// The depth picture as a 16-bit grey PNG, each unit `lens.mm_per_unit` mm.
    pub fn encode_png(&self) -> Result<Vec<u8>> {
        let units: Vec<u16> = self
            .depth
            .iter()
            .map(|&d| {
                (d as f64 / self.lens.mm_per_unit)
                    .round()
                    .clamp(0.0, 65535.0) as u16
            })
            .collect();
        let gray =
            image::ImageBuffer::<image::Luma<u16>, _>::from_raw(self.width, self.height, units)
                .ok_or_else(|| Error::internal("depth picture size"))?;
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma16(gray)
            .write_to(&mut out, image::ImageFormat::Png)
            .map_err(|e| Error::internal(format!("depth picture: {e}")))?;
        Ok(out.into_inner())
    }

    /// The answer of a 3D camera's program (Delta X 3D API, `GET /depth`): `width`,
    /// `height`, the lens `fx`, `fy`, `cx`, `cy`, `mmPerUnit` (1 when left out) and `depth`,
    /// the base64 of the little-endian 16-bit depths, row by row from the top.
    pub fn from_api(answer: &Value) -> Result<Self> {
        use base64::Engine as _;
        let num = |key: &str| answer.get(key).and_then(Value::as_f64);
        let need = |key: &str| {
            num(key).ok_or_else(|| {
                Error::invalid(format!(
                    "the 3D camera's answer has no \"{key}\" (Delta X 3D API: width, height, fx, fy, cx, cy, depth)"
                ))
            })
        };
        let (width, height) = (need("width")? as u32, need("height")? as u32);
        let lens = DepthLens {
            fx: need("fx")?,
            fy: need("fy")?,
            cx: need("cx")?,
            cy: need("cy")?,
            mm_per_unit: num("mmPerUnit").unwrap_or(1.0),
        };
        let text = answer.get("depth").and_then(Value::as_str).ok_or_else(|| {
            Error::invalid("the 3D camera's answer has no \"depth\" (base64 of 16-bit depths)")
        })?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .map_err(|_| Error::invalid("the 3D camera's \"depth\" is not base64"))?;
        if bytes.len() != width as usize * height as usize * 2 {
            return Err(Error::invalid(format!(
                "the 3D camera sent {} bytes of depth for {width} × {height} pixels ({} expected)",
                bytes.len(),
                width as usize * height as usize * 2
            )));
        }
        let depth = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| (u16::from_le_bytes(*b) as f64 * lens.mm_per_unit) as f32)
            .collect();
        Self::new(width, height, depth, lens)
    }

    /// The depth picture to look at: near surfaces light and warm, far ones dark and cold,
    /// nothing measured black.
    pub fn picture(&self) -> Frame {
        let mut known: Vec<f32> = self.depth.iter().copied().filter(|&d| d > 0.0).collect();
        let mut frame = Frame::filled(self.width, self.height, [0, 0, 0]);
        if known.is_empty() {
            return frame;
        }
        known.sort_by(f32::total_cmp);
        let near = known[known.len() / 100] as f64;
        let far = known[known.len() - 1 - known.len() / 100] as f64;
        let span = (far - near).max(1.0);
        for (i, &d) in self.depth.iter().enumerate() {
            if d <= 0.0 {
                continue;
            }
            let t = (1.0 - (d as f64 - near) / span).clamp(0.0, 1.0);
            frame.rgb[i * 3..i * 3 + 3].copy_from_slice(&heat(t));
        }
        frame
    }
}

/// Dark blue (0) through teal and green to yellow (1).
fn heat(t: f64) -> [u8; 3] {
    const STOPS: [[f64; 3]; 5] = [
        [20.0, 24.0, 64.0],
        [24.0, 92.0, 140.0],
        [32.0, 160.0, 140.0],
        [150.0, 210.0, 80.0],
        [250.0, 236.0, 120.0],
    ];
    let x = t * (STOPS.len() - 1) as f64;
    let i = (x.floor() as usize).min(STOPS.len() - 2);
    let f = x - i as f64;
    let mut c = [0u8; 3];
    for k in 0..3 {
        c[k] = (STOPS[i][k] + (STOPS[i + 1][k] - STOPS[i][k]) * f).round() as u8;
    }
    c
}

fn check_lens(lens: &DepthLens) -> Result<()> {
    let ok = |v: f64| v.is_finite() && v > 0.0;
    let good = ok(lens.fx)
        && ok(lens.fy)
        && lens.cx.is_finite()
        && lens.cy.is_finite()
        && ok(lens.mm_per_unit);
    if !good {
        return Err(Error::invalid(
            "Give the depth camera's lens: fx and fy (pixels, more than 0), cx and cy (pixels), and the mm in one unit of depth.",
        ));
    }
    Ok(())
}

// ───────────────────────────── calibration ─────────────────────────────

/// A robot point from a camera point.
pub fn to_robot(fit: &DepthFit, c: [f64; 3]) -> [f64; 3] {
    let r = &fit.rotation;
    let t = fit.translation;
    [
        r[0][0] * c[0] + r[0][1] * c[1] + r[0][2] * c[2] + t[0],
        r[1][0] * c[0] + r[1][1] * c[1] + r[1][2] * c[2] + t[1],
        r[2][0] * c[0] + r[2][1] * c[1] + r[2][2] * c[2] + t[2],
    ]
}

/// A camera point from a robot point.
pub fn to_camera(fit: &DepthFit, p: [f64; 3]) -> [f64; 3] {
    let r = &fit.rotation;
    let d = [
        p[0] - fit.translation[0],
        p[1] - fit.translation[1],
        p[2] - fit.translation[2],
    ];
    [
        r[0][0] * d[0] + r[1][0] * d[1] + r[2][0] * d[2],
        r[0][1] * d[0] + r[1][1] * d[1] + r[2][1] * d[2],
        r[0][2] * d[0] + r[1][2] * d[1] + r[2][2] * d[2],
    ]
}

/// Where the depth camera sits on the robot, from points seen by the camera and touched with
/// the tool: three at least, not in one line, a few cm apart (the more and the further apart,
/// the better).
pub fn fit(points: &[DepthPoint]) -> Result<DepthFit> {
    if points.len() < 3 {
        return Err(Error::invalid(
            "Touch three points or more with the tool to calibrate the depth camera.",
        ));
    }
    let n = points.len() as f64;
    let mean = |f: &dyn Fn(&DepthPoint) -> [f64; 3]| {
        let mut m = [0.0; 3];
        for p in points {
            let q = f(p);
            for k in 0..3 {
                m[k] += q[k] / n;
            }
        }
        m
    };
    let (cm, rm) = (mean(&|p| p.camera), mean(&|p| p.robot));
    // The points must span a triangle, on both sides.
    let spread = |f: &dyn Fn(&DepthPoint) -> [f64; 3], m: [f64; 3]| {
        let mut best: f64 = 0.0;
        for a in points {
            for b in points {
                let (u, v) = (sub(f(a), m), sub(f(b), m));
                best = best.max(norm(cross(u, v)));
            }
        }
        best
    };
    if spread(&|p| p.camera, cm) < 100.0 || spread(&|p| p.robot, rm) < 100.0 {
        return Err(Error::invalid(
            "The points touched are in one line or too close together: touch three points or more a few cm apart, not in a line.",
        ));
    }
    let mut s = [[0.0f64; 3]; 3];
    for p in points {
        let (c, r) = (sub(p.camera, cm), sub(p.robot, rm));
        for a in 0..3 {
            for b in 0..3 {
                s[a][b] += c[a] * r[b];
            }
        }
    }
    let (sxx, sxy, sxz) = (s[0][0], s[0][1], s[0][2]);
    let (syx, syy, syz) = (s[1][0], s[1][1], s[1][2]);
    let (szx, szy, szz) = (s[2][0], s[2][1], s[2][2]);
    let m = [
        [sxx + syy + szz, syz - szy, szx - sxz, sxy - syx],
        [syz - szy, sxx - syy - szz, sxy + syx, szx + sxz],
        [szx - sxz, sxy + syx, -sxx + syy - szz, syz + szy],
        [sxy - syx, szx + sxz, syz + szy, -sxx - syy + szz],
    ];
    let q = largest_eigenvector(m);
    let (w, x, y, z) = (q[0], q[1], q[2], q[3]);
    let rotation = [
        [
            w * w + x * x - y * y - z * z,
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            w * w - x * x + y * y - z * z,
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            w * w - x * x - y * y + z * z,
        ],
    ];
    let mut fitted = DepthFit {
        rotation,
        translation: [0.0; 3],
        rms_mm: 0.0,
    };
    let turned = to_robot(&fitted, cm);
    fitted.translation = sub(rm, turned);
    let squares: f64 = points
        .iter()
        .map(|p| norm(sub(to_robot(&fitted, p.camera), p.robot)).powi(2))
        .sum();
    fitted.rms_mm = (squares / n).sqrt();
    Ok(fitted)
}

/// The unit eigenvector of the largest eigenvalue of a symmetric 4 × 4 matrix (Jacobi).
fn largest_eigenvector(mut a: [[f64; 4]; 4]) -> [f64; 4] {
    let mut v = [[0.0f64; 4]; 4];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..64 {
        let off: f64 = (0..4)
            .flat_map(|i| (0..4).filter(move |&j| j != i).map(move |j| (i, j)))
            .map(|(i, j)| a[i][j] * a[i][j])
            .sum();
        if off < 1e-22 {
            break;
        }
        for p in 0..3 {
            for q in p + 1..4 {
                if a[p][q].abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for row in a.iter_mut() {
                    let (akp, akq) = (row[p], row[q]);
                    row[p] = c * akp - s * akq;
                    row[q] = s * akp + c * akq;
                }
                let (rp, rq) = (a[p], a[q]);
                for (k, (apk, aqk)) in rp.into_iter().zip(rq).enumerate() {
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for row in v.iter_mut() {
                    let (vkp, vkq) = (row[p], row[q]);
                    row[p] = c * vkp - s * vkq;
                    row[q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let best = (0..4)
        .max_by(|&i, &j| a[i][i].total_cmp(&a[j][j]))
        .unwrap_or(0);
    let mut q = [v[0][best], v[1][best], v[2][best], v[3][best]];
    let len = q.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
    for x in &mut q {
        *x /= len;
    }
    q
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

// ───────────────────────────── finding parts ─────────────────────────────

/// Size of a cell of the height grid, mm.
const CELL_MM: f64 = 1.0;
/// Share of a surface's edge that may border something higher before it counts as covered.
const COVERED_SHARE: f64 = 0.03;

/// The heights of the bin's inside on a grid in the bin's frame: `a` along its length (its
/// `angle`), `b` across, from one corner.
struct Heights {
    na: usize,
    nb: usize,
    z: Vec<f64>,
    /// Every point measured inside the bin: its cell and where it is (a, b, z).
    samples: Vec<(usize, [f64; 3])>,
}

impl Heights {
    fn of(depth: &DepthMap, bin: &BinPick, fit: &DepthFit) -> Self {
        let na = (bin.length / CELL_MM).ceil().max(1.0) as usize;
        let nb = (bin.width / CELL_MM).ceil().max(1.0) as usize;
        let mut z = vec![f64::NAN; na * nb];
        let mut samples = Vec::new();
        let (s, c) = bin.angle.to_radians().sin_cos();
        for v in 0..depth.height {
            for u in 0..depth.width {
                let d = depth.at(u, v);
                if d <= 0.0 {
                    continue;
                }
                let p = to_robot(fit, depth.ray(u as f64, v as f64, d as f64));
                let (dx, dy) = (p[0] - bin.x, p[1] - bin.y);
                let a = dx * c + dy * s + bin.length / 2.0;
                let b = -dx * s + dy * c + bin.width / 2.0;
                if a < 0.0 || b < 0.0 || a >= bin.length || b >= bin.width {
                    continue;
                }
                let i = (b / CELL_MM) as usize * na + (a / CELL_MM) as usize;
                if i < z.len() {
                    if z[i].is_nan() || z[i] < p[2] {
                        z[i] = p[2];
                    }
                    samples.push((i, [a, b, p[2]]));
                }
            }
        }
        // Cells the camera did not see (beside a tall part, seen at a slant) take the lowest
        // height around them: what is hidden is the lower surface.
        for _ in 0..8 {
            let before = z.clone();
            let mut left = false;
            for i in 0..z.len() {
                if !before[i].is_nan() {
                    continue;
                }
                let low = neighbours(i, na, nb)
                    .map(|j| before[j])
                    .filter(|h| !h.is_nan())
                    .fold(f64::NAN, f64::min);
                if low.is_nan() {
                    left = true;
                } else {
                    z[i] = low;
                }
            }
            if !left {
                break;
            }
        }
        Self { na, nb, z, samples }
    }

    fn robot(&self, bin: &BinPick, a: f64, b: f64) -> [f64; 2] {
        let (s, c) = bin.angle.to_radians().sin_cos();
        let (la, lb) = (a - bin.length / 2.0, b - bin.width / 2.0);
        [bin.x + la * c - lb * s, bin.y + la * s + lb * c]
    }
}

fn neighbours(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    [
        (x > 0).then(|| i - 1),
        (x + 1 < w).then(|| i + 1),
        (y > 0).then(|| i - w),
        (y + 1 < h).then(|| i + w),
    ]
    .into_iter()
    .flatten()
}

/// The parts on top of the pile in the bin, highest first: each surface of the bin's
/// heights that has the size of a part's top (`Finder::Top` parts, by `size_mm` and
/// `tolerance`), picked at its middle. A surface something higher lies on is `Covered`; one
/// the tool cannot reach without touching a wall or a higher part is `OutOfReach`.
pub fn find(
    depth: &DepthMap,
    bin: &BinPick,
    fit: &DepthFit,
    parts: &[VisionPart],
) -> Vec<FoundPart> {
    let tops: Vec<&VisionPart> = parts
        .iter()
        .filter(|p| p.enabled && matches!(p.finder, Finder::Top) && p.size_mm.is_some())
        .collect();
    if tops.is_empty() || bin.length <= 0.0 || bin.width <= 0.0 {
        return Vec::new();
    }
    let smallest = tops
        .iter()
        .filter_map(|p| p.size_mm)
        .map(|[w, l]| w * l)
        .fold(f64::INFINITY, f64::min);
    let grid = Heights::of(depth, bin, fit);
    let (na, nb) = (grid.na, grid.nb);
    let step = bin.step.max(0.5);
    // Neighbouring cells of one top differ little (a flat or gently tilted top); the side of
    // a part, seen at a slant, drops more from cell to cell and stays out of its top.
    let link = (0.3 * step).clamp(0.8, 2.0);
    let mut label = vec![usize::MAX; na * nb];
    let mut found = Vec::new();
    let mut queue = VecDeque::new();
    let mut cells = Vec::new();
    for start in 0..na * nb {
        if label[start] != usize::MAX || grid.z[start].is_nan() {
            continue;
        }
        let id = start;
        label[start] = id;
        queue.push_back(start);
        cells.clear();
        while let Some(i) = queue.pop_front() {
            cells.push(i);
            for j in neighbours(i, na, nb) {
                if label[j] == usize::MAX
                    && !grid.z[j].is_nan()
                    && (grid.z[j] - grid.z[i]).abs() < link
                {
                    label[j] = id;
                    queue.push_back(j);
                }
            }
        }
        let area = cells.len() as f64 * CELL_MM * CELL_MM;
        if area < 0.3 * smallest {
            continue;
        }
        let mut heights: Vec<f64> = cells.iter().map(|&i| grid.z[i]).collect();
        heights.sort_by(f64::total_cmp);
        // The floor of the bin is no part.
        if heights[heights.len() / 2] < bin.floor_z + step / 2.0 {
            continue;
        }
        // Its top is a plane, level or tilted: fitted on the points of the top themselves,
        // not on the cells (a cell across its edge would make it look bigger), without the
        // points of a side seen at a slant.
        let own: Vec<(usize, [f64; 3])> = grid
            .samples
            .iter()
            .filter(|(i, _)| label[*i] == id)
            .copied()
            .collect();
        let xyz: Vec<[f64; 3]> = own.iter().map(|(_, p)| *p).collect();
        let Some(plane) = Plane::fit(&xyz, link) else {
            continue;
        };
        let on_plane = |p: &[f64; 3]| (p[2] - plane.at(p[0], p[1])).abs() <= plane.band;
        let points: Vec<[f64; 2]> = xyz
            .iter()
            .filter(|p| on_plane(p))
            .map(|p| [p[0], p[1]])
            .collect();
        if points.len() < 3 {
            continue;
        }
        // The cells of the top itself: a side seen at a slant that joins it without a step
        // (the raised end of a tilted part) is flooded with it but is not its top.
        let mut top_cells: Vec<usize> = own
            .iter()
            .filter(|(_, p)| on_plane(p))
            .map(|(i, _)| *i)
            .collect();
        top_cells.sort_unstable();
        top_cells.dedup();
        let middle_z = plane.at(
            points.iter().map(|p| p[0]).sum::<f64>() / points.len().max(1) as f64,
            points.iter().map(|p| p[1]).sum::<f64>() / points.len().max(1) as f64,
        );
        let pad = to_camera(fit, [bin.x, bin.y, middle_z])[2] / depth.lens.fx;
        let surface = Surface::on(&points, pad, &plane);
        let top = plane.at(surface.a, surface.b);
        // Seen from above a tilted top looks smaller than it is.
        let area = top_cells.len() as f64 * CELL_MM * CELL_MM / plane.cos();
        // Something higher than its top along its edge lies on it.
        let mut edge = 0usize;
        let mut under = 0usize;
        for &i in &cells {
            let mut border = false;
            let mut higher = false;
            for j in neighbours(i, na, nb) {
                if label[j] != id {
                    border = true;
                    let (a, b) = (
                        ((j % na) as f64 + 0.5) * CELL_MM,
                        ((j / na) as f64 + 0.5) * CELL_MM,
                    );
                    if grid.z[j] > plane.at(a, b) + step {
                        higher = true;
                    }
                }
            }
            edge += border as usize;
            under += higher as usize;
        }
        let covered = under as f64 > COVERED_SHARE * edge.max(1) as f64;
        let fits = |p: &VisionPart| {
            let [w, l] = p.size_mm.unwrap_or_default();
            let tol = p.tolerance.max(0.01);
            (surface.length / l - 1.0).abs() <= tol
                && (surface.width / w - 1.0).abs() <= tol
                && (area / (w * l) - 1.0).abs() <= tol
        };
        let Some(part) = tops.iter().find(|p| fits(p)) else {
            if covered {
                // A part partly under another: shown, not taken.
                if let Some(part) = tops.first() {
                    found.push(make(
                        part,
                        &surface,
                        &plane,
                        top,
                        bin,
                        fit,
                        depth,
                        &grid,
                        Some(Unclear::Covered),
                    ));
                }
            } else if let Some(part) = tops.iter().find(|p| {
                let [w, l] = p.size_mm.unwrap_or_default();
                area > (1.0 + p.tolerance.max(0.01)) * w * l
            }) {
                found.push(make(
                    part,
                    &surface,
                    &plane,
                    top,
                    bin,
                    fit,
                    depth,
                    &grid,
                    Some(Unclear::TooBig),
                ));
            }
            continue;
        };
        let unclear = if covered {
            Some(Unclear::Covered)
        } else if !reaches(&grid, &label, id, &surface, top, bin) {
            Some(Unclear::OutOfReach)
        } else if bin.max_tilt.is_some_and(|most| plane.tilt() > most) {
            Some(Unclear::Tilted)
        } else {
            None
        };
        found.push(make(
            part, &surface, &plane, top, bin, fit, depth, &grid, unclear,
        ));
    }
    found.sort_by(|a, b| {
        (a.unclear.is_some(), -a.z.unwrap_or(0.0))
            .partial_cmp(&(b.unclear.is_some(), -b.z.unwrap_or(0.0)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    found
}

/// The plane of a part's top in the bin's frame: z = p·a + q·b + r.
struct Plane {
    p: f64,
    q: f64,
    r: f64,
    /// How far a point of the top may be from it, mm: what it was last fitted on.
    band: f64,
}

/// Planes through three points tried to seed a top's plane.
const PLANE_TRIES: usize = 200;

impl Plane {
    /// The plane most of `points` (a, b, z) lie on: seeded by the plane through three of
    /// them that has the most points within half of `near` (a side seen at a slant may join
    /// the top at a crease, with no step to cut it off), then fitted by least squares on the
    /// points near it, within `near` or three of their spreads, four times.
    fn fit(points: &[[f64; 3]], near: f64) -> Option<Self> {
        if points.len() < 3 {
            return None;
        }
        let seed_band = 0.5 * near;
        // Counted on a thousand points at most: enough to tell the top from a side.
        let stride = (points.len() / 1000).max(1);
        let mut rng = 0x9e37_79b9_7f4a_7c15_u64 ^ points.len() as u64;
        let mut pick = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            points[(rng % points.len() as u64) as usize]
        };
        let mut best: Option<(usize, Self)> = None;
        for _ in 0..PLANE_TRIES {
            let (a, b, c) = (pick(), pick(), pick());
            let n = cross(sub(b, a), sub(c, a));
            // n[2] is twice the area of the three seen from above: too close or in a line.
            if n[2].abs() < 20.0 {
                continue;
            }
            let (p, q) = (-n[0] / n[2], -n[1] / n[2]);
            let plane = Self {
                p,
                q,
                r: a[2] - p * a[0] - q * a[1],
                band: seed_band,
            };
            // Steeper than 70°: the side of a part, not a top a tool takes.
            if plane.slope() > 2.75 {
                continue;
            }
            let count = points
                .iter()
                .step_by(stride)
                .filter(|x| (x[2] - plane.at(x[0], x[1])).abs() <= seed_band)
                .count();
            if best.as_ref().is_none_or(|(most, _)| count > *most) {
                best = Some((count, plane));
            }
        }
        let mut keep: Vec<bool> = match &best {
            Some((_, seed)) => points
                .iter()
                .map(|x| (x[2] - seed.at(x[0], x[1])).abs() <= seed_band)
                .collect(),
            None => vec![true; points.len()],
        };
        let mut plane = None;
        for _ in 0..4 {
            let kept: Vec<&[f64; 3]> = points
                .iter()
                .zip(&keep)
                .filter(|(_, k)| **k)
                .map(|(p, _)| p)
                .collect();
            if kept.len() < 3 {
                break;
            }
            // Centred, so a bin far from the origin solves as well as one at it.
            let n = kept.len() as f64;
            let (ma, mb, mz) = kept.iter().fold((0.0, 0.0, 0.0), |s, p| {
                (s.0 + p[0] / n, s.1 + p[1] / n, s.2 + p[2] / n)
            });
            let (mut saa, mut sab, mut sbb, mut saz, mut sbz) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for p in &kept {
                let (a, b, z) = (p[0] - ma, p[1] - mb, p[2] - mz);
                saa += a * a;
                sab += a * b;
                sbb += b * b;
                saz += a * z;
                sbz += b * z;
            }
            let det = saa * sbb - sab * sab;
            if det.abs() < 1e-9 {
                break;
            }
            let pp = (saz * sbb - sbz * sab) / det;
            let qq = (sbz * saa - saz * sab) / det;
            let mut fitted = Self {
                p: pp,
                q: qq,
                r: mz - pp * ma - qq * mb,
                band: near,
            };
            let off: Vec<f64> = points
                .iter()
                .map(|x| (x[2] - fitted.at(x[0], x[1])).abs())
                .collect();
            let mut sorted: Vec<f64> = off
                .iter()
                .zip(&keep)
                .filter(|(_, k)| **k)
                .map(|(o, _)| *o)
                .collect();
            sorted.sort_by(f64::total_cmp);
            let spread = 1.4826 * sorted[sorted.len() / 2];
            let limit = near.min((3.0 * spread).max(0.3));
            keep = off.iter().map(|o| *o <= limit).collect();
            fitted.band = limit;
            plane = Some(fitted);
        }
        plane
    }

    fn at(&self, a: f64, b: f64) -> f64 {
        self.p * a + self.q * b + self.r
    }

    /// How steep it is: the rise per mm across the level.
    fn slope(&self) -> f64 {
        self.p.hypot(self.q)
    }

    /// Its tilt from level, degrees.
    fn tilt(&self) -> f64 {
        self.slope().atan().to_degrees()
    }

    fn cos(&self) -> f64 {
        1.0 / (1.0 + self.slope().powi(2)).sqrt()
    }

    /// The way its top faces, degrees in the bin's frame: downhill.
    fn lean(&self) -> f64 {
        (-self.q).atan2(-self.p).to_degrees()
    }

    /// A point of the level (a, b) moved as if the plane were laid flat: stretched along its
    /// slope by `k` (`1 / cos` to lay it flat, `cos` to stand it up again).
    fn stretched(&self, [a, b]: [f64; 2], k: f64) -> [f64; 2] {
        let s = self.slope();
        if s < 1e-6 {
            return [a, b];
        }
        let (ea, eb) = (self.p / s, self.q / s);
        let along = a * ea + b * eb;
        [a + ea * along * (k - 1.0), b + eb * along * (k - 1.0)]
    }
}

/// A surface of the height grid: its middle, the way it lies and its size, in the bin's frame.
struct Surface {
    a: f64,
    b: f64,
    /// Direction of its long side from the bin's length, degrees.
    turn: f64,
    length: f64,
    width: f64,
}

impl Surface {
    /// From the points of a top (a, b) on `plane`, measured as laid flat: its size is the
    /// top's own, its middle and its turn as seen from above.
    fn on(points: &[[f64; 2]], pad: f64, plane: &Plane) -> Self {
        let k = 1.0 / plane.cos();
        let flat: Vec<[f64; 2]> = points.iter().map(|&p| plane.stretched(p, k)).collect();
        let mut s = Self::of(&flat, pad);
        [s.a, s.b] = plane.stretched([s.a, s.b], 1.0 / k);
        let (sin, cos) = s.turn.to_radians().sin_cos();
        let way = plane.stretched([cos, sin], 1.0 / k);
        s.turn = way[1].atan2(way[0]).to_degrees();
        s
    }

    /// From the points of a top (a, b), each standing for `pad` mm around it.
    fn of(points: &[[f64; 2]], pad: f64) -> Self {
        let n = points.len().max(1) as f64;
        let (mut ma, mut mb) = (0.0, 0.0);
        for &[a, b] in points {
            ma += a / n;
            mb += b / n;
        }
        let (mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0);
        for &[a, b] in points {
            let (da, db) = (a - ma, b - mb);
            saa += da * da;
            sbb += db * db;
            sab += da * db;
        }
        let theta = 0.5 * (2.0 * sab).atan2(saa - sbb);
        let (s, c) = theta.sin_cos();
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for &[a, b] in points {
            let (da, db) = (a - ma, b - mb);
            let along = da * c + db * s;
            let across = -da * s + db * c;
            lo = [lo[0].min(along), lo[1].min(across)];
            hi = [hi[0].max(along), hi[1].max(across)];
        }
        let length = hi[0] - lo[0] + pad;
        let width = hi[1] - lo[1] + pad;
        // The middle of its box (a part's top seen whole is its own box).
        let (ca, cb) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
        let (a, b) = (ma + ca * c - cb * s, mb + ca * s + cb * c);
        if width > length {
            Self {
                a,
                b,
                turn: theta.to_degrees() + 90.0,
                length: width,
                width: length,
            }
        } else {
            Self {
                a,
                b,
                turn: theta.to_degrees(),
                length,
                width,
            }
        }
    }
}

/// The tool, coming straight down onto the middle of the surface, clears the walls and every
/// higher thing around.
fn reaches(
    grid: &Heights,
    label: &[usize],
    id: usize,
    s: &Surface,
    top: f64,
    bin: &BinPick,
) -> bool {
    let keep = bin.tool_radius.max(0.0) + bin.clearance.max(0.0);
    if s.a < keep || s.b < keep || s.a > bin.length - keep || s.b > bin.width - keep {
        return false;
    }
    let r = (keep / CELL_MM).ceil() as i64;
    let (ca, cb) = ((s.a / CELL_MM) as i64, (s.b / CELL_MM) as i64);
    for db in -r..=r {
        for da in -r..=r {
            let (a, b) = (ca + da, cb + db);
            if a < 0 || b < 0 || a >= grid.na as i64 || b >= grid.nb as i64 {
                continue;
            }
            let (pa, pb) = ((a as f64 + 0.5) * CELL_MM, (b as f64 + 0.5) * CELL_MM);
            if (pa - s.a).hypot(pb - s.b) > keep {
                continue;
            }
            let i = b as usize * grid.na + a as usize;
            if label[i] != id && grid.z[i] > top + bin.step.max(0.5) / 2.0 {
                return false;
            }
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn make(
    part: &VisionPart,
    s: &Surface,
    plane: &Plane,
    top: f64,
    bin: &BinPick,
    fit: &DepthFit,
    depth: &DepthMap,
    grid: &Heights,
    unclear: Option<Unclear>,
) -> FoundPart {
    let [x, y] = grid.robot(bin, s.a, s.b);
    let camera = to_camera(fit, [x, y, top]);
    let [u, v] = depth.pixel(camera);
    // Pixels per mm at the part, for its outline on the picture.
    let px = depth.lens.fx / camera[2].max(1.0);
    let turn = bin.angle + s.turn;
    let angle = (turn + 90.0).rem_euclid(180.0) - 90.0;
    // On the picture: the robot direction of the part seen through the camera.
    let ahead = to_camera(
        fit,
        [
            x + angle.to_radians().cos(),
            y + angle.to_radians().sin(),
            top,
        ],
    );
    let [au, av] = depth.pixel(ahead);
    let image_angle = (-(av - v)).atan2(au - u).to_degrees();
    let [w, l] = part.size_mm.unwrap_or([s.width, s.length]);
    let score = 1.0 - ((s.length / l - 1.0).abs().max((s.width / w - 1.0).abs())).min(1.0);
    FoundPart {
        part: part.id,
        name: part.name.clone(),
        u,
        v,
        width: s.width * px,
        length: s.length * px,
        angle: Some(image_angle),
        angle_period: Some(180.0),
        score,
        confidence: 1.0,
        unclear,
        x: Some(x),
        y: Some(y),
        z: Some(top),
        tilt: Some((plane.tilt() * 100.0).round() / 100.0),
        lean: Some(if plane.tilt() < 0.5 {
            0.0
        } else {
            ((bin.angle + plane.lean() + 180.0).rem_euclid(360.0) - 180.0).round()
        }),
        width_mm: Some(s.width),
        length_mm: Some(s.length),
        angle_robot: Some(angle),
        ..FoundPart::default()
    }
}

// ───────────────────────────── the practice bin ─────────────────────────────

/// A box of the practice pile: its top's middle, its turn and its size, mm, and how far its
/// top is tilted (its end along `angle` raised).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PileBox {
    pub x: f64,
    pub y: f64,
    /// Its top.
    pub z: f64,
    /// Direction of its long side, degrees from robot X: uphill when it is tilted.
    pub angle: f64,
    pub length: f64,
    pub width: f64,
    pub height: f64,
    /// Degrees from level; 0 lying flat.
    pub tilt: f64,
}

impl PileBox {
    /// Its long side as seen from above.
    fn seen_length(&self) -> f64 {
        self.length * self.tilt.to_radians().cos()
    }

    /// The robot direction its top faces, degrees from robot X (downhill); 0 lying flat.
    pub fn lean(&self) -> f64 {
        if self.tilt.abs() < 1e-9 {
            0.0
        } else {
            (self.angle + 360.0).rem_euclid(360.0) - 180.0
        }
    }

    fn contains(&self, x: f64, y: f64, margin: f64) -> bool {
        let (s, c) = self.angle.to_radians().sin_cos();
        let (dx, dy) = (x - self.x, y - self.y);
        (dx * c + dy * s).abs() <= self.seen_length() / 2.0 + margin
            && (-dx * s + dy * c).abs() <= self.width / 2.0 + margin
    }

    /// Points spread over its top as seen from above.
    fn footprint(&self, n: usize) -> Vec<[f64; 2]> {
        let (s, c) = self.angle.to_radians().sin_cos();
        let mut out = Vec::with_capacity(n * n);
        for i in 0..n {
            for j in 0..n {
                let a = (i as f64 / (n - 1) as f64 - 0.5) * self.seen_length();
                let b = (j as f64 / (n - 1) as f64 - 0.5) * self.width;
                out.push([self.x + a * c - b * s, self.y + a * s + b * c]);
            }
        }
        out
    }
}

/// A solid in the practice scene: a box, turned about Z and tilted.
#[derive(Clone, Copy)]
struct Solid {
    /// Its middle.
    centre: [f64; 3],
    /// Its own axes: along its length, across, and up from its bottom.
    axes: [[f64; 3]; 3],
    half: [f64; 3],
}

impl Solid {
    /// A box turned `angle` about Z, between two heights.
    fn level(x: f64, y: f64, angle: f64, half: [f64; 2], z0: f64, z1: f64) -> Self {
        Self::tilted(
            x,
            y,
            angle,
            0.0,
            [half[0], half[1], (z1 - z0) / 2.0],
            (z0 + z1) / 2.0,
        )
    }

    /// A box turned `angle` about Z, its end along `angle` raised `tilt` degrees, its middle
    /// at (x, y, z).
    fn tilted(x: f64, y: f64, angle: f64, tilt: f64, half: [f64; 3], z: f64) -> Self {
        let (sa, ca) = angle.to_radians().sin_cos();
        let (st, ct) = tilt.to_radians().sin_cos();
        let along = [ca * ct, sa * ct, st];
        let across = [-sa, ca, 0.0];
        let up = cross(along, across);
        Self {
            centre: [x, y, z],
            axes: [along, across, up],
            half,
        }
    }

    /// Where the ray from `o` along `d` first enters it.
    fn hit(&self, o: [f64; 3], d: [f64; 3]) -> Option<f64> {
        let rel = sub(o, self.centre);
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let lo = self.axes.map(|axis| dot(rel, axis));
        let ld = self.axes.map(|axis| dot(d, axis));
        let min = self.half.map(|h| -h);
        let max = self.half;
        let (mut t0, mut t1) = (0.0f64, f64::INFINITY);
        for k in 0..3 {
            if ld[k].abs() < 1e-12 {
                if lo[k] < min[k] || lo[k] > max[k] {
                    return None;
                }
                continue;
            }
            let (a, b) = ((min[k] - lo[k]) / ld[k], (max[k] - lo[k]) / ld[k]);
            let (a, b) = if a < b { (a, b) } else { (b, a) };
            t0 = t0.max(a);
            t1 = t1.min(b);
            if t0 > t1 {
                return None;
            }
        }
        Some(t0)
    }
}

/// The practice bin: a bin on a table with a pile of boxes, seen by a depth camera above.
#[derive(Clone, Debug, PartialEq)]
pub struct Pile {
    /// The bin and the tool, as the practice job has them (with the camera's place).
    pub bin: BinPick,
    pub boxes: Vec<PileBox>,
    /// Where the camera sits on the robot.
    pub camera: DepthFit,
    pub lens: DepthLens,
    pub width: u32,
    pub height: u32,
}

/// The practice bin's parts: flat boxes, 40 × 25 × 15 mm.
pub const PILE_PART: [f64; 3] = [40.0, 25.0, 15.0];
/// Wall thickness of the practice bin, mm.
const WALL: f64 = 6.0;

impl Pile {
    /// The practice bin with its pile: 14 boxes dropped one by one, each lying flat on what
    /// is under it, some on others, some against the walls.
    pub fn practice() -> Self {
        let bin = BinPick {
            x: 0.0,
            y: 0.0,
            width: 160.0,
            length: 220.0,
            angle: 0.0,
            floor_z: -400.0,
            top_z: -340.0,
            tool_radius: 8.0,
            clearance: 3.0,
            step: 5.0,
            max_tilt: Some(30.0),
            ..BinPick::default()
        };
        let camera = camera_pose([12.0, -6.0, 60.0], 3.0, 90.0);
        let mut pile = Self {
            bin,
            boxes: Vec::new(),
            camera,
            lens: DepthLens {
                fx: 580.0,
                fy: 580.0,
                cx: 320.0,
                cy: 240.0,
                mm_per_unit: 0.1,
            },
            width: 640,
            height: 480,
        };
        pile.drop_boxes(14, 0x5eed_b1a5);
        pile.bin.fit = Some(pile.camera.clone());
        pile
    }

    /// A bin of boxes some of which lean on others: four boxes lying on the floor in a row,
    /// each with a box propped on its long side (one end on it, the other on the floor),
    /// tilted from 22° to 37°, and two more lying flat.
    pub fn tilted() -> Self {
        let mut pile = Self::practice();
        pile.boxes.clear();
        let [l, w, h] = PILE_PART;
        let floor = pile.bin.floor_z;
        let flat = |x: f64, y: f64, angle: f64| PileBox {
            x,
            y,
            z: floor + h,
            angle,
            length: l,
            width: w,
            height: h,
            tilt: 0.0,
        };
        // Each box on the floor (middle, turn), the side the box propped on it lies (degrees
        // from its long side) and how far that box reaches past the edge it rests on.
        let bases = [
            (-75.0, -15.0, 4.0, 90.0, 0.0),
            (-25.0, 15.0, -6.0, -90.0, 6.0),
            (25.0, -15.0, 8.0, 90.0, 11.0),
            (75.0, 15.0, -3.0, -90.0, 15.0),
        ];
        for (x, y, angle, side, o) in bases {
            let b = flat(x, y, angle);
            let rise = b.z - floor;
            let tilt = (rise / (l - o)).asin();
            let way = b.angle + side;
            let (sa, ca) = way.to_radians().sin_cos();
            // The edge of `b` it rests on: the middle of its long side.
            let reach = b.width / 2.0;
            let edge = [b.x - ca * reach, b.y - sa * reach, b.z];
            let (st, ct) = tilt.sin_cos();
            let along = [ca * ct, sa * ct, st];
            // The middle of its bottom, then of its top.
            let bottom = [
                edge[0] + along[0] * (o - l / 2.0),
                edge[1] + along[1] * (o - l / 2.0),
                edge[2] + along[2] * (o - l / 2.0),
            ];
            let up = cross(along, [-sa, ca, 0.0]);
            pile.boxes.push(b);
            pile.boxes.push(PileBox {
                x: bottom[0] + up[0] * h,
                y: bottom[1] + up[1] * h,
                z: bottom[2] + up[2] * h,
                angle: way,
                length: l,
                width: w,
                height: h,
                tilt: tilt.to_degrees(),
            });
        }
        pile.boxes.push(flat(-25.0, -52.0, 2.0));
        pile.boxes.push(flat(26.0, 52.0, -5.0));
        pile
    }

    fn drop_boxes(&mut self, count: usize, seed: u64) {
        let mut rng = seed;
        let mut next = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            (rng >> 11) as f64 / (1u64 << 53) as f64
        };
        let [l, w, h] = PILE_PART;
        let reach = 0.5 * l.hypot(w) + 2.0;
        let mut tries = 0;
        while self.boxes.len() < count && tries < 5000 {
            tries += 1;
            let (bx, by) = (
                self.bin.x + (next() - 0.5) * (self.bin.length - 2.0 * reach),
                self.bin.y + (next() - 0.5) * (self.bin.width - 2.0 * reach),
            );
            let mut candidate = PileBox {
                x: bx,
                y: by,
                z: 0.0,
                angle: next() * 180.0 - 90.0,
                length: l,
                width: w,
                height: h,
                tilt: 0.0,
            };
            let points = candidate.footprint(6);
            let under = |p: &[f64; 2]| {
                self.boxes
                    .iter()
                    .filter(|b| b.contains(p[0], p[1], 0.0))
                    .map(|b| b.z)
                    .fold(self.bin.floor_z, f64::max)
            };
            let heights: Vec<f64> = points.iter().map(under).collect();
            let base = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            // Lying flat: most of it rests on what is under it.
            let resting = heights.iter().filter(|&&z| z > base - 0.5).count();
            if resting * 2 < heights.len() {
                continue;
            }
            candidate.z = base + h;
            if candidate.z > self.bin.top_z - 5.0 {
                continue;
            }
            // Parts at the same height keep a gap a camera sees between them.
            let crowded = self.boxes.iter().any(|b| {
                (b.z - candidate.z).abs() < 1.0
                    && (candidate
                        .footprint(6)
                        .iter()
                        .any(|p| b.contains(p[0], p[1], 3.0))
                        || b.footprint(6)
                            .iter()
                            .any(|p| candidate.contains(p[0], p[1], 3.0)))
            });
            if crowded {
                continue;
            }
            self.boxes.push(candidate);
        }
    }

    fn solids(&self) -> Vec<Solid> {
        let b = &self.bin;
        let (hl, hw) = (b.length / 2.0, b.width / 2.0);
        let floor_under = b.floor_z - WALL;
        let (s, c) = b.angle.to_radians().sin_cos();
        let at = |a: f64, w: f64| [b.x + a * c - w * s, b.y + a * s + w * c];
        let wall = |a: f64, w: f64, half: [f64; 2]| {
            let [x, y] = at(a, w);
            Solid::level(x, y, b.angle, half, floor_under, b.top_z)
        };
        let mut solids = vec![
            // The table.
            Solid::level(
                b.x,
                b.y,
                0.0,
                [2000.0, 2000.0],
                floor_under - 50.0,
                floor_under,
            ),
            // The floor of the bin.
            Solid::level(
                b.x,
                b.y,
                b.angle,
                [hl + WALL, hw + WALL],
                floor_under,
                b.floor_z,
            ),
            wall(hl + WALL / 2.0, 0.0, [WALL / 2.0, hw + WALL]),
            wall(-hl - WALL / 2.0, 0.0, [WALL / 2.0, hw + WALL]),
            wall(0.0, hw + WALL / 2.0, [hl + WALL, WALL / 2.0]),
            wall(0.0, -hw - WALL / 2.0, [hl + WALL, WALL / 2.0]),
        ];
        solids.extend(self.boxes.iter().map(|p| {
            // From the middle of its top down half its height, square to its top.
            let s = Solid::tilted(
                p.x,
                p.y,
                p.angle,
                p.tilt,
                [p.length / 2.0, p.width / 2.0, p.height / 2.0],
                p.z,
            );
            let up = s.axes[2];
            Solid {
                centre: [
                    p.x - up[0] * p.height / 2.0,
                    p.y - up[1] * p.height / 2.0,
                    p.z - up[2] * p.height / 2.0,
                ],
                ..s
            }
        }));
        solids
    }

    /// The depth picture the camera takes now, with a little noise like a real one.
    pub fn render(&self) -> DepthMap {
        let solids = self.solids();
        let origin = self.camera.translation;
        let r = &self.camera.rotation;
        let l = &self.lens;
        let mut depth = vec![0.0f32; self.width as usize * self.height as usize];
        for v in 0..self.height {
            for u in 0..self.width {
                // Along the camera's axis the ray runs 1 per unit of depth.
                let c = [(u as f64 - l.cx) / l.fx, (v as f64 - l.cy) / l.fy, 1.0];
                let d = [
                    r[0][0] * c[0] + r[0][1] * c[1] + r[0][2] * c[2],
                    r[1][0] * c[0] + r[1][1] * c[1] + r[1][2] * c[2],
                    r[2][0] * c[0] + r[2][1] * c[1] + r[2][2] * c[2],
                ];
                let t = solids
                    .iter()
                    .filter_map(|s| s.hit(origin, d))
                    .fold(f64::INFINITY, f64::min);
                if t.is_finite() {
                    let i = v as usize * self.width as usize + u as usize;
                    depth[i] = (t + noise(u, v) * 0.3) as f32;
                }
            }
        }
        DepthMap {
            width: self.width,
            height: self.height,
            depth,
            lens: self.lens.clone(),
        }
    }

    /// The boxes nothing lies on.
    pub fn uncovered(&self) -> Vec<PileBox> {
        self.boxes
            .iter()
            .filter(|b| {
                !self.boxes.iter().any(|o| {
                    o.z > b.z + 0.5 && b.footprint(8).iter().any(|p| o.contains(p[0], p[1], 0.0))
                })
            })
            .copied()
            .collect()
    }

    /// Take away the highest box under (x, y), as the tool picks it; `None` if there is none.
    pub fn take(&mut self, x: f64, y: f64) -> Option<PileBox> {
        let i = self
            .boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.contains(x, y, 0.0))
            .max_by(|a, b| a.1.z.total_cmp(&b.1.z))?
            .0;
        Some(self.boxes.remove(i))
    }

    /// Points on the bin as a person would touch them to calibrate: the inner corners of the
    /// bin's rim and the middle of its floor, where the camera sees them.
    pub fn touch_points(&self) -> Vec<DepthPoint> {
        let b = &self.bin;
        let (s, c) = b.angle.to_radians().sin_cos();
        let at = |a: f64, w: f64, z: f64| [b.x + a * c - w * s, b.y + a * s + w * c, z];
        let (hl, hw) = (b.length / 2.0 + WALL / 2.0, b.width / 2.0 + WALL / 2.0);
        [
            at(-hl, -hw, b.top_z),
            at(hl, -hw, b.top_z),
            at(hl, hw, b.top_z),
            at(-hl, hw, b.top_z),
        ]
        .into_iter()
        .map(|robot| {
            let camera = to_camera(&self.camera, robot);
            let l = &self.lens;
            let pixel = [
                camera[0] / camera[2] * l.fx + l.cx,
                camera[1] / camera[2] * l.fy + l.cy,
            ];
            DepthPoint {
                pixel,
                camera,
                robot,
            }
        })
        .collect()
    }
}

/// A camera at `at` looking down, tilted `tilt` degrees about robot X and turned `turn`
/// degrees about Z (its image's right is robot X turned by `turn`).
pub fn camera_pose(at: [f64; 3], tilt: f64, turn: f64) -> DepthFit {
    // Looking straight down: camera X = robot X, camera Y = −robot Y, camera Z = −robot Z.
    let down = [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]];
    let (st, ct) = tilt.to_radians().sin_cos();
    let tilt_m = [[1.0, 0.0, 0.0], [0.0, ct, -st], [0.0, st, ct]];
    let (sz, cz) = turn.to_radians().sin_cos();
    let turn_m = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    DepthFit {
        rotation: mul(turn_m, mul(tilt_m, down)),
        translation: at,
        rms_mm: 0.0,
    }
}

fn mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// A repeatable value in [−1, 1] for a pixel.
fn noise(u: u32, v: u32) -> f64 {
    let mut h = (u as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (v as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    h ^= h >> 31;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 29;
    (h >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fit_from_three_points_gives_the_camera_back() {
        let pose = camera_pose([20.0, -10.0, 80.0], 4.0, 35.0);
        let robot = [
            [-80.0, -50.0, -340.0],
            [90.0, -40.0, -390.0],
            [10.0, 70.0, -360.0],
        ];
        let points: Vec<DepthPoint> = robot
            .iter()
            .map(|&r| DepthPoint {
                pixel: [0.0, 0.0],
                camera: to_camera(&pose, r),
                robot: r,
            })
            .collect();
        let fitted = fit(&points).unwrap();
        assert!(fitted.rms_mm < 1e-6, "{}", fitted.rms_mm);
        for p in &points {
            let back = to_robot(&fitted, p.camera);
            assert!(norm(sub(back, p.robot)) < 1e-6);
        }
        // In a line: refused.
        let line: Vec<DepthPoint> = (0..3)
            .map(|i| {
                let r = [i as f64 * 50.0, 0.0, -350.0];
                DepthPoint {
                    pixel: [0.0, 0.0],
                    camera: to_camera(&pose, r),
                    robot: r,
                }
            })
            .collect();
        assert!(fit(&line).is_err());
    }
}
