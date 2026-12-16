//! One printable page of black rectangles and labels. All coordinates are in
//! millimetres from the top left. File access stays with the caller.
use deltax_contract::{Error, Result};
use std::fmt::Write;

pub struct Page {
    width: f64,
    height: f64,
    ink: Vec<[f64; 4]>,
    labels: Vec<(f64, f64, String)>,
}

impl Page {
    pub fn new(width: f64, height: f64) -> Self {
        Self {
            width,
            height,
            ink: Vec::new(),
            labels: Vec::new(),
        }
    }

    pub fn rect(&mut self, x: f64, y: f64, width: f64, height: f64) {
        self.ink.push([x, y, width, height]);
    }

    pub fn label(&mut self, x: f64, y: f64, text: impl Into<String>) {
        self.labels.push((x, y, text.into()));
    }

    /// A single path prevents seams between adjacent cells. The phone sheet
    /// also supports the original individually addressable SVG rectangles.
    pub fn svg(&self, style: SvgInk) -> String {
        let (w, h) = (self.width, self.height);
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">
<rect width="{w}" height="{h}" fill="white"/>
"#
        );
        match style {
            SvgInk::Path => {
                svg.push_str("<path d=\"");
                for [x, y, a, b] in &self.ink {
                    write!(svg, "M{x} {y}h{a}v{b}h-{a}Z").unwrap();
                }
                svg.push_str("\"/>\n");
            }
            SvgInk::Rects => {
                svg.push_str("<g shape-rendering=\"crispEdges\">\n");
                for [x, y, a, b] in &self.ink {
                    writeln!(
                        svg,
                        r#"<rect x="{x:.3}" y="{y:.3}" width="{a:.3}" height="{b:.3}"/>"#
                    )
                    .unwrap();
                }
                svg.push_str("</g>\n");
            }
        }
        for (x, y, label) in &self.labels {
            let text = label
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            writeln!(
                svg,
                r#"<text x="{x}" y="{y}" font-family="sans-serif" font-size="4">{text}</text>"#
            )
            .unwrap();
        }
        svg.push_str("</svg>\n");
        svg
    }

    pub fn pdf(&self) -> Result<String> {
        const PT: f64 = 72. / 25.4;
        let (width, height) = (self.width * PT, self.height * PT);
        let mut stream = format!("{PT} 0 0 -{PT} 0 {height} cm\n");
        for [x, y, a, b] in &self.ink {
            writeln!(stream, "{x} {y} {a} {b} re").unwrap();
        }
        stream.push_str("f\n");
        for (x, y, label) in &self.labels {
            if !label.bytes().all(|b| (32..=126).contains(&b)) {
                return Err(Error::invalid("PDF labels require printable ASCII"));
            }
            let text = label
                .replace('\\', "\\\\")
                .replace('(', "\\(")
                .replace(')', "\\)");
            writeln!(stream, "BT /F1 4 Tf 1 0 0 -1 {x} {y} Tm ({text}) Tj ET").unwrap();
        }
        Ok(pdf(width, height, stream))
    }
}

pub enum SvgInk {
    Path,
    Rects,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_data_in_both_formats() {
        let mut p = Page::new(210., 297.);
        p.label(5., 6., r"A & <B> (C) \");
        assert!(p.svg(SvgInk::Path).contains("A &amp; &lt;B&gt;"));
        assert!(p.pdf().unwrap().contains(r"A & <B> \(C\) \\"));
        p.label(5., 7., "×");
        assert!(p.pdf().is_err());
    }
}
