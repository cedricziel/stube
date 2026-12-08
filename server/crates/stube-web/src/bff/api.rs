//! The web session on the API (design D16, API authentication): the gateway
//! hands the `__Host-stube_web` cookie of a REST request to [`WebSessions`],
//! which answers with the session's access token and CSRF token; the gateway
//! then verifies the token like any bearer token.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use http::Method;
use stube_gateway::{WebCredential, WebSessionAuthenticator};
use stube_identity::web::{AccessToken, WebGrant, WebTokenError};
use stube_sdk::{BoxFuture, CoreProblem, Problem};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::BffServices;
use super::store::{self, Family, StoreError};

/// The API prefix under which a session uses its admin family: `/api/v<major>/admin/`
/// (files design D25 mounts module instance-admin routes there).
const ADMIN_PREFIX: &str = "/api/v";
/// How many refreshes and sign-outs run at once, process-wide; the pool has
/// 10 connections by default, and each holds two.
const MAX_SECOND_CONNECTIONS: usize = 2;
/// How long before it expires an access token is replaced.
const EARLY: Duration = Duration::seconds(60);

/// A web session's token family.
type Key = (Uuid, Family);

/// Access tokens of web sessions by session and family, only ever in process
/// memory, and the refreshes in flight.
pub(crate) struct TokenCache {
    tokens: Mutex<HashMap<Key, Cached>>,
    flights: Mutex<HashMap<Key, Arc<tokio::sync::Mutex<()>>>>,
    /// Bounds the work running at once that holds a pooled connection with
    /// a session row locked while identity takes another (refreshes and
    /// sign-outs), so a burst of it (after a restart, say) must not take the
    /// whole pool.
    second_connections: Arc<tokio::sync::Semaphore>,
}

impl Default for TokenCache {
    fn default() -> Self {
        Self {
            tokens: Mutex::default(),
            flights: Mutex::default(),
            second_connections: Arc::new(tokio::sync::Semaphore::new(MAX_SECOND_CONNECTIONS)),
        }
    }
}

struct Cached {
    token: Arc<AccessToken>,
    /// The family the token is of: a family replaced through another
    /// process leaves its token here, and the row names the new one.
    sid: Uuid,
    /// When the token is no longer handed out.
    stale_at: OffsetDateTime,
}

impl TokenCache {
    /// The cached access token of `key`, if it is of family `sid` and not
    /// stale at `now`.
    fn get(&self, key: (Uuid, Family), sid: Uuid, now: OffsetDateTime) -> Option<Arc<AccessToken>> {
        let tokens = self.tokens.lock().unwrap_or_else(PoisonError::into_inner);
        tokens
            .get(&key)
            .filter(|cached| cached.sid == sid && cached.stale_at > now)
            .map(|cached| Arc::clone(&cached.token))
    }

    /// Caches `token` of family `sid`, which identity issued at `now` for
    /// `expires_in` seconds, dropping every stale token.
    fn put(
        &self,
        key: (Uuid, Family),
        sid: Uuid,
        token: AccessToken,
        expires_in: i64,
        now: OffsetDateTime,
    ) -> Arc<AccessToken> {
        let token = Arc::new(token);
        let mut tokens = self.tokens.lock().unwrap_or_else(PoisonError::into_inner);
        tokens.retain(|_, cached| cached.stale_at > now);
        tokens.insert(
            key,
            Cached {
                token: Arc::clone(&token),
                sid,
                stale_at: now + Duration::seconds(expires_in) - EARLY,
            },
        );
        token
    }

    fn remove(&self, key: (Uuid, Family)) {
        let mut tokens = self.tokens.lock().unwrap_or_else(PoisonError::into_inner);
        tokens.remove(&key);
    }

    /// The lock that lets one request at a time refresh `key`, so the others
    /// wait in memory rather than on the session row with a connection each.
    fn flight(&self, key: (Uuid, Family)) -> Arc<tokio::sync::Mutex<()>> {
        let mut flights = self.flights.lock().unwrap_or_else(PoisonError::into_inner);
        // A lock nobody holds or waits for is only kept by the map.
        flights.retain(|_, lock| Arc::strong_count(lock) > 1);
        Arc::clone(flights.entry(key).or_default())
    }
}

/// The BFF's [`WebSessionAuthenticator`]: the cached access token of the
/// session's household family, or of its admin family for instance-admin paths
/// (`/api/v<major>/admin/…`), refreshed through identity when it is about to expire.
/// Without a usable admin family a session uses its household family there
/// too, which the route's scope check then refuses.
#[derive(Debug, Clone)]
pub struct WebSessions {
    bff: BffServices,
}

impl BffServices {
    /// Caches the access token of `grant`, issued just now, as that of
    /// `family` of session `id`.
    pub(crate) fn cache_access_token(
        &self,
        key: (Uuid, Family),
        grant: WebGrant,
    ) -> Arc<AccessToken> {
        self.cache.put(
            key,
            grant.sid,
            grant.access_token,
            grant.expires_in,
            self.clock.now(),
        )
    }

    /// A permit of [`TokenCache::second_connections`]: work that holds a
    /// session row lock while identity takes another connection runs only
    /// with one.
    pub(crate) async fn second_connection_permit(
        &self,
    ) -> Option<tokio::sync::OwnedSemaphorePermit> {
        Arc::clone(&self.cache.second_connections)
            .acquire_owned()
            .await
            .ok()
    }

    /// Puts `grant`'s family in place of `family` of session `id` and
    /// revokes the family it replaces; `false` when the session is gone. The
    /// family's refresh flight is held throughout, so no refresh of this
    /// process caches a token of the old family afterwards. A grant that is
    /// not stored is revoked.
    pub(crate) async fn replace_family(
        &self,
        id: Uuid,
        family: Family,
        grant: WebGrant,
    ) -> Result<bool, StoreError> {
        let Some(refresh) = grant
            .refresh_token
            .as_ref()
            .map(|t| zeroize::Zeroizing::new(t.expose().to_owned()))
        else {
            return Ok(false);
        };
        let key = (id, family);
        let _flight = self.cache.flight(key).lock_owned().await;
        let old = match store::replace_family(self, id, family, &grant, &refresh).await {
            Ok(Some(old)) => old,
            Ok(None) => {
                self.revoke_quietly(&refresh, family).await;
                return Ok(false);
            }
            Err(error) => {
                self.revoke_quietly(&refresh, family).await;
                return Err(error);
            }
        };
        self.cache_access_token(key, grant);
        if let Some(old) = old {
            self.revoke_quietly(&old, family).await;
        }
        Ok(true)
    }

    /// Revokes `refresh`'s family, logging a failure: the token is stored
    /// nowhere, so it cannot be used, and the family lapses on its own.
    pub(crate) async fn revoke_quietly(&self, refresh: &str, family: Family) {
        if let Err(error) = self.tokens.revoke(refresh).await {
            tracing::warn!(%error, ?family, "could not revoke a web session token family");
        }
    }

    /// Forgets the cached access tokens of session `id`.
    /// Forgets the cached access token of `family` of session `id`, e.g. after
    /// the family was rebound to another household while keeping its id.
    pub(crate) fn forget_access_token(&self, id: Uuid, family: Family) {
        self.cache.remove((id, family));
    }

    pub(crate) fn forget_access_tokens(&self, id: Uuid) {
        for family in [Family::Household, Family::Admin] {
            self.cache.remove((id, family));
        }
    }
}

impl WebSessions {
    /// The authenticator of the web sessions the BFF of `services` signs in;
    /// it shares their access-token cache.
    #[must_use]
    pub fn new(services: BffServices) -> Self {
        Self { bff: services }
    }

    /// The access token of `family` `sid` of session `id`: the cached one, else a
    /// refreshed one; `None` when the family is gone. One request of this
    /// process refreshes at a time, and the refresh runs to its end even if
    /// the request is dropped: identity has rotated the refresh token, and
    /// losing the rotated one would end the session.
    async fn access_token(
        &self,
        id: Uuid,
        family: Family,
        sid: Uuid,
    ) -> Result<Option<Arc<AccessToken>>, Problem> {
        let key = (id, family);
        if let Some(token) = self.bff.cache.get(key, sid, self.bff.clock.now()) {
            return Ok(Some(token));
        }
        let refreshing = self.bff.cache.flight(key).lock_owned().await;
        // The request that held the lock may have refreshed.
        if let Some(token) = self.bff.cache.get(key, sid, self.bff.clock.now()) {
            return Ok(Some(token));
        }
        let bff = self.bff.clone();
        // The task keeps this session's flight until it ends, so a request
        // that gives up waiting cannot let a second refresh start.
        tokio::spawn(async move {
            let _refreshing = refreshing;
            let Some(_permit) = bff.second_connection_permit().await else {
                return Err(Problem::core(CoreProblem::Internal));
            };
            refresh(&bff, key).await
        })
        .await
        .unwrap_or_else(|error| {
            tracing::error!(%error, "a web session refresh failed");
            Err(Problem::core(CoreProblem::Internal))
        })
    }
}

/// Refreshes `family` of session `id` under a lock on its row, which also
/// serialises refreshes across processes, and stores the rotated refresh
/// token before the access token is cached and used, so no refresh token is
/// ever presented twice. A family identity refuses, or whose stored token
/// does not open, is dropped: `None`.
async fn refresh(
    bff: &BffServices,
    (id, family): (Uuid, Family),
) -> Result<Option<Arc<AccessToken>>, Problem> {
    let mut tx = bff.db.instance_tx().await.map_err(store_failed)?;
    let refresh = match store::lock_refresh(bff, &mut tx, id, family).await {
        Ok(Some(refresh)) => refresh,
        Ok(None) => return Ok(None),
        Err(StoreError::Open) => {
            tracing::warn!(?family, "a web session's refresh token does not open");
            return drop_family(bff, tx, (id, family)).await;
        }
        Err(error) => return Err(store_failed(error)),
    };
    let grant = match bff.tokens.refresh(&refresh).await {
        Ok(grant) => grant,
        Err(WebTokenError::InvalidGrant(reason)) => {
            tracing::info!(reason, ?family, "web session refresh refused");
            return drop_family(bff, tx, (id, family)).await;
        }
        Err(error) => {
            tracing::error!(%error, "could not refresh a web session");
            return Err(Problem::core(CoreProblem::NotReady));
        }
    };
    let Some(rotated) = &grant.refresh_token else {
        tracing::error!("a web session refresh returned no refresh token");
        return drop_family(bff, tx, (id, family)).await;
    };
    store::store_refresh(bff, &mut tx, id, family, rotated.expose())
        .await
        .map_err(store_failed)?;
    tx.commit().await.map_err(store_failed)?;
    Ok(Some(bff.cache_access_token((id, family), grant)))
}

/// Ends `family` of session `id` and forgets its access token: `None`.
async fn drop_family(
    bff: &BffServices,
    mut tx: stube_db::InstanceTx,
    key: (Uuid, Family),
) -> Result<Option<Arc<AccessToken>>, Problem> {
    store::drop_family(&mut tx, key.0, key.1)
        .await
        .map_err(store_failed)?;
    tx.commit().await.map_err(store_failed)?;
    bff.cache.remove(key);
    Ok(None)
}

impl WebSessionAuthenticator for WebSessions {
    fn authenticate<'a>(
        &'a self,
        cookie: &'a str,
        _method: &'a Method,
        path: &'a str,
    ) -> BoxFuture<'a, Result<WebCredential, Problem>> {
        Box::pin(async move {
            let session = store::for_api(&self.bff, cookie)
                .await
                .map_err(store_failed)?
                .ok_or_else(unauthenticated)?;
            let mut token = None;
            if let Some(admin_sid) = session.admin_sid
                && is_admin_path(path)
            {
                token = self
                    .access_token(session.id, Family::Admin, admin_sid)
                    .await?;
            }
            if token.is_none()
                && let Some(sid) = session.sid
            {
                token = self
                    .access_token(session.id, Family::Household, sid)
                    .await?;
            }
            let token = token.ok_or_else(unauthenticated)?;
            Ok(WebCredential::new(
                token.expose().to_owned(),
                session.csrf_token,
            ))
        })
    }
}

fn unauthenticated() -> Problem {
    Problem::core(CoreProblem::Unauthenticated)
}

/// Whether `path` is an instance-admin API path (`/api/v<major>/admin/…`): a web session
/// serves it with its admin family, whatever the API version.
fn is_admin_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix(ADMIN_PREFIX) else {
        return false;
    };
    let Some((major, rest)) = rest.split_once('/') else {
        return false;
    };
    !major.is_empty()
        && major.bytes().all(|byte| byte.is_ascii_digit())
        && rest.starts_with("admin/")
}

fn store_failed(error: impl Into<StoreError>) -> Problem {
    let error = error.into();
    tracing::error!(%error, "could not use a web session");
    Problem::core(CoreProblem::NotReady)
}

#[cfg(test)]
mod tests {
    use super::is_admin_path;

    #[test]
    fn instance_admin_paths_of_any_version_use_the_admin_family() {
        for path in [
            "/api/v1/admin/files/mounts",
            "/api/v2/admin/files/mounts",
            "/api/v10/admin/photos/albums",
        ] {
            assert!(is_admin_path(path), "{path}");
        }
        for path in [
            "/api/v1/admin",
            "/api/v1/administrators",
            "/api/v1/files/admin/mounts",
            "/api/admin/files",
            "/api/v1/files/mounts",
            "/api/vX/admin/files/mounts",
        ] {
            assert!(!is_admin_path(path), "{path}");
        }
    }
}
