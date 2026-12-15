//! Where a camera is, and which way it looks, from a Delta X sheet in its picture: the
//! camera's lens taught once from a few pictures of the sheet ([`calibrate`]), then the
//! camera's pose in every picture ([`locate`]). Stage 39 tracks a phone held as a spray gun
//! this way.
//!
//! ```text
//!  pictures of the sheet ─▶ charuco::find_on_sheet ─▶ corners named on the sheet
//!        │                                                  │
//!        └─ a few, turned ─▶ calibrate ─▶ Camera ──────────┤
//!                                                           ▼
//!                                          locate ─▶ Pose: sheet → camera
//! ```
//!
//! Frames:
//! - The **sheet**: origin at the printed board's bottom-left outer corner, X to the right
//!   along the bottom row, Y up the sheet, Z out of the paper (right-handed), in mm.
//! - The **camera**: x to the right of the picture, y down it, z forward along the view.
//! - A pixel: the centre of pixel (x, y) is the point (x, y).
//!
//! The lens is the radial model of [`board::Lens`] about the picture centre; the focal
//! length is one number (square pixels) and the principal point is fitted.
//!
//! OWNER: vision.

use crate::board::{self, Lens};
use crate::calib::Matrix;

/// A 3 × 3 rotation, rows first.
pub type Rotation = [[f64; 3]; 3];

/// A camera: picture size, focal length (pixels), principal point (pixels) and lens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub size: [u32; 2],
    pub focal: f64,
    pub centre: [f64; 2],
    pub lens: Lens,
}

/// Where the sheet is seen from the camera: a sheet point `p` is at `rotation · p +
/// translation` in the camera's frame (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub rotation: Rotation,
    pub translation: [f64; 3],
}

impl Pose {
    /// The camera's centre in the sheet's frame (mm).
    pub fn position(&self) -> [f64; 3] {
        let t = self.translation;
        let r = &self.rotation;
        [
            -(r[0][0] * t[0] + r[1][0] * t[1] + r[2][0] * t[2]),
            -(r[0][1] * t[0] + r[1][1] * t[1] + r[2][1] * t[2]),
            -(r[0][2] * t[0] + r[1][2] * t[1] + r[2][2] * t[2]),
        ]
    }

    /// A direction of the camera's frame (x right, y down, z along the view) in the
    /// sheet's frame.
    pub fn axis(&self, i: usize) -> [f64; 3] {
        [
            self.rotation[i][0],
            self.rotation[i][1],
            self.rotation[i][2],
        ]
    }

    /// The angle (degrees) between this pose's turn and another's.
    pub fn angle_to(&self, other: &Pose) -> f64 {
        // trace(Aᵀ B) = 1 + 2 cos θ.
        let mut trace = 0.0;
        for i in 0..3 {
            for j in 0..3 {
                trace += self.rotation[i][j] * other.rotation[i][j];
            }
        }
        ((trace - 1.0) / 2.0).clamp(-1.0, 1.0).acos().to_degrees()
    }
}

impl Camera {
    /// A first guess for a camera of this picture size: a phone's main camera sees about
    /// 65° across the long side.
    pub fn guess(size: [u32; 2]) -> Self {
        let long = size[0].max(size[1]) as f64;
        Self {
            size,
            focal: long / (2.0 * (32.5f64).to_radians().tan()),
            centre: [(size[0] as f64 - 1.0) / 2.0, (size[1] as f64 - 1.0) / 2.0],
            lens: Lens::default(),
        }
    }

    /// The ideal (undistorted) pixel of a point in the camera's frame, `None` behind it.
    pub fn ideal(&self, p: [f64; 3]) -> Option<[f64; 2]> {
        (p[2] > 1e-6).then(|| {
            [
                self.focal * p[0] / p[2] + self.centre[0],
                self.focal * p[1] / p[2] + self.centre[1],
            ]
        })
    }

    /// Where a sheet point appears in the picture (with the lens), `None` behind it.
    pub fn project(&self, pose: &Pose, p: [f64; 3]) -> Option<[f64; 2]> {
        self.ideal(apply(pose, p))
            .map(|q| self.lens.distort(q, self.size))
    }

    /// A seen pixel as a direction of the camera without the lens: (x/z, y/z).
    fn normalised(&self, seen: [f64; 2]) -> [f64; 2] {
        let q = self.lens.undistort(seen, self.size);
        [
            (q[0] - self.centre[0]) / self.focal,
            (q[1] - self.centre[1]) / self.focal,
        ]
    }
}

/// A sheet point in the camera's frame.
pub fn apply(pose: &Pose, p: [f64; 3]) -> [f64; 3] {
    let r = &pose.rotation;
    let t = pose.translation;
    [
        r[0][0] * p[0] + r[0][1] * p[1] + r[0][2] * p[2] + t[0],
        r[1][0] * p[0] + r[1][1] * p[1] + r[1][2] * p[2] + t[1],
        r[2][0] * p[0] + r[2][1] * p[1] + r[2][2] * p[2] + t[2],
    ]
}

/// The sheet point (mm) of an inner corner at `at` (column, row in squares from the printed
/// sheet's top-left outer corner, as [`crate::charuco::OnSheet`] names them).
pub fn sheet_point(at: [u32; 2], squares: u32, square_mm: f64) -> [f64; 3] {
    [
        at[0] as f64 * square_mm,
        (squares as f64 - at[1] as f64) * square_mm,
        0.0,
    ]
}

/// One picture's corners: each a sheet point (mm) and where it was seen (pixels).
pub type View = Vec<([f64; 3], [f64; 2])>;

/// A camera taught from several pictures of the sheet.
#[derive(Clone, Debug)]
pub struct Calibration {
    pub camera: Camera,
    /// The pose of each picture, in the order given.
    pub poses: Vec<Pose>,
    /// Root mean square of the corners' misses after the fit, pixels.
    pub rms_px: f64,
}

/// Teach a camera from pictures of the sheet seen from different sides (tilted, not all
/// square on): its focal length, principal point and lens, and each picture's pose.
/// `None` with fewer than three usable pictures or when the fit fails.
pub fn calibrate(views: &[View], size: [u32; 2]) -> Option<Calibration> {
    let views: Vec<&View> = views.iter().filter(|v| v.len() >= 6).collect();
    if views.len() < 3 {
        return None;
    }
    let mut camera = Camera::guess(size);
    if let Some(focal) = focal_from_views(&views, camera.centre) {
        camera.focal = focal;
    }
    let starts: Vec<Pose> = views
        .iter()
        .map(|v| first_pose(&camera, v))
        .collect::<Option<_>>()?;
    // Parameters: focal, centre x, centre y, k1, k2, then (turn δ, translation) per view;
    // a view's rotation is rot(δ) · its start.
    let mut p = vec![camera.focal, camera.centre[0], camera.centre[1], 0.0, 0.0];
    for s in &starts {
        p.extend_from_slice(&[0.0, 0.0, 0.0]);
        p.extend_from_slice(&s.translation);
    }
    let unpack = |p: &[f64]| -> (Camera, Vec<Pose>) {
        let cam = Camera {
            size,
            focal: p[0],
            centre: [p[1], p[2]],
            lens: Lens {
                k1: p[3].clamp(-board::LENS_LIMIT, board::LENS_LIMIT),
                k2: p[4].clamp(-board::LENS_LIMIT, board::LENS_LIMIT),
            },
        };
        let poses = starts
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let q = &p[5 + 6 * i..11 + 6 * i];
                Pose {
                    rotation: mul(&rot([q[0], q[1], q[2]]), &s.rotation),
                    translation: [q[3], q[4], q[5]],
                }
            })
            .collect();
        (cam, poses)
    };
    let residuals = |p: &[f64], out: &mut Vec<f64>| {
        let (cam, poses) = unpack(p);
        out.clear();
        for (view, pose) in views.iter().zip(&poses) {
            push_misses(&cam, pose, view, out);
        }
    };
    let p = least_squares(p, &residuals, 60)?;
    let (camera, poses) = unpack(&p);
    let mut misses = Vec::new();
    residuals(&p, &mut misses);
    let n = misses.len() / 2;
    let rms_px = (misses.iter().map(|e| e * e).sum::<f64>() / n as f64).sqrt();
    (camera.focal > 0.0 && rms_px.is_finite()).then_some(Calibration {
        camera,
        poses,
        rms_px,
    })
}

/// A camera's pose in one picture.
#[derive(Clone, Copy, Debug)]
pub struct Located {
    pub pose: Pose,
    /// Root mean square of the corners' misses, pixels.
    pub rms_px: f64,
}

/// The pose of a taught camera from one picture's corners (at least six). `guess` (the
/// previous picture's pose) only speeds it up; without it the pose is worked out afresh.
pub fn locate(camera: &Camera, view: &View, guess: Option<&Pose>) -> Option<Located> {
    if view.len() < 6 {
        return None;
    }
    let start = match guess {
        Some(g) => *g,
        None => first_pose(camera, view)?,
    };
    let unpack = |p: &[f64]| Pose {
        rotation: mul(&rot([p[0], p[1], p[2]]), &start.rotation),
        translation: [p[3], p[4], p[5]],
    };
    let residuals = |p: &[f64], out: &mut Vec<f64>| {
        out.clear();
        push_misses(camera, &unpack(p), view, out);
    };
    let t = start.translation;
    let p = least_squares(vec![0.0, 0.0, 0.0, t[0], t[1], t[2]], &residuals, 30)?;
    let pose = unpack(&p);
    let mut misses = Vec::new();
    residuals(&p, &mut misses);
    let rms_px = (misses.iter().map(|e| e * e).sum::<f64>() / (misses.len() / 2) as f64).sqrt();
    // A guess far off can settle behind the camera: then start afresh.
    if apply(&pose, view[0].0)[2] <= 0.0 && guess.is_some() {
        return locate(camera, view, None);
    }
    rms_px.is_finite().then_some(Located { pose, rms_px })
}

/// Append each corner’s miss (projected − seen, x then y); a point behind the camera misses by
/// a large amount.
pub fn push_misses(cam: &Camera, pose: &Pose, view: &View, out: &mut Vec<f64>) {
    for (p, seen) in view {
        match cam.project(pose, *p) {
            Some(q) => {
                out.push(q[0] - seen[0]);
                out.push(q[1] - seen[1]);
            }
            None => {
                out.push(1e4);
                out.push(1e4);
            }
        }
    }
}

/// The focal length that makes every view's sheet a true rectangle (Zhang's constraints
/// with square pixels and the principal point at `centre`), `None` when the views are all
/// square on to the camera.
fn focal_from_views(views: &[&View], centre: [f64; 2]) -> Option<f64> {
    // Per view, with h1, h2 the first two columns of the homography sheet → centred pixel:
    // a · (h1x h2x + h1y h2y) + h1z h2z = 0 and a · (|h1xy|² − |h2xy|²) + h1z² − h2z² = 0,
    // a = 1 / f². Least squares over every view.
    let (mut num, mut den) = (0.0, 0.0);
    for view in views {
        let from: Vec<[f64; 2]> = view.iter().map(|(p, _)| [p[0], p[1]]).collect();
        let to: Vec<[f64; 2]> = view
            .iter()
            .map(|(_, s)| [s[0] - centre[0], s[1] - centre[1]])
            .collect();
        let Some(h) = board::homography(&from, &to) else {
            continue;
        };
        let (h1, h2) = (column(&h, 0), column(&h, 1));
        for (a, b) in [
            (h1[0] * h2[0] + h1[1] * h2[1], h1[2] * h2[2]),
            (
                h1[0] * h1[0] + h1[1] * h1[1] - h2[0] * h2[0] - h2[1] * h2[1],
                h1[2] * h1[2] - h2[2] * h2[2],
            ),
        ] {
            num -= a * b;
            den += a * a;
        }
    }
    let a = num / den;
    (den > 0.0 && a > 0.0 && a.is_finite()).then(|| 1.0 / a.sqrt())
}

/// A first pose from the homography of the sheet onto the lens-free view.
fn first_pose(camera: &Camera, view: &View) -> Option<Pose> {
    let from: Vec<[f64; 2]> = view.iter().map(|(p, _)| [p[0], p[1]]).collect();
    let to: Vec<[f64; 2]> = view.iter().map(|(_, s)| camera.normalised(*s)).collect();
    let h = board::homography(&from, &to)?;
    let (h1, h2, h3) = (column(&h, 0), column(&h, 1), column(&h, 2));
    let mut scale = 2.0 / (len(h1) + len(h2));
    // The sheet is in front of the camera.
    if h3[2] * scale < 0.0 {
        scale = -scale;
    }
    let r1 = norm(times(h1, scale));
    let r2 = times(h2, scale);
    let r2 = norm(sub(r2, times(r1, dot(r1, r2))));
    let r3 = crossed(r1, r2);
    let t = times(h3, scale);
    Some(Pose {
        // Columns r1 r2 r3.
        rotation: [
            [r1[0], r2[0], r3[0]],
            [r1[1], r2[1], r3[1]],
            [r1[2], r2[2], r3[2]],
        ],
        translation: t,
    })
}

// ---------------------------------------------------------------------------------------
// Levenberg–Marquardt on a numeric Jacobian (the problems here are small).

/// Minimise the sum of squares `residuals` writes, from `p`, in at most `rounds` rounds.
/// The callback must replace the output with a fixed number of residuals
/// on every evaluation. A non-finite cost rejects a trial step.
pub fn least_squares(
    mut p: Vec<f64>,
    residuals: &dyn Fn(&[f64], &mut Vec<f64>),
    rounds: usize,
) -> Option<Vec<f64>> {
    let n = p.len();
    let mut r = Vec::new();
    residuals(&p, &mut r);
    let cost = |r: &[f64]| r.iter().map(|e| e * e).sum::<f64>();
    let mut now = cost(&r);
    if !now.is_finite() {
        return None;
    }
    let m = r.len();
    let mut lambda = 1e-3;
    let mut moved = vec![0.0; m];
    let mut jac = vec![0.0; m * n];
    for _ in 0..rounds {
        for j in 0..n {
            let step = 1e-6 * p[j].abs().max(1.0);
            let keep = p[j];
            p[j] = keep + step;
            residuals(&p, &mut moved);
            p[j] = keep;
            for i in 0..m {
                jac[i * n + j] = (moved[i] - r[i]) / step;
            }
        }
        let mut a = vec![0.0; n * n];
        let mut g = vec![0.0; n];
        for i in 0..m {
            let row = &jac[i * n..(i + 1) * n];
            for (j, &rj) in row.iter().enumerate() {
                if rj == 0.0 {
                    continue;
                }
                g[j] += rj * r[i];
                for (k, &rk) in row.iter().enumerate().skip(j) {
                    a[j * n + k] += rj * rk;
                }
            }
        }
        for j in 0..n {
            for k in 0..j {
                a[j * n + k] = a[k * n + j];
            }
        }
        let mut better = false;
        for _ in 0..12 {
            let mut damped = a.clone();
            for j in 0..n {
                damped[j * n + j] += lambda * a[j * n + j].max(1e-12);
            }
            let Some(step) = solve(damped, g.iter().map(|v| -v).collect()) else {
                lambda *= 10.0;
                continue;
            };
            let trial: Vec<f64> = p.iter().zip(&step).map(|(a, b)| a + b).collect();
            residuals(&trial, &mut moved);
            let then = cost(&moved);
            if then.is_finite() && then < now {
                let gain = (now - then) / now.max(1e-300);
                p = trial;
                std::mem::swap(&mut r, &mut moved);
                now = then;
                lambda = (lambda / 3.0).max(1e-12);
                better = true;
                if gain < 1e-12 {
                    return Some(p);
                }
                break;
            }
            lambda *= 4.0;
        }
        if !better {
            break;
        }
    }
    Some(p)
}

/// Solve `a · x = b` (a is n × n, rows first) by Gaussian elimination with pivoting.
fn solve(mut a: Vec<f64>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let pivot = (c..n).max_by(|&i, &j| a[i * n + c].abs().total_cmp(&a[j * n + c].abs()))?;
        if a[pivot * n + c].abs() < 1e-300 {
            return None;
        }
        if pivot != c {
            for k in 0..n {
                a.swap(c * n + k, pivot * n + k);
            }
            b.swap(c, pivot);
        }
        for i in c + 1..n {
            let f = a[i * n + c] / a[c * n + c];
            if f == 0.0 {
                continue;
            }
            for k in c..n {
                a[i * n + k] -= f * a[c * n + k];
            }
            b[i] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|k| a[i * n + k] * x[k]).sum();
        x[i] = (b[i] - s) / a[i * n + i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

// ---------------------------------------------------------------------------------------
// Small helpers.

/// The rotation of a turn vector (axis × angle in radians).
pub fn rot(v: [f64; 3]) -> Rotation {
    let angle = len(v);
    if angle < 1e-15 {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let [x, y, z] = times(v, 1.0 / angle);
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ]
}

/// a · b for rotations.
pub fn mul(a: &Rotation, b: &Rotation) -> Rotation {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, slot) in row.iter_mut().enumerate() {
            *slot = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn column(m: &Matrix, j: usize) -> [f64; 3] {
    [m[0][j], m[1][j], m[2][j]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn len(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn times(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn norm(a: [f64; 3]) -> [f64; 3] {
    times(a, 1.0 / len(a))
}

fn crossed(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charuco;

    const SIZE: [u32; 2] = [1280, 720];
    const SQUARES: u32 = 8;
    const SQUARE: f64 = 24.0;

    fn phone() -> Camera {
        Camera {
            size: SIZE,
            focal: 1010.0,
            centre: [646.0, 352.0],
            lens: Lens {
                k1: -0.06,
                k2: 0.02,
            },
        }
    }

    /// A camera at `eye` (sheet mm) looking at `target`, its picture's top toward `up`.
    fn looking(eye: [f64; 3], target: [f64; 3], up: [f64; 3]) -> Pose {
        let z = norm(sub(target, eye));
        let x = norm(crossed(z, up));
        let y = crossed(z, x);
        let rotation = [x, y, z];
        let translation = times([dot(x, eye), dot(y, eye), dot(z, eye)], -1.0);
        Pose {
            rotation,
            translation,
        }
    }

    fn picture(cam: &Camera, pose: &Pose) -> crate::frame::Frame {
        let side = SQUARES as f64 * SQUARE;
        charuco::render(
            SQUARES,
            0,
            SQUARE,
            0.75,
            &|b| {
                cam.ideal(apply(pose, [b[0], side - b[1], 0.0]))
                    .unwrap_or([-1e6, -1e6])
            },
            cam.lens,
            SIZE,
        )
    }

    fn view_of(cam: &Camera, pose: &Pose) -> View {
        let found = charuco::find_on_sheet(&picture(cam, pose))
            .unwrap_or_else(|e| panic!("the sheet is found from {:?}: {e}", pose.position()));
        assert_eq!(found.squares, SQUARES);
        found
            .corners
            .iter()
            .map(|(at, px)| (sheet_point(*at, SQUARES, SQUARE), *px))
            .collect()
    }

    const MID: [f64; 3] = [96.0, 96.0, 0.0];

    #[test]
    fn a_camera_is_taught_from_a_few_turned_pictures_of_the_sheet() {
        let cam = phone();
        let poses = [
            looking([96.0, -150.0, 330.0], MID, [0.0, 1.0, 0.0]),
            looking([330.0, 96.0, 300.0], MID, [0.0, 1.0, 0.0]),
            looking([-120.0, 220.0, 320.0], MID, [1.0, 0.0, 0.0]),
            looking([200.0, 300.0, 280.0], [80.0, 80.0, 0.0], [-1.0, 0.0, 0.0]),
            looking([60.0, 40.0, 380.0], [110.0, 120.0, 0.0], [0.0, -1.0, 0.0]),
            looking([250.0, -60.0, 300.0], MID, [1.0, 1.0, 0.0]),
        ];
        let views: Vec<View> = poses.iter().map(|p| view_of(&cam, p)).collect();
        let taught = calibrate(&views, SIZE).expect("taught");
        assert!(taught.rms_px < 0.3, "corners miss by {} px", taught.rms_px);
        assert!(
            (taught.camera.focal - cam.focal).abs() < 0.005 * cam.focal,
            "focal {} against {}",
            taught.camera.focal,
            cam.focal
        );
        for (got, truth) in taught.poses.iter().zip(&poses) {
            let miss = len(sub(got.position(), truth.position()));
            assert!(miss < 1.5, "the camera's place is {miss} mm off");
            assert!(got.angle_to(truth) < 0.2);
        }
    }

    #[test]
    fn a_taught_camera_finds_where_it_is_and_which_way_it_looks() {
        let cam = phone();
        for (eye, up) in [
            ([96.0, 96.0, 330.0], [0.0, 1.0, 0.0]),
            ([-60.0, 150.0, 300.0], [0.0, -1.0, 0.0]),
            ([260.0, -40.0, 420.0], [1.0, 0.3, 0.0]),
        ] {
            let truth = looking(eye, MID, up);
            let got = locate(&cam, &view_of(&cam, &truth), None).expect("located");
            let miss = len(sub(got.pose.position(), truth.position()));
            assert!(miss < 0.5, "{eye:?}: the place is {miss} mm off");
            assert!(got.pose.angle_to(&truth) < 0.1, "{eye:?}: turned off");
            assert!(got.rms_px < 0.3);
            // From the previous picture's pose too.
            let again = locate(&cam, &view_of(&cam, &truth), Some(&got.pose)).expect("again");
            assert!(len(sub(again.pose.position(), truth.position())) < 0.5);
        }
    }

    #[test]
    fn corners_keep_their_place_on_the_sheet_however_the_picture_is_turned() {
        let cam = phone();
        let upright = looking([96.0, 0.0, 300.0], MID, [0.0, 1.0, 0.0]);
        let upside = looking([96.0, 0.0, 300.0], MID, [0.0, -1.0, 0.0]);
        let a = view_of(&cam, &upright);
        let b = view_of(&cam, &upside);
        // The same sheet corner is seen at opposite ends of the picture.
        let first = |v: &View| {
            v.iter()
                .find(|(p, _)| p[0] == SQUARE && p[1] == SQUARE)
                .unwrap()
                .1
        };
        assert!(first(&a)[1] > 360.0 && first(&b)[1] < 360.0);
        let pa = locate(&cam, &a, None).unwrap().pose.position();
        let pb = locate(&cam, &b, None).unwrap().pose.position();
        assert!(len(sub(pa, pb)) < 0.5);
    }

    #[test]
    fn a_printed_sheet_is_drawn_at_its_true_size() {
        let svg = charuco::sheet_svg(8, 0, 24.0, 0.75);
        assert!(svg.contains("width=\"212mm\""));
        assert!(svg.contains("squares 24 mm"));
        // 32 black squares, each one rectangle.
        assert!(svg.matches("width=\"24.000\"").count() == 32);
    }
}
