//! Fixed virtual optics, surveyed mounts, rendering and synthetic noise.
use super::super::{
    detection,
    geometry::{compose, Observation, Rig},
};
use crate::{charuco_spec, HomeBoard, HomeSquares};
use deltax_protocol::arm;
use deltax_vision::{
    charuco,
    frame::Frame,
    pose::{self, Camera, Pose},
};

const SPLIT: u32 = 412;

pub fn rig() -> Rig {
    Rig {
        camera: Camera {
            size: [1152, 896],
            focal: 1270.,
            centre: [576., 448.],
            lens: Default::default(),
        },
        base_centre: Pose {
            translation: [805., 20., 640.],
            rotation: pose::mul(
                &arm::rotation([-65., 0., -15.]),
                &arm::rotation([0., 0., 180.]),
            ),
        },
        wrist_centre: Pose {
            translation: [25., -15., 40.],
            rotation: arm::rotation([0., 0., 180.]),
        },
    }
}

// Smaller prints need more pixels per marker. Keep the same field of view
// and report all measurements in the original calibration's pixel coordinates.
fn scale(squares: HomeSquares) -> u32 {
    // Below these projected marker sizes the nominal sensor can lose corners.
    const NATIVE_MIN_MM: HomeSquares = HomeSquares {
        base: 34,
        wrist: 31,
    };
    if squares.base < NATIVE_MIN_MM.base || squares.wrist < NATIVE_MIN_MM.wrist {
        2
    } else {
        1
    }
}

fn render(board: Pose, square: u8, parity: u32, scale: u32) -> Frame {
    let square = f64::from(square);
    let spec = charuco_spec();
    let mut cam = rig().camera;
    cam.size = cam.size.map(|v| v * scale);
    cam.centre = cam.centre.map(|v| (v + 0.5) * f64::from(scale) - 0.5);
    cam.focal *= f64::from(scale);
    let extrinsic = Pose {
        rotation: [[-1., 0., 0.], [0., 0., -1.], [0., -1., 0.]],
        translation: [200., 802., 2180.],
    };
    let sheet = compose(extrinsic, board);
    charuco::render(
        spec.grid,
        parity,
        square,
        spec.marker_share,
        &|[x, y]| {
            cam.project(&sheet, [x, f64::from(spec.grid) * square - y, 0.])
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
                rig().base_mount(squares.base),
                squares.base,
                charuco_spec().parity[&HomeBoard::Base],
                scale(squares),
            ),
            seed: 12345,
        }
    }

    fn split(&self) -> u32 {
        SPLIT * scale(self.squares)
    }

    pub fn detect(&self, frame: &Frame) -> Result<Observation, String> {
        detection::detect(frame, self.squares, self.split(), rig().camera.size)
    }

    pub fn obscure_wrist(&self, frame: &mut Frame) {
        for row in frame.rgb.chunks_exact_mut(frame.width as usize * 3) {
            row[self.split() as usize * 3..].fill(80);
        }
    }

    pub fn capture(&mut self, flange: Pose) -> Frame {
        let mut frame = render(
            compose(flange, rig().wrist_mount(self.squares.wrist)),
            self.squares.wrist,
            charuco_spec().parity[&HomeBoard::Wrist],
            scale(self.squares),
        );
        let stride = frame.width as usize * 3;
        for (dst, src) in frame
            .rgb
            .chunks_exact_mut(stride)
            .zip(self.stand.rgb.chunks_exact(stride))
        {
            let n = self.split() as usize * 3;
            dst[..n].copy_from_slice(&src[..n]);
        }
        // Repeatable sensor noise on the pixels, before any corner detection.
        for pixel in frame.rgb.as_chunks_mut::<3>().0 {
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let value = pixel[0].saturating_add_signed(((self.seed >> 16) % 17) as i8 - 8);
            pixel.fill(value);
        }
        frame
    }
}
