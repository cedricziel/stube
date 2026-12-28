//! Household contacts shared through `CardDAV`.

#[cfg(test)]
mod tests;

mod api;
mod dav;
mod details;
mod export;
mod photo;
mod storage;
mod summaries;
pub use storage::Book;
pub use stube_vcard::{Card, MAX_CARD_BYTES};

use stube_sdk::{
    BoxFuture, Capability, Manifest, Migration, Module, ModuleCtx, ModuleError, Problem,
};

/// One shared address book in each enabled household.
#[derive(Debug, Default)]
pub struct Contacts(std::sync::OnceLock<ModuleCtx>);

impl Module for Contacts {
    fn manifest(&self) -> Manifest {
        Manifest::new("contacts", env!("CARGO_PKG_VERSION"))
            .contract("^1.26")
            .protocols(&["carddav"])
            .capabilities(&[Capability::Db, Capability::Authz, Capability::Mcp])
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            self.0
                .set(ctx)
                .map_err(|_| ModuleError("Contacts already started".into()))
        })
    }

    fn call_tool<'a>(
        &'a self,
        call: &'a dyn stube_sdk::mcp::ToolCallCtx,
        action: &'a str,
        args: serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, Problem>> {
        Box::pin(async move {
            let ctx = self
                .0
                .get()
                .ok_or_else(|| Problem::core(stube_sdk::CoreProblem::Internal))?;
            api::call(ctx, call, action, args).await
        })
    }

    fn call_target<'a>(
        &'a self,
        call: &'a dyn stube_sdk::mcp::ToolCallCtx,
        _action: &'a str,
        args: &'a serde_json::Value,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move { api::target(self.0.get()?, call.principal(), args).await })
    }

    fn contribute(&self, contributions: &mut stube_sdk::Contributions) -> Result<(), ModuleError> {
        api::contribute(contributions)?;
        contributions.add::<Box<dyn stube_sdk::exports::Exporter>>(Box::new(Self::default()));
        contributions.add(stube_web_embed::bundle!("web/dist"));
        contributions.add(
            stube_sdk::surface::ClientSurface::new()
                .nav("Contacts", "user")
                .route("/contacts/cards"),
        );
        contributions.add(stube_sdk::WellKnownClaim::new("carddav", "/dav/contacts/"));
        for route in dav::routes() {
            contributions.add(route);
        }
        Ok(())
    }

    fn migrations(&self) -> &'static [Migration] {
        &[
            Migration {
                version: 1,
                name: "shared address book",
                sql: include_str!("../migrations/0001_cards.sql"),
            },
            Migration {
                version: 2,
                name: "cards with an inline photo",
                sql: include_str!("../migrations/0002_card_photos.sql"),
            },
            Migration {
                version: 3,
                name: "summaries for lists and search",
                sql: include_str!("../migrations/0003_summaries.sql"),
            },
        ]
    }
}
