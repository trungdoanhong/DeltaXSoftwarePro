//! Cameras of the operating system (USB and built-in), through `nokhwa`.
//!
//! One thread per open camera: it keeps the stream running, throws away the pictures nobody
//! asked for (a camera never stops producing them) and answers every request with a picture
//! taken after the request arrived. A camera nobody used for a while is closed again.

use crate::frame::Frame;
use deltax_contract::{CameraInfo, CameraKind, Error, ErrorCode, Result};
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{
    ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType,
    Resolution,
};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A camera is closed after this long without a request.
const IDLE: Duration = Duration::from_secs(20);
/// Longest wait for a picture (opening a camera takes a moment the first time).
const WAIT: Duration = Duration::from_secs(8);
/// Pictures skipped after opening, while the camera settles its exposure.
const WARM_UP: usize = 8;

type Reply = mpsc::Sender<Result<Frame>>;

#[derive(Default)]
pub struct Cameras {
    open: Mutex<HashMap<String, mpsc::Sender<Reply>>>,
}

impl Cameras {
    /// The cameras the system lists now. Ids are `usb:<name>`.
    pub fn list() -> Vec<CameraInfo> {
        let mut out: Vec<CameraInfo> = Vec::new();
        for (name, _) in found() {
            out.push(CameraInfo {
                id: format!("usb:{name}"),
                name,
                kind: CameraKind::Usb,
                ..CameraInfo::default()
            });
        }
        out
    }

    /// A fresh picture from camera `id`.
    pub fn grab(&self, id: &str) -> Result<Frame> {
        for attempt in 0..2 {
            let worker = self.worker(id);
            let (tx, rx) = mpsc::channel();
            if worker.send(tx).is_err() {
                // The thread closed the camera just now: start it again.
                self.open.lock().remove(id);
                continue;
            }
            return match rx.recv_timeout(WAIT) {
                Ok(result) => {
                    if result.is_err() {
                        self.open.lock().remove(id);
                    }
                    result
                }
                Err(mpsc::RecvTimeoutError::Disconnected) if attempt == 0 => {
                    self.open.lock().remove(id);
                    continue;
                }
                Err(_) => {
                    self.open.lock().remove(id);
                    Err(Error::timeout(
                        "The camera did not send a picture. Check its cable, or whether another app is using it.",
                    ))
                }
            };
        }
        Err(Error::internal("the camera could not be started"))
    }

    fn worker(&self, id: &str) -> mpsc::Sender<Reply> {
        let mut open = self.open.lock();
        if let Some(tx) = open.get(id) {
            return tx.clone();
        }
        let (tx, rx) = mpsc::channel::<Reply>();
        let name = id.strip_prefix("usb:").unwrap_or(id).to_string();
        let spawned = std::thread::Builder::new()
            .name("vision-camera".into())
            .spawn(move || run(&name, rx));
        if let Err(e) = spawned {
            tracing::error!(error = %e, "cannot start the camera thread");
        }
        open.insert(id.to_string(), tx.clone());
        tx
    }
}

/// Name and index of every camera; a name used twice gets "#2", "#3"…
fn found() -> Vec<(String, CameraIndex)> {
    let list = match nokhwa::query(ApiBackend::Auto) {
        Ok(list) => list,
        Err(e) => {
            tracing::warn!(error = %e, "listing cameras failed");
            return Vec::new();
        }
    };
    let mut out: Vec<(String, CameraIndex)> = Vec::new();
    for info in list {
        let base = info.human_name();
        let mut name = base.clone();
        let mut n = 1;
        while out.iter().any(|(taken, _)| *taken == name) {
            n += 1;
            name = format!("{base} #{n}");
        }
        out.push((name, info.index().clone()));
    }
    out
}

fn run(name: &str, requests: mpsc::Receiver<Reply>) {
    let mut camera = match open(name) {
        Ok(camera) => camera,
        Err(e) => {
            tracing::warn!(camera = name, error = %e.message, "camera did not open");
            // Tell whoever is waiting, and whoever asks while this thread winds down.
            while let Ok(reply) = requests.recv_timeout(Duration::from_millis(200)) {
                let _ = reply.send(Err(e.clone()));
            }
            return;
        }
    };
    tracing::info!(camera = name, format = %camera.camera_format(), "camera open");
    let mut last_request = Instant::now();
    let mut seen = 0usize;
    loop {
        let mut waiting: Vec<Reply> = requests.try_iter().collect();
        // Every loop takes one picture off the camera, wanted or not, so none pile up.
        let mut picture = camera.frame();
        seen += 1;
        if !waiting.is_empty() {
            last_request = Instant::now();
            // That one may have been taken before the request: answer with the next.
            while seen < WARM_UP && picture.is_ok() {
                picture = camera.frame();
                seen += 1;
            }
            if picture.is_ok() {
                picture = camera.frame();
            }
            waiting.extend(requests.try_iter());
            let result = picture
                .map_err(|e| unavailable(format!("The camera stopped sending pictures ({e}).")))
                .and_then(|buffer| {
                    let size = buffer.resolution();
                    convert(
                        buffer.buffer(),
                        size.width(),
                        size.height(),
                        buffer.source_frame_format(),
                    )
                });
            let failed = result.is_err();
            for reply in waiting {
                let _ = reply.send(result.clone());
            }
            if failed {
                break;
            }
        } else if picture.is_err() || last_request.elapsed() > IDLE {
            break;
        }
    }
    let _ = camera.stop_stream();
    tracing::info!(camera = name, "camera closed");
}

fn unavailable(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::Unsupported, message)
}

fn open(name: &str) -> Result<nokhwa::Camera> {
    allowed()?;
    let index = found()
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, index)| index)
        .ok_or_else(|| Error::not_found(format!("camera \"{name}\" (is it plugged in?)")))?;
    // A picture around 1280 × 720 is plenty to find parts and quick to work on.
    let wishes = [
        (1280, 720, FrameFormat::YUYV),
        (1280, 720, FrameFormat::MJPEG),
        (1280, 720, FrameFormat::NV12),
        (640, 480, FrameFormat::YUYV),
        (640, 480, FrameFormat::MJPEG),
    ]
    .map(|(w, h, format)| {
        RequestedFormatType::Closest(CameraFormat::new(Resolution::new(w, h), format, 30))
    });
    let mut last = None;
    for wish in wishes.into_iter().chain([
        RequestedFormatType::AbsoluteHighestFrameRate,
        RequestedFormatType::None,
    ]) {
        match nokhwa::Camera::new(index.clone(), RequestedFormat::new::<RgbFormat>(wish)) {
            Ok(mut camera) => match camera.open_stream() {
                Ok(()) => return Ok(camera),
                Err(e) => last = Some(e),
            },
            Err(e) => last = Some(e),
        }
    }
    Err(unavailable(format!(
        "Camera \"{name}\" could not be opened{}. Another app may be using it.",
        last.map(|e| format!(" ({e})")).unwrap_or_default()
    )))
}

/// Ask the operating system for camera access (macOS shows its own question the first
/// time). Elsewhere this is always granted.
fn allowed() -> Result<()> {
    if nokhwa::nokhwa_check() {
        return Ok(());
    }
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    nokhwa::nokhwa_initialize(move |granted| {
        let _ = tx.lock().send(granted);
    });
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(true) => Ok(()),
        _ => Err(Error::new(
            ErrorCode::PermissionDenied,
            "This app is not allowed to use the camera. Allow it in the system's privacy settings for the camera, then try again.",
        )),
    }
}

/// Raw camera bytes to RGB.
pub(crate) fn convert(bytes: &[u8], width: u32, height: u32, format: FrameFormat) -> Result<Frame> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 {
        return Err(Error::internal("the camera reported an empty picture"));
    }
    let wrong = || {
        Error::internal(format!(
            "the camera sent {} bytes for a {width} × {height} {format} picture",
            bytes.len()
        ))
    };
    match format {
        FrameFormat::MJPEG => Frame::decode(bytes),
        FrameFormat::RAWRGB if bytes.len() >= w * h * 3 => {
            Frame::new(width, height, bytes[..w * h * 3].to_vec())
        }
        FrameFormat::RAWBGR if bytes.len() >= w * h * 3 => {
            let mut rgb = bytes[..w * h * 3].to_vec();
            for p in rgb.as_chunks_mut::<3>().0 {
                p.swap(0, 2);
            }
            Frame::new(width, height, rgb)
        }
        FrameFormat::GRAY if bytes.len() >= w * h => {
            let mut rgb = Vec::with_capacity(w * h * 3);
            for &g in &bytes[..w * h] {
                rgb.extend_from_slice(&[g, g, g]);
            }
            Frame::new(width, height, rgb)
        }
        // Some systems label one of these two as the other: the size tells which it is.
        FrameFormat::YUYV | FrameFormat::NV12 => {
            let stride = bytes.len() / h;
            if bytes.len() >= w * h * 2 && stride >= w * 2 {
                Ok(yuyv(bytes, w, h, stride))
            } else if bytes.len() >= w * h * 3 / 2 {
                Ok(nv12(bytes, w, h))
            } else {
                Err(wrong())
            }
        }
        _ => Err(wrong()),
    }
}

#[inline]
fn yuv(y: u8, u: u8, v: u8) -> [u8; 3] {
    let (y, u, v) = (y as f32, u as f32 - 128.0, v as f32 - 128.0);
    let clamp = |x: f32| x.round().clamp(0.0, 255.0) as u8;
    [
        clamp(y + 1.402 * v),
        clamp(y - 0.344_136 * u - 0.714_136 * v),
        clamp(y + 1.772 * u),
    ]
}

fn yuyv(bytes: &[u8], w: usize, h: usize, stride: usize) -> Frame {
    let mut rgb = Vec::with_capacity(w * h * 3);
    for row in 0..h {
        let line = &bytes[row * stride..row * stride + w * 2];
        for pair in line.as_chunks::<4>().0 {
            rgb.extend_from_slice(&yuv(pair[0], pair[1], pair[3]));
            rgb.extend_from_slice(&yuv(pair[2], pair[1], pair[3]));
        }
        if w % 2 == 1 {
            let i = (w - 1) * 2;
            rgb.extend_from_slice(&yuv(line[i], line[i - 1], line[i + 1]));
        }
    }
    Frame {
        width: w as u32,
        height: h as u32,
        rgb,
    }
}

fn nv12(bytes: &[u8], w: usize, h: usize) -> Frame {
    let (luma, chroma) = bytes.split_at(w * h);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for row in 0..h {
        for col in 0..w {
            let c = ((row / 2) * w + (col & !1)).min(chroma.len().saturating_sub(2));
            rgb.extend_from_slice(&yuv(luma[row * w + col], chroma[c], chroma[c + 1]));
        }
    }
    Frame {
        width: w as u32,
        height: h as u32,
        rgb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuyv_and_nv12_decode_to_the_same_colours() {
        // 4 × 2 picture: left half red, right half blue (BT.601 full range).
        let (red, blue) = ((76u8, 85u8, 255u8), (29u8, 255u8, 107u8));
        let mut yuyv_bytes = Vec::new();
        for _ in 0..2 {
            yuyv_bytes.extend_from_slice(&[red.0, red.1, red.0, red.2]);
            yuyv_bytes.extend_from_slice(&[blue.0, blue.1, blue.0, blue.2]);
        }
        let a = convert(&yuyv_bytes, 4, 2, FrameFormat::YUYV).unwrap();
        let mut nv12_bytes = vec![red.0, red.0, blue.0, blue.0, red.0, red.0, blue.0, blue.0];
        nv12_bytes.extend_from_slice(&[red.1, red.2, blue.1, blue.2]);
        let b = convert(&nv12_bytes, 4, 2, FrameFormat::NV12).unwrap();
        for frame in [&a, &b] {
            let (l, r) = (frame.pixel(0, 1), frame.pixel(3, 0));
            assert!(l[0] > 245 && l[1] < 12 && l[2] < 12, "{l:?}");
            assert!(r[2] > 245 && r[0] < 12 && r[1] < 12, "{r:?}");
        }
        // The same bytes under the other label still decode by their size.
        assert_eq!(convert(&nv12_bytes, 4, 2, FrameFormat::YUYV).unwrap(), b);
    }

    #[test]
    fn grey_bgr_and_wrong_sizes() {
        let grey = convert(&[10, 200], 2, 1, FrameFormat::GRAY).unwrap();
        assert_eq!(grey.pixel(1, 0), [200, 200, 200]);
        let bgr = convert(&[1, 2, 3], 1, 1, FrameFormat::RAWBGR).unwrap();
        assert_eq!(bgr.pixel(0, 0), [3, 2, 1]);
        assert!(convert(&[1, 2, 3], 4, 4, FrameFormat::YUYV).is_err());
        assert!(convert(&[], 0, 0, FrameFormat::RAWRGB).is_err());
    }
}
