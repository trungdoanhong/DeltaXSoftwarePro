//! True-size vector pages for the two simulated mounts. All layout uses millimetres.
use super::{
    camera::{BASE_PARITY, MARKER_SHARE, WRIST_PARITY},
    check_squares,
};
use crate::{Engine, Error, HomeBoard, HomeFormat, HomePaper, HomePrint, Result};
use deltax_vision::charuco;
use std::{fmt::Write, path::Path};

impl Engine {
    pub fn export_home_board(&self, device: &str, request: HomePrint, dest: &str) -> Result<()> {
        self.check_home_simulator(device)?;
        let path = Path::new(dest);
        let extension = match request.format {
            HomeFormat::Pdf => "pdf",
            HomeFormat::Svg => "svg",
        };
        if !path.is_absolute()
            || path.is_symlink()
            || !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(std::ffi::OsStr::new(extension)))
        {
            return Err(Error::invalid(format!("select a .{extension} file")));
        }
        std::fs::write(path, page(request)?)?;
        Ok(())
    }
}

fn page(request: HomePrint) -> Result<String> {
    let HomePrint {
        board,
        paper,
        squares,
        format,
    } = request;
    check_squares(squares)?;
    let (name, square, parity) = match board {
        HomeBoard::Base => ("BASE", squares.base, BASE_PARITY),
        HomeBoard::Wrist => ("WRIST", squares.wrist, WRIST_PARITY),
    };
    let (w, h) = match paper {
        HomePaper::A1 => (594., 841.),
        HomePaper::A2 => (420., 594.),
        HomePaper::A3 => (297., 420.),
        HomePaper::A4 => (210., 297.),
    };
    let s = f64::from(square);
    let side = 8. * s;
    let left = (w - side) / 2.;
    if left < 10. {
        return Err(Error::invalid(
            "board does not fit paper with a 10 mm margin",
        ));
    }
    let top = (h - side) / 2.;
    let label = format!("DELTA X   /   ELBOT   /   {name}     +     8 x 8     +     {square} mm     +     {paper:?}    100%");
    let mut ink = String::new();
    let mut rect = |x: f64, y: f64, a: f64, b: f64| {
        // One filled path avoids white seams between adjacent marker cells.
        match format {
            HomeFormat::Pdf => writeln!(ink, "{x} {y} {a} {b} re"),
            HomeFormat::Svg => write!(ink, "M{x} {y}h{a}v{b}h-{a}Z"),
        }
        .unwrap();
    };
    charuco::sheet_ink(8, parity, s, MARKER_SHARE, |x, y, a| {
        rect(left + x, top + y, a, a)
    });
    let y = top + side + 24.;
    rect(left, y, 100., 0.5);
    for i in 0..=10 {
        rect(
            left + f64::from(i) * 10. - 0.2,
            y - 1.,
            0.4,
            if i % 5 == 0 { 4. } else { 2.5 },
        );
    }
    let texts = [
        (left, top - 12., label.as_str()),
        (left + 104., y + 1.5, "100 mm"),
    ];
    match format {
        HomeFormat::Svg => {
            let mut svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">
<rect width="{w}" height="{h}" fill="white"/>
<path d="{ink}"/>
"##
            );
            for (x, y, text) in texts {
                writeln!(
                    svg,
                    r#"<text x="{x}" y="{y}" font-family="sans-serif" font-size="4">{text}</text>"#
                )
                .unwrap();
            }
            svg.push_str("</svg>\n");
            Ok(svg)
        }
        HomeFormat::Pdf => {
            const PT: f64 = 72. / 25.4;
            let (width, height) = (w * PT, h * PT);
            let mut stream = format!("{PT} 0 0 -{PT} 0 {height} cm\n{ink}f\n");
            for (x, y, text) in texts {
                writeln!(stream, "BT /F1 4 Tf 1 0 0 -1 {x} {y} Tm ({text}) Tj ET").unwrap();
            }
            Ok(pdf(width, height, stream))
        }
    }
}

// One ASCII page with fixed labels, a built-in font and no external resources.
fn pdf(width: f64, height: f64, stream: String) -> String {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /ViewerPreferences << /PrintScaling /None >> >>".into(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.6} {height:.6}] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        format!("<< /Length {} >>\nstream\n{stream}endstream",stream.len()),
    ];
    let count = objects.len() + 1;
    let mut out = String::from("%PDF-1.6\n");
    let mut xref = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for (i, obj) in objects.iter().enumerate() {
        writeln!(xref, "{:010} 00000 n ", out.len()).unwrap();
        writeln!(out, "{} 0 obj\n{obj}\nendobj", i + 1).unwrap();
    }
    let offset = out.len();
    writeln!(
        out,
        "{xref}trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF"
    )
    .unwrap();
    out
}
