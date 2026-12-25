//! A mock upstream `OpenID` Provider, answering in memory in place of the
//! guarded outbound client.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use stube_identity::egress::{EgressError, Fetched};
use stube_identity::federation::Upstream;
use stube_identity::federation::providers::{NewProvider, Provider, ProviderSettings, Providers};
use stube_identity::oauth::cimd::FetchFuture;
use url::Url;

use super::Fixture;

/// The mock provider's issuer, in the per-client form Kanidm uses.
pub const UPSTREAM_ISSUER: &str = "https://idm.example/oauth2/openid/stube";
/// Stube's client ID there.
pub const UPSTREAM_CLIENT: &str = "stube";
/// Stube's client secret there.
pub const UPSTREAM_SECRET: &str = "s3cret:with/specials";

/// The mock provider: documents by URL.
#[derive(Debug, Default)]
pub struct MockUpstream {
    documents: Mutex<HashMap<String, Value>>,
}

impl MockUpstream {
    /// A provider serving its discovery document at [`UPSTREAM_ISSUER`].
    #[must_use]
    pub fn new() -> Arc<Self> {
        let mock = Arc::new(Self::default());
        mock.serve_discovery(UPSTREAM_ISSUER, &json!({}));
        mock
    }

    /// Serves `document` at `url`.
    pub fn serve(&self, url: &str, document: Value) {
        self.documents
            .lock()
            .unwrap()
            .insert(url.to_owned(), document);
    }

    /// Serves a discovery document at `issuer`, with `overrides` on top.
    pub fn serve_discovery(&self, issuer: &str, overrides: &Value) {
        let mut document = json!({
            "issuer": issuer,
            "authorization_endpoint": "https://idm.example/ui/oauth2",
            "token_endpoint": "https://idm.example/oauth2/token",
            "jwks_uri": format!("{issuer}/public_key.jwk"),
            "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post"],
        });
        for (name, value) in overrides.as_object().unwrap() {
            document[name] = value.clone();
        }
        self.serve(
            &format!("{issuer}/.well-known/openid-configuration"),
            document,
        );
    }
}

impl Upstream for MockUpstream {
    fn get<'a>(&'a self, url: &'a Url) -> FetchFuture<'a> {
        Box::pin(async move {
            let documents = self.documents.lock().unwrap();
            let document = documents
                .get(url.as_str())
                .ok_or(EgressError::Status(404))?;
            Ok(Fetched::new(document.to_string().into_bytes(), None))
        })
    }
}

/// The provider `kanidm` at [`UPSTREAM_ISSUER`].
#[must_use]
pub fn new_provider() -> NewProvider {
    NewProvider {
        slug: "kanidm".into(),
        display_name: "Kanidm".into(),
        issuer: UPSTREAM_ISSUER.into(),
        settings: ProviderSettings {
            client_id: UPSTREAM_CLIENT.into(),
            client_secret: Some(UPSTREAM_SECRET.to_owned().into()),
            scopes: ["openid", "profile", "email"].map(str::to_owned).into(),
            enabled: true,
            allow_account_creation: false,
            trusted_for_auto_join: false,
        },
    }
}

impl Fixture {
    /// The provider service on this database, reaching `upstream`.
    #[must_use]
    pub fn providers(&self, upstream: &Arc<MockUpstream>) -> Providers {
        Providers::new(self.db().clone(), self.sealer.clone(), upstream.clone())
    }

    /// The provider `kanidm`, added.
    pub async fn kanidm(&self, upstream: &Arc<MockUpstream>) -> Provider {
        self.providers(upstream)
            .create(new_provider())
            .await
            .unwrap()
    }
}
