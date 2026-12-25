//! True-size vector pages for the two simulated mounts. All layout uses millimetres.
use super::check_squares;
use crate::{charuco_spec, Engine, Error, HomeBoard, HomeFormat, HomePrint, Result};
use deltax_vision::{
    charuco,
    document::{Page, SvgInk},
};
use std::path::Path;

impl Engine {
    pub fn export_home_board(
        &self,
        device: &str,
        request: HomePrint,
        dest: &str,
        origin: deltax_contract::CommandOrigin,
    ) -> Result<()> {
        Self::ensure_at_the_computer(&origin, "write a file on it")?;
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
    let spec = charuco_spec();
    let (name, square) = match board {
        HomeBoard::Base => ("BASE", squares.base),
        HomeBoard::Wrist => ("WRIST", squares.wrist),
    };
    let [w, h] = spec.paper[&paper].map(f64::from);
    let s = f64::from(square);
    let n = spec.grid;
    let side = f64::from(n) * s;
    let left = (w - side) / 2.;
    if left < f64::from(spec.margin) {
        return Err(Error::invalid(
            "board does not fit paper with the required margin",
        ));
    }
    let top = (h - side) / 2.;
    let mut page = Page::new(w, h);
    let label = format!(
        "DELTA X   /   ELBOT   /   {name}     +     {n} x {n}     +     {square} mm     +     {paper:?}    100%"
    );
    page.label(left, top - 12., label);
    charuco::sheet_ink(n, spec.parity[&board], s, spec.marker_share, |x, y, a| {
        page.rect(left + x, top + y, a, a)
    });
    let y = top + side + 24.;
    page.rect(left, y, 100., 0.5);
    for i in 0..=10 {
        page.rect(
            left + f64::from(i) * 10. - 0.2,
            y - 1.,
            0.4,
            if i % 5 == 0 { 4. } else { 2.5 },
        );
    }
    page.label(left + 104., y + 1.5, "100 mm");
    match format {
        HomeFormat::Pdf => page.pdf(),
        HomeFormat::Svg => Ok(page.svg(SvgInk::Path)),
    }
}
