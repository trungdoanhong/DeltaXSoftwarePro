//! Reading the codes of the practice labels as the camera draws them: every label read once,
//! with its text, turned the way it lies; small codes and damaged codes too.

use deltax_contract::CodeKind;
use deltax_vision::codes;
use deltax_vision::detect::Window;
use deltax_vision::scene::{printed_codes, Scene, Shape};
use deltax_vision::shape::Gray;

#[test]
fn every_practice_label_is_read_with_its_text_and_turn() {
    let scene = Scene::codes();
    let frame = scene.render(None);
    let gray = Gray::of(&frame, Window::whole(&frame));
    let started = std::time::Instant::now();
    let read = codes::read(&gray, &CodeKind::ALL);
    let took = started.elapsed();
    let printed = printed_codes();
    for item in &scene.items {
        let Shape::Label(n) = item.shape else {
            unreachable!()
        };
        let want = &printed[n as usize];
        let found: Vec<_> = read.iter().filter(|c| c.text == want.text).collect();
        assert_eq!(
            found.len(),
            1,
            "{:?} \"{}\" read {} times: {read:?}",
            want.kind,
            want.text,
            found.len()
        );
        let code = found[0];
        assert_eq!(code.kind, want.kind, "{}", want.text);
        // Where it lies, and which way it reads, as the camera shows it.
        let [u, v] = scene.to_pixel(item.x, item.y);
        let [cu, cv] = code.centre();
        assert!(
            (cu - u).hypot(cv - v) < 4.0,
            "\"{}\" found at {cu:.1}, {cv:.1}, lies at {u:.1}, {v:.1}",
            want.text
        );
        let (s, c) = item.angle.to_radians().sin_cos();
        let ahead = scene.to_pixel(item.x + c, item.y + s);
        let turn = (-(ahead[1] - v)).atan2(ahead[0] - u).to_degrees();
        let off = (code.angle() - turn + 540.0).rem_euclid(360.0) - 180.0;
        // A barcode reads the same from either end: its turn is known to half a turn.
        let off = if want.rows == 1 {
            (off + 270.0).rem_euclid(180.0) - 90.0
        } else {
            off
        };
        assert!(
            off.abs() < 3.0,
            "\"{}\" reads at {:.1}°, lies at {turn:.1}°",
            want.text,
            code.angle()
        );
    }
    assert_eq!(read.len(), printed.len(), "{read:?}");
    eprintln!("{} codes read in {took:?}", read.len());
}

#[test]
fn only_the_kinds_asked_for_are_read() {
    let scene = Scene::codes();
    let frame = scene.render(None);
    let gray = Gray::of(&frame, Window::whole(&frame));
    let read = codes::read(&gray, &[CodeKind::Qr]);
    assert_eq!(read.len(), 3, "{read:?}");
    assert!(read.iter().all(|c| c.kind == CodeKind::Qr));
    // EAN-13 alone reads the UPC-A label as an EAN-13 with its leading 0.
    let read = codes::read(&gray, &[CodeKind::Ean13]);
    let mut texts: Vec<&str> = read.iter().map(|c| c.text.as_str()).collect();
    texts.sort();
    assert_eq!(texts, ["0036000291452", "4006381333931"]);
}
