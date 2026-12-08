//! The Music module (music design D1): a library derived from the audio files in Files,
//! served over REST, MCP and `OpenSubsonic`.

pub mod authz;
pub mod config;
pub mod content;
/// Client-visible library change events.
pub mod events;
pub mod manifest;
pub mod migrations;
/// Normalisation for metadata extracted from audio containers.
pub mod normalise;
pub mod ranged;
pub mod resolve;
pub mod settings;
pub mod surface;
/// Bounded audio tag parsing and extraction.
pub mod tags;

use stube_sdk::{
    BoxFuture, Contributions, Manifest, Migration, Module, ModuleCtx, ModuleError, ObjectResolver,
};

pub use config::MusicConfig;

/// The module id, also the `<module>` segment of the global IDs Music mints.
pub const MODULE_ID: &str = "music";

/// The Music module.
#[derive(Debug, Default, Clone, Copy)]
pub struct Music;

impl Module for Music {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        for def in authz::types() {
            contributions.add(def);
        }
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolve::TrackResolver));
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolve::AlbumResolver));
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolve::ArtistResolver));
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolve::PlaylistResolver));
        contributions.add(surface::surface());
        contributions.add(settings::schema());
        for event_type in events::event_types() {
            contributions.add(event_type);
        }
        Ok(())
    }

    fn migrations(&self) -> &'static [Migration] {
        migrations::MIGRATIONS
    }

    fn validate_config(&self, section: &serde_json::Value) -> Result<(), ModuleError> {
        MusicConfig::parse(section)?.validate()
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            let config: MusicConfig = ctx
                .config()
                .map_err(|error| ModuleError(error.to_string()))?;
            config.validate()?;
            let scratch = ctx
                .scratch()
                .map_err(|error| ModuleError(error.to_string()))?;
            config.check_scratch_quota(scratch.usage().quota)
        })
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

    use super::*;
    use stube_sdk::events::EventType;

    #[test]
    fn empty_section_is_valid() {
        assert_eq!(Music.validate_config(&serde_json::json!({})), Ok(()));
    }

    #[test]
    fn contributes_all_client_visible_music_events() {
        let mut contributions = Contributions::new(MODULE_ID);
        Music.contribute(&mut contributions).unwrap();
        let events: Vec<_> = contributions.get::<EventType>().collect();

        assert_eq!(events.len(), 12);
        let types: Vec<_> = events.iter().map(|event| event.type_.as_str()).collect();
        assert_eq!(
            types,
            [
                "dev.stube.music.track.created",
                "dev.stube.music.track.updated",
                "dev.stube.music.track.deleted",
                "dev.stube.music.album.created",
                "dev.stube.music.album.updated",
                "dev.stube.music.album.deleted",
                "dev.stube.music.artist.created",
                "dev.stube.music.artist.updated",
                "dev.stube.music.artist.deleted",
                "dev.stube.music.playlist.created",
                "dev.stube.music.playlist.updated",
                "dev.stube.music.playlist.deleted",
            ]
        );
        assert!(events.iter().all(|event| event.client_visible));
        assert!(
            events
                .iter()
                .all(|event| event.read_permission.as_deref() == Some("view"))
        );
    }
}
