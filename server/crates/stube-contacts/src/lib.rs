//! Household contacts shared through `CardDAV`.

#[cfg(test)]
mod tests;

/// Maximum accepted wire size for one resource, including any inline photo.
pub const MAX_CARD_BYTES: usize = 1024 * 1024;

/// A single vCard with its original physical lines intact.
pub struct Card<'a> {
    source: &'a str,
    uid: String,
    name: String,
    phone: Option<String>,
    telephone: Option<(std::ops::Range<usize>, String)>,
}

impl std::fmt::Debug for Card<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Card").finish_non_exhaustive()
    }
}

impl<'a> Card<'a> {
    /// Check the vCard 3.0 envelope and fields needed for safe storage.
    /// Only unfold for inspection. Re-encoding can discard client extensions.
    #[must_use]
    pub fn parse(source: &'a str) -> Option<Self> {
        if source.len() > MAX_CARD_BYTES || source.contains(['\0', '\u{fffe}', '\u{ffff}']) {
            return None;
        }
        let mut lines = source.lines();
        if !lines.next()?.eq_ignore_ascii_case("BEGIN:VCARD")
            || !lines.next_back()?.eq_ignore_ascii_case("END:VCARD")
        {
            return None;
        }
        let mut lines = lines.peekable();
        let mut version = None;
        let mut uid = None;
        let mut formatted = None;
        let mut phone = None;
        let mut telephone = None;
        let mut name = None;
        while let Some(line) = lines.next() {
            let mut field = line.to_owned();
            let mut last = line;
            while let Some(next) = lines.next_if(|s| s.starts_with([' ', '\t'])) {
                field.push_str(&next[1..]);
                last = next;
            }
            if field.chars().any(|c| c.is_control() && c != '\t') {
                return None;
            }
            let mut quoted = false;
            let (header, value) = field.split_once(|c| {
                if c == '"' {
                    quoted = !quoted;
                }
                c == ':' && !quoted
            })?;
            let key = header.split(';').next()?.rsplit('.').next()?;
            if key.is_empty() || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
                return None;
            }
            let slot = match key.to_ascii_uppercase().as_str() {
                "BEGIN" | "END" => return None,
                "VERSION" => &mut version,
                "UID" if value.len() > 1024 => return None,
                "UID" => &mut uid,
                "TEL" if phone.is_none() => {
                    phone = Some(value.to_owned());
                    // Both slices come from source.lines(). Keep the physical span so
                    // a correction drops every continuation and no adjacent field.
                    let start = line.as_ptr().addr() - source.as_ptr().addr();
                    let end = last.as_ptr().addr() - source.as_ptr().addr() + last.len();
                    telephone = Some((start..end, header.to_owned()));
                    continue;
                }
                "FN" => &mut formatted,
                "N" => &mut name,
                _ => continue,
            };
            if value.trim().is_empty() || slot.replace(value.to_owned()).is_some() {
                return None;
            }
        }
        if version.as_deref()? != "3.0" || name.is_none() {
            return None;
        }
        Some(Self {
            source,
            uid: uid?,
            name: formatted?,
            phone,
            telephone,
        })
    }

    /// The unfolded identifier, unique within this household's book.
    #[must_use]
    pub fn uid(&self) -> &str {
        &self.uid
    }

    /// The exact payload supplied by the importing client.
    #[must_use]
    pub fn source(&self) -> &'a str {
        self.source
    }
}

mod api;
mod dav;
mod export;
mod storage;
pub use storage::Book;

use stube_sdk::{
    BoxFuture, Capability, Manifest, Migration, Module, ModuleCtx, ModuleError, Problem,
};

/// One shared address book in each enabled household.
#[derive(Debug, Default)]
pub struct Contacts(std::sync::OnceLock<ModuleCtx>);

impl Module for Contacts {
    fn manifest(&self) -> Manifest {
        Manifest::new("contacts", env!("CARGO_PKG_VERSION"))
            .contract("^1.14")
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
        ]
    }
}
