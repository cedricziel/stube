//! Client ID Metadata Documents (the `oidc-provider` spec): a `client_id`
//! that is an `https` URL names a JSON document describing the client. The
//! server fetches it through the guarded [`Egress`] client, accepts it only
//! when its `client_id` equals the URL and its metadata passes the dynamic
//! registration rules, and stores it as a `cimd` client.
//!
//! Documents are cached for their `max-age`, clamped to 5 minutes–24 hours.
//! Fetches count towards `cimd:ip` (20 per client IP per hour); cached
//! documents do not. At most [`STORE_CAP`] documents are kept: the least
//! recently used ones that hold no grant are evicted, so eviction never
//! revokes anyone's access.

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;

use serde::Deserialize;
use time::Duration;
use url::Url;

use crate::authn::throttle::{Bucket, RateLimited, Throttle, ThrottleError, ip_key};
use crate::clock::Clock;
use crate::egress::{Egress, EgressError, Fetched};
use crate::oauth::clients::{AUTH_NONE, Client, ClientError, Clients};
use crate::oauth::register;

/// Shortest time a document is cached.
const MIN_CACHE: Duration = Duration::minutes(5);
/// Longest time a document is cached.
const MAX_CACHE: Duration = Duration::hours(24);
/// Most documents stored.
pub const STORE_CAP: u32 = 1000;

/// A pending document fetch.
pub type FetchFuture<'a> = Pin<Box<dyn Future<Output = Result<Fetched, EgressError>> + Send + 'a>>;

/// Where documents come from: [`Egress`] in the server, a fake in tests.
pub trait DocumentSource: Send + Sync {
    /// Fetches the document at `url`.
    fn fetch<'a>(&'a self, url: &'a Url) -> FetchFuture<'a>;
}

impl DocumentSource for Egress {
    fn fetch<'a>(&'a self, url: &'a Url) -> FetchFuture<'a> {
        Box::pin(self.get(url))
    }
}

/// Resolving a document client failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CimdError {
    /// The URL, the fetch or the document is unacceptable (OAuth
    /// `invalid_client`); the reason is for logs and the error page.
    #[error("invalid client metadata document: {0}")]
    InvalidClient(String),
    /// Too many fetches from this client IP.
    #[error("too many client metadata fetches")]
    RateLimited(RateLimited),
    /// The client registry failed.
    #[error(transparent)]
    Db(#[from] ClientError),
    /// The throttle's database failed.
    #[error(transparent)]
    Throttle(stube_db::DbError),
}

impl From<ThrottleError> for CimdError {
    fn from(error: ThrottleError) -> Self {
        match error {
            ThrottleError::Limited(limited) => Self::RateLimited(limited),
            ThrottleError::Db(error) => Self::Throttle(error),
        }
    }
}

/// The document: RFC 7591 metadata plus its own `client_id`.
#[derive(Debug, Deserialize)]
struct Document {
    client_id: String,
    #[serde(flatten)]
    metadata: register::Request,
}

/// The document client resolver.
#[derive(Clone)]
pub struct Cimd {
    clients: Clients,
    source: Arc<dyn DocumentSource>,
    throttle: Throttle,
    clock: Arc<dyn Clock>,
    store_cap: u32,
}

impl std::fmt::Debug for Cimd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cimd").finish_non_exhaustive()
    }
}

impl Cimd {
    /// A resolver storing documents in `clients` and fetching them
    /// through `source`.
    #[must_use]
    pub fn new(
        clients: Clients,
        source: Arc<dyn DocumentSource>,
        throttle: Throttle,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            clients,
            source,
            throttle,
            clock,
            store_cap: STORE_CAP,
        }
    }

    /// The same resolver keeping at most `cap` documents.
    #[must_use]
    pub fn with_store_cap(mut self, cap: u32) -> Self {
        self.store_cap = cap;
        self
    }

    /// The client the document at `client_id` describes, fetched for a
    /// request from `ip` unless a fresh copy is stored.
    ///
    /// # Errors
    ///
    /// [`CimdError`].
    pub async fn resolve(&self, client_id: &str, ip: IpAddr) -> Result<Client, CimdError> {
        let url = document_url(client_id)?;
        if let Some(client) = self.clients.fresh_cimd(client_id).await? {
            return Ok(client);
        }
        // Every fetch counts, successful or not, so the reservation stays.
        let _counted = self
            .throttle
            .reserve(Bucket::CimdIp, &ip_key(ip), self.clock.now())
            .await?;
        let fetched = self
            .source
            .fetch(&url)
            .await
            .map_err(|e| CimdError::InvalidClient(format!("fetching {client_id}: {e}")))?;
        let document: Document = serde_json::from_slice(&fetched.body)
            .map_err(|e| CimdError::InvalidClient(format!("{client_id}: {e}")))?;
        if document.client_id != client_id {
            return Err(CimdError::InvalidClient(format!(
                "the document at {client_id} names client_id {}",
                document.client_id
            )));
        }
        let mut metadata = document.metadata;
        // A document client cannot hold a shared secret: public only.
        match metadata.token_endpoint_auth_method.as_deref() {
            None | Some(AUTH_NONE) => metadata.token_endpoint_auth_method = Some(AUTH_NONE.into()),
            Some(_) => {
                return Err(CimdError::InvalidClient(format!(
                    "{client_id}: token_endpoint_auth_method must be none"
                )));
            }
        }
        let new = register::validate(metadata).map_err(|refusal| {
            CimdError::InvalidClient(format!("{client_id}: {}", refusal.description()))
        })?;
        let lifetime = fetched
            .max_age
            .map_or(MIN_CACHE, |secs| {
                Duration::seconds(i64::try_from(secs).unwrap_or(i64::MAX))
            })
            .clamp(MIN_CACHE, MAX_CACHE);
        Ok(self
            .clients
            .store_cimd(client_id, new, self.clock.now() + lifetime, self.store_cap)
            .await?)
    }
}

/// `client_id` as a document URL: `https`, port 443, a path, no
/// credentials, query or fragment, and already in canonical form so the
/// stored ID is exactly the URL fetched.
fn document_url(client_id: &str) -> Result<Url, CimdError> {
    let invalid = |why: &str| CimdError::InvalidClient(format!("{client_id}: {why}"));
    let url = Url::parse(client_id).map_err(|_| invalid("not a URL"))?;
    if url.scheme() != "https" || url.port_or_known_default() != Some(443) {
        return Err(invalid("must be an https URL on port 443"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid("must not contain credentials"));
    }
    if url.fragment().is_some() || url.query().is_some() {
        return Err(invalid("must not have a query or fragment"));
    }
    if url.path() == "/" {
        return Err(invalid("must have a path"));
    }
    if url.as_str() != client_id {
        return Err(invalid("must be in canonical form"));
    }
    Ok(url)
}
