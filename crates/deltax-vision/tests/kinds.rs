//! Kinds learned in the app: brass discs of one size and colour, found all alike by their
//! colour, are sorted by the marks pressed into them from examples named on two layouts,
//! then measured on pictures of layouts never seen. Practice camera; no hardware.

use deltax_contract::{FoundPart, VisionJob};
use deltax_vision::detect;
use deltax_vision::kinds;
use deltax_vision::scene::{Look, Scene, SceneItem, Shape};
use deltax_vision::{VisionService, KINDS_PRACTICE_JOB};

/// The item a part found is (robot mm).
fn item_of<'a>(scene: &'a Scene, part: &FoundPart) -> &'a SceneItem {
    let (x, y) = (part.x.unwrap(), part.y.unwrap());
    scene
        .items
        .iter()
        .min_by(|a, b| {
            (a.x - x)
                .hypot(a.y - y)
                .total_cmp(&(b.x - x).hypot(b.y - y))
        })
        .unwrap()
}

#[test]
fn look_alike_parts_are_told_apart_on_new_pictures() {
    let vision = VisionService::new();
    let job = vision.practice_kinds().unwrap();
    let kinds = job.parts[0].kinds.as_ref().unwrap();
    let model = kinds.trained.as_ref().expect("trained");
    assert_eq!(kinds.names, ["Blank", "Dimple", "Ring", "Dot", "Slot"]);
    assert_eq!(model.samples, 24, "two layouts of twelve");
    eprintln!(
        "left out in turn, {:.1} % put in another kind",
        model.error * 100.0
    );
    assert!(model.error <= 0.05, "{}", model.error);

    let (mut parts, mut wrong, mut unsure) = (0, 0, 0);
    for _ in 0..20 {
        vision.next_practice_layout();
        let scene = vision.kinds_scene();
        let seen = vision.detect(KINDS_PRACTICE_JOB, None).unwrap();
        // Every disc is found: given its kind, or unclear when not sure.
        assert_eq!(seen.parts.len() as u32 + seen.unclear, 12);
        unsure += seen.unclear;
        for part in &seen.parts {
            let item = item_of(&scene, part);
            parts += 1;
            if part.kind.as_deref() != Some(item.kind) {
                wrong += 1;
                eprintln!("{} taken for {:?}", item.kind, part.kind);
            }
        }
    }
    let total = parts + unsure as usize;
    eprintln!(
        "{total} discs on 20 new pictures: {wrong} given the wrong kind, {unsure} left unclear"
    );
    assert_eq!(total, 240);
    assert!(wrong == 0, "{wrong} wrong");
    assert!(unsure <= 5, "{unsure} unclear");
}

#[test]
fn a_kind_nobody_taught_is_not_given_one() {
    let vision = VisionService::new();
    let job: VisionJob = vision.practice_kinds().unwrap();
    let part = &job.parts[0];
    let kinds = part.kinds.as_ref().unwrap();
    let model = kinds.trained.as_ref().unwrap();
    // A disc with two dots among the others.
    let base = Scene::kinds(5);
    let mut items = base.items.clone();
    items[3].shape = Shape::Look(Look::Twin);
    items[3].kind = "Twin";
    let scene = base.with_items(items);
    let frame = scene.render(None);
    let found = detect::find(&frame, &job, None);
    let twin = &scene.items[3];
    let [tu, tv] = scene.to_pixel(twin.x, twin.y);
    let f = found
        .iter()
        .find(|f| (f.u - tu).hypot(f.v - tv) < 10.0)
        .expect("the twin is found as a disc");
    let centre = f.box_centre.unwrap_or([f.u, f.v]);
    let verdict = kinds::classify(
        kinds,
        model,
        &kinds::describe(&frame, centre, f.width.max(f.length) / 2.0),
    )
    .unwrap();
    eprintln!("the twin: {verdict:?}");
    assert!(
        !verdict.known || verdict.score < kinds.min_agree,
        "a twin is taken for a {}",
        verdict.kind
    );
}

#[test]
fn examples_are_named_on_the_picture_and_training_is_asked_again() {
    let vision = VisionService::new();
    let job = vision.practice_kinds().unwrap();
    let scene = vision.kinds_scene();
    // The picture the user looks at.
    vision.detect(KINDS_PRACTICE_JOB, None).unwrap();
    let slot = scene
        .items
        .iter()
        .find(|i| i.kind == "Slot")
        .expect("a slot");
    let at = scene.to_pixel(slot.x, slot.y);
    let named = vision
        .add_kind_example(&job.name, job.parts[0].id, "Slot", at)
        .unwrap();
    let kinds = named.parts[0].kinds.as_ref().unwrap();
    assert_eq!(kinds.samples.len(), 25);
    assert!(kinds.trained.is_none(), "to be trained again");
    // Until then no kind is given.
    let seen = vision.detect(KINDS_PRACTICE_JOB, None).unwrap();
    assert!(seen.parts.iter().all(|p| p.kind.is_none()));
    let trained = vision.train_kinds(&job.name, job.parts[0].id).unwrap();
    assert_eq!(
        trained.parts[0]
            .kinds
            .as_ref()
            .unwrap()
            .trained
            .as_ref()
            .unwrap()
            .samples,
        25
    );
    // Nothing there: refused.
    let refused = vision
        .add_kind_example(&job.name, job.parts[0].id, "Slot", [2.0, 2.0])
        .unwrap_err();
    assert!(refused.message.contains("click"), "{refused:?}");
    // A new kind named on the picture is added to the kinds.
    let named = vision
        .add_kind_example(&job.name, job.parts[0].id, "Odd", at)
        .unwrap();
    assert!(named.parts[0]
        .kinds
        .as_ref()
        .unwrap()
        .names
        .contains(&"Odd".to_string()));
    let refused = vision.train_kinds(&job.name, job.parts[0].id).unwrap_err();
    assert!(refused.message.contains("Odd"), "{refused:?}");
}
