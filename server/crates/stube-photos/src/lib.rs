//! The Photos module (photos design D1): a household photo and video library over the
//! bytes Files holds. It stores metadata, never originals, and reads every original
//! through the core's content service (design D2).

mod album_delete;
mod album_edit;
mod album_items;
mod album_listing;
mod album_notices;
mod album_search;
mod album_viewer;
mod album_visits;
mod albums;
mod albums_mcp;
mod albums_rest;
mod assets;
pub mod authz;
mod catch_up;
pub mod config;
mod copies;
mod curation;
mod derive;
mod download_address;
mod download_stream;
mod downloads;
mod extract;
mod geocode;
mod handoff;
mod handover;
pub mod http;
mod identify;
pub mod ingest;
pub mod intelligence;
mod left_behind;
mod library;
mod lifecycle;
mod lookup;
pub mod manifest;
mod map;
mod members;
pub mod meta;
pub mod migrations;
pub mod ml;
mod motion;
mod mounted;
mod object_tags;
mod pairing;
mod pairing_apply;
mod pairing_job;
mod pairing_plan;
mod pairing_sweep;
mod phone_backups;
mod place;
pub mod reading;
mod reread;
mod resolver;
mod search;
pub mod settings;
mod sidecar;
mod state;
pub mod status;
mod summaries;
pub mod surface;
#[cfg(test)]
mod test_support;
mod thumbnails;
pub mod timeline;
mod waiting;

use std::sync::{Arc, OnceLock};

use stube_sdk::mcp::ToolCallCtx;
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, Manifest, Migration, Module, ModuleCtx, ModuleError,
    Problem,
};

pub use config::PhotosConfig;
pub use intelligence::{PhotoIntelligence, PhotosStore};
pub use manifest::MODULE_ID;

/// The Photos module.
#[derive(Debug, Default, Clone)]
pub struct Photos(Arc<OnceLock<ModuleCtx>>, handoff::Store, intelligence::Hook);

impl Photos {
    /// Photos with the photo intelligence that `build` makes from the store it may use.
    #[must_use]
    pub fn with_intelligence(
        build: impl FnOnce(PhotosStore) -> Arc<dyn PhotoIntelligence>,
    ) -> Self {
        let photos = Self::default();
        let hook = build(PhotosStore::new(Arc::clone(&photos.0)));
        Self(photos.0, photos.1, Some(hook))
    }
}

impl Module for Photos {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        for def in authz::types() {
            contributions.add(def);
        }
        for route in http::routes(&self.2) {
            contributions.add(route);
        }
        contributions.add(status::route(&self.2));
        contributions.add(status::tool().map_err(|error| ModuleError(error.to_string()))?);
        albums::contribute(contributions);
        for route in handoff::routes(&self.1) {
            contributions.add(route);
        }
        for tool in handoff::tools().map_err(|error| ModuleError(error.to_string()))? {
            contributions.add(tool);
        }
        ingest::contribute(contributions, self.0.clone(), &self.2);
        thumbnails::contribute(contributions, self.0.clone());
        extract::contribute(contributions, self.0.clone());
        derive::contribute(contributions, self.0.clone(), &self.2);
        mounted::contribute(contributions, self.0.clone(), &self.2);
        identify::contribute(contributions, self.0.clone());
        for tool in albums_mcp::tools().map_err(|error| ModuleError(error.to_string()))? {
            contributions.add(tool);
        }
        contributions.add(assets::tool().map_err(|error| ModuleError(error.to_string()))?);
        contributions.add(phone_backups::tool().map_err(|error| ModuleError(error.to_string()))?);
        contributions.add(lookup::tool().map_err(|error| ModuleError(error.to_string()))?);
        for route in map::routes() {
            contributions.add(route);
        }
        contributions.add(map::tool().map_err(|error| ModuleError(error.to_string()))?);
        contributions.add(state::tool().map_err(|error| ModuleError(error.to_string()))?);
        pairing_job::contribute(contributions, self.0.clone());
        pairing_sweep::contribute(contributions, self.0.clone());
        geocode::contribute(contributions, self.0.clone());
        reread::contribute(contributions, self.0.clone());
        waiting::contribute(contributions, self.0.clone());
        curation::contribute(contributions, self.0.clone());
        catch_up::contribute(contributions, self.0.clone(), &self.2);
        album_notices::contribute(contributions, self.0.clone());
        members::contribute(contributions, self.0.clone());
        search::contribute(contributions, self.0.clone())?;
        album_search::contribute(contributions, self.0.clone());
        contributions.add::<Box<dyn stube_sdk::ObjectResolver>>(Box::new(resolver::AlbumResolver));
        contributions
            .add::<Box<dyn stube_sdk::ObjectResolver>>(Box::new(assets::link::AssetResolver));
        contributions.add::<Box<dyn stube_sdk::TagSubject>>(Box::new(object_tags::AssetTags));
        contributions.add(surface::surface());
        contributions.add(settings::schema());
        if let Some(intelligence) = &self.2 {
            intelligence.contribute(contributions)?;
        }
        contributions.add(stube_web_embed::bundle!("web/dist"));
        Ok(())
    }

    fn migrations(&self) -> &'static [Migration] {
        migrations::MIGRATIONS
    }

    fn validate_config(&self, section: &serde_json::Value) -> Result<(), ModuleError> {
        let config = PhotosConfig::parse(section)?;
        config.validate()?;
        match &self.2 {
            Some(intelligence) => intelligence.configure(&config),
            None => Ok(()),
        }
    }

    fn call_tool<'a>(
        &'a self,
        ctx: &'a dyn ToolCallCtx,
        action: &'a str,
        args: serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, Problem>> {
        Box::pin(async move {
            let module = self
                .0
                .get()
                .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
            match action {
                "suggest_album" | "get_album_suggestion" => {
                    self.1.call(module, ctx, action, args).await
                }
                "list_phone_backups" => phone_backups::call_tool(module, ctx).await,
                "status" => status::call_tool(module, ctx, &self.2).await,
                "lookup" => lookup::call_tool(module, ctx, args).await,
                "map_clusters" => map::call_tool(module, ctx, args).await,
                "set_state" => state::call_tool(module, ctx, args).await,
                "create_album" | "list_albums" | "get_album" | "list_album_assets"
                | "add_to_album" | "remove_from_album" | "update_album" => {
                    albums_mcp::call_tool(module, ctx, action, args).await
                }
                _ => {
                    if let Some(intelligence) = &self.2
                        && let Some(answer) =
                            intelligence.call_tool(ctx, action, args.clone()).await
                    {
                        return answer;
                    }
                    assets::call_tool(module, ctx, action, args).await
                }
            }
        })
    }

    fn call_target<'a>(
        &'a self,
        ctx: &'a dyn ToolCallCtx,
        action: &'a str,
        args: &'a serde_json::Value,
    ) -> BoxFuture<'a, Option<String>> {
        match &self.2 {
            Some(intelligence) => intelligence.call_target(ctx, action, args),
            None => Box::pin(async { None }),
        }
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            config_with_tools(&ctx)?.validate_decoder_formats().await?;
            let _ = self.0.set(ctx);
            Ok(())
        })
    }

    fn worker_context_ready(&self, ctx: ModuleCtx) -> Result<(), ModuleError> {
        // This hook cannot await, so only the server also checks the decoders' format.
        config_with_tools(&ctx)?;
        let _ = self.0.set(ctx);
        Ok(())
    }
}

/// The configuration, refused when a media tool is missing: a job without its decoder
/// marks the photo as unsupported for good.
fn config_with_tools(ctx: &ModuleCtx) -> Result<PhotosConfig, ModuleError> {
    let config: PhotosConfig = ctx.config().map_err(|e| ModuleError(e.to_string()))?;
    match config.tool_errors().into_iter().next() {
        Some(error) => Err(ModuleError(error)),
        None => Ok(config),
    }
}

#[cfg(test)]
mod tests {
    use stube_sdk::contributions::collect;
    use stube_sdk::search::SearchSource;
    use stube_sdk::{ModulesConfig, ObjectResolver, Registry};

    use super::*;

    #[test]
    fn photos_resolves_albums_but_no_asset_and_searches_both() {
        let mut registry = Registry::default();
        for capability in manifest::manifest().capabilities {
            registry.provide(*capability);
        }
        registry.register(Box::new(Photos::default())).unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();

        let collected = collect(&order, &test_support::unchecked_validators()).unwrap();

        let sources: Vec<_> = collected.contributions.get::<SearchSource>().collect();
        let mut searched: Vec<_> = sources
            .iter()
            .map(|(_, source)| {
                let summaries = source.summaries.as_ref().unwrap();
                assert_eq!(summaries.object_type(), source.type_name);
                source.type_name.as_str()
            })
            .collect();
        searched.sort_unstable();
        assert_eq!(searched, ["photos/album", "photos/asset"]);
        let resolvers = collected.contributions.get::<Box<dyn ObjectResolver>>();
        let types: Vec<_> = resolvers.map(|(_, r)| r.object_type()).collect();
        assert_eq!(types, ["photos/album", "photos/asset"]);
    }
}
