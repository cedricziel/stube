//! Sign-in through upstream `OpenID` Providers (the `federation` spec): the
//! providers an instance admin configures, how the server reaches them, and the
//! sign-in itself.

pub mod flow;
mod id_token;
pub mod links;
pub mod providers;

use serde::Deserialize;
use url::Url;

use crate::egress::{Egress, EgressError};
use crate::oauth::cimd::FetchFuture;

/// Largest accepted answer of an upstream provider, in bytes: discovery
/// documents and token responses outgrow the 5 KB of client metadata.
const MAX_BODY: usize = 64 * 1024;

/// How the server reaches a provider: [`Egress`] in the server, a fake in
/// tests.
pub trait Upstream: Send + Sync {
    /// Fetches the JSON document at `url`.
    fn get<'a>(&'a self, url: &'a Url) -> FetchFuture<'a>;

    /// Posts the urlencoded `form` to `url` with the `Authorization` header
    /// `authorization`, if any.
    fn post_form<'a>(
        &'a self,
        url: &'a Url,
        form: String,
        authorization: Option<&'a str>,
    ) -> FetchFuture<'a>;
}

impl Upstream for Egress {
    fn get<'a>(&'a self, url: &'a Url) -> FetchFuture<'a> {
        Box::pin(self.get_up_to(url, MAX_BODY))
    }

    fn post_form<'a>(
        &'a self,
        url: &'a Url,
        form: String,
        authorization: Option<&'a str>,
    ) -> FetchFuture<'a> {
        Box::pin(self.post_form_up_to(url, form, authorization, MAX_BODY))
    }
}

/// Why a provider's discovery document is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DiscoveryError {
    /// The document could not be fetched.
    #[error("the discovery document could not be fetched: {0}")]
    Fetch(#[from] EgressError),
    /// The document is not provider metadata.
    #[error("the discovery document is not valid provider metadata: {0}")]
    Invalid(String),
    /// The document names another issuer.
    #[error("the discovery document names the issuer {0:?}")]
    IssuerMismatch(String),
}

/// The members of a discovery document Stube uses.
#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
pub struct Metadata {
    /// The issuer, equal to the configured one.
    pub issuer: String,
    /// Where the browser is sent.
    pub authorization_endpoint: Url,
    /// Where the code is redeemed.
    pub token_endpoint: Url,
    /// The provider's signing keys.
    pub jwks_uri: Url,
    /// How a client may authenticate at the token endpoint.
    #[serde(default)]
    pub token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

impl Metadata {
    /// Whether the token endpoint takes HTTP Basic client authentication,
    /// the default when the document does not say (Discovery §3).
    fn takes_basic(&self) -> bool {
        self.token_endpoint_auth_methods_supported
            .as_ref()
            .is_none_or(|methods| methods.iter().any(|method| method == "client_secret_basic"))
    }
}

/// Fetches and checks the metadata of `issuer` (`OpenID` Connect Discovery
/// §4): the document must name exactly this issuer, and its endpoints must be
/// `https`.
///
/// # Errors
///
/// [`DiscoveryError`].
pub async fn discover(upstream: &dyn Upstream, issuer: &str) -> Result<Metadata, DiscoveryError> {
    let url = Url::parse(&format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    ))
    .map_err(|e| DiscoveryError::Invalid(e.to_string()))?;
    let fetched = upstream.get(&url).await?;
    let metadata: Metadata = serde_json::from_slice(&fetched.body)
        .map_err(|e| DiscoveryError::Invalid(e.to_string()))?;
    if metadata.issuer != issuer {
        return Err(DiscoveryError::IssuerMismatch(
            metadata.issuer.chars().take(200).collect(),
        ));
    }
    for endpoint in [
        &metadata.authorization_endpoint,
        &metadata.token_endpoint,
        &metadata.jwks_uri,
    ] {
        if endpoint.scheme() != "https" {
            return Err(DiscoveryError::Invalid(format!("{endpoint} is not https")));
        }
    }
    Ok(metadata)
}
