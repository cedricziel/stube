//! Making a preview with `vips` inside the decoder sandbox (design D5). The first page of a
//! PDF is drawn by `pdftoppm` before, and a frame of a video by `ffmpeg`, each in a sandbox
//! of its own (files-open-known-types D6).

use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::FutureExt as _;
use stube_sandbox::{Failure, Limits, Request};
use stube_sdk::{BoxFuture, ThumbnailSize};

/// The preview's file name in the output directory.
pub(crate) const OUTPUT: &str = "thumb.webp";
/// The most bytes a preview of `size` may have.
pub(crate) const fn output_limit(size: ThumbnailSize) -> u64 {
    match size {
        ThumbnailSize::Small => 1 << 20,
        _ => 4 << 20,
    }
}

/// The file name of a PDF's first page, or a video's frame, in the output directory.
pub(crate) const PAGE: &str = "page.png";
/// The longest side of that picture in pixels, twice the small preview's. The large one is
/// no larger: a PDF and a video open in a viewer of their own.
pub(crate) const PAGE_SIDE: u32 = 1024;
/// The most bytes that picture may have: a square of that side that does not compress.
pub(crate) const PAGE_LIMIT: u64 = 4 << 20;
/// The time and memory drawing the page may take, as for reading a scan.
const PAGE_TIME: Duration = Duration::from_secs(20);
const PAGE_MEMORY: u64 = 512 << 20;
/// The time one try to draw a video's frame may take.
const FRAME_TIME: Duration = Duration::from_secs(60);
/// Where the frame is taken, in seconds: many videos start black, but some are shorter.
const FRAME_AT: [&str; 2] = ["1", "0"];

/// The decoder's paths and limits, as the program that wires the server together reads
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecoderSettings {
    /// `vips`; `None` looks it up on `PATH`.
    pub vips_path: Option<PathBuf>,
    /// `pdftoppm` (poppler); `None` looks it up on `PATH`.
    pub pdftoppm_path: Option<PathBuf>,
    /// `ffmpeg`; `None` looks it up on `PATH`.
    pub ffmpeg_path: Option<PathBuf>,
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
            pdftoppm_path: None,
            ffmpeg_path: None,
            sandbox_runner_path: None,
            decode_timeout: Duration::from_secs(120),
            decode_memory: 1 << 30,
            allow_weak_sandbox: false,
            max_pixels: 200_000_000,
        }
    }
}

/// Writes the preview of `input` in `size` to [`OUTPUT`] in `output_dir`.
pub(crate) trait Decode: Send + Sync {
    fn preview<'a>(
        &'a self,
        input: &'a Path,
        output_dir: &'a Path,
        size: ThumbnailSize,
        cancelled: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>>;

    /// Draws the first page of the PDF `input` to [`PAGE`] in `output_dir`.
    fn first_page<'a>(
        &'a self,
        input: &'a Path,
        output_dir: &'a Path,
        cancelled: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>>;

    /// Draws one frame of the video `input`, whose `ffmpeg` format is `container`, to
    /// [`PAGE`] in `output_dir`.
    fn frame<'a>(
        &'a self,
        input: &'a Path,
        container: &'static str,
        output_dir: &'a Path,
        cancelled: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>>;
}

/// The real decoder.
#[derive(Debug)]
pub(crate) struct Vips(pub(crate) DecoderSettings);

/// The program at `configured`, or the one called `name` on `PATH`.
fn executable(configured: Option<&PathBuf>, name: &str) -> Option<PathBuf> {
    let path = configured.cloned().or_else(|| {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|directory| directory.join(name))
            .find(|path| stube_sandbox::executable_file(path))
    })?;
    path.canonicalize()
        .ok()
        .filter(|path| stube_sandbox::executable_file(path))
}

impl Decode for Vips {
    fn preview<'a>(
        &'a self,
        input: &'a Path,
        output_dir: &'a Path,
        size: ThumbnailSize,
        cancelled: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(async move {
            let settings = &self.0;
            let (Some(vips), Some(runner)) = (
                executable(settings.vips_path.as_ref(), "vips"),
                stube_sandbox::resolve_runner(settings.sandbox_runner_path.as_deref()),
            ) else {
                return Err(Failure::Retry("decoder-unavailable"));
            };
            // Auto-orientation is `thumbnail`'s own. `strip` asks for no metadata, which
            // older libvips ignores for WebP: the job drops it before storing.
            let pixels = size.pixels().to_string();
            let output = format!("{}[Q=75,strip]", output_dir.join(OUTPUT).display());
            stube_sandbox::run(
                &runner,
                Limits {
                    timeout: settings.decode_timeout,
                    memory_bytes: settings.decode_memory,
                    output_bytes: output_limit(size),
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
                        pixels.clone(),
                        "--height".into(),
                        pixels,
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

    fn first_page<'a>(
        &'a self,
        input: &'a Path,
        output_dir: &'a Path,
        cancelled: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(async move {
            let settings = &self.0;
            let (Some(pdftoppm), Some(runner)) = (
                executable(settings.pdftoppm_path.as_ref(), "pdftoppm"),
                stube_sandbox::resolve_runner(settings.sandbox_runner_path.as_deref()),
            ) else {
                return Err(Failure::Retry("decoder-unavailable"));
            };
            let side = PAGE_SIDE.to_string();
            // PNG, because `vips` refuses `pdftoppm`'s own format for untrusted files.
            let mut arguments = [
                "-q",
                "-png",
                "-scale-to",
                &side,
                "-f",
                "1",
                "-l",
                "1",
                "-singlefile",
            ]
            .map(str::to_owned)
            .to_vec();
            arguments.push(input.display().to_string());
            // `pdftoppm` adds the extension.
            arguments.push(output_dir.join("page").display().to_string());
            stube_sandbox::run(
                &runner,
                Limits {
                    timeout: PAGE_TIME,
                    memory_bytes: PAGE_MEMORY,
                    output_bytes: PAGE_LIMIT,
                    allow_weak_sandbox: settings.allow_weak_sandbox,
                },
                cancelled,
                Request {
                    executable: &pdftoppm,
                    stage: "first-page",
                    input,
                    output_dir,
                    arguments,
                    thumbhash_image: None,
                    thumbhash_output: None,
                    // Its messages can quote the document.
                    quiet: true,
                },
            )
            .await
            .map(|_| ())
        })
    }

    fn frame<'a>(
        &'a self,
        input: &'a Path,
        container: &'static str,
        output_dir: &'a Path,
        cancelled: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(async move {
            let settings = &self.0;
            let (Some(ffmpeg), Some(runner)) = (
                executable(settings.ffmpeg_path.as_ref(), "ffmpeg"),
                stube_sandbox::resolve_runner(settings.sandbox_runner_path.as_deref()),
            ) else {
                return Err(Failure::Retry("decoder-unavailable"));
            };
            let cancelled = cancelled.shared();
            let output = output_dir.join(PAGE);
            let max_pixels = settings.max_pixels.to_string();
            let source = format!("file:{}", input.display());
            let target = output.display().to_string();
            let scale = format!(
                "scale=w='min({PAGE_SIDE},iw)':h='min({PAGE_SIDE},ih)'\
                 :force_original_aspect_ratio=decrease"
            );
            for at in FRAME_AT {
                // The named format keeps a playlist, which could name other files, from
                // being read as one. `V` leaves out the cover of a sound file.
                let arguments = [
                    "-nostdin",
                    "-v",
                    "error",
                    "-protocol_whitelist",
                    "file",
                    "-max_pixels",
                    &max_pixels,
                    "-threads",
                    "1",
                    "-f",
                    container,
                    "-ss",
                    at,
                    "-i",
                    &source,
                    "-map",
                    "0:V:0",
                    "-frames:v",
                    "1",
                    "-vf",
                    &scale,
                    "-threads",
                    "1",
                    "-update",
                    "1",
                    "-y",
                    &target,
                ]
                .map(str::to_owned)
                .to_vec();
                stube_sandbox::run(
                    &runner,
                    Limits {
                        timeout: FRAME_TIME.min(settings.decode_timeout),
                        memory_bytes: settings.decode_memory,
                        output_bytes: PAGE_LIMIT,
                        allow_weak_sandbox: settings.allow_weak_sandbox,
                    },
                    Box::pin(cancelled.clone()),
                    Request {
                        executable: &ffmpeg,
                        stage: "video-poster",
                        input,
                        output_dir,
                        arguments,
                        thumbhash_image: None,
                        thumbhash_output: None,
                        // Its messages can quote the video's title.
                        quiet: true,
                    },
                )
                .await?;
                // `ffmpeg` succeeds without a picture when the video ends before `at`.
                if tokio::fs::symlink_metadata(&output).await.is_ok() {
                    break;
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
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
    pub(crate) fn says_where(bytes: &[u8]) -> bool {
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

    #[tokio::test]
    #[ignore = "needs Linux with Landlock, vips, pdftoppm and the sandbox launcher; run with --ignored"]
    async fn real_first_pages_become_previews() -> Result<(), Box<dyn std::error::Error>> {
        const LETTER: &[u8] = include_bytes!("../testdata/letter.pdf");
        for (source, drawn) in [(LETTER, true), (&b"%PDF-1.7\nnot a document"[..], false)] {
            let work = tempfile::tempdir()?;
            let root = work.path().canonicalize()?;
            let (input, page_dir, output) =
                (root.join("input"), root.join("drawn"), root.join("out"));
            std::fs::write(&input, source)?;
            std::fs::create_dir(&page_dir)?;
            std::fs::create_dir(&output)?;
            let decoder = Vips(DecoderSettings::default());

            let made = decoder
                .first_page(&input, &page_dir, Box::pin(std::future::pending()))
                .await;

            if !drawn {
                assert!(matches!(made, Err(Failure::Exited(_))), "{made:?}");
                continue;
            }
            made.map_err(|failure| format!("{failure:?}"))?;
            let page = page_dir.join(PAGE);
            assert!(std::fs::metadata(&page)?.len() <= PAGE_LIMIT);
            decoder
                .preview(
                    &page,
                    &output,
                    ThumbnailSize::Small,
                    Box::pin(std::future::pending()),
                )
                .await
                .map_err(|failure| format!("{failure:?}"))?;
            let written = std::fs::read(output.join(OUTPUT))?;
            // The first page is 595 by 842 points, the second one lies on its side.
            assert_eq!(stube_image_size::size(&written), Some((362, 512)));
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Linux with Landlock, vips, ffmpeg and the sandbox launcher; run with --ignored"]
    async fn real_frames_become_previews() -> Result<(), Box<dyn std::error::Error>> {
        // 160 by 90 pixels. The first is turned a quarter and names a place, the third
        // lasts less than a second, the fourth has only sound, the last is a playlist.
        type Case = (
            &'static str,
            &'static [u8],
            &'static str,
            Option<(u32, u32)>,
        );
        let cases: [Case; 5] = [
            (
                "mp4",
                include_bytes!("../testdata/clip.mp4"),
                "mov",
                Some((90, 160)),
            ),
            (
                "mkv",
                include_bytes!("../testdata/clip.mkv"),
                "matroska",
                Some((160, 90)),
            ),
            (
                "short",
                include_bytes!("../testdata/blink.mp4"),
                "mov",
                Some((160, 90)),
            ),
            (
                "sound",
                include_bytes!("../testdata/sound.mp4"),
                "mov",
                None,
            ),
            (
                "playlist",
                b"#EXTM3U\n#EXTINF:1,\nfile:///etc/hostname\n",
                "mov",
                None,
            ),
        ];
        for (name, source, container, size) in cases {
            let work = tempfile::tempdir()?;
            let root = work.path().canonicalize()?;
            let (input, drawn, output) = (root.join("input"), root.join("drawn"), root.join("out"));
            std::fs::write(&input, source)?;
            std::fs::create_dir(&drawn)?;
            std::fs::create_dir(&output)?;
            let decoder = Vips(DecoderSettings::default());

            let made = decoder
                .frame(&input, container, &drawn, Box::pin(std::future::pending()))
                .await;

            let Some(size) = size else {
                assert!(matches!(made, Err(Failure::Exited(_))), "{name}: {made:?}");
                continue;
            };
            made.map_err(|failure| format!("{name}: {failure:?}"))?;
            let never = Box::pin(std::future::pending());
            decoder
                .preview(&drawn.join(PAGE), &output, ThumbnailSize::Small, never)
                .await
                .map_err(|failure| format!("{name}: {failure:?}"))?;
            let written = std::fs::read(output.join(OUTPUT))?;
            assert_eq!(stube_image_size::size(&written), Some(size), "{name}");
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Linux with Landlock, vips and the sandbox launcher; run with --ignored"]
    async fn real_large_previews_are_sharper_than_small_ones()
    -> Result<(), Box<dyn std::error::Error>> {
        // Thin stripes, 3000 by 2000 pixels.
        const SHARP: &[u8] = include_bytes!("../testdata/sharp.png");
        for (asked, size) in [
            (ThumbnailSize::Small, (512, 341)),
            (ThumbnailSize::Large, (2048, 1365)),
        ] {
            let work = tempfile::tempdir()?;
            let input = work.path().canonicalize()?.join("input");
            let output = work.path().canonicalize()?.join("out");
            std::fs::write(&input, SHARP)?;
            std::fs::create_dir(&output)?;

            Vips(DecoderSettings::default())
                .preview(&input, &output, asked, Box::pin(std::future::pending()))
                .await
                .map_err(|failure| format!("{failure:?}"))?;

            let written = std::fs::read(output.join(OUTPUT))?;
            assert!(written.len() as u64 <= output_limit(asked));
            assert_eq!(stube_image_size::size(&written), Some(size));
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Linux with Landlock, vips and the sandbox launcher; run with --ignored"]
    async fn real_large_heic_pictures_fit_the_memory_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        // One colour, 7008 by 4672 pixels, as a camera stores it: 10 bits, 4:2:2, in tiles
        // that are decoded at the same time. Made with `heif-enc -b 10 -q 40 -p chroma=422
        // -p x265:wpp=1 --cut-tiles 1600`.
        const TILES: &[u8] = include_bytes!("../testdata/tiles.heic");
        let work = tempfile::tempdir()?;
        let input = work.path().canonicalize()?.join("input");
        let output = work.path().canonicalize()?.join("out");
        std::fs::write(&input, TILES)?;
        std::fs::create_dir(&output)?;

        Vips(DecoderSettings::default())
            .preview(
                &input,
                &output,
                ThumbnailSize::Small,
                Box::pin(std::future::pending()),
            )
            .await
            .map_err(|failure| format!("{failure:?}"))?;

        let written = std::fs::read(output.join(OUTPUT))?;
        assert_eq!(stube_image_size::size(&written), Some((512, 341)));
        Ok(())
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
        for ((format, source, size), asked) in SOURCES.into_iter().flat_map(|source| {
            [ThumbnailSize::Small, ThumbnailSize::Large].map(|asked| (source, asked))
        }) {
            let work = tempfile::tempdir()?;
            let input = work.path().canonicalize()?.join("input");
            let output = work.path().canonicalize()?.join("out");
            std::fs::write(&input, source)?;
            std::fs::create_dir(&output)?;

            Vips(DecoderSettings::default())
                .preview(&input, &output, asked, Box::pin(std::future::pending()))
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
