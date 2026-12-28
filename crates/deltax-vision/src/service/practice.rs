//! Practice cameras, virtual scenes and their ready-made jobs. Live acquisition
//! and calibration remain with the surrounding vision service.
use super::training::kind_circle;
use super::*;

impl VisionService {
    /// From now on take pictures only with cameras the app draws (the practice cameras, the
    /// virtual ones) or reads from a file, and ask no external detector: the service of a dry
    /// run. Detectors it started are stopped.
    pub fn keep_to_practice(&self) {
        self.practice_only.store(true, Ordering::SeqCst);
        self.launcher.stop_all();
    }

    /// True for a camera a dry run may use: one the app draws or a picture file.
    pub fn is_simulated_camera(&self, camera: &str) -> bool {
        is_practice_camera(camera)
            || camera == SIM_BIN_CAMERA
            || matches!(
                CameraKind::of(camera).0,
                CameraKind::File | CameraKind::Folder
            )
            || self.virtual_camera(camera).is_some()
    }

    pub(super) fn practice_only(&self) -> bool {
        self.practice_only.load(Ordering::SeqCst)
    }

    /// Add a camera drawn by a virtual cell (or replace the one with this id). Its pictures
    /// are stamped with the moment they show, like the practice belt's.
    pub fn add_virtual_camera(&self, id: &str, name: &str, source: CameraSource) {
        let mut cameras = self.virtual_cameras.lock();
        cameras.retain(|(known, _, _)| known != id);
        cameras.push((id.to_string(), name.to_string(), source));
    }

    pub(super) fn virtual_camera(&self, id: &str) -> Option<CameraSource> {
        self.virtual_cameras
            .lock()
            .iter()
            .find(|(known, _, _)| known == id)
            .map(|(_, _, source)| source.clone())
    }

    /// The practice scene (tests compare what is found with where its parts are).
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// What the shapes practice camera shows.
    pub fn shapes_scene(&self) -> &Scene {
        &self.shapes
    }

    /// What the checking practice camera shows.
    pub fn checks_scene(&self) -> &Scene {
        &self.checks
    }

    /// What the codes practice camera shows.
    pub fn codes_scene(&self) -> &Scene {
        &self.codes
    }

    /// What the text practice camera shows.
    pub fn texts_scene(&self) -> &Scene {
        &self.texts
    }

    pub fn glossy_scene(&self) -> &Scene {
        &self.glossy
    }

    pub fn clear_scene(&self) -> &Scene {
        &self.clear
    }

    /// The parts on the practice belt at `at` (tests compare where a robot picks with this).
    pub fn belt_parts(&self, at: tokio::time::Instant) -> Vec<belt::BeltPart> {
        belt::parts_after(&self.belt_recipe_now(), self.belt_run(at))
    }

    /// Where robots stand, for cameras on the arm: the engine answers from its devices.
    pub fn use_robot_position(&self, robot_at: RobotAt) {
        *self.robot_at.lock() = Some(robot_at);
    }

    /// Where `robot` (or the only robot) stands now; `NotFound` when there is no robot.
    pub(super) fn robot_now(&self, robot: Option<&str>) -> Result<[f64; 3]> {
        let source = self.robot_at.lock().clone();
        match source {
            Some(at) => at(robot),
            None => Err(Error::new(ErrorCode::NotFound, "No robot is connected.")),
        }
    }

    /// The look-alike discs as the practice camera sees them now.
    pub fn kinds_scene(&self) -> Arc<Scene> {
        self.kinds_layout.lock().1.clone()
    }

    /// Lay the look-alike discs out anew (another layout, a new picture to try the kinds
    /// on); answers which layout lies now.
    pub fn next_practice_layout(&self) -> u64 {
        let mut now = self.kinds_layout.lock();
        let next = now.0 + 1;
        *now = (next, Arc::new(Scene::kinds(next)));
        next
    }

    /// The wide practice table.
    pub fn wide_scene(&self) -> &Scene {
        &self.wide
    }

    /// The wide table as `camera` sees it now (`tool`: where the simulated robot is).
    pub fn wide_view(&self, camera: &str, tool: Option<[f64; 2]>) -> Option<Scene> {
        let (centre, turn) = match camera {
            SIM_ARM_CAMERA => {
                // It follows the robot whose place gives its parts' positions.
                let at = match self.robot_now(None) {
                    Ok(p) => [p[0], p[1]],
                    Err(_) => tool.unwrap_or([PRACTICE_ARM_AT[0], PRACTICE_ARM_AT[1]]),
                };
                ([at[0] + ARM_MOUNT[0], at[1] + ARM_MOUNT[1]], 0.0)
            }
            SIM_LEFT_CAMERA => LEFT_VIEW,
            SIM_RIGHT_CAMERA => RIGHT_VIEW,
            _ => return None,
        };
        Some(self.wide.seen_from(centre, turn))
    }

    /// Let the practice belt run as `drive` says (mm run at a moment; `None` = it does not
    /// know, the belt then runs on the clock). The engine drives it from the practice belt
    /// job's encoder, so a simulated conveyor moves it.
    pub fn drive_practice_belt(&self, drive: BeltDrive) {
        *self.belt_drive.lock() = Some(drive);
    }

    /// Lay the practice chessboard on the practice table (both practice cameras see it), or
    /// take it away.
    pub fn show_practice_board(&self, on: bool) {
        self.practice_board.store(on, Ordering::Relaxed);
        self.bus.emit(CoreEvent::Vision {});
    }

    /// Put another lamp over the checking practice camera (to practise checking when the
    /// light changes).
    pub fn set_checks_lamp(&self, lamp: crate::scene::Lamp) {
        *self.checks_lamp.lock() = lamp;
    }

    pub fn practice_board_shown(&self) -> bool {
        self.practice_board.load(Ordering::Relaxed)
    }

    // ── the practice world ──

    /// The practice grounds in the hall at `at`: the table and the belt where their cameras
    /// hang, each only when a job looks with that camera.
    pub fn practice_grounds(&self, at: tokio::time::Instant) -> crate::world::Grounds {
        let (table, belt) = {
            let inner = self.inner.lock();
            let used = |camera: &str| {
                inner
                    .stored
                    .jobs
                    .iter()
                    .any(|j| j.camera.as_deref() == Some(camera))
            };
            let place = |camera: &str| {
                inner
                    .stored
                    .camera_settings
                    .iter()
                    .find(|s| s.camera == camera)
                    .and_then(|s| s.sim_place)
                    .unwrap_or_default()
            };
            (
                used(SIM_CAMERA).then(|| place(SIM_CAMERA)),
                used(SIM_BELT_CAMERA).then(|| place(SIM_BELT_CAMERA)),
            )
        };
        crate::world::Grounds {
            table,
            belt: belt.map(|place| (place, self.belt_run(at))),
        }
    }

    /// The engine plays the practice world with these tools (hall X, Y of every simulated
    /// robot), or stops with `None`: the practice cameras then draw the tool they are given.
    pub fn set_practice_tools(&self, tools: Option<Vec<[f64; 2]>>) {
        *self.world_tools.lock() = tools;
    }

    /// The tool of simulated robot `robot` switched on at hall X, Y and its own Z: it takes
    /// the practice part under it, if any. `None` when no practice ground is in the hall.
    pub fn practice_grab(
        &self,
        robot: &str,
        tool: [f64; 3],
        surface_z: Option<f64>,
    ) -> Option<crate::world::WorldEventKind> {
        let grounds = self.practice_grounds(tokio::time::Instant::now());
        if grounds == crate::world::Grounds::default() {
            return None;
        }
        let table = self.table_items();
        Some(
            self.world
                .lock()
                .grab(robot, tool, surface_z, &table, &grounds, now_ms()),
        )
    }

    /// The tool of simulated robot `robot` switched off at hall X, Y: what it held lies there.
    pub fn practice_release(&self, robot: &str, tool: [f64; 2], turned: f64) {
        let grounds = self.practice_grounds(tokio::time::Instant::now());
        self.world
            .lock()
            .release(robot, tool, turned, &grounds, now_ms());
    }

    /// What the practice world counted, its latest tool switches and what each robot holds.
    pub fn practice_world(
        &self,
    ) -> (
        crate::world::WorldCounts,
        Vec<crate::world::WorldEvent>,
        Vec<(String, crate::scene::SceneItem)>,
    ) {
        let world = self.world.lock();
        (world.counts(), world.events(), world.holding())
    }

    /// What the practice world counted, without its events.
    pub fn practice_counts(&self) -> crate::world::WorldCounts {
        self.world.lock().counts()
    }

    /// Whether a practice table or belt is in the hall (a vision job uses its camera).
    pub fn practice_hall_open(&self) -> bool {
        self.practice_grounds(tokio::time::Instant::now()) != crate::world::Grounds::default()
    }

    /// Authoritative feeder positions for the workspace, independent of detections.
    pub fn feeder_bars(&self, robot: deltax_contract::SimPlace) -> Vec<[f64; 3]> {
        let grounds = self.practice_grounds(tokio::time::Instant::now());
        let Some(table) = grounds.table else {
            return Vec::new();
        };
        let world = self.world.lock();
        if !world.feeding() {
            return Vec::new();
        }
        world
            .items_on(false, &[], &grounds)
            .iter()
            .map(|part| {
                let [x, y] = robot.from_hall(table.to_hall([part.x, part.y]));
                [x, y, part.angle + table.turn - robot.turn]
            })
            .collect()
    }

    /// Feed only the built-in practice table. Never replace a custom scene.
    pub fn practice_feed(&self, keep_tray: bool) -> Result<()> {
        let job = self.job(PRACTICE_JOB)?;
        if job.camera.as_deref() != Some(SIM_CAMERA)
            || job.belt.is_some()
            || !job.more_cameras.is_empty()
            || job.detector.is_some()
            || self.table_parts.lock().is_some()
            || self.practice_board_shown()
        {
            return Err(Error::invalid(
                "Use the built-in Practice table without a board or external detector.",
            ));
        }
        if !self.world.lock().feed(&self.scene.items, keep_tray) {
            return Err(Error::invalid(
                "Release the simulated part before refilling the table.",
            ));
        }
        Ok(())
    }

    /// Lay the practice parts out again and count from zero.
    pub fn reset_practice_world(&self) {
        self.world.lock().reset();
    }

    /// The practice table or belt as the world has it now, with every simulated tool; `None`
    /// while the engine does not play the world.
    pub(super) fn world_picture(&self, camera: &str, at: tokio::time::Instant) -> Option<Frame> {
        let tools = self.world_tools.lock().clone()?;
        let grounds = self.practice_grounds(at);
        let belt_camera = camera == SIM_BELT_CAMERA;
        let ground = if belt_camera {
            grounds.belt.map(|(p, _)| p)
        } else {
            grounds.table
        };
        let (place, items) = match ground {
            Some(place) => {
                let table = self.table_items();
                (
                    place,
                    self.world.lock().items_on(belt_camera, &table, &grounds),
                )
            }
            // No job looks with this camera yet: its parts as they are laid out.
            None => {
                let place = self
                    .settings_of(camera)
                    .and_then(|s| s.sim_place)
                    .unwrap_or_default();
                let items = if belt_camera {
                    belt::parts_after(&self.belt_recipe_now(), self.belt_run(at))
                        .into_iter()
                        .map(|p| p.item)
                        .collect()
                } else {
                    self.table_items()
                };
                (place, items)
            }
        };
        let mut frame = if belt_camera {
            belt::render_items(&self.scene, &items, None)
        } else {
            self.scene.render_items(&items, None)
        };
        let seen: Vec<[f64; 2]> = tools.iter().map(|&t| place.from_hall(t)).collect();
        self.scene.paint_tools(&mut frame, &seen);
        if belt_camera {
            return self.practice_hdr(camera, frame).ok();
        }
        Some(frame)
    }

    /// How far the practice belt has run at `at`, mm. Do not call it with `world` locked.
    pub(super) fn belt_run(&self, at: tokio::time::Instant) -> f64 {
        let drive = self.belt_drive.lock().clone();
        if let Some(run) = drive.and_then(|drive| drive(at)) {
            return run;
        }
        let t = if at >= self.belt_started {
            (at - self.belt_started).as_secs_f64()
        } else {
            -(self.belt_started - at).as_secs_f64()
        };
        t * self.belt_recipe_now().speed
    }

    /// Store a ready-made job over the one it replaces, whatever became of that.
    fn put_job(&self, mut job: VisionJob) -> Result<VisionJob> {
        job.revision = self.job(&job.id).map_or(0, |now| now.revision);
        self.save_job(job)
    }

    /// Store a ready-made calibration over the one it replaces.
    fn put_calibration(&self, camera: &str, mut calibration: Calibration) -> Result<Calibration> {
        let now = self.calibrations(camera);
        let now = now
            .iter()
            .find(|c| calibration::same_robot(c, &calibration));
        calibration.revision = now.map_or(0, |c| c.revision);
        self.set_calibration(camera, calibration)
    }

    /// Make (or put back) the ready-made job on the practice camera: its parts taught from
    /// the scene and the camera calibrated, so the example program runs at once. With `belt`
    /// the job is on the practice belt: the same parts, riding past.
    pub fn practice(&self, belt: bool) -> Result<VisionJob> {
        let frame = self.scene.render(None);
        let (name, camera) = if belt {
            (BELT_PRACTICE_JOB, SIM_BELT_CAMERA)
        } else {
            (PRACTICE_JOB, SIM_CAMERA)
        };
        let mut job = VisionJob {
            id: self.job(name).map(|j| j.id).unwrap_or_default(),
            name: name.to_string(),
            camera: Some(camera.to_string()),
            image_size: Some([frame.width, frame.height]),
            region: None,
            parts: Vec::new(),
            output: JobOutput::default(),
            belt: None,
            detector: None,
            light: Default::default(),
            bin: None,
            more_cameras: Vec::new(),
            revision: 0,
        };
        if belt {
            job.belt = Some(Belt {
                velocity: [self.belt_recipe_now().speed, 0.0],
                encoder: None,
                encoder_scale: 1.0,
                conveyor: None,
                picture_delay_ms: 0.0,
                pictures: Default::default(),
                width: None,
                drawn: None,
                sensor: None,
            });
            job.output = JobOutput {
                list: "BeltParts".to_string(),
                order: PickOrder::FirstToLeave,
                max_parts: None,
                keep_failed: false,
            };
        }
        let mut kinds: Vec<&str> = Vec::new();
        for item in self.scene.items.iter().filter(|i| !i.touching) {
            if kinds.contains(&item.kind) {
                continue;
            }
            kinds.push(item.kind);
            let reach = item.shape.reach() / self.scene.mm_per_px + 6.0;
            let [u, v] = self.scene.to_pixel(item.x, item.y);
            let sample = TeachBox {
                x: u - reach,
                y: v - reach,
                width: 2.0 * reach,
                height: 2.0 * reach,
                ..Default::default()
            };
            let mut part = teach::propose(&frame, &job, sample)?.part;
            part.name = item.kind.to_string();
            job.parts.push(part);
        }
        let mut calibration = self.scene.calibration();
        calibration.updated_ms = Some(now_ms());
        self.put_calibration(camera, calibration)?;
        self.put_job(job)
    }

    /// A job on the checking practice camera, made the way a user would: a good plate taught
    /// by its outline, with its length, its hole, its mark and its surface checked, and the
    /// camera calibrated. Every bad plate then fails, every good one passes.
    pub fn practice_checks(&self) -> Result<VisionJob> {
        let scene = &self.checks;
        let frame = scene.render(None);
        let mut job = VisionJob {
            id: self
                .job(CHECKS_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: CHECKS_PRACTICE_JOB.to_string(),
            camera: Some(SIM_CHECKS_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Plates".to_string(),
                ..JobOutput::default()
            },
            ..VisionJob::default()
        };
        let good = *scene
            .items
            .iter()
            .find(|i| i.kind == "Good")
            .ok_or_else(|| Error::internal("the checking practice has no good plate"))?;
        let [u, v] = scene.to_pixel(good.x, good.y);
        let reach = good.shape.reach() / scene.mm_per_px + 8.0;
        let sample = TeachBox {
            x: (u - reach).round(),
            y: (v - reach).round(),
            width: (2.0 * reach).round(),
            height: (2.0 * reach).round(),
            by: Some(TeachBy::Shape),
            ..Default::default()
        };
        let mut part = teach::propose(&frame, &job, sample.clone())?.part;
        let model = part
            .model
            .as_ref()
            .ok_or_else(|| Error::internal("the practice plate has no outline"))?;
        // Sample pixels are frame pixels less the corner of the crop (kept whole: k = 1).
        let k = model.pixel;
        let crop = [sample.x - model.area.x * k, sample.y - model.area.y * k];
        let at = |along: f64, across: f64| {
            let (s, c) = good.angle.to_radians().sin_cos();
            let [u, v] = scene.to_pixel(
                good.x + along * c - across * s,
                good.y + along * s + across * c,
            );
            [(u - crop[0]) / k, (v - crop[1]) / k]
        };
        let square = |along: f64, side: f64| {
            let [x, y] = at(along, 0.0);
            let h = side / 2.0 / scene.mm_per_px / k;
            VisionRegion {
                x: x - h,
                y: y - h,
                width: 2.0 * h,
                height: 2.0 * h,
            }
        };
        let check = |id, name: &str, kind, min, max| PartCheck {
            id,
            name: name.to_string(),
            kind,
            min,
            max,
            enabled: true,
        };
        let hole_at = crate::scene::Plate::HOLE_AT;
        part.name = "Plate".to_string();
        // A bad plate looks less like the good one: found anyway, to be checked.
        part.finder = Finder::Shape { min_score: 0.6 };
        part.checks = vec![
            check(
                1,
                "Length",
                CheckKind::Distance {
                    from: at(-24.0, -7.0),
                    to: at(24.0, -7.0),
                },
                Some(39.5),
                Some(40.5),
            ),
            check(
                2,
                "Hole",
                CheckKind::Circle {
                    area: square(hole_at, 13.0),
                    max_offset: Some(0.5),
                },
                Some(7.6),
                Some(8.4),
            ),
            check(
                3,
                "Mark",
                CheckKind::Present {
                    area: square(-hole_at, 9.0),
                },
                Some(70.0),
                None,
            ),
            check(
                4,
                "Surface",
                CheckKind::Compare {
                    area: None,
                    threshold: 40.0,
                },
                None,
                Some(0.3),
            ),
        ];
        job.parts.push(part);
        let mut calibration = scene.calibration();
        calibration.updated_ms = Some(now_ms());
        self.put_calibration(SIM_CHECKS_CAMERA, calibration)?;
        self.put_job(job)
    }

    /// The codes practice: the labels of the codes practice camera read by two parts, the
    /// square codes (QR, Data Matrix) and the barcodes, on a calibrated camera.
    pub fn practice_codes(&self) -> Result<VisionJob> {
        let frame = self.codes.render(None);
        let reader = |id: u32, name: &str, color: &str, kinds: &[CodeKind]| VisionPart {
            id,
            name: name.to_string(),
            color: color.to_string(),
            finder: Finder::Code {
                kinds: CodeSet::of(kinds),
            },
            enabled: true,
            ..VisionPart::default()
        };
        let job = VisionJob {
            id: self
                .job(CODES_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: CODES_PRACTICE_JOB.to_string(),
            camera: Some(SIM_CODES_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Codes".to_string(),
                ..JobOutput::default()
            },
            parts: vec![
                reader(
                    1,
                    "Square codes",
                    "#22c55e",
                    &[CodeKind::Qr, CodeKind::DataMatrix],
                ),
                reader(
                    2,
                    "Barcodes",
                    "#3b82f6",
                    &[
                        CodeKind::Code128,
                        CodeKind::Ean13,
                        CodeKind::UpcA,
                        CodeKind::Code39,
                    ],
                ),
            ],
            ..VisionJob::default()
        };
        let mut calibration = self.codes.calibration();
        calibration.updated_ms = Some(now_ms());
        self.put_calibration(SIM_CODES_CAMERA, calibration)?;
        self.put_job(job)
    }

    /// The box round line `line` (0 the lot, 1 the date) of label `label` of the text
    /// practice camera, frame pixels: a sample to teach from on the labels lying straight.
    pub fn practice_text_box(&self, label: usize, line: usize) -> TeachBox {
        let scene = &self.texts;
        let item = &scene.items[label];
        let printed = &crate::scene::printed_texts()[label];
        let (along, across) = printed.line_centre(line);
        let (c, s) = (item.angle.to_radians().cos(), item.angle.to_radians().sin());
        let centre = scene.to_pixel(
            item.x + along * c - across * s,
            item.y + along * s + across * c,
        );
        let (cols, _) = crate::print::line(printed.lines[line]);
        let (length, height) = (
            cols as f64 * printed.dot / scene.mm_per_px + 8.0,
            crate::print::ROWS as f64 * printed.dot / scene.mm_per_px + 6.0,
        );
        TeachBox {
            x: centre[0] - length / 2.0,
            y: centre[1] - height / 2.0,
            width: length,
            height,
            by: Some(TeachBy::Text),
            text: Some(printed.lines[line].to_string()),
            ..TeachBox::default()
        }
    }

    /// The text practice: the lot number and the expiry date of the labels of the text
    /// practice camera, read by two parts whose characters were taught from the lines of
    /// the three labels lying straight, on a calibrated camera.
    pub fn practice_text(&self) -> Result<VisionJob> {
        let frame = self.texts.render(None);
        let mut font: Option<crate::ocr::Font> = None;
        for (label, line) in [(0, 0), (0, 1), (2, 0), (4, 0), (4, 1)] {
            let sample = self.practice_text_box(label, line);
            let window = detect::Window {
                x0: sample.x.round() as u32,
                y0: sample.y.round() as u32,
                x1: (sample.x + sample.width).round() as u32,
                y1: (sample.y + sample.height).round() as u32,
            };
            let gray = crate::shape::Gray::of(&frame, window);
            let text = sample.text.unwrap_or_default();
            font =
                Some(crate::ocr::teach(&gray, &text, font.as_ref(), None).map_err(Error::invalid)?);
        }
        let font = font.map(|f| f.stored(1.0));
        let reader = |id: u32, name: &str, color: &str, format: &str| VisionPart {
            id,
            name: name.to_string(),
            color: color.to_string(),
            finder: Finder::Text {
                format: format.to_string(),
                min_score: crate::teach::TEXT_SCORE,
            },
            font: font.clone(),
            enabled: true,
            ..VisionPart::default()
        };
        let job = VisionJob {
            id: self
                .job(TEXT_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: TEXT_PRACTICE_JOB.to_string(),
            camera: Some(SIM_TEXT_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Labels".to_string(),
                ..JobOutput::default()
            },
            parts: vec![
                reader(1, "Lot", "#22c55e", "LOT 9999-A"),
                reader(2, "Expiry", "#3b82f6", "EXP 9999-99-99"),
            ],
            ..VisionJob::default()
        };
        let mut calibration = self.texts.calibration();
        calibration.updated_ms = Some(now_ms());
        self.put_calibration(SIM_TEXT_CAMERA, calibration)?;
        self.put_job(job)
    }

    /// The shiny and clear practice: glossy discs and bars taught from matte samples and
    /// found with their glare left out, and clear discs found on a backlight by their dark
    /// rim, filled in. Both cameras calibrated. Gives back the glossy job.
    pub fn practice_shiny(&self) -> Result<VisionJob> {
        let scene = &self.glossy;
        let frame = scene.render(None);
        let mut job = VisionJob {
            id: self
                .job(GLOSSY_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: GLOSSY_PRACTICE_JOB.to_string(),
            camera: Some(SIM_SHINY_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Glossy".to_string(),
                ..JobOutput::default()
            },
            light: Light {
                glare: true,
                backlight: false,
            },
            ..VisionJob::default()
        };
        // Taught from the matte ones, as from a clean sample.
        let glinting: Vec<usize> = scene.glints.iter().map(|g| g.item).collect();
        let mut kinds: Vec<&str> = Vec::new();
        for (i, item) in scene.items.iter().enumerate() {
            if glinting.contains(&i) || kinds.contains(&item.kind) {
                continue;
            }
            kinds.push(item.kind);
            let reach = item.shape.reach() / scene.mm_per_px + 6.0;
            let [u, v] = scene.to_pixel(item.x, item.y);
            let sample = TeachBox {
                x: u - reach,
                y: v - reach,
                width: 2.0 * reach,
                height: 2.0 * reach,
                ..Default::default()
            };
            let mut part = teach::propose(&frame, &job, sample)?.part;
            part.name = item.kind.to_string();
            job.parts.push(part);
        }
        let mut calibration = scene.calibration();
        calibration.updated_ms = Some(now_ms());
        self.put_calibration(SIM_SHINY_CAMERA, calibration)?;
        let glossy = self.put_job(job)?;

        let scene = &self.clear;
        let frame = scene.render(None);
        let px = 18.0 / scene.mm_per_px;
        let job = VisionJob {
            id: self
                .job(CLEAR_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: CLEAR_PRACTICE_JOB.to_string(),
            camera: Some(SIM_CLEAR_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Clear".to_string(),
                ..JobOutput::default()
            },
            light: Light {
                glare: false,
                backlight: true,
            },
            parts: vec![VisionPart {
                id: 1,
                name: "Clear disc".to_string(),
                color: "#06b6d4".to_string(),
                // The rim is what shows: darker than the light through the part and around.
                finder: Finder::Brightness {
                    brighter: false,
                    threshold: 0.5,
                },
                shape: PartShape::Circle,
                width: px,
                length: px,
                tolerance: 0.2,
                size_mm: Some([18.0, 18.0]),
                enabled: true,
                ..VisionPart::default()
            }],
            ..VisionJob::default()
        };
        let mut calibration = scene.calibration();
        calibration.updated_ms = Some(now_ms());
        self.put_calibration(SIM_CLEAR_CAMERA, calibration)?;
        self.put_job(job)?;
        Ok(glossy)
    }

    /// The look-alike practice: brass discs of one size and colour found by their colour,
    /// sorted into five kinds by their marks from examples named on two layouts, trained;
    /// the practice camera then shows a layout not used for the examples.
    pub fn practice_kinds(&self) -> Result<VisionJob> {
        let first = Scene::kinds(0);
        let frame = first.render(None);
        let mut job = VisionJob {
            id: self
                .job(KINDS_PRACTICE_JOB)
                .map(|j| j.id)
                .unwrap_or_default(),
            name: KINDS_PRACTICE_JOB.to_string(),
            camera: Some(SIM_KINDS_CAMERA.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: "Kinds".to_string(),
                ..JobOutput::default()
            },
            ..VisionJob::default()
        };
        // Taught on a disc with a ring: its colour, mark and all.
        let ring = first
            .items
            .iter()
            .find(|i| i.shape == crate::scene::Shape::Look(crate::scene::Look::Ring))
            .ok_or_else(|| Error::internal("the practice has no ring"))?;
        let reach = ring.shape.reach() / first.mm_per_px + 6.0;
        let [u, v] = first.to_pixel(ring.x, ring.y);
        let sample = TeachBox {
            x: u - reach,
            y: v - reach,
            width: 2.0 * reach,
            height: 2.0 * reach,
            ..Default::default()
        };
        let mut part = teach::propose(&frame, &job, sample)?.part;
        part.name = "Brass disc".to_string();
        job.parts.push(part);
        let mut kinds = PartKinds {
            names: crate::scene::Look::TAUGHT
                .iter()
                .map(|l| l.name().to_string())
                .collect(),
            min_agree: 0.66,
            ..PartKinds::default()
        };
        for layout in [0, 1] {
            let scene = Scene::kinds(layout);
            let frame = scene.render(None);
            for f in detect::find(&frame, &job, None) {
                if f.unclear.is_some() {
                    continue;
                }
                let Some(item) = scene.items.iter().min_by(|a, b| {
                    let d = |i: &crate::scene::SceneItem| {
                        let [x, y] = scene.to_pixel(i.x, i.y);
                        (x - f.u).hypot(y - f.v)
                    };
                    d(a).total_cmp(&d(b))
                }) else {
                    continue;
                };
                let (centre, radius) = kind_circle(&f);
                kinds
                    .samples
                    .push(crate::kinds::example(item.kind, &frame, centre, radius));
            }
        }
        kinds.trained = Some(crate::kinds::train(&kinds, now_ms()).map_err(Error::invalid)?);
        job.parts[0].kinds = Some(kinds);
        let mut calibration = first.calibration();
        calibration.updated_ms = Some(now_ms());
        self.put_calibration(SIM_KINDS_CAMERA, calibration)?;
        // New pictures: a layout the examples were not taken from.
        {
            let mut now = self.kinds_layout.lock();
            if now.0 < 2 {
                *now = (2, Arc::new(Scene::kinds(2)));
            }
        }
        self.put_job(job)
    }

    /// The practice of a wide table: one job for the camera on the arm (calibrated with the
    /// robot at [`PRACTICE_ARM_AT`]: its parts follow the robot wherever it takes the
    /// picture from), one for two cameras side by side (each calibrated, a part both see
    /// listed once). Answers the job of the camera on the arm.
    pub fn practice_wide(&self) -> Result<VisionJob> {
        let arm = self.wide_job(
            ARM_PRACTICE_JOB,
            SIM_ARM_CAMERA,
            [
                PRACTICE_ARM_AT[0] + ARM_MOUNT[0],
                PRACTICE_ARM_AT[1] + ARM_MOUNT[1],
            ],
            0.0,
            "ArmParts",
        )?;
        let mut calibration = self.wide_calibration(SIM_ARM_CAMERA)?;
        calibration.on_arm = Some(PRACTICE_ARM_AT);
        self.put_calibration(SIM_ARM_CAMERA, calibration)?;
        let arm = self.put_job(arm)?;
        let (centre, turn) = LEFT_VIEW;
        let mut wide = self.wide_job(
            WIDE_PRACTICE_JOB,
            SIM_LEFT_CAMERA,
            centre,
            turn,
            "WideParts",
        )?;
        wide.more_cameras = vec![SIM_RIGHT_CAMERA.to_string()];
        for camera in [SIM_LEFT_CAMERA, SIM_RIGHT_CAMERA] {
            let calibration = self.wide_calibration(camera)?;
            self.put_calibration(camera, calibration)?;
        }
        self.put_job(wide)?;
        Ok(arm)
    }

    /// The calibration of a camera over the wide table, its marks round the middle of its
    /// picture (the camera on the arm: with the robot at [`PRACTICE_ARM_AT`]).
    fn wide_calibration(&self, camera: &str) -> Result<Calibration> {
        let (centre, turn) = match camera {
            SIM_LEFT_CAMERA => LEFT_VIEW,
            SIM_RIGHT_CAMERA => RIGHT_VIEW,
            _ => (
                [
                    PRACTICE_ARM_AT[0] + ARM_MOUNT[0],
                    PRACTICE_ARM_AT[1] + ARM_MOUNT[1],
                ],
                0.0,
            ),
        };
        let mut calibration = self.wide.seen_from(centre, turn).calibration_around(centre);
        calibration.updated_ms = Some(now_ms());
        Ok(calibration)
    }

    /// A job over the wide table with its three kinds taught on the picture from `centre`.
    fn wide_job(
        &self,
        name: &str,
        camera: &str,
        centre: [f64; 2],
        turn: f64,
        list: &str,
    ) -> Result<VisionJob> {
        let scene = self.wide.seen_from(centre, turn);
        let frame = scene.render(None);
        let mut job = VisionJob {
            id: self.job(name).map(|j| j.id).unwrap_or_default(),
            name: name.to_string(),
            camera: Some(camera.to_string()),
            image_size: Some([frame.width, frame.height]),
            output: JobOutput {
                list: list.to_string(),
                ..JobOutput::default()
            },
            ..VisionJob::default()
        };
        let mut kinds: Vec<&str> = Vec::new();
        for item in scene.items.iter().filter(|i| scene.shows(i, 8.0)) {
            if kinds.contains(&item.kind) {
                continue;
            }
            kinds.push(item.kind);
            let reach = item.shape.reach() / scene.mm_per_px + 6.0;
            let [u, v] = scene.to_pixel(item.x, item.y);
            let sample = TeachBox {
                x: u - reach,
                y: v - reach,
                width: 2.0 * reach,
                height: 2.0 * reach,
                ..Default::default()
            };
            let mut part = teach::propose(&frame, &job, sample)?.part;
            part.name = item.kind.to_string();
            job.parts.push(part);
        }
        Ok(job)
    }

    /// The bin practice: the practice bin filled again, its boxes found on top of the pile
    /// by the size of their top, the depth camera calibrated on four points of the bin's rim.
    pub fn practice_bin(&self) -> Result<VisionJob> {
        let pile = bin::Pile::practice();
        let mut pick = pile.bin.clone();
        pick.points = pile.touch_points();
        let [l, w, _] = bin::PILE_PART;
        let job = VisionJob {
            id: self.job(BIN_PRACTICE_JOB).map(|j| j.id).unwrap_or_default(),
            name: BIN_PRACTICE_JOB.to_string(),
            camera: Some(SIM_BIN_CAMERA.to_string()),
            image_size: Some([pile.width, pile.height]),
            output: JobOutput {
                list: "Bin".to_string(),
                order: PickOrder::Highest,
                max_parts: None,
                keep_failed: false,
            },
            parts: vec![VisionPart {
                id: 1,
                name: "Box".to_string(),
                color: "#f59e0b".to_string(),
                finder: Finder::Top,
                width: w,
                length: l,
                tolerance: 0.2,
                size_mm: Some([w, l]),
                enabled: true,
                ..VisionPart::default()
            }],
            bin: Some(pick),
            ..VisionJob::default()
        };
        *self.pile.lock() = pile;
        self.put_job(job)
    }

    /// The practice bin as it is now (tests compare what is found with it).
    pub fn practice_pile(&self) -> bin::Pile {
        self.pile.lock().clone()
    }

    /// Take the highest box of the practice bin under robot (x, y), as a tool picks it.
    pub fn practice_bin_take(&self, x: f64, y: f64) -> Option<bin::PileBox> {
        self.pile.lock().take(x, y)
    }
}
