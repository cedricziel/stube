//! The Music module (music design D1): a library derived from the audio files in Files,
//! served over REST, MCP and `OpenSubsonic`.

#[cfg(test)]
extern crate self as stube_music;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
pub mod music_test_common;

/// Artwork candidate selection and derived image storage.
pub mod artwork;
/// `GET /artwork/{id}`: covers and artist pictures (design D10).
pub mod artwork_http;
/// Deterministic album and artist assembly from indexed tracks.
pub mod assemble;
pub mod authz;
mod catch_up;
pub mod config;
pub mod content;
mod covers;
/// Client-visible library events and their title-free data (design D13).
pub mod events;
/// Household-scoped REST endpoints for browsing albums.
pub mod http;
/// Background indexing for Files-derived tracks.
pub mod index;
/// Ingestion of Files snapshots and events into the derived Music library.
pub mod ingest;
/// The library status service and the rescan job.
pub mod library;
pub mod manifest;
pub mod migrations;
mod mounted;
/// Normalisation for metadata extracted from audio containers.
pub mod normalise;
mod object_tags;
mod origin;
pub mod ranged;
pub mod resolve;
/// The four search sources and their documents (design D12).
pub mod search;
pub mod settings;
/// `GET`/`HEAD /tracks/{id}/stream`: the original bytes of a track (design D8).
pub mod stream;
pub mod surface;
/// Bounded audio tag parsing and extraction.
pub mod tags;
/// Authorization-aware visible-track sets for Music library reads.
pub mod visibility;

mod mcp;

use stube_sdk::{
    BoxFuture, Contributions, Manifest, Migration, Module, ModuleCtx, ModuleError, ObjectResolver,
};

pub use config::MusicConfig;

/// The module id, also the `<module>` segment of the global IDs Music mints.
pub const MODULE_ID: &str = "music";

/// The Music module.
#[derive(Debug, Default, Clone)]
pub struct Music(std::sync::OnceLock<ModuleCtx>);

impl Module for Music {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        assemble::contribute(contributions);
        artwork::contribute(contributions);
        catch_up::contribute(contributions);
        covers::contribute(contributions);
        events::contribute(contributions);
        index::contribute(contributions);
        ingest::contribute(contributions);
        library::contribute(contributions);
        mounted::contribute(contributions);
        search::contribute(contributions);
        for def in authz::types() {
            contributions.add(def);
        }
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolve::TrackResolver));
        contributions.add::<Box<dyn stube_sdk::TagSubject>>(Box::new(object_tags::TrackTags));
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolve::AlbumResolver));
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolve::ArtistResolver));
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolve::PlaylistResolver));
        contributions.add(surface::surface());
        contributions.add(stube_web_embed::bundle!("web/dist"));
        contributions.add(settings::schema());
        for tool in mcp::tools().map_err(|error| ModuleError(error.to_string()))? {
            contributions.add(tool);
        }
        for route in http::routes()
            .into_iter()
            .chain(stream::routes())
            .chain(artwork_http::routes())
        {
            contributions.add(route);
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
            index::remember_context(&ctx);
            let scratch = ctx
                .scratch()
                .map_err(|error| ModuleError(error.to_string()))?;
            config.check_scratch_quota(scratch.usage().quota)?;
            self.0
                .set(ctx)
                .map_err(|_| ModuleError("Music already started".into()))
        })
    }

    fn call_tool<'a>(
        &'a self,
        call: &'a dyn stube_sdk::mcp::ToolCallCtx,
        action: &'a str,
        args: serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, stube_sdk::Problem>> {
        Box::pin(async move {
            let ctx = self
                .0
                .get()
                .ok_or_else(|| stube_sdk::Problem::core(stube_sdk::CoreProblem::Internal))?;
            mcp::call(ctx, call, action, args).await
        })
    }

    fn worker_context_ready(&self, ctx: ModuleCtx) -> Result<(), ModuleError> {
        index::remember_context(&ctx);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_section_is_valid() {
        assert_eq!(
            Music::default().validate_config(&serde_json::json!({})),
            Ok(())
        );
    }
}
