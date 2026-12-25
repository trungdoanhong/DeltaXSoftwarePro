//! Teaching a part from one sample: the user draws a box around it, the app works out how
//! to tell it from the table (by colour or by brightness, or by its outline when it looks
//! like the table), how big it is and whether it is round — and says how well that works
//! on this picture.

use crate::detect::{blobs, find_part, find_shape, job_scale, mask, matches, Blob, Window};
use crate::frame::{hsv, luma, Frame};
use crate::{ocr, shape};
use deltax_contract::{
    Error, Finder, PartShape, Result, TaughtAt, TeachBox, TeachBy, TeachProposal, TeachQuality,
    VisionJob, VisionPart,
};

/// Outline colours of new parts, in turn.
const COLORS: [&str; 6] = [
    "#22c55e", "#3b82f6", "#f59e0b", "#ec4899", "#14b8a6", "#a855f7",
];

/// Share of its outline a part found by its shape must show, unless the user says other.
pub const MIN_SCORE: f64 = 0.7;

/// What the sample inside `sample` (frame pixels) is as a part of `job`: found the way
/// `sample.by` says; without, by its look when it stands out from the table, else by its
/// outline.
pub fn propose(frame: &Frame, job: &VisionJob, sample: TeachBox) -> Result<TeachProposal> {
    // Reflections on the sample are filled in as detection will fill them.
    let area = sample.width * sample.height;
    let prepared = crate::detect::prepared(frame, job, job_scale(frame, job), Some(area));
    let frame: &Frame = &prepared;
    match sample.by {
        Some(TeachBy::Look) => propose_look(frame, job, &sample),
        Some(TeachBy::Shape) => propose_shape(frame, job, &sample),
        Some(TeachBy::Text) => propose_text(frame, job, &sample),
        None => {
            let look = propose_look(frame, job, &sample)?;
            if look.quality != TeachQuality::Poor {
                return Ok(look);
            }
            match propose_shape(frame, job, &sample) {
                Ok(outline) if outline.found > 0 => Ok(outline),
                _ => Ok(look),
            }
        }
    }
}

/// The sample found by its outline.
fn propose_shape(frame: &Frame, job: &VisionJob, sample: &TeachBox) -> Result<TeachProposal> {
    let inside = clip(frame, sample.x, sample.y, sample.width, sample.height)
        .filter(|w| w.width() >= 12 && w.height() >= 12)
        .ok_or_else(|| Error::invalid("Draw a box around one part: this box is too small."))?;
    let taught = shape::teach(frame, inside, &sample.ignore)?;
    let scale = job_scale(frame, job);
    let mut model = taught.model;
    // Kept in pixels of the job's image, like every size of a part.
    model.pixel /= scale;
    let turns = model.turns;
    let mut part = new_part(job);
    part.finder = Finder::Shape {
        min_score: MIN_SCORE,
    };
    part.shape = if turns == 0 {
        PartShape::Circle
    } else {
        PartShape::Any
    };
    part.width = taught.width / scale;
    part.length = taught.length / scale;
    part.taught_at = Some(TaughtAt {
        u: taught.centre[0] / scale,
        v: taught.centre[1] / scale,
        angle: model.angle,
    });
    part.model = Some(model);
    let window = Window::of(frame, job.region.as_ref(), scale);
    let found = find_shape(frame, &part, window, scale, MIN_SCORE, None)
        .iter()
        .filter(|f| f.unclear.is_none())
        .count() as u32;
    // An outline of a few dozen points places a part well; fewer is a faint or tiny one.
    let quality = match (found, taught.edges.len()) {
        (0, _) => TeachQuality::Poor,
        (_, n) if n >= 60 => TeachQuality::Good,
        _ => TeachQuality::Fair,
    };
    Ok(TeachProposal {
        part,
        found,
        quality,
        edges: taught.edges,
    })
}

/// Least likeness of each character of a line read as text, unless the user says other.
pub const TEXT_SCORE: f64 = 0.75;

/// The line of text in the box, its characters taught as `sample.text` says: a new text
/// part, or more characters for the text part `sample.part`.
fn propose_text(frame: &Frame, job: &VisionJob, sample: &TeachBox) -> Result<TeachProposal> {
    let text = sample.text.as_deref().unwrap_or("").trim();
    if text.is_empty() {
        return Err(Error::invalid("Type what the line in the box says."));
    }
    let inside = clip(frame, sample.x, sample.y, sample.width, sample.height)
        .filter(|w| w.width() >= 12 && w.height() >= 8)
        .ok_or_else(|| {
            Error::invalid("Draw a box around one line of text: this box is too small.")
        })?;
    let scale = job_scale(frame, job);
    let existing = match sample.part {
        Some(id) => Some(
            job.parts
                .iter()
                .find(|p| p.id == id && matches!(p.finder, Finder::Text { .. }))
                .ok_or_else(|| Error::invalid("That part does not read text."))?
                .clone(),
        ),
        None => None,
    };
    let before = existing
        .as_ref()
        .and_then(|p| p.font.as_ref())
        .map(|f| ocr::Font::of(f, scale));
    let gray = shape::Gray::of(frame, inside);
    let font = ocr::teach(&gray, text, before.as_ref(), sample.reads.map(|r| r.way()))
        .map_err(Error::invalid)?;
    let mut part = existing.unwrap_or_else(|| {
        let mut part = new_part(job);
        part.name = format!("Text {}", part.id);
        part.finder = Finder::Text {
            format: ocr::suggest_format(text),
            min_score: TEXT_SCORE,
        };
        part
    });
    part.width = font.height / scale;
    part.length = sample.width.max(sample.height) / scale;
    part.font = Some(font.stored(scale));
    // How many lines of its format the picture shows.
    let (format, min_score) = match &part.finder {
        Finder::Text { format, min_score } => (format.clone(), *min_score),
        _ => (String::new(), TEXT_SCORE),
    };
    let window = Window::of(frame, job.region.as_ref(), scale);
    let found = ocr::read(&shape::Gray::of(frame, window), &font, &format, min_score).len() as u32;
    let quality = if found == 0 {
        TeachQuality::Poor
    } else {
        TeachQuality::Good
    };
    Ok(TeachProposal {
        part,
        found,
        quality,
        edges: Vec::new(),
    })
}

/// A part of `job` with the next number and colour, to fill in.
fn new_part(job: &VisionJob) -> VisionPart {
    let id = job.parts.iter().map(|p| p.id).max().unwrap_or(0) + 1;
    VisionPart {
        id,
        name: format!("Part {id}"),
        color: COLORS[(id as usize + COLORS.len() - 1) % COLORS.len()].to_string(),
        tolerance: 0.25,
        enabled: true,
        ..VisionPart::default()
    }
}

/// The sample found by its colour or its brightness.
fn propose_look(frame: &Frame, job: &VisionJob, sample: &TeachBox) -> Result<TeachProposal> {
    let inside = clip(frame, sample.x, sample.y, sample.width, sample.height)
        .filter(|w| w.width() >= 6 && w.height() >= 6)
        .ok_or_else(|| Error::invalid("Draw a box around one part: this box is too small."))?;
    let margin = (0.35 * inside.width().min(inside.height()) as f64).max(6.0);
    let around = clip(
        frame,
        inside.x0 as f64 - margin,
        inside.y0 as f64 - margin,
        inside.width() as f64 + 2.0 * margin,
        inside.height() as f64 + 2.0 * margin,
    )
    .unwrap_or(inside);
    // The middle of the box is the part for sure; the band around the box is the table.
    let core = Window {
        x0: inside.x0 + inside.width() as u32 / 4,
        y0: inside.y0 + inside.height() as u32 / 4,
        x1: inside.x1 - inside.width() as u32 / 4,
        y1: inside.y1 - inside.height() as u32 / 4,
    };
    let part_look = Look::of(frame, core, None);
    let table_look = Look::of(frame, around, Some(inside));

    let mut candidates = vec![brightness_finder(&part_look, &table_look)];
    if let Some(color) = color_finder(&part_look) {
        candidates.push(color);
    }
    let (finder, separation) = candidates
        .into_iter()
        .map(|finder| {
            let hit = share(frame, &finder, core, None);
            let leak = share(frame, &finder, around, Some(inside));
            // Colour survives shadows and lamps better: it wins a tie.
            let bonus = if matches!(finder, Finder::Color { .. }) {
                0.03
            } else {
                0.0
            };
            (finder, hit - leak + bonus)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .expect("there is always a brightness candidate");

    let scale = job_scale(frame, job);
    let blob = sample_blob(frame, &finder, around, inside);
    let (width, length, round) = match &blob {
        Some(b) => (b.width, b.length, b.round),
        None => {
            let (w, h) = (inside.width() as f64, inside.height() as f64);
            (w.min(h), w.max(h), false)
        }
    };
    // Kept so the size can be measured in mm here once the camera is calibrated.
    let taught_at = match &blob {
        Some(b) => TaughtAt {
            u: (b.cx + around.x0 as f64) / scale,
            v: (b.cy + around.y0 as f64) / scale,
            angle: b.angle,
        },
        None => TaughtAt {
            u: (inside.x0 + inside.x1) as f64 / 2.0 / scale,
            v: (inside.y0 + inside.y1) as f64 / 2.0 / scale,
            angle: if inside.width() >= inside.height() {
                0.0
            } else {
                90.0
            },
        },
    };
    let part = VisionPart {
        finder,
        shape: if round {
            PartShape::Circle
        } else {
            PartShape::Any
        },
        width: width / scale,
        length: length / scale,
        taught_at: Some(taught_at),
        ..new_part(job)
    };
    let window = Window::of(frame, job.region.as_ref(), scale);
    let found = find_part(frame, &part, window, scale, None, job.light.backlight)
        .iter()
        .filter(|f| f.unclear.is_none())
        .count() as u32;
    let quality = match (&blob, found) {
        (None, _) | (_, 0) => TeachQuality::Poor,
        _ if separation >= 0.85 => TeachQuality::Good,
        _ if separation >= 0.6 => TeachQuality::Fair,
        _ => TeachQuality::Poor,
    };
    Ok(TeachProposal {
        part,
        found,
        quality,
        edges: Vec::new(),
    })
}

fn clip(frame: &Frame, x: f64, y: f64, width: f64, height: f64) -> Option<Window> {
    let x0 = x.round().clamp(0.0, frame.width as f64) as u32;
    let y0 = y.round().clamp(0.0, frame.height as f64) as u32;
    let x1 = (x + width).round().clamp(0.0, frame.width as f64) as u32;
    let y1 = (y + height).round().clamp(0.0, frame.height as f64) as u32;
    (x1 > x0 && y1 > y0).then_some(Window { x0, y0, x1, y1 })
}

fn each(window: Window, skip: Option<Window>, mut f: impl FnMut(u32, u32)) {
    for y in window.y0..window.y1 {
        for x in window.x0..window.x1 {
            if let Some(s) = skip {
                if x >= s.x0 && x < s.x1 && y >= s.y0 && y < s.y1 {
                    continue;
                }
            }
            f(x, y);
        }
    }
}

/// Share (0–1) of the pixels of `window` (without `skip`) that `finder` accepts.
fn share(frame: &Frame, finder: &Finder, window: Window, skip: Option<Window>) -> f64 {
    let (mut hit, mut n) = (0u64, 0u64);
    each(window, skip, |x, y| {
        n += 1;
        hit += matches(finder, frame.pixel(x, y)) as u64;
    });
    if n == 0 {
        0.0
    } else {
        hit as f64 / n as f64
    }
}

/// Colour and brightness of an area.
struct Look {
    /// 0–1.
    brightness: f64,
    saturation: f64,
    value: f64,
    /// Mean hue of the coloured pixels, degrees, and how much they agree (0–1).
    hue: f64,
    hue_agreement: f64,
    /// Spread of the hue around its mean, degrees.
    hue_spread: f64,
}

impl Look {
    fn of(frame: &Frame, window: Window, skip: Option<Window>) -> Self {
        let (mut n, mut l, mut s, mut v) = (0.0f64, 0.0, 0.0, 0.0);
        let (mut hx, mut hy, mut hw) = (0.0f64, 0.0, 0.0);
        each(window, skip, |x, y| {
            let p = frame.pixel(x, y);
            let (hue, sat, val) = hsv(p);
            n += 1.0;
            l += luma(p) / 255.0;
            s += sat;
            v += val;
            // Grey pixels have no hue worth counting.
            let weight = sat * val;
            hx += weight * hue.to_radians().cos();
            hy += weight * hue.to_radians().sin();
            hw += weight;
        });
        let n = n.max(1.0);
        let hue = hy.atan2(hx).to_degrees().rem_euclid(360.0);
        let hue_agreement = if hw > 1e-9 { hx.hypot(hy) / hw } else { 0.0 };
        let mut spread = 0.0;
        if hw > 1e-9 {
            each(window, skip, |x, y| {
                let (h, sat, val) = hsv(frame.pixel(x, y));
                let d = crate::frame::hue_distance(h, hue);
                spread += sat * val * d * d;
            });
            spread = (spread / hw).sqrt();
        }
        Self {
            brightness: l / n,
            saturation: s / n,
            value: v / n,
            hue,
            hue_agreement,
            hue_spread: spread,
        }
    }
}

fn brightness_finder(part: &Look, table: &Look) -> Finder {
    Finder::Brightness {
        brighter: part.brightness >= table.brightness,
        threshold: ((part.brightness + table.brightness) / 2.0).clamp(0.02, 0.98),
    }
}

/// A colour rule, when the sample has a colour of its own.
fn color_finder(part: &Look) -> Option<Finder> {
    if part.saturation < 0.2 || part.hue_agreement < 0.7 {
        return None;
    }
    Some(Finder::Color {
        hue: part.hue.round(),
        hue_tolerance: (2.5 * part.hue_spread + 10.0).clamp(14.0, 40.0).round(),
        saturation_min: round2((part.saturation * 0.5).max(0.12)),
        value_min: round2((part.value * 0.4).max(0.08)),
    })
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The blob of `finder` that the sample box is about, measured in frame pixels.
fn sample_blob(frame: &Frame, finder: &Finder, around: Window, inside: Window) -> Option<Blob> {
    let mask = mask(frame, finder, around);
    let (cx, cy) = (
        (inside.x0 + inside.x1) as f64 / 2.0 - around.x0 as f64,
        (inside.y0 + inside.y1) as f64 / 2.0 - around.y0 as f64,
    );
    let reach = 0.5 * inside.width().min(inside.height()) as f64;
    blobs(&mask, around.width(), around.height(), 12)
        .into_iter()
        .filter(|b| (b.cx - cx).hypot(b.cy - cy) <= reach)
        // A blob that runs out of the search area is the table, not the part.
        .filter(|b| {
            !(b.min_x == 0
                && b.min_y == 0
                && b.max_x as usize + 1 >= around.width()
                && b.max_y as usize + 1 >= around.height())
        })
        .max_by(|a, b| a.area.total_cmp(&b.area))
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltax_contract::JobOutput;

    fn job() -> VisionJob {
        VisionJob {
            id: "job".into(),
            name: "Job".into(),
            camera: None,
            image_size: Some([320, 240]),
            region: None,
            parts: Vec::new(),
            output: JobOutput::default(),
            belt: None,
            detector: None,
            light: Default::default(),
            bin: None,
            more_cameras: Vec::new(),
            revision: 0,
        }
    }

    fn disc(frame: &mut Frame, cx: f64, cy: f64, r: f64, color: [u8; 3]) {
        for y in 0..frame.height {
            for x in 0..frame.width {
                if (x as f64 - cx).hypot(y as f64 - cy) <= r {
                    frame.set(x, y, color);
                }
            }
        }
    }

    fn rect(frame: &mut Frame, x0: u32, y0: u32, x1: u32, y1: u32, color: [u8; 3]) {
        for y in y0..y1 {
            for x in x0..x1 {
                frame.set(x, y, color);
            }
        }
    }

    #[test]
    fn a_coloured_disc_is_taught_by_colour_as_a_circle() {
        let mut frame = Frame::filled(320, 240, [70, 72, 75]);
        for (x, y) in [(80.0, 70.0), (200.0, 60.0), (150.0, 170.0)] {
            disc(&mut frame, x, y, 16.0, [205, 45, 40]);
        }
        disc(&mut frame, 260.0, 180.0, 16.0, [40, 80, 200]);
        let sample = TeachBox {
            x: 60.0,
            y: 50.0,
            width: 40.0,
            height: 40.0,
            ..Default::default()
        };
        let proposal = propose(&frame, &job(), sample).unwrap();
        assert!(
            matches!(proposal.part.finder, Finder::Color { hue, .. } if hue_near(hue, 2.0)),
            "{:?}",
            proposal.part.finder
        );
        assert_eq!(proposal.part.shape, PartShape::Circle);
        assert!(
            (proposal.part.width - 32.0).abs() < 1.6,
            "{}",
            proposal.part.width
        );
        assert_eq!(proposal.found, 3);
        assert_eq!(proposal.quality, TeachQuality::Good);
        assert_eq!(proposal.part.id, 1);
    }

    fn hue_near(hue: f64, target: f64) -> bool {
        crate::frame::hue_distance(hue, target) < 6.0
    }

    #[test]
    fn a_grey_part_is_taught_by_brightness_with_its_size() {
        let mut frame = Frame::filled(320, 240, [35, 35, 38]);
        rect(&mut frame, 100, 80, 160, 104, [225, 225, 222]);
        rect(&mut frame, 200, 150, 260, 174, [225, 225, 222]);
        let mut job = job();
        job.parts.push(VisionPart {
            id: 4,
            ..VisionPart::default()
        });
        let sample = TeachBox {
            x: 94.0,
            y: 74.0,
            width: 72.0,
            height: 36.0,
            ..Default::default()
        };
        let proposal = propose(&frame, &job, sample).unwrap();
        assert!(matches!(
            proposal.part.finder,
            Finder::Brightness { brighter: true, .. }
        ));
        assert_eq!(proposal.part.shape, PartShape::Any);
        assert!(
            (proposal.part.width - 24.0).abs() < 1.5 && (proposal.part.length - 60.0).abs() < 1.5
        );
        assert_eq!(proposal.found, 2);
        assert_eq!(proposal.part.id, 5, "ids go on after the biggest one");
        // Where it was taught, to measure it in mm once the camera is calibrated.
        let at = proposal.part.taught_at.expect("taught_at");
        assert!(
            (at.u - 130.0).abs() < 1.5 && (at.v - 92.0).abs() < 1.5,
            "{at:?}"
        );
        assert!(
            at.angle.abs() < 3.0,
            "the long side lies along the picture: {at:?}"
        );
    }

    #[test]
    fn a_sample_that_looks_like_the_table_is_poor_and_a_tiny_box_is_refused() {
        let frame = Frame::filled(320, 240, [90, 90, 90]);
        let sample = TeachBox {
            x: 100.0,
            y: 100.0,
            width: 40.0,
            height: 40.0,
            ..Default::default()
        };
        let proposal = propose(&frame, &job(), sample).unwrap();
        assert_eq!(proposal.quality, TeachQuality::Poor);
        let tiny = TeachBox {
            x: 10.0,
            y: 10.0,
            width: 3.0,
            height: 3.0,
            ..Default::default()
        };
        assert!(propose(&frame, &job(), tiny).is_err());
    }

    #[test]
    fn sizes_are_kept_in_the_pixels_of_the_image_the_job_was_made_on() {
        // The job was made on 320 × 240, the camera now gives 640 × 480.
        let mut frame = Frame::filled(640, 480, [70, 72, 75]);
        disc(&mut frame, 200.0, 200.0, 32.0, [205, 45, 40]);
        let sample = TeachBox {
            x: 160.0,
            y: 160.0,
            width: 80.0,
            height: 80.0,
            ..Default::default()
        };
        let proposal = propose(&frame, &job(), sample).unwrap();
        assert!(
            (proposal.part.width - 32.5).abs() < 1.5,
            "{}",
            proposal.part.width
        );
        assert_eq!(proposal.found, 1);
    }
}
