//! Convert a split image to measured corner pairs in calibrated pixels.
use super::geometry::Observation;
use crate::{charuco_spec, HomeBoard, HomeSquares};
use deltax_vision::{
    charuco,
    frame::Frame,
    pose::{self, View},
};

pub fn detect(
    frame: &Frame,
    squares: HomeSquares,
    split: u32,
    size: [u32; 2],
) -> Result<Observation, String> {
    let spec = charuco_spec();
    if split == 0
        || split >= frame.width
        || size.contains(&0)
        || frame.height == 0
        || u64::from(frame.width) * u64::from(size[1])
            != u64::from(frame.height) * u64::from(size[0])
    {
        return Err("frame does not match calibration".into());
    }
    let scale = f64::from(frame.width) / f64::from(size[0]);
    let nominal = |p: f64| (p + 0.5) / scale - 0.5;
    let sheet = |x0, x1, square, parity| -> Result<View, String> {
        let found = charuco::find_on_sheet(&frame.crop(x0, 0, x1, frame.height))?;
        if found.squares != spec.grid
            || found.parity != parity
            || found.corners.len() != spec.corners()
        {
            return Err("unexpected board".into());
        }
        Ok(found
            .corners
            .into_iter()
            .map(|(at, [x, y])| {
                (
                    pose::sheet_point(at, spec.grid, square),
                    [nominal(x + f64::from(x0)), nominal(y)],
                )
            })
            .collect())
    };
    Ok(Observation {
        squares,
        base: sheet(0, split, squares.base.into(), spec.parity[&HomeBoard::Base])?,
        wrist: sheet(
            split,
            frame.width,
            squares.wrist.into(),
            spec.parity[&HomeBoard::Wrist],
        )?,
    })
}
