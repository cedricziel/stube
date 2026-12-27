//! Making a preview with `vips` inside the decoder sandbox (design D5).

use std::path::{Path, PathBuf};
use std::time::Duration;

use stube_sandbox::{Failure, Limits, Request};
use stube_sdk::BoxFuture;

/// The preview's file name in the output directory.
pub(crate) const OUTPUT: &str = "thumb.webp";
/// The most bytes a preview may have.
pub(crate) const OUTPUT_LIMIT: u64 = 1 << 20;

/// The decoder's paths and limits, as the program that wires the server together reads
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecoderSettings {
    /// `vips`; `None` looks it up on `PATH`.
    pub vips_path: Option<PathBuf>,
    /// The sandbox launcher; `None` looks for it as every module does.
    pub sandbox_runner_path: Option<PathBuf>,
    /// The longest one decode may run.
    pub decode_timeout: Duration,
    /// The decoder's address-space limit.
    pub decode_memory: u64,
    /// Run without OS confinement when the kernel cannot enforce it (development only).
    pub allow_weak_sandbox: bool,
    /// The largest picture that is decoded.
    pub max_pixels: u64,
}

impl Default for DecoderSettings {
    fn default() -> Self {
        Self {
            vips_path: None,
            sandbox_runner_path: None,
            decode_timeout: Duration::from_secs(120),
            decode_memory: 1 << 30,
            allow_weak_sandbox: false,
            max_pixels: 200_000_000,
        }
    }
}

/// Writes the preview of `input` to [`OUTPUT`] in `output_dir`.
pub(crate) trait Decode: Send + Sync {
    fn preview<'a>(
        &'a self,
        input: &'a Path,
        output_dir: &'a Path,
        cancelled: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>>;
}

/// The real decoder.
#[derive(Debug)]
pub(crate) struct Vips(pub(crate) DecoderSettings);

impl Vips {
    fn executable(&self) -> Option<PathBuf> {
        let path = self.0.vips_path.clone().or_else(|| {
            std::env::split_paths(&std::env::var_os("PATH")?)
                .map(|directory| directory.join("vips"))
                .find(|path| stube_sandbox::executable_file(path))
        })?;
        path.canonicalize()
            .ok()
            .filter(|path| stube_sandbox::executable_file(path))
    }
}

impl Decode for Vips {
    fn preview<'a>(
        &'a self,
        input: &'a Path,
        output_dir: &'a Path,
        cancelled: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(async move {
            let settings = &self.0;
            let (Some(vips), Some(runner)) = (
                self.executable(),
                stube_sandbox::resolve_runner(settings.sandbox_runner_path.as_deref()),
            ) else {
                return Err(Failure::Retry("decoder-unavailable"));
            };
            // Auto-orientation is `thumbnail`'s own; `strip` drops all metadata.
            let output = format!("{}[Q=75,strip]", output_dir.join(OUTPUT).display());
            stube_sandbox::run(
                &runner,
                Limits {
                    timeout: settings.decode_timeout,
                    memory_bytes: settings.decode_memory,
                    output_bytes: OUTPUT_LIMIT,
                    allow_weak_sandbox: settings.allow_weak_sandbox,
                },
                cancelled,
                Request {
                    executable: &vips,
                    stage: "thumbnail",
                    input,
                    output_dir,
                    arguments: vec![
                        "thumbnail".into(),
                        input.display().to_string(),
                        output,
                        "512".into(),
                        "--height".into(),
                        "512".into(),
                        "--size".into(),
                        "down".into(),
                        // Parallel HEIC tile decoding can exhaust the address space.
                        "--vips-concurrency=1".into(),
                    ],
                    thumbhash_image: None,
                    thumbhash_output: None,
                    quiet: false,
                },
            )
            .await
            .map(|_| ())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 40 by 20 JPEG whose EXIF says to turn it a quarter.
    fn sideways_jpeg() -> Result<Vec<u8>, image::ImageError> {
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(40, 20).write_to(&mut jpeg, image::ImageFormat::Jpeg)?;
        let jpeg = jpeg.into_inner();
        // One IFD entry: orientation (0x0112), a short, value 6.
        let exif: &[u8] =
            b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let length = u16::try_from(exif.len() + 2).unwrap_or_default();
        Ok([
            &jpeg[..2],
            &[0xff, 0xe1],
            &length.to_be_bytes(),
            exif,
            &jpeg[2..],
        ]
        .concat())
    }

    #[tokio::test]
    #[ignore = "needs Linux with Landlock, vips and the sandbox launcher; run with --ignored"]
    async fn real_preview_is_upright_and_has_no_metadata() -> Result<(), Box<dyn std::error::Error>>
    {
        let work = tempfile::tempdir()?;
        let input = work.path().canonicalize()?.join("input");
        let output = work.path().canonicalize()?.join("out");
        std::fs::write(&input, sideways_jpeg()?)?;
        std::fs::create_dir(&output)?;

        Vips(DecoderSettings::default())
            .preview(&input, &output, Box::pin(std::future::pending()))
            .await
            .map_err(|failure| format!("{failure:?}"))?;

        let preview = std::fs::read(output.join(OUTPUT))?;
        assert_eq!(stube_image_size::size(&preview), Some((20, 40)));
        assert!(!preview.windows(4).any(|window| window == b"Exif"));
        Ok(())
    }
}
