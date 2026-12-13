//! A phone tracked in space (roadmap stage 39): the link between the phone's page and the
//! app's window, the phone's pose against a printed Delta X sheet, and the phone's camera
//! taught once.
//!
//! The phone's page is public over HTTPS; it reaches the app's window over WebRTC on the
//! local network. The offer and the answer of that connection pass through the remote door
//! (`/phone`), which needs the link's code; everything after goes straight to the window.
//!
//! Mirrored 1:1 in `src/api/types.ts` (camelCase).
//!
//! OWNER: lead (contract).

use serde::{Deserialize, Serialize};

/// The link a phone opens: the code the remote door asks for, and the phone page's address
/// for each address of the door, with a QR code to scan.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhoneLink {
    pub code: String,
    pub links: Vec<PhoneLinkUrl>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhoneLinkUrl {
    /// The phone page with the door's address and the code.
    pub url: String,
    /// The door's address it carries, e.g. `http://192.168.1.20:8787`.
    pub door: String,
    /// The QR code of `url`, as an SVG picture.
    pub qr_svg: String,
}

/// A phone asks to connect: its WebRTC offer, as the door received it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhoneOffer {
    pub id: u64,
    pub sdp: String,
}

/// One picture of a phone's camera, to find the phone in.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhonePoseRequest {
    /// The phone's own id (kept by its page): which taught camera to use.
    pub phone: String,
    /// A JPEG, in base64.
    pub frame: String,
    /// The printed sheet's square, mm (measured on the print).
    pub square_mm: f64,
}

/// Whose camera model found a pose.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PhoneCameraUse {
    /// The phone's camera was taught for this picture size.
    Taught,
    /// Not taught: a phone's usual lens was assumed (a few % off in distance).
    #[default]
    Guessed,
}

/// Where the phone was when a picture was taken, in the sheet's frame: origin at the printed
/// sheet's bottom-left corner, X right, Y up the sheet, Z out of the paper (mm).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhonePose {
    /// The sheet was found and the pose worked out.
    pub found: bool,
    /// The camera's centre (mm).
    pub position: Option<[f64; 3]>,
    /// Takes a direction of the sheet into the camera's frame (x right in the picture, y
    /// down, z where the camera looks); its rows are the camera's axes in the sheet's frame.
    pub rotation: Option<[[f64; 3]; 3]>,
    /// How far the corners are from where the pose puts them (pixels, root mean square).
    pub rms_px: Option<f64>,
    /// Corners of the sheet seen.
    pub corners: u32,
    /// The sheet's size in squares (8 for the usual sheet).
    pub squares: u32,
    pub camera: PhoneCameraUse,
    pub width: u32,
    pub height: u32,
    /// Time taken to find it (ms).
    pub ms: f64,
    /// Why there is no pose.
    pub why: Option<String>,
}

/// Teach a phone's camera from pictures of the sheet seen from different sides.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhoneCameraTeach {
    pub phone: String,
    /// What to call it, e.g. "iPhone".
    pub label: String,
    /// JPEGs in base64, all the same size.
    pub frames: Vec<String>,
    pub square_mm: f64,
}

/// A phone's camera, taught: kept in the app's data, one per phone and picture size.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhoneCamera {
    pub phone: String,
    pub label: String,
    pub width: u32,
    pub height: u32,
    /// Focal length (pixels).
    pub focal: f64,
    /// Principal point (pixels).
    pub centre: [f64; 2],
    /// The lens' bend (radial, about the picture's centre).
    pub k1: f64,
    pub k2: f64,
    /// How well the pictures agree with it (pixels, root mean square).
    pub rms_px: f64,
    /// Pictures it was taught from.
    pub pictures: u32,
    /// When (ms since the Unix epoch).
    pub taught_at: u64,
}
