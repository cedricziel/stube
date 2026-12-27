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
            // Auto-orientation is `thumbnail`'s own. `strip` asks for no metadata, which
            // older libvips ignores for WebP: the job drops it before storing.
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

    /// Every source was made from one 40 by 20 picture whose EXIF names a camera and a
    /// place and says to turn it a quarter, with the size its preview has. A HEIF file
    /// says how to turn it in its container, not its EXIF, and these say nothing there.
    const SOURCES: [(&str, &[u8], (u32, u32)); 3] = [
        ("jpeg", include_bytes!("../testdata/gps.jpg"), (20, 40)),
        ("heic", include_bytes!("../testdata/gps.heic"), (40, 20)),
        ("avif", include_bytes!("../testdata/gps.avif"), (40, 20)),
    ];

    /// The camera, and the latitude as EXIF writes it in either byte order.
    fn says_where(bytes: &[u8]) -> bool {
        let latitude = [48_u32, 1, 8, 1];
        let little: Vec<u8> = latitude
            .iter()
            .flat_map(|part| part.to_le_bytes())
            .collect();
        let big: Vec<u8> = latitude
            .iter()
            .flat_map(|part| part.to_be_bytes())
            .collect();
        [&b"SECRETCAM"[..], &little, &big]
            .iter()
            .any(|sign| bytes.windows(sign.len()).any(|window| window == *sign))
    }

    #[test]
    fn the_sources_say_where_they_were_taken() {
        for (format, source, _) in SOURCES {
            assert!(says_where(source), "{format}");
        }
    }

    #[tokio::test]
    #[ignore = "needs Linux with Landlock, vips and the sandbox launcher; run with --ignored"]
    async fn real_previews_are_upright_and_say_nothing_about_the_picture()
    -> Result<(), Box<dyn std::error::Error>> {
        for (format, source, size) in SOURCES {
            let work = tempfile::tempdir()?;
            let input = work.path().canonicalize()?.join("input");
            let output = work.path().canonicalize()?.join("out");
            std::fs::write(&input, source)?;
            std::fs::create_dir(&output)?;

            Vips(DecoderSettings::default())
                .preview(&input, &output, Box::pin(std::future::pending()))
                .await
                .map_err(|failure| format!("{format}: {failure:?}"))?;

            let written = std::fs::read(output.join(OUTPUT))?;
            let stored =
                stube_image_size::webp::without_metadata(&written).ok_or("not a WebP file")?;
            assert_eq!(stube_image_size::size(&stored), Some(size), "{format}");
            assert!(!says_where(&stored), "{format}");
            assert!(
                !stored.windows(4).any(|window| window == b"Exif"),
                "{format}"
            );
        }
        Ok(())
    }
}
