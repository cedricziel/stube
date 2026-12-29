//! Reads the QR codes Stube draws.

/// What a camera reads from the QR code in `svg`, whose dark squares are one path of
/// `M<x> <y>h<width>v<height>h-<width>V<y>` steps.
#[must_use]
pub fn scan(svg: &str) -> String {
    let attribute = |name: &str| {
        let (_, after) = svg.split_once(&format!("{name}=\"")).unwrap();
        after.split_once('"').unwrap().0
    };
    let size: usize = attribute("width").parse().unwrap();
    let mut dark = vec![false; size * size];
    // After the light background.
    let (_, path) = svg.rsplit_once(" d=\"").unwrap();
    for step in path.split_once('"').unwrap().0.split('M').skip(1) {
        let numbers: Vec<usize> = step
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|number| number.parse().ok())
            .collect();
        let (x, y, width, height) = (numbers[0], numbers[1], numbers[2], numbers[3]);
        for row in y..y + height {
            dark[row * size + x..row * size + x + width].fill(true);
        }
    }
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(size, size, |x, y| {
        if dark[y * size + x] { 0 } else { 255 }
    });
    let codes = image.detect_grids();
    assert_eq!(codes.len(), 1);
    codes[0].decode().unwrap().1
}
