//! Fixed, calibrated pinhole camera. Only the renderer knows its world pose.
use crate::HomeSquares;
use deltax_protocol::arm;
use deltax_vision::{
    charuco,
    frame::Frame,
    pose::{self, Camera, Pose, Rotation, View},
};

pub(super) const BASE_PARITY: u32 = 1;
pub(super) const WRIST_PARITY: u32 = 0;
pub(super) const MARKER_SHARE: f64 = 0.75;
// The stand and the working volume occupy separate, fixed regions of one sensor.
pub const SPLIT: u32 = 412;

pub fn camera() -> Camera {
    Camera {
        size: [1152, 896],
        focal: 1270.,
        centre: [576., 448.],
        lens: Default::default(),
    }
}

pub fn compose(a: Pose, b: Pose) -> Pose {
    Pose {
        rotation: pose::mul(&a.rotation, &b.rotation),
        translation: pose::apply(&a, b.translation),
    }
}

pub fn inverse(p: Pose) -> Pose {
    Pose {
        rotation: std::array::from_fn(|i| std::array::from_fn(|j| p.rotation[j][i])),
        translation: p.position(),
    }
}

// Both mounts are surveyed, including the indexing angle around the last axis.
fn mount(centre: [f64; 3], rotation: Rotation, square: f64) -> Pose {
    let p = Pose {
        rotation,
        translation: centre,
    };
    Pose {
        translation: pose::apply(&p, [-4. * square, -4. * square, 0.]),
        ..p
    }
}

pub fn base_mount(square: u8) -> Pose {
    mount(
        [805., 20., 640.],
        pose::mul(
            &arm::rotation([-65., 0., -15.]),
            &arm::rotation([0., 0., 180.]),
        ),
        f64::from(square),
    )
}

pub fn wrist_mount(square: u8) -> Pose {
    mount(
        [25., -15., 40.],
        arm::rotation([0., 0., 180.]),
        f64::from(square),
    )
}

// Smaller prints need more pixels per marker. Keep the same field of view
// and report all measurements in the original calibration's pixel coordinates.
pub(super) fn scale(squares: HomeSquares) -> u32 {
    if squares.base < 34 || squares.wrist < 31 {
        2
    } else {
        1
    }
}

fn render(board: Pose, square: u8, parity: u32, scale: u32) -> Frame {
    let square = f64::from(square);
    let mut cam = camera();
    cam.size = cam.size.map(|v| v * scale);
    cam.centre = cam.centre.map(|v| (v + 0.5) * f64::from(scale) - 0.5);
    cam.focal *= f64::from(scale);
    let extrinsic = Pose {
        rotation: [[-1., 0., 0.], [0., 0., -1.], [0., -1., 0.]],
        translation: [200., 802., 2180.],
    };
    let sheet = compose(extrinsic, board);
    charuco::render(
        8,
        parity,
        square,
        MARKER_SHARE,
        &|[x, y]| {
            cam.project(&sheet, [x, 8. * square - y, 0.])
                .unwrap_or([-1e6; 2])
        },
        cam.lens,
        cam.size,
    )
}

pub struct Scene {
    squares: HomeSquares,
    stand: Frame,
    seed: u32,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new(HomeSquares::default())
    }
}

impl Scene {
    pub fn new(squares: HomeSquares) -> Self {
        Self {
            squares,
            stand: render(
                base_mount(squares.base),
                squares.base,
                BASE_PARITY,
                scale(squares),
            ),
            seed: 12345,
        }
    }

    pub fn capture(&mut self, flange: Pose) -> Frame {
        let mut frame = render(
            compose(flange, wrist_mount(self.squares.wrist)),
            self.squares.wrist,
            WRIST_PARITY,
            scale(self.squares),
        );
        let stride = frame.width as usize * 3;
        for (dst, src) in frame
            .rgb
            .chunks_exact_mut(stride)
            .zip(self.stand.rgb.chunks_exact(stride))
        {
            let n = (SPLIT * scale(self.squares)) as usize * 3;
            dst[..n].copy_from_slice(&src[..n]);
        }
        // Repeatable sensor noise on the pixels, before any corner detection.
        for pixel in frame.rgb.chunks_exact_mut(3) {
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let value = pixel[0].saturating_add_signed(((self.seed >> 16) % 17) as i8 - 8);
            pixel.fill(value);
        }
        frame
    }
}

#[derive(Clone)]
pub struct Observation {
    pub squares: HomeSquares,
    pub base: View,
    pub wrist: View,
}

pub fn detect(frame: &Frame, squares: HomeSquares) -> Result<Observation, String> {
    let split = SPLIT * scale(squares);
    let nominal = |p: f64| (p + 0.5) / f64::from(scale(squares)) - 0.5;
    let sheet = |x0, x1, square, parity| -> Result<View, String> {
        let found = charuco::find_on_sheet(&frame.crop(x0, 0, x1, frame.height))?;
        if found.squares != 8 || found.parity != parity || found.corners.len() != 49 {
            return Err("unexpected board".into());
        }
        Ok(found
            .corners
            .into_iter()
            .map(|(at, [x, y])| {
                (
                    pose::sheet_point(at, 8, square),
                    [nominal(x + f64::from(x0)), nominal(y)],
                )
            })
            .collect())
    };
    Ok(Observation {
        squares,
        base: sheet(0, split, squares.base.into(), BASE_PARITY)?,
        wrist: sheet(split, frame.width, squares.wrist.into(), WRIST_PARITY)?,
    })
}
