//! How fast the belt runs, measured with the camera: parts seen in pictures taken one after
//! the other are followed from picture to picture, and the slope of each one's positions
//! (robot mm) over time is the belt velocity.
//!
//! Two passes. First every part is paired with the nearest part of the same kind in the
//! picture before, and the median of those steps is a rough velocity (a few wrong pairs do
//! not move a median). Then parts are followed with that velocity predicting where each one
//! should be, and every part followed long enough gives its own velocity by least squares;
//! the answer is their mean, weighted by how long each was followed.
//!
//! The pictures must come fast enough that a part moves less than half the gap to its
//! neighbour between two of them.

use deltax_contract::BeltMeasurement;

/// One picture: when it was taken (s, any origin) and the clear parts in it: kind and robot
/// position, mm.
#[derive(Clone, Debug, Default)]
pub struct Sighting {
    pub at: f64,
    pub parts: Vec<(u32, [f64; 2])>,
}

/// A part must be followed over at least this many pictures…
const MIN_SAMPLES: usize = 4;
/// … and this long, s, to give a velocity.
const MIN_SPAN_S: f64 = 0.3;
/// How far a part may be from where it was predicted, mm, plus a share of its step.
const GATE_MM: f64 = 4.0;
const GATE_SHARE: f64 = 0.3;

struct Track {
    kind: u32,
    samples: Vec<(f64, [f64; 2])>,
}

impl Track {
    fn last(&self) -> (f64, [f64; 2]) {
        *self.samples.last().expect("a track has a sample")
    }

    fn span(&self) -> f64 {
        self.last().0 - self.samples[0].0
    }

    /// Least-squares velocity of the samples, mm/s.
    fn velocity(&self) -> Option<[f64; 2]> {
        let n = self.samples.len() as f64;
        let mt = self.samples.iter().map(|s| s.0).sum::<f64>() / n;
        let mx = self.samples.iter().map(|s| s.1[0]).sum::<f64>() / n;
        let my = self.samples.iter().map(|s| s.1[1]).sum::<f64>() / n;
        let (mut sx, mut sy, mut st) = (0.0, 0.0, 0.0);
        for &(t, [x, y]) in &self.samples {
            sx += (t - mt) * (x - mx);
            sy += (t - mt) * (y - my);
            st += (t - mt) * (t - mt);
        }
        (st > 1e-9).then(|| [sx / st, sy / st])
    }
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    Some(if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    })
}

/// The rough velocity: the median step between nearest parts of the same kind in two
/// pictures in a row.
fn rough_velocity(sightings: &[Sighting]) -> Option<[f64; 2]> {
    let (mut vx, mut vy) = (Vec::new(), Vec::new());
    for pair in sightings.windows(2) {
        let dt = pair[1].at - pair[0].at;
        if dt <= 1e-6 {
            continue;
        }
        for &(kind, p) in &pair[1].parts {
            let nearest = pair[0]
                .parts
                .iter()
                .filter(|(k, _)| *k == kind)
                .map(|(_, q)| *q)
                .min_by(|a, b| {
                    let d = |q: &[f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
                    d(a).total_cmp(&d(b))
                });
            if let Some(q) = nearest {
                vx.push((p[0] - q[0]) / dt);
                vy.push((p[1] - q[1]) / dt);
            }
        }
    }
    Some([median(vx)?, median(vy)?])
}

/// The belt velocity from pictures in time order. `Err` says in plain words what was
/// missing.
pub fn measure(sightings: &[Sighting]) -> Result<BeltMeasurement, String> {
    let pictures = sightings.len() as u32;
    let seconds = match (sightings.first(), sightings.last()) {
        (Some(a), Some(b)) => b.at - a.at,
        _ => 0.0,
    };
    if sightings.iter().filter(|s| !s.parts.is_empty()).count() < MIN_SAMPLES {
        return Err(
            "Too few pictures showed a part: put parts on the running belt, in the picture.".into(),
        );
    }
    let rough = rough_velocity(sightings).ok_or(
        "No part was seen in two pictures in a row: the belt may run too fast for the camera.",
    )?;

    let mut open: Vec<Track> = Vec::new();
    let mut done: Vec<Track> = Vec::new();
    for sighting in sightings {
        let mut taken = vec![false; sighting.parts.len()];
        let mut still_open = Vec::new();
        for mut track in open.drain(..) {
            let (t0, p0) = track.last();
            let dt = sighting.at - t0;
            let predicted = [p0[0] + rough[0] * dt, p0[1] + rough[1] * dt];
            let gate = GATE_MM + GATE_SHARE * rough[0].hypot(rough[1]) * dt;
            let best = sighting
                .parts
                .iter()
                .enumerate()
                .filter(|(i, (kind, _))| !taken[*i] && *kind == track.kind)
                .map(|(i, (_, p))| (i, (p[0] - predicted[0]).hypot(p[1] - predicted[1])))
                .filter(|&(_, d)| d <= gate)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            match best {
                Some((i, _)) => {
                    taken[i] = true;
                    track.samples.push((sighting.at, sighting.parts[i].1));
                    still_open.push(track);
                }
                // Not seen this time (left the picture, hidden): the track ends.
                None => done.push(track),
            }
        }
        open = still_open;
        for (i, &(kind, p)) in sighting.parts.iter().enumerate() {
            if !taken[i] {
                open.push(Track {
                    kind,
                    samples: vec![(sighting.at, p)],
                });
            }
        }
    }
    done.append(&mut open);

    let measured: Vec<([f64; 2], f64)> = done
        .iter()
        .filter(|t| t.samples.len() >= MIN_SAMPLES && t.span() >= MIN_SPAN_S)
        .filter_map(|t| Some((t.velocity()?, t.span())))
        .collect();
    if measured.is_empty() {
        return Err(
            "No part could be followed long enough: measure for longer, or with more parts on the belt."
                .into(),
        );
    }
    let total: f64 = measured.iter().map(|m| m.1).sum();
    let velocity = [
        measured.iter().map(|(v, w)| v[0] * w).sum::<f64>() / total,
        measured.iter().map(|(v, w)| v[1] * w).sum::<f64>() / total,
    ];
    let spread = (measured
        .iter()
        .map(|(v, w)| w * ((v[0] - velocity[0]).powi(2) + (v[1] - velocity[1]).powi(2)))
        .sum::<f64>()
        / total)
        .sqrt();
    Ok(BeltMeasurement {
        velocity,
        speed: velocity[0].hypot(velocity[1]),
        spread,
        tracks: measured.len() as u32,
        pictures,
        seconds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parts every `gap` mm along X, of two kinds, riding at `v`, seen every `dt` s, with
    /// a little noise and a part missed now and then.
    fn belt(v: [f64; 2], gap: f64, dt: f64, n: usize) -> Vec<Sighting> {
        let mut noise = 0x2545_f491_4f6c_dd1du64;
        let mut jitter = move || {
            noise ^= noise << 13;
            noise ^= noise >> 7;
            noise ^= noise << 17;
            (noise % 1000) as f64 / 1000.0 - 0.5
        };
        (0..n)
            .map(|i| {
                let at = i as f64 * dt;
                let mut parts = Vec::new();
                for k in -10..10 {
                    let x = k as f64 * gap + v[0] * at;
                    let y = 5.0 * (k % 3) as f64 + v[1] * at;
                    // The picture shows X from −100 to 100.
                    if x.abs() > 100.0 || (i as i64 * 3 + k).rem_euclid(11) == 0 {
                        continue;
                    }
                    parts.push((
                        (k.rem_euclid(2)) as u32,
                        [x + 0.15 * jitter(), y + 0.15 * jitter()],
                    ));
                }
                Sighting { at, parts }
            })
            .collect()
    }

    #[test]
    fn a_running_belt_is_measured_from_the_parts_it_carries() {
        let m = measure(&belt([30.0, -1.5], 45.0, 0.05, 60)).unwrap();
        assert!((m.velocity[0] - 30.0).abs() < 0.2, "{m:?}");
        assert!((m.velocity[1] + 1.5).abs() < 0.2, "{m:?}");
        assert!(m.tracks >= 4 && m.spread < 0.5, "{m:?}");
        // Faster, and pictures further apart.
        let m = measure(&belt([-120.0, 0.0], 60.0, 0.1, 40)).unwrap();
        assert!((m.velocity[0] + 120.0).abs() < 0.5, "{m:?}");
    }

    #[test]
    fn a_still_belt_measures_zero_and_nothing_to_follow_is_said() {
        let m = measure(&belt([0.0, 0.0], 45.0, 0.05, 30)).unwrap();
        assert!(m.speed < 0.1, "{m:?}");
        let empty = vec![Sighting::default(); 20];
        assert!(measure(&empty).unwrap_err().contains("Too few pictures"));
    }
}
