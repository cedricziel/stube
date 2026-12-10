//! The Photos module (photos design D1): a household photo and video library over the
//! bytes Files holds. It stores metadata, never originals, and reads every original
//! through the core's content service (design D2).

pub mod authz;
pub mod config;
mod derive;
mod extract;
pub mod http;
pub mod ingest;
mod lifecycle;
pub mod manifest;
pub mod meta;
pub mod migrations;
pub mod surface;
#[cfg(test)]
mod test_support;
pub mod timeline;

use std::sync::{Arc, OnceLock};

use stube_sdk::{BoxFuture, Contributions, Manifest, Migration, Module, ModuleCtx, ModuleError};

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
        ingest::contribute(contributions, self.0.clone());
        extract::contribute(contributions, self.0.clone());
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

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            let _ = self.0.set(ctx.clone());
            let config: PhotosConfig = ctx.config().map_err(|e| ModuleError(e.to_string()))?;
            // Warnings wait for `start`: logging is not set up while the server loads.
            for warning in config.tool_warnings() {
                tracing::warn!(module = MODULE_ID, "{warning}");
            }
            Ok(())
        })
    }
}
