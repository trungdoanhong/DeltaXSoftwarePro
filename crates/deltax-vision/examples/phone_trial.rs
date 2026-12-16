//! The phone trial of roadmap stage 39 (a): how well a phone finds itself against a printed
//! Delta X sheet, from the recordings the trial's page makes (`tools/phone-trial`).
//!
//! ```text
//! cargo run --release -p deltax-vision --example phone_trial -- sheet sheet.svg [--square 24]
//! cargo run --release -p deltax-vision --example phone_trial -- qr <text> qr.svg
//! cargo run --release -p deltax-vision --example phone_trial -- report <folder> [--square 24]
//! cargo run --release -p deltax-vision --example phone_trial -- live <folder> [--square 24]
//! ```
//!
//! `report` teaches the camera from the newest "calibrate" recording, then finds the phone's
//! pose in every picture of the others and writes, per recording, the numbers the roadmap
//! asks for (held still: how much the pose wanders; along a ruler: the length of a 100 mm
//! slide; painting in the air: how often the sheet is lost, and how far the gyroscope's
//! clock is from the camera's), into `report.txt`, with each pose in `<name>.poses.csv`.
//!
//! `live` is the live view's worker (`serve.mjs` runs it): pictures come on stdin and each
//! gets the phone's pose as one JSON line on stdout, with the camera taught from the
//! folder's newest "calibrate" recording, or guessed when there is none.

use deltax_vision::charuco;
use deltax_vision::codes::qr;
use deltax_vision::frame::Frame;
use deltax_vision::pose::{self, Camera, Pose, View};
use serde_json::Value;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let square = take(&mut args, "--square")
        .map(|s| s.parse::<f64>().expect("--square is a number of mm"))
        .unwrap_or(24.0);
    let result = match args.first().map(String::as_str) {
        Some("sheet") if args.len() == 2 => {
            std::fs::write(&args[1], charuco::phone_sheet_svg(square)).map_err(|e| e.to_string())
        }
        Some("qr") if args.len() == 3 => qr_svg(&args[1], &args[2]),
        Some("report") if args.len() == 2 => report(Path::new(&args[1]), square),
        Some("synth") if args.len() == 2 => synth(Path::new(&args[1]), square),
        Some("find") if args.len() == 2 => find(Path::new(&args[1])),
        Some("live") if args.len() == 2 => live(Path::new(&args[1]), square),
        _ => Err(
            "usage: phone_trial sheet <out.svg> | qr <text> <out.svg> | report <folder> | \
             live <folder> [--square mm]"
                .into(),
        ),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn take(args: &mut Vec<String>, name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    let value = args.get(i + 1).cloned();
    args.drain(i..(i + 2).min(args.len()));
    value
}

/// Whether a picture shows a Delta X sheet, and which.
fn find(path: &Path) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let frame = Frame::decode(&bytes).map_err(|e| e.to_string())?;
    let found = charuco::find_on_sheet(&frame)?;
    println!(
        "{} × {} sheet, markers on parity {}, {} markers read, {} corners",
        found.squares,
        found.squares,
        found.parity,
        found.markers,
        found.corners.len()
    );
    Ok(())
}

fn qr_svg(text: &str, out: &str) -> Result<(), String> {
    let grid = qr::make(text, qr::Level::M).ok_or("the text is too long for a QR code")?;
    let n = grid.cols;
    let side = n + 8;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {side} {side}\" width=\"{}\" \
         height=\"{}\" shape-rendering=\"crispEdges\"><rect width=\"{side}\" height=\"{side}\" \
         fill=\"#fff\"/><g fill=\"#000\">",
        side * 8,
        side * 8
    );
    for r in 0..grid.rows {
        for c in 0..n {
            if grid.at(r, c) {
                let _ = write!(
                    svg,
                    "<rect x=\"{}\" y=\"{}\" width=\"1\" height=\"1\"/>",
                    c + 4,
                    r + 4
                );
            }
        }
    }
    svg.push_str("</g></svg>\n");
    std::fs::write(out, svg).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------
// Recordings.

struct Recording {
    name: String,
    kind: String,
    head: Value,
    /// Each picture: its time (ms, the page's clock) and its JPEG bytes.
    frames: Vec<(f64, Vec<u8>)>,
}

fn read(path: &Path) -> Result<Recording, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let bad = || format!("{}: not a Delta X phone recording", path.display());
    if bytes.len() < 4 {
        return Err(bad());
    }
    let n = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let head: Value =
        serde_json::from_slice(bytes.get(4..4 + n).ok_or_else(bad)?).map_err(|_| bad())?;
    if head["format"] != "deltax-phone-recording" {
        return Err(bad());
    }
    let body = &bytes[4 + n..];
    let mut frames = Vec::new();
    for f in head["frames"].as_array().ok_or_else(bad)? {
        let (t, offset, length) = (
            f["t"].as_f64().ok_or_else(bad)?,
            f["offset"].as_u64().ok_or_else(bad)? as usize,
            f["length"].as_u64().ok_or_else(bad)? as usize,
        );
        frames.push((
            t,
            body.get(offset..offset + length).ok_or_else(bad)?.to_vec(),
        ));
    }
    Ok(Recording {
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        kind: head["kind"].as_str().unwrap_or("").to_string(),
        head,
        frames,
    })
}

/// The sheet's corners in one picture, named on the sheet; `None` when it is not found.
fn view(jpeg: &[u8], square: f64) -> Result<(View, [u32; 2]), String> {
    let frame = Frame::decode(jpeg).map_err(|e| e.to_string())?;
    let found = charuco::find_on_sheet(&frame)?;
    let view = found
        .corners
        .iter()
        .map(|(at, px)| (pose::sheet_point(*at, found.squares, square), *px))
        .collect();
    Ok((view, [frame.width, frame.height]))
}

// ---------------------------------------------------------------------------------------
// The report.

fn report(folder: &Path, square: f64) -> Result<(), String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "dxrec"))
        .collect();
    paths.sort();
    let recordings: Vec<Recording> = paths.iter().map(|p| read(p)).collect::<Result<_, _>>()?;
    let mut out = String::new();
    let _ = writeln!(out, "Delta X phone trial, sheet squares {square} mm\n");

    let calib = recordings
        .iter()
        .rev()
        .find(|r| r.kind == "calibrate")
        .ok_or("no recording of step 1 (teach the camera): record it first")?;
    let camera = teach(calib, square, &mut out)?;

    for r in recordings.iter().filter(|r| r.kind != "calibrate") {
        let _ = writeln!(out, "\n== {} ({}) ==", r.name, r.kind);
        common(r, &mut out);
        let poses = track(r, &camera, square);
        write_csv(folder, r, &poses)?;
        let found: Vec<(f64, Pose)> = poses
            .iter()
            .filter_map(|(t, p)| p.map(|p| (*t, p.0)))
            .collect();
        let share = found.len() as f64 / poses.len().max(1) as f64;
        let _ = writeln!(out, "sheet found in {:.0}% of the pictures", share * 100.0);
        if let Some(gap) = longest_gap(&poses) {
            let _ = writeln!(
                out,
                "longest time between two pictures with the sheet: {gap:.0} ms"
            );
        }
        let misses: Vec<f64> = poses.iter().filter_map(|(_, p)| p.map(|p| p.1)).collect();
        if !misses.is_empty() {
            let _ = writeln!(
                out,
                "corners' misses: mean {:.2} px",
                misses.iter().sum::<f64>() / misses.len() as f64
            );
        }
        if found.len() < 3 {
            let _ = writeln!(out, "too few pictures with the sheet to measure anything");
            continue;
        }
        match r.kind.as_str() {
            "still" => still(&found, &mut out),
            "ruler" => ruler(&found, &mut out),
            "swing" => swing(r, &found, &mut out),
            _ => {}
        }
    }
    std::fs::write(folder.join("report.txt"), &out).map_err(|e| e.to_string())?;
    print!("{out}");
    Ok(())
}

fn teach(r: &Recording, square: f64, out: &mut String) -> Result<Camera, String> {
    let mut views = Vec::new();
    let mut size = None;
    let mut seen = 0;
    for (_, jpeg) in &r.frames {
        if let Ok((v, s)) = view(jpeg, square) {
            size = Some(s);
            views.push(v);
            seen += 1;
        }
    }
    let size = size.ok_or("the sheet was not found in any picture of step 1")?;
    // At most 25 pictures, spread over the recording.
    let step = views.len().div_ceil(25).max(1);
    let chosen: Vec<View> = views.into_iter().step_by(step).collect();
    let taught = pose::calibrate(&chosen, size)
        .ok_or("the camera could not be taught: record step 1 again, tilting the phone more")?;
    let c = taught.camera;
    let _ = writeln!(
        out,
        "== {} (teach the camera) ==\npictures {}, with the sheet {}, used {}\n\
         picture {}×{}, focal {:.1} px ({:.1}° across), centre ({:.1}, {:.1}), lens k1 {:.4} k2 {:.4}\n\
         corners' misses after the fit: {:.2} px (rms)",
        r.name,
        r.frames.len(),
        seen,
        chosen.len(),
        size[0],
        size[1],
        c.focal,
        2.0 * (size[0] as f64 / 2.0 / c.focal).atan().to_degrees(),
        c.centre[0],
        c.centre[1],
        c.lens.k1,
        c.lens.k2,
        taught.rms_px
    );
    Ok(c)
}

/// Each picture's time and, when the sheet is found, the pose and the corners' miss (px).
type Track = Vec<(f64, Option<(Pose, f64)>)>;

fn track(r: &Recording, camera: &Camera, square: f64) -> Track {
    let mut last: Option<Pose> = None;
    r.frames
        .iter()
        .map(|(t, jpeg)| {
            let found = view(jpeg, square).ok().and_then(|(v, size)| {
                if size != camera.size {
                    return None;
                }
                pose::locate(camera, &v, last.as_ref())
            });
            last = found.map(|f| f.pose).or(last);
            (*t, found.map(|f| (f.pose, f.rms_px)))
        })
        .collect()
}

fn write_csv(folder: &Path, r: &Recording, poses: &Track) -> Result<(), String> {
    let mut csv = String::from("t_ms,found,x_mm,y_mm,z_mm,view_x,view_y,view_z,miss_px\n");
    let t0 = poses.first().map(|p| p.0).unwrap_or(0.0);
    for (t, p) in poses {
        match p {
            Some((pose, miss)) => {
                let (c, v) = (pose.position(), pose.axis(2));
                let _ = writeln!(
                    csv,
                    "{:.1},1,{:.2},{:.2},{:.2},{:.4},{:.4},{:.4},{:.3}",
                    t - t0,
                    c[0],
                    c[1],
                    c[2],
                    v[0],
                    v[1],
                    v[2],
                    miss
                );
            }
            None => {
                let _ = writeln!(csv, "{:.1},0,,,,,,,", t - t0);
            }
        }
    }
    let name = r.name.trim_end_matches(".dxrec");
    std::fs::write(folder.join(format!("{name}.poses.csv")), csv).map_err(|e| e.to_string())
}

fn common(r: &Recording, out: &mut String) {
    let h = &r.head;
    let secs = (h["ended"].as_f64().unwrap_or(0.0) - h["started"].as_f64().unwrap_or(0.0)) / 1000.0;
    let motion = h["motion"].as_array().map_or(0, Vec::len);
    let turns = h["orientation"].as_array().map_or(0, Vec::len);
    let settings = &h["video"]["settings"];
    let _ = writeln!(
        out,
        "{:.1} s, {} pictures ({:.1}/s), {} dropped while encoding; camera {}×{} at {} fps, times from {}\n\
         motion readings {:.0}/s, orientation readings {:.0}/s\n{}",
        secs,
        r.frames.len(),
        r.frames.len() as f64 / secs.max(0.1),
        h["dropped"],
        h["video"]["width"],
        h["video"]["height"],
        settings["frameRate"],
        h["video"]["timeSource"].as_str().unwrap_or("?"),
        motion as f64 / secs.max(0.1),
        turns as f64 / secs.max(0.1),
        h["userAgent"].as_str().unwrap_or("")
    );
}

fn longest_gap(poses: &Track) -> Option<f64> {
    let times: Vec<f64> = poses
        .iter()
        .filter(|p| p.1.is_some())
        .map(|p| p.0)
        .collect();
    let (first, last) = (poses.first()?.0, poses.last()?.0);
    if times.is_empty() {
        return Some(last - first);
    }
    let mut gap = (times[0] - first).max(last - times[times.len() - 1]);
    for w in times.windows(2) {
        gap = gap.max(w[1] - w[0]);
    }
    Some(gap)
}

fn mean(points: &[[f64; 3]]) -> [f64; 3] {
    let n = points.len().max(1) as f64;
    let mut m = [0.0; 3];
    for p in points {
        for i in 0..3 {
            m[i] += p[i] / n;
        }
    }
    m
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn still(found: &[(f64, Pose)], out: &mut String) {
    let places: Vec<[f64; 3]> = found.iter().map(|(_, p)| p.position()).collect();
    let m = mean(&places);
    let spread: Vec<f64> = places.iter().map(|p| dist(*p, m)).collect();
    let rms = (spread.iter().map(|d| d * d).sum::<f64>() / spread.len() as f64).sqrt();
    let max = spread.iter().cloned().fold(0.0, f64::max);
    let axis = |i: usize| {
        (places.iter().map(|p| (p[i] - m[i]).powi(2)).sum::<f64>() / places.len() as f64).sqrt()
    };
    let first = found[0].1;
    let turns: Vec<f64> = found.iter().map(|(_, p)| p.angle_to(&first)).collect();
    let turn_rms = (turns.iter().map(|a| a * a).sum::<f64>() / turns.len() as f64).sqrt();
    let _ = writeln!(
        out,
        "HELD STILL at ({:.0}, {:.0}, {:.0}) mm from the sheet's corner\n\
         the place wanders {rms:.2} mm (rms), at most {max:.2} mm; by axis x {:.2} y {:.2} z {:.2} mm\n\
         the turn wanders {turn_rms:.3}° (rms), at most {:.3}°",
        m[0],
        m[1],
        m[2],
        axis(0),
        axis(1),
        axis(2),
        turns.iter().cloned().fold(0.0, f64::max)
    );
}

fn ruler(found: &[(f64, Pose)], out: &mut String) {
    let (t0, t1) = (found[0].0, found[found.len() - 1].0);
    let near = |from: f64, to: f64| -> Vec<[f64; 3]> {
        found
            .iter()
            .filter(|(t, _)| *t >= from && *t <= to)
            .map(|(_, p)| p.position())
            .collect()
    };
    let start = near(t0, t0 + 1000.0);
    let end = near(t1 - 1000.0, t1);
    if start.is_empty() || end.is_empty() {
        let _ = writeln!(
            out,
            "ALONG A RULER: the first or last second has no picture with the sheet"
        );
        return;
    }
    let (a, b) = (mean(&start), mean(&end));
    let length = dist(a, b);
    // Off the straight line between the two held places.
    let along = [
        (b[0] - a[0]) / length,
        (b[1] - a[1]) / length,
        (b[2] - a[2]) / length,
    ];
    let off = found
        .iter()
        .map(|(_, p)| {
            let c = p.position();
            let d = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let k = d[0] * along[0] + d[1] * along[1] + d[2] * along[2];
            dist(d, [along[0] * k, along[1] * k, along[2] * k])
        })
        .fold(0.0, f64::max);
    let turned = found[0].1.angle_to(&found[found.len() - 1].1);
    let _ = writeln!(
        out,
        "ALONG A RULER: the slide measures {length:.2} mm ({:+.2} mm against 100 mm)\n\
         at most {off:.2} mm off the straight line; the phone turned {turned:.2}° on the way",
        length - 100.0
    );
}

fn swing(r: &Recording, found: &[(f64, Pose)], out: &mut String) {
    // Speeds between pictures at most 100 ms apart.
    let (mut speed, mut spin) = (0.0f64, 0.0f64);
    let mut camera_spin = Vec::new();
    for w in found.windows(2) {
        let dt = w[1].0 - w[0].0;
        if dt <= 0.0 || dt > 100.0 {
            continue;
        }
        speed = speed.max(dist(w[0].1.position(), w[1].1.position()) / dt * 1000.0);
        let s = w[0].1.angle_to(&w[1].1) / dt * 1000.0;
        spin = spin.max(s);
        camera_spin.push(((w[0].0 + w[1].0) / 2.0, s));
    }
    let trigger = r.head["trigger"].as_array().map_or(0, Vec::len) / 2;
    let _ = writeln!(
        out,
        "PAINTING IN THE AIR: fastest {speed:.0} mm/s and {spin:.0}°/s between pictures; trigger pressed {trigger} times"
    );
    // The gyroscope's turning speed against the camera's: the lag that fits them best.
    let gyro: Vec<(f64, f64)> = r.head["motion"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let v = |i: usize| row.get(i).and_then(Value::as_f64);
                    Some((
                        v(0)?,
                        (v(7)?.powi(2) + v(8)?.powi(2) + v(9)?.powi(2)).sqrt(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    if gyro.len() < 10 || camera_spin.len() < 10 {
        let _ = writeln!(out, "gyroscope against camera: not enough readings");
        return;
    }
    let at = |t: f64| -> Option<f64> {
        let i = gyro.partition_point(|g| g.0 < t);
        if i == 0 || i >= gyro.len() {
            return None;
        }
        let (a, b) = (gyro[i - 1], gyro[i]);
        Some(a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0).max(1e-9))
    };
    let mut best = (0.0, f64::MIN);
    for step in -60..=60 {
        let lag = step as f64 * 5.0;
        let pairs: Vec<(f64, f64)> = camera_spin
            .iter()
            .filter_map(|(t, s)| at(t + lag).map(|g| (*s, g)))
            .collect();
        if pairs.len() < 10 {
            continue;
        }
        let c = correlation(&pairs);
        if c > best.1 {
            best = (lag, c);
        }
    }
    let _ = writeln!(
        out,
        "gyroscope against camera: they agree best with the gyroscope {:.0} ms {} (correlation {:.2})",
        best.0.abs(),
        if best.0 >= 0.0 { "later" } else { "earlier" },
        best.1
    );
}

fn correlation(pairs: &[(f64, f64)]) -> f64 {
    let n = pairs.len() as f64;
    let (ma, mb) = (
        pairs.iter().map(|p| p.0).sum::<f64>() / n,
        pairs.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (a, b) in pairs {
        ab += (a - ma) * (b - mb);
        aa += (a - ma).powi(2);
        bb += (b - mb).powi(2);
    }
    ab / (aa * bb).sqrt().max(1e-12)
}

// ---------------------------------------------------------------------------------------
// The live view's worker.

/// Reads pictures from stdin, each a 4-byte little-endian length and a JPEG, and writes one
/// JSON line per picture: the phone's pose against the sheet (the camera's centre in mm,
/// and the rotation that takes a sheet direction into the camera's frame), or why not.
/// The first line says which camera is used.
fn live(folder: &Path, square: f64) -> Result<(), String> {
    use std::io::{Read, Write};
    let taught = newest_calibration(folder).and_then(|r| {
        let mut notes = String::new();
        match teach(&r, square, &mut notes) {
            Ok(c) => Some((c, r.name)),
            Err(e) => {
                eprintln!("{}: {e}", r.name);
                None
            }
        }
    });
    let mut out = std::io::stdout().lock();
    let hello = match &taught {
        Some((c, name)) => serde_json::json!({
            "ready": true, "camera": "taught", "from": name, "size": c.size,
            "focal": c.focal, "square": square,
        }),
        None => serde_json::json!({ "ready": true, "camera": "guess", "square": square }),
    };
    let say = |out: &mut std::io::StdoutLock, v: Value| -> Result<(), String> {
        writeln!(out, "{v}")
            .and_then(|_| out.flush())
            .map_err(|e| e.to_string())
    };
    say(&mut out, hello)?;
    let mut input = std::io::stdin().lock();
    // The pose of the picture before, when it was found: a start for the next one.
    let mut last: Option<Pose> = None;
    loop {
        let mut len = [0u8; 4];
        if input.read_exact(&mut len).is_err() {
            return Ok(());
        }
        let mut jpeg = vec![0; u32::from_le_bytes(len) as usize];
        input.read_exact(&mut jpeg).map_err(|e| e.to_string())?;
        let started = std::time::Instant::now();
        let answer = match Frame::decode(&jpeg)
            .map_err(|e| e.to_string())
            .and_then(|frame| {
                let size = [frame.width, frame.height];
                charuco::find_on_sheet(&frame).map(|found| (found, size))
            }) {
            Err(why) => {
                last = None;
                serde_json::json!({ "found": false, "why": why })
            }
            Ok((found, size)) => {
                let (camera, which) = match &taught {
                    Some((c, _)) if c.size == size => (*c, "taught"),
                    _ => (Camera::guess(size), "guess"),
                };
                let v: View = found
                    .corners
                    .iter()
                    .map(|(at, px)| (pose::sheet_point(*at, found.squares, square), *px))
                    .collect();
                match pose::locate(&camera, &v, last.as_ref()) {
                    Some(l) => {
                        last = Some(l.pose);
                        serde_json::json!({
                            "found": true, "position": l.pose.position(),
                            "rotation": l.pose.rotation, "rms": l.rms_px,
                            "corners": v.len(), "squares": found.squares, "camera": which,
                        })
                    }
                    None => {
                        last = None;
                        serde_json::json!({ "found": false, "why": "no pose from the corners" })
                    }
                }
            }
        };
        let mut answer = answer;
        answer["ms"] = (started.elapsed().as_secs_f64() * 1000.0).into();
        say(&mut out, answer)?;
    }
}

/// The folder's newest recording of step 1 (teach the camera), if any.
fn newest_calibration(folder: &Path) -> Option<Recording> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.to_string_lossy().ends_with("calibrate.dxrec"))
        .collect();
    paths.sort();
    paths
        .iter()
        .rev()
        .filter_map(|p| read(p).ok())
        .find(|r| r.kind == "calibrate")
}

// ---------------------------------------------------------------------------------------
// Recordings drawn from a known camera, to check this tool (`synth <folder>`).

fn synth(folder: &Path, square: f64) -> Result<(), String> {
    use deltax_vision::board::Lens;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let size = [1280, 720];
    let cam = Camera {
        size,
        focal: 1010.0,
        centre: [646.0, 352.0],
        lens: Lens {
            k1: -0.06,
            k2: 0.02,
        },
    };
    let spec = deltax_contract::charuco_spec();
    let side = f64::from(spec.grid) * square;
    let mid = [side / 2.0, side / 2.0, 0.0];
    let picture = |p: &Pose| -> Vec<u8> {
        charuco::render(
            spec.grid,
            spec.phone_parity,
            square,
            spec.marker_share,
            &|b| {
                cam.ideal(pose::apply(p, [b[0], side - b[1], 0.0]))
                    .unwrap_or([-1e6, -1e6])
            },
            cam.lens,
            size,
        )
        .to_jpeg(92)
        .expect("jpeg")
    };
    let write = |name: &str, kind: &str, frames: Vec<(f64, Vec<u8>)>, motion: Vec<Value>| {
        let mut offset = 0;
        let mut list = Vec::new();
        let mut body = Vec::new();
        for (t, jpeg) in &frames {
            list.push(serde_json::json!({ "t": t, "offset": offset, "length": jpeg.len() }));
            offset += jpeg.len();
            body.extend_from_slice(jpeg);
        }
        let head = serde_json::json!({
            "format": "deltax-phone-recording", "version": 1, "kind": kind,
            "started": 0.0, "ended": frames.last().map_or(0.0, |f| f.0),
            "userAgent": "synthetic", "dropped": 0, "trigger": [],
            "video": { "width": size[0], "height": size[1], "settings": { "frameRate": 30 }, "timeSource": "synthetic" },
            "frames": list, "motion": motion, "orientation": [],
        });
        let json = serde_json::to_vec(&head).expect("json");
        let mut bytes = (json.len() as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(&json);
        bytes.extend_from_slice(&body);
        std::fs::write(folder.join(name), bytes).map_err(|e| e.to_string())
    };
    let eyes = [
        ([mid[0], -150.0, 330.0], [0.0, 1.0, 0.0]),
        ([330.0, mid[1], 300.0], [0.0, 1.0, 0.0]),
        ([-120.0, 220.0, 320.0], [1.0, 0.0, 0.0]),
        ([200.0, 300.0, 280.0], [-1.0, 0.0, 0.0]),
        ([60.0, 40.0, 380.0], [0.0, -1.0, 0.0]),
        ([250.0, -60.0, 300.0], [1.0, 1.0, 0.0]),
    ];
    // Ten more from all round, tilted and at two heights: enough for the app's camera
    // teaching, which keeps 15 pictures from different sides.
    let round = (0..10).map(|i| {
        let a = i as f64 * std::f64::consts::TAU / 10.0;
        let (r, h) = if i % 2 == 0 {
            (230.0, 300.0)
        } else {
            (160.0, 380.0)
        };
        (
            [mid[0] + r * a.cos(), mid[1] + r * a.sin(), h],
            [-a.sin(), a.cos(), 0.0],
        )
    });
    let calib = eyes
        .into_iter()
        .chain(round)
        .enumerate()
        .map(|(i, (eye, up))| (i as f64 * 500.0, picture(&looking(eye, mid, up))))
        .collect();
    write("a-calibrate.dxrec", "calibrate", calib, vec![])?;
    let held = looking([mid[0], 0.0, 330.0], mid, [0.0, 1.0, 0.0]);
    let still = (0..10).map(|i| (i as f64 * 33.3, picture(&held))).collect();
    write("b-still.dxrec", "still", still, vec![])?;
    // 2 s held, a 100 mm slide along X over 2 s, 2 s held, at 10 pictures a second.
    let ruler = (0..60)
        .map(|i| {
            let t = i as f64 * 100.0;
            let x = ((t - 2000.0) / 2000.0).clamp(0.0, 1.0) * 100.0;
            let p = looking(
                [46.0 + x, 0.0, 330.0],
                [46.0 + x, mid[1], 0.0],
                [0.0, 1.0, 0.0],
            );
            (t, picture(&p))
        })
        .collect();
    write("c-ruler.dxrec", "ruler", ruler, vec![])?;
    println!("synthetic recordings written to {}", folder.display());
    Ok(())
}

fn looking(eye: [f64; 3], target: [f64; 3], up: [f64; 3]) -> Pose {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let unit = |a: [f64; 3]| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        [a[0] / l, a[1] / l, a[2] / l]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let z = unit(sub(target, eye));
    let x = unit(cross(z, up));
    let y = cross(z, x);
    Pose {
        rotation: [x, y, z],
        translation: [-dot(x, eye), -dot(y, eye), -dot(z, eye)],
    }
}
