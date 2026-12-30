//! A photo that Photos can read from a mounted folder, with stand-ins for the decoders.

use std::path::Path;

use stube_testkit::media::{TiffValue, jpeg_with_exif, tag, tiff};

/// The settings of Photos; the runner's preview is the photo itself.
pub(crate) fn decoders() -> [(&'static str, String); 4] {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR"));
    let runner = runner.join("tests/data/photos-reading/runner.sh");
    [
        ("STUBE_MODULES__PHOTOS__VIPS_PATH", "/usr/bin/true".into()),
        (
            "STUBE_MODULES__PHOTOS__FFMPEG_PATH",
            "/usr/bin/false".into(),
        ),
        (
            "STUBE_MODULES__PHOTOS__FFPROBE_PATH",
            "/usr/bin/false".into(),
        ),
        (
            "STUBE_MODULES__PHOTOS__SANDBOX_RUNNER_PATH",
            runner.to_str().expect("a path in UTF-8").to_owned(),
        ),
    ]
}

/// A photo of 4 July 2026 with a camera.
pub(crate) fn photo() -> Vec<u8> {
    let text = |value: &str| TiffValue::Ascii(value.to_owned());
    jpeg_with_exif(&tiff(
        vec![(tag::MAKE, text("Google")), (tag::MODEL, text("Pixel 8"))],
        vec![
            (tag::DATE_TIME_ORIGINAL, text("2026:07:04 10:15:00")),
            (tag::OFFSET_TIME_ORIGINAL, text("+02:00")),
            (tag::EXIF_IMAGE_WIDTH, TiffValue::Long(4032)),
            (tag::EXIF_IMAGE_HEIGHT, TiffValue::Long(3024)),
        ],
        Vec::new(),
    ))
}
