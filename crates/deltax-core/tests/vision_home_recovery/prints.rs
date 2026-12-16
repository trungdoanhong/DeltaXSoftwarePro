//! Inspect the actual vector files on every run, without external rasterizers.
//! Read the filled rectangles in the two formats back into a common pixel grid.
use deltax_vision::{charuco, frame::Frame};

pub fn check_grid(page: &str, width: i32, height: i32, square: u8, parity: u32) {
    let mut frame = Frame::filled(640, 640, [255; 3]);
    let scale = 64. / f64::from(square);
    let mut paint = |r: &str| {
        let mut v = r.split_whitespace().map(|n| n.parse::<f64>().unwrap());
        let [x, y, w, h] = std::array::from_fn(|_| v.next().unwrap());
        let pixel = |mm: f64, extent: i32| {
            ((mm - f64::from(extent) / 2.) * scale + 320.)
                .round()
                .clamp(0., 640.) as u32
        };
        for j in pixel(y, height)..pixel(y + h, height) {
            for i in pixel(x, width)..pixel(x + w, width) {
                frame.set(i, j, [0; 3]);
            }
        }
    };
    if page.starts_with("%PDF") {
        for r in page.lines().filter_map(|line| line.strip_suffix(" re")) {
            paint(r);
        }
    } else {
        let path = page
            .split_once("<path d=\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        for r in path.split('M').skip(1) {
            let (box_mm, back) = r.split_once("h-").unwrap();
            assert_eq!(
                box_mm.split_once('h').unwrap().1.split('v').next().unwrap(),
                back.trim_end_matches('Z')
            );
            paint(&box_mm.replace(['h', 'v'], " "));
        }
    }
    let found = charuco::find_on_sheet(&frame).unwrap();
    assert_eq!(
        (
            found.squares,
            found.parity,
            found.markers,
            found.corners.len()
        ),
        (8, parity, 32, 49)
    );
    for ([col, row], [x, y]) in found.corners {
        assert!((x - 64. * f64::from(col + 1)).abs() < 1.);
        assert!((y - 64. * f64::from(row + 1)).abs() < 1.);
    }
}

#[test]
fn shared_spec_covers_both_mounts_and_all_paper_sizes() {
    use deltax_contract::{
        charuco_spec,
        HomeBoard::{Base, Wrist},
        HomePaper::*,
        HomeSquares,
    };
    let spec = charuco_spec();
    assert_eq!(spec.grid, 8);
    assert_eq!(spec.corners(), 49);
    assert_eq!(spec.marker_share, 0.75);
    assert_eq!(spec.phone_parity, 0);
    assert_eq!((spec.parity[&Base], spec.parity[&Wrist]), (1, 0));
    assert!(spec.fits_mounts(HomeSquares::default()));
    let sizes = [A4, A3, A2, A1].map(|p| {
        let [w, h] = spec.paper[&p];
        assert!(h > w);
        u32::from(w - 2 * spec.margin) / spec.grid
    });
    assert_eq!(sizes, [23, 34, 50, 71]);
    assert_eq!(spec.min_square, 20);
}
