//! What an image's container says, read without decoding it: its pixel size, and the
//! metadata a preview must not carry.

pub mod heif;
pub mod webp;

/// The pixel size of a JPEG, PNG, WebP, GIF, AVIF or HEIF image, or `None` when its header
/// does not say. A GIF says the size of its canvas.
#[must_use]
pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    heif::display_size(bytes)
        .or_else(|| gif_size(bytes))
        .or_else(|| raster_size(bytes))
}

fn gif_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let screen = bytes
        .strip_prefix(b"GIF87a")
        .or_else(|| bytes.strip_prefix(b"GIF89a"))?;
    let side = |at: usize| {
        let pair: [u8; 2] = screen.get(at..at + 2)?.try_into().ok()?;
        Some(u32::from(u16::from_le_bytes(pair))).filter(|side| *side > 0)
    };
    Some((side(0)?, side(2)?))
}

/// The stored size of a raster image (JPEG, PNG or WebP), in pixels, or `None` when its header
/// does not say. An EXIF orientation is not applied.
#[must_use]
pub fn raster_size(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::{raster_size, size};

    #[test]
    fn a_gif_header_says_its_size() {
        assert_eq!(size(b"GIF89a\x40\x01\xf0\x00\x00\x00"), Some((320, 240)));
        assert_eq!(size(b"GIF89a\x40\x01"), None);
    }

    #[test]
    fn an_avif_container_says_its_size() {
        let boxed = |kind: &[u8], body: &[u8]| {
            let length = u32::try_from(body.len() + 8).unwrap_or_default();
            [&length.to_be_bytes()[..], kind, body].concat()
        };
        let mut ispe = vec![0; 4];
        ispe.extend([640_u32, 480].iter().flat_map(|side| side.to_be_bytes()));
        let properties = boxed(b"ipco", &boxed(b"ispe", &ispe));
        // One association: item 1 has property 1.
        let associations = boxed(b"ipma", &[0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 1]);
        let meta = [
            vec![0; 4],
            boxed(b"pitm", &[0, 0, 0, 0, 0, 1]),
            boxed(b"iprp", &[properties, associations].concat()),
        ]
        .concat();
        let file = [boxed(b"ftyp", b"avif\0\0\0\0avif"), boxed(b"meta", &meta)].concat();

        assert_eq!(size(&file), Some((640, 480)));
    }

    #[test]
    fn a_png_header_says_its_size() -> Result<(), Box<dyn std::error::Error>> {
        let mut png = Vec::new();
        image::RgbImage::new(3, 2)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;

        assert_eq!(raster_size(&png), Some((3, 2)));
        assert_eq!(raster_size(&png[..20]), None);
        Ok(())
    }
}
