//! Indexing jobs for Music tracks.

#[cfg(test)]
#[derive(Default)]
struct FallbackMetadata {
    title: String,
    album: String,
    artist: String,
}

#[cfg(test)]
fn fallback_metadata(_: &str) -> FallbackMetadata {
    FallbackMetadata::default()
}

#[cfg(test)]
mod tests {
    use super::fallback_metadata;

    #[test]
    fn untagged_wav_uses_file_and_folder_names() {
        let fallback = fallback_metadata("Rehearsals/Demo 3.wav");

        assert_eq!(fallback.title, "Demo 3");
        assert_eq!(fallback.album, "Rehearsals");
        assert_eq!(fallback.artist, "Unknown Artist");
    }
}
