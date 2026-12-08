//! A picture in memory (RGB, 8 bits per channel) and the few measurements taken on it.

use deltax_contract::{Error, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// `width * height * 3` bytes, row by row from the top.
    pub rgb: Vec<u8>,
}

impl Frame {
    pub fn new(width: u32, height: u32, rgb: Vec<u8>) -> Result<Self> {
        if width == 0 || height == 0 || rgb.len() != width as usize * height as usize * 3 {
            return Err(Error::invalid("the picture has the wrong size"));
        }
        Ok(Self { width, height, rgb })
    }

    pub fn filled(width: u32, height: u32, color: [u8; 3]) -> Self {
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        for _ in 0..width as usize * height as usize {
            rgb.extend_from_slice(&color);
        }
        Self { width, height, rgb }
    }

    #[inline]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let i = (y as usize * self.width as usize + x as usize) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }

    #[inline]
    /// Draw a line `thick` pixels wide from `a` to `b` (pixels; outside parts are left out).
    pub fn draw_line(&mut self, a: [f64; 2], b: [f64; 2], color: [u8; 3], thick: f64) {
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let steps = (len * 2.0).ceil().max(1.0) as usize;
        let r = (thick / 2.0).max(0.5);
        let ri = r.ceil() as i64;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
            for dy in -ri..=ri {
                for dx in -ri..=ri {
                    if ((dx * dx + dy * dy) as f64) > r * r {
                        continue;
                    }
                    let (px, py) = (x.round() as i64 + dx, y.round() as i64 + dy);
                    if px >= 0 && py >= 0 && (px as u32) < self.width && (py as u32) < self.height {
                        self.set(px as u32, py as u32, color);
                    }
                }
            }
        }
    }

    pub fn set(&mut self, x: u32, y: u32, color: [u8; 3]) {
        let i = (y as usize * self.width as usize + x as usize) * 3;
        self.rgb[i..i + 3].copy_from_slice(&color);
    }

    /// A PNG or JPEG file's bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let image = image::load_from_memory(bytes)
            .map_err(|e| Error::invalid(format!("this is not a picture the app can read ({e})")))?
            .to_rgb8();
        let (width, height) = image.dimensions();
        Self::new(width, height, image.into_raw())
    }

    pub fn to_jpeg(&self, quality: u8) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode(
                &self.rgb,
                self.width,
                self.height,
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| Error::internal(format!("cannot encode the picture ({e})")))?;
        Ok(out)
    }

    /// The rectangle `x0..x1`, `y0..y1` of the picture (cut to it).
    pub fn crop(&self, x0: u32, y0: u32, x1: u32, y1: u32) -> Frame {
        let (x1, y1) = (x1.min(self.width), y1.min(self.height));
        let (x0, y0) = (x0.min(x1), y0.min(y1));
        if (x0, y0, x1, y1) == (0, 0, self.width, self.height) {
            return self.clone();
        }
        let (w, h) = (x1 - x0, y1 - y0);
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        for y in y0..y1 {
            let start = (y as usize * self.width as usize + x0 as usize) * 3;
            rgb.extend_from_slice(&self.rgb[start..start + w as usize * 3]);
        }
        Frame {
            width: w,
            height: h,
            rgb,
        }
    }

    /// The same picture at most `max_width` wide (averaging the pixels that fall together).
    pub fn scaled_down(&self, max_width: u32) -> Frame {
        if max_width == 0 || self.width <= max_width {
            return self.clone();
        }
        let width = max_width;
        let height = ((self.height as u64 * width as u64) / self.width as u64).max(1) as u32;
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        for y in 0..height {
            let y0 = (y as u64 * self.height as u64 / height as u64) as u32;
            let y1 = (((y + 1) as u64 * self.height as u64 / height as u64) as u32)
                .max(y0 + 1)
                .min(self.height);
            for x in 0..width {
                let x0 = (x as u64 * self.width as u64 / width as u64) as u32;
                let x1 = (((x + 1) as u64 * self.width as u64 / width as u64) as u32)
                    .max(x0 + 1)
                    .min(self.width);
                let mut sum = [0u32; 3];
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        let p = self.pixel(sx, sy);
                        sum[0] += p[0] as u32;
                        sum[1] += p[1] as u32;
                        sum[2] += p[2] as u32;
                    }
                }
                let n = (y1 - y0) * (x1 - x0);
                rgb.extend_from_slice(&[
                    (sum[0] / n) as u8,
                    (sum[1] / n) as u8,
                    (sum[2] / n) as u8,
                ]);
            }
        }
        Frame { width, height, rgb }
    }

    /// 0–100: how sharp the picture is. The mean strength of the edges on a grid of sample
    /// points; a picture out of focus scores low.
    pub fn sharpness(&self) -> f64 {
        if self.width < 3 || self.height < 3 {
            return 0.0;
        }
        let step = ((self.width.max(self.height)) / 400).max(1);
        let (mut sum, mut n) = (0.0f64, 0u64);
        let mut y = 1;
        while y < self.height - 1 {
            let mut x = 1;
            while x < self.width - 1 {
                let g = |dx: i32, dy: i32| {
                    luma(self.pixel((x as i32 + dx) as u32, (y as i32 + dy) as u32))
                };
                let lap = (4.0 * g(0, 0) - g(1, 0) - g(-1, 0) - g(0, 1) - g(0, -1)).abs();
                sum += lap;
                n += 1;
                x += step;
            }
            y += step;
        }
        // An average edge strength of 8 grey levels already reads as a crisp picture.
        (sum / n.max(1) as f64 * 12.5).min(100.0)
    }

    /// Share of pixels that are burnt out (every channel near the top), percent.
    pub fn clipped(&self) -> f64 {
        let step = ((self.width.max(self.height)) / 400).max(1) as usize;
        let (mut hot, mut n) = (0u64, 0u64);
        for y in (0..self.height as usize).step_by(step) {
            for x in (0..self.width as usize).step_by(step) {
                let p = self.pixel(x as u32, y as u32);
                if p[0] >= 250 && p[1] >= 250 && p[2] >= 250 {
                    hot += 1;
                }
                n += 1;
            }
        }
        hot as f64 * 100.0 / n.max(1) as f64
    }
}

/// Brightness as the eye sees it, 0–255.
#[inline]
pub fn luma(p: [u8; 3]) -> f64 {
    0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64
}

/// Hue in degrees (0–360), saturation and value 0–1.
#[inline]
pub fn hsv(p: [u8; 3]) -> (f64, f64, f64) {
    let (r, g, b) = (
        p[0] as f64 / 255.0,
        p[1] as f64 / 255.0,
        p[2] as f64 / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let hue = if delta <= f64::EPSILON {
        0.0
    } else if max == r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let saturation = if max <= f64::EPSILON {
        0.0
    } else {
        delta / max
    };
    (hue, saturation, max)
}

/// Smallest distance between two hues, degrees (0–180).
#[inline]
pub fn hue_distance(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_of_the_plain_colours() {
        let (h, s, v) = hsv([255, 0, 0]);
        assert!((h - 0.0).abs() < 1e-9 && (s - 1.0).abs() < 1e-9 && (v - 1.0).abs() < 1e-9);
        assert!((hsv([0, 255, 0]).0 - 120.0).abs() < 1e-9);
        assert!((hsv([0, 0, 255]).0 - 240.0).abs() < 1e-9);
        assert_eq!(hsv([128, 128, 128]).1, 0.0);
        assert!((hue_distance(350.0, 10.0) - 20.0).abs() < 1e-9);
    }

    #[test]
    fn a_picture_survives_jpeg_and_scaling() {
        let mut frame = Frame::filled(64, 40, [20, 20, 20]);
        for y in 10..30 {
            for x in 20..44 {
                frame.set(x, y, [200, 40, 40]);
            }
        }
        let back = Frame::decode(&frame.to_jpeg(90).unwrap()).unwrap();
        assert_eq!((back.width, back.height), (64, 40));
        let p = back.pixel(32, 20);
        assert!(p[0] > 170 && p[1] < 80, "{p:?}");
        let small = frame.scaled_down(32);
        assert_eq!((small.width, small.height), (32, 20));
        assert_eq!(small.pixel(16, 10), [200, 40, 40]);
        assert_eq!(frame.scaled_down(640), frame);
    }

    #[test]
    fn a_flat_picture_is_not_sharp_and_white_is_clipped() {
        let flat = Frame::filled(100, 100, [90, 90, 90]);
        assert_eq!(flat.sharpness(), 0.0);
        assert_eq!(flat.clipped(), 0.0);
        let mut busy = flat.clone();
        for y in 0..100 {
            for x in 0..100 {
                if (x + y) % 2 == 0 {
                    busy.set(x, y, [255, 255, 255]);
                }
            }
        }
        assert!(busy.sharpness() > 50.0);
        assert!((busy.clipped() - 50.0).abs() < 2.0);
    }
}
