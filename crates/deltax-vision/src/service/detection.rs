//! Inspection pipeline shared by panel previews and program sightings.

use super::calibration::in_robot_mm;
use super::detectors::out_of_reach;
use super::jobs::bin_corners;
use super::training::sort_kinds;
use super::*;

impl VisionService {
    /// Take a picture for `job` and look for its parts. `tool` is where a simulated robot's
    /// tool is (robot X, Y): the practice camera shows it.
    pub fn frame(
        &self,
        job: &str,
        options: FrameOptions,
        tool: Option<[f64; 2]>,
    ) -> Result<VisionFrame> {
        self.frame_stamped(job, options, tool)
            .map(|(frame, _)| frame)
    }

    /// [`Self::frame`], and when the picture was taken on tokio's clock.
    pub fn frame_stamped(
        &self,
        job: &str,
        options: FrameOptions,
        tool: Option<[f64; 2]>,
    ) -> Result<(VisionFrame, tokio::time::Instant)> {
        let (job, camera, shot) = match &options.camera {
            Some(camera) => self.shoot_with(job, camera, tool)?,
            None => self.shoot(job, tool)?,
        };
        let started = Instant::now();
        let mut problem = None;
        // The picture still shows when a camera on the arm does not know where the robot is.
        let fit = self.fit_now(&camera, &shot.frame).unwrap_or_else(|e| {
            problem = Some(e.message);
            None
        });
        let (found, ignored) = if options.detect {
            // The panel still shows the picture when the detector cannot answer.
            self.locate(&shot, &job, fit.as_ref(), false)
                .unwrap_or_else(|e| {
                    problem = Some(e.message);
                    Default::default()
                })
        } else {
            Default::default()
        };
        let took_ms = started.elapsed().as_secs_f64() * 1000.0;
        let jpeg = if options.image {
            let small = match options.max_width {
                Some(max) => shot.frame.scaled_down(max),
                None => shot.frame.clone(),
            };
            base64::engine::general_purpose::STANDARD.encode(small.to_jpeg(82)?)
        } else {
            String::new()
        };
        let frame = VisionFrame {
            job: job.id,
            camera,
            frame_id: shot.frame_id,
            width: shot.frame.width,
            height: shot.frame.height,
            jpeg,
            found,
            took_ms,
            sharpness: shot.frame.sharpness(),
            clipped: shot.frame.clipped(),
            calibrated: match &job.bin {
                Some(pick) => pick.fit.is_some(),
                None => fit.is_some(),
            },
            captured_ms: shot.captured_ms,
            belt: None,
            problem,
            ignored,
        };
        Ok((frame, shot.at))
    }

    /// What a program gets: a new picture, the parts that may be picked, in pick order, in
    /// robot coordinates. Fails when the camera has no calibration.
    pub fn detect(&self, job: &str, tool: Option<[f64; 2]>) -> Result<Detection> {
        self.detect_stamped(job, tool)
            .map(|(detection, _)| detection)
    }

    /// Write picture `frame_id` (one given to a program lately) to `dest` as a JPEG, with the
    /// part at `at` (frame pixels) outlined in red. `false`: the picture is gone already.
    pub fn save_part_picture(&self, frame_id: u64, at: [f64; 2], dest: &Path) -> Result<bool> {
        let found = self
            .given
            .lock()
            .iter()
            .rev()
            .find(|(shot, _)| shot.frame_id == frame_id)
            .cloned();
        let Some((shot, parts)) = found else {
            return Ok(false);
        };
        let mut frame = shot.frame.clone();
        let part = parts.iter().min_by(|a, b| {
            let d = |p: &FoundPart| (p.u - at[0]).hypot(p.v - at[1]);
            d(a).total_cmp(&d(b))
        });
        if let Some(part) = part {
            let [cu, cv] = part.box_centre.unwrap_or([part.u, part.v]);
            // On screen v grows downwards, the angle is counter-clockwise.
            let a = part.angle.unwrap_or(0.0).to_radians();
            let (c, s) = (a.cos(), -a.sin());
            let (hl, hw) = (part.length / 2.0 + 4.0, part.width / 2.0 + 4.0);
            let corner = |x: f64, y: f64| [cu + x * c - y * s, cv + x * s + y * c];
            let box_ = [
                corner(hl, hw),
                corner(-hl, hw),
                corner(-hl, -hw),
                corner(hl, -hw),
            ];
            let thick = (frame.width.max(frame.height) as f64 / 300.0).max(2.0);
            for k in 0..4 {
                frame.draw_line(box_[k], box_[(k + 1) % 4], [230, 30, 30], thick);
            }
        }
        if let Some(folder) = dest.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(dest, frame.to_jpeg(85)?)?;
        Ok(true)
    }

    /// [`Self::detect`], and when the picture was taken on tokio's clock: a program on a
    /// moving belt follows each part from that moment.
    pub fn detect_stamped(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
    ) -> Result<(Detection, tokio::time::Instant)> {
        self.sight(job, tool)
            .map(|sighting| (sighting.detection, sighting.at))
    }

    /// One picture for a program: the parts that may be picked, when it was taken, and the
    /// area it covers in robot coordinates (so a part that is not on it can be told from a
    /// part that has left it).
    pub fn sight(&self, job: &str, tool: Option<[f64; 2]>) -> Result<Sighting> {
        let (job, camera, shot) = self.shoot(job, tool)?;
        self.sighting(job, &camera, &shot, tool)
    }

    /// The pictures the input line of `job`'s camera fired since `cursor`, oldest first, each
    /// stamped with the moment it was taken, and `cursor` moved past them. The first call
    /// sets the camera to wait for its line and hands over nothing. On the practice belt a
    /// sensor across the middle of the picture fires as each part's centre passes it.
    pub fn sight_triggered(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
        cursor: &mut TriggerCursor,
    ) -> Result<Vec<Sighting>> {
        let (job, camera, shots) = self.fired(job, tool, cursor, false)?;
        let mut sightings = Vec::new();
        for shot in shots {
            self.last.lock().insert(camera.clone(), shot.clone());
            sightings.push(self.sighting(job.clone(), &camera, &shot, None)?);
        }
        Ok(sightings)
    }

    /// What a program's `detect` takes when the camera of `job` waits for its input line:
    /// the newest picture the line fired since `cursor` (on the first call, one fired in the
    /// last [`FIRED_LOOK_BACK`]), and `cursor` moved past every one fired meanwhile. `None`:
    /// none fired since.
    pub fn sight_fired(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
        cursor: &mut TriggerCursor,
    ) -> Result<Option<Sighting>> {
        let (job, camera, shots) = self.fired(job, tool, cursor, true)?;
        let Some(shot) = shots.into_iter().last() else {
            return Ok(None);
        };
        self.last.lock().insert(camera.clone(), shot.clone());
        self.sighting(job, &camera, &shot, None).map(Some)
    }

    /// Whether the camera of `job` takes its pictures when its input line fires.
    pub fn waits_for_line(&self, job: &str) -> Result<bool> {
        Ok(matches!(
            self.job(job)?.belt.map(|b| b.pictures),
            Some(PictureTrigger::Line { .. })
        ))
    }

    fn sighting(
        &self,
        job: VisionJob,
        camera: &str,
        shot: &Arc<Shot>,
        tool: Option<[f64; 2]>,
    ) -> Result<Sighting> {
        let not_calibrated = |camera: &str| {
            Error::invalid(format!(
                "The camera {camera} of vision job \"{}\" is not calibrated, so it cannot give robot positions. Open Vision, step Calibration.",
                job.name
            ))
        };
        // A bin job has the depth camera's own calibration (checked by `locate`).
        let fit = match &job.bin {
            Some(_) => None,
            None => Some(
                self.fit_now(camera, &shot.frame)?
                    .ok_or_else(|| not_calibrated(camera))?,
            ),
        };
        let (all, _) = self.locate(shot, &job, fit.as_ref(), true)?;
        let (mut unclear, mut parts): (Vec<FoundPart>, Vec<FoundPart>) =
            all.into_iter().partition(|f| f.unclear.is_some());
        let mut views = Vec::new();
        // The job's other cameras: each its own picture, the whole of it (the search area is
        // drawn on the first camera's picture). A part two cameras see is listed once.
        let mut more_shots = Vec::new();
        for other in &job.more_cameras {
            let other_shot = self.shot_from(other, &job, tool)?;
            let other_fit = self
                .fit_now(other, &other_shot.frame)?
                .ok_or_else(|| not_calibrated(other))?;
            let whole = VisionJob {
                region: None,
                ..job.clone()
            };
            let (seen, _) = self.locate(&other_shot, &whole, Some(&other_fit), true)?;
            let mut kept = Vec::new();
            for part in seen {
                if part.unclear.is_some() {
                    unclear.push(part);
                } else if !parts.iter().any(|p| same_part(p, &part, false)) {
                    kept.push(part);
                }
            }
            parts.extend(kept.iter().cloned());
            views.push(view_of(&other_shot.frame, &whole, &other_fit));
            more_shots.push((other_shot, kept));
        }
        let key = |f: &FoundPart| -> f64 {
            let (x, y) = (f.x.unwrap_or(0.0), f.y.unwrap_or(0.0));
            match job.output.order {
                PickOrder::NearestRobot => x.hypot(y),
                PickOrder::ByX => x,
                PickOrder::ByY => y,
                PickOrder::Largest => -(f.width * f.length),
                PickOrder::Highest => -f.z.unwrap_or(0.0),
                PickOrder::FirstToLeave => match &job.belt {
                    // Furthest along the belt first.
                    Some(belt) if belt.velocity[0].hypot(belt.velocity[1]) > 0.0 => {
                        -(x * belt.velocity[0] + y * belt.velocity[1])
                    }
                    _ => x.hypot(y),
                },
            }
        };
        parts.sort_by(|a, b| key(a).total_cmp(&key(b)));
        // On a belt the parts listed before are left out first, then the list is cut.
        if let (Some(max), None) = (job.output.max_parts, &job.belt) {
            parts.truncate(max as usize);
        }
        // A part at the edge of one picture that another camera sees whole is not unclear.
        let unclear = if job.more_cameras.is_empty() {
            unclear.len() as u32
        } else {
            let mut doubtful: Vec<FoundPart> = Vec::new();
            for part in unclear {
                let near = |p: &FoundPart| same_part(p, &part, true);
                if !parts.iter().any(near) && !doubtful.iter().any(near) {
                    doubtful.push(part);
                }
            }
            doubtful.len() as u32
        };
        let mut view = match (&job.bin, &fit) {
            (_, Some(fit)) => view_of(&shot.frame, &job, fit),
            // The inside of the bin.
            (Some(pick), None) => bin_corners(pick),
            (None, None) => unreachable!("a job without a bin has a calibration here"),
        };
        if !views.is_empty() {
            // Several cameras: the box round everything they look at.
            views.push(view);
            let all = views.iter().flatten();
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in all {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            view = [
                [lo[0], lo[1]],
                [hi[0], lo[1]],
                [hi[0], hi[1]],
                [lo[0], hi[1]],
            ];
        }
        {
            let mut given = self.given.lock();
            let first: Vec<FoundPart> = parts
                .iter()
                .filter(|p| !more_shots.iter().any(|(_, kept)| kept.contains(p)))
                .cloned()
                .collect();
            for (one, its) in std::iter::once((shot.clone(), first)).chain(more_shots) {
                if given.len() >= GIVEN_PICTURES {
                    given.pop_front();
                }
                given.push_back((one, its));
            }
        }
        let detection = Detection {
            list: job.output.list.clone(),
            job: job.id.clone(),
            frame_id: shot.frame_id,
            captured_ms: shot.captured_ms,
            parts,
            unclear,
        };
        Ok(Sighting {
            detection,
            at: shot.at,
            view,
            job,
        })
    }

    /// Measure how fast the belt under the job's camera runs: pictures one after the other
    /// for `seconds`, the job's parts followed from picture to picture (robot mm). Nothing is
    /// saved; the job's belt velocity is the caller's to set.
    pub fn measure_belt(
        &self,
        job: &str,
        seconds: f64,
        tool: Option<[f64; 2]>,
    ) -> Result<BeltMeasurement> {
        let seconds = if seconds.is_finite() {
            seconds.clamp(0.5, 10.0)
        } else {
            3.0
        };
        let wanted = self.job(job)?;
        if !wanted.parts.iter().any(|p| p.enabled) {
            return Err(Error::invalid(format!(
                "Vision job \"{}\" has no parts to follow yet. Open Vision, step Parts.",
                wanted.name
            )));
        }
        let start = tokio::time::Instant::now();
        // Also by the wall clock: a paused tokio clock (tests) never runs out.
        let wall = Instant::now();
        let mut sightings = Vec::new();
        loop {
            let (job, camera, shot) = self.shoot(job, tool)?;
            let fit = self.fit_now(&camera, &shot.frame)?.ok_or_else(|| {
                Error::invalid(format!(
                    "The camera of vision job \"{}\" is not calibrated: the belt speed is measured in robot mm. Open Vision, step Calibration.",
                    job.name
                ))
            })?;
            let parts = self
                .locate(&shot, &job, Some(&fit), true)?
                .0
                .into_iter()
                .filter(|f| f.unclear.is_none())
                .filter_map(|f| Some((f.part, [f.x?, f.y?])))
                .collect();
            sightings.push(belt_speed::Sighting {
                at: shot.at.saturating_duration_since(start).as_secs_f64(),
                parts,
            });
            if start.elapsed().as_secs_f64() >= seconds || wall.elapsed().as_secs_f64() >= seconds {
                break;
            }
            // About 20 pictures a second: enough to follow parts, gentle on the camera.
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        belt_speed::measure(&sightings).map_err(Error::invalid)
    }

    /// Where the job's depth camera sees pixel `pixel` of its last picture, camera mm: a
    /// point to touch with the tool to calibrate it.
    pub fn depth_point(&self, job: &str, pixel: [f64; 2]) -> Result<[f64; 3]> {
        let job = self.job(job)?;
        let camera = job.camera.clone().unwrap_or_default();
        let last = self.last.lock().get(&camera).cloned();
        let shot = match last {
            Some(shot) if shot.depth.is_some() => shot,
            _ => self.shoot(&job.name, None)?.2,
        };
        let depth = shot.depth.as_ref().ok_or_else(|| {
            Error::invalid(format!("Vision job \"{}\" has no depth camera.", job.name))
        })?;
        depth.point(pixel[0], pixel[1]).ok_or_else(|| {
            Error::invalid("The depth camera measured nothing there: choose a point it sees (not black on the picture).")
        })
    }

    /// The parts of `job` on the picture, with robot coordinates when there is a
    /// calibration: found by the app, or by the job's external detector (`for_program`: a
    /// program waits for them; otherwise the panel shows them). Second: the detector's
    /// objects no part takes.
    pub(super) fn locate(
        &self,
        shot: &Shot,
        job: &VisionJob,
        fit: Option<&calib::Mapping>,
        for_program: bool,
    ) -> Result<(Vec<FoundPart>, Vec<IgnoredObject>)> {
        if let Some(pick) = &job.bin {
            let depth = shot.depth.as_ref().ok_or_else(|| {
                Error::invalid(format!(
                    "Vision job \"{}\" picks from a bin: choose a depth camera for it in step Image.",
                    job.name
                ))
            })?;
            let fit = pick.fit.as_ref().ok_or_else(|| {
                Error::invalid(format!(
                    "The depth camera of vision job \"{}\" is not calibrated: touch three points or more with the tool in step Calibration.",
                    job.name
                ))
            })?;
            return Ok((bin::find(depth, pick, fit, &job.parts), Vec::new()));
        }
        let (mut found, ignored) = match &job.detector {
            None => (detect::find(&shot.frame, job, fit), Vec::new()),
            Some(Detector::External(detector)) => {
                self.ask_detector(shot, job, detector, for_program)?
            }
        };
        sort_kinds(&shot.frame, job, &mut found);
        let mut found = in_robot_mm(found, fit);
        let mut ignored = ignored;
        if let Some(Detector::External(ExternalDetector {
            plugin: Some(_), ..
        })) = &job.detector
        {
            let reach = self.plugin_reach.lock().clone().and_then(|reach| reach());
            if let Some(reach) = reach {
                out_of_reach(job, &mut found, &mut ignored, reach);
            }
        }
        Ok((found, ignored))
    }
}

/// The corners of the area `job` looks at on `frame`, robot mm, in order around it.
fn view_of(frame: &Frame, job: &VisionJob, fit: &calib::Mapping) -> [[f64; 2]; 4] {
    let window = detect::Window::of(frame, job.region.as_ref(), detect::job_scale(frame, job));
    let corner = |u: u32, v: u32| fit.apply([u as f64, v as f64]);
    [
        corner(window.x0, window.y0),
        corner(window.x1, window.y0),
        corner(window.x1, window.y1),
        corner(window.x0, window.y1),
    ]
}

/// Two cameras saw the same part: the same kind, closer than half its short side (`loose`:
/// than the long side of `a`, for a part `b` cut by the edge of a picture).
fn same_part(a: &FoundPart, b: &FoundPart, loose: bool) -> bool {
    let (Some(ax), Some(ay), Some(bx), Some(by)) = (a.x, a.y, b.x, b.y) else {
        return false;
    };
    let near = if loose {
        // By the size of `a`, seen whole: `b` is cut by the edge of its picture.
        [a.width_mm, a.length_mm]
            .into_iter()
            .flatten()
            .fold(0.0, f64::max)
    } else {
        let sizes = [a.width_mm, a.length_mm, b.width_mm, b.length_mm];
        0.5 * sizes.into_iter().flatten().fold(f64::MAX, f64::min)
    };
    let near = if near > 0.0 && near < f64::MAX {
        near
    } else {
        5.0
    };
    a.part == b.part && (ax - bx).hypot(ay - by) < near
}

/// Pictures given to programs that are kept to draw a failed part on.
const GIVEN_PICTURES: usize = 24;
