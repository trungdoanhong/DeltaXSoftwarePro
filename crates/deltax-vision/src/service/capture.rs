//! Frame acquisition, trigger timing and the file and camera sources.

use super::*;

impl VisionService {
    /// The pictures the input line of `job`'s camera fired since `cursor`, oldest first,
    /// `cursor` moved past them. A first call hands over nothing (it sets the camera to
    /// wait), or with `look_back` what fired in the last [`FIRED_LOOK_BACK`].
    pub(super) fn fired(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
        cursor: &mut TriggerCursor,
        look_back: bool,
    ) -> Result<(VisionJob, String, Vec<Arc<Shot>>)> {
        let job = self.job(job)?;
        let Some(PictureTrigger::Line {
            line,
            falling,
            strobe,
        }) = job.belt.as_ref().map(|b| b.pictures)
        else {
            return Err(Error::invalid(format!(
                "Vision job \"{}\" does not take its pictures on a trigger.",
                job.name
            )));
        };
        let camera = job.camera.clone().unwrap_or_default();
        let shots = if camera == SIM_BELT_CAMERA {
            let _ = (line, falling, strobe);
            let now = tokio::time::Instant::now();
            let back = look_back.then(|| now.checked_sub(FIRED_LOOK_BACK).unwrap_or(now));
            match cursor.at.replace(now).or(back) {
                Some(since) => self.sensor_shots(since, now, tool, look_back)?,
                None => Vec::new(),
            }
        } else if is_industrial(&camera) {
            #[cfg(feature = "industrial")]
            {
                let trigger = crate::industrial::LineTrigger {
                    line,
                    falling,
                    strobe,
                };
                let first = cursor.seq.is_none();
                let taken = self.industrial.triggered(
                    &camera,
                    self.settings_of(&camera),
                    trigger,
                    Some(cursor.seq.unwrap_or(0)),
                )?;
                cursor.seq = Some(taken.last().map_or(cursor.seq.unwrap_or(0), |t| t.seq));
                taken
                    .into_iter()
                    // Pictures kept before this program came are not its own, but `detect`
                    // takes one fired just before it asked.
                    .filter(|t| !first || (look_back && t.at.elapsed() <= FIRED_LOOK_BACK))
                    .map(|t| self.shot_of(t))
                    .collect()
            }
            #[cfg(not(feature = "industrial"))]
            {
                return Err(Error::unsupported(
                    "industrial cameras are not part of this build",
                ));
            }
        } else {
            return Err(Error::invalid(format!(
                "The camera of vision job \"{}\" has no input line: only an industrial camera (or the practice belt) takes pictures on a trigger.",
                job.name
            )));
        };
        Ok((job, camera, shots))
    }

    /// The practice belt's sensor: one picture as each part's centre passes the middle of
    /// the picture between `since` and `until` (or the last one only), taken at that moment;
    /// with HDR, merged from three exposures taken then.
    fn sensor_shots(
        &self,
        since: tokio::time::Instant,
        until: tokio::time::Instant,
        tool: Option<[f64; 2]>,
        newest_only: bool,
    ) -> Result<Vec<Arc<Shot>>> {
        let (from, to) = (self.belt_run(since), self.belt_run(until));
        let mut runs = belt::crossings(&self.belt_recipe_now(), self.scene.centre[0], from, to);
        if newest_only && runs.len() > 1 {
            runs.drain(..runs.len() - 1);
        }
        runs.into_iter()
            .map(|run| {
                // The belt only runs forward: halve the time until it had run that far.
                let (mut lo, mut hi) = (since, until);
                for _ in 0..48 {
                    let mid = lo + (hi - lo) / 2;
                    if self.belt_run(mid) < run {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let ago = (until - hi).as_millis() as u64;
                let frame = self.practice_hdr(
                    SIM_BELT_CAMERA,
                    belt::render(&self.scene, &self.belt_recipe_now(), run, tool),
                )?;
                Ok(Arc::new(Shot {
                    frame_id: self.frames.fetch_add(1, Ordering::Relaxed) + 1,
                    captured_ms: now_ms().saturating_sub(ago),
                    at: hi,
                    frame,
                    depth: None,
                }))
            })
            .collect()
    }

    /// A practice camera's picture `frame` as it shows it: with HDR on, merged from three
    /// exposures of it.
    pub(super) fn practice_hdr(&self, camera: &str, frame: Frame) -> Result<Frame> {
        if !self.settings_of(camera).is_some_and(|s| s.hdr) {
            return Ok(frame);
        }
        let frames: Vec<Frame> = light::HDR_EXPOSURES
            .iter()
            .map(|&k| light::exposed(&frame, k))
            .collect();
        light::fuse(&frames)
    }

    #[cfg(feature = "industrial")]
    fn shot_of(&self, taken: crate::industrial::Taken) -> Arc<Shot> {
        let ago = taken.at.elapsed();
        Arc::new(Shot {
            frame_id: self.frames.fetch_add(1, Ordering::Relaxed) + 1,
            captured_ms: now_ms().saturating_sub(ago.as_millis() as u64),
            at: tokio::time::Instant::from_std(taken.at),
            frame: taken.frame,
            depth: None,
        })
    }

    pub(super) fn shoot(
        &self,
        job: &str,
        tool: Option<[f64; 2]>,
    ) -> Result<(VisionJob, String, Arc<Shot>)> {
        let mut job = self.job(job)?;
        let camera = job
            .camera
            .clone()
            .filter(|c| !c.is_empty())
            .ok_or_else(|| {
                Error::invalid(format!(
                    "Vision job \"{}\" has no camera yet. Open Vision, step Image.",
                    job.name
                ))
            })?;
        if self.practice_only() && !self.is_simulated_camera(&camera) {
            return Err(Error::unsupported(format!(
                "A dry run takes no pictures with a real camera: vision job \"{}\" uses {camera}. Try it with a practice camera or a picture file.",
                job.name
            )));
        }
        // A camera that waits for its input line shows the newest picture the line fired:
        // asking for one now would set it running free under the program that follows it.
        #[cfg(feature = "industrial")]
        if let (
            true,
            Some(PictureTrigger::Line {
                line,
                falling,
                strobe,
            }),
        ) = (
            is_industrial(&camera),
            job.belt.as_ref().map(|b| b.pictures),
        ) {
            let trigger = crate::industrial::LineTrigger {
                line,
                falling,
                strobe,
            };
            let taken =
                self.industrial
                    .triggered(&camera, self.settings_of(&camera), trigger, None)?;
            let Some(taken) = taken.into_iter().next() else {
                return Err(Error::timeout(format!(
                    "No picture yet: the camera takes one when its input line Line{line} fires."
                )));
            };
            let shot = self.shot_of(taken);
            self.last.lock().insert(camera.clone(), shot.clone());
            return Ok((job, camera, shot));
        }
        let shot = self.shot_from(&camera, &job, tool)?;
        if job.image_size.is_none() {
            // The first picture sets the size the job's region and part sizes are in.
            job.image_size = Some([shot.frame.width, shot.frame.height]);
            let mut inner = self.inner.lock();
            if let Some(slot) = inner.stored.jobs.iter_mut().find(|j| j.id == job.id) {
                slot.image_size = job.image_size;
                self.keep(&inner)?;
            }
        }
        Ok((job, camera, shot))
    }

    /// A new picture of `camera`, one of `job`'s own, for the panel to show: from one of its
    /// other cameras the whole picture counts, as for a program (the search area is drawn on
    /// the first camera's picture).
    pub(super) fn shoot_with(
        &self,
        job: &str,
        camera: &str,
        tool: Option<[f64; 2]>,
    ) -> Result<(VisionJob, String, Arc<Shot>)> {
        let found = self.job(job)?;
        if found.camera.as_deref() == Some(camera) {
            return self.shoot(job, tool);
        }
        if !found.more_cameras.iter().any(|c| c == camera) {
            return Err(Error::invalid(format!(
                "Vision job \"{}\" does not use the camera {camera}. Add it in step Image.",
                found.name
            )));
        }
        if self.practice_only() && !self.is_simulated_camera(camera) {
            return Err(Error::unsupported(format!(
                "A dry run takes no pictures with a real camera: vision job \"{}\" uses {camera}. Try it with a practice camera or a picture file.",
                found.name
            )));
        }
        let shot = self.shot_from(camera, &found, tool)?;
        let whole = VisionJob {
            region: None,
            ..found
        };
        Ok((whole, camera.to_string(), shot))
    }

    /// A new picture of `camera` for `job`, kept as the camera's last.
    pub(super) fn shot_from(
        &self,
        camera: &str,
        job: &VisionJob,
        tool: Option<[f64; 2]>,
    ) -> Result<Arc<Shot>> {
        // The practice belt is drawn as it is at one moment; a camera's picture is stamped
        // when it arrives (the newest frame it has).
        let before = tokio::time::Instant::now();
        let (frame, depth) = if is_depth_camera(camera) {
            let depth = self.depth_picture(camera, job)?;
            (depth.picture(), Some(Arc::new(depth)))
        } else {
            (self.capture(camera, tool, before)?, None)
        };
        let at = if camera == SIM_BELT_CAMERA || self.virtual_camera(camera).is_some() {
            before
        } else {
            tokio::time::Instant::now()
        };
        let shot = Arc::new(Shot {
            frame_id: self.frames.fetch_add(1, Ordering::Relaxed) + 1,
            captured_ms: now_ms(),
            at,
            frame,
            depth,
        });
        self.last.lock().insert(camera.to_string(), shot.clone());
        Ok(shot)
    }

    /// A depth camera's picture: the practice bin, a depth picture file (with the job's
    /// lens), or a 3D camera's program asked over HTTP (`GET <address>/depth`).
    fn depth_picture(&self, camera: &str, job: &VisionJob) -> Result<bin::DepthMap> {
        if camera == SIM_BIN_CAMERA {
            return Ok(self.pile.lock().render());
        }
        if let Some(path) = camera.strip_prefix("depth:") {
            let lens = job.bin.as_ref().and_then(|b| b.lens.clone()).ok_or_else(|| {
                Error::invalid(format!(
                    "Vision job \"{}\" reads a depth picture file: give the depth camera's lens (fx, fy, cx, cy) in step Parts, under Bin.",
                    job.name
                ))
            })?;
            let bytes = std::fs::read(path)
                .map_err(|e| Error::not_found(format!("depth picture {path}: {e}")))?;
            return bin::DepthMap::decode_png(&bytes, lens);
        }
        if let Some(address) = camera.strip_prefix("3d:") {
            let url = crate::http::Url::parse(address.trim())
                .map_err(|why| Error::invalid(format!("The 3D camera's address {why}.")))?;
            let answer = crate::http::request(
                &url,
                "GET",
                "/depth",
                None,
                std::time::Duration::from_secs(5),
            )
            .and_then(|answer| {
                if answer.status == 200 {
                    Ok(answer)
                } else {
                    Err(crate::http::Failure::Connect(format!("it answered HTTP {}", answer.status)))
                }
            })
            .map_err(|failure| {
                Error::new(
                    ErrorCode::NotConnected,
                    format!(
                        "The 3D camera's program at {url} does not answer: {failure}. Start it (it answers GET /depth, the Delta X 3D API)."
                    ),
                )
            })?;
            let value: serde_json::Value = serde_json::from_slice(&answer.body).map_err(|_| {
                Error::invalid("The 3D camera's program did not answer with JSON (Delta X 3D API).")
            })?;
            return bin::DepthMap::from_api(&value);
        }
        Err(Error::invalid(format!("{camera} is not a depth camera")))
    }

    pub(super) fn capture(
        &self,
        camera: &str,
        tool: Option<[f64; 2]>,
        at: tokio::time::Instant,
    ) -> Result<Frame> {
        if is_practice_camera(camera) && self.practice_board.load(Ordering::Relaxed) {
            return Ok(self.scene.render_board(tool));
        }
        if camera == SIM_CAMERA || camera == SIM_BELT_CAMERA {
            if let Some(frame) = self.world_picture(camera, at) {
                return Ok(frame);
            }
        }
        if camera == SIM_CAMERA {
            if let Some(items) = self.table_parts.lock().clone() {
                return Ok(self.scene.render_items(&items, tool));
            }
            return Ok(self.scene.render(tool));
        }
        if camera == SIM_SHAPES_CAMERA {
            return Ok(self.shapes.render(tool));
        }
        if camera == SIM_CHECKS_CAMERA {
            let lamp = *self.checks_lamp.lock();
            if lamp == crate::scene::Lamp::SAME {
                return Ok(self.checks.render(tool));
            }
            return Ok(self.checks.render_lit(tool, lamp));
        }
        if camera == SIM_CODES_CAMERA {
            return Ok(self.codes.render(tool));
        }
        if camera == SIM_TEXT_CAMERA {
            return Ok(self.texts.render(tool));
        }
        if camera == SIM_KINDS_CAMERA {
            return Ok(self.kinds_scene().render(tool));
        }
        if let Some(scene) = self.wide_view(camera, tool) {
            // The camera on the arm does not see the tool it rides with.
            let tool = if camera == SIM_ARM_CAMERA { None } else { tool };
            return Ok(scene.render(tool));
        }
        if camera == SIM_SHINY_CAMERA || camera == SIM_CLEAR_CAMERA {
            let scene = if camera == SIM_SHINY_CAMERA {
                &self.glossy
            } else {
                &self.clear
            };
            if self.settings_of(camera).is_some_and(|s| s.hdr) {
                let frames: Vec<Frame> = light::HDR_EXPOSURES
                    .iter()
                    .map(|&k| scene.render_exposed(tool, k))
                    .collect();
                return light::fuse(&frames);
            }
            return Ok(scene.render(tool));
        }
        if camera == SIM_BELT_CAMERA {
            let recipe = self.belt_recipe_now();
            return self.practice_hdr(
                camera,
                belt::render(&self.scene, &recipe, self.belt_run(at), tool),
            );
        }
        if let Some(path) = camera.strip_prefix("file:") {
            return self.picture_file(path);
        }
        if let Some(dir) = camera.strip_prefix("folder:") {
            let Some(path) = self.folder_place(dir)?.1 else {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("The folder {dir} holds no pictures (png, jpg, jpeg, bmp)."),
                ));
            };
            return self.picture_file(&path.to_string_lossy());
        }
        if let Some(source) = self.virtual_camera(camera) {
            return Ok(source(at));
        }
        if is_industrial(camera) {
            #[cfg(feature = "industrial")]
            return self.grab_industrial(camera);
            #[cfg(not(feature = "industrial"))]
            return Err(Error::unsupported(
                "industrial cameras are not part of this build",
            ));
        }
        #[cfg(feature = "camera")]
        {
            self.cameras.grab(camera)
        }
        #[cfg(not(feature = "camera"))]
        {
            Err(Error::unsupported("cameras are not part of this build"))
        }
    }

    /// A picture of an industrial camera; with HDR, merged from three exposures around the
    /// one set (each kept inside what the camera takes).
    #[cfg(feature = "industrial")]
    fn grab_industrial(&self, camera: &str) -> Result<Frame> {
        let settings = self.settings_of(camera);
        let hdr = settings
            .as_ref()
            .filter(|s| s.hdr)
            .and_then(|s| s.exposure_us.map(|us| (s.clone(), us)));
        let Some((settings, us)) = hdr else {
            return self.industrial.grab(camera, settings);
        };
        let range = self.industrial.limits(camera).exposure;
        let mut frames = Vec::with_capacity(light::HDR_EXPOSURES.len());
        for k in light::HDR_EXPOSURES {
            let mut exposure = us * k;
            if let Some([min, max]) = range {
                exposure = exposure.clamp(min, max);
            }
            let one = CameraSettings {
                exposure_us: Some(exposure),
                ..settings.clone()
            };
            frames.push(self.industrial.grab(camera, Some(one))?);
        }
        // Put the camera back on the exposure set.
        let _ = self.industrial.grab(camera, Some(settings));
        light::fuse(&frames)
    }

    fn picture_file(&self, path: &str) -> Result<Frame> {
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some((stamp, frame)) = self.files.lock().get(path) {
            if *stamp == modified && modified.is_some() {
                return Ok(frame.as_ref().clone());
            }
        }
        let bytes = std::fs::read(path).map_err(|e| {
            Error::new(
                ErrorCode::NotFound,
                format!("The picture {path} cannot be read ({e})."),
            )
        })?;
        let frame = Frame::decode(&bytes)?;
        let mut files = self.files.lock();
        files.clear();
        files.insert(path.to_string(), (modified, Arc::new(frame.clone())));
        Ok(frame)
    }
}
