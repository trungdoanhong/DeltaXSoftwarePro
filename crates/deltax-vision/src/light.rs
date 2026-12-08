//! Pictures of glossy and clear parts: reflections that burn out, parts seen only by their
//! rim on a backlight, and scenes too bright and too dark for one exposure.
//!
//! - [`deglare`]: a small burnt-out spot (a reflection) is filled in from what surrounds it,
//!   so it neither cuts a hole in a part found by its colour or brightness nor draws an
//!   outline of its own. A large burnt-out area is left alone: it may be a white part.
//! - [`fill_holes`]: on a backlight a clear part shows as a dark rim around the light that
//!   passes through it; what a part's pixels enclose is taken as part of it.
//! - [`fuse`]: several exposures of the same scene merged into one picture, each pixel
//!   mostly from the exposure that shows it best (exposure fusion, without pyramids).

use crate::frame::Frame;
use deltax_contract::{Error, Result};
use std::collections::VecDeque;

/// A channel this bright is burnt out.
pub const BURNT: u8 = 250;
/// The exposures of an HDR picture, as factors of the one set.
pub const HDR_EXPOSURES: [f64; 3] = [0.25, 1.0, 4.0];

/// `frame` with every burnt-out spot of at most `max_spot` pixels (and the pixel around it,
/// where it fades) filled in from its surroundings, from the outside in.
pub fn deglare(frame: &Frame, max_spot: usize) -> Frame {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let burnt: Vec<bool> = frame
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| p[0].max(p[1]).max(p[2]) >= BURNT)
        .collect();
    if !burnt.iter().any(|&b| b) {
        return frame.clone();
    }
    // Spots small enough to be reflections.
    let mut fill = vec![false; w * h];
    let mut seen = vec![false; w * h];
    let mut stack = Vec::new();
    let mut spot = Vec::new();
    for start in 0..w * h {
        if !burnt[start] || seen[start] {
            continue;
        }
        spot.clear();
        stack.push(start);
        seen[start] = true;
        while let Some(i) = stack.pop() {
            spot.push(i);
            for n in neighbours(i, w, h) {
                if burnt[n] && !seen[n] {
                    seen[n] = true;
                    stack.push(n);
                }
            }
        }
        if spot.len() <= max_spot {
            for &i in &spot {
                fill[i] = true;
                // The pixel around it is a blend of the reflection and the part.
                for n in neighbours(i, w, h) {
                    fill[n] = true;
                }
            }
        }
    }
    let mut out = frame.clone();
    // From the outside in: each pixel takes the mean of its neighbours already known.
    let mut known: Vec<bool> = fill.iter().map(|f| !f).collect();
    let mut layer: Vec<usize> = (0..w * h)
        .filter(|&i| fill[i] && neighbours(i, w, h).any(|n| known[n]))
        .collect();
    let mut queued = vec![false; w * h];
    for &i in &layer {
        queued[i] = true;
    }
    while !layer.is_empty() {
        let mut values = Vec::with_capacity(layer.len());
        for &i in &layer {
            let (mut sum, mut n) = ([0u32; 3], 0u32);
            for j in neighbours(i, w, h).filter(|&j| known[j]) {
                for (s, &c) in sum.iter_mut().zip(&out.rgb[j * 3..j * 3 + 3]) {
                    *s += c as u32;
                }
                n += 1;
            }
            values.push(sum.map(|s| (s / n.max(1)) as u8));
        }
        for (&i, value) in layer.iter().zip(values) {
            out.rgb[i * 3..i * 3 + 3].copy_from_slice(&value);
            known[i] = true;
        }
        let mut next = Vec::new();
        for &i in &layer {
            for n in neighbours(i, w, h) {
                if fill[n] && !known[n] && !queued[n] {
                    queued[n] = true;
                    next.push(n);
                }
            }
        }
        layer = next;
    }
    out
}

/// Set every pixel of `mask` (`w × h`, 1 = part) that the part's pixels enclose: the 0s not
/// reached from the border.
pub fn fill_holes(mask: &mut [u8], w: usize, h: usize) {
    if w == 0 || h == 0 {
        return;
    }
    let mut outside = vec![false; w * h];
    let mut queue = VecDeque::new();
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        if (x == 0 || y == 0 || x == w - 1 || y == h - 1) && mask[i] == 0 {
            outside[i] = true;
            queue.push_back(i);
        }
    }
    // Background reaches across 4 neighbours only: a rim drawn with diagonal steps still
    // closes.
    while let Some(i) = queue.pop_front() {
        let (x, y) = (i % w, i / w);
        let mut go = |j: usize| {
            if mask[j] == 0 && !outside[j] {
                outside[j] = true;
                queue.push_back(j);
            }
        };
        if x > 0 {
            go(i - 1);
        }
        if x + 1 < w {
            go(i + 1);
        }
        if y > 0 {
            go(i - w);
        }
        if y + 1 < h {
            go(i + w);
        }
    }
    for i in 0..w * h {
        if mask[i] == 0 && !outside[i] {
            mask[i] = 1;
        }
    }
}

/// `frame` as the camera would show it at `k` times its exposure: every channel `k` times as
/// bright, what goes past white burnt out. (The practice cameras' way to take an exposure of
/// a picture they drew at the usual one.)
pub fn exposed(frame: &Frame, k: f64) -> Frame {
    let mut out = frame.clone();
    for c in out.rgb.iter_mut() {
        *c = (*c as f64 * k).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// One picture from exposures of the same scene: each pixel a mean of the exposures,
/// weighted by how well each shows it (best halfway between black and burnt out).
pub fn fuse(frames: &[Frame]) -> Result<Frame> {
    let first = frames
        .first()
        .ok_or_else(|| Error::invalid("no pictures to merge"))?;
    if frames
        .iter()
        .any(|f| f.width != first.width || f.height != first.height)
    {
        return Err(Error::invalid(
            "the pictures to merge are not the same size",
        ));
    }
    let mut out = first.clone();
    for i in 0..first.rgb.len() / 3 {
        let (mut sum, mut total) = ([0f64; 3], 0f64);
        for f in frames {
            let p = &f.rgb[i * 3..i * 3 + 3];
            let level = (0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64) / 255.0;
            let weight = (-(level - 0.5).powi(2) / (2.0 * 0.2 * 0.2)).exp() + 1e-6;
            for (s, &c) in sum.iter_mut().zip(p) {
                *s += weight * c as f64;
            }
            total += weight;
        }
        for (c, s) in out.rgb[i * 3..i * 3 + 3].iter_mut().zip(sum) {
            *c = (s / total).round().clamp(0.0, 255.0) as u8;
        }
    }
    Ok(out)
}

/// How many pixels of `frame` are burnt out.
pub fn burnt_out(frame: &Frame) -> usize {
    frame
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|p| p[0].max(p[1]).max(p[2]) >= BURNT)
        .count()
}

fn neighbours(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = ((i % w) as i64, (i / w) as i64);
    (-1..=1i64)
        .flat_map(move |dy| (-1..=1i64).map(move |dx| (dx, dy)))
        .filter(|&(dx, dy)| dx != 0 || dy != 0)
        .map(move |(dx, dy)| (x + dx, y + dy))
        .filter(move |&(nx, ny)| nx >= 0 && ny >= 0 && nx < w as i64 && ny < h as i64)
        .map(move |(nx, ny)| ny as usize * w + nx as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_reflection_is_filled_in_and_a_white_part_is_left() {
        let mut frame = Frame::filled(40, 20, [200, 40, 30]);
        // A reflection: 3 × 3 burnt out, with a fading pixel around it.
        for y in 4..7 {
            for x in 4..7 {
                frame.set(x, y, [255, 255, 255]);
            }
        }
        frame.set(3, 5, [240, 180, 170]);
        // A white part: 12 × 12 burnt out.
        for y in 4..16 {
            for x in 22..34 {
                frame.set(x, y, [255, 255, 255]);
            }
        }
        let out = deglare(&frame, 20);
        for (x, y) in [(5, 5), (4, 4), (3, 5)] {
            assert_eq!(out.pixel(x, y), [200, 40, 30], "{x}, {y}");
        }
        assert_eq!(out.pixel(28, 10), [255, 255, 255]);
        assert_eq!(burnt_out(&out), 144);
    }

    #[test]
    fn a_rim_closes_round_what_it_encloses() {
        let (w, h) = (12, 10);
        let mut mask = vec![0u8; w * h];
        for y in 2..8 {
            for x in 2..9 {
                if x == 2 || x == 8 || y == 2 || y == 7 {
                    mask[y * w + x] = 1;
                }
            }
        }
        fill_holes(&mut mask, w, h);
        assert_eq!(mask.iter().filter(|&&m| m == 1).count(), 7 * 6);
        assert_eq!(mask[0], 0);
    }

    #[test]
    fn exposures_merge_into_one_picture_with_nothing_burnt_out() {
        // A dark area and a bright one, as three exposures would show them.
        let shot = |k: f64| {
            let mut f = Frame::filled(2, 1, [0, 0, 0]);
            f.set(0, 0, [(20.0 * k).min(255.0) as u8; 3]);
            f.set(1, 0, [(600.0 * k).min(255.0) as u8; 3]);
            f
        };
        let frames: Vec<Frame> = HDR_EXPOSURES.iter().map(|&k| shot(k)).collect();
        let merged = fuse(&frames).unwrap();
        assert_eq!(burnt_out(&frames[1]), 1);
        assert_eq!(burnt_out(&merged), 0);
        // The dark area comes mostly from the long exposure, the bright one from the short.
        assert!(merged.pixel(0, 0)[0] > 40, "{:?}", merged.pixel(0, 0));
        assert!(merged.pixel(1, 0)[0] < 200, "{:?}", merged.pixel(1, 0));
    }
}
