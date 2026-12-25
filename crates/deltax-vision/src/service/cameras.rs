//! Camera inventory, folders and settings.

use super::*;

impl VisionService {
    pub fn state(&self) -> VisionState {
        // The operating system may take long to list its cameras: nobody waits for that.
        let simulated = |id: &str, name: &str| CameraInfo {
            id: id.to_string(),
            name: name.to_string(),
            kind: CameraKind::Simulated,
            ..CameraInfo::default()
        };
        let mut cameras: Vec<CameraInfo> = PRACTICE_CAMERAS
            .iter()
            .map(|(id, name)| simulated(id, name))
            .collect();
        cameras.extend(
            self.virtual_cameras
                .lock()
                .iter()
                .map(|(id, name, _)| simulated(id, name)),
        );
        #[cfg(feature = "camera")]
        cameras.extend(crate::camera::Cameras::list());
        #[cfg(feature = "industrial")]
        cameras.extend(self.industrial.list());
        let inner = self.inner.lock();
        // Files, and cameras that are not there now, stay listed while a job uses them.
        for id in inner
            .stored
            .jobs
            .iter()
            .flat_map(|j| j.camera.iter().chain(&j.more_cameras))
        {
            if !cameras.iter().any(|c| &c.id == id) {
                cameras.push(self.camera_of_job(id));
            }
        }
        VisionState {
            cameras,
            setups: inner.stored.setups.clone(),
            jobs: inner.stored.jobs.clone(),
            practice_board: self.practice_board_shown(),
            camera_settings: inner.stored.camera_settings.clone(),
            practice_parts: inner.stored.practice_parts.clone(),
            external: self.external_state(&inner.stored.jobs),
        }
    }

    /// A camera a job names that no list has.
    pub(super) fn camera_of_job(&self, id: &str) -> CameraInfo {
        let (kind, rest) = CameraKind::of(id);
        let mut camera = CameraInfo {
            id: id.to_string(),
            name: rest.to_string(),
            kind,
            ..CameraInfo::default()
        };
        if matches!(kind, CameraKind::File | CameraKind::Folder) {
            if let Some(name) = Path::new(rest).file_name() {
                camera.name = name.to_string_lossy().to_string();
            }
        }
        match kind {
            CameraKind::File => camera.missing = !Path::new(rest).is_file(),
            CameraKind::Folder => match self.folder_place(rest) {
                Ok((place, _)) => camera.folder = Some(place),
                Err(_) => camera.missing = true,
            },
            // Only a picture asked for says whether it answers.
            CameraKind::Network => {}
            CameraKind::Usb | CameraKind::Industrial | CameraKind::Simulated => {
                camera.missing = true;
            }
        }
        camera
    }

    /// The picture a folder camera shows now, and its path (`None` when the folder holds
    /// none). An error when the folder cannot be read.
    pub(super) fn folder_place(&self, dir: &str) -> Result<(FolderPlace, Option<PathBuf>)> {
        let pictures = folder_pictures(dir)?;
        let at = self
            .folders
            .lock()
            .get(dir)
            .copied()
            .unwrap_or(0)
            .min(pictures.len().saturating_sub(1));
        let path = pictures.get(at).cloned();
        let place = FolderPlace {
            at,
            count: pictures.len(),
            name: path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
        };
        Ok((place, path))
    }

    /// Move a folder camera (`folder:<path>`) `by` pictures on (back when negative), round
    /// from the last picture to the first. Other cameras: an error.
    pub fn turn_folder(&self, camera: &str, by: i64) -> Result<FolderPlace> {
        let Some(dir) = camera.strip_prefix("folder:") else {
            return Err(Error::invalid(format!(
                "Camera \"{camera}\" is not a folder of pictures."
            )));
        };
        let (place, _) = self.folder_place(dir)?;
        if place.count == 0 {
            return Err(Error::new(
                ErrorCode::NotFound,
                format!("The folder {dir} holds no pictures (png, jpg, jpeg, bmp)."),
            ));
        }
        let count = place.count as i64;
        let at = (place.at as i64 + by).rem_euclid(count) as usize;
        self.folders.lock().insert(dir.to_string(), at);
        Ok(self.folder_place(dir)?.0)
    }

    /// [`VisionService::turn_folder`], answering the state.
    pub fn step_folder(&self, camera: &str, by: i64) -> Result<VisionState> {
        self.turn_folder(camera, by)?;
        Ok(self.state())
    }

    /// Search for industrial cameras now (GigE takes most of a second) and answer the state
    /// with what was found. Call it on a blocking thread.
    pub fn find_cameras(&self) -> VisionState {
        #[cfg(feature = "industrial")]
        self.industrial.find_now();
        self.state()
    }

    /// Also look for industrial cameras on the computer's own loopback address (tests).
    pub fn search_loopback(&self, on: bool) {
        #[cfg(feature = "industrial")]
        self.industrial.search_loopback(on);
        #[cfg(not(feature = "industrial"))]
        let _ = on;
    }

    /// Store the exposure and gain of an industrial camera; they are set on it with its next
    /// picture. Both `None` forgets the entry (the camera keeps what it has).
    pub fn set_camera_settings(&self, settings: CameraSettings) -> Result<VisionState> {
        if settings.camera.trim().is_empty() {
            return Err(Error::invalid("Say which camera the settings are for."));
        }
        if let Some(us) = settings.exposure_us {
            if !(us.is_finite() && us > 0.0) {
                return Err(Error::invalid("The exposure must be more than 0 µs."));
            }
        }
        if let Some(gain) = settings.gain {
            if !gain.is_finite() {
                return Err(Error::invalid("The gain must be a number."));
            }
        }
        if let Some(place) = settings.sim_place {
            if !is_practice_camera(&settings.camera) {
                return Err(Error::invalid(
                    "Only a practice camera hangs in the practice hall: a real camera is where it is.",
                ));
            }
            if !place.is_valid() {
                return Err(Error::invalid(
                    "Where the practice camera hangs must be numbers within 100 m.",
                ));
            }
        }
        if let Some(layout) = &settings.sim_parts {
            self.check_practice_layout(&settings.camera, layout)?;
        }
        if settings.hdr && settings.exposure_us.is_none() && !is_practice_camera(&settings.camera) {
            return Err(Error::invalid(
                "HDR takes three pictures around the exposure set: give the camera an exposure first.",
            ));
        }
        if let Some(speed) = settings.sim_speed {
            if settings.camera != SIM_BELT_CAMERA {
                return Err(Error::invalid(
                    "Only the practice belt has a speed of its own.",
                ));
            }
            if !(5.0..=300.0).contains(&speed) {
                return Err(Error::invalid("The practice belt runs at 5 to 300 mm/s."));
            }
        }
        // A value the camera is known not to take is refused here, saying what it takes,
        // rather than by the camera at its next picture.
        #[cfg(feature = "industrial")]
        {
            let takes = self.industrial.limits(&settings.camera);
            let outside = |value: Option<f64>, range: Option<[f64; 2]>| match (value, range) {
                (Some(v), Some([min, max])) => v < min || v > max,
                _ => false,
            };
            if outside(settings.exposure_us, takes.exposure) {
                let us = settings.exposure_us.unwrap_or_default();
                return Err(crate::industrial::refused(
                    "exposure",
                    us,
                    " µs",
                    takes.exposure,
                    "",
                ));
            }
            if outside(settings.gain, takes.gain) {
                let gain = settings.gain.unwrap_or_default();
                return Err(crate::industrial::refused("gain", gain, "", takes.gain, ""));
            }
        }
        {
            let mut inner = self.inner.lock();
            let list = &mut inner.stored.camera_settings;
            let at = list.iter().position(|s| s.camera == settings.camera);
            let empty = settings.is_empty();
            match (at, empty) {
                (Some(i), true) => {
                    list.remove(i);
                }
                (Some(i), false) => list[i] = settings,
                (None, false) => list.push(settings),
                (None, true) => {}
            }
            self.keep(&inner)?;
        }
        self.lay_out_practice();
        Ok(self.state())
    }

    /// Give a GigE camera outside the computer's network a free address in it, until the
    /// camera is switched off. Call it on a blocking thread.
    pub fn camera_take_address(&self, camera: &str) -> Result<VisionState> {
        #[cfg(feature = "industrial")]
        {
            self.industrial.take_address(camera)?;
            self.bus.emit(CoreEvent::Vision {});
            Ok(self.state())
        }
        #[cfg(not(feature = "industrial"))]
        {
            let _ = camera;
            Err(Error::unsupported(
                "industrial cameras are not part of this build",
            ))
        }
    }

    /// What is set for a camera, if anything is.
    pub fn camera_settings(&self, camera: &str) -> Option<CameraSettings> {
        self.settings_of(camera)
    }

    pub(super) fn settings_of(&self, camera: &str) -> Option<CameraSettings> {
        self.inner
            .lock()
            .stored
            .camera_settings
            .iter()
            .find(|s| s.camera == camera)
            .cloned()
    }
}

/// The pictures a folder camera shows, by file extension.
const FOLDER_PICTURES: [&str; 4] = ["png", "jpg", "jpeg", "bmp"];

/// The pictures of a folder, sorted by name; hidden files are left out.
fn folder_pictures(dir: &str) -> Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(dir).map_err(|e| {
        Error::new(
            ErrorCode::NotFound,
            format!("The folder {dir} cannot be read ({e})."),
        )
    })?;
    let mut found: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.is_file())
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().to_string();
            let picture = path
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| FOLDER_PICTURES.contains(&x.to_ascii_lowercase().as_str()));
            (picture && !name.starts_with('.')).then(|| (name.to_lowercase(), path))
        })
        .collect();
    found.sort();
    Ok(found.into_iter().map(|(_, path)| path).collect())
}
