//! Stage 39: a phone tracked in space. The link a phone opens (its code, the offer and the
//! answer of its WebRTC connection), the phone's pose in pictures of a Delta X sheet drawn
//! from a known camera, and a phone's camera taught and kept. No phone, no hardware.

use base64::Engine as _;
use deltax_core::*;
use deltax_vision::board::Lens;
use deltax_vision::charuco;
use deltax_vision::pose::{self, Camera, Pose};
use std::sync::Arc;

const SQUARE: f64 = 24.0;
const SIDE: f64 = 8.0 * SQUARE;

async fn engine(dir: &tempfile::TempDir) -> Arc<Engine> {
    Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts")
}

/// The camera at `eye` looking at `target`, `up` roughly up in the picture's −y.
fn looking(eye: [f64; 3], target: [f64; 3], up: [f64; 3]) -> Pose {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let unit = |a: [f64; 3]| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        [a[0] / l, a[1] / l, a[2] / l]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let z = unit(sub(target, eye));
    let x = unit(cross(z, up));
    let y = cross(z, x);
    Pose {
        rotation: [x, y, z],
        translation: [-dot(x, eye), -dot(y, eye), -dot(z, eye)],
    }
}

/// A JPEG of the sheet as `cam` sees it from `pose`, in base64.
fn picture(cam: &Camera, pose: &Pose) -> String {
    let jpeg = charuco::render(
        8,
        0,
        SQUARE,
        0.75,
        &|b| {
            cam.ideal(pose::apply(pose, [b[0], SIDE - b[1], 0.0]))
                .unwrap_or([-1e6, -1e6])
        },
        cam.lens,
        cam.size,
    )
    .to_jpeg(92)
    .expect("jpeg");
    base64::engine::general_purpose::STANDARD.encode(jpeg)
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_connects_only_with_the_links_code() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(&dir).await;
    // No link open: refused.
    assert!(engine.phone_offer_put("whatever12", "v=0\r\n").is_err());
    let link = engine
        .phone_link_open(
            &["http://192.168.1.7:8787".to_string()],
            CommandOrigin::Manual,
        )
        .unwrap();
    assert_eq!(link.links.len(), 1);
    let url = &link.links[0].url;
    assert!(
        url.starts_with(phone::PHONE_PAGE)
            && url.contains("app=http%3A%2F%2F192.168.1.7%3A8787")
            && url.ends_with(&format!("code={}", link.code)),
        "{url}"
    );
    assert!(link.links[0].qr_svg.starts_with("<svg"));

    assert!(engine.phone_offer_put("wrongcode0", "v=0\r\n").is_err());
    assert!(engine.phone_offer_put(&link.code, "not sdp").is_err());
    let id = engine
        .phone_offer_put(&link.code, "v=0\r\no=phone")
        .unwrap();
    let offer = engine
        .phone_offer_take(0)
        .expect("the window sees the offer");
    assert_eq!((offer.id, offer.sdp.as_str()), (id, "v=0\r\no=phone"));
    assert!(
        engine.phone_offer_take(id).is_none(),
        "an offer is taken once"
    );
    assert_eq!(engine.phone_answer_get(&link.code, id).unwrap(), None);
    engine.phone_answer_put(id, "v=0\r\no=app").unwrap();
    assert_eq!(
        engine.phone_answer_get(&link.code, id).unwrap().as_deref(),
        Some("v=0\r\no=app")
    );
    assert!(engine.phone_answer_get("wrongcode0", id).is_err());

    // A new link: the old code no longer works.
    let again = engine.phone_link_open(&[], CommandOrigin::Manual).unwrap();
    assert_ne!(again.code, link.code);
    assert!(engine.phone_offer_put(&link.code, "v=0\r\n").is_err());
    engine.phone_link_close();
    assert!(engine.phone_offer_put(&again.code, "v=0\r\n").is_err());
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_is_found_over_the_sheet_and_follows_a_slide() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(&dir).await;
    // A phone with the usual lens the core assumes before it is taught.
    let cam = Camera::guess([1280, 720]);
    let mid = [SIDE / 2.0, SIDE / 2.0, 0.0];
    let mut first = None;
    for x in [0.0, 25.0, 50.0, 75.0, 100.0] {
        let eye = [46.0 + x, 0.0, 330.0];
        let p = looking(eye, [46.0 + x, mid[1], 0.0], [0.0, 1.0, 0.0]);
        let pose = engine
            .phone_pose(&PhonePoseRequest {
                phone: "test-phone".into(),
                frame: picture(&cam, &p),
                square_mm: SQUARE,
            })
            .unwrap();
        assert!(pose.found, "{pose:?}");
        assert_eq!(pose.camera, PhoneCameraUse::Guessed);
        assert_eq!((pose.width, pose.height, pose.squares), (1280, 720, 8));
        let at = pose.position.unwrap();
        assert!(dist(at, eye) < 1.5, "{at:?} for {eye:?}");
        let first = *first.get_or_insert(at);
        // The slide, as the phone's displacement.
        assert!((at[0] - first[0] - x).abs() < 1.0, "{at:?}");
        // The camera looks down the sheet: its z axis has a downward part.
        assert!(pose.rotation.unwrap()[2][2] < -0.5);
    }
    // A picture without the sheet.
    let away = looking([500.0, 500.0, 330.0], [900.0, 900.0, 0.0], [0.0, 1.0, 0.0]);
    let none = engine
        .phone_pose(&PhonePoseRequest {
            phone: "test-phone".into(),
            frame: picture(&cam, &away),
            square_mm: SQUARE,
        })
        .unwrap();
    assert!(!none.found && none.why.is_some(), "{none:?}");
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phones_camera_is_taught_kept_and_used() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(&dir).await;
    // A phone whose lens is not the usual one.
    let cam = Camera {
        size: [1280, 720],
        focal: 1010.0,
        centre: [646.0, 352.0],
        lens: Lens {
            k1: -0.06,
            k2: 0.02,
        },
    };
    let mid = [SIDE / 2.0, SIDE / 2.0, 0.0];
    let eyes = [
        ([mid[0], -150.0, 330.0], [0.0, 1.0, 0.0]),
        ([330.0, mid[1], 300.0], [0.0, 1.0, 0.0]),
        ([-120.0, 220.0, 320.0], [1.0, 0.0, 0.0]),
        ([200.0, 300.0, 280.0], [-1.0, 0.0, 0.0]),
        ([60.0, 40.0, 380.0], [0.0, -1.0, 0.0]),
        ([250.0, -60.0, 300.0], [1.0, 1.0, 0.0]),
    ];
    let frames = eyes
        .iter()
        .map(|(eye, up)| picture(&cam, &looking(*eye, mid, *up)))
        .collect();
    let taught = engine
        .phone_camera_teach(
            &PhoneCameraTeach {
                phone: "phone-a".into(),
                label: "Test phone".into(),
                frames,
                square_mm: SQUARE,
            },
            CommandOrigin::Manual,
        )
        .unwrap();
    assert!((taught.focal - 1010.0).abs() < 10.0, "{taught:?}");
    assert!(taught.rms_px < 0.5, "{taught:?}");
    assert_eq!((taught.width, taught.height), (1280, 720));

    let eye = [96.0, -20.0, 340.0];
    let p = looking(eye, mid, [0.0, 1.0, 0.0]);
    let pose = engine
        .phone_pose(&PhonePoseRequest {
            phone: "phone-a".into(),
            frame: picture(&cam, &p),
            square_mm: SQUARE,
        })
        .unwrap();
    assert_eq!(pose.camera, PhoneCameraUse::Taught);
    assert!(dist(pose.position.unwrap(), eye) < 1.0, "{pose:?}");
    // Another phone is not taught.
    let other = engine
        .phone_pose(&PhonePoseRequest {
            phone: "phone-b".into(),
            frame: picture(&cam, &p),
            square_mm: SQUARE,
        })
        .unwrap();
    assert_eq!(other.camera, PhoneCameraUse::Guessed);
    engine.shutdown().await;

    // Kept in the data folder for the next start, and forgotten on request.
    let engine = self::engine(&dir).await;
    let kept = engine.phone_cameras().unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].label, "Test phone");
    assert!(engine
        .phone_camera_forget("phone-a", CommandOrigin::Manual)
        .unwrap()
        .is_empty());
    assert!(engine.phone_cameras().unwrap().is_empty());
    // The sheet to print is drawn at true size.
    assert!(engine
        .phone_sheet_svg(SQUARE)
        .unwrap()
        .contains("width=\"212mm\""));
    assert!(engine.phone_sheet_svg(0.5).is_err());
    engine.shutdown().await;
}
