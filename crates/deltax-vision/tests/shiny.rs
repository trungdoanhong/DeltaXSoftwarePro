//! Shiny and clear parts: glossy parts whose reflections burn out are found where they lie
//! once their glare is left out, clear parts on a backlight by their rim filled in, and a
//! picture merged from three exposures (HDR) keeps no burnt-out spot.

use deltax_contract::{CameraSettings, FoundPart, Light};
use deltax_vision::light;
use deltax_vision::scene::Scene;
use deltax_vision::{VisionService, CLEAR_PRACTICE_JOB, GLOSSY_PRACTICE_JOB, SIM_SHINY_CAMERA};

/// For every item of `kind` on `scene`, the part found nearest it and how far, mm.
fn nearest<'a>(scene: &Scene, kind: &str, found: &'a [FoundPart]) -> Vec<(&'a FoundPart, f64)> {
    scene
        .items
        .iter()
        .filter(|i| i.kind == kind)
        .filter_map(|item| {
            found
                .iter()
                .filter(|p| p.name == kind && p.unclear.is_none())
                .map(|p| (p, (p.x.unwrap() - item.x).hypot(p.y.unwrap() - item.y)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
        })
        .collect()
}

#[test]
fn glossy_parts_are_found_where_they_lie_with_their_glare_left_out() {
    let vision = VisionService::new();
    vision.practice_shiny().unwrap();
    let scene = vision.glossy_scene();
    assert!(
        light::burnt_out(&scene.render(None)) > 500,
        "the practice shows burnt-out reflections"
    );
    let detection = vision.detect(GLOSSY_PRACTICE_JOB, None).unwrap();
    let parts = &detection.parts;
    for kind in ["Red disc", "Blue bar"] {
        let want = scene.items.iter().filter(|i| i.kind == kind).count();
        let near = nearest(scene, kind, parts);
        assert_eq!(near.len(), want, "{kind}: {parts:#?}");
        for (p, off) in &near {
            assert!(*off < 0.6, "{kind} found {off:.2} mm off: {p:#?}");
        }
        let worst = near.iter().map(|n| n.1).fold(0.0, f64::max);
        eprintln!("{kind}: {} found, the worst {worst:.2} mm off", near.len());
        let counted = parts
            .iter()
            .filter(|p| p.name == kind && p.unclear.is_none())
            .count();
        assert_eq!(counted, want, "{kind}, each once: {parts:#?}");
    }

    // Without leaving the glare out, the reflections cut into the parts: some are missed,
    // split or found off their centre.
    let mut job = vision.job(GLOSSY_PRACTICE_JOB).unwrap();
    job.light = Light::default();
    vision.save_job(job).unwrap();
    let plain = vision.detect(GLOSSY_PRACTICE_JOB, None).unwrap();
    let worse = ["Red disc", "Blue bar"].iter().any(|kind| {
        let want = scene.items.iter().filter(|i| i.kind == *kind).count();
        let counted = plain
            .parts
            .iter()
            .filter(|p| p.name == *kind && p.unclear.is_none())
            .count();
        let near = nearest(scene, kind, &plain.parts);
        let worst = near.iter().map(|n| n.1).fold(0.0, f64::max);
        eprintln!(
            "glare left in, {kind}: {counted} of {want} counted, the worst {worst:.2} mm off"
        );
        counted != want || near.iter().any(|(_, off)| *off > 0.6)
    });
    assert!(worse, "glare left in should hurt: {:#?}", plain.parts);
}

#[test]
fn clear_parts_on_a_backlight_are_found_by_their_rim_filled_in() {
    let vision = VisionService::new();
    vision.practice_shiny().unwrap();
    let scene = vision.clear_scene();
    let detection = vision.detect(CLEAR_PRACTICE_JOB, None).unwrap();
    let parts: Vec<&FoundPart> = detection
        .parts
        .iter()
        .filter(|p| p.unclear.is_none())
        .collect();
    let discs = scene
        .items
        .iter()
        .filter(|i| i.kind == "Clear disc")
        .count();
    assert_eq!(parts.len(), discs, "only the clear discs: {parts:#?}");
    let px = 18.0 / scene.mm_per_px;
    for (p, off) in nearest(scene, "Clear disc", &detection.parts) {
        eprintln!(
            "clear disc {off:.2} mm off, {:.1} px wide of {px:.1}",
            p.width
        );
        assert!(off < 0.5, "found {off:.2} mm off: {p:#?}");
        assert!(
            (p.width - px).abs() < 0.08 * px,
            "found {:.1} px wide, is {px:.1}",
            p.width
        );
    }

    // Without the backlight option, the rim alone is a ring: no disc of the right size.
    let mut job = vision.job(CLEAR_PRACTICE_JOB).unwrap();
    job.light = Light::default();
    vision.save_job(job).unwrap();
    let plain = vision.detect(CLEAR_PRACTICE_JOB, None).unwrap();
    let found = plain.parts.iter().filter(|p| p.unclear.is_none()).count();
    eprintln!("without backlight: {found} of {discs}");
    assert!(found < discs, "{:#?}", plain.parts);
}

#[test]
fn hdr_keeps_no_burnt_out_spot_and_the_parts_are_still_found() {
    let vision = VisionService::new();
    vision.practice_shiny().unwrap();
    let scene = vision.glossy_scene();
    let frames: Vec<_> = light::HDR_EXPOSURES
        .iter()
        .map(|&k| scene.render_exposed(None, k))
        .collect();
    let fused = light::fuse(&frames).unwrap();
    let before = light::burnt_out(&scene.render(None));
    let after = light::burnt_out(&fused);
    eprintln!("burnt out: {before} pixels before, {after} after HDR");
    assert!(
        after * 50 < before,
        "burnt out: {before} before, {after} after"
    );

    vision
        .set_camera_settings(CameraSettings {
            camera: SIM_SHINY_CAMERA.to_string(),
            hdr: true,
            sim_place: None,
            sim_parts: None,
            ..CameraSettings::default()
        })
        .unwrap();
    let mut job = vision.job(GLOSSY_PRACTICE_JOB).unwrap();
    job.light = Light::default();
    vision.save_job(job).unwrap();
    let detection = vision.detect(GLOSSY_PRACTICE_JOB, None).unwrap();
    for kind in ["Red disc", "Blue bar"] {
        let want = scene.items.iter().filter(|i| i.kind == kind).count();
        let near = nearest(scene, kind, &detection.parts);
        assert_eq!(near.len(), want, "{kind}: {:#?}", detection.parts);
        // A reflection merged from three exposures is no longer burnt out, but it is still
        // white, not the part's colour: found, a little off. (Glare is left out for the
        // reflections that burn out: that is the option for glossy parts.)
        for (p, off) in &near {
            eprintln!("{kind} {off:.2} mm off with HDR");
            assert!(*off < 1.0, "{kind} found {off:.2} mm off with HDR: {p:#?}");
        }
    }

    // An industrial camera needs an exposure for HDR.
    let refused = vision.set_camera_settings(CameraSettings {
        camera: "gige:192.168.1.20".to_string(),
        hdr: true,
        sim_place: None,
        sim_parts: None,
        ..CameraSettings::default()
    });
    assert!(refused.is_err());
}
