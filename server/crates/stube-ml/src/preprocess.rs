//! Bounded image decoding and per-model preprocessing.

use std::io::Cursor;

use exif::{In, Reader, Tag};
use image::{DynamicImage, ImageReader, imageops::FilterType};

/// Maximum encoded image size accepted by the worker.
pub const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
/// Maximum decoded pixel count accepted by the worker.
pub const MAX_IMAGE_PIXELS: u64 = 50_000_000;
/// How many times the shorter side the longer one may be. Scaling enlarges a very narrow
/// picture far beyond its own pixels, so the pixel limit alone does not bound the memory.
const MAX_ASPECT_RATIO: u32 = 100;

/// Image resize policy recorded in the model catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeMode {
    /// Scale both dimensions to the model's square input.
    Exact,
    /// Scale the shorter edge to input, preserving aspect ratio.
    ShortestEdge,
}

/// Image crop policy recorded in the model catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropMode {
    /// Take a centered square after shortest-edge resize.
    Center,
    /// Keep the full image after exact resize.
    None,
}

/// Per-model preprocessing constants.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreprocessConfig {
    /// Square model input edge.
    pub input: u32,
    /// Resize method.
    pub resize: ResizeMode,
    /// Crop method.
    pub crop: CropMode,
    /// RGB channel means in [0, 1].
    pub mean: [f32; 3],
    /// RGB channel standard deviations.
    pub std: [f32; 3],
}

/// Preprocessed RGB input in NCHW order, with the batch dimension omitted.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageTensor {
    /// Normalized planar RGB values.
    pub data: Vec<f32>,
    /// Decoded source width after EXIF orientation.
    pub source_width: u32,
    /// Decoded source height after EXIF orientation.
    pub source_height: u32,
}

/// Why an image could not be decoded or prepared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ImageError {
    /// Encoded image is over 32 MiB.
    #[error("image exceeds 32 MiB")]
    TooManyBytes,
    /// Header declares more than 50 megapixels.
    #[error("image exceeds 50 megapixels")]
    TooLarge,
    /// Header declares a longer side of more than 100 times the shorter one.
    #[error("image is too narrow")]
    TooNarrow,
    /// Corrupt or unrecognizable encoded image.
    #[error("image is invalid")]
    Invalid,
    /// Valid image format is not one of JPEG, PNG or WebP.
    #[error("image format is unsupported")]
    Unsupported,
    /// Catalog preprocessing configuration is inconsistent.
    #[error("image preprocessing configuration is invalid")]
    InvalidConfig,
}

/// Decode and preprocess an image, checking its dimensions before pixel allocation.
///
/// # Errors
///
/// Returns [`ImageError`] for an oversized, unsupported, corrupt, or invalid image.
pub fn decode_and_preprocess(
    bytes: &[u8],
    config: &PreprocessConfig,
) -> Result<ImageTensor, ImageError> {
    decode_and_preprocess_with_pixel_limit(bytes, config, MAX_IMAGE_PIXELS)
}

/// Decodes a supported image with its EXIF orientation applied, checking size first.
///
/// # Errors
///
/// Returns [`ImageError`] for an oversized, unsupported, or invalid image.
pub fn decode_image(bytes: &[u8]) -> Result<DynamicImage, ImageError> {
    decode_image_with_pixel_limit(bytes, MAX_IMAGE_PIXELS)
}

fn decode_and_preprocess_with_pixel_limit(
    bytes: &[u8],
    config: &PreprocessConfig,
    max_pixels: u64,
) -> Result<ImageTensor, ImageError> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(ImageError::TooManyBytes);
    }
    if config.input == 0
        || config.mean.iter().any(|value| !value.is_finite())
        || config
            .std
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
    {
        return Err(ImageError::InvalidConfig);
    }

    let image = decode_image_with_pixel_limit(bytes, max_pixels)?;
    let (source_width, source_height) = (image.width(), image.height());
    let image = match (config.resize, config.crop) {
        (ResizeMode::Exact, CropMode::None) => {
            image.resize_exact(config.input, config.input, FilterType::CatmullRom)
        }
        (ResizeMode::ShortestEdge, CropMode::Center) => {
            let (width, height, left, top) =
                shortest_edge_crop(source_width, source_height, config.input);
            image
                .resize_exact(width, height, FilterType::CatmullRom)
                .crop_imm(left, top, config.input, config.input)
        }
        _ => return Err(ImageError::InvalidConfig),
    };

    let rgb = image.to_rgb32f();
    let plane = (config.input * config.input) as usize;
    let mut data = vec![0.0; plane * 3];
    for (x, y, pixel) in rgb.enumerate_pixels() {
        let index = (y * config.input + x) as usize;
        for channel in 0..3 {
            data[channel * plane + index] =
                (pixel[channel] - config.mean[channel]) / config.std[channel];
        }
    }
    Ok(ImageTensor {
        data,
        source_width,
        source_height,
    })
}

/// The size after scaling the shorter edge to `input`, and the corner of the centred square.
///
/// The longer edge is rounded down and half a pixel of the corner goes to the even side, as in
/// the library the models were trained with. One pixel more moves the whole picture, and the
/// embedding with it. Decoding refuses pictures beyond [`MAX_ASPECT_RATIO`], which bounds the
/// longer edge.
fn shortest_edge_crop(width: u32, height: u32, input: u32) -> (u32, u32, u32, u32) {
    let short = u64::from(width.min(height).max(1));
    let scaled =
        |edge: u32| u32::try_from(u64::from(edge) * u64::from(input) / short).unwrap_or(u32::MAX);
    let corner = |edge: u32| {
        let half = (edge - input) / 2;
        half + ((edge - input) & half & 1)
    };
    let (width, height) = (scaled(width), scaled(height));
    (width, height, corner(width), corner(height))
}

fn decode_image_with_pixel_limit(
    bytes: &[u8],
    max_pixels: u64,
) -> Result<DynamicImage, ImageError> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(ImageError::TooManyBytes);
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| ImageError::Invalid)?;
    let Some(format) = reader.format() else {
        return Err(ImageError::Invalid);
    };
    if !matches!(
        format,
        image::ImageFormat::Jpeg | image::ImageFormat::Png | image::ImageFormat::WebP
    ) {
        return Err(ImageError::Unsupported);
    }
    let (width, height) = reader.into_dimensions().map_err(|_| ImageError::Invalid)?;
    if u64::from(width) * u64::from(height) > max_pixels {
        return Err(ImageError::TooLarge);
    }
    if width.max(height) > width.min(height).saturating_mul(MAX_ASPECT_RATIO) {
        return Err(ImageError::TooNarrow);
    }
    let mut image = reader_no_guesses(bytes)?;
    image = apply_orientation(image, exif_orientation(bytes));
    Ok(image)
}

fn reader_no_guesses(bytes: &[u8]) -> Result<DynamicImage, ImageError> {
    image::load_from_memory(bytes).map_err(|_| ImageError::Invalid)
}

fn exif_orientation(bytes: &[u8]) -> u16 {
    Reader::new()
        .read_from_container(&mut Cursor::new(bytes))
        .ok()
        .and_then(|exif| exif.get_field(Tag::Orientation, In::PRIMARY).cloned())
        .and_then(|field| field.value.get_uint(0))
        .and_then(|value| u16::try_from(value).ok())
        .filter(|value| (1..=8).contains(value))
        .unwrap_or(1)
}

fn apply_orientation(image: DynamicImage, orientation: u16) -> DynamicImage {
    match orientation {
        2 => image.fliph(),
        3 => image.rotate180(),
        4 => image.flipv(),
        5 => image.rotate90().fliph(),
        6 => image.rotate90(),
        7 => image.rotate270().fliph(),
        8 => image.rotate270(),
        _ => image,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder as _;

    #[test]
    fn longer_edge_is_rounded_down_and_the_crop_is_centred_as_in_training() {
        for (size, expected) in [
            ((640, 480), (298, 224, 37, 0)),
            ((640, 427), (335, 224, 56, 0)),
            ((425, 640), (224, 337, 0, 56)),
            ((640, 458), (313, 224, 44, 0)),
            ((100, 100), (224, 224, 0, 0)),
        ] {
            assert_eq!(
                shortest_edge_crop(size.0, size.1, 224),
                expected,
                "{size:?}"
            );
        }
    }

    #[test]
    fn bomb_rejected_before_decode() {
        let pixels = image::RgbImage::from_pixel(2, 2, image::Rgb([20, 40, 60]));
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&pixels, 2, 2, image::ExtendedColorType::Rgb8)
            .unwrap();
        let idat = png
            .windows(4)
            .position(|chunk| chunk == b"IDAT")
            .expect("encoded PNG has an IDAT chunk");
        png[idat + 4] ^= 0xff;

        assert_eq!(
            decode_and_preprocess_with_pixel_limit(&png, &config(224), 3).unwrap_err(),
            ImageError::TooLarge
        );
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let pixels = image::RgbImage::from_pixel(width, height, image::Rgb([20, 40, 60]));
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&pixels, width, height, image::ExtendedColorType::Rgb8)
            .unwrap();
        png
    }

    #[test]
    fn very_narrow_picture_is_refused_in_every_mode() {
        let shortest_edge = shortest_edge_config(224);
        let exact = config(224);
        for (width, height) in [(1, 101), (101, 1), (2, 201)] {
            let bytes = png(width, height);

            for config in [&shortest_edge, &exact] {
                assert_eq!(
                    decode_and_preprocess(&bytes, config).unwrap_err(),
                    ImageError::TooNarrow,
                    "{width}x{height}"
                );
            }
            assert_eq!(decode_image(&bytes).unwrap_err(), ImageError::TooNarrow);
        }
    }

    #[test]
    fn panorama_is_read() {
        for (width, height) in [(1000, 50), (50, 1000), (1, 100)] {
            for config in [shortest_edge_config(224), config(224)] {
                let tensor = decode_and_preprocess(&png(width, height), &config).unwrap();

                assert_eq!(tensor.data.len(), 3 * 224 * 224, "{width}x{height}");
            }
        }
    }

    #[test]
    fn malformed_image_is_invalid() {
        assert_eq!(
            decode_and_preprocess(b"\x89PNG\r\n\x1a\n", &config(224)).unwrap_err(),
            ImageError::Invalid
        );
    }

    #[test]
    fn unrecognized_bytes_are_invalid() {
        assert_eq!(
            decode_and_preprocess(b"broken", &config(224)).unwrap_err(),
            ImageError::Invalid
        );
    }

    #[test]
    fn recognized_unsupported_formats_are_unsupported() {
        assert_eq!(
            decode_and_preprocess(b"GIF89a", &config(224)).unwrap_err(),
            ImageError::Unsupported
        );
    }

    #[test]
    fn exif_orientation_applied() {
        let pixels = image::RgbImage::from_pixel(3, 2, image::Rgb([20, 40, 60]));
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
            .encode_image(&DynamicImage::ImageRgb8(pixels))
            .unwrap();
        let decoded = decode_and_preprocess(&with_orientation(&jpeg, 6), &config(224)).unwrap();

        assert_eq!((decoded.source_width, decoded.source_height), (2, 3));
    }

    #[test]
    fn clip_normalisation_matches_reference_tensor() {
        let red = image::RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0]));
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&red, 1, 1, image::ExtendedColorType::Rgb8)
            .unwrap();
        let decoded = decode_and_preprocess(&png, &config(1)).unwrap();

        assert_eq!(decoded.data.len(), 3);
        assert!((decoded.data[0] - (1.0 - 0.481_454_66) / 0.268_629_54).abs() < 1e-5);
        assert!((decoded.data[1] - (0.0 - 0.457_827_5) / 0.261_302_6).abs() < 1e-5);
        assert!((decoded.data[2] - (0.0 - 0.408_210_73) / 0.275_777_1).abs() < 1e-5);
    }

    fn config(input: u32) -> PreprocessConfig {
        PreprocessConfig {
            input,
            resize: ResizeMode::Exact,
            crop: CropMode::None,
            mean: [0.481_454_66, 0.457_827_5, 0.408_210_73],
            std: [0.268_629_54, 0.261_302_6, 0.275_777_1],
        }
    }

    fn shortest_edge_config(input: u32) -> PreprocessConfig {
        PreprocessConfig {
            resize: ResizeMode::ShortestEdge,
            crop: CropMode::Center,
            ..config(input)
        }
    }

    fn with_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        let mut output = jpeg[..2].to_vec();
        output.extend_from_slice(&[0xff, 0xe1, 0, 34]);
        output.extend_from_slice(b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0");
        output.extend_from_slice(&orientation.to_le_bytes());
        output.extend_from_slice(b"\0\0\0\0\0\0");
        output.extend_from_slice(&jpeg[2..]);
        output
    }
}
