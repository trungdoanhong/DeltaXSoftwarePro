//! The project's practice parts made from 3D files (stage 33): uploaded, kept in
//! `objects/<id>.glb`, read when the project opens, and laid on the practice table or belt
//! as each practice camera's `simParts` says.

use super::*;
use crate::belt::{Recipe, RecipePart};
use crate::model;
use crate::scene::{SceneItem, Shape};
use deltax_contract::{PracticeLayout, PracticePart};

/// The project's folder of practice parts.
const OBJECTS_DIR: &str = "objects";
/// Room kept between two parts laid on the table, mm.
const TABLE_GAP: f64 = 6.0;
/// Room kept between two parts on the belt, mm.
const BELT_GAP: f64 = 5.0;

/// A part's id from its name: lower case letters, digits and dashes, unique among `taken`.
fn id_from(name: &str, taken: &[PracticePart]) -> String {
    let mut base: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while base.contains("--") {
        base = base.replace("--", "-");
    }
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "part" } else { base };
    let base: String = base.chars().take(40).collect();
    let mut id = base.clone();
    let mut n = 2;
    while taken.iter().any(|p| p.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// The parts of a layout in the order they come, each as often as its share says, spread
/// out (shares 2 and 1 give A, B, A).
fn in_turn(layout: &PracticeLayout) -> Vec<&str> {
    let most = layout.parts.iter().map(|p| p.share).max().unwrap_or(0);
    let mut out = Vec::new();
    for round in 0..most {
        for p in &layout.parts {
            if p.share > round {
                out.push(p.part.as_str());
            }
        }
    }
    out
}

// A colon cannot occur in an imported part id. Keep the same camera layout
// and spacing validation as uploaded models, including when reopening a project.
fn pouch(id: &str) -> Option<(f64, f64)> {
    match id {
        "pouch:32" => Some((32., 16.)),
        "pouch:40" => Some((40., 20.)),
        "pouch:48" => Some((48., 24.)),
        _ => None,
    }
}

impl VisionService {
    fn objects_dir(&self) -> Result<PathBuf> {
        let inner = self.inner.lock();
        let dir = inner.dir.as_ref().ok_or_else(|| {
            Error::invalid("Open a project first: its practice parts are kept in it.")
        })?;
        Ok(dir.join(OBJECTS_DIR))
    }

    /// Add a practice part from a GLB file. The part is read first: a file that cannot be
    /// drawn is refused, saying why.
    pub fn add_practice_part(&self, name: &str, glb: &[u8]) -> Result<VisionState> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::invalid("Give the part a name."));
        }
        if name.chars().count() > 60 {
            return Err(Error::invalid(
                "A part's name may be at most 60 characters.",
            ));
        }
        let (number, read) = model::load(glb).map_err(Error::invalid)?;
        let dir = self.objects_dir()?;
        std::fs::create_dir_all(&dir)?;
        {
            let mut inner = self.inner.lock();
            if inner
                .stored
                .practice_parts
                .iter()
                .any(|p| p.name.eq_ignore_ascii_case(name))
            {
                return Err(Error::invalid(format!(
                    "The project already has a practice part named \"{name}\"."
                )));
            }
            let id = id_from(name, &inner.stored.practice_parts);
            let tmp = dir.join(format!("{id}.glb.tmp"));
            std::fs::write(&tmp, glb)?;
            std::fs::rename(&tmp, dir.join(format!("{id}.glb")))?;
            inner.stored.practice_parts.push(PracticePart {
                id: id.clone(),
                name: name.to_string(),
                size: read.size,
                triangles: read.triangles as u32,
                textured: read.textured,
                problem: None,
            });
            save(&inner)?;
            self.part_models.lock().insert(id, number);
        }
        Ok(self.state())
    }

    /// Remove a practice part: its file, and its place on the practice table and belt.
    pub fn remove_practice_part(&self, id: &str) -> Result<VisionState> {
        {
            let mut inner = self.inner.lock();
            let at = inner
                .stored
                .practice_parts
                .iter()
                .position(|p| p.id == id)
                .ok_or_else(|| {
                    Error::new(
                        ErrorCode::NotFound,
                        format!("There is no practice part \"{id}\"."),
                    )
                })?;
            inner.stored.practice_parts.remove(at);
            for settings in &mut inner.stored.camera_settings {
                if let Some(layout) = &mut settings.sim_parts {
                    layout.parts.retain(|p| p.part != id);
                    if layout.parts.is_empty() {
                        settings.sim_parts = None;
                    }
                }
            }
            inner.stored.camera_settings.retain(|s| {
                s.exposure_us.is_some()
                    || s.gain.is_some()
                    || s.hdr
                    || s.sim_place.is_some()
                    || s.sim_parts.is_some()
            });
            save(&inner)?;
            if let Some(dir) = &inner.dir {
                let _ = std::fs::remove_file(dir.join(OBJECTS_DIR).join(format!("{id}.glb")));
            }
        }
        self.part_models.lock().remove(id);
        self.lay_out_practice();
        Ok(self.state())
    }

    /// The GLB file of a practice part (for the 3D view and the preview).
    pub fn practice_part_file(&self, id: &str) -> Result<Vec<u8>> {
        self.part_entry(id)?;
        let path = self.objects_dir()?.join(format!("{id}.glb"));
        std::fs::read(&path).map_err(|e| {
            Error::new(
                ErrorCode::NotFound,
                format!("The file of practice part \"{id}\" cannot be read ({e})."),
            )
        })
    }

    /// A practice part as the practice cameras see it from above, as a PNG.
    pub fn practice_part_top(&self, id: &str) -> Result<Vec<u8>> {
        self.part_entry(id)?;
        let number = self.part_models.lock().get(id).copied().ok_or_else(|| {
            Error::new(
                ErrorCode::NotFound,
                format!("Practice part \"{id}\" could not be read when the project opened."),
            )
        })?;
        let model =
            model::get(number).ok_or_else(|| Error::internal("a practice part was forgotten"))?;
        Ok(model.top_png())
    }

    fn part_entry(&self, id: &str) -> Result<PracticePart> {
        self.inner
            .lock()
            .stored
            .practice_parts
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::NotFound,
                    format!("There is no practice part \"{id}\"."),
                )
            })
    }

    /// Read the open project's practice parts from their files: a part whose file is missing
    /// or damaged says so and is left off the practice grounds.
    pub(super) fn load_practice_parts(&self) {
        let (dir, parts) = {
            let inner = self.inner.lock();
            (inner.dir.clone(), inner.stored.practice_parts.clone())
        };
        let mut numbers = HashMap::new();
        let mut problems = HashMap::new();
        for part in &parts {
            let read = dir
                .as_ref()
                .ok_or_else(|| "no project folder".to_string())
                .and_then(|d| {
                    std::fs::read(d.join(OBJECTS_DIR).join(format!("{}.glb", part.id))).map_err(
                        |e| format!("Its file objects/{}.glb cannot be read ({e}).", part.id),
                    )
                })
                .and_then(|bytes| model::load(&bytes));
            match read {
                Ok((n, _)) => {
                    numbers.insert(part.id.clone(), n);
                }
                Err(e) => {
                    tracing::warn!(part = %part.id, error = %e, "practice part not read");
                    problems.insert(part.id.clone(), e);
                }
            }
        }
        *self.part_models.lock() = numbers;
        let mut inner = self.inner.lock();
        for part in &mut inner.stored.practice_parts {
            part.problem = problems.remove(&part.id);
        }
    }

    /// A practice part as a scene item at the origin: `None` when it is not read.
    fn part_item(&self, id: &str) -> Option<SceneItem> {
        if let Some((length, width)) = pouch(id) {
            return Some(SceneItem {
                kind: crate::scene::POUCH,
                shape: Shape::Bar(length, width),
                x: 0.,
                y: 0.,
                angle: 0.,
                color: crate::scene::BLUE,
                touching: false,
            });
        }
        let number = *self.part_models.lock().get(id)?;
        let model = model::get(number)?;
        let name = self
            .inner
            .lock()
            .stored
            .practice_parts
            .iter()
            .find(|p| p.id == id)
            .map(|p| model::kept_name(&p.name))?;
        Some(SceneItem {
            kind: name,
            shape: Shape::Model(number),
            x: 0.0,
            y: 0.0,
            angle: 0.0,
            color: model.average,
            touching: false,
        })
    }

    /// Refuse a practice layout that cannot be laid out, saying why.
    pub(super) fn check_practice_layout(
        &self,
        camera: &str,
        layout: &PracticeLayout,
    ) -> Result<()> {
        if camera != SIM_CAMERA && camera != SIM_BELT_CAMERA {
            return Err(Error::invalid(
                "Only the practice camera's table and the practice belt carry the project's parts.",
            ));
        }
        if layout.parts.is_empty() {
            return Err(Error::invalid("Choose at least one practice part."));
        }
        let known = self.inner.lock().stored.practice_parts.clone();
        let mut longest: f64 = 0.0;
        for share in &layout.parts {
            if let Some((length, width)) = pouch(&share.part) {
                if camera != SIM_BELT_CAMERA || !PracticeLayout::SHARE.contains(&share.share) {
                    return Err(Error::invalid(
                        "Choose 1 to 20 pouches on the practice belt.",
                    ));
                }
                longest = longest.max(length.hypot(width));
                continue;
            }
            let part = known.iter().find(|p| p.id == share.part).ok_or_else(|| {
                Error::invalid(format!("There is no practice part \"{}\".", share.part))
            })?;
            if !PracticeLayout::SHARE.contains(&share.share) {
                return Err(Error::invalid("Each part comes 1 to 20 times in a round."));
            }
            let along = if layout.turned {
                part.size[0].hypot(part.size[1])
            } else {
                part.size[0]
            };
            longest = longest.max(along);
        }
        if camera == SIM_BELT_CAMERA {
            if !(layout.spacing_mm.is_finite()
                && PracticeLayout::SPACING_MM.contains(&layout.spacing_mm))
            {
                return Err(Error::invalid(
                    "The belt run from one part to the next must be 10 to 2000 mm.",
                ));
            }
            let need = (longest + BELT_GAP).ceil();
            if layout.spacing_mm < need {
                return Err(Error::invalid(format!(
                    "Parts this long would lie on one another: leave at least {need:.0} mm of belt from one part to the next."
                )));
            }
        } else if !PracticeLayout::COUNT.contains(&layout.count) {
            return Err(Error::invalid("Lay 1 to 40 parts on the table."));
        }
        Ok(())
    }

    /// Lay the practice table and belt out as the project's settings say: the parts built
    /// into the app, or the project's own. The practice world starts again where what it
    /// carries changed.
    pub(super) fn lay_out_practice(&self) {
        let (table, belt) = {
            let inner = self.inner.lock();
            let layout = |camera: &str| {
                inner
                    .stored
                    .camera_settings
                    .iter()
                    .find(|s| s.camera == camera)
                    .and_then(|s| s.sim_parts.clone())
            };
            (layout(SIM_CAMERA), layout(SIM_BELT_CAMERA))
        };
        let table_items = table.and_then(|layout| self.table_layout(&layout));
        let recipe = belt
            .and_then(|layout| self.belt_recipe(&layout))
            .unwrap_or_default();
        let table_changed = {
            let mut now = self.table_parts.lock();
            let changed = *now != table_items;
            *now = table_items;
            changed
        };
        let mut world = self.world.lock();
        if *world.recipe() != recipe {
            world.set_recipe(Arc::new(recipe));
        } else if table_changed {
            world.reset();
        }
    }

    fn belt_recipe(&self, layout: &PracticeLayout) -> Option<Recipe> {
        let parts: Vec<RecipePart> = in_turn(layout)
            .into_iter()
            .filter_map(|id| self.part_item(id))
            .map(|item| RecipePart {
                kind: item.kind,
                shape: item.shape,
                color: item.color,
                y: None,
                angle: (!layout.turned).then_some(0.0),
            })
            .collect();
        (!parts.is_empty()).then_some(Recipe {
            parts,
            spacing: layout.spacing_mm,
        })
    }

    /// The project's parts on the practice table: on a grid over what the camera sees, each
    /// a little off its spot and turned when asked, as many as fit up to `count`.
    fn table_layout(&self, layout: &PracticeLayout) -> Option<Vec<SceneItem>> {
        let kinds: Vec<SceneItem> = in_turn(layout)
            .into_iter()
            .filter_map(|id| self.part_item(id))
            .collect();
        if kinds.is_empty() {
            return None;
        }
        let reach = kinds
            .iter()
            .map(|k| k.shape.reach())
            .fold(0.0_f64, f64::max);
        let cell = 2.0 * reach + TABLE_GAP;
        // What the camera sees, less a margin.
        let (w, h) = (
            self.scene.width as f64 * self.scene.mm_per_px - 16.0,
            self.scene.height as f64 * self.scene.mm_per_px - 16.0,
        );
        let cols = ((w / cell).floor() as usize).max(1);
        let rows = ((h / cell).floor() as usize).max(1);
        let mut spots: Vec<(usize, usize)> = (0..rows)
            .flat_map(|r| (0..cols).map(move |c| (r, c)))
            .collect();
        // Spots taken in a mixed order that is the same every time.
        let mix = |i: usize| ((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 17) as usize;
        spots.sort_by_key(|&(r, c)| mix(r * 131 + c));
        let jitter = |i: usize, salt: u64| {
            let n = (i as u64)
                .wrapping_mul(0xD6E8_FEB8_6659_FD93)
                .wrapping_add(salt.wrapping_mul(0x9E37_79B9));
            ((n >> 11) % 1000) as f64 / 1000.0 - 0.5
        };
        let origin = [
            self.scene.centre[0] - cols as f64 * cell / 2.0 + cell / 2.0,
            self.scene.centre[1] - rows as f64 * cell / 2.0 + cell / 2.0,
        ];
        let items = spots
            .into_iter()
            .take(layout.count as usize)
            .enumerate()
            .map(|(i, (r, c))| {
                let kind = kinds[i % kinds.len()];
                let room = (cell - 2.0 * kind.shape.reach() - TABLE_GAP).max(0.0);
                SceneItem {
                    x: origin[0] + c as f64 * cell + jitter(i, 1) * room,
                    y: origin[1] + r as f64 * cell + jitter(i, 2) * room,
                    angle: if layout.turned {
                        jitter(i, 3) * 360.0
                    } else {
                        0.0
                    },
                    ..kind
                }
            })
            .collect();
        Some(items)
    }

    /// The parts of the practice table as laid out: the project's own, or those built in.
    pub(super) fn table_items(&self) -> Vec<SceneItem> {
        self.table_parts
            .lock()
            .clone()
            .unwrap_or_else(|| self.scene.items.clone())
    }

    /// What the practice belt carries now.
    pub(super) fn belt_recipe_now(&self) -> Arc<Recipe> {
        self.world.lock().recipe_arc()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{box_glb, two_colour_png};
    use deltax_contract::PracticeShare;

    fn service_in(dir: &Path) -> VisionService {
        let vision = VisionService::new();
        vision.open(dir);
        vision
    }

    #[test]
    fn a_part_uploaded_is_kept_in_the_project_and_read_again_when_it_opens() {
        let dir = tempfile::tempdir().unwrap();
        let vision = service_in(dir.path());
        let png = two_colour_png();
        let glb = box_glb(0.04, 0.02, 0.008, [0.5, 0.5, 0.5, 1.0], Some(&png));
        let state = vision.add_practice_part("Lid 40", &glb).unwrap();
        assert_eq!(state.practice_parts.len(), 1);
        let part = &state.practice_parts[0];
        assert_eq!(part.id, "lid-40");
        assert!(part.textured && (part.size[0] - 40.0).abs() < 1e-3);
        assert!(dir.path().join("objects/lid-40.glb").exists());
        // The same name twice is refused; a file that is not a part is refused, saying why.
        assert!(vision.add_practice_part("lid 40", &glb).is_err());
        let err = vision.add_practice_part("Junk", b"junk").unwrap_err();
        assert!(err.message.contains("not a GLB"), "{}", err.message);
        // Read again by another service on the same project.
        let again = service_in(dir.path());
        let parts = again.state().practice_parts;
        assert_eq!(parts.len(), 1);
        assert!(parts[0].problem.is_none());
        assert_eq!(again.practice_part_file("lid-40").unwrap(), glb);
        assert!(!again.practice_part_top("lid-40").unwrap().is_empty());
        // A part whose file went missing says so.
        std::fs::remove_file(dir.path().join("objects/lid-40.glb")).unwrap();
        let missing = service_in(dir.path());
        assert!(missing.state().practice_parts[0].problem.is_some());
    }

    #[test]
    fn the_belt_and_the_table_carry_the_projects_parts_and_a_removed_part_leaves_them() {
        let dir = tempfile::tempdir().unwrap();
        let vision = service_in(dir.path());
        vision
            .add_practice_part(
                "Green block",
                &box_glb(0.03, 0.02, 0.01, [0.1, 0.7, 0.1, 1.0], None),
            )
            .unwrap();
        let layout = PracticeLayout {
            parts: vec![PracticeShare {
                part: "green-block".into(),
                share: 1,
            }],
            spacing_mm: 90.0,
            turned: true,
            count: 6,
        };
        // Too close on the belt for parts this long.
        let close = CameraSettings {
            camera: SIM_BELT_CAMERA.into(),
            sim_parts: Some(PracticeLayout {
                spacing_mm: 20.0,
                ..layout.clone()
            }),
            ..CameraSettings::default()
        };
        assert!(vision.set_camera_settings(close).is_err());
        for camera in [SIM_BELT_CAMERA, SIM_CAMERA] {
            vision
                .set_camera_settings(CameraSettings {
                    camera: camera.into(),
                    sim_parts: Some(layout.clone()),
                    ..CameraSettings::default()
                })
                .unwrap();
        }
        let now = tokio::time::Instant::now();
        let on_belt = vision.belt_parts(now + std::time::Duration::from_secs(20));
        assert!(!on_belt.is_empty());
        assert!(on_belt.iter().all(|p| p.item.kind == "Green block"));
        let table = vision.table_items();
        assert_eq!(table.len(), 6);
        assert!(table.iter().all(|p| matches!(p.shape, Shape::Model(_))));
        // The practice camera draws them in green.
        let frame = vision.scene.render_items(&table, None);
        let [u, v] = vision.scene.to_pixel(table[0].x, table[0].y);
        let [r, g, b] = frame.pixel(u.round() as u32, v.round() as u32);
        assert!(g > r + 40 && g > b + 40, "{r} {g} {b}");
        // Removed: the built-in parts again.
        vision.remove_practice_part("green-block").unwrap();
        assert!(vision
            .state()
            .camera_settings
            .iter()
            .all(|s| s.sim_parts.is_none()));
        assert_eq!(vision.table_items(), vision.scene.items);
        assert!(!dir.path().join("objects/green-block.glb").exists());
    }

    #[test]
    fn a_simulated_tool_takes_a_tall_part_at_its_top_and_misses_beside_its_outline() {
        let dir = tempfile::tempdir().unwrap();
        let vision = service_in(dir.path());
        // 40 × 20 mm, 20 mm high: a tool 18 mm above the table is on its top.
        vision
            .add_practice_part(
                "Tall block",
                &box_glb(0.04, 0.02, 0.02, [0.8, 0.5, 0.1, 1.0], None),
            )
            .unwrap();
        vision
            .set_camera_settings(CameraSettings {
                camera: SIM_CAMERA.into(),
                sim_parts: Some(PracticeLayout {
                    parts: vec![PracticeShare {
                        part: "tall-block".into(),
                        share: 1,
                    }],
                    spacing_mm: 75.0,
                    turned: false,
                    count: 3,
                }),
                ..CameraSettings::default()
            })
            .unwrap();
        vision.practice(false).unwrap();
        let table = vision.table_items();
        let (a, b) = (table[0], table[1]);
        use crate::world::WorldEventKind::{Missed, Taken};
        // Beside its outline (along its 20 mm width, 14 mm out): nothing.
        let beside = vision.practice_grab("r1", [a.x, a.y + 14.0, 18.0], Some(0.0));
        assert_eq!(beside, Some(Missed));
        // On its top, 18 mm up: taken; a built-in flat part would be out of reach there.
        assert_eq!(
            vision.practice_grab("r1", [a.x, a.y, 18.0], Some(0.0)),
            Some(Taken)
        );
        vision.practice_release("r1", [a.x, a.y], 0.0);
        // Far above the next one: too high.
        assert_eq!(
            vision.practice_grab("r2", [b.x, b.y, 40.0], Some(0.0)),
            Some(Missed)
        );
    }

    #[test]
    fn vision_finds_the_projects_parts_once_one_is_taught() {
        let dir = tempfile::tempdir().unwrap();
        let vision = service_in(dir.path());
        vision
            .add_practice_part(
                "Cube",
                &box_glb(0.03, 0.03, 0.012, [0.96, 0.62, 0.04, 1.0], None),
            )
            .unwrap();
        vision
            .set_camera_settings(CameraSettings {
                camera: SIM_CAMERA.into(),
                sim_parts: Some(PracticeLayout {
                    parts: vec![PracticeShare {
                        part: "cube".into(),
                        share: 1,
                    }],
                    spacing_mm: 75.0,
                    turned: true,
                    count: 4,
                }),
                ..CameraSettings::default()
            })
            .unwrap();
        // The ready-made practice job: calibrated, its built-in parts taught.
        let job = vision.practice(false).unwrap();
        vision
            .frame(&job.id, FrameOptions::default(), None)
            .unwrap();
        let first = vision.table_items()[0];
        let [u, v] = vision.scene.to_pixel(first.x, first.y);
        let half = first.shape.reach() / vision.scene.mm_per_px + 8.0;
        let proposal = vision
            .teach(
                &job.id,
                TeachBox {
                    x: (u - half).round(),
                    y: (v - half).round(),
                    width: (2.0 * half).round(),
                    height: (2.0 * half).round(),
                    ..Default::default()
                },
                None,
            )
            .unwrap();
        let mut taught = vision.job(&job.id).unwrap();
        taught.parts = vec![VisionPart {
            name: "Cube".into(),
            ..proposal.part
        }];
        vision.save_job(taught).unwrap();
        let found = vision.detect(&job.id, None).unwrap();
        assert_eq!(found.parts.len(), 4, "{found:?}");
        assert!(found.parts.iter().all(|p| p.name == "Cube"));
        // Where they truly lie (the practice camera hangs over the hall's origin).
        let table = vision.table_items();
        for part in &found.parts {
            let (x, y) = (part.x.unwrap(), part.y.unwrap());
            let off = table
                .iter()
                .map(|t| (t.x - x).hypot(t.y - y))
                .fold(f64::INFINITY, f64::min);
            assert!(off < 1.5, "{off:.2} mm off");
        }
    }

    #[test]
    fn shares_spread_the_parts_out() {
        let layout = PracticeLayout {
            parts: vec![
                PracticeShare {
                    part: "a".into(),
                    share: 2,
                },
                PracticeShare {
                    part: "b".into(),
                    share: 1,
                },
            ],
            spacing_mm: 75.0,
            turned: false,
            count: 8,
        };
        assert_eq!(in_turn(&layout), ["a", "b", "a"]);
        assert_eq!(id_from("  Nắp hộp / 40 ", &[]), "n-p-h-p-40");
    }
}
