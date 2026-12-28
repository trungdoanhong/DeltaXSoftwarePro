//! Engine entry points for the vision service and practice cameras.
//! Keep the project's device and permission checks at this boundary.
use super::*;

impl Engine {
    /// Cameras, calibrations and vision jobs of the open project.
    pub fn vision_state(&self) -> VisionState {
        self.vision.state()
    }

    /// The external detectors of the open project's jobs, and those the app runs.
    pub fn vision_detectors(&self) -> ExternalState {
        self.vision.detectors()
    }

    /// The operator allows the command `job` wants to start its detector with, on this
    /// computer; it starts at once. Only the person at this computer: the command is any program,
    /// run with their account's rights.
    pub fn vision_allow_detector(&self, job: &str, origin: CommandOrigin) -> Result<ExternalState> {
        Self::ensure_at_the_computer(&origin, "allow a detector's command")?;
        self.vision.allow_detector(job)
    }

    /// A detector to start from for `job`, written into the project folder, run by the app
    /// (the person at this computer asked for it: allowed at once).
    pub fn vision_create_detector(&self, job: &str, origin: CommandOrigin) -> Result<VisionJob> {
        Self::ensure_at_the_computer(&origin, "create a detector")?;
        self.ensure_none_runs("changing how a vision job finds its parts")?;
        self.vision.create_detector(job)
    }

    /// Save the picture `job`'s detector would get now into the project's
    /// `detectors/samples/`, to try a detector without the app. Returns its path in the
    /// project.
    pub async fn vision_save_detector_sample(
        &self,
        job: &str,
        origin: CommandOrigin,
    ) -> Result<String> {
        Self::ensure_in_app(&origin, "save a detector's picture")?;
        let (vision, job, tool) = (
            self.vision.clone(),
            job.to_string(),
            vision_ext::sim_tool(&self.devices),
        );
        vision_ext::blocking(move || vision.save_detector_sample(&job, tool)).await
    }

    /// The operator starts (`on`) or stops the detector the app runs for `job`.
    pub fn vision_run_detector(
        &self,
        job: &str,
        on: bool,
        origin: CommandOrigin,
    ) -> Result<ExternalState> {
        self.ensure_control_allowed(&origin)?;
        self.vision.run_detector(job, on)
    }

    /// Search for industrial cameras (GigE Vision, USB3 Vision) now; answers the state with
    /// what was found.
    pub async fn vision_find_cameras(&self) -> Result<VisionState> {
        let vision = self.vision.clone();
        vision_ext::blocking(move || Ok(vision.find_cameras())).await
    }

    /// Store the exposure and gain of an industrial camera (set on it with its next picture).
    pub fn vision_set_camera_settings(
        &self,
        settings: CameraSettings,
        origin: CommandOrigin,
    ) -> Result<VisionState> {
        self.ensure_control_allowed(&origin)?;
        // What the practice hall holds and how it moves belongs to the run in progress: the
        // parts a program is following would jump.
        if self.devices.cell_state().mode == CellMode::AutoRunning {
            let now = self.vision.camera_settings(&settings.camera);
            let hall = |s: &CameraSettings| (s.sim_place, s.sim_parts.clone(), s.sim_speed);
            if hall(&settings) != hall(&now.unwrap_or_default()) {
                return Err(Error::new(
                    ErrorCode::Busy,
                    "A program is running: stop it before changing the practice table or belt.",
                ));
            }
        }
        self.vision.set_camera_settings(settings)
    }

    /// Move a folder camera `by` pictures on (back when negative).
    pub fn vision_step_folder(
        &self,
        camera: &str,
        by: i64,
        origin: CommandOrigin,
    ) -> Result<VisionState> {
        self.ensure_control_allowed(&origin)?;
        self.vision.step_folder(camera, by)
    }

    /// Give a GigE camera outside the computer's network a free address in it, until the
    /// camera is switched off.
    pub async fn vision_camera_take_address(
        &self,
        camera: &str,
        origin: CommandOrigin,
    ) -> Result<VisionState> {
        self.ensure_control_allowed(&origin)?;
        let (vision, camera) = (self.vision.clone(), camera.to_string());
        vision_ext::blocking(move || vision.camera_take_address(&camera)).await
    }

    /// The name of a program that runs now, if one does.
    fn running_program(&self) -> Option<String> {
        let id = self.devices.cell_state().running.into_iter().next()?;
        let programs = self.project.programs();
        let name = programs.into_iter().find(|p| p.id == id).map(|p| p.name);
        Some(name.filter(|n| !n.is_empty()).unwrap_or(id))
    }

    /// Refuses `what` while a program runs: where a part is picked must not move under a
    /// robot on its way there. Which job a program uses cannot be told from outside, so any
    /// program counts.
    fn ensure_none_runs(&self, what: &str) -> Result<()> {
        match self.running_program() {
            None => Ok(()),
            Some(program) => Err(Error::new(
                ErrorCode::CellAuto,
                format!("Stop “{program}” before {what}."),
            )),
        }
    }

    /// The output of every running program says that a job was tuned.
    fn tell_running(&self, job: &VisionJob) {
        for program in self.devices.cell_state().running {
            self.bus.emit(CoreEvent::WorkerOutput {
                output: WorkerOutput {
                    program,
                    ts: now_ms(),
                    level: OutputLevel::Info,
                    line: None,
                    text: format!(
                        "Vision job “{}” was changed while this program runs: its next picture uses it.",
                        job.name
                    ),
                },
            });
        }
    }

    /// Create a vision job (empty `id`) or replace one. While a program runs, a job that is
    /// there can only be tuned ([`VisionJob::only_tuned`]).
    pub fn vision_save_job(&self, job: VisionJob, origin: CommandOrigin) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        let now = self.vision.jobs().into_iter().find(|j| j.id == job.id);
        if let (Some(now), Some(program)) = (&now, self.running_program()) {
            // An old copy is told so by the service.
            if now.revision == job.revision && !now.only_tuned(&job) {
                return Err(Error::new(
                    ErrorCode::CellAuto,
                    format!(
                        "Stop “{program}” first: while a program runs, only how the parts of “{}” are found and checked can be tuned; its camera, belt, names, outlines, kinds and pick points stay.",
                        now.name
                    ),
                ));
            }
        }
        let saved = self.vision.save_job(job)?;
        // Where a belt is drawn changes nothing for the program: its output says nothing of it.
        let only_drawn = |now: &VisionJob| {
            let mut same = now.clone();
            same.revision = saved.revision;
            if let (Some(a), Some(b)) = (&mut same.belt, &saved.belt) {
                a.drawn = b.drawn;
            }
            same == saved
        };
        if now.is_some_and(|now| now.revision != saved.revision && !only_drawn(&now)) {
            self.tell_running(&saved);
        }
        Ok(saved)
    }

    pub fn vision_delete_job(&self, id: &str, origin: CommandOrigin) -> Result<()> {
        self.ensure_control_allowed(&origin)?;
        let uses = |product: &OperatorProduct| product.jobs.iter().any(|j| j.job == id);
        if let Some(product) = self.operator.product_that(uses) {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!(
                    "“{product}” uses this Vision job. Choose another job for that product first."
                ),
            ));
        }
        self.ensure_none_runs("deleting a vision job")?;
        self.vision.delete_job(id)
    }

    /// Store the camera → robot calibration of a camera; the answer carries the fit and the
    /// error of every point.
    pub fn vision_set_calibration(
        &self,
        camera: &str,
        calibration: Calibration,
        origin: CommandOrigin,
    ) -> Result<Calibration> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("changing a camera's calibration")?;
        self.vision.set_calibration(camera, calibration)
    }

    /// Take a picture for a job and look for its parts.
    pub async fn vision_frame(&self, job: &str, options: FrameOptions) -> Result<VisionFrame> {
        let (vision, name, tool) = (
            self.vision.clone(),
            job.to_string(),
            vision_ext::sim_tool(&self.devices),
        );
        // The belt is made ready first: an encoder turned on now has not reported yet.
        let ride = self.scripts.ready_belt(job).await;
        let (mut frame, at) =
            vision_ext::blocking(move || vision.frame_stamped(&name, options, tool)).await?;
        frame.belt = ride.and_then(|ride| self.scripts.pictured_run(&ride, at));
        Ok(frame)
    }

    /// How far the belt of vision job `job` has run now (belt mm): what the robot's touch of
    /// a calibration mark on the belt keeps. `None` without a belt, or when it is not known.
    pub async fn vision_belt_position(&self, job: &str) -> Result<Option<f64>> {
        self.vision.job(job)?;
        let ride = self.scripts.ready_belt(job).await;
        Ok(ride.and_then(|ride| self.scripts.run_at(&ride, tokio::time::Instant::now())))
    }

    /// What every belt and list of the tracking carries now, in `robot`'s coordinates (the
    /// tables' own without one), for drawing the cell. Reads only.
    pub fn tracked_objects(&self, robot: Option<&str>) -> Vec<TrackedList> {
        self.scripts.tracked(robot)
    }

    /// The cell laid out in `robot`'s coordinates (the project's first robot's without one):
    /// where the other robots stand, what each calibrated camera sees, every belt. The one
    /// place the views take the cell's shape from. Reads only.
    pub fn cell_layout(&self, robot: Option<&str>) -> CellLayout {
        let profiles = self.list_profiles();
        let robots: Vec<cell_layout::LayoutRobot> = self
            .devices
            .configs()
            .into_iter()
            .filter(|c| c.kind == DeviceKind::Robot)
            .map(|c| cell_layout::LayoutRobot {
                id: c.id.clone(),
                reach: reach_radius(&profiles, &c).unwrap_or(cell_layout::USUAL_REACH),
            })
            .collect();
        let state = self.vision.state();
        let vars = self.scripts.vars.clone();
        cell_layout::layout(&robots, robot, &state.setups, &state.jobs, &|name| {
            vars.get(name)
        })
    }

    /// How far robot `id` reaches around its base, mm: the smaller of its model's and its
    /// own setting. `None` when neither says.
    pub(crate) fn robot_reach(&self, id: &str) -> Option<f64> {
        let config = self
            .devices
            .configs()
            .into_iter()
            .find(|c| c.id.eq_ignore_ascii_case(id) && c.kind == DeviceKind::Robot)?;
        reach_radius(&self.list_profiles(), &config)
    }

    /// What the sample inside the box would be as a part of the job. Saves nothing.
    pub async fn vision_teach(&self, job: &str, sample: TeachBox) -> Result<TeachProposal> {
        let (vision, job, tool) = (
            self.vision.clone(),
            job.to_string(),
            vision_ext::sim_tool(&self.devices),
        );
        vision_ext::blocking(move || vision.teach(&job, sample, tool)).await
    }

    /// Learn good parts into a check learned from good parts, on the picture last shown: the
    /// part found nearest `at` (frame pixels), or every part found whole. Saves the job.
    pub async fn vision_learn_check(
        &self,
        job: &str,
        part: u32,
        check: u32,
        at: Option<[f64; 2]>,
        origin: CommandOrigin,
    ) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        let (vision, job) = (self.vision.clone(), job.to_string());
        let learned =
            vision_ext::blocking(move || vision.learn_check(&job, part, check, at)).await?;
        self.tell_running(&learned);
        Ok(learned)
    }

    /// Name the part found nearest `at` (frame pixels of the picture last shown) as an
    /// example of `kind`. The kinds are then to be trained again. Saves the job.
    pub async fn vision_add_kind_example(
        &self,
        job: &str,
        part: u32,
        kind: &str,
        at: [f64; 2],
        origin: CommandOrigin,
    ) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("changing the kinds of a part")?;
        let (vision, job, kind) = (self.vision.clone(), job.to_string(), kind.to_string());
        vision_ext::blocking(move || vision.add_kind_example(&job, part, &kind, at)).await
    }

    /// Train the kinds of `part` on their examples; the job then sorts its parts into them.
    pub async fn vision_train_kinds(
        &self,
        job: &str,
        part: u32,
        origin: CommandOrigin,
    ) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("changing the kinds of a part")?;
        let (vision, job) = (self.vision.clone(), job.to_string());
        vision_ext::blocking(move || vision.train_kinds(&job, part)).await
    }

    /// What a program's `detect` gets: the parts that may be picked, in pick order, in robot
    /// coordinates.
    pub async fn vision_detect(&self, job: &str) -> Result<Detection> {
        let (vision, job, tool) = (
            self.vision.clone(),
            job.to_string(),
            vision_ext::sim_tool(&self.devices),
        );
        vision_ext::blocking(move || vision.detect(&job, tool)).await
    }

    /// Measure the belt velocity under a job's camera (robot mm/s) by following its parts
    /// over pictures for `seconds`. Saves nothing.
    pub async fn vision_measure_belt(&self, job: &str, seconds: f64) -> Result<BeltMeasurement> {
        let (vision, job, tool) = (
            self.vision.clone(),
            job.to_string(),
            vision_ext::sim_tool(&self.devices),
        );
        vision_ext::blocking(move || vision.measure_belt(&job, seconds, tool)).await
    }

    /// Find a printed chessboard in a picture of `camera`: the camera → table mapping and its
    /// lens. Saves nothing; the calibration carries it once stored.
    pub async fn vision_find_board(
        &self,
        camera: &str,
        spec: BoardSpec,
    ) -> Result<BoardCalibration> {
        let (vision, camera, tool) = (
            self.vision.clone(),
            camera.to_string(),
            vision_ext::sim_tool(&self.devices),
        );
        vision_ext::blocking(move || vision.find_board(&camera, spec, tool)).await
    }

    /// Show a chessboard on the practice cameras instead of parts.
    pub fn vision_practice_board(&self, on: bool, origin: CommandOrigin) -> Result<VisionState> {
        self.ensure_control_allowed(&origin)?;
        self.vision.show_practice_board(on);
        Ok(self.vision.state())
    }

    /// Add a practice part made from a 3D file: a GLB, given in base64 (stage 33). The
    /// window turns other formats into a GLB first.
    pub fn vision_add_practice_part(
        &self,
        name: &str,
        glb_base64: &str,
        origin: CommandOrigin,
    ) -> Result<VisionState> {
        self.ensure_control_allowed(&origin)?;
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(glb_base64.trim())
            .map_err(|_| Error::invalid("The part's file did not arrive whole: try again."))?;
        self.vision.add_practice_part(name, &bytes)
    }

    /// Remove a practice part, from the project and from the practice table and belt.
    pub fn vision_remove_practice_part(
        &self,
        id: &str,
        origin: CommandOrigin,
    ) -> Result<VisionState> {
        self.ensure_control_allowed(&origin)?;
        self.vision.remove_practice_part(id)
    }

    /// The GLB file of a practice part, in base64 (for the 3D view).
    pub fn vision_practice_part_file(&self, id: &str) -> Result<String> {
        use base64::Engine as _;
        let bytes = self.vision.practice_part_file(id)?;
        Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    /// A practice part as the practice cameras see it from above: a PNG data address.
    pub fn vision_practice_part_top(&self, id: &str) -> Result<String> {
        use base64::Engine as _;
        let png = self.vision.practice_part_top(id)?;
        Ok(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        ))
    }

    /// Lay the look-alike practice discs out anew: a new picture to try the kinds on.
    pub fn vision_practice_layout(&self, origin: CommandOrigin) -> Result<u64> {
        self.ensure_control_allowed(&origin)?;
        Ok(self.vision.next_practice_layout())
    }

    /// Make the ready-made job sorting look-alike brass discs into five kinds, trained.
    pub fn vision_practice_kinds(&self, origin: CommandOrigin) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("making a practice job")?;
        self.vision.practice_kinds()
    }

    /// Where the parts on the practice belt are at `at` (tests compare picks with it).
    pub fn practice_belt_parts(
        &self,
        at: tokio::time::Instant,
    ) -> Vec<deltax_vision::belt::BeltPart> {
        self.vision.belt_parts(at)
    }

    /// Add a camera drawn by a virtual cell: it shows in Vision like any camera, and its
    /// pictures are stamped with the moment they show.
    pub fn add_virtual_camera(&self, id: &str, name: &str, source: deltax_vision::CameraSource) {
        self.vision.add_virtual_camera(id, name, source);
    }

    /// Make the ready-made job on the practice camera (parts taught, camera calibrated);
    /// with `belt`, on the practice belt.
    pub fn vision_practice(&self, belt: bool, origin: CommandOrigin) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("making a practice job")?;
        self.vision.practice(belt)
    }

    /// Make the ready-made job on the checking practice camera: a good plate taught with
    /// four checks, the camera calibrated.
    pub fn vision_practice_checks(&self, origin: CommandOrigin) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("making a practice job")?;
        self.vision.practice_checks()
    }

    pub fn vision_practice_codes(&self, origin: CommandOrigin) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("making a practice job")?;
        self.vision.practice_codes()
    }

    /// Make the ready-made job on the text practice camera: the lot number and the date of
    /// each label read, the characters taught from three labels, the camera calibrated.
    pub fn vision_practice_text(&self, origin: CommandOrigin) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("making a practice job")?;
        self.vision.practice_text()
    }

    /// Make the ready-made job on the practice bin (filled again, its depth camera
    /// calibrated): boxes found on top of the pile, highest first.
    pub fn vision_practice_bin(&self, origin: CommandOrigin) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("making a practice job")?;
        self.vision.practice_bin()
    }

    /// The practice bin as it is now: its boxes, where they lie.
    pub fn practice_pile(&self) -> deltax_vision::bin::Pile {
        self.vision.practice_pile()
    }

    /// Take the highest box of the practice bin under robot (x, y), as a tool picks it.
    pub fn practice_bin_take(&self, x: f64, y: f64) -> Option<deltax_vision::bin::PileBox> {
        self.vision.practice_bin_take(x, y)
    }

    /// Where the depth camera of `job` sees `pixel` of its last picture, camera mm: a point
    /// to touch with the tool to calibrate it.
    pub fn vision_depth_point(&self, job: &str, pixel: [f64; 2]) -> Result<[f64; 3]> {
        self.vision.depth_point(job, pixel)
    }

    /// Make the ready-made jobs on the glossy and clear practice cameras (glare left out,
    /// backlight); gives back the glossy one.
    pub fn vision_practice_shiny(&self, origin: CommandOrigin) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("making a practice job")?;
        self.vision.practice_shiny()
    }

    /// Make the ready-made jobs over the wide practice table: the camera on the arm, and
    /// two cameras side by side; gives back the one on the arm.
    pub fn vision_practice_wide(&self, origin: CommandOrigin) -> Result<VisionJob> {
        self.ensure_control_allowed(&origin)?;
        self.ensure_none_runs("making a practice job")?;
        self.vision.practice_wide()
    }
}
