//! Vision: cameras, jobs, parts and the camera → robot calibration.
//!
//! Mirrored 1:1 in `src/api/types.ts` (camelCase). All image coordinates are pixels of the
//! **raw camera image** (origin top-left, u right, v down). A job or a calibration records
//! the image size it was made at; a frame of another size is scaled to it, so changing the
//! region or the resolution never invalidates a calibration.
//!
//! OWNER: lead (contract).

use crate::DeviceId;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum CameraKind {
    /// A camera the operating system lists (USB, built-in).
    #[default]
    Usb,
    /// The built-in practice scene: parts on a table, no hardware.
    Simulated,
    /// A saved picture (`file:<path>`).
    File,
    /// The pictures of a folder, one after the other (`folder:<path>`).
    Folder,
    /// An industrial camera: GigE Vision (`gige:<serial>`) or USB3 Vision (`u3v:<serial>`).
    Industrial,
    /// A 3D camera asked over the network (`3d:<address>`).
    Network,
}

impl CameraKind {
    /// What a camera's id says it is, and the id without its prefix. The only reader of the
    /// prefixes; an id without one is a camera the operating system names.
    pub fn of(id: &str) -> (CameraKind, &str) {
        let Some((prefix, rest)) = id.split_once(':') else {
            let practice = id == "sim";
            return (if practice { Self::Simulated } else { Self::Usb }, id);
        };
        match prefix {
            "usb" => (Self::Usb, rest),
            "sim" => (Self::Simulated, rest),
            // A depth picture is a file too.
            "file" | "depth" => (Self::File, rest),
            "folder" => (Self::Folder, rest),
            "gige" | "u3v" => (Self::Industrial, rest),
            "3d" => (Self::Network, rest),
            _ => (Self::Usb, id),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CameraInfo {
    /// Stable id: `usb:<name>`, `sim`, `file:<path>`, `folder:<path>`, `gige:<serial>`,
    /// `u3v:<serial>`.
    pub id: String,
    pub name: String,
    pub kind: CameraKind,
    /// An industrial camera's address: its IPv4 address (GigE), or `USB`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// A GigE camera whose address is outside the network of the computer's card that found
    /// it: that network (`192.168.1.10/24`). It cannot be opened until it gets an address
    /// there ([`CameraInfo::address`] says which it has now).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_network: Option<String>,
    /// The exposure an industrial camera takes, µs `[min, max]`: read when the camera was
    /// last opened, absent before that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure_range: Option<[f64; 2]>,
    /// The gain it takes, in its own unit `[min, max]`; as `exposure_range`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain_range: Option<[f64; 2]>,
    /// Not found now: listed only because a job uses it (unplugged, or another camera is
    /// plugged in in its place).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
    /// A folder of pictures: the one it shows now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<FolderPlace>,
}

/// The picture a folder camera shows now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FolderPlace {
    /// Its place among the folder's pictures, from 0.
    pub at: usize,
    /// How many pictures the folder holds (png, jpg, jpeg, bmp).
    pub count: usize,
    /// Its file name; empty when the folder holds none.
    pub name: String,
}

/// What the app sets on an industrial camera each time it opens it. `None` leaves the
/// camera's own value. Automatic exposure and gain are turned off for a value given.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CameraSettings {
    /// `CameraInfo::id`.
    pub camera: String,
    /// Exposure time, µs.
    #[serde(default)]
    pub exposure_us: Option<f64>,
    /// Gain, in the camera's unit (dB on most cameras).
    #[serde(default)]
    pub gain: Option<f64>,
    /// Each picture merged from three exposures (a quarter, the one set, four times it), for
    /// scenes with burnt-out and dark areas. Needs an exposure; three times slower.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hdr: bool,
    /// A practice camera: where it truly hangs in the practice hall (its picture's own
    /// coordinates turned and moved by this). `None`: over the hall's origin, unturned. The
    /// practice world draws the hall from here; calibrations say what the app believes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim_place: Option<crate::types::SimPlace>,
    /// The practice table or belt: which of the project's practice parts it carries.
    /// `None`: the parts built into the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim_parts: Option<PracticeLayout>,
    /// The practice belt: how fast it runs, mm/s, while its job names no encoder. `None`: 30.
    /// Its job is not told, as with a real belt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim_speed: Option<f64>,
}

impl CameraSettings {
    /// Nothing is set: there is nothing to keep.
    pub fn is_empty(&self) -> bool {
        self.exposure_us.is_none()
            && self.gain.is_none()
            && !self.hdr
            && self.sim_place.is_none()
            && self.sim_parts.is_none()
            && self.sim_speed.is_none()
    }
}

/// A practice part made from a 3D file the user uploaded: a part of their own product, for
/// the practice table and belt. Its file is `objects/<id>.glb` in the project folder.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PracticePart {
    /// Unique in the project; also the file's name.
    pub id: String,
    pub name: String,
    /// Length (along its direction), width and height as read from the file, mm.
    #[serde(default)]
    pub size: [f64; 3],
    #[serde(default)]
    pub triangles: u32,
    /// The file has a texture (else its materials' colours are drawn).
    #[serde(default)]
    pub textured: bool,
    /// Why the part cannot be drawn now (its file is missing or damaged). Worked out when
    /// the project opens; not saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// One practice part on a practice ground, and how many of it come in turn.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PracticeShare {
    /// `PracticePart::id`.
    pub part: String,
    /// How many of this part come in each round (1 to 20).
    pub share: u32,
}

/// What a practice ground carries instead of the parts built into the app.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PracticeLayout {
    /// The parts, in the order they come.
    pub parts: Vec<PracticeShare>,
    /// The belt: belt run from one part to the next, mm (10 to 2000).
    #[serde(default = "PracticeLayout::default_spacing")]
    pub spacing_mm: f64,
    /// Each part lies turned at random (else along the belt, or the table's X).
    #[serde(default)]
    pub turned: bool,
    /// The table: how many parts lie on it (1 to 40).
    #[serde(default = "PracticeLayout::default_count")]
    pub count: u32,
}

impl PracticeLayout {
    pub const SPACING_MM: std::ops::RangeInclusive<f64> = 10.0..=2000.0;
    pub const COUNT: std::ops::RangeInclusive<u32> = 1..=40;
    pub const SHARE: std::ops::RangeInclusive<u32> = 1..=20;

    pub fn default_spacing() -> f64 {
        75.0
    }

    pub fn default_count() -> u32 {
        8
    }
}

/// One pair "this pixel is this robot position".
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationPoint {
    /// Pixel in the raw image.
    pub image: [f64; 2],
    /// Robot X, Y in mm.
    pub robot: [f64; 2],
    /// A check point is not used for the fit: it only measures the error.
    #[serde(default)]
    pub check: bool,
    /// For a mark that rode the belt from the camera to the robot: how far the belt had run
    /// (belt mm, as the vision job follows it) when the picture was taken…
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub belt_image: Option<f64>,
    /// …and when the robot touched the mark. With both, `robot` is where the mark was when
    /// touched; [`Calibration::again`] gives the way the belt carries it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub belt_robot: Option<f64>,
}

/// A straight tool with 4 marks in a row, P1 … P4, laid on the belt along its run: P1 and P2
/// under the camera, P3 and P4 where the robot reaches (the belt carries parts from P1 towards
/// P4). The robot touches P3 and P4, which gives the line and the belt's direction; where P1
/// and P2 are in robot coordinates follows from the gaps. Lay it 2 or 3 times across the
/// belt (more placements, a better turn); a placement marked `check` only measures.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolCalibration {
    /// Gaps P1–P2, P2–P3, P3–P4, mm (centre to centre, measured on the tool).
    pub gaps_mm: [f64; 3],
    #[serde(default)]
    pub placements: Vec<ToolPlacement>,
}

impl Default for ToolCalibration {
    fn default() -> Self {
        Self {
            gaps_mm: [50.0, 100.0, 50.0],
            placements: Vec::new(),
        }
    }
}

/// One placement of the tool. Each list fills in order as the marks are taken.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolPlacement {
    /// P1 then P2 clicked on a picture, pixels of the raw image (`Calibration::image_size`).
    #[serde(default)]
    pub image: Vec<[f64; 2]>,
    /// P3 then P4 touched with the robot, robot X, Y mm.
    #[serde(default)]
    pub robot: Vec<[f64; 2]>,
    /// Only measures the error, is not used for the fit.
    #[serde(default)]
    pub check: bool,
}

/// What the tool placements measured.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolFit {
    /// The belt's direction in robot coordinates, from the touches of P3 and P4 (unit);
    /// `[0, 0]` while no placement is complete.
    pub direction: [f64; 2],
    /// One per placement, in order (`None` fields for a placement not complete).
    pub placements: Vec<ToolPlacementFit>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolPlacementFit {
    /// P3–P4 as the robot touched them, mm: should be the gap typed.
    pub touched_mm: Option<f64>,
    /// P1–P2 as the camera sees them on the board, mm: should be the gap typed.
    pub seen_mm: Option<f64>,
    /// How far this placement's line turns from the belt direction, degrees.
    pub turn_deg: Option<f64>,
    /// Largest error of P1 and P2 after the fit, mm.
    pub error_mm: Option<f64>,
}

/// One mark touched a second time after the belt carried it further: how the belt moves in
/// robot coordinates.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TouchAgain {
    /// Index in [`Calibration::points`] of the mark (touched first at its `robot`,
    /// `belt_robot`).
    pub point: usize,
    /// Where it was the second time, robot mm.
    pub robot: [f64; 2],
    /// How far the belt had run then, belt mm.
    pub belt: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum FitKind {
    /// 2 points: rotation, one scale, shift.
    #[default]
    Similarity,
    /// 3 points: adds skew and separate scales.
    Affine,
    /// 4 points or more: a tilted camera (plane to plane).
    Homography,
    /// A chessboard maps the camera onto the table (lens included); 2 points or more place
    /// the table in robot coordinates (turn, scale, shift).
    Board,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationFit {
    pub kind: FitKind,
    /// Row-major 3×3: `[x, y, 1]ᵀ ∝ M · [u, v, 1]ᵀ`, pixels to mm.
    pub matrix: [[f64; 3]; 3],
    /// Root mean square error of the points used for the fit, mm.
    pub rms_mm: f64,
    /// Largest error among the points used for the fit, mm.
    pub max_mm: f64,
    /// Error of every point (same order as `Calibration::points`), mm.
    pub residuals_mm: Vec<f64>,
    /// Largest error among the check points; `None` without check points.
    pub check_max_mm: Option<f64>,
    /// Size of one pixel in the middle of the points, mm.
    pub mm_per_px: f64,
    /// Lens distortion `[k1, k2]` the matrix expects removed first (from the chessboard).
    #[serde(default)]
    pub lens: Option<[f64; 2]>,
    /// With a chessboard: robot mm per board mm. Far from 1, the square size typed is wrong
    /// or the printer scaled the board.
    #[serde(default)]
    pub board_scale: Option<f64>,
    /// With marks that rode the belt: robot mm per belt mm, the way the belt carries parts
    /// (its direction, and a length near 1). The matrix gives where a part was when its
    /// picture was taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub belt: Option<[f64; 2]>,
    /// With a tool laid along the belt: what its placements measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<ToolFit>,
}

/// A printed chessboard: `cols` × `rows` inner corners (where four squares meet). To find
/// one, `cols` and `rows` may both be 0: the corners are then counted in the picture, and
/// the board found says how many there are.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BoardSpec {
    pub cols: u32,
    pub rows: u32,
    /// Side of one square as printed, mm (measure it).
    pub square_mm: f64,
}

/// The camera mapped onto the table by one picture of a chessboard lying on it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BoardCalibration {
    pub spec: BoardSpec,
    /// Size of the picture the board was found in.
    pub image_size: [u32; 2],
    /// Inner corners in that picture, row by row, pixels.
    pub corners: Vec<[f64; 2]>,
    /// Radial lens distortion `[k1, k2]` about the picture centre.
    pub lens: [f64; 2],
    /// Ideal (undistorted) pixels → board mm.
    pub matrix: [[f64; 3]; 3],
    /// Corner errors after the fit, mm.
    pub rms_mm: f64,
    pub max_mm: f64,
    /// Size of one pixel at the board centre, mm.
    pub mm_per_px: f64,
    /// Share of the picture diagonal the board spans (small boards cannot measure the lens).
    pub coverage: f64,
    /// Markers read on a Delta X calibration sheet (a ChArUco board); 0 on a plain
    /// chessboard.
    #[serde(default)]
    pub markers: u32,
}

/// The camera → robot mapping of one camera. Belongs to the camera, shared by every job.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Calibration {
    #[serde(default)]
    pub points: Vec<CalibrationPoint>,
    /// Only matters with exactly 2 points, which cannot tell a mirror image apart. `false`:
    /// the camera looks down at the table (the usual case).
    #[serde(default)]
    pub mirrored: bool,
    /// The robot whose coordinates the points are in.
    #[serde(default)]
    pub robot: Option<DeviceId>,
    /// Size of the raw image the points were taken on.
    #[serde(default)]
    pub image_size: Option<[u32; 2]>,
    /// The chessboard that maps the camera onto the table. With it, `points` are only the
    /// 2 or more marks that place the table in robot coordinates.
    #[serde(default)]
    pub board: Option<BoardCalibration>,
    /// For marks that rode the belt (a camera the robot cannot reach): one of them touched
    /// again further along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again: Option<TouchAgain>,
    /// For a camera upstream of the robot over a belt that stands still while calibrating: a
    /// straight tool laid along the belt carries 4 marks, 2 seen by the camera, 2 touched by
    /// the robot. Needs `board`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<ToolCalibration>,
    /// Worked out by the core from `points` (and `board`); `None` with fewer than 2 fit points.
    #[serde(default)]
    pub fit: Option<CalibrationFit>,
    #[serde(default)]
    pub updated_ms: Option<u64>,
    /// The camera rides on the robot (`robot`), looking down: where the robot stood (X, Y, Z,
    /// mm) when the calibration's picture was taken. A picture taken with the robot elsewhere
    /// at the same Z gives parts moved by as much as the robot moved. `None`: a fixed camera.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_arm: Option<[f64; 3]>,
    /// Goes up with every change; given by the core. A save sends the revision it started
    /// from and is refused (`Conflict`) when someone else saved meanwhile. 0: never saved.
    #[serde(default)]
    pub revision: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CameraSetup {
    /// `CameraInfo::id`.
    pub camera: String,
    pub calibration: Calibration,
}

/// How a part is told apart from the background.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Finder {
    /// By colour. Hue in degrees (0–360), the rest 0–1.
    #[serde(rename_all = "camelCase")]
    Color {
        hue: f64,
        hue_tolerance: f64,
        saturation_min: f64,
        value_min: f64,
    },
    /// By brightness (0–1): brighter, or darker, than the threshold.
    #[serde(rename_all = "camelCase")]
    Brightness { brighter: bool, threshold: f64 },
    /// By its outline: the edges of the sample it was taught with (`VisionPart::model`),
    /// looked for turned any way, whatever its colour or the light. `min_score` (0–1): the
    /// share of the outline that must be seen for a part to count.
    #[serde(rename_all = "camelCase")]
    Shape { min_score: f64 },
    /// A printed code of one of `kinds`, read with its text: QR codes, Data Matrix and
    /// barcodes, turned any way. The part's size and tolerance are not used.
    #[serde(rename_all = "camelCase")]
    Code { kinds: CodeSet },
    /// A line of printed text (a lot number, a date, a serial), read with the font taught
    /// on samples (`VisionPart::font`), turned any way. `format`: `9` a digit, `A` a
    /// letter, `*` any character, a space a space, `\` before a character that character,
    /// any other character itself; empty: any line of taught characters. `min_score`
    /// (0–1): how much each character must look like its taught one.
    #[serde(rename_all = "camelCase")]
    Text { format: String, min_score: f64 },
    /// On top of the pile in a bin, by the size of its top (`size_mm`, `tolerance`): the
    /// parts of a job with a `bin`, seen by a depth camera.
    Top,
    /// By the job's external detector: the objects it reports with this `type` (the
    /// detector's own class number, e.g. a YOLO class). Only in a job with a `detector`.
    External {
        #[serde(rename = "type")]
        class: i32,
    },
}

/// The printed codes a job can read.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum CodeKind {
    Qr,
    DataMatrix,
    Code128,
    /// EAN-13; also UPC-A when that is not asked for on its own.
    Ean13,
    /// UPC-A: the EAN-13 codes that start with 0, given as 12 digits.
    UpcA,
    Code39,
}

impl CodeKind {
    /// Every kind, in the order the app lists them.
    pub const ALL: [CodeKind; 6] = [
        CodeKind::Qr,
        CodeKind::DataMatrix,
        CodeKind::Code128,
        CodeKind::Ean13,
        CodeKind::UpcA,
        CodeKind::Code39,
    ];

    /// The name programs see (`#VisionItems.P.Code`).
    pub fn name(self) -> &'static str {
        match self {
            CodeKind::Qr => "QR",
            CodeKind::DataMatrix => "DataMatrix",
            CodeKind::Code128 => "Code128",
            CodeKind::Ean13 => "EAN13",
            CodeKind::UpcA => "UPCA",
            CodeKind::Code39 => "Code39",
        }
    }
}

/// A set of code kinds, written as a list (`["qr", "code128"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CodeSet(u8);

impl CodeSet {
    pub fn of(kinds: &[CodeKind]) -> Self {
        Self(kinds.iter().fold(0, |acc, &k| acc | 1 << k as u8))
    }

    pub fn contains(self, kind: CodeKind) -> bool {
        self.0 & (1 << kind as u8) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The kinds, in the order of `CodeKind::ALL`.
    pub fn kinds(self) -> Vec<CodeKind> {
        CodeKind::ALL
            .into_iter()
            .filter(|&k| self.contains(k))
            .collect()
    }
}

impl Serialize for CodeSet {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.kinds().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for CodeSet {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::of(&Vec::<CodeKind>::deserialize(deserializer)?))
    }
}

impl Default for Finder {
    fn default() -> Self {
        Finder::Brightness {
            brighter: true,
            threshold: 0.5,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PartShape {
    #[default]
    Any,
    /// Only round blobs count.
    Circle,
    /// An elongated colour blob with one white print near its positive end.
    Marked,
}

/// One thing to find.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VisionPart {
    /// Number programs see as `Type`. Unique in a job, never reused for another part.
    pub id: u32,
    pub name: String,
    /// Colour of its outline on the image, `#rrggbb`.
    pub color: String,
    pub finder: Finder,
    #[serde(default)]
    pub shape: PartShape,
    /// Short side, pixels of the image the job was taught on (`VisionJob::image_size`).
    pub width: f64,
    /// Long side, pixels.
    pub length: f64,
    /// Allowed difference in size, 0.3 = ±30 %.
    pub tolerance: f64,
    /// Short and long side in mm, when it was taught on a calibrated camera: sizes are then
    /// compared in mm (a tilted camera sees far parts smaller).
    #[serde(default)]
    pub size_mm: Option<[f64; 2]>,
    /// Where the sample was when the part was taught. A part taught before the camera was
    /// calibrated has its size measured in mm there once it is. `None` for parts taught
    /// before this was kept: those stay in pixels until taught again.
    #[serde(default)]
    pub taught_at: Option<TaughtAt>,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// The outline of a part found by its shape (`Finder::Shape`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ShapeModel>,
    /// What is checked on every part of this kind found: each part then passes or fails.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<PartCheck>,
    /// The characters taught for a part found as text (`Finder::Text`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<TextFont>,
    /// Kinds that look alike, all found as this part, told apart by examples the user named
    /// (`FoundPart::kind`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<PartKinds>,
}

/// The kinds a part is sorted into, learned in the app from examples.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PartKinds {
    /// The kinds' names, in the order they are shown.
    pub names: Vec<String>,
    /// The examples: parts found on pictures and named.
    #[serde(default)]
    pub samples: Vec<KindSample>,
    /// The examples measured against each other; `None` until trained after the last
    /// change: parts are then given no kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trained: Option<KindModel>,
    /// The share of the nearest examples that must agree for a part to be given their kind,
    /// 0.5 to 1; below it the part is unclear.
    #[serde(default = "two_thirds")]
    pub min_agree: f64,
}

fn two_thirds() -> f64 {
    0.66
}

/// One named example: what the part looked like (the same however it lay turned).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct KindSample {
    pub kind: String,
    pub features: Vec<f32>,
}

/// What training measured.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct KindModel {
    /// The middle of the examples' descriptions, and how each number is weighed (all alike:
    /// every number is a share of the part's brightness).
    pub mean: Vec<f32>,
    pub scale: Vec<f32>,
    /// How far an example usually is from the nearest of its own kind.
    pub usual: f64,
    /// The share of the examples the others put in another kind, each left out in turn.
    pub error: f64,
    /// How many examples it was trained on.
    pub samples: u32,
    pub trained_ms: u64,
}

/// The characters a text part was taught, each from a sample.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TextFont {
    /// Height of a line of capitals, pixels of the image the job was taught on.
    pub height: f64,
    /// The ink is darker than the label.
    pub dark: bool,
    pub glyphs: Vec<TextGlyph>,
}

/// One character's picture.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TextGlyph {
    /// The character.
    pub ch: String,
    /// Its picture, 12 × 16 cells row by row, each a darkness 0–f.
    pub cells: String,
}

/// One thing checked on every part of a kind. Positions are pixels of the part's sample
/// (`ShapeModel::sample`): each part found is turned onto its sample before it is measured.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PartCheck {
    /// Unique among the part's checks, never reused.
    pub id: u32,
    /// Shown on the picture and to programs (`#VisionLists.<list>.<n>.Checks.<name>`).
    pub name: String,
    pub kind: CheckKind,
    /// Smallest and largest value that passes; `None`: no limit on that side.
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// What a check measures. Lengths are in mm on a calibrated camera, else in pixels of the
/// frame.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CheckKind {
    /// The short side of a part found by colour or brightness.
    Width,
    /// The long side of a part found by colour or brightness.
    Length,
    /// From the first to the last edge met along a line drawn across the part, sample
    /// pixels.
    Distance { from: [f64; 2], to: [f64; 2] },
    /// The diameter of a round hole or boss inside an area of the sample. Its centre must
    /// lie within `max_offset` of where it is on the sample.
    #[serde(rename_all = "camelCase")]
    Circle {
        area: VisionRegion,
        #[serde(default)]
        max_offset: Option<f64>,
    },
    /// How much an area looks like it does on the good sample, 0–100 %: something there
    /// or missing (a screw, a label, a print).
    Present { area: VisionRegion },
    /// Spots that differ from the good sample (a scratch, a chip, a stain): the value is
    /// the area of the largest, mm² (pixels² without a calibration). `threshold`: grey levels
    /// a pixel must differ by to count. `area`: where to look; `None`: the whole part.
    Compare {
        #[serde(default)]
        area: Option<VisionRegion>,
        #[serde(default = "spot_threshold")]
        threshold: f64,
    },
    /// Spots outside the way good parts vary (a scratch, a chip, a stain), learned from
    /// several good parts: the value is the area of the largest, mm² (pixels² without a
    /// calibration). A pixel counts when it is further from the good parts' mean than
    /// `tolerance` times their spread there. `area`: where to look; `None`: the whole part.
    /// `look`: what was learned; `None` until a good part has been learned.
    Learned {
        #[serde(default)]
        area: Option<VisionRegion>,
        #[serde(default = "learned_tolerance")]
        tolerance: f64,
        #[serde(default)]
        look: Option<LearnedLook>,
    },
}

fn spot_threshold() -> f64 {
    40.0
}

fn learned_tolerance() -> f64 {
    5.0
}

/// How good parts look, learned one part at a time on the part's sample: at each sample
/// pixel the mean brightness of the good parts and how much it varies between them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LearnedLook {
    /// How many good parts were learned.
    pub parts: u32,
    /// The mean, a grey PNG of the sample's size, base64.
    pub mean: String,
    /// The spread (standard deviation), a grey PNG, base64: a quarter of a grey level a step.
    pub spread: String,
}

/// The name a check's value has in a program (`#VisionLists.<list>.<n>.Checks.<key>`): its
/// name with every character a variable name cannot hold made `_`.
pub fn check_key(name: &str) -> String {
    let key: String = name
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if key.starts_with(|c: char| c.is_ascii_digit()) {
        format!("_{key}")
    } else {
        key
    }
}

/// The unit of a check's value.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CheckUnit {
    Mm,
    Px,
    Percent,
    Mm2,
    Px2,
}

/// Why a check failed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CheckFail {
    /// Below its smallest value.
    Low,
    /// Above its largest value.
    High,
    /// Nothing to measure was found there (no edge, no circle).
    NotFound,
    /// The circle is too far from where it is on the sample.
    Moved,
    /// No good part has been learned yet (two at least).
    NotLearned,
}

/// The outcome of one check on one part.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    /// `PartCheck::id`.
    pub check: u32,
    pub name: String,
    /// `None` when nothing could be measured (`fail` is then `notFound`).
    #[serde(default)]
    pub value: Option<f64>,
    pub unit: CheckUnit,
    #[serde(default)]
    pub fail: Option<CheckFail>,
    /// What to draw, frame pixels: the two edges of a distance, the centre of a circle, the
    /// four corners of an area.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<[f64; 2]>,
    /// Radius of a circle found, frame pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// Spots that differ, frame pixels: centre and radius of each, largest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spots: Vec<[f64; 3]>,
}

/// The outline a part found by its shape was taught with: the sample itself, so the outline
/// can be worked out again at any size, and what of it counts.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ShapeModel {
    /// The sample as it was taught: a grey PNG, base64. A little larger than the box drawn.
    pub sample: String,
    /// Size of one sample pixel in pixels of the job's image (`VisionJob::image_size`): 1,
    /// or more when a large sample was kept smaller.
    pub pixel: f64,
    /// The box drawn around the part, sample pixels: only edges inside it are the outline.
    pub area: VisionRegion,
    /// Areas of the sample whose edges are left out (a neighbour, a mark on the table),
    /// sample pixels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore: Vec<VisionRegion>,
    /// Edges weaker than this are not part of the outline: grey levels across the edge.
    pub contrast: f64,
    /// The part's position: the middle of the box around its outline, sample pixels.
    pub centre: [f64; 2],
    /// Direction of the sample's long side, degrees (−90, 90], counter-clockwise on screen.
    /// A part found lying as the sample did has this angle; turned, the angle turns with it.
    pub angle: f64,
    /// How many times in one turn the part looks the same: 1 (front and back differ), 2
    /// (the same after half a turn), 4 (after a quarter turn), 0 (round: no direction).
    pub turns: u32,
    /// Where the robot picks the part, sample pixels: turned with each part found, it is the
    /// part's position. `None`: the middle of the box (`centre`), as for a round part,
    /// whose pick point always is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<[f64; 2]>,
}

fn yes() -> bool {
    true
}

/// The taught sample: its centre in pixels of `VisionJob::image_size`, and the direction of
/// its long side (degrees, counter-clockwise on screen, like `FoundPart::angle`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaughtAt {
    pub u: f64,
    pub v: f64,
    pub angle: f64,
}

/// The part of the image that is looked at, pixels of `VisionJob::image_size`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VisionRegion {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PickOrder {
    /// Closest to the robot's centre (X0 Y0) first.
    #[default]
    NearestRobot,
    /// Smallest robot X first.
    ByX,
    /// Smallest robot Y first.
    ByY,
    /// Biggest first.
    Largest,
    /// Highest first (a bin: the top of the pile first).
    Highest,
    /// On a conveyor: the part furthest along the belt first, the one that leaves soonest.
    FirstToLeave,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JobOutput {
    /// Name of the list programs read: `#VisionLists.<list>.Count`, `.0.X`…
    pub list: String,
    #[serde(default)]
    pub order: PickOrder,
    /// At most this many parts per picture.
    #[serde(default)]
    pub max_parts: Option<u32>,
    /// Keep the picture of each failed part a program writes down (`logPart`) in a run.
    #[serde(default)]
    pub keep_failed: bool,
}

impl Default for JobOutput {
    fn default() -> Self {
        Self {
            list: "Parts".to_string(),
            order: PickOrder::default(),
            max_parts: None,
            keep_failed: false,
        }
    }
}

/// One complete piece of vision work: which picture, what to find, where the result goes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VisionJob {
    /// Empty when asking the core to create it.
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// `CameraInfo::id`.
    #[serde(default)]
    pub camera: Option<String>,
    /// Size of the raw image the region and the part sizes are in.
    #[serde(default)]
    pub image_size: Option<[u32; 2]>,
    #[serde(default)]
    pub region: Option<VisionRegion>,
    #[serde(default)]
    pub parts: Vec<VisionPart>,
    #[serde(default)]
    pub output: JobOutput,
    /// The parts ride on a conveyor: each picture lists only parts not listed before, with
    /// the moment it was taken so a robot can follow them (`SYNC … AT`).
    #[serde(default)]
    pub belt: Option<Belt>,
    /// Who finds the parts. `None`: the app itself, by colour or brightness. A job uses one
    /// way only: with a detector every part is `Finder::External`, without one none is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detector: Option<Detector>,
    /// How the parts are lit: glossy parts, clear parts on a backlight.
    #[serde(default, skip_serializing_if = "Light::is_plain")]
    pub light: Light,
    /// The parts lie in a bin, seen by a depth camera: the bin, the tool and the camera's
    /// place on the robot. Its parts are `Finder::Top`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bin: Option<BinPick>,
    /// Cameras besides `camera` that look at other parts of the same area (a wide belt, a
    /// large table), each calibrated: a picture of the job is one of each, and a part two of
    /// them see is listed once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more_cameras: Vec<String>,
    /// Goes up with every change; given by the core. A save sends the revision it started
    /// from and is refused (`Conflict`) when someone else saved meanwhile. 0: never saved.
    #[serde(default)]
    pub revision: u64,
}

impl VisionJob {
    /// Whether `next` differs from this job only in how its parts are found and checked:
    /// what may change while a program runs. Its camera, belt, names, outlines, kinds and
    /// pick points stay, and so does any field added later. Where the belt is drawn may
    /// change too: no program reads it.
    pub fn only_tuned(&self, next: &VisionJob) -> bool {
        let mut same = self.clone();
        same.revision = next.revision;
        same.image_size = next.image_size;
        same.region = next.region;
        same.light = next.light;
        if let (Some(a), Some(b)) = (&mut same.belt, &next.belt) {
            a.drawn = b.drawn;
        }
        same.output.order = next.output.order;
        same.output.max_parts = next.output.max_parts;
        same.output.keep_failed = next.output.keep_failed;
        if let (Some(Detector::External(a)), Some(Detector::External(b))) =
            (&mut same.detector, &next.detector)
        {
            a.min_confidence = b.min_confidence;
            a.timeout_ms = b.timeout_ms;
            a.max_image_width = b.max_image_width;
        }
        for (a, b) in same.parts.iter_mut().zip(&next.parts) {
            a.color = b.color.clone();
            let same_way = match (&a.finder, &b.finder) {
                (Finder::External { class: x }, Finder::External { class: y }) => x == y,
                (x, y) => std::mem::discriminant(x) == std::mem::discriminant(y),
            };
            if same_way {
                a.finder = b.finder.clone();
            }
            a.tolerance = b.tolerance;
            a.width = b.width;
            a.length = b.length;
            a.size_mm = b.size_mm;
            a.taught_at = b.taught_at;
            a.enabled = b.enabled;
            a.font = b.font.clone();
            // Programs read `Checks.<name>`: the checks there are, and their names, stay.
            let listed = |checks: &[PartCheck]| -> Vec<(u32, String, bool)> {
                checks
                    .iter()
                    .map(|c| (c.id, c.name.clone(), c.enabled))
                    .collect()
            };
            if listed(&a.checks) == listed(&b.checks) {
                a.checks = b.checks.clone();
            }
            if let (Some(x), Some(y)) = (&mut a.kinds, &b.kinds) {
                x.min_agree = y.min_agree;
            }
        }
        same == *next
    }
}

/// Picking from a bin with a depth camera, robot mm.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct BinPick {
    /// The inside of the bin: its middle, its size across (`width`) and along (`length`,
    /// in the direction `angle`, degrees from robot X), its floor and the top of its walls.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub length: f64,
    pub angle: f64,
    pub floor_z: f64,
    pub top_z: f64,
    /// Radius of what goes into the bin around the pick point (a suction cup, gripper
    /// fingers), and how far it keeps from the walls and from higher parts.
    pub tool_radius: f64,
    pub clearance: f64,
    /// A height difference this large separates two parts.
    pub step: f64,
    /// The most a part's top may be tilted from level for the tool to take it, degrees;
    /// `None`: any tilt.
    pub max_tilt: Option<f64>,
    /// The lens of a depth picture file (`depth:` cameras); a 3D camera's program sends it
    /// with each picture.
    pub lens: Option<DepthLens>,
    /// Points touched with the tool: where the camera saw each and where the tool was.
    pub points: Vec<DepthPoint>,
    /// Where the camera sits on the robot, fitted from `points` when they are saved.
    pub fit: Option<DepthFit>,
}

impl Default for BinPick {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            length: 300.0,
            angle: 0.0,
            floor_z: -400.0,
            top_z: -340.0,
            tool_radius: 8.0,
            clearance: 3.0,
            step: 5.0,
            max_tilt: None,
            lens: None,
            points: Vec::new(),
            fit: None,
        }
    }
}

/// How a depth camera's pixels become rays: focal lengths and centre in pixels, and the mm in
/// one unit of a depth picture.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DepthLens {
    pub fx: f64,
    pub fy: f64,
    pub cx: f64,
    pub cy: f64,
    #[serde(default = "one")]
    pub mm_per_unit: f64,
}

/// One point touched to calibrate a depth camera.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DepthPoint {
    /// The pixel it was seen at, and the camera point there, mm.
    pub pixel: [f64; 2],
    pub camera: [f64; 3],
    /// The tool's position when it touched it, robot mm.
    pub robot: [f64; 3],
}

/// The depth camera's place: robot = rotation × camera + translation (mm), and how far the
/// points touched are from it on average.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DepthFit {
    pub rotation: [[f64; 3]; 3],
    pub translation: [f64; 3],
    pub rms_mm: f64,
}

/// How the parts of a job are lit.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Light {
    /// Glossy parts: a small burnt-out spot (a reflection, smaller than a quarter of the
    /// smallest part) is filled in from what surrounds it before parts are looked for.
    #[serde(default)]
    pub glare: bool,
    /// Clear parts on a backlight: what a part found by colour or brightness encloses (the
    /// light through a clear part inside its dark rim) is part of it.
    #[serde(default)]
    pub backlight: bool,
}

impl Light {
    pub fn is_plain(&self) -> bool {
        *self == Light::default()
    }
}

/// A program outside the app that finds the parts (Python + YOLO, OpenCV, C#…).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Detector {
    /// A small web server (the Delta X Detector API): the app sends the picture of the job's
    /// region (`POST /detect`, a JPEG), the detector answers with the objects on it in pixels
    /// of that picture (JSON). `GET /info` gives its name and object types.
    External(ExternalDetector),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExternalDetector {
    /// Longest wait for the answer to one picture, ms. Longer: `detect` fails, like a camera
    /// that gives no picture.
    #[serde(default = "detector_timeout")]
    pub timeout_ms: u32,
    /// Objects reported less sure than this (0–1) are left out.
    #[serde(default = "detector_confidence")]
    pub min_confidence: f64,
    /// Pictures wider than this are scaled down before they are sent (the answer is scaled
    /// back). `None`: sent as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_image_width: Option<u32>,
    /// Where the detector answers: `http://host:port`, a path may follow
    /// (`http://192.168.1.50:8000/yolo`). `None`: on this computer, at the port the app gives
    /// the command it starts (`start`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// How the app starts the detector itself. `None`: the operator starts it (or it runs on
    /// another computer, at `url`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<DetectorStart>,
    /// The finder of an installed plugin (its helper program, `PluginHelper::finder`), by
    /// plugin id: the app asks it where the plugin's helper answers, and `url` and `start`
    /// are not used. Its answers are checked like a detector's, and a part that lies out of
    /// every robot's reach is left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
}

impl Default for ExternalDetector {
    fn default() -> Self {
        Self {
            timeout_ms: detector_timeout(),
            min_confidence: detector_confidence(),
            max_image_width: None,
            url: None,
            start: None,
            plugin: None,
        }
    }
}

fn detector_timeout() -> u32 {
    2000
}

fn detector_confidence() -> f64 {
    0.5
}

/// A command the app runs to start an external detector. `{host}` and `{port}` in `args` and
/// in `env` become the address it must answer at: `127.0.0.1` and a free port the app picks
/// (the port of `url` when the job has one). Runs only once the operator allowed it on this
/// computer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DetectorStart {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Working folder, relative to the project folder. `None`: the project folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub env: std::collections::BTreeMap<String, String>,
}

/// How the parts of a job move.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Belt {
    /// Belt velocity in robot coordinates, mm/s (X, Y). With an encoder only its direction
    /// counts: the encoder says how far and how fast the belt runs.
    pub velocity: [f64; 2],
    /// The encoder (device id) on this belt, reporting positions in mm. `None`: the belt is
    /// taken to run steadily at `velocity`.
    #[serde(default)]
    pub encoder: Option<DeviceId>,
    /// Belt mm per encoder unit: 1 when the encoder is set up in mm, −1 when it counts
    /// down while the belt runs along `velocity`. Also used for `conveyor`: belt mm per
    /// conveyor speed unit.
    #[serde(default = "one")]
    pub encoder_scale: f64,
    /// With no encoder: the X Conveyor (device id) that runs this belt, at the speeds the
    /// app gives it (`M311`, ramped at the `M315 A` acceleration). The app follows the belt
    /// from those speeds. `None` (and no encoder): the belt runs steadily at `velocity`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conveyor: Option<DeviceId>,
    /// How long before the app gets a picture the camera took it, ms: the parts are where
    /// the belt had them that long ago. A robot that arrives behind its parts by d mm on a
    /// belt at v mm/s needs d / v × 1000 ms more.
    #[serde(default)]
    pub picture_delay_ms: f64,
    /// When the camera takes its pictures.
    #[serde(default, skip_serializing_if = "PictureTrigger::is_asked")]
    pub pictures: PictureTrigger,
    /// How wide the belt is, mm. `None`: not set, and the cell is drawn with a belt as wide
    /// as the area the job looks in, or the places on its list and a margin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// Where the belt lies in the drawing of the cell, set by hand. Only for looking at: what
    /// a camera sees, the tracking and the programs never read it. `None`: nothing set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawn: Option<BeltDrawing>,
    /// A sensor beside the belt (a light barrier, a proximity switch) that sees what comes
    /// along it, typically the cartons of a belt without a camera. The app keeps where the
    /// belt was at each moment it switched; a program places what it saw from there
    /// (`waitSensor`, `addCarton`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensor: Option<BeltSensor>,
}

/// Where a belt lies in the drawing of the cell, as someone put it there. A drawing only.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BeltDrawing {
    /// How far the belt is moved sideways from where the app would draw it, mm: positive to
    /// the left of the way it runs.
    #[serde(default)]
    pub shift: f64,
    /// Where it starts and ends, mm along the way it runs, measured from the robot its
    /// velocity is given for. `None`: as far as the app draws it by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
}

/// The sensor of a belt: an input the app watches.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BeltSensor {
    /// `device.signal`: a signal of a PLC or an I/O module (`io0.Box`) or a digital input
    /// of a robot (`robot0.I2`).
    pub signal: String,
    /// The sensor sees something when the signal goes to 0, not to 1.
    #[serde(default)]
    pub falling: bool,
    /// On a simulated device: the practice world plays the sensor, a light barrier that sees
    /// the cartons running on the belt. `None`: the input is left to whatever drives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub practice: Option<SensorPractice>,
}

/// The cartons the practice world runs past a simulated belt sensor: one every `every_mm` of
/// the belt's travel, each `length_mm` long (the barrier is dark while one passes).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SensorPractice {
    pub every_mm: f64,
    pub length_mm: f64,
}

impl SensorPractice {
    /// Whether a carton is in the barrier when the belt has run `travel` mm: the first one
    /// arrives at travel `every_mm`, the next `every_mm` later. Nothing for a pattern that
    /// cannot be (a carton longer than the gap between two, a length of 0).
    pub fn dark(&self, travel: f64) -> bool {
        let (every, length) = (self.every_mm, self.length_mm);
        if !(every.is_finite() && length.is_finite() && length > 0.0 && length < every) {
            return false;
        }
        travel >= every && travel.rem_euclid(every) < length
    }
}

/// When the camera of a job on a belt takes its pictures.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PictureTrigger {
    /// When a program asks (`captureAndDetect`), as often as it loops.
    #[default]
    Asked,
    /// Every `mm` of belt travel: `captureAndDetect` waits until the belt has run that far
    /// since the last picture, or a second has passed (a slow or standing belt still gets a
    /// picture every second, so the list stays fresh).
    Travel { mm: f64 },
    /// The camera's input line `Line<line>` fires the exposure (a sensor, or a robot output
    /// wired to it); with `strobe`, its output line `Line<strobe>` is on while the picture is
    /// exposed. Every picture is kept until a program reads it. On the practice belt a
    /// simulated sensor fires as each part passes the middle of the picture.
    Line {
        line: u8,
        #[serde(default)]
        falling: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        strobe: Option<u8>,
    },
}

impl PictureTrigger {
    pub fn is_asked(&self) -> bool {
        matches!(self, PictureTrigger::Asked)
    }
}

fn one() -> f64 {
    1.0
}

/// Why a blob that looks like a part is not given to programs.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Unclear {
    /// Much bigger than the part: probably parts that touch.
    TooBig,
    /// Cut by the edge of the image or of the region.
    AtEdge,
    /// In a bin: another part lies on it.
    Covered,
    /// In a bin: the tool would touch a wall or a higher part to take it.
    OutOfReach,
    /// In a bin: its top is tilted more than the tool can take (`BinPick::max_tilt`).
    Tilted,
    /// Its kind is not sure: the nearest examples disagree, or it is like none of them.
    Kind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FoundPart {
    /// `VisionPart::id`.
    pub part: u32,
    pub name: String,
    /// Where it is picked, pixels of the frame: the middle of its box, or the pick point
    /// taught with a part found by its shape (`ShapeModel::pick`), turned with the part.
    pub u: f64,
    pub v: f64,
    /// The middle of its box, pixels of the frame, when it is picked elsewhere (the size and
    /// the angle are of the box around it); `None`: at `u`, `v`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_centre: Option<[f64; 2]>,
    /// Short and long side, pixels of the frame.
    pub width: f64,
    pub length: f64,
    /// Direction of the long side in the image, degrees, counter-clockwise as seen on
    /// screen. `None` for round parts. Found by colour, brightness or a detector: an axis in
    /// (−90, 90], not a front/back direction; for a square, the direction of one of its
    /// sides. Found by its shape: the way the sample's long side pointed, turned with the
    /// part, in (−180, 180] (see `angle_period`).
    #[serde(default)]
    pub angle: Option<f64>,
    /// The angle repeats every this many degrees: 360 for a part found by its shape whose
    /// front and back differ, 180 when it looks the same after half a turn, 90 after a
    /// quarter. The angle is then in (−period / 2, period / 2]. `None`: 180, an axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_period: Option<f64>,
    /// 0–1, how sure the finder is: how well the size or the outline fits, or what the
    /// external detector or the text reader says; 1 for a code.
    pub score: f64,
    /// Set when it must not be picked.
    #[serde(default)]
    pub unclear: Option<Unclear>,
    /// Robot coordinates, mm; `None` while the camera is not calibrated.
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    /// Robot Z of its top, mm: parts in a bin (`VisionJob::bin`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f64>,
    /// How far its top is tilted from level, degrees: parts in a bin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt: Option<f64>,
    /// Which way its top faces when tilted: the robot direction its top leans towards,
    /// degrees from robot X (the top's high side is opposite). Parts in a bin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lean: Option<f64>,
    #[serde(default)]
    pub width_mm: Option<f64>,
    #[serde(default)]
    pub length_mm: Option<f64>,
    /// Direction of the long side in robot coordinates, degrees from +X towards +Y, in the
    /// same range as `angle` (`angle_period`).
    #[serde(default)]
    pub angle_robot: Option<f64>,
    /// `box_centre` in robot coordinates, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_centre_mm: Option<[f64; 2]>,
    /// Whether it passed every check of its kind; `None`: its kind checks nothing (or it is
    /// unclear, and was not checked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass: Option<bool>,
    /// The outcome of each check, in the order of the part's checks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<CheckResult>,
    /// The text of a printed code read (a part found by `Finder::Code`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Which kind of code it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<CodeKind>,
    /// The corners of the code as read, frame pixels: its top left, top right, bottom
    /// right and bottom left (a barcode reads from its left side).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corners: Option<[[f64; 2]; 4]>,
    /// The kind it was sorted into (`VisionPart::kinds`), and the share of the nearest
    /// examples that agreed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind_score: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FrameOptions {
    /// Look for the job's parts.
    #[serde(default = "yes")]
    pub detect: bool,
    /// Return the picture (`VisionFrame::jpeg`).
    #[serde(default = "yes")]
    pub image: bool,
    /// Scale the returned picture down to this width; coordinates stay in frame pixels.
    #[serde(default)]
    pub max_width: Option<u32>,
    /// Which of the job's cameras takes the picture (`VisionJob::more_cameras`); `None`: its
    /// first one.
    #[serde(default)]
    pub camera: Option<String>,
}

impl Default for FrameOptions {
    fn default() -> Self {
        Self {
            detect: true,
            image: true,
            max_width: None,
            camera: None,
        }
    }
}

/// One picture and what was found on it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VisionFrame {
    pub job: String,
    pub camera: String,
    /// Counts up with every picture taken by the core.
    pub frame_id: u64,
    /// Size of the raw frame: the unit of every coordinate here.
    pub width: u32,
    pub height: u32,
    /// The picture as base64 JPEG (maybe scaled down); empty when not asked for.
    #[serde(default)]
    pub jpeg: String,
    #[serde(default)]
    pub found: Vec<FoundPart>,
    /// Time the search took, ms.
    pub took_ms: f64,
    /// 0–100: how sharp the picture is (higher is sharper).
    pub sharpness: f64,
    /// Share of burnt-out (pure white) pixels, percent.
    pub clipped: f64,
    /// The camera has a calibration, so `found` carries robot coordinates.
    pub calibrated: bool,
    pub captured_ms: u64,
    /// How far the job's belt had run when the picture was taken (belt mm); `None` without a
    /// belt or when it is not known. Marks clicked on this picture keep it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub belt: Option<f64>,
    /// Why nothing could be looked for on this picture (the external detector did not
    /// answer…); the picture is still shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// Objects the external detector reported that no part takes: shown greyed on the
    /// picture so parts can be added for them or the confidence threshold tuned.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<IgnoredObject>,
}

/// An object of the external detector that is not a found part.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct IgnoredObject {
    /// The detector's object type.
    #[serde(rename = "type")]
    pub class: i32,
    #[serde(default)]
    pub label: Option<String>,
    pub confidence: f64,
    /// Centre, short and long side, pixels of the frame (like `FoundPart`).
    pub u: f64,
    pub v: f64,
    pub width: f64,
    pub length: f64,
    /// Direction of the long side, degrees (−90, 90], counter-clockwise on screen.
    #[serde(default)]
    pub angle: Option<f64>,
    pub why: IgnoredWhy,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum IgnoredWhy {
    /// No part of the job has this type.
    #[default]
    NoPart,
    /// The part with this type is switched off.
    PartOff,
    /// Less sure than the job's minimum confidence.
    LowConfidence,
    /// Found by a plugin's finder further than any robot of the project reaches.
    OutOfReach,
}

/// A box drawn around one sample part, frame pixels.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TeachBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// How the part is to be found. `None`: by its look (colour or brightness) when it
    /// stands out from the table, else by its shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<TeachBy>,
    /// For a part found by its shape: areas inside the box whose edges are not the part,
    /// frame pixels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore: Vec<VisionRegion>,
    /// For text: what the line in the box says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// For text: the part of the job whose font the sample adds to (`VisionPart::id`);
    /// `None` makes a new part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<u32>,
    /// For text: the way the line in the box reads on the picture. `None`: left to right
    /// along the line (or, adding to a font, whichever way matches its characters).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reads: Option<TextReads>,
}

/// The way a line of text reads on the picture.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TextReads {
    /// Left to right.
    Right,
    /// Top to bottom.
    Down,
    /// Right to left (upside down).
    Left,
    /// Bottom to top.
    Up,
}

impl TextReads {
    /// The way on the picture (x right, y down), a unit vector.
    pub fn way(self) -> [f64; 2] {
        match self {
            TextReads::Right => [1.0, 0.0],
            TextReads::Down => [0.0, 1.0],
            TextReads::Left => [-1.0, 0.0],
            TextReads::Up => [0.0, -1.0],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TeachBy {
    /// Colour or brightness, whichever tells it from the table better.
    Look,
    /// Its outline.
    Shape,
    /// The characters of the line of text in the box.
    Text,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum TeachQuality {
    /// Stands out clearly from the background.
    Good,
    /// Usable; check what is found.
    #[default]
    Fair,
    /// Hard to tell from the background: better light or another sample.
    Poor,
}

/// What the core proposes for a sample. Nothing is saved until the job is saved with it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TeachProposal {
    pub part: VisionPart,
    /// How many parts like the sample are on the picture.
    pub found: u32,
    pub quality: TeachQuality,
    /// For a part found by its shape: points of the outline taught, frame pixels (at most a
    /// few hundred), to show which edges it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<[f64; 2]>,
    /// The parts like the sample on that picture, frame pixels, the unclear ones too: what
    /// `found` counted, to show on the picture. Empty for a line of text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub like: Vec<FoundPart>,
}

/// How many of the parts like a sample are clear.
pub fn clear_count(like: &[FoundPart]) -> u32 {
    like.iter().filter(|f| f.unclear.is_none()).count() as u32
}

/// What a program gets from one `detect`: the parts that may be picked, in pick order.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Detection {
    pub job: String,
    pub list: String,
    pub frame_id: u64,
    pub captured_ms: u64,
    pub parts: Vec<FoundPart>,
    /// Blobs left out because they are unclear.
    pub unclear: u32,
}

/// The cell laid out in one robot's coordinates, worked out once by the core for every view
/// (the cell map, the 3D view): where the other robots stand, what each calibrated camera
/// sees, and every belt. Read-only; nothing is asked of a device.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CellLayout {
    /// The robot whose coordinates these are; `None` with no robot in the project.
    pub robot: Option<DeviceId>,
    /// The other robots that share a calibrated camera with it.
    pub robots: Vec<PlacedRobot>,
    pub cameras: Vec<LayoutCamera>,
    pub belts: Vec<LayoutBelt>,
}

/// Where another robot stands: its origin and how far its X axis is turned, degrees.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlacedRobot {
    pub id: DeviceId,
    pub x: f64,
    pub y: f64,
    pub turn: f64,
}

/// What a calibrated camera sees, mm.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LayoutCamera {
    pub camera: String,
    /// The jobs that look through it, by name.
    pub jobs: Vec<String>,
    /// The whole picture's border.
    pub outline: Vec<[f64; 2]>,
    /// The areas the jobs look in, when smaller than the picture.
    pub regions: Vec<Vec<[f64; 2]>>,
}

/// A belt: the way it runs and the strip it covers through the cell.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LayoutBelt {
    /// Its vision job, by name.
    pub job: String,
    /// The list its parts or places go on.
    pub list: String,
    /// It has a camera (else a program puts places on its list, as a sensor sees them).
    pub camera: bool,
    /// The way the parts ride, a unit vector.
    pub direction: [f64; 2],
    /// mm/s; `None` with an encoder (the belt runs as fast as it runs).
    pub speed: Option<f64>,
    /// Its four corners.
    pub band: Vec<[f64; 2]>,
    /// Its width is the job's setting (else as wide as what it carries, with a margin).
    pub width_set: bool,
    /// What the job sets of where it is drawn; `band` has it already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawn: Option<BeltDrawing>,
    /// Where `drawn.from` and `drawn.to` are measured from: the origin of the robot the belt's
    /// velocity is given for.
    pub origin: [f64; 2],
}

/// What one tracking table holds now, for drawing the cell: the parts a camera saw on a
/// belt, or the places a program put on a list (cartons a sensor saw). Read-only.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrackedList {
    /// The vision job's name; `None` for a list a program made by hand (`addObject`).
    pub job: Option<String>,
    /// The list's name, as programs read it (`#<list>`).
    pub list: String,
    /// The job looks with a camera: its rows are parts. Without one they are places.
    pub camera: bool,
    /// Which way the belt carries them, a unit vector in the robot's coordinates; zero when
    /// they lie still.
    pub direction: [f64; 2],
    /// How fast the belt runs now, along robot X and Y, mm/s.
    pub velocity: [f64; 2],
    /// Every row still in the table, picked ones too, oldest first.
    pub objects: Vec<TrackedObject>,
}

/// One row of a tracking table, where it is now in the robot's coordinates.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrackedObject {
    pub uid: u64,
    /// The job's part number (`Type` in programs).
    pub kind: u32,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Sides, mm; 0 when not known.
    pub width: f64,
    pub length: f64,
    /// Direction of the long side, degrees counter-clockwise in robot coordinates.
    pub angle: f64,
    /// `TENTATIVE`, `CONFIRMED`, `LOST`, `CLAIMED` or `PICKED` (a place: filled).
    pub state: String,
    /// Who holds it now (the `owner` of `claimObject`).
    pub owner: Option<String>,
}

/// The belt velocity measured with the camera: parts followed over pictures in a row.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BeltMeasurement {
    /// Along robot X and Y, mm/s.
    pub velocity: [f64; 2],
    /// Length of `velocity`, mm/s.
    pub speed: f64,
    /// How much the parts followed disagree, mm/s (root mean square).
    pub spread: f64,
    /// Parts followed long enough to count.
    pub tracks: u32,
    pub pictures: u32,
    /// From the first picture to the last, s.
    pub seconds: f64,
}

/// Everything the Vision panel shows that is not a picture.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VisionState {
    pub cameras: Vec<CameraInfo>,
    /// Calibrations, one per camera that has one.
    pub setups: Vec<CameraSetup>,
    pub jobs: Vec<VisionJob>,
    /// The practice cameras show a printed chessboard instead of parts (to practise the
    /// chessboard calibration).
    #[serde(default)]
    pub practice_board: bool,
    /// Exposure and gain of the industrial cameras, one entry per camera that has any.
    #[serde(default)]
    pub camera_settings: Vec<CameraSettings>,
    /// The external detectors of the open project's jobs, and those the app runs.
    #[serde(default)]
    pub external: ExternalState,
    /// The project's practice parts made from 3D files.
    #[serde(default)]
    pub practice_parts: Vec<PracticePart>,
}

/// The external detectors of the open project's jobs.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExternalState {
    /// One per job with an external detector, in the order of the jobs.
    #[serde(default)]
    pub detectors: Vec<ExternalDetectorInfo>,
    /// The detectors the app starts itself (jobs with `detector.start`), one per job.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<DetectorRun>,
}

/// A detector the app starts itself, for one job of the open project.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DetectorRun {
    /// The job (id) whose `detector.start` this is.
    pub job: String,
    pub job_name: String,
    pub state: DetectorRunState,
    /// The command as it runs (`{host}` and `{port}` filled in), for the operator to read.
    pub command_line: String,
    /// The folder it runs in.
    pub folder: String,
    /// The variables it gets besides the app's own.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub env: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub pid: Option<u32>,
    /// When it was last started, ms since the Unix epoch.
    #[serde(default)]
    pub started_ms: Option<u64>,
    /// How often it was started again after it ended on its own.
    #[serde(default)]
    pub restarts: u32,
    /// Why it does not run, or how it ended last, in words.
    #[serde(default)]
    pub problem: Option<String>,
    /// Its last lines of output (stdout and stderr), oldest first.
    #[serde(default)]
    pub output: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum DetectorRunState {
    /// The command was not allowed on this computer yet: the operator decides.
    #[default]
    NeedsApproval,
    Running,
    /// It ended on its own and starts again in a moment.
    Restarting,
    /// The operator stopped it.
    Stopped,
    /// It could not start, or ended too often: it waits for the operator.
    Failed,
}

/// The external detector of one job, as the app last heard from it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExternalDetectorInfo {
    /// The job (id) and its name.
    pub job: String,
    pub job_name: String,
    /// Where the app asks it (`http://127.0.0.1:52011`). `None`: nowhere yet, the job has
    /// neither an address nor a command to start it.
    #[serde(default)]
    pub url: Option<String>,
    /// It answered the last time the app asked (its `GET /info`, or a picture).
    pub ready: bool,
    /// The name it gives in its `/info`.
    #[serde(default)]
    pub name: Option<String>,
    /// Pictures sent, answered, and those that failed (no answer in time, an error, a
    /// broken answer).
    pub sent: u64,
    pub answered: u64,
    pub failed: u64,
    /// How long the last answer took, ms.
    #[serde(default)]
    pub last_ms: Option<f64>,
    /// The object types it lists in its `/info` or reported, with their labels, so parts
    /// can be added for them.
    #[serde(default)]
    pub classes: Vec<DetectorClass>,
    /// Why it is not ready, or the last problem with its answers, in words.
    #[serde(default)]
    pub problem: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DetectorClass {
    #[serde(rename = "type")]
    pub class: i32,
    #[serde(default)]
    pub label: Option<String>,
}

// ───────────────────────────── The practice world ─────────────────────────────

/// What the simulated robots did to the practice parts since they were laid out
/// ([`PracticeEvent`]s are the latest, oldest first).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PracticeWorld {
    /// Stationary feeder bars, including those in the tray, as X, Y and W in robot coordinates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub feeder: Vec<[f64; 3]>,
    /// Parts a tool switched on over and took.
    pub taken: u64,
    /// Times a tool switched on and took nothing (beside every part, or too high above one).
    pub missed: u64,
    /// Parts let go.
    pub put_down: u64,
    pub events: Vec<PracticeEvent>,
    /// What each simulated robot holds now.
    pub holding: Vec<PracticeHeld>,
    /// The simulated robots whose tools the world plays now: connected, with a practice
    /// table or belt in the hall. Their grips are what [`Self::holding`] says.
    #[serde(default)]
    pub robots: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PracticeEventKind {
    Taken,
    Missed,
    PutDown,
}

/// A simulated tool switching on or off.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PracticeEvent {
    /// The robot's device id.
    pub robot: String,
    pub kind: PracticeEventKind,
    /// Where its tool was, in that robot's own coordinates (what it reported), mm.
    pub x: f64,
    pub y: f64,
    /// When, ms since the Unix epoch.
    pub at_ms: u64,
    /// The part's kind, when one was taken or put down (or was under a tool too high).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// Taken: how far the tool was from the part's centre. Missed: from the nearest part,
    /// when there was one. mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_mm: Option<f64>,
    /// Missed because the tool was over a part but too high above it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub too_high: bool,
}

/// A part in a simulated robot's tool.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PracticeHeld {
    pub robot: String,
    pub part: String,
    /// Its colour, R, G, B.
    pub color: [u8; 3],
}

/// Square side lengths in millimetres. Both 8 x 8 boards are centre-mounted.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct HomeSquares {
    pub base: u8,
    pub wrist: u8,
}

/// Shared phone and home sheet geometry in mm. Phone and wrist indexing are independent.
/// The largest grids supported by the mounts are also the default grids.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CharucoSpec {
    pub grid: u32,
    pub marker_share: f64,
    pub phone_parity: u32,
    pub caption_height: u16,
    pub parity: std::collections::BTreeMap<HomeBoard, u32>,
    pub max_square: HomeSquares,
    pub min_square: u8,
    pub margin: u16,
    pub paper: std::collections::BTreeMap<HomePaper, [u16; 2]>,
}

pub fn charuco_spec() -> &'static CharucoSpec {
    static SPEC: std::sync::LazyLock<CharucoSpec> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../shared/vision/charuco.json"))
            .expect("valid built-in ChArUco specification")
    });
    &SPEC
}

impl CharucoSpec {
    pub fn corners(&self) -> usize {
        (self.grid as usize - 1).pow(2)
    }

    pub fn fits_mounts(&self, sizes: HomeSquares) -> bool {
        (self.min_square..=self.max_square.base).contains(&sizes.base)
            && (self.min_square..=self.max_square.wrist).contains(&sizes.wrist)
    }
}

impl Default for HomeSquares {
    fn default() -> Self {
        charuco_spec().max_square
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum HomeBoard {
    Base,
    Wrist,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum HomePaper {
    A1,
    A2,
    A3,
    A4,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HomeFormat {
    Pdf,
    Svg,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct HomePrint {
    pub board: HomeBoard,
    pub paper: HomePaper,
    pub squares: HomeSquares,
    pub format: HomeFormat,
}

/// Inputs to the desktop-only Elbot simulation. Samples never move the current device.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum HomeView {
    Live,
    Example,
    Straight,
    Obscured,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum HomeQuality {
    Measured,
    Moving,
    PoorView,
    Singular,
    Unreachable,
}

/// One inseparable snapshot. The virtual encoder readings have lost their zeros.
/// Branches include whole turns; none is a command or a verified home.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeObservation {
    pub jpeg: String,
    pub quality: HomeQuality,
    pub reported: [f64; 6],
    pub candidates: Vec<[f64; 6]>,
    /// Common estimated flange pose X Y Z W U V across all branches.
    pub flange: Option<[f64; 6]>,
    pub rms_px: Option<f64>,
    pub size: [u32; 2],
    /// Base then wrist corners in raw sensor pixels.
    pub boards: Vec<Vec<[f64; 2]>>,
}
