//! Printed text, measured: on the text practice camera every label's lot number and date
//! are known, so what is read can be judged against what was printed and where.

use deltax_contract::*;
use deltax_vision::scene::printed_texts;
use deltax_vision::{VisionService, SIM_TEXT_CAMERA, TEXT_PRACTICE_JOB};

/// The robot point of the middle of line `line` of label `label`, and the way it reads.
fn line_at(vision: &VisionService, label: usize, line: usize) -> ([f64; 2], f64) {
    let item = &vision.texts_scene().items[label];
    let (along, across) = printed_texts()[label].line_centre(line);
    let (s, c) = item.angle.to_radians().sin_cos();
    (
        [
            item.x + along * c - across * s,
            item.y + along * s + across * c,
        ],
        item.angle,
    )
}

#[test]
fn the_text_practice_reads_every_lot_and_date_where_it_lies() {
    let vision = VisionService::new();
    let job = vision.practice_text().unwrap();
    // Every digit was taught, and the letters of the formats.
    let font = job.parts[0].font.as_ref().unwrap();
    let known: String = font.glyphs.iter().map(|g| g.ch.as_str()).collect();
    for c in "0123456789LOTEXPABC-".chars() {
        assert!(known.contains(c), "{c} not taught: {known}");
    }
    let started = std::time::Instant::now();
    let detection = vision.detect(TEXT_PRACTICE_JOB, None).unwrap();
    let took = started.elapsed();
    assert_eq!(detection.list, "Labels");
    let mut worst = (0.0f64, 0.0f64);
    let mut read = Vec::new();
    for (label, printed) in printed_texts().iter().enumerate() {
        for (line, text) in printed.lines.iter().enumerate() {
            let (at, angle) = line_at(&vision, label, line);
            let found = detection.parts.iter().find(|p| {
                let (x, y) = (p.x.unwrap(), p.y.unwrap());
                (x - at[0]).hypot(y - at[1]) < 3.0
            });
            // The scratched date and the date never printed are not read.
            let readable = !(text.is_empty() || line == 1 && printed.scratch.is_some());
            let Some(found) = found else {
                assert!(!readable, "label {label}: \"{text}\" was not read");
                continue;
            };
            assert!(readable, "label {label} line {line}: read {found:?}");
            assert_eq!(found.text.as_deref(), Some(*text), "label {label}");
            assert_eq!(found.part, line as u32 + 1, "{text}");
            assert_eq!(found.code, None);
            let off = (found.x.unwrap() - at[0]).hypot(found.y.unwrap() - at[1]);
            let turn =
                ((found.angle_robot.unwrap() - angle + 540.0).rem_euclid(360.0) - 180.0).abs();
            worst = (worst.0.max(off), worst.1.max(turn));
            read.push((*text, found.score));
        }
    }
    println!(
        "{} lines read, each within {:.2} mm and {:.1}°, in {took:?}: {read:?}",
        read.len(),
        worst.0,
        worst.1
    );
    assert_eq!(read.len(), 10);
    assert_eq!(detection.parts.len(), 10, "{:#?}", detection.parts);
    assert!(worst.0 < 1.0 && worst.1 < 2.0, "{worst:?}");
}

#[test]
fn a_line_is_taught_from_a_box_drawn_round_it() {
    let vision = VisionService::new();
    let job = vision
        .save_job(VisionJob {
            name: "Dates".into(),
            camera: Some(SIM_TEXT_CAMERA.into()),
            ..VisionJob::default()
        })
        .unwrap();
    vision
        .frame(&job.id, FrameOptions::default(), None)
        .unwrap();
    // The date line of the first label: a new part reading that format.
    let proposal = vision
        .teach(&job.id, vision.practice_text_box(0, 1), None)
        .unwrap();
    let part = &proposal.part;
    assert_eq!(
        part.finder,
        Finder::Text {
            format: "EXP 9999-99-99".into(),
            min_score: 0.75,
        }
    );
    let font = part.font.as_ref().unwrap();
    assert!(font.dark);
    assert!((font.height - 21.0).abs() < 2.0, "height {}", font.height);
    // Only the digits of "2027-03-18" are known: the other dates do not read yet.
    assert_eq!(proposal.found, 2, "{proposal:?}");
    let mut job = vision.job(&job.id).unwrap();
    job.parts.push(proposal.part.clone());
    let job = vision.save_job(job).unwrap();
    // More samples for the same part: the dates of the other labels lying straight.
    let mut more = vision.practice_text_box(4, 1);
    more.part = Some(job.parts[0].id);
    let proposal = vision.teach(&job.id, more, None).unwrap();
    assert_eq!(proposal.part.id, job.parts[0].id);
    assert_eq!(proposal.found, 3, "{proposal:?}");
    // A box that holds both lines, or a wrong text, is refused with what to do.
    let mut both = vision.practice_text_box(0, 0);
    both.height *= 3.0;
    both.y -= both.height / 3.0;
    let err = vision.teach(&job.id, both, None).unwrap_err();
    assert!(err.message.contains("one line"), "{}", err.message);
    let mut wrong = vision.practice_text_box(0, 0);
    wrong.text = Some("LOT 4471".into());
    assert!(vision.teach(&job.id, wrong, None).is_err());
    // A format naming a character not taught is refused on save.
    let mut job = vision.job(&job.id).unwrap();
    job.parts[0].finder = Finder::Text {
        format: "BBD 9999".into(),
        min_score: 0.75,
    };
    let err = vision.save_job(job).unwrap_err();
    assert!(err.message.contains("not taught"), "{}", err.message);
}

#[test]
#[ignore]
fn picture_with_boxes() {
    let vision = VisionService::new();
    let mut frame = vision.texts_scene().render(None);
    for (label, line) in [(0, 0), (0, 1), (2, 0), (4, 0), (4, 1)] {
        let b = vision.practice_text_box(label, line);
        let (x0, y0, x1, y1) = (b.x, b.y, b.x + b.width, b.y + b.height);
        for (a, c) in [
            ([x0, y0], [x1, y0]),
            ([x1, y0], [x1, y1]),
            ([x1, y1], [x0, y1]),
            ([x0, y1], [x0, y0]),
        ] {
            frame.draw_line(a, c, [255, 0, 0], 1.0);
        }
    }
    std::fs::write(
        std::env::var("PICTURE").unwrap(),
        frame.to_jpeg(92).unwrap(),
    )
    .unwrap();
}
