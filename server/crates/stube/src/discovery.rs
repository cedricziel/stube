//! `GET /.well-known/stube`: what this server is, which modules it runs and where their
//! APIs live, the same for every caller (design D12).

use std::collections::BTreeMap;

use axum::body::Bytes;
use axum::http::HeaderValue;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::Value;
use stube_sdk::StartupOrder;
use url::Url;

/// Members of the document no core component may replace.
const RESERVED_MEMBERS: [&str; 5] = ["name", "version", "public_url", "modules", "links"];

/// Why a link or capability object was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DiscoveryError {
    /// The link name does not match `[a-z][a-z0-9-]*`.
    #[error("discovery link name `{0}` must match `[a-z][a-z0-9-]*`")]
    LinkName(String),
    /// The link does not point under `public_url`.
    #[error("discovery link `{name}` must be an absolute URL under {public_url}, not {url}")]
    LinkTarget {
        /// The link name.
        name: String,
        /// The offending URL.
        url: String,
        /// The server's public URL.
        public_url: String,
    },
    /// The capability object would replace a member defined by the core.
    #[error("discovery member `{0}` is defined by the core and cannot be replaced")]
    Reserved(String),
    /// The name was added twice.
    #[error("discovery member or link `{0}` is already set")]
    Duplicate(String),
}

#[derive(Serialize)]
struct ModuleEntry {
    id: &'static str,
    version: &'static str,
    api: String,
    protocols: &'static [&'static str],
}

/// Collects the discovery document; core components add links and capability objects.
#[derive(Debug)]
pub struct DiscoveryBuilder {
    public_url: Url,
    modules: Vec<(&'static str, &'static str, &'static [&'static str])>,
    links: BTreeMap<String, String>,
    capabilities: BTreeMap<String, Value>,
}

impl DiscoveryBuilder {
    /// Adds the link `name` to an absolute URL under `public_url`.
    ///
    /// # Errors
    ///
    /// A malformed or duplicate name, or a URL outside `public_url`.
    pub fn link(mut self, name: &str, url: &Url) -> Result<Self, DiscoveryError> {
        let valid_name = name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !valid_name {
            return Err(DiscoveryError::LinkName(name.to_owned()));
        }
        let base = self.public_url.as_str();
        if url.origin() != self.public_url.origin() || !url.as_str().starts_with(base) {
            return Err(DiscoveryError::LinkTarget {
                name: name.to_owned(),
                url: url.to_string(),
                public_url: base.to_owned(),
            });
        }
        if self
            .links
            .insert(name.to_owned(), url.to_string())
            .is_some()
        {
            return Err(DiscoveryError::Duplicate(name.to_owned()));
        }
        Ok(self)
    }

    /// Adds a top-level capability object, e.g. `mcp`.
    ///
    /// # Errors
    ///
    /// A member defined by the core, or one already added.
    pub fn capability(mut self, name: &str, object: Value) -> Result<Self, DiscoveryError> {
        if RESERVED_MEMBERS.contains(&name) {
            return Err(DiscoveryError::Reserved(name.to_owned()));
        }
        if self.capabilities.insert(name.to_owned(), object).is_some() {
            return Err(DiscoveryError::Duplicate(name.to_owned()));
        }
        Ok(self)
    }

    /// The document, serialized once.
    #[must_use]
    pub fn build(self) -> Discovery {
        let mut document = serde_json::Map::new();
        for (name, object) in self.capabilities {
            document.insert(name, object);
        }
        document.insert("name".into(), "stube".into());
        document.insert("version".into(), env!("CARGO_PKG_VERSION").into());
        document.insert(
            "public_url".into(),
            self.public_url.as_str().trim_end_matches('/').into(),
        );
        let modules: Vec<ModuleEntry> = self
            .modules
            .into_iter()
            .map(|(id, version, protocols)| ModuleEntry {
                id,
                version,
                api: format!("/api/{id}/v1"),
                protocols,
            })
            .collect();
        document.insert("modules".into(), serde_json::json!(modules));
        document.insert("links".into(), serde_json::json!(self.links));
        Discovery {
            // A map of strings and JSON values always serializes.
            body: Bytes::from(serde_json::to_vec(&document).unwrap_or_default()),
        }
    }
}

/// The served discovery document.
#[derive(Debug, Clone)]
pub struct Discovery {
    body: Bytes,
}

impl Discovery {
    /// A document for the enabled modules in `order` (the core pseudo-module is not
    /// listed), reachable at `public_url`.
    #[must_use]
    pub fn builder(public_url: Url, order: &StartupOrder<'_>) -> DiscoveryBuilder {
        DiscoveryBuilder {
            public_url,
            modules: order
                .iter()
                .map(|(manifest, _)| manifest)
                .filter(|manifest| manifest.id != "core")
                .map(|manifest| (manifest.id, manifest.version, manifest.protocols))
                .collect(),
            links: BTreeMap::new(),
            capabilities: BTreeMap::new(),
        }
    }
}

impl IntoResponse for Discovery {
    fn into_response(self) -> Response {
        (
            [
                (CONTENT_TYPE, HeaderValue::from_static("application/json")),
                (
                    CACHE_CONTROL,
                    HeaderValue::from_static("public, max-age=300"),
                ),
            ],
            self.body,
        )
            .into_response()
    }
}
