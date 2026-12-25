//! A phone tracked in space (roadmap stage 39).
//!
//! - **The link.** The app's window opens a link: a code, and the public phone page's
//!   address with the remote door's address and that code, as a QR code. The phone's page
//!   opens the door's small page (`/phone`) in a second window, which hands the page's
//!   WebRTC offer to the door with the code ([`Engine::phone_offer_put`]); the window takes
//!   it ([`Engine::phone_offer_take`]), answers it ([`Engine::phone_answer_put`]) and the
//!   door's page takes the answer back ([`Engine::phone_answer_get`]). Pictures and buttons
//!   then go straight from the phone to the window; nothing here sees them.
//! - **The pose.** The window hands each picture to [`Engine::phone_pose`]: the phone's
//!   pose against a printed Delta X sheet, with the phone's camera as taught
//!   ([`Engine::phone_camera_teach`], kept in `<data dir>/phones.json`) or a usual phone lens.
//!
//! A code is good until the next link is opened; twenty wrong codes close the link.

use crate::Engine;
use base64::Engine as _;
use deltax_contract::files::{self, JsonFile};
use deltax_contract::*;
use deltax_vision::charuco;
use deltax_vision::codes::qr;
use deltax_vision::frame::Frame;
use deltax_vision::pose::{self, Camera, Pose, View};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::Instant;

/// The public phone page (GitHub Pages of this repository, decision 5 of the roadmap).
pub const PHONE_PAGE: &str = "https://trungdoanhong.github.io/DeltaXSoftwarePro/phone/";
/// An offer older than this is from a phone that has given up waiting.
const OFFER_TTL_MS: u64 = 60_000;
/// Wrong codes before the link closes.
const WRONG_CODES: u32 = 20;
/// A session description is a few kB; more is not one.
const MAX_SDP: usize = 64 * 1024;
/// At most this many pictures teach a camera (spread over those given).
const TEACH_PICTURES: usize = 25;

#[derive(Default)]
pub(crate) struct PhoneState {
    link: Mutex<Link>,
    /// The taught cameras, read from the data folder on first use.
    cameras: Mutex<Option<Vec<PhoneCamera>>>,
    /// Each phone's last pose: where the next picture's search starts.
    last: Mutex<HashMap<String, Pose>>,
}

#[derive(Default)]
struct Link {
    code: Option<String>,
    wrong: u32,
    next_id: u64,
    /// The newest offer: id, session description, when (ms).
    offer: Option<(u64, String, u64)>,
    answers: HashMap<u64, String>,
}

impl Engine {
    /// Open a new link for a phone: a new code (the old one stops working), and the phone
    /// page's address with each of the remote door's addresses (`doors`) and the code.
    pub fn phone_link_open(&self, doors: &[String], origin: CommandOrigin) -> Result<PhoneLink> {
        Self::ensure_in_app(&origin, "link a phone")?;
        let code = new_code()?;
        *self.phone.link.lock() = Link {
            code: Some(code.clone()),
            ..Link::default()
        };
        let links = doors
            .iter()
            .map(|door| {
                let url = format!(
                    "{PHONE_PAGE}?app={}&code={code}",
                    url_component(door.trim_end_matches('/'))
                );
                PhoneLinkUrl {
                    qr_svg: qr_svg(&url).unwrap_or_default(),
                    url,
                    door: door.clone(),
                }
            })
            .collect();
        Ok(PhoneLink { code, links })
    }

    /// Close the link: no phone can connect until a new one is opened.
    pub fn phone_link_close(&self) {
        *self.phone.link.lock() = Link::default();
    }

    /// The remote door's `/phone` page hands over a phone's offer, with the link's code.
    pub fn phone_offer_put(&self, code: &str, sdp: &str) -> Result<u64> {
        let mut link = self.phone.link.lock();
        check_code(&mut link, code)?;
        if sdp.len() > MAX_SDP || !sdp.starts_with("v=0") {
            return Err(Error::invalid("not a WebRTC session description"));
        }
        link.next_id += 1;
        let id = link.next_id;
        link.offer = Some((id, sdp.to_string(), now_ms()));
        link.answers.clear();
        Ok(id)
    }

    /// The newest phone offer after `after`, for the window to answer.
    pub fn phone_offer_take(&self, after: u64) -> Option<PhoneOffer> {
        let link = self.phone.link.lock();
        link.offer
            .as_ref()
            .filter(|(id, _, at)| *id > after && now_ms().saturating_sub(*at) < OFFER_TTL_MS)
            .map(|(id, sdp, _)| PhoneOffer {
                id: *id,
                sdp: sdp.clone(),
            })
    }

    /// The window's answer to offer `id`.
    pub fn phone_answer_put(&self, id: u64, sdp: &str) -> Result<()> {
        if sdp.len() > MAX_SDP || !sdp.starts_with("v=0") {
            return Err(Error::invalid("not a WebRTC session description"));
        }
        let mut link = self.phone.link.lock();
        if link.offer.as_ref().map(|o| o.0) != Some(id) {
            return Err(Error::not_found(format!("phone offer {id}")));
        }
        link.answers.insert(id, sdp.to_string());
        Ok(())
    }

    /// The window's answer to offer `id`, for the door's `/phone` page: `None` while the
    /// window has not answered.
    pub fn phone_answer_get(&self, code: &str, id: u64) -> Result<Option<String>> {
        let mut link = self.phone.link.lock();
        check_code(&mut link, code)?;
        Ok(link.answers.get(&id).cloned())
    }

    /// The phone's pose in one picture of its camera.
    pub fn phone_pose(&self, request: &PhonePoseRequest) -> Result<PhonePose> {
        let started = Instant::now();
        let square = square_mm(request.square_mm)?;
        let frame = decode(&request.frame)?;
        let size = [frame.width, frame.height];
        let mut answer = PhonePose {
            width: size[0],
            height: size[1],
            ..PhonePose::default()
        };
        let found = match charuco::find_on_sheet(&frame) {
            Ok(found) => found,
            Err(why) => {
                self.phone.last.lock().remove(&request.phone);
                answer.why = Some(why);
                answer.ms = elapsed_ms(started);
                return Ok(answer);
            }
        };
        answer.squares = found.squares;
        answer.corners = found.corners.len() as u32;
        let (camera, used) = match self.taught(&request.phone, size)? {
            Some(c) => (c, PhoneCameraUse::Taught),
            None => (Camera::guess(size), PhoneCameraUse::Guessed),
        };
        answer.camera = used;
        let view = sheet_view(&found, square);
        let last = self.phone.last.lock().get(&request.phone).copied();
        match pose::locate(&camera, &view, last.as_ref()) {
            Some(located) => {
                self.phone
                    .last
                    .lock()
                    .insert(request.phone.clone(), located.pose);
                answer.found = true;
                answer.position = Some(located.pose.position());
                answer.rotation = Some(located.pose.rotation);
                answer.rms_px = Some(located.rms_px);
            }
            None => {
                self.phone.last.lock().remove(&request.phone);
                answer.why = Some("the corners give no pose".into());
            }
        }
        answer.ms = elapsed_ms(started);
        Ok(answer)
    }

    /// Teach a phone's camera from pictures of the sheet seen from different sides, and keep
    /// it (it replaces the one taught before for the same picture size).
    pub fn phone_camera_teach(
        &self,
        request: &PhoneCameraTeach,
        origin: CommandOrigin,
    ) -> Result<PhoneCamera> {
        Self::ensure_in_app(&origin, "teach a phone's camera")?;
        let square = square_mm(request.square_mm)?;
        if request.phone.trim().is_empty() || request.phone.len() > 100 {
            return Err(Error::invalid("a phone needs an id"));
        }
        let mut views = Vec::new();
        let mut size = None;
        for b64 in &request.frames {
            let frame = decode(b64)?;
            let this = [frame.width, frame.height];
            if size.is_some_and(|s| s != this) {
                return Err(Error::invalid(
                    "the pictures that teach a camera must be the same size",
                ));
            }
            size = Some(this);
            if let Ok(found) = charuco::find_on_sheet(&frame) {
                views.push(sheet_view(&found, square));
            }
        }
        let size = size.ok_or_else(|| Error::invalid("no pictures to teach the camera from"))?;
        if views.len() < 3 {
            return Err(Error::invalid(
                "the sheet was found in fewer than three pictures: show the whole sheet",
            ));
        }
        let step = views.len().div_ceil(TEACH_PICTURES).max(1);
        let chosen: Vec<View> = views.into_iter().step_by(step).collect();
        let taught = pose::calibrate(&chosen, size).ok_or_else(|| {
            Error::invalid("the camera could not be taught: show the sheet from more sides, tilted")
        })?;
        let c = taught.camera;
        let camera = PhoneCamera {
            phone: request.phone.clone(),
            label: request.label.chars().take(60).collect(),
            width: size[0],
            height: size[1],
            focal: c.focal,
            centre: c.centre,
            k1: c.lens.k1,
            k2: c.lens.k2,
            rms_px: taught.rms_px,
            pictures: chosen.len() as u32,
            taught_at: now_ms(),
        };
        let mut all = self.phone_cameras()?;
        all.retain(|k| !(k.phone == camera.phone && k.width == size[0] && k.height == size[1]));
        all.push(camera.clone());
        self.save_cameras(all)?;
        self.phone.last.lock().remove(&request.phone);
        Ok(camera)
    }

    /// The phones' taught cameras.
    pub fn phone_cameras(&self) -> Result<Vec<PhoneCamera>> {
        let mut cameras = self.phone.cameras.lock();
        if cameras.is_none() {
            let path = self.data_dir().join("phones.json");
            let list = match files::load::<SavedCameras>(&path) {
                JsonFile::Ok(saved) => saved.cameras,
                JsonFile::Missing | JsonFile::Corrupt(_) => Vec::new(),
            };
            *cameras = Some(list);
        }
        Ok(cameras.clone().unwrap_or_default())
    }

    /// Forget a phone's taught cameras.
    pub fn phone_camera_forget(
        &self,
        phone: &str,
        origin: CommandOrigin,
    ) -> Result<Vec<PhoneCamera>> {
        Self::ensure_in_app(&origin, "forget a phone's camera")?;
        let mut all = self.phone_cameras()?;
        all.retain(|c| c.phone != phone);
        self.save_cameras(all.clone())?;
        Ok(all)
    }

    /// The Delta X sheet to print, as an SVG page at true size.
    pub fn phone_sheet_svg(&self, square_mm_wanted: f64) -> Result<String> {
        Ok(charuco::phone_sheet_svg(square_mm(square_mm_wanted)?))
    }

    fn taught(&self, phone: &str, size: [u32; 2]) -> Result<Option<Camera>> {
        Ok(self
            .phone_cameras()?
            .into_iter()
            .find(|c| c.phone == phone && c.width == size[0] && c.height == size[1])
            .map(|c| Camera {
                size,
                focal: c.focal,
                centre: c.centre,
                lens: deltax_vision::board::Lens { k1: c.k1, k2: c.k2 },
            }))
    }

    fn save_cameras(&self, cameras: Vec<PhoneCamera>) -> Result<()> {
        let path = self.data_dir().join("phones.json");
        let saved = SavedCameras {
            cameras: cameras.clone(),
        };
        files::write_json(&path, &saved)?;
        *self.phone.cameras.lock() = Some(cameras);
        Ok(())
    }
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct SavedCameras {
    cameras: Vec<PhoneCamera>,
}

fn check_code(link: &mut Link, code: &str) -> Result<()> {
    let Some(expected) = link.code.as_deref() else {
        return Err(Error::new(
            ErrorCode::PermissionDenied,
            "no phone link is open: open one in the app's Phone panel",
        ));
    };
    // Compared in full whatever the first difference, so the time says nothing.
    let same = expected.len() == code.len()
        && expected
            .bytes()
            .zip(code.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0;
    if same {
        return Ok(());
    }
    link.wrong += 1;
    if link.wrong >= WRONG_CODES {
        *link = Link::default();
    }
    Err(Error::new(ErrorCode::PermissionDenied, "wrong phone code"))
}

/// Ten letters and digits that cannot be mistaken for each other.
fn new_code() -> Result<String> {
    const ALPHABET: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";
    let mut bytes = [0u8; 10];
    getrandom::fill(&mut bytes).map_err(|e| Error::internal(e.to_string()))?;
    Ok(bytes
        .iter()
        .map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char)
        .collect())
}

fn url_component(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn square_mm(v: f64) -> Result<f64> {
    if v.is_finite() && (2.0..=200.0).contains(&v) {
        Ok(v)
    } else {
        Err(Error::invalid(
            "the sheet's square must be between 2 and 200 mm",
        ))
    }
}

fn decode(b64: &str) -> Result<Frame> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|_| Error::invalid("a picture must be a JPEG in base64"))?;
    Frame::decode(&bytes).map_err(|e| Error::invalid(format!("not a picture: {e}")))
}

fn sheet_view(found: &charuco::OnSheet, square: f64) -> View {
    found
        .corners
        .iter()
        .map(|(at, px)| (pose::sheet_point(*at, found.squares, square), *px))
        .collect()
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

/// A QR code as an SVG picture, four modules of white round it.
pub fn qr_svg(text: &str) -> Option<String> {
    let grid = qr::make(text, qr::Level::M)?;
    let side = grid.cols + 8;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {side} {side}\" \
         shape-rendering=\"crispEdges\"><rect width=\"{side}\" height=\"{side}\" fill=\"#fff\"/>\
         <path fill=\"#000\" d=\""
    );
    for r in 0..grid.rows {
        for c in 0..grid.cols {
            if grid.at(r, c) {
                let _ = write!(svg, "M{} {}h1v1h-1z", c + 4, r + 4);
            }
        }
    }
    svg.push_str("\"/></svg>");
    Some(svg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_ten_plain_characters_and_a_link_carries_it_escaped() {
        let code = new_code().unwrap();
        assert_eq!(code.len(), 10);
        assert!(code.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_eq!(
            url_component("http://192.168.1.7:8787"),
            "http%3A%2F%2F192.168.1.7%3A8787"
        );
    }

    #[test]
    fn twenty_wrong_codes_close_the_link() {
        let mut link = Link {
            code: Some("abcdefghjk".into()),
            ..Link::default()
        };
        assert!(check_code(&mut link, "abcdefghjk").is_ok());
        for _ in 0..19 {
            assert!(check_code(&mut link, "zzzzzzzzzz").is_err());
        }
        assert!(link.code.is_some());
        assert!(check_code(&mut link, "zzzzzzzzzz").is_err());
        assert!(link.code.is_none());
        assert!(check_code(&mut link, "abcdefghjk").is_err());
    }

    #[test]
    fn a_qr_code_is_drawn_as_one_path() {
        let svg = qr_svg("https://example.com/phone/?app=x&code=y").unwrap();
        assert!(svg.starts_with("<svg") && svg.contains("<path"));
    }
}
