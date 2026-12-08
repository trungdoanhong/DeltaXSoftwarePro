//! Camera → robot calibration: from pairs "this pixel is this robot position" to a 3×3
//! matrix that turns pixels into millimetres on the table.
//!
//! * 2 points: rotation, one scale and a shift (the `mirrored` flag picks the handedness,
//!   which two points cannot tell).
//! * 3 points: adds skew and separate scales.
//! * 4 points or more: plane to plane, for a camera that looks at the table at an angle.
//!
//! Points that are not spread enough for the richer model (all on one line) fall back to
//! the simpler one instead of producing a wild matrix.

use deltax_contract::{
    BoardCalibration, Calibration, CalibrationFit, CalibrationPoint, FitKind, ToolCalibration,
    ToolFit, ToolPlacement, ToolPlacementFit,
};

pub type Matrix = [[f64; 3]; 3];

pub const IDENTITY: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Robot position (mm) of a pixel.
pub fn apply(m: &Matrix, p: [f64; 2]) -> [f64; 2] {
    let w = m[2][0] * p[0] + m[2][1] * p[1] + m[2][2];
    let w = if w.abs() < 1e-12 { 1e-12 } else { w };
    [
        (m[0][0] * p[0] + m[0][1] * p[1] + m[0][2]) / w,
        (m[1][0] * p[0] + m[1][1] * p[1] + m[1][2]) / w,
    ]
}

fn mul(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// The matrix for a frame `scale` times bigger than the image the points were taken on.
pub fn for_scale(m: &Matrix, scale: f64) -> Matrix {
    if scale <= 0.0 || (scale - 1.0).abs() < 1e-12 {
        return *m;
    }
    let shrink = [
        [1.0 / scale, 0.0, 0.0],
        [0.0, 1.0 / scale, 0.0],
        [0.0, 0.0, 1.0],
    ];
    mul(m, &shrink)
}

/// How the mapping stretches around pixel `p`: `[[dx/du, dx/dv], [dy/du, dy/dv]]`, mm per
/// pixel.
pub fn jacobian(m: &Matrix, p: [f64; 2]) -> [[f64; 2]; 2] {
    let h = 0.5;
    let (a, b) = (apply(m, [p[0] + h, p[1]]), apply(m, [p[0] - h, p[1]]));
    let (c, d) = (apply(m, [p[0], p[1] + h]), apply(m, [p[0], p[1] - h]));
    [[a[0] - b[0], c[0] - d[0]], [a[1] - b[1], c[1] - d[1]]]
}

/// Size of one pixel around `p`, mm.
pub fn mm_per_px(m: &Matrix, p: [f64; 2]) -> f64 {
    let j = jacobian(m, p);
    (j[0][0] * j[1][1] - j[0][1] * j[1][0]).abs().sqrt()
}

/// Length in mm of `pixels` laid along the image direction `degrees` (counter-clockwise on
/// screen) at `p`.
pub fn length_mm(m: &Matrix, p: [f64; 2], degrees: f64, pixels: f64) -> f64 {
    let (du, dv) = image_direction(degrees);
    let j = jacobian(m, p);
    (j[0][0] * du + j[0][1] * dv).hypot(j[1][0] * du + j[1][1] * dv) * pixels
}

/// The robot direction (degrees from +X towards +Y, folded into (−90, 90]) of the image
/// direction `degrees` at `p`.
pub fn angle_robot(m: &Matrix, p: [f64; 2], degrees: f64) -> f64 {
    let (du, dv) = image_direction(degrees);
    let j = jacobian(m, p);
    let (dx, dy) = (j[0][0] * du + j[0][1] * dv, j[1][0] * du + j[1][1] * dv);
    crate::detect::fold_angle(dy.atan2(dx).to_degrees())
}

/// Counter-clockwise on screen, where v points down.
fn image_direction(degrees: f64) -> (f64, f64) {
    let a = degrees.to_radians();
    (a.cos(), -a.sin())
}

/// Pixels of one frame → robot mm: first the lens (when the calibration has one), then the
/// matrix. A frame of another size than the calibration picture is scaled to it first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mapping {
    /// Ideal (undistorted) calibration-picture pixels → robot mm.
    pub matrix: Matrix,
    /// Radial distortion `[k1, k2]` of the calibration picture; `None`: none.
    pub lens: Option<[f64; 2]>,
    /// Size of the calibration picture (the lens is about its centre).
    pub size: [u32; 2],
    /// Frame pixels per calibration-picture pixel.
    pub scale: f64,
}

impl Mapping {
    /// A mapping with no lens, for pictures of `size`.
    pub fn plain(matrix: Matrix, size: [u32; 2]) -> Self {
        Self {
            matrix,
            lens: None,
            size,
            scale: 1.0,
        }
    }

    /// The same mapping for a frame `width` pixels wide.
    pub fn for_width(mut self, width: u32) -> Self {
        if self.size[0] > 0 && width > 0 {
            self.scale = width as f64 / self.size[0] as f64;
        }
        self
    }

    /// The ideal calibration-picture pixel of frame pixel `p`.
    pub fn ideal(&self, p: [f64; 2]) -> [f64; 2] {
        let s = if self.scale > 0.0 { self.scale } else { 1.0 };
        let q = [p[0] / s, p[1] / s];
        match self.lens {
            Some([k1, k2]) if k1 != 0.0 || k2 != 0.0 => {
                crate::board::Lens { k1, k2 }.undistort(q, self.size)
            }
            _ => q,
        }
    }

    /// The same mapping for a camera moved `by` (robot mm) without turning: every pixel
    /// lands `by` further.
    pub fn shifted(mut self, by: [f64; 2]) -> Self {
        let t = [[1.0, 0.0, by[0]], [0.0, 1.0, by[1]], [0.0, 0.0, 1.0]];
        self.matrix = mul(&t, &self.matrix);
        self
    }

    /// Robot position (mm) of frame pixel `p`.
    pub fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        apply(&self.matrix, self.ideal(p))
    }

    /// How the mapping stretches around frame pixel `p`, mm per pixel (see [`jacobian`]).
    pub fn jacobian(&self, p: [f64; 2]) -> [[f64; 2]; 2] {
        let h = 0.5;
        let (a, b) = (self.apply([p[0] + h, p[1]]), self.apply([p[0] - h, p[1]]));
        let (c, d) = (self.apply([p[0], p[1] + h]), self.apply([p[0], p[1] - h]));
        [[a[0] - b[0], c[0] - d[0]], [a[1] - b[1], c[1] - d[1]]]
    }

    /// Size of one frame pixel around `p`, mm.
    pub fn mm_per_px(&self, p: [f64; 2]) -> f64 {
        let j = self.jacobian(p);
        (j[0][0] * j[1][1] - j[0][1] * j[1][0]).abs().sqrt()
    }

    /// Length in mm of `pixels` laid along image direction `degrees` at `p`.
    pub fn length_mm(&self, p: [f64; 2], degrees: f64, pixels: f64) -> f64 {
        let (du, dv) = image_direction(degrees);
        let j = self.jacobian(p);
        (j[0][0] * du + j[0][1] * dv).hypot(j[1][0] * du + j[1][1] * dv) * pixels
    }

    /// The robot direction of image direction `degrees` at `p` (see [`angle_robot`]).
    pub fn angle_robot(&self, p: [f64; 2], degrees: f64) -> f64 {
        crate::detect::fold_angle(self.direction_robot(p, degrees))
    }

    /// The robot direction (degrees from +X towards +Y, in (−180, 180]) of the image
    /// direction `degrees` at `p`: a way to point, not only an axis.
    pub fn direction_robot(&self, p: [f64; 2], degrees: f64) -> f64 {
        let (du, dv) = image_direction(degrees);
        let j = self.jacobian(p);
        let (dx, dy) = (j[0][0] * du + j[0][1] * dv, j[1][0] * du + j[1][1] * dv);
        crate::shape::fold(dy.atan2(dx).to_degrees(), 360.0)
    }
}

/// The mapping of a calibration, when it has a fit.
pub fn mapping(calibration: &Calibration) -> Option<Mapping> {
    let fit = calibration.fit.as_ref()?;
    // A board fit takes pixels of the board's picture; a points fit, of the points' picture.
    let size = match (&calibration.board, fit.kind) {
        (Some(board), FitKind::Board) => board.image_size,
        _ => calibration.image_size.unwrap_or([0, 0]),
    };
    Some(Mapping {
        matrix: fit.matrix,
        lens: fit.lens,
        size,
        scale: 1.0,
    })
}

/// `calibration` with its fit worked out again from its points (and its chessboard).
///
/// Marks that rode the belt from the camera to the robot are first put back where they were
/// when the picture was taken: the belt carried each `v · (belt_robot − belt_image)`, with
/// `v` (robot mm per belt mm) from the mark touched again. Without that second touch such
/// marks give no fit. A mark clicked on the picture but not touched yet (no `belt_robot`)
/// waits: it is left out, its error shows as 0.
pub fn solved(mut calibration: Calibration) -> Calibration {
    let rode = calibration
        .points
        .iter()
        .any(|p| p.belt_image.is_some() && p.belt_robot.is_some());
    let way = if rode {
        match belt_way(&calibration) {
            Some(way) => Some(way),
            None => {
                calibration.fit = None;
                return calibration;
            }
        }
    } else {
        None
    };
    let waiting = |p: &CalibrationPoint| p.belt_image.is_some() && p.belt_robot.is_none();
    let points: Vec<CalibrationPoint> = calibration
        .points
        .iter()
        .filter(|p| !waiting(p))
        .map(|p| match (way, p.belt_image, p.belt_robot) {
            (Some(v), Some(image), Some(robot)) => {
                let run = robot - image;
                CalibrationPoint {
                    robot: [p.robot[0] - v[0] * run, p.robot[1] - v[1] * run],
                    ..*p
                }
            }
            _ => *p,
        })
        .collect();
    // The tool's marks seen by the camera, placed in robot coordinates (only on a board: its
    // marks lie on one line, which alone cannot place a tilted camera).
    let tool = match (&calibration.tool, &calibration.board) {
        (Some(tool), Some(board)) => {
            let seen = on_board(board, calibration.image_size);
            Some(tool_marks(tool, |p| seen.apply(p)))
        }
        _ => None,
    };
    let own = points.len();
    let mut all = points;
    if let Some(marks) = &tool {
        all.extend(marks.points.iter().map(|(_, p)| *p));
    }
    calibration.fit = match &calibration.board {
        Some(board) => fit_on_board(board, &all, calibration.image_size, calibration.mirrored),
        None => fit(&all, calibration.mirrored),
    }
    .map(|fit| {
        // Errors line up with every point again, 0 for those still waiting.
        let mut errors = fit.residuals_mm[..own].iter().copied();
        let residuals_mm = calibration
            .points
            .iter()
            .map(|p| {
                if waiting(p) {
                    0.0
                } else {
                    errors.next().unwrap_or(0.0)
                }
            })
            .collect();
        let tool = tool.map(|mut marks| {
            for ((placement, _), error) in marks.points.iter().zip(&fit.residuals_mm[own..]) {
                let worst = &mut marks.fit.placements[*placement].error_mm;
                *worst = Some(worst.map_or(*error, |w: f64| w.max(*error)));
            }
            marks.fit
        });
        // Marks that rode the belt measure its way; else the tool's line gives its direction.
        // (No direction yet while no placement is complete.)
        let belt = way.or(tool
            .as_ref()
            .map(|t| t.direction)
            .filter(|d| d[0] != 0.0 || d[1] != 0.0));
        CalibrationFit {
            belt,
            residuals_mm,
            tool,
            ..fit
        }
    });
    calibration
}

/// The tool's marks P1 and P2 as calibration points (with the placement each comes from),
/// and what the placements measured so far.
struct ToolMarks {
    points: Vec<(usize, CalibrationPoint)>,
    fit: ToolFit,
}

fn unit(v: [f64; 2]) -> Option<[f64; 2]> {
    let length = v[0].hypot(v[1]);
    (length.is_finite() && length > 1e-9).then(|| [v[0] / length, v[1] / length])
}

/// Where P1 and P2 of every complete placement are in robot coordinates. The belt direction
/// is the mean of the placements' P3 → P4 (those used for the fit); each line goes through
/// the middle of its P3 and P4 along that direction. A part seen at P1 and carried along the
/// same direction then comes to the touched P3, whatever small turn the touches had.
/// `board_mm`: pixel → board mm, to measure P1–P2.
fn tool_marks(tool: &ToolCalibration, board_mm: impl Fn([f64; 2]) -> [f64; 2]) -> ToolMarks {
    let complete = |p: &ToolPlacement| p.image.len() >= 2 && p.robot.len() >= 2;
    let lines = |check: bool| {
        tool.placements
            .iter()
            .filter(|p| complete(p) && p.check == check)
            .filter_map(|p| unit([p.robot[1][0] - p.robot[0][0], p.robot[1][1] - p.robot[0][1]]))
            .fold([0.0, 0.0], |s, u| [s[0] + u[0], s[1] + u[1]])
    };
    // Check placements alone still tell the direction (no fit comes of them then).
    let direction = unit(lines(false)).or_else(|| unit(lines(true)));
    let [g12, g23, g34] = tool.gaps_mm;
    let mut points = Vec::new();
    let placements = tool
        .placements
        .iter()
        .enumerate()
        .map(|(n, p)| {
            let mut fit = ToolPlacementFit::default();
            if let [p3, p4, ..] = p.robot[..] {
                fit.touched_mm = Some((p4[0] - p3[0]).hypot(p4[1] - p3[1]));
                if let (Some(d), Some(own)) = (direction, unit([p4[0] - p3[0], p4[1] - p3[1]])) {
                    let cross = d[0] * own[1] - d[1] * own[0];
                    let dot = d[0] * own[0] + d[1] * own[1];
                    fit.turn_deg = Some(cross.atan2(dot).to_degrees());
                }
            }
            if let [p1, p2, ..] = p.image[..] {
                let (a, b) = (board_mm(p1), board_mm(p2));
                fit.seen_mm = Some((b[0] - a[0]).hypot(b[1] - a[1]));
            }
            if let (true, Some(d)) = (complete(p), direction) {
                let (p3, p4) = (p.robot[0], p.robot[1]);
                let middle = [(p3[0] + p4[0]) / 2.0, (p3[1] + p4[1]) / 2.0];
                // Distance back from the middle of P3–P4 to P2 and to P1.
                let back = |k: f64| [middle[0] - d[0] * k, middle[1] - d[1] * k];
                let to_p2 = g34 / 2.0 + g23;
                for (image, robot) in [(p.image[0], back(to_p2 + g12)), (p.image[1], back(to_p2))] {
                    points.push((
                        n,
                        CalibrationPoint {
                            image,
                            robot,
                            check: p.check,
                            ..Default::default()
                        },
                    ));
                }
            }
            fit
        })
        .collect();
    ToolMarks {
        points,
        fit: ToolFit {
            direction: direction.unwrap_or([0.0, 0.0]),
            placements,
        },
    }
}

/// Shortest belt run between the two touches of one mark that gives the belt's way, mm.
const SHORTEST_TOUCH_RUN_MM: f64 = 20.0;

/// Shortest move of the tool between the two touches of one mark, mm. A tool that stayed put
/// did not follow the mark (it was touched again without moving there): that gives no way.
pub const SHORTEST_TOUCH_MOVE_MM: f64 = 10.0;

/// Robot mm per belt mm, from the mark touched twice.
pub fn belt_way(calibration: &Calibration) -> Option<[f64; 2]> {
    let again = calibration.again?;
    let first = calibration.points.get(again.point)?;
    let run = again.belt - first.belt_robot?;
    if !(run.is_finite() && run.abs() >= SHORTEST_TOUCH_RUN_MM) {
        return None;
    }
    let moved = [
        again.robot[0] - first.robot[0],
        again.robot[1] - first.robot[1],
    ];
    let distance = moved[0].hypot(moved[1]);
    if distance.is_nan() || distance < SHORTEST_TOUCH_MOVE_MM {
        return None;
    }
    let way = [moved[0] / run, moved[1] / run];
    way.iter().all(|v| v.is_finite()).then_some(way)
}

/// Board mm of a pixel of a picture of `size` (the board's picture, scaled when needed).
fn on_board(board: &BoardCalibration, size: Option<[u32; 2]>) -> Mapping {
    let mapping = Mapping {
        matrix: board.matrix,
        lens: Some(board.lens),
        size: board.image_size,
        scale: 1.0,
    };
    match size {
        Some([w, _]) => mapping.for_width(w),
        None => mapping,
    }
}

/// With a chessboard: the points (pixels of a picture of `size`) are placed on the board,
/// then the board in robot coordinates — turn, one scale and shift, least squares. The
/// scale should come out near 1 (robot mm per board mm).
pub fn fit_on_board(
    board: &BoardCalibration,
    points: &[CalibrationPoint],
    size: Option<[u32; 2]>,
    mirrored: bool,
) -> Option<CalibrationFit> {
    let plane = on_board(board, size);
    let used: Vec<&CalibrationPoint> = points.iter().filter(|p| !p.check).collect();
    if used.len() < 2 {
        return None;
    }
    let flat: Vec<[f64; 2]> = used.iter().map(|p| plane.apply(p.image)).collect();
    let from = Normalizer::of(flat.iter().copied())?;
    let to = Normalizer::of(used.iter().map(|p| p.robot))?;
    let pairs: Vec<([f64; 2], [f64; 2])> = flat
        .iter()
        .zip(&used)
        .map(|(b, p)| (from.to(*b), to.to(p.robot)))
        .collect();
    // The board frame turns like the robot's seen from above (counter-clockwise from its
    // x to its y on screen): a plain rotation, unless the camera sees the table mirrored.
    let inner = similarity(&pairs, !mirrored)?;
    let place = mul(&to.back(), &mul(&inner, &from.matrix()));
    let scale = (place[0][0] * place[1][1] - place[0][1] * place[1][0])
        .abs()
        .sqrt();
    // Ideal board-picture pixels → robot mm.
    let matrix = mul(&place, &board.matrix);
    let mapping = Mapping {
        matrix,
        lens: Some(board.lens),
        size: board.image_size,
        scale: plane.scale,
    };
    let error = |p: &CalibrationPoint| {
        let at = mapping.apply(p.image);
        (at[0] - p.robot[0]).hypot(at[1] - p.robot[1])
    };
    let residuals_mm: Vec<f64> = points.iter().map(error).collect();
    let fit_errors: Vec<f64> = used.iter().map(|p| error(p)).collect();
    let rms_mm = (fit_errors.iter().map(|e| e * e).sum::<f64>() / fit_errors.len() as f64).sqrt();
    let max_mm = fit_errors.iter().cloned().fold(0.0, f64::max);
    let check_max_mm = points
        .iter()
        .filter(|p| p.check)
        .map(error)
        .fold(None, |worst: Option<f64>, e| {
            Some(worst.map_or(e, |w| w.max(e)))
        });
    let n = used.len() as f64;
    let middle = [
        used.iter().map(|p| p.image[0]).sum::<f64>() / n,
        used.iter().map(|p| p.image[1]).sum::<f64>() / n,
    ];
    Some(CalibrationFit {
        kind: FitKind::Board,
        // The matrix takes ideal pixels of the board's picture: `mapping` carries the size.
        matrix,
        rms_mm,
        max_mm,
        residuals_mm,
        check_max_mm,
        mm_per_px: mapping.mm_per_px(middle),
        lens: Some(board.lens),
        board_scale: Some(scale),
        belt: None,
        tool: None,
    })
}

/// A chessboard found in `frame` and fitted: what [`fit_on_board`] builds on.
pub fn board_calibration(
    frame: &crate::Frame,
    spec: deltax_contract::BoardSpec,
) -> std::result::Result<BoardCalibration, String> {
    // No corner count given: the board's size is read from the picture.
    let count = spec.cols == 0 && spec.rows == 0;
    if !(spec.square_mm.is_finite() && spec.square_mm > 0.0) {
        return Err("Give the board's square size.".into());
    }
    if !count && (spec.cols < 2 || spec.rows < 2) {
        return Err(
            "Give the board's inner corners (2 or more each way), or none to have them counted."
                .into(),
        );
    }
    // A Delta X calibration sheet tells its own size; then the corner count given is not
    // needed. Without markers it is a plain chessboard: of the size given, or the biggest
    // one that shows.
    let (spec, corners, markers) = match crate::charuco::find(frame) {
        Ok(sheet) => {
            let n = sheet.squares - 1;
            let spec = deltax_contract::BoardSpec {
                cols: n,
                rows: n,
                ..spec
            };
            (spec, sheet.corners, sheet.markers)
        }
        Err(sheet) if !sheet.starts_with("no marker") => return Err(sheet),
        Err(_) if count => {
            let (cols, rows, corners) = crate::board::find_any(frame).map_err(|e| e.to_string())?;
            let spec = deltax_contract::BoardSpec { cols, rows, ..spec };
            (spec, corners, 0)
        }
        Err(_) => {
            let corners = crate::board::find_corners(frame, spec.cols, spec.rows)
                .map_err(|e| e.to_string())?;
            (spec, corners, 0)
        }
    };
    let size = [frame.width, frame.height];
    let fit = crate::board::fit(&corners, spec.cols, spec.rows, spec.square_mm, size, true)
        .ok_or("The corners found do not fit a flat board.")?;
    Ok(BoardCalibration {
        spec,
        image_size: size,
        corners,
        lens: [fit.lens.k1, fit.lens.k2],
        matrix: fit.matrix,
        rms_mm: fit.rms_mm,
        max_mm: fit.max_mm,
        mm_per_px: fit.mm_per_px,
        coverage: fit.coverage,
        markers,
    })
}

/// The mapping through the points that are not check points. `None` with fewer than two of
/// them, or when they sit on one pixel.
pub fn fit(points: &[CalibrationPoint], mirrored: bool) -> Option<CalibrationFit> {
    let used: Vec<&CalibrationPoint> = points.iter().filter(|p| !p.check).collect();
    if used.len() < 2 {
        return None;
    }
    let (kind, matrix) = solve(&used, mirrored)?;
    let error = |p: &CalibrationPoint| {
        let at = apply(&matrix, p.image);
        (at[0] - p.robot[0]).hypot(at[1] - p.robot[1])
    };
    let residuals_mm: Vec<f64> = points.iter().map(error).collect();
    let fit_errors: Vec<f64> = used.iter().map(|p| error(p)).collect();
    let rms_mm = (fit_errors.iter().map(|e| e * e).sum::<f64>() / fit_errors.len() as f64).sqrt();
    let max_mm = fit_errors.iter().cloned().fold(0.0, f64::max);
    let check_max_mm = points
        .iter()
        .filter(|p| p.check)
        .map(error)
        .fold(None, |worst: Option<f64>, e| {
            Some(worst.map_or(e, |w| w.max(e)))
        });
    let n = used.len() as f64;
    let middle = [
        used.iter().map(|p| p.image[0]).sum::<f64>() / n,
        used.iter().map(|p| p.image[1]).sum::<f64>() / n,
    ];
    Some(CalibrationFit {
        kind,
        matrix,
        rms_mm,
        max_mm,
        residuals_mm,
        check_max_mm,
        mm_per_px: mm_per_px(&matrix, middle),
        lens: None,
        board_scale: None,
        belt: None,
        tool: None,
    })
}

fn solve(points: &[&CalibrationPoint], mirrored: bool) -> Option<(FitKind, Matrix)> {
    // Work on centred, unit-sized coordinates: pixels are hundreds, the equations square them.
    let image = Normalizer::of(points.iter().map(|p| p.image))?;
    let robot = Normalizer::of(points.iter().map(|p| p.robot))?;
    let pairs: Vec<([f64; 2], [f64; 2])> = points
        .iter()
        .map(|p| (image.to(p.image), robot.to(p.robot)))
        .collect();
    let (kind, inner) = if pairs.len() >= 4 {
        homography(&pairs)
            .map(|m| (FitKind::Homography, m))
            .or_else(|| affine(&pairs).map(|m| (FitKind::Affine, m)))
    } else if pairs.len() == 3 {
        affine(&pairs).map(|m| (FitKind::Affine, m))
    } else {
        None
    }
    .or_else(|| similarity(&pairs, mirrored).map(|m| (FitKind::Similarity, m)))?;
    Some((kind, mul(&robot.back(), &mul(&inner, &image.matrix()))))
}

/// Shift and scale that bring a set of points around the origin with a mean distance of √2.
struct Normalizer {
    cx: f64,
    cy: f64,
    scale: f64,
}

impl Normalizer {
    fn of(points: impl Iterator<Item = [f64; 2]> + Clone) -> Option<Self> {
        let n = points.clone().count() as f64;
        let cx = points.clone().map(|p| p[0]).sum::<f64>() / n;
        let cy = points.clone().map(|p| p[1]).sum::<f64>() / n;
        let spread = points.map(|p| (p[0] - cx).hypot(p[1] - cy)).sum::<f64>() / n;
        if !spread.is_finite() || spread < 1e-9 {
            return None;
        }
        Some(Self {
            cx,
            cy,
            scale: std::f64::consts::SQRT_2 / spread,
        })
    }

    fn to(&self, p: [f64; 2]) -> [f64; 2] {
        [(p[0] - self.cx) * self.scale, (p[1] - self.cy) * self.scale]
    }

    fn matrix(&self) -> Matrix {
        [
            [self.scale, 0.0, -self.cx * self.scale],
            [0.0, self.scale, -self.cy * self.scale],
            [0.0, 0.0, 1.0],
        ]
    }

    fn back(&self) -> Matrix {
        [
            [1.0 / self.scale, 0.0, self.cx],
            [0.0, 1.0 / self.scale, self.cy],
            [0.0, 0.0, 1.0],
        ]
    }
}

/// Rotation, one scale, shift — least squares. Not mirrored means the camera looks down at
/// the table: v points down while robot Y points up, so the mapping flips one axis.
fn similarity(pairs: &[([f64; 2], [f64; 2])], mirrored: bool) -> Option<Matrix> {
    // As complex numbers: robot = α · z + β, with z = u + iv (mirrored) or u − iv.
    let flip = if mirrored { 1.0 } else { -1.0 };
    let n = pairs.len() as f64;
    let (mut zx, mut zy, mut wx, mut wy) = (0.0, 0.0, 0.0, 0.0);
    for (i, r) in pairs {
        zx += i[0];
        zy += flip * i[1];
        wx += r[0];
        wy += r[1];
    }
    let (zx, zy, wx, wy) = (zx / n, zy / n, wx / n, wy / n);
    let (mut re, mut im, mut den) = (0.0, 0.0, 0.0);
    for (i, r) in pairs {
        let (a, b) = (i[0] - zx, flip * i[1] - zy);
        let (c, d) = (r[0] - wx, r[1] - wy);
        // (c + id) · conj(a + ib)
        re += c * a + d * b;
        im += d * a - c * b;
        den += a * a + b * b;
    }
    if den < 1e-12 {
        return None;
    }
    let (a, b) = (re / den, im / den);
    if a.hypot(b) < 1e-9 {
        return None;
    }
    // α · (u + i·flip·v) = (a·u − b·flip·v) + i (b·u + a·flip·v)
    let tx = wx - (a * zx - b * zy);
    let ty = wy - (b * zx + a * zy);
    Some([[a, -b * flip, tx], [b, a * flip, ty], [0.0, 0.0, 1.0]])
}

fn affine(pairs: &[([f64; 2], [f64; 2])]) -> Option<Matrix> {
    let mut ata = vec![vec![0.0; 3]; 3];
    let (mut bx, mut by) = (vec![0.0; 3], vec![0.0; 3]);
    for (i, r) in pairs {
        let row = [i[0], i[1], 1.0];
        for a in 0..3 {
            for b in 0..3 {
                ata[a][b] += row[a] * row[b];
            }
            bx[a] += row[a] * r[0];
            by[a] += row[a] * r[1];
        }
    }
    let x = linear_solve(ata.clone(), bx)?;
    let y = linear_solve(ata, by)?;
    let det = x[0] * y[1] - x[1] * y[0];
    if det.abs() < 1e-9 {
        return None;
    }
    Some([[x[0], x[1], x[2]], [y[0], y[1], y[2]], [0.0, 0.0, 1.0]])
}

fn homography(pairs: &[([f64; 2], [f64; 2])]) -> Option<Matrix> {
    // Two equations per pair in the eight unknowns h11…h32 (h33 = 1), least squares.
    let mut ata = vec![vec![0.0; 8]; 8];
    let mut atb = vec![0.0; 8];
    for (i, r) in pairs {
        let (u, v, x, y) = (i[0], i[1], r[0], r[1]);
        let rows = [
            ([u, v, 1.0, 0.0, 0.0, 0.0, -x * u, -x * v], x),
            ([0.0, 0.0, 0.0, u, v, 1.0, -y * u, -y * v], y),
        ];
        for (row, rhs) in rows {
            for a in 0..8 {
                for b in 0..8 {
                    ata[a][b] += row[a] * row[b];
                }
                atb[a] += row[a] * rhs;
            }
        }
    }
    let h = linear_solve(ata, atb)?;
    let m = [[h[0], h[1], h[2]], [h[3], h[4], h[5]], [h[6], h[7], 1.0]];
    // A usable plane-to-plane mapping keeps every point in front of the camera and does not
    // fold the table over between the points.
    let mut sign = 0.0f64;
    for (i, _) in pairs {
        if m[2][0] * i[0] + m[2][1] * i[1] + m[2][2] < 0.05 {
            return None;
        }
        let j = jacobian_exact(&m, *i);
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        if det.abs() < 1e-9 || (sign != 0.0 && det.signum() != sign) {
            return None;
        }
        sign = det.signum();
    }
    Some(m)
}

fn jacobian_exact(m: &Matrix, p: [f64; 2]) -> [[f64; 2]; 2] {
    let w = m[2][0] * p[0] + m[2][1] * p[1] + m[2][2];
    let at = apply(m, p);
    [
        [
            (m[0][0] - at[0] * m[2][0]) / w,
            (m[0][1] - at[0] * m[2][1]) / w,
        ],
        [
            (m[1][0] - at[1] * m[2][0]) / w,
            (m[1][1] - at[1] * m[2][1]) / w,
        ],
    ]
}

/// Gaussian elimination with partial pivoting. `None` when the system has no single answer.
fn linear_solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-9 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let (top, below) = a.split_at_mut(col + 1);
        let pivot_row = &top[col];
        for (offset, row) in below.iter_mut().enumerate() {
            let factor = row[col] / pivot_row[col];
            if factor == 0.0 {
                continue;
            }
            for (cell, above) in row.iter_mut().zip(pivot_row).skip(col) {
                *cell -= factor * above;
            }
            b[col + 1 + offset] -= factor * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let sum: f64 = (row + 1..n).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - sum) / a[row][row];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(image: [f64; 2], robot: [f64; 2]) -> CalibrationPoint {
        CalibrationPoint {
            image,
            robot,
            check: false,
            ..Default::default()
        }
    }

    /// A camera looking straight down: 0.25 mm per pixel, turned 10°, centre at (320, 240).
    fn down(p: [f64; 2]) -> [f64; 2] {
        let (c, s) = (10f64.to_radians().cos(), 10f64.to_radians().sin());
        let (a, b) = ((p[0] - 320.0) * 0.25, -(p[1] - 240.0) * 0.25);
        [a * c - b * s + 15.0, a * s + b * c - 30.0]
    }

    fn close(a: [f64; 2], b: [f64; 2], within: f64) -> bool {
        (a[0] - b[0]).hypot(a[1] - b[1]) < within
    }

    #[test]
    fn two_points_give_a_camera_looking_down() {
        let points = [
            point([100.0, 100.0], down([100.0, 100.0])),
            point([500.0, 380.0], down([500.0, 380.0])),
        ];
        let fit = fit(&points, false).unwrap();
        assert_eq!(fit.kind, FitKind::Similarity);
        assert!(fit.rms_mm < 1e-9 && fit.max_mm < 1e-9);
        assert!((fit.mm_per_px - 0.25).abs() < 1e-9);
        for p in [[0.0, 0.0], [640.0, 0.0], [320.0, 480.0], [77.0, 301.0]] {
            assert!(close(apply(&fit.matrix, p), down(p), 1e-6), "{p:?}");
        }
        // The other handedness goes through the same two points but not through a third.
        let other = super::fit(&points, true).unwrap();
        assert!(other.rms_mm < 1e-9);
        assert!(!close(
            apply(&other.matrix, [500.0, 100.0]),
            down([500.0, 100.0]),
            1.0
        ));
    }

    #[test]
    fn three_points_fit_skew_and_check_points_only_measure() {
        let skew = |p: [f64; 2]| {
            [
                0.3 * p[0] + 0.02 * p[1] - 80.0,
                0.01 * p[0] - 0.27 * p[1] + 60.0,
            ]
        };
        let mut points = vec![
            point([50.0, 60.0], skew([50.0, 60.0])),
            point([600.0, 80.0], skew([600.0, 80.0])),
            point([300.0, 420.0], skew([300.0, 420.0])),
        ];
        points.push(CalibrationPoint {
            image: [400.0, 200.0],
            robot: {
                let r = skew([400.0, 200.0]);
                [r[0] + 0.4, r[1]]
            },
            check: true,
            ..Default::default()
        });
        let fit = fit(&points, false).unwrap();
        assert_eq!(fit.kind, FitKind::Affine);
        assert!(fit.max_mm < 1e-9);
        assert_eq!(fit.residuals_mm.len(), 4);
        assert!((fit.residuals_mm[3] - 0.4).abs() < 1e-6);
        assert!((fit.check_max_mm.unwrap() - 0.4).abs() < 1e-6);
    }

    #[test]
    fn four_points_fit_a_tilted_camera() {
        let truth: Matrix = [
            [0.24, 0.015, -70.0],
            [0.01, -0.26, 65.0],
            [0.00012, 0.0002, 1.0],
        ];
        let corners = [[40.0, 30.0], [600.0, 50.0], [580.0, 440.0], [60.0, 420.0]];
        let points: Vec<_> = corners
            .iter()
            .map(|&c| point(c, apply(&truth, c)))
            .collect();
        let fit = fit(&points, false).unwrap();
        assert_eq!(fit.kind, FitKind::Homography);
        assert!(fit.max_mm < 1e-6, "{}", fit.max_mm);
        for p in [[320.0, 240.0], [100.0, 400.0], [500.0, 100.0]] {
            assert!(
                close(apply(&fit.matrix, p), apply(&truth, p), 1e-5),
                "{p:?}"
            );
        }
        // More points than needed, each a little off: the error is reported, not hidden.
        let mut noisy = points.clone();
        noisy.push(point([320.0, 240.0], {
            let r = apply(&truth, [320.0, 240.0]);
            [r[0] + 0.5, r[1] - 0.5]
        }));
        let fit = super::fit(&noisy, false).unwrap();
        assert!(fit.max_mm > 0.05 && fit.max_mm < 0.8, "{}", fit.max_mm);
    }

    #[test]
    fn marks_that_rode_the_belt_go_back_to_where_they_were_pictured() {
        // A tilted camera upstream; the belt carries parts 0.98 robot mm per belt mm, at 30°
        // to robot X (a slanted belt, a slightly wrong encoder scale).
        let truth: Matrix = [
            [0.24, 0.015, -470.0],
            [0.01, -0.26, 65.0],
            [0.00012, 0.0002, 1.0],
        ];
        let way = [
            0.98 * 30f64.to_radians().cos(),
            0.98 * 30f64.to_radians().sin(),
        ];
        let corners = [[40.0, 30.0], [600.0, 50.0], [580.0, 440.0], [60.0, 420.0]];
        // Pictured at belt 100, then carried 400 mm (one mark 10 mm further: touched later).
        let points: Vec<_> = corners
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let run = 400.0 + 10.0 * i as f64;
                let at = apply(&truth, c);
                CalibrationPoint {
                    image: c,
                    robot: [at[0] + way[0] * run, at[1] + way[1] * run],
                    belt_image: Some(100.0),
                    belt_robot: Some(100.0 + run),
                    ..Default::default()
                }
            })
            .collect();
        let mut calibration = Calibration {
            points,
            ..Default::default()
        };
        // Without the second touch the belt's way is unknown: no fit.
        assert!(solved(calibration.clone()).fit.is_none());
        let first = calibration.points[0];
        calibration.again = Some(deltax_contract::TouchAgain {
            point: 0,
            robot: [
                first.robot[0] + way[0] * 60.0,
                first.robot[1] + way[1] * 60.0,
            ],
            belt: first.belt_robot.unwrap() + 60.0,
        });
        let fit = solved(calibration.clone()).fit.expect("a fit");
        assert_eq!(fit.kind, FitKind::Homography);
        let belt = fit.belt.expect("the belt's way");
        assert!(close(belt, way, 1e-9), "{belt:?}");
        for p in [[320.0, 240.0], [100.0, 400.0]] {
            assert!(
                close(apply(&fit.matrix, p), apply(&truth, p), 1e-5),
                "{p:?}"
            );
        }
        // A mark clicked but not touched yet waits: the fit stays as it was.
        let mut waiting = calibration.clone();
        waiting.points.push(CalibrationPoint {
            image: [320.0, 240.0],
            belt_image: Some(100.0),
            ..Default::default()
        });
        let with_waiting = solved(waiting).fit.expect("a fit");
        assert_eq!(with_waiting.residuals_mm.len(), 5);
        assert_eq!(with_waiting.residuals_mm[4], 0.0);
        assert!(close(with_waiting.belt.unwrap(), way, 1e-9));
        // A tool that did not follow the mark (touched again where it stood) gives no way.
        let mut stayed = calibration.clone();
        stayed.again.as_mut().unwrap().robot = first.robot;
        assert!(solved(stayed).fit.is_none());
        // A second touch too close to the first says nothing reliable.
        calibration.again.as_mut().unwrap().belt = first.belt_robot.unwrap() + 5.0;
        assert!(solved(calibration).fit.is_none());
    }

    #[test]
    fn points_on_one_line_fall_back_to_the_simple_mapping() {
        let points: Vec<_> = [100.0, 250.0, 400.0, 550.0]
            .iter()
            .map(|&u| point([u, 200.0], down([u, 200.0])))
            .collect();
        let fit = fit(&points, false).unwrap();
        assert_eq!(fit.kind, FitKind::Similarity);
        assert!(close(
            apply(&fit.matrix, [320.0, 400.0]),
            down([320.0, 400.0]),
            1e-6
        ));
        assert!(super::fit(&points[..1], false).is_none());
        let same = [point([5.0, 5.0], [1.0, 1.0]), point([5.0, 5.0], [2.0, 2.0])];
        assert!(super::fit(&same, false).is_none());
    }

    #[test]
    fn sizes_and_directions_follow_the_mapping() {
        let points = [
            point([100.0, 100.0], down([100.0, 100.0])),
            point([500.0, 380.0], down([500.0, 380.0])),
        ];
        let m = fit(&points, false).unwrap().matrix;
        assert!((length_mm(&m, [300.0, 200.0], 35.0, 80.0) - 20.0).abs() < 1e-6);
        // On screen the bar leans 20° counter-clockwise; the camera is turned 10° more.
        assert!((angle_robot(&m, [300.0, 200.0], 20.0) - 30.0).abs() < 1e-6);
        // A frame twice as big sees the same table.
        let big = for_scale(&m, 2.0);
        assert!(close(
            apply(&big, [600.0, 400.0]),
            apply(&m, [300.0, 200.0]),
            1e-9
        ));
        assert!((mm_per_px(&big, [600.0, 400.0]) - 0.125).abs() < 1e-9);
    }

    /// A board seen straight down at 0.25 mm per pixel on an 800 × 600 picture (picture y
    /// down, board y up), lying turned 25° in robot coordinates.
    /// Board mm → robot mm, or robot mm → picture pixel.
    type Map = Box<dyn Fn([f64; 2]) -> [f64; 2]>;

    fn tool_cell() -> (BoardCalibration, Map, Map) {
        let board = BoardCalibration {
            spec: deltax_contract::BoardSpec {
                cols: 3,
                rows: 3,
                square_mm: 20.0,
            },
            image_size: [800, 600],
            corners: Vec::new(),
            lens: [0.0, 0.0],
            matrix: [[0.25, 0.0, -80.0], [0.0, -0.25, 60.0], [0.0, 0.0, 1.0]],
            rms_mm: 0.02,
            max_mm: 0.04,
            mm_per_px: 0.25,
            coverage: 0.2,
            markers: 0,
        };
        let (c, s) = (25f64.to_radians().cos(), 25f64.to_radians().sin());
        let robot: Map =
            Box::new(move |b: [f64; 2]| [c * b[0] - s * b[1] - 200.0, s * b[0] + c * b[1] + 40.0]);
        let pixel: Map = Box::new(move |r: [f64; 2]| {
            let (x, y) = (r[0] + 200.0, r[1] - 40.0);
            let b = [c * x + s * y, -s * x + c * y];
            [(b[0] + 80.0) / 0.25, (60.0 - b[1]) / 0.25]
        });
        (board, robot, pixel)
    }

    #[test]
    fn a_tool_along_the_belt_places_the_camera_and_gives_the_belt_direction() {
        let (board, robot, pixel) = tool_cell();
        // The belt runs 28° in robot coordinates; the tool's P1 lies under the camera.
        let d = [28f64.to_radians().cos(), 28f64.to_radians().sin()];
        let across = [-d[1], d[0]];
        let start = robot([-40.0, -20.0]);
        let along = |o: f64, k: f64| {
            [
                start[0] + across[0] * o + d[0] * k,
                start[1] + across[1] * o + d[1] * k,
            ]
        };
        // Three placements across the belt; the robot's touches are off by a few tenths, the
        // clicks by a third of a pixel.
        let touch_errors = [[0.15, -0.1], [-0.2, 0.1], [0.05, 0.2]];
        let placements: Vec<ToolPlacement> = [-30.0, 0.0, 30.0]
            .iter()
            .zip(touch_errors)
            .map(|(&o, [e3, e4])| {
                let p3 = along(o, 150.0);
                let p4 = along(o, 200.0);
                let click = |p: [f64; 2]| {
                    let q = pixel(p);
                    [q[0] + 0.3, q[1] - 0.3]
                };
                ToolPlacement {
                    image: vec![click(along(o, 0.0)), click(along(o, 50.0))],
                    robot: vec![
                        [p3[0] + across[0] * e3, p3[1] + across[1] * e3],
                        [p4[0] + across[0] * e4, p4[1] + across[1] * e4],
                    ],
                    check: false,
                }
            })
            .collect();
        let calibration = solved(Calibration {
            board: Some(board.clone()),
            image_size: Some([800, 600]),
            tool: Some(ToolCalibration {
                gaps_mm: [50.0, 100.0, 50.0],
                placements,
            }),
            ..Calibration::default()
        });
        let fit = calibration.fit.clone().expect("a fit from the tool alone");
        assert_eq!(fit.kind, FitKind::Board);
        let tool = fit.tool.clone().expect("the tool's measures");
        let way = fit.belt.expect("the belt direction");
        assert_eq!(way, tool.direction);
        let off_deg = (d[0] * way[1] - d[1] * way[0]).asin().to_degrees();
        assert!(off_deg.abs() < 0.3, "belt direction off by {off_deg:.3}°");
        for p in &tool.placements {
            assert!((p.touched_mm.unwrap() - 50.0).abs() < 0.35, "{p:?}");
            assert!((p.seen_mm.unwrap() - 50.0).abs() < 0.2, "{p:?}");
            assert!(p.turn_deg.unwrap().abs() < 0.6, "{p:?}");
            assert!(p.error_mm.unwrap() < 0.5, "{p:?}");
        }
        assert!((fit.board_scale.unwrap() - 1.0).abs() < 0.01);
        // What matters for picking: a part seen anywhere under the camera, carried along the
        // belt direction found, comes where the belt really takes it.
        let mapping = mapping(&calibration).unwrap();
        let mut worst: f64 = 0.0;
        for o in [-40.0, -15.0, 0.0, 20.0, 40.0] {
            for k in [-10.0, 0.0, 25.0, 50.0] {
                let seen = mapping.apply(pixel(along(o, k)));
                for run in [150.0, 200.0, 260.0] {
                    let predicted = [seen[0] + way[0] * run, seen[1] + way[1] * run];
                    let truth = along(o, k + run);
                    worst = worst.max((predicted[0] - truth[0]).hypot(predicted[1] - truth[1]));
                }
            }
        }
        assert!(worst < 0.8, "a carried part is {worst:.2} mm off");
    }

    #[test]
    fn a_tool_needs_the_board_and_a_check_placement_only_measures() {
        let (board, robot, pixel) = tool_cell();
        let line = |o: f64| {
            let start = robot([-40.0, o]);
            let d = [25f64.to_radians().cos(), 25f64.to_radians().sin()];
            let at = |k: f64| [start[0] + d[0] * k, start[1] + d[1] * k];
            ToolPlacement {
                image: vec![pixel(at(0.0)), pixel(at(50.0))],
                robot: vec![at(150.0), at(200.0)],
                check: false,
            }
        };
        let tool = ToolCalibration {
            gaps_mm: [50.0, 100.0, 50.0],
            placements: vec![
                line(-20.0),
                ToolPlacement {
                    check: true,
                    ..line(20.0)
                },
                // Half done: P1 clicked only.
                ToolPlacement {
                    image: vec![[400.0, 300.0]],
                    robot: Vec::new(),
                    check: false,
                },
            ],
        };
        let without_board = solved(Calibration {
            image_size: Some([800, 600]),
            tool: Some(tool.clone()),
            ..Calibration::default()
        });
        assert!(without_board.fit.is_none());
        let fit = solved(Calibration {
            board: Some(board),
            image_size: Some([800, 600]),
            tool: Some(tool),
            ..Calibration::default()
        })
        .fit
        .expect("one placement is enough");
        assert!(fit.rms_mm < 1e-6, "{fit:?}");
        assert!(fit.check_max_mm.unwrap() < 1e-6, "{fit:?}");
        let tool = fit.tool.unwrap();
        assert_eq!(tool.placements.len(), 3);
        assert_eq!(tool.placements[2], ToolPlacementFit::default());
        assert!(tool.placements[1].error_mm.unwrap() < 1e-6);
    }
}
