//! Calibrating a tilted camera with a bent lens: one picture of a chessboard maps the
//! camera onto the table, two marks touched with the robot place the table in robot
//! coordinates. Measured against the exact camera model over the whole picture, and
//! compared with the plain 4-point calibration, which cannot undo the lens.
//!
//! Parts far from a tilted camera look smaller: taught in mm, they are still the right size.

use deltax_contract::*;
use deltax_vision::board::{self, Lens};
use deltax_vision::{calib, detect, Frame};

const SIZE: [u32; 2] = [1280, 720];
const COLS: u32 = 9;
const ROWS: u32 = 6;
const SQUARE: f64 = 25.0;

/// A pinhole camera over the table, looking down at `tilt` degrees from straight, turned
/// `turn` degrees about its axis, through `lens`. Positions are robot mm on the table.
struct Camera {
    focal: f64,
    distance: f64,
    aim: [f64; 2],
    tilt: f64,
    turn: f64,
    lens: Lens,
}

impl Camera {
    fn centre() -> [f64; 2] {
        [(SIZE[0] as f64 - 1.0) / 2.0, (SIZE[1] as f64 - 1.0) / 2.0]
    }

    /// The ideal (lens-free) pixel of a table point.
    fn ideal(&self, p: [f64; 2]) -> [f64; 2] {
        let (dx, dy) = (p[0] - self.aim[0], p[1] - self.aim[1]);
        let (t, r) = (self.tilt.to_radians(), self.turn.to_radians());
        let (x, y, z) = (dx, -dy * t.cos(), self.distance + dy * t.sin());
        let (x, y) = (x * r.cos() - y * r.sin(), x * r.sin() + y * r.cos());
        let c = Self::centre();
        [c[0] + self.focal * x / z, c[1] + self.focal * y / z]
    }

    fn pixel(&self, p: [f64; 2]) -> [f64; 2] {
        self.lens.distort(self.ideal(p), SIZE)
    }

    /// The table point a pixel sees.
    fn table(&self, pixel: [f64; 2]) -> [f64; 2] {
        let q = self.lens.undistort(pixel, SIZE);
        let c = Self::centre();
        let (xr, yr) = ((q[0] - c[0]) / self.focal, (q[1] - c[1]) / self.focal);
        let (t, r) = (self.tilt.to_radians(), self.turn.to_radians());
        let (xn, yn) = (xr * r.cos() + yr * r.sin(), -xr * r.sin() + yr * r.cos());
        let dy = -yn * self.distance / (t.cos() + yn * t.sin());
        let dx = xn * (self.distance + dy * t.sin());
        [self.aim[0] + dx, self.aim[1] + dy]
    }
}

fn camera() -> Camera {
    Camera {
        // About 0.3 mm per pixel in the middle.
        focal: 1000.0 / 0.3,
        distance: 1000.0,
        aim: [0.0, 0.0],
        tilt: 25.0,
        turn: 3.0,
        lens: Lens { k1: -0.08, k2: 0.0 },
    }
}

/// Where the board lies: its corner 0 and its turn on the table.
fn board_to_table(b: [f64; 2]) -> [f64; 2] {
    let (c, s) = (12f64.to_radians().cos(), 12f64.to_radians().sin());
    let (x, y) = (b[0] - 100.0, b[1] - 62.5);
    [x * c - y * s, x * s + y * c]
}

fn point(cam: &Camera, robot: [f64; 2], check: bool) -> CalibrationPoint {
    CalibrationPoint {
        image: cam.pixel(robot),
        robot,
        check,
        ..Default::default()
    }
}

/// Worst mapping error (mm) over table points the picture sees.
fn worst_over_picture(cam: &Camera, map: &dyn Fn([f64; 2]) -> [f64; 2]) -> f64 {
    let mut worst: f64 = 0.0;
    for i in 0..=12 {
        for j in 0..=8 {
            let pixel = [40.0 + i as f64 * 100.0, 40.0 + j as f64 * 80.0];
            let truth = cam.table(pixel);
            let at = map(pixel);
            worst = worst.max((at[0] - truth[0]).hypot(at[1] - truth[1]));
        }
    }
    worst
}

#[test]
fn a_chessboard_and_two_marks_calibrate_a_tilted_camera_with_a_bent_lens() {
    let cam = camera();
    // The camera model inverts exactly.
    for p in [[-150.0, -80.0], [0.0, 0.0], [140.0, 90.0]] {
        let back = cam.table(cam.pixel(p));
        assert!(
            (back[0] - p[0]).hypot(back[1] - p[1]) < 1e-6,
            "{p:?} {back:?}"
        );
    }

    let picture = board::render(
        COLS,
        ROWS,
        SQUARE,
        &|b| cam.ideal(board_to_table(b)),
        cam.lens,
        SIZE,
    );
    let spec = BoardSpec {
        cols: COLS,
        rows: ROWS,
        square_mm: SQUARE,
    };
    let found = calib::board_calibration(&picture, spec).expect("board found");
    println!(
        "board: lens {:?}, rms {:.3} mm, coverage {:.2}, {:.3} mm/px",
        found.lens, found.rms_mm, found.coverage, found.mm_per_px
    );
    assert!(
        (found.lens[0] - cam.lens.k1).abs() < 0.02,
        "{:?}",
        found.lens
    );

    // Two marks the robot touches, and one more only to check.
    let calibration = calib::solved(Calibration {
        points: vec![
            point(&cam, [-140.0, -70.0], false),
            point(&cam, [130.0, 75.0], false),
            point(&cam, [120.0, -75.0], true),
        ],
        mirrored: false,
        robot: None,
        image_size: Some(SIZE),
        board: Some(found),
        fit: None,
        updated_ms: None,
        ..Default::default()
    });
    let fit = calibration.fit.clone().expect("fit");
    assert_eq!(fit.kind, FitKind::Board);
    let scale = fit.board_scale.unwrap();
    println!(
        "board + 2 marks: scale {scale:.5}, check point {:.3} mm",
        fit.check_max_mm.unwrap()
    );
    assert!((scale - 1.0).abs() < 0.003, "{scale}");
    assert!(fit.check_max_mm.unwrap() < 0.3);
    let mapping = calib::mapping(&calibration).unwrap().for_width(SIZE[0]);
    let board_worst = worst_over_picture(&cam, &|p| mapping.apply(p));

    // The usual way: six marks touched, a plane-to-plane fit, no lens.
    let marks = [
        [-150.0, -75.0],
        [150.0, -75.0],
        [150.0, 80.0],
        [-150.0, 80.0],
        [0.0, -75.0],
        [0.0, 80.0],
    ];
    let plain = calib::fit(&marks.map(|m| point(&cam, m, false)), false).expect("plain fit");
    assert_eq!(plain.kind, FitKind::Homography);
    let plain_worst = worst_over_picture(&cam, &|p| calib::apply(&plain.matrix, p));
    println!(
        "worst over the picture: board + 2 marks {board_worst:.3} mm, 6 marks without lens {plain_worst:.3} mm"
    );
    assert!(board_worst < 0.3, "{board_worst}");
    assert!(plain_worst > 3.0 * board_worst);
}

/// Red discs of 20 mm across the picture of the tilted camera.
#[test]
fn a_chessboard_is_found_without_giving_its_corner_count() {
    let cam = camera();
    let picture = board::render(
        COLS,
        ROWS,
        SQUARE,
        &|b| cam.ideal(board_to_table(b)),
        cam.lens,
        SIZE,
    );
    let given = BoardSpec {
        cols: COLS,
        rows: ROWS,
        square_mm: SQUARE,
    };
    let counted = BoardSpec {
        cols: 0,
        rows: 0,
        square_mm: SQUARE,
    };
    let told = calib::board_calibration(&picture, given).expect("board found");
    let found = calib::board_calibration(&picture, counted).expect("board counted");
    // The board found says its size, and it is the very calibration the size given makes.
    assert_eq!(found.spec, given);
    assert_eq!(found, told);

    // The square size is still needed, and one count without the other is not a count.
    let no_square = BoardSpec {
        square_mm: 0.0,
        ..counted
    };
    assert!(calib::board_calibration(&picture, no_square)
        .unwrap_err()
        .contains("square size"));
    let half = BoardSpec { cols: 9, ..counted };
    assert!(calib::board_calibration(&picture, half)
        .unwrap_err()
        .contains("inner corners"));

    // A table with parts and no board: nothing passes for one.
    let parts = discs(
        &cam,
        &[[-60.0, -30.0], [0.0, 0.0], [70.0, 40.0], [20.0, -50.0]],
    );
    let error = calib::board_calibration(&parts, counted).unwrap_err();
    assert!(error.contains("no chessboard shows"), "{error}");
}

fn discs(cam: &Camera, centres: &[[f64; 2]]) -> Frame {
    let mut frame = Frame::filled(SIZE[0], SIZE[1], [190, 190, 185]);
    for v in 0..SIZE[1] {
        for u in 0..SIZE[0] {
            let p = cam.table([u as f64, v as f64]);
            if centres
                .iter()
                .any(|c| (p[0] - c[0]).hypot(p[1] - c[1]) <= 10.0)
            {
                frame.set(u, v, [200, 30, 30]);
            }
        }
    }
    frame
}

#[test]
fn parts_far_from_a_tilted_camera_keep_their_size_in_mm() {
    let cam = camera();
    let picture = board::render(
        COLS,
        ROWS,
        SQUARE,
        &|b| cam.ideal(board_to_table(b)),
        cam.lens,
        SIZE,
    );
    let spec = BoardSpec {
        cols: COLS,
        rows: ROWS,
        square_mm: SQUARE,
    };
    let calibration = calib::solved(Calibration {
        points: vec![
            point(&cam, [-140.0, -70.0], false),
            point(&cam, [130.0, 75.0], false),
        ],
        image_size: Some(SIZE),
        board: Some(calib::board_calibration(&picture, spec).expect("board")),
        ..Calibration::default()
    });
    let mapping = calib::mapping(&calibration).unwrap().for_width(SIZE[0]);

    // Near the camera, in the middle, far from it.
    let centres = [[0.0, -85.0], [0.0, 0.0], [0.0, 85.0]];
    let frame = discs(&cam, &centres);
    let window = detect::Window::whole(&frame);
    let mut part = VisionPart {
        id: 1,
        name: "Disc".into(),
        color: "#c82020".into(),
        finder: Finder::Color {
            hue: 0.0,
            hue_tolerance: 20.0,
            saturation_min: 0.4,
            value_min: 0.3,
        },
        shape: PartShape::Circle,
        width: 0.0,
        length: 0.0,
        tolerance: 0.1,
        size_mm: None,
        taught_at: None,
        enabled: true,
        model: None,
        checks: Vec::new(),
        font: None,
        kinds: None,
    };
    // Taught in pixels on the near disc.
    let near = cam.pixel(centres[0]);
    let taught = {
        // A loose first guess (20 mm at about 0.3 mm/px), then the near disc's own size.
        part.width = 65.0;
        part.length = 65.0;
        part.tolerance = 0.6;
        detect::find_part(&frame, &part, window, 1.0, None, false)
            .into_iter()
            .min_by(|a, b| {
                let d = |f: &FoundPart| (f.u - near[0]).hypot(f.v - near[1]);
                d(a).total_cmp(&d(b))
            })
            .expect("near disc")
    };
    part.width = taught.width;
    part.length = taught.length;
    part.tolerance = 0.1;
    let in_pixels = detect::find_part(&frame, &part, window, 1.0, Some(&mapping), false)
        .into_iter()
        .filter(|f| f.unclear.is_none())
        .count();

    part.size_mm = Some([20.0, 20.0]);
    let in_mm: Vec<FoundPart> =
        detect::find_part(&frame, &part, window, 1.0, Some(&mapping), false)
            .into_iter()
            .filter(|f| f.unclear.is_none())
            .collect();
    println!(
        "taught near the camera ({:.1} × {:.1} px): {in_pixels} of 3 by pixels, {} of 3 by mm",
        taught.width,
        taught.length,
        in_mm.len()
    );
    assert!(in_pixels < 3, "pixels should miss the far disc here");
    assert_eq!(in_mm.len(), 3);
    for found in &in_mm {
        let at = mapping.apply([found.u, found.v]);
        let truth = centres
            .iter()
            .map(|c| (c[0] - at[0]).hypot(c[1] - at[1]))
            .fold(f64::INFINITY, f64::min);
        assert!(truth < 0.4, "disc at {at:?} is {truth:.3} mm off");
    }

    // Taught in pixels before the camera was calibrated: where it was taught is enough to
    // measure it in mm once it is.
    part.size_mm = None;
    part.taught_at = Some(TaughtAt {
        u: taught.u,
        v: taught.v,
        angle: taught.angle.unwrap_or(0.0),
    });
    let measured = detect::part_mm(&part, 1.0, &mapping).expect("a size in mm");
    assert!(
        measured.iter().all(|s| (s - 20.0).abs() < 1.0),
        "measured {measured:?} for a 20 mm disc"
    );
    let found = detect::find_part(&frame, &part, window, 1.0, Some(&mapping), false)
        .into_iter()
        .filter(|f| f.unclear.is_none())
        .count();
    assert_eq!(found, 3, "taught before calibration, found by mm after it");
    // Without a calibration it stays in pixels, as taught.
    let uncalibrated = detect::find_part(&frame, &part, window, 1.0, None, false)
        .into_iter()
        .filter(|f| f.unclear.is_none())
        .count();
    assert!(uncalibrated < 3);
}

#[test]
fn a_delta_x_sheet_calibrates_without_counting_its_corners() {
    let cam = camera();
    // An 8 × 8 sheet of 30 mm squares, codes on the even squares.
    let picture = deltax_vision::charuco::render(
        8,
        0,
        30.0,
        0.75,
        &|b| cam.ideal(board_to_table([b[0] - 20.0, b[1] - 60.0])),
        cam.lens,
        SIZE,
    );
    // The corner count given is wrong on purpose: the sheet tells its own.
    let spec = BoardSpec {
        cols: 9,
        rows: 6,
        square_mm: 30.0,
    };
    let found = calib::board_calibration(&picture, spec).expect("sheet found");
    println!(
        "sheet: {} × {}, {} codes, lens {:?}, rms {:.3} mm, coverage {:.2}",
        found.spec.cols, found.spec.rows, found.markers, found.lens, found.rms_mm, found.coverage
    );
    assert_eq!((found.spec.cols, found.spec.rows), (7, 7));
    assert!(found.markers >= 28, "{}", found.markers);
    assert!(
        (found.lens[0] - cam.lens.k1).abs() < 0.03,
        "{:?}",
        found.lens
    );
    let calibration = calib::solved(Calibration {
        points: vec![
            point(&cam, [-140.0, -70.0], false),
            point(&cam, [130.0, 75.0], false),
        ],
        image_size: Some(SIZE),
        board: Some(found),
        ..Calibration::default()
    });
    let mapping = calib::mapping(&calibration).unwrap().for_width(SIZE[0]);
    let worst = worst_over_picture(&cam, &|p| mapping.apply(p));
    println!("sheet + 2 marks: worst over the picture {worst:.3} mm");
    assert!(worst < 0.5, "{worst}");
}

/// A real picture: a printed 8 × 8 Delta X sheet of 14 mm squares on a belt, seen slanted
/// (squares 35 to 47 px), its dark squares grey. Some corners do not settle in the small
/// window around them; they must still be found.
#[test]
fn a_real_slanted_sheet_with_grey_squares_is_found() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/sheet-8x8-14mm-slanted.jpg"
    ))
    .unwrap();
    let frame = Frame::decode(&bytes).unwrap();
    let spec = BoardSpec {
        cols: 9,
        rows: 6,
        square_mm: 14.0,
    };
    let board = calib::board_calibration(&frame, spec).unwrap();
    // The sheet tells its own size.
    assert_eq!((board.spec.cols, board.spec.rows), (7, 7));
    assert!(board.markers >= 30, "{} markers", board.markers);
    assert!(board.rms_mm < 0.6, "rms {:.3} mm", board.rms_mm);
    assert!(board.max_mm < 1.5, "max {:.3} mm", board.max_mm);
}
