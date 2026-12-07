//! Virtual cells: a camera placed anywhere over a table or a belt — high or low, tilted,
//! turned — and the parts it sees, drawn in perspective from positions known in world
//! millimetres.
//!
//! The practice camera ([`crate::scene`]) looks straight down over the robot. A real cell is
//! often different: the camera hangs beside the belt and looks at it at a slant, upstream of
//! the robot, where the robot cannot reach. A virtual cell lets tests (and users trying a
//! layout) run such a cell end to end, with the parts' true positions known at every moment.
//!
//! The camera is a pinhole: no lens distortion. World Z is up; the picture's top shows what
//! lies towards `up` (see [`Pinhole::looking_at`]).

use crate::frame::Frame;
use crate::scene::{lit, Shape};

/// A pinhole camera in the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Pinhole {
    /// Picture size, pixels.
    pub size: [u32; 2],
    /// Focal length, pixels.
    pub focal: f64,
    /// Where the lens is, world mm.
    pub centre: [f64; 3],
    /// Rows: the camera's right, down and forward directions in world coordinates.
    rot: [[f64; 3]; 3],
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

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    [a[0] / n, a[1] / n, a[2] / n]
}

impl Pinhole {
    /// A camera at `centre` looking at `target`; `up` is the world direction that shows
    /// towards the top of the picture (it must not point along the view).
    pub fn looking_at(
        size: [u32; 2],
        focal: f64,
        centre: [f64; 3],
        target: [f64; 3],
        up: [f64; 3],
    ) -> Self {
        let forward = unit(sub(target, centre));
        let right = unit(cross(forward, up));
        let down = cross(forward, right);
        Self {
            size,
            focal,
            centre,
            rot: [right, down, forward],
        }
    }

    /// The focal length (pixels) that shows `width_mm` across the picture at `distance_mm`.
    pub fn focal_for(size: [u32; 2], width_mm: f64, distance_mm: f64) -> f64 {
        size[0] as f64 * distance_mm / width_mm
    }

    /// The pixel of a world point; `None` behind the camera.
    pub fn project(&self, p: [f64; 3]) -> Option<[f64; 2]> {
        let d = sub(p, self.centre);
        let c = [
            dot(self.rot[0], d),
            dot(self.rot[1], d),
            dot(self.rot[2], d),
        ];
        if c[2] <= 1e-9 {
            return None;
        }
        Some([
            self.size[0] as f64 / 2.0 + self.focal * c[0] / c[2],
            self.size[1] as f64 / 2.0 + self.focal * c[1] / c[2],
        ])
    }

    /// Where the ray through pixel (u, v) meets the plane at height `z` (world X, Y).
    pub fn on_plane(&self, u: f64, v: f64, z: f64) -> Option<[f64; 2]> {
        let c = [
            (u - self.size[0] as f64 / 2.0) / self.focal,
            (v - self.size[1] as f64 / 2.0) / self.focal,
            1.0,
        ];
        let d = [
            self.rot[0][0] * c[0] + self.rot[1][0] * c[1] + self.rot[2][0] * c[2],
            self.rot[0][1] * c[0] + self.rot[1][1] * c[1] + self.rot[2][1] * c[2],
            self.rot[0][2] * c[0] + self.rot[1][2] * c[1] + self.rot[2][2] * c[2],
        ];
        if d[2].abs() < 1e-12 {
            return None;
        }
        let t = (z - self.centre[2]) / d[2];
        if t <= 0.0 {
            return None;
        }
        Some([self.centre[0] + t * d[0], self.centre[1] + t * d[1]])
    }

    /// How far from straight down the camera looks, degrees.
    pub fn tilt(&self) -> f64 {
        (-self.rot[2][2]).clamp(-1.0, 1.0).acos().to_degrees()
    }
}

/// A flat thing lying on the table or the belt: a part, a mark, the edge of the belt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub shape: Shape,
    /// Centre, world mm.
    pub centre: [f64; 2],
    /// Height of its top face, world mm.
    pub z: f64,
    /// Direction of the long side, degrees from world +X towards +Y.
    pub angle: f64,
    pub color: [u8; 3],
}

impl Patch {
    fn reach(&self) -> f64 {
        self.shape.reach()
    }

    /// The colour of the patch at world point `p`; `None` off it.
    fn color_at(&self, p: [f64; 2]) -> Option<[u8; 3]> {
        let (dx, dy) = (p[0] - self.centre[0], p[1] - self.centre[1]);
        let (c, s) = (self.angle.to_radians().cos(), self.angle.to_radians().sin());
        let depth = self.shape.depth(dx * c + dy * s, -dx * s + dy * c)?;
        Some(self.shape.color_at(self.color, depth))
    }
}

/// What one camera of a virtual cell sees: the still background drawn once, the parts on it
/// drawn for every picture.
pub struct View {
    pub camera: Pinhole,
    base: Frame,
}

impl View {
    /// The camera over a plane at height `z` whose colour at world (x, y) is `background`.
    pub fn new(camera: Pinhole, z: f64, background: impl Fn([f64; 2]) -> [u8; 3]) -> Self {
        let [w, h] = camera.size;
        let mut base = Frame::filled(w, h, [0, 0, 0]);
        for py in 0..h {
            for px in 0..w {
                let color = camera
                    .on_plane(px as f64, py as f64, z)
                    .map_or([12, 12, 14], &background);
                base.set(px, py, lit(color, px, py, w as f64, h as f64));
            }
        }
        Self { camera, base }
    }

    /// The picture with `patches` on the background, the later ones on top.
    pub fn render(&self, patches: &[Patch]) -> Frame {
        let mut frame = self.base.clone();
        for patch in patches {
            self.paint(&mut frame, patch);
        }
        frame
    }

    /// Paint one patch, smoothing its edges by sampling every pixel 3 × 3 times.
    fn paint(&self, frame: &mut Frame, patch: &Patch) {
        let r = patch.reach();
        let corners = [[-r, -r], [r, -r], [r, r], [-r, r]].map(|[dx, dy]| {
            self.camera
                .project([patch.centre[0] + dx, patch.centre[1] + dy, patch.z])
        });
        let (mut u0, mut v0, mut u1, mut v1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for corner in corners {
            let Some([u, v]) = corner else {
                return;
            };
            u0 = u0.min(u);
            v0 = v0.min(v);
            u1 = u1.max(u);
            v1 = v1.max(v);
        }
        let (w, h) = (frame.width as f64, frame.height as f64);
        if u1 < 0.0 || v1 < 0.0 || u0 >= w || v0 >= h {
            return;
        }
        let x0 = (u0 - 2.0).floor().max(0.0) as u32;
        let y0 = (v0 - 2.0).floor().max(0.0) as u32;
        let x1 = (u1 + 2.0).ceil().min(w - 1.0) as u32;
        let y1 = (v1 + 2.0).ceil().min(h - 1.0) as u32;
        for py in y0..=y1 {
            for px in x0..=x1 {
                let (mut sum, mut hits) = ([0u32; 3], 0u32);
                for sy in 0..3 {
                    for sx in 0..3 {
                        let (u, v) = (
                            px as f64 + (sx as f64 - 1.0) / 3.0,
                            py as f64 + (sy as f64 - 1.0) / 3.0,
                        );
                        let color = self
                            .camera
                            .on_plane(u, v, patch.z)
                            .and_then(|p| patch.color_at(p));
                        if let Some(color) = color {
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
                let over = lit(sum.map(|v| (v / hits) as u8), px, py, w, h);
                let under = frame.pixel(px, py);
                let mix =
                    |k: usize| ((over[k] as u32 * hits + under[k] as u32 * (9 - hits)) / 9) as u8;
                frame.set(px, py, [mix(0), mix(1), mix(2)]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slanted() -> Pinhole {
        Pinhole::looking_at(
            [640, 480],
            900.0,
            [-500.0, -350.0, 250.0],
            [-500.0, 0.0, -400.0],
            [1.0, 0.0, 0.0],
        )
    }

    #[test]
    fn a_point_and_its_pixel_agree_both_ways() {
        let camera = slanted();
        for p in [[-500.0, 0.0], [-560.0, 40.0], [-430.0, -60.0]] {
            let [u, v] = camera.project([p[0], p[1], -400.0]).expect("in front");
            let back = camera.on_plane(u, v, -400.0).expect("on the plane");
            assert!((back[0] - p[0]).abs() < 1e-9 && (back[1] - p[1]).abs() < 1e-9);
        }
        // The point looked at is in the middle of the picture.
        let [u, v] = camera.project([-500.0, 0.0, -400.0]).unwrap();
        assert!((u - 320.0).abs() < 1e-9 && (v - 240.0).abs() < 1e-9);
        // World +X (the `up` given) shows towards the top.
        assert!(camera.project([-450.0, 0.0, -400.0]).unwrap()[1] < 240.0);
        let tilt = camera.tilt();
        assert!((tilt - 28.3).abs() < 0.2, "{tilt}");
    }

    #[test]
    fn a_camera_looking_straight_down_sees_x_right_and_y_up() {
        let camera = Pinhole::looking_at(
            [800, 600],
            1000.0,
            [0.0, 0.0, 200.0],
            [0.0, 0.0, -300.0],
            [0.0, 1.0, 0.0],
        );
        let middle = camera.project([0.0, 0.0, -300.0]).unwrap();
        let right = camera.project([10.0, 0.0, -300.0]).unwrap();
        let up = camera.project([0.0, 10.0, -300.0]).unwrap();
        assert!(right[0] > middle[0] && (right[1] - middle[1]).abs() < 1e-9);
        assert!(up[1] < middle[1] && (up[0] - middle[0]).abs() < 1e-9);
        assert!(camera.tilt() < 1e-6);
    }

    #[test]
    fn patches_are_drawn_where_they_lie() {
        let camera = slanted();
        let view = View::new(camera.clone(), -400.0, |_| [60, 62, 66]);
        let red = Patch {
            shape: Shape::Disc(20.0),
            centre: [-520.0, 30.0],
            z: -398.0,
            angle: 0.0,
            color: [208, 52, 44],
        };
        let frame = view.render(&[red]);
        let [u, v] = camera.project([-520.0, 30.0, -398.0]).unwrap();
        let p = frame.pixel(u.round() as u32, v.round() as u32);
        assert!(p[0] > 170 && p[1] < 90, "{p:?}");
        // Far from it: the background.
        let p = frame.pixel(20, 20);
        assert!(p[0] < 90, "{p:?}");
    }
}
