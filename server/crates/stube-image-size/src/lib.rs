//! The pixel size of an image, read from its header without decoding it.

pub mod heif;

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
    use super::raster_size;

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
