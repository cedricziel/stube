//! A shared address book in each household, and a private one for each member.

#[cfg(test)]
mod tests;

mod api;
mod birthdays;
mod books;
mod dav;
mod deletions;
mod details;
mod export;
mod import;
mod kept;
mod manage;
mod photo;
mod save;
mod search;
mod storage;
mod summaries;
pub use books::Place;
use books::{ADDED, COLLECTIONS};
pub use storage::Books;
pub use stube_vcard::{Card, MAX_CARD_BYTES};

use std::sync::{Arc, OnceLock};
use stube_sdk::{
    BoxFuture, Capability, Manifest, Migration, Module, ModuleCtx, ModuleError, Problem,
};

/// The household Contacts module.
#[derive(Debug, Default)]
pub struct Contacts(Arc<OnceLock<ModuleCtx>>);

impl Module for Contacts {
    fn manifest(&self) -> Manifest {
        Manifest::new("contacts", env!("CARGO_PKG_VERSION"))
            .contract("^1.53")
            .protocols(&["carddav"])
            .capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Mcp,
                Capability::Jobs,
                Capability::Events,
                Capability::Search,
            ])
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            self.0
                .set(ctx)
                .map_err(|_| ModuleError("Contacts already started".into()))
        })
    }

    fn worker_context_ready(&self, ctx: ModuleCtx) -> Result<(), ModuleError> {
        // A server that also runs jobs may have started the module already.
        let _ = self.0.set(ctx);
        Ok(())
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
        action: &'a str,
        args: &'a serde_json::Value,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move { api::target(self.0.get()?, call.principal(), action, args).await })
    }

    fn contribute(&self, contributions: &mut stube_sdk::Contributions) -> Result<(), ModuleError> {
        contributions.add(COLLECTIONS.authz_type());
        COLLECTIONS.contribute(contributions, self.0.clone());
        contributions.add(ADDED.authz_type());
        ADDED.contribute(contributions, self.0.clone());
        kept::contribute(contributions, self.0.clone());
        api::contribute(contributions)?;
        contributions.add::<Box<dyn stube_sdk::DateSource>>(Box::new(birthdays::Birthdays));
        search::contribute(contributions, self.0.clone());
        contributions.add::<Box<dyn stube_sdk::exports::Exporter>>(Box::new(Self::default()));
        for resolver in save::BookResolver::ALL {
            contributions.add::<Box<dyn stube_sdk::ObjectResolver>>(Box::new(resolver));
        }
        contributions.add(stube_web_embed::bundle!("web/dist"));
        contributions.add(
            stube_sdk::surface::ClientSurface::new()
                .nav_entry(
                    stube_sdk::surface::NavEntry::new("Contacts", "user").named("de", "Kontakte"),
                )
                .route("/contacts/cards")
                .route("/contacts/contact/{id}"),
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
            Migration {
                version: 4,
                name: "private books",
                sql: include_str!("../migrations/0004_private_books.sql"),
            },
            Migration {
                version: 5,
                name: "contacts in search",
                sql: include_str!("../migrations/0005_search.sql"),
            },
            Migration {
                version: 6,
                name: "added books",
                sql: include_str!("../migrations/0006_added_books.sql"),
            },
            Migration {
                version: 7,
                name: "birthdays",
                sql: include_str!("../migrations/0007_birthdays.sql"),
            },
            Migration {
                version: 8,
                name: "kept contacts",
                sql: include_str!("../migrations/0008_kept_cards.sql"),
            },
        ]
    }
}
