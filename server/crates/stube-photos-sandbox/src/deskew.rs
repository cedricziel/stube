//! Straightening a crooked scanned page before it is read: the angle of its text lines, found
//! on a copy a quarter the size by the projection of its dark pixels, and a rotation of the grey
//! bitmap. The bitmap is plain bytes, so no image library is needed.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixel coordinates of a page of at most 3,508 pixels a side"
)]

/// The longest side of a bitmap `pdftoppm` is asked for.
const MAX_SIDE: usize = 3508;
/// A page off by less is left as it is, in degrees.
const MIN_ANGLE: f64 = 0.2;
/// A page off by more is left as it is: the estimate is not trusted that far.
const MAX_ANGLE: f64 = 7.0;
/// How far the search goes, past [`MAX_ANGLE`] so that a peak at the limit is a real one.
const SEARCH: f64 = 8.0;
/// How much sharper than unrotated the lines must be for a page to be turned.
const GAIN: f64 = 1.05;

/// A binary grey bitmap.
pub(crate) struct Bitmap<'a> {
    width: usize,
    height: usize,
    pixels: &'a [u8],
}

/// Reads a `P5` bitmap of 8-bit grey pixels, as `pdftoppm -gray` writes it.
pub(crate) fn parse(bytes: &[u8]) -> Result<Bitmap<'_>, &'static str> {
    const BAD: &str = "not a grey bitmap";
    let mut rest = bytes.strip_prefix(b"P5").ok_or(BAD)?;
    let mut number = || -> Result<usize, &'static str> {
        let start = rest
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())
            .filter(|start| *start > 0)
            .ok_or(BAD)?;
        let digits = rest[start..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        let text = std::str::from_utf8(&rest[start..start + digits]).map_err(|_| BAD)?;
        rest = &rest[start + digits..];
        text.parse().map_err(|_| BAD)
    };
    let (width, height, maximum) = (number()?, number()?, number()?);
    let side = 1..=MAX_SIDE;
    if !side.contains(&width) || !side.contains(&height) || maximum != 255 {
        return Err(BAD);
    }
    match rest.split_first() {
        Some((space, pixels)) if space.is_ascii_whitespace() && pixels.len() == width * height => {
            Ok(Bitmap {
                width,
                height,
                pixels,
            })
        }
        _ => Err(BAD),
    }
}

/// The straightened bitmap, or `None` when the page is straight enough or shows no lines.
pub(crate) fn straighten(bytes: &[u8]) -> Result<Option<Vec<u8>>, &'static str> {
    let bitmap = parse(bytes)?;
    Ok(angle(&bitmap).map(|degrees| rotate(&bitmap, degrees)))
}

/// By how many degrees the text lines of the page fall to the right, when that is between
/// [`MIN_ANGLE`] and [`MAX_ANGLE`]. The lines may also run down a page scanned on its side.
pub(crate) fn angle(bitmap: &Bitmap<'_>) -> Option<f64> {
    let ink = ink(bitmap)?;
    let (mut best, mut best_score, mut downward) = (0.0, 0.0, false);
    for sideways in [false, true] {
        for step in -16..=16 {
            let degrees = f64::from(step) * (SEARCH / 16.0);
            let score = ink.sharpness(degrees, sideways);
            if score > best_score {
                (best, best_score, downward) = (degrees, score, sideways);
            }
        }
    }
    let coarse = best;
    for step in -10..=10 {
        let degrees = coarse + f64::from(step) * 0.05;
        let score = ink.sharpness(degrees, downward);
        if score > best_score {
            (best, best_score) = (degrees, score);
        }
    }
    let turn = (MIN_ANGLE - 1e-9..=MAX_ANGLE).contains(&best.abs())
        && best_score > ink.sharpness(0.0, downward) * GAIN;
    turn.then_some(best)
}

/// The dark pixels of the reduced page, measured from its middle.
struct Ink {
    points: Vec<(f64, f64)>,
    /// Half the sum of the reduced sides: no projection leaves this distance from the middle.
    reach: usize,
}

impl Ink {
    /// How sharply the dark pixels fall into lines at `degrees`: the sum of the squared steps
    /// between neighbouring rows, or columns for a page on its side, of their projection.
    fn sharpness(&self, degrees: f64, sideways: bool) -> f64 {
        let slope = degrees.to_radians().tan();
        let mut bins = vec![0_u32; 2 * self.reach + 2];
        for &(x, y) in &self.points {
            let at = if sideways {
                x + y * slope
            } else {
                y - x * slope
            };
            let bin = (at + self.reach as f64).round().max(0.0) as usize;
            if let Some(count) = bins.get_mut(bin) {
                *count += 1;
            }
        }
        bins.windows(2)
            .map(|pair| {
                let step = f64::from(pair[1]) - f64::from(pair[0]);
                step * step
            })
            .sum()
    }
}

/// The print on the page at a quarter of its size, or `None` when there is nothing that looks
/// like dark print on a light page: blank, black, a picture or noise.
fn ink(bitmap: &Bitmap<'_>) -> Option<Ink> {
    let (width, height) = (bitmap.width / 4, bitmap.height / 4);
    let mut small = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let sum: u32 = (0..16)
                .map(|n| u32::from(bitmap.pixels[(y * 4 + n / 4) * bitmap.width + x * 4 + n % 4]))
                .sum();
            small.push((sum / 16) as u8);
        }
    }
    let threshold = threshold(&small)?;
    let points: Vec<_> = small
        .iter()
        .enumerate()
        .filter(|(_, value)| **value <= threshold)
        .map(|(index, _)| {
            (
                (index % width) as f64 - width as f64 / 2.0,
                (index / width) as f64 - height as f64 / 2.0,
            )
        })
        .collect();
    let share = points.len() as f64 / small.len() as f64;
    (0.002..0.35).contains(&share).then(|| Ink {
        points,
        reach: width.max(height),
    })
}

/// The grey level that best parts print from paper (Otsu), or `None` without clear contrast.
fn threshold(pixels: &[u8]) -> Option<u8> {
    let mut histogram = [0_u64; 256];
    for &pixel in pixels {
        histogram[usize::from(pixel)] += 1;
    }
    let total = pixels.len() as f64;
    let sum: f64 = (0..256).map(|v| v as f64 * histogram[v] as f64).sum();
    let (mut below, mut below_sum, mut best) = (0.0, 0.0, None);
    let mut best_spread = 0.0;
    for level in 0..=u8::MAX {
        let count = histogram[usize::from(level)] as f64;
        below += count;
        below_sum += f64::from(level) * count;
        let above = total - below;
        if below == 0.0 || above == 0.0 {
            continue;
        }
        let gap = (sum - below_sum) / above - below_sum / below;
        let spread = below * above * gap * gap;
        if spread > best_spread {
            best_spread = spread;
            best = (gap >= 48.0).then_some(level);
        }
    }
    best
}

/// The page turned back by `degrees` around its middle, on a canvas that keeps its corners;
/// what the page does not cover is white.
fn rotate(bitmap: &Bitmap<'_>, degrees: f64) -> Vec<u8> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (from_width, from_height) = (bitmap.width as f64, bitmap.height as f64);
    let width = (from_width * cos + from_height * sin.abs()).ceil() as usize;
    let height = (from_width * sin.abs() + from_height * cos).ceil() as usize;
    let header = format!("P5\n{width} {height}\n255\n");
    let mut out = Vec::with_capacity(header.len() + width * height);
    out.extend_from_slice(header.as_bytes());
    let grey = |x: isize, y: isize| -> f64 {
        let inside =
            (0..bitmap.width as isize).contains(&x) && (0..bitmap.height as isize).contains(&y);
        if inside {
            f64::from(bitmap.pixels[y as usize * bitmap.width + x as usize])
        } else {
            255.0
        }
    };
    for row in 0..height {
        let v = row as f64 - (height as f64 - 1.0) / 2.0;
        for column in 0..width {
            let u = column as f64 - (width as f64 - 1.0) / 2.0;
            let x = (from_width - 1.0) / 2.0 + u * cos - v * sin;
            let y = (from_height - 1.0) / 2.0 + u * sin + v * cos;
            let (left, top) = (x.floor(), y.floor());
            let (fx, fy) = (x - left, y - top);
            let (left, top) = (left as isize, top as isize);
            let upper = grey(left, top) * (1.0 - fx) + grey(left + 1, top) * fx;
            let lower = grey(left, top + 1) * (1.0 - fx) + grey(left + 1, top + 1) * fx;
            out.push((upper * (1.0 - fy) + lower * fy).round() as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{angle, parse, straighten};

    const WIDTH: usize = 1240;
    const HEIGHT: usize = 1754;

    fn pgm(width: usize, height: usize, pixels: &[u8]) -> Vec<u8> {
        let mut bytes = format!("P5\n{width} {height}\n255\n").into_bytes();
        bytes.extend_from_slice(pixels);
        bytes
    }

    /// A page of words in lines, tilted by `degrees`; with `sideways` the lines run down.
    fn page(degrees: f64, sideways: bool) -> Vec<u8> {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (width, height) = if sideways {
            (HEIGHT, WIDTH)
        } else {
            (WIDTH, HEIGHT)
        };
        let mut pixels = vec![235_u8; width * height];
        for (index, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = (
                (index % width) as f64 - width as f64 / 2.0,
                (index / width) as f64 - height as f64 / 2.0,
            );
            // Where this pixel lies on the straight page.
            let (u, v) = (x * cos + y * sin, y * cos - x * sin);
            let (along, down) = if sideways { (v, -u) } else { (u, v) };
            let (along, down) = (along + 620.0, down + 877.0);
            let in_line = (200.0..1500.0).contains(&down) && down % 64.0 < 18.0;
            let in_word = (100.0..1100.0).contains(&along) && along % 130.0 < 104.0;
            if in_line && in_word {
                *pixel = 30;
            }
        }
        pgm(width, height, &pixels)
    }

    fn angle_of(bytes: &[u8]) -> Option<f64> {
        angle(&parse(bytes).ok()?)
    }

    #[test]
    fn the_angle_of_a_tilted_page_is_found() {
        for sideways in [false, true] {
            for degrees in [-4.0, -2.5, -0.5, 1.0, 4.0, 6.5] {
                let crooked = page(degrees, sideways);
                let found = angle_of(&crooked);
                assert!(
                    found.is_some_and(|found| (found - degrees).abs() <= 0.2),
                    "{degrees} {sideways}: {found:?}"
                );
                let straight = straighten(&crooked).ok().flatten();
                assert!(straight.is_some(), "{degrees}");
                assert_eq!(angle_of(&straight.unwrap_or_default()), None, "{degrees}");
            }
        }
    }

    #[test]
    fn a_straight_or_empty_page_is_left_alone() {
        let mut state = 4711_u64;
        let noise: Vec<u8> = std::iter::repeat_with(|| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        })
        .take(WIDTH * HEIGHT)
        .collect();
        for bytes in [
            page(0.0, false),
            page(0.1, false),
            page(0.0, true),
            pgm(WIDTH, HEIGHT, &vec![255; WIDTH * HEIGHT]),
            pgm(WIDTH, HEIGHT, &vec![0; WIDTH * HEIGHT]),
            pgm(WIDTH, HEIGHT, &noise),
            pgm(1, 1, &[0]),
        ] {
            assert_eq!(straighten(&bytes), Ok(None));
        }
    }

    #[test]
    fn a_malformed_bitmap_is_refused() {
        for bytes in [
            &b""[..],
            b"P6\n1 1\n255\n\0\0\0",
            b"P5\n",
            b"P5\n2 2\n255\n\0",
            b"P5\n1 1\n255\n\0\0",
            b"P5\n1 1\n65535\n\0\0",
            b"P5\n0 1\n255\n",
            b"P5\n-1 1\n255\n\0",
            b"P5\n4000 1\n255\n",
            b"P5\n99999999999999999999 1\n255\n",
        ] {
            assert!(straighten(bytes).is_err(), "{}", bytes.escape_ascii());
        }
    }
}
