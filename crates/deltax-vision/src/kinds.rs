//! Kinds learned in the app: parts that look alike (one finder finds them all) told apart
//! by examples the user names. Each part found is described by how its brightness and
//! colour change round circles about its middle, as shares of its own brightness: the
//! description does not change when the part turns or is a little lighter. A part takes the
//! kind of the examples it is nearest to (the three nearest vote), once the examples are
//! measured against each other ("trained"); one far from every example is none of the kinds.
//! Pure Rust; no external program.

use crate::frame::{luma, Frame};
use deltax_contract::{KindModel, KindSample, PartKinds};

/// Circles round the middle of a part, out to its edge.
const RINGS: usize = 10;
/// Points looked at round each circle.
const AROUND: usize = 48;
/// How quickly the brightness changes round a circle: up to this many waves.
const WAVES: usize = 6;
/// The examples that vote.
const VOTERS: usize = 3;
/// The share of a part's reach looked at.
const INSIDE: f64 = 0.9;
/// A part this much farther from every example than examples are from their own kind is
/// none of the kinds taught.
const FARTHEST: f64 = 2.5;

/// What a part looks like, the same however it is turned: for each circle round its middle
/// (out to `radius` pixels), the mean brightness, how strongly it changes round the circle
/// (1 to [`WAVES`] waves), and the mean colour.
pub fn describe(frame: &Frame, centre: [f64; 2], radius: f64) -> Vec<f32> {
    // Inside the edge: where the edge falls moves by a fraction of a pixel.
    let radius = radius.max(2.0) * INSIDE;
    let mut light = [[0.0f64; AROUND]; RINGS];
    let mut colour = [[0.0f64; 3]; RINGS];
    for (ring, (light, colour)) in light.iter_mut().zip(colour.iter_mut()).enumerate() {
        let r = radius * (ring as f64 + 0.5) / RINGS as f64;
        for (k, seen) in light.iter_mut().enumerate() {
            let a = std::f64::consts::TAU * k as f64 / AROUND as f64;
            let p = sample(frame, centre[0] + r * a.cos(), centre[1] + r * a.sin());
            *seen = luma([p[0] as u8, p[1] as u8, p[2] as u8]) / 255.0;
            for (c, v) in colour.iter_mut().zip(p) {
                *c += v / 255.0 / AROUND as f64;
            }
        }
    }
    // A part a little lighter or darker all over is the same kind.
    let all = light.iter().flatten().sum::<f64>() / (RINGS * AROUND) as f64;
    let all = all.max(1e-3);
    let mut out = Vec::with_capacity(RINGS * (1 + WAVES + 3));
    for ring in 0..RINGS {
        let values = light[ring].map(|v| v / all);
        let mean = values.iter().sum::<f64>() / AROUND as f64;
        out.push(mean as f32);
        for wave in 1..=WAVES {
            let (mut re, mut im) = (0.0, 0.0);
            for (k, v) in values.iter().enumerate() {
                let a = std::f64::consts::TAU * (wave * k) as f64 / AROUND as f64;
                re += (v - mean) * a.cos();
                im += (v - mean) * a.sin();
            }
            out.push((re.hypot(im) * 2.0 / AROUND as f64) as f32);
        }
        // The colour without its brightness.
        let sum = colour[ring].iter().sum::<f64>().max(1e-6);
        for c in colour[ring] {
            out.push((c / sum) as f32);
        }
    }
    out
}

/// The colour at a point between pixels (bilinear); the edge colour past the edge.
fn sample(frame: &Frame, x: f64, y: f64) -> [f64; 3] {
    let (w, h) = (frame.width as f64 - 1.0, frame.height as f64 - 1.0);
    let (x, y) = (x.clamp(0.0, w), y.clamp(0.0, h));
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as u32, y0 as u32);
    let (x1, y1) = ((x0 + 1).min(w as u32), (y0 + 1).min(h as u32));
    let (a, b, c, d) = (
        frame.pixel(x0, y0),
        frame.pixel(x1, y0),
        frame.pixel(x0, y1),
        frame.pixel(x1, y1),
    );
    let mut out = [0.0; 3];
    for k in 0..3 {
        let top = a[k] as f64 * (1.0 - fx) + b[k] as f64 * fx;
        let bottom = c[k] as f64 * (1.0 - fx) + d[k] as f64 * fx;
        out[k] = top * (1.0 - fy) + bottom * fy;
    }
    out
}

/// The kind a part is, and how sure: the share of the nearest examples that agree.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub kind: String,
    pub score: f64,
    /// Nearer to some example than [`FARTHEST`] times the usual distance.
    pub known: bool,
}

/// Measure the examples against each other: their middle, how far an example usually is
/// from its own kind, and the share of examples that the others would put in another kind
/// (each left out in turn).
pub fn train(kinds: &PartKinds, now_ms: u64) -> Result<KindModel, String> {
    let samples = &kinds.samples;
    for name in &kinds.names {
        let n = samples.iter().filter(|s| &s.kind == name).count();
        if n < 2 {
            return Err(format!(
                "Give at least two examples of “{name}” (it has {n})."
            ));
        }
    }
    if kinds.names.len() < 2 {
        return Err("Name two kinds or more to tell apart.".into());
    }
    let size = samples[0].features.len();
    if samples.iter().any(|s| s.features.len() != size) {
        return Err(
            "The examples were taught by another version of the app: teach them again.".into(),
        );
    }
    let n = samples.len() as f64;
    let mut mean = vec![0.0f64; size];
    for s in samples {
        for (m, v) in mean.iter_mut().zip(&s.features) {
            *m += *v as f64 / n;
        }
    }
    // Every number is in the same unit (a share of the part's brightness): they are
    // weighed alike, and a number that hardly changes adds no noise.
    let scale = vec![1.0f32; size];
    let mut model = KindModel {
        mean: mean.iter().map(|&m| m as f32).collect(),
        scale,
        usual: 0.0,
        error: 0.0,
        trained_ms: now_ms,
        samples: samples.len() as u32,
    };
    // Each example against the others.
    let points: Vec<Vec<f64>> = samples.iter().map(|s| weigh(&model, &s.features)).collect();
    let mut wrong = 0;
    let mut own = Vec::new();
    for (i, s) in samples.iter().enumerate() {
        let others: Vec<(usize, &Vec<f64>)> =
            points.iter().enumerate().filter(|(j, _)| *j != i).collect();
        let near = nearest(
            &points[i],
            others.iter().map(|(j, p)| (&samples[*j].kind, *p)),
        );
        if vote(&near).0 != s.kind {
            wrong += 1;
        }
        if let Some(d) = near.iter().find(|(k, _)| *k == &s.kind).map(|(_, d)| *d) {
            own.push(d);
        }
    }
    own.sort_by(f64::total_cmp);
    model.usual = own
        .get(own.len() * 9 / 10)
        .copied()
        .unwrap_or(0.0)
        .max(1e-3);
    model.error = wrong as f64 / n;
    Ok(model)
}

/// The kind of a part described by `features`, by the examples of `kinds` and their model.
pub fn classify(kinds: &PartKinds, model: &KindModel, features: &[f32]) -> Option<Verdict> {
    if kinds.samples.is_empty() || features.len() != model.mean.len() {
        return None;
    }
    let point = weigh(model, features);
    let all: Vec<(&String, Vec<f64>)> = kinds
        .samples
        .iter()
        .map(|s| (&s.kind, weigh(model, &s.features)))
        .collect();
    let near = nearest(&point, all.iter().map(|(k, p)| (*k, p)));
    let (kind, score) = vote(&near);
    let closest = near.first().map_or(f64::MAX, |n| n.1);
    Some(Verdict {
        kind: kind.to_string(),
        score,
        known: closest <= FARTHEST * model.usual,
    })
}

fn weigh(model: &KindModel, features: &[f32]) -> Vec<f64> {
    features
        .iter()
        .zip(&model.mean)
        .zip(&model.scale)
        .map(|((v, m), s)| ((*v - *m) * *s) as f64)
        .collect()
}

/// The [`VOTERS`] nearest examples: kind and distance, nearest first.
fn nearest<'a>(
    point: &[f64],
    examples: impl Iterator<Item = (&'a String, &'a Vec<f64>)>,
) -> Vec<(&'a String, f64)> {
    let mut all: Vec<(&String, f64)> = examples
        .map(|(kind, p)| {
            let d = p
                .iter()
                .zip(point)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt();
            (kind, d)
        })
        .collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all.truncate(VOTERS);
    all
}

/// The kind most of the nearest examples are (the nearest one breaks a tie), and the share
/// that agree.
fn vote<'a>(near: &[(&'a String, f64)]) -> (&'a str, f64) {
    let mut best: Option<(&String, usize)> = None;
    for (kind, _) in near {
        let count = near.iter().filter(|(k, _)| k == kind).count();
        if best.is_none_or(|(_, c)| count > c) {
            best = Some((kind, count));
        }
    }
    match best {
        Some((kind, count)) => (kind.as_str(), count as f64 / near.len() as f64),
        None => ("", 0.0),
    }
}

/// A new example: what the part found at `centre` (radius `radius` pixels) looks like.
pub fn example(kind: &str, frame: &Frame, centre: [f64; 2], radius: f64) -> KindSample {
    KindSample {
        kind: kind.to_string(),
        features: describe(frame, centre, radius),
    }
}
