//! Fixed, calibrated pinhole camera. Only the renderer knows its world pose.
use deltax_protocol::arm;
use deltax_vision::{
    charuco,
    frame::Frame,
    pose::{self, Camera, Pose, Rotation, View},
};

const BASE_MM: f64 = 60.;
const WRIST_MM: f64 = 31.;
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

pub fn base_mount() -> Pose {
    mount(
        [805., 20., 640.],
        pose::mul(
            &arm::rotation([-65., 0., -15.]),
            &arm::rotation([0., 0., 180.]),
        ),
        BASE_MM,
    )
}

pub fn wrist_mount() -> Pose {
    mount([25., -15., 40.], arm::rotation([0., 0., 180.]), WRIST_MM)
}

fn render(board: Pose, square: f64, parity: u32) -> Frame {
    let cam = camera();
    let extrinsic = Pose {
        rotation: [[-1., 0., 0.], [0., 0., -1.], [0., -1., 0.]],
        translation: [200., 802., 2180.],
    };
    let sheet = compose(extrinsic, board);
    charuco::render(
        8,
        parity,
        square,
        0.75,
        &|[x, y]| {
            cam.project(&sheet, [x, 8. * square - y, 0.])
                .unwrap_or([-1e6; 2])
        },
        cam.lens,
        cam.size,
    )
}

pub struct Scene {
    stand: Frame,
    seed: u32,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            stand: render(base_mount(), BASE_MM, 1),
            seed: 12345,
        }
    }
}

impl Scene {
    pub fn capture(&mut self, flange: Pose) -> Frame {
        let mut frame = render(compose(flange, wrist_mount()), WRIST_MM, 0);
        let stride = frame.width as usize * 3;
        for (dst, src) in frame
            .rgb
            .chunks_exact_mut(stride)
            .zip(self.stand.rgb.chunks_exact(stride))
        {
            let n = SPLIT as usize * 3;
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
    pub base: View,
    pub wrist: View,
}

pub fn detect(frame: &Frame) -> Result<Observation, String> {
    let sheet = |x0, x1, square, parity| -> Result<View, String> {
        let found = charuco::find_on_sheet(&frame.crop(x0, 0, x1, frame.height))?;
        if found.squares != 8 || found.parity != parity || found.corners.len() != 49 {
            return Err("unexpected board".into());
        }
        Ok(found
            .corners
            .into_iter()
            .map(|(at, [x, y])| (pose::sheet_point(at, 8, square), [x + f64::from(x0), y]))
            .collect())
    };
    Ok(Observation {
        base: sheet(0, SPLIT, BASE_MM, 1)?,
        wrist: sheet(SPLIT, frame.width, WRIST_MM, 0)?,
    })
}
