//! Camera inventory, folders and settings.

use super::*;

impl VisionService {
    pub fn state(&self) -> VisionState {
        let inner = self.inner.lock();
        let mut cameras = vec![
            CameraInfo {
                id: SIM_CAMERA.to_string(),
                name: "Practice camera".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_BELT_CAMERA.to_string(),
                name: "Practice belt".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_SHAPES_CAMERA.to_string(),
                name: "Practice shapes".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_CHECKS_CAMERA.to_string(),
                name: "Practice checks".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_CODES_CAMERA.to_string(),
                name: "Practice codes".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_TEXT_CAMERA.to_string(),
                name: "Practice text".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_SHINY_CAMERA.to_string(),
                name: "Practice glossy".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_CLEAR_CAMERA.to_string(),
                name: "Practice clear".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_KINDS_CAMERA.to_string(),
                name: "Practice look-alikes".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_ARM_CAMERA.to_string(),
                name: "Practice on the arm".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_LEFT_CAMERA.to_string(),
                name: "Practice wide, left".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
            CameraInfo {
                id: SIM_RIGHT_CAMERA.to_string(),
                name: "Practice wide, right".to_string(),
                kind: CameraKind::Simulated,
                ..CameraInfo::default()
            },
        ];
        cameras.extend(
            self.virtual_cameras
                .lock()
                .iter()
                .map(|(id, name, _)| CameraInfo {
                    id: id.clone(),
                    name: name.clone(),
                    kind: CameraKind::Simulated,
                    ..CameraInfo::default()
                }),
        );
        #[cfg(feature = "camera")]
        cameras.extend(crate::camera::Cameras::list());
        #[cfg(feature = "industrial")]
        cameras.extend(self.industrial.list());
        // Picture files and cameras that are unplugged stay listed while a job uses them.
        for id in inner.stored.jobs.iter().filter_map(|j| j.camera.as_ref()) {
            if cameras.iter().any(|c| &c.id == id) {
                continue;
            }
            if let Some(dir) = id.strip_prefix("folder:") {
                let place = self.folder_place(dir);
                cameras.push(CameraInfo {
                    id: id.clone(),
                    name: Path::new(dir)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| dir.to_string()),
                    kind: CameraKind::Folder,
                    missing: place.is_err(),
                    folder: place.ok().map(|(place, _)| place),
                    ..CameraInfo::default()
                });
                continue;
            }
            let (name, kind) = match id.strip_prefix("file:") {
                Some(path) => (
                    Path::new(path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.to_string()),
                    CameraKind::File,
                ),
                None if is_industrial(id) => (
                    id.split_once(':')
                        .map_or(id.as_str(), |(_, rest)| rest)
                        .to_string(),
                    CameraKind::Industrial,
                ),
                None => (
                    id.strip_prefix("usb:").unwrap_or(id).to_string(),
                    CameraKind::Usb,
                ),
            };
            cameras.push(CameraInfo {
                id: id.clone(),
                name,
                missing: kind != CameraKind::File,
                kind,
                ..CameraInfo::default()
            });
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
            save(&inner)?;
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
