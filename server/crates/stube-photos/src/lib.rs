//! The Photos module (photos design D1): a household photo and video library over the
//! bytes Files holds. It stores metadata, never originals, and reads every original
//! through the core's content service (design D2).

mod album_edit;
mod album_items;
mod album_listing;
mod albums;
mod albums_mcp;
mod albums_rest;
mod assets;
pub mod authz;
pub mod config;
mod derive;
mod extract;
pub mod http;
mod identify;
pub mod ingest;
mod library;
mod lifecycle;
mod lookup;
pub mod manifest;
pub mod meta;
pub mod migrations;
mod motion;
mod pairing;
mod pairing_apply;
mod pairing_job;
mod pairing_plan;
mod search;
mod sidecar;
mod state;
pub mod surface;
#[cfg(test)]
mod test_support;
pub mod timeline;

use std::sync::{Arc, OnceLock};

use stube_sdk::mcp::ToolCallCtx;
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, Manifest, Migration, Module, ModuleCtx, ModuleError,
    Problem,
};

pub use config::PhotosConfig;
pub use manifest::MODULE_ID;

/// The Photos module.
#[derive(Debug, Default, Clone)]
pub struct Photos(Arc<OnceLock<ModuleCtx>>);

impl Module for Photos {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        for def in authz::types() {
            contributions.add(def);
        }
        for route in http::routes() {
            contributions.add(route);
        }
        albums::contribute(contributions);
        ingest::contribute(contributions, self.0.clone());
        extract::contribute(contributions, self.0.clone());
        identify::contribute(contributions, self.0.clone());
        for tool in albums_mcp::tools().map_err(|error| ModuleError(error.to_string()))? {
            contributions.add(tool);
        }
        contributions.add(assets::tool().map_err(|error| ModuleError(error.to_string()))?);
        contributions.add(lookup::tool().map_err(|error| ModuleError(error.to_string()))?);
        contributions.add(state::tool().map_err(|error| ModuleError(error.to_string()))?);
        pairing_job::contribute(contributions, self.0.clone());
        search::contribute(contributions, self.0.clone());
        contributions.add(surface::surface());
        contributions.add(stube_web_embed::bundle!("web/dist"));
        Ok(())
    }

    fn migrations(&self) -> &'static [Migration] {
        migrations::MIGRATIONS
    }

    fn validate_config(&self, section: &serde_json::Value) -> Result<(), ModuleError> {
        PhotosConfig::parse(section)?.validate()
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
                "lookup" => lookup::call_tool(module, ctx, args).await,
                "set_state" => state::call_tool(module, ctx, args).await,
                "create_album" | "list_albums" | "get_album" | "list_album_assets"
                | "add_to_album" | "remove_from_album" | "update_album" => {
                    albums_mcp::call_tool(module, ctx, action, args).await
                }
                _ => assets::call_tool(module, ctx, action, args).await,
            }
        })
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            let config: PhotosConfig = ctx.config().map_err(|e| ModuleError(e.to_string()))?;
            if let Some(error) = config.tool_errors().into_iter().next() {
                return Err(ModuleError(error));
            }
            config.validate_decoder_formats().await?;
            let _ = self.0.set(ctx);
            Ok(())
        })
    }
}
