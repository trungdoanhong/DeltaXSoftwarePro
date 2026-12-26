//! An industrial camera end to end, against the GigE Vision library's own fake camera on
//! the loopback address: found by the search, opened, set up, pictures taken.
#![cfg(feature = "industrial")]

use deltax_contract::{CameraKind, CameraSettings, FrameOptions, VisionJob};
use deltax_vision::VisionService;
use std::net::Ipv4Addr;

#[test]
fn a_gige_camera_is_found_set_up_and_gives_pictures() {
    // The fake camera runs on a runtime of its own, as a real one runs on its own hardware.
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _camera = runtime
        .block_on(
            viva_fake_gige::FakeCamera::builder()
                .bind_ip(Ipv4Addr::LOCALHOST)
                .port(3956)
                .width(320)
                .height(240)
                .pixel_format(viva_fake_gige::RGB8)
                .serial("FAKE7")
                .build(),
        )
        .expect("the fake camera starts");

    let dir = tempfile::tempdir().unwrap();
    let vision = VisionService::new();
    vision.open(dir.path());
    vision.search_loopback(true);
    let state = vision.find_cameras();
    let found = state
        .cameras
        .iter()
        .find(|c| c.id == "gige:FAKE7")
        .unwrap_or_else(|| panic!("the fake camera is listed: {:?}", state.cameras));
    assert_eq!(found.kind, CameraKind::Industrial);
    assert_eq!(found.address.as_deref(), Some("127.0.0.1"));
    assert_eq!(found.off_network, None);

    let job = vision
        .save_job(VisionJob {
            name: "Line".into(),
            camera: Some(found.id.clone()),
            ..VisionJob::default()
        })
        .unwrap();
    let state = vision
        .set_camera_settings(CameraSettings {
            camera: found.id.clone(),
            exposure_us: Some(5000.0),
            gain: Some(3.0),
            hdr: false,
            sim_place: None,
            sim_parts: None,
            sim_speed: None,
        })
        .unwrap();
    assert_eq!(state.camera_settings.len(), 1);

    let options = FrameOptions {
        detect: false,
        image: true,
        ..FrameOptions::default()
    };
    let first = vision
        .frame(&job.id, options.clone(), None)
        .expect("a picture");
    assert_eq!((first.width, first.height), (320, 240));
    assert!(!first.jpeg.is_empty());
    // The camera stays open: the next picture is a newer one.
    let second = vision
        .frame(&job.id, options, None)
        .expect("another picture");
    assert!(second.frame_id > first.frame_id);

    // Once open, the list says what the camera takes, and a value outside is refused with
    // that range before it reaches the camera.
    let listed = vision.state();
    let listed = listed.cameras.iter().find(|c| c.id == found.id).unwrap();
    let [min, max] = listed.exposure_range.expect("the exposure range is known");
    assert!(min > 0.0 && max > min, "exposure range {min}..{max}");
    let refused = vision
        .set_camera_settings(CameraSettings {
            camera: found.id.clone(),
            exposure_us: Some(max * 10.0),
            gain: None,
            hdr: false,
            sim_place: None,
            sim_parts: None,
            sim_speed: None,
        })
        .unwrap_err();
    assert_eq!(refused.code, deltax_contract::ErrorCode::InvalidArgument);
    assert!(
        refused.message.contains(&format!("from {min} to {max} µs")),
        "{}",
        refused.message
    );

    // The settings are kept with the project.
    let again = VisionService::new();
    again.open(dir.path());
    assert_eq!(again.state().camera_settings[0].exposure_us, Some(5000.0));
    // Clearing both forgets the camera's entry.
    let cleared = vision
        .set_camera_settings(CameraSettings {
            camera: found.id.clone(),
            ..CameraSettings::default()
        })
        .unwrap();
    assert!(cleared.camera_settings.is_empty());
}
