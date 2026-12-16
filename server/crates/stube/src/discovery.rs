//! `GET /.well-known/stube`: what this server is, which modules it runs and where their
//! APIs live, the same for every caller (design D12).

use std::collections::BTreeMap;

use axum::body::Bytes;
use axum::http::HeaderValue;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::Value;
use stube_sdk::search::EmbeddingSpace;
use stube_sdk::{CORE_ID, StartupOrder};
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
    /// The capability name does not match `[a-z][a-z0-9-]*`, or its value is not an object.
    #[error("discovery capability `{0}` must be named `[a-z][a-z0-9-]*` and be a JSON object")]
    Capability(String),
    /// The capability object would replace a member defined by the core.
    #[error("discovery member `{0}` is defined by the core and cannot be replaced")]
    Reserved(String),
    /// The name was added twice.
    #[error("discovery member or link `{0}` is already set")]
    Duplicate(String),
}

#[derive(Debug, Serialize)]
struct ModuleEntry {
    id: &'static str,
    version: &'static str,
    api: String,
    protocols: &'static [&'static str],
}

/// The document; capability objects sit next to the members the core defines.
#[derive(Serialize)]
struct Document<'a> {
    #[serde(flatten)]
    capabilities: &'a BTreeMap<String, Value>,
    name: &'static str,
    version: &'static str,
    public_url: &'a str,
    modules: &'a [ModuleEntry],
    links: &'a BTreeMap<String, String>,
}

/// Collects the discovery document; core components add links and capability objects.
#[derive(Debug)]
pub struct DiscoveryBuilder {
    public_url: Url,
    modules: Vec<ModuleEntry>,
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
        if !is_member_name(name) {
            return Err(DiscoveryError::LinkName(name.to_owned()));
        }
        // `public_url` has no path, so its serialization ends in `/` and a prefix match
        // pins scheme, host and port.
        let base = self.public_url.as_str();
        if !url.as_str().starts_with(base) {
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
        if !is_member_name(name) || !object.is_object() {
            return Err(DiscoveryError::Capability(name.to_owned()));
        }
        if RESERVED_MEMBERS.contains(&name) {
            return Err(DiscoveryError::Reserved(name.to_owned()));
        }
        if self.capabilities.insert(name.to_owned(), object).is_some() {
            return Err(DiscoveryError::Duplicate(name.to_owned()));
        }
        Ok(self)
    }

    /// The document, serialized once.
    ///
    /// # Errors
    ///
    /// The capability objects do not serialize (a non-string map key, say).
    pub fn build(self) -> Result<Discovery, serde_json::Error> {
        let document = Document {
            capabilities: &self.capabilities,
            name: "stube",
            version: env!("CARGO_PKG_VERSION"),
            public_url: self.public_url.as_str().trim_end_matches('/'),
            modules: &self.modules,
            links: &self.links,
        };
        Ok(Discovery {
            body: Bytes::from(serde_json::to_vec(&document)?),
        })
    }
}

/// The `search` capability object. `source_types` lists the `<module>/<type>` kinds
/// registered as search sources by instance-enabled modules; the member is left out when
/// there are none, so a server without sources serves the document it always served and
/// clients read an absent member as unsupported. Per-household enablement is not in it,
/// since the document is the same for every caller.
#[must_use]
pub fn search_capability(
    languages: &[&str],
    semantic_spaces: &[EmbeddingSpace],
    source_types: &[String],
) -> Value {
    let mut search = serde_json::json!({
        "full_text": true,
        "languages": languages,
        "semantic_spaces": semantic_spaces.iter().map(|space| {
            serde_json::json!({"name": space.name, "dimension": space.dimension})
        }).collect::<Vec<_>>(),
    });
    if !source_types.is_empty() {
        search["source_types"] = serde_json::json!(source_types);
    }
    search
}

/// Whether `name` matches `[a-z][a-z0-9-]*`.
fn is_member_name(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The served discovery document.
#[derive(Debug, Clone)]
pub struct Discovery {
    body: Bytes,
}

impl Discovery {
    /// A document for the enabled modules in `order` (the core pseudo-module is not
    /// listed), reachable at `public_url`, linking the `OpenAPI` document.
    #[must_use]
    pub fn builder(public_url: Url, order: &StartupOrder<'_>) -> DiscoveryBuilder {
        // A relative path always joins onto an http(s) URL.
        let links = public_url
            .join("api/openapi.json")
            .map(|url| BTreeMap::from([("openapi".to_owned(), url.to_string())]))
            .unwrap_or_default();
        DiscoveryBuilder {
            public_url,
            modules: order
                .iter()
                .map(|(manifest, _)| manifest)
                .filter(|manifest| manifest.id != CORE_ID)
                .map(|manifest| ModuleEntry {
                    id: manifest.id,
                    version: manifest.version,
                    api: format!("/api/{}/v1", manifest.id),
                    protocols: manifest.protocols,
                })
                .collect(),
            links,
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

#[cfg(test)]
mod tests {
    use stube_sdk::{ModulesConfig, Registry};

    use super::*;

    fn builder() -> DiscoveryBuilder {
        let registry = Registry::default();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        Discovery::builder("https://home.example.org".parse().unwrap(), &order)
    }

    #[test]
    fn links_and_capabilities_are_checked() {
        let inside: Url = "https://home.example.org/.well-known/x".parse().unwrap();
        for (url, ok) in [
            ("https://home.example.org/.well-known/x", true),
            ("https://evil.example/x", false),
            ("http://home.example.org/x", false),
            ("https://home.example.org:8443/x", false),
        ] {
            let result = builder().link("x", &url.parse().unwrap());
            assert_eq!(result.is_ok(), ok, "{url}");
        }
        assert!(matches!(
            builder().link("Bad_Name", &inside),
            Err(DiscoveryError::LinkName(_))
        ));
        assert!(matches!(
            builder().link("x", &inside).unwrap().link("x", &inside),
            Err(DiscoveryError::Duplicate(_))
        ));
        let object = || serde_json::json!({});
        assert!(matches!(
            builder().capability("modules", object()),
            Err(DiscoveryError::Reserved(_))
        ));
        assert!(matches!(
            builder()
                .capability("mcp", object())
                .unwrap()
                .capability("mcp", object()),
            Err(DiscoveryError::Duplicate(_))
        ));
        for (name, value) in [("", object()), ("MCP", object()), ("mcp", Value::Null)] {
            assert!(
                matches!(
                    builder().capability(name, value),
                    Err(DiscoveryError::Capability(_))
                ),
                "{name}"
            );
        }
    }

    fn kinds(kinds: &[&str]) -> Vec<String> {
        kinds.iter().map(|kind| (*kind).to_owned()).collect()
    }

    #[test]
    fn search_capability_lists_registered_source_types() {
        let search = search_capability(&["english"], &[], &kinds(&["files/file", "photos/asset"]));

        assert_eq!(
            search["source_types"],
            serde_json::json!(["files/file", "photos/asset"])
        );
        assert_eq!(search["full_text"], true);
        assert_eq!(search["languages"], serde_json::json!(["english"]));
    }

    #[test]
    fn search_capability_omits_a_kind_whose_module_registers_no_source() {
        // The same module versions, but Photos registers no source: its kind is not
        // listed, and with no source at all the member is absent.
        let without_photos = search_capability(&[], &[], &kinds(&["files/file"]));
        let listed = without_photos["source_types"].as_array().unwrap();
        assert!(
            !listed.contains(&serde_json::json!("photos/asset")),
            "{listed:?}"
        );

        assert!(
            search_capability(&[], &[], &[])
                .get("source_types")
                .is_none()
        );
    }

    #[test]
    fn absent_source_types_member_is_backwards_compatible() {
        let space = EmbeddingSpace::new("clip-vit-b32", 768, 0.3);

        let search = search_capability(&["english"], &[space], &[]);

        assert_eq!(
            search,
            serde_json::json!({
                "full_text": true,
                "languages": ["english"],
                "semantic_spaces": [{"name": "clip-vit-b32", "dimension": 768}],
            })
        );
    }
}
