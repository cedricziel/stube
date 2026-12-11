//! Tool prerequisites for startup tests that do not run media decoders.

pub(crate) fn startup_env() -> impl Iterator<Item = (String, String)> {
    [
        "VIPS_PATH",
        "FFMPEG_PATH",
        "FFPROBE_PATH",
        "SANDBOX_RUNNER_PATH",
    ]
    .into_iter()
    .map(|setting| {
        (
            format!("STUBE_MODULES__PHOTOS__{setting}"),
            if setting == "SANDBOX_RUNNER_PATH" {
                "/usr/bin/true"
            } else {
                "/usr/bin/false"
            }
            .to_owned(),
        )
    })
}
