//! Bearer token verification (design.md §4): identity's
//! [`TokenVerifier`] for each resource it issues tokens for.
//!
//! An access token is accepted when its signature verifies against a
//! published `EdDSA` key, its `typ` is `at+jwt`, its issuer and audience
//! match and it is within its lifetime (±30 s). One instance transaction
//! then reads whether its `jti` or `sid` was revoked, whether a refresh retry
//! has ended it (it stems from a reply of an earlier second) and how the account
//! stands now: active, and a member of the token's live, unsuspended
//! household (or, without a household, still an instance admin). The
//! membership role comes from that read, never from the token.
//!
//! The published keys are cached for 60 s, so a token whose
//! signature does not verify costs no database work. Keys are published a
//! day before they sign anything, so the cache never misses a new key.
//! Revoked `sid`s are read with the rest rather than from an in-process
//! cache, so a revocation by any instance takes effect on the next request.

use std::sync::Arc;

use serde_json::Value;
use stube_db::{Db, DbError};
use stube_sdk::principal::{ClientId, INSTANCE_ADMIN_SCOPE, Jti, PrincipalKind};
use stube_sdk::{
    AccountId, BoxFuture, CoreProblem, HouseholdId, Principal, Problem, SessionId, SignatureCheck,
    TokenVerifier,
};
use stube_sdk::{GlobalId, IssuedToken, LinkLookup, LinkTokenIssuer, Scopes};
use time::OffsetDateTime;
use url::Url;

use super::jwt::{ACCESS_TYP, AccessClaims, TOKEN_LIFETIME, TokenKind, sign, verify_signature};
use super::keys::{KeyAlg, KeyError, SigningKeys};
use super::pat::{PersonalAccessTokens, ResolvedPersonalToken};
use crate::clock::Clock;
use crate::crypto::{OpaqueKind, OpaqueToken};
use crate::oauth::metadata::issuer;
use crate::oauth::scopes::for_role;
use crate::oauth::token::{Standing, standing_since};

/// Clock skew accepted on `exp` and `iat`, in seconds.
pub(crate) const SKEW: i64 = 30;
/// How long the published `EdDSA` keys are cached.
const KEYS_CACHED: time::Duration = time::Duration::seconds(60);
/// How long they may still be used while newer ones cannot be read: a removed key stops
/// verifying at most this long after its removal.
const KEYS_USABLE: time::Duration = time::Duration::seconds(120);
/// How long after a failed read the next one waits, and how long a read may take while the
/// cached keys are still usable.
const KEYS_RETRY: std::time::Duration = std::time::Duration::from_secs(1);

/// A resource identity issues access tokens for; its URL is the tokens'
/// `aud`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Resource {
    /// `<public_url>/api`.
    Api,
    /// `<public_url>/mcp`.
    Mcp,
}

/// Verifies the access tokens of the provider at one `public_url`.
#[derive(Clone)]
pub struct TokenVerifiers(Arc<Inner>);

struct Inner {
    db: Db,
    keys: SigningKeys,
    clock: Arc<dyn Clock>,
    issuer: String,
    api: String,
    mcp: String,
    /// The published `EdDSA` keys and when they were read.
    keys_cache: std::sync::Mutex<Option<(OffsetDateTime, Arc<[Value]>)>>,
    /// Held by the one request that reads them; when the last read failed.
    keys_refresh: tokio::sync::Mutex<Option<std::time::Instant>>,
    /// The link lookup that authorizes link tokens; absent until the host wires it.
    links: std::sync::OnceLock<Arc<dyn LinkLookup>>,
}

impl std::fmt::Debug for TokenVerifiers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenVerifiers")
            .field("issuer", &self.0.issuer)
            .finish_non_exhaustive()
    }
}

/// A token that passed every check, with the account's live standing.
pub(crate) struct Checked {
    pub claims: AccessClaims,
    pub account: AccountId,
    pub household: Option<HouseholdId>,
    pub standing: Standing,
}

impl Checked {
    /// The token's scopes, `core:admin` only while the live role allows it.
    pub(crate) fn scopes(&self) -> Vec<String> {
        self.standing.allowed(
            self.claims
                .scope
                .split(' ')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
        )
    }
}

impl TokenVerifiers {
    /// Verifiers for the tokens `keys` sign for the provider at
    /// `public_url`.
    #[must_use]
    pub fn new(db: Db, keys: SigningKeys, public_url: &Url, clock: Arc<dyn Clock>) -> Self {
        let issuer = issuer(public_url);
        Self(Arc::new(Inner {
            db,
            keys,
            clock,
            api: format!("{issuer}/api"),
            mcp: format!("{issuer}/mcp"),
            issuer,
            keys_cache: std::sync::Mutex::new(None),
            keys_refresh: tokio::sync::Mutex::new(None),
            links: std::sync::OnceLock::new(),
        }))
    }

    /// Wires the link lookup the `/api` verifier uses for `kind=link` tokens
    /// (authorization's implementation of R61). Later calls change nothing.
    pub fn attach_link_lookup(&self, links: Arc<dyn LinkLookup>) {
        let _ = self.0.links.set(links);
    }

    /// The [`TokenVerifier`] for `resource`: it accepts only tokens whose
    /// `aud` is that resource.
    #[must_use]
    pub fn verifier(&self, resource: Resource) -> Arc<dyn TokenVerifier> {
        Arc::new(ResourceVerifier {
            tokens: self.clone(),
            resource,
        })
    }

    pub(crate) fn audience(&self, resource: Resource) -> &str {
        match resource {
            Resource::Api => &self.0.api,
            Resource::Mcp => &self.0.mcp,
        }
    }

    /// `token` if it is a valid access token for one of `resources` whose
    /// account may still use it; `None` otherwise.
    ///
    /// # Errors
    ///
    /// [`KeyError`] when the keys or the database cannot be read.
    pub(crate) async fn check(
        &self,
        token: &str,
        resources: &[Resource],
    ) -> Result<Option<Checked>, KeyError> {
        let Some(claims) = self.decode(token, resources).await? else {
            return Ok(None);
        };
        self.check_claims(claims).await
    }

    /// [`TokenVerifiers::check`] for decoded claims of an account token.
    async fn check_claims(&self, claims: AccessClaims) -> Result<Option<Checked>, KeyError> {
        let (Ok(account), Ok(household)) = (
            claims.sub.parse::<AccountId>(),
            claims
                .hh
                .as_deref()
                .map(str::parse::<HouseholdId>)
                .transpose(),
        ) else {
            return Ok(None);
        };
        let mut tx = self.0.db.instance_tx().await?;
        let revoked: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.revoked_jti WHERE jti = $1) \
                 OR EXISTS (SELECT 1 FROM core.revoked_sids WHERE sid = $2) \
                 OR EXISTS (SELECT 1 FROM core.refresh_families \
                            WHERE id = $2 AND retried_at >= to_timestamp($3::bigint + 1))",
        )
        .bind(claims.jti)
        .bind(claims.sid)
        // When the refresh behind the token was answered: an exchanged token has a
        // later `iat` but its subject's `exp`.
        .bind(claims.exp - TOKEN_LIFETIME.whole_seconds())
        .fetch_one(tx.conn())
        .await?;
        let standing = if revoked {
            None
        } else {
            let auth_time = claims
                .auth_time
                .and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok());
            standing_since(&mut tx, account, household, auth_time).await?
        };
        tx.commit().await?;
        Ok(standing.map(|standing| Checked {
            claims,
            account,
            household,
            standing,
        }))
    }

    /// The principal `token` authenticates for `resource`, or `None`.
    ///
    /// A personal access token (`stube_pat_`) is a `/api` credential only; every other
    /// value is verified as an access token.
    ///
    /// # Errors
    ///
    /// [`KeyError`] when the keys or the database cannot be read.
    async fn principal(
        &self,
        token: &str,
        resource: Resource,
    ) -> Result<Option<Principal>, KeyError> {
        if let Some(pat) = OpaqueToken::parse(OpaqueKind::PersonalAccess, token) {
            if resource != Resource::Api {
                return Ok(None);
            }
            let tokens = PersonalAccessTokens::new(self.0.db.clone(), self.0.clock.clone());
            return Ok(tokens.resolve(&pat).await?.map(personal_principal));
        }
        let Some(claims) = self.decode(token, &[resource]).await? else {
            return Ok(None);
        };
        if claims.kind == TokenKind::Link {
            return self.link_principal(&claims, resource).await;
        }
        Ok(self
            .check_claims(claims)
            .await?
            .and_then(|checked| principal(checked).ok()))
    }

    /// The principal of a live link token: its `sub` names the link, and the
    /// lookup decides whether it is still valid (D13).
    async fn link_principal(
        &self,
        claims: &AccessClaims,
        resource: Resource,
    ) -> Result<Option<Principal>, KeyError> {
        // Link tokens are an `/api` credential only; `/mcp` never accepts them.
        if resource != Resource::Api {
            return Ok(None);
        }
        let Ok(link_id) = claims.sub.parse::<GlobalId>() else {
            return Ok(None);
        };
        if link_id.module() != "core" || link_id.type_name() != "link" {
            return Ok(None);
        }
        let Some(household) = claims.hh.as_deref().and_then(|hh| hh.parse().ok()) else {
            return Ok(None);
        };
        let Some(links) = self.0.links.get() else {
            // No lookup wired: fail closed rather than trust the signature alone.
            return Ok(None);
        };
        let state = match links.lookup(&link_id).await {
            Ok(Some(state)) => state,
            Ok(None) => return Ok(None),
            Err(error) => return Err(KeyError::Crypto(format!("link lookup: {error:?}"))),
        };
        let now = self.0.clock.now();
        if state.revoked
            || state.expires_at.is_some_and(|at| at <= now)
            || state.household_id != household
        {
            return Ok(None);
        }
        let mut tx = self.0.db.instance_tx().await?;
        let revoked: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM core.revoked_jti WHERE jti = $1)")
                .bind(claims.jti)
                .fetch_one(tx.conn())
                .await?;
        tx.commit().await?;
        if revoked {
            return Ok(None);
        }
        Ok(Some(Principal::mint_link(
            link_id,
            household,
            Jti::new(claims.jti.to_string()),
            state.scopes,
        )))
    }

    /// The claims of `token` if it is an access token for one of
    /// `resources` that this provider signed and that has not expired; it
    /// may still be revoked or its account no longer allowed to use it.
    ///
    /// # Errors
    ///
    /// [`KeyError`] when the keys cannot be read.
    pub(crate) async fn decode(
        &self,
        token: &str,
        resources: &[Resource],
    ) -> Result<Option<AccessClaims>, KeyError> {
        let claims = self.signed(token, resources).await?;
        Ok(claims.filter(|claims| !self.expired(claims)))
    }

    fn expired(&self, claims: &AccessClaims) -> bool {
        claims.exp + SKEW <= self.0.clock.now().unix_timestamp()
    }

    /// [`TokenVerifiers::decode`] for a token that may have expired.
    async fn signed(
        &self,
        token: &str,
        resources: &[Resource],
    ) -> Result<Option<AccessClaims>, KeyError> {
        let keys = self.access_keys().await?;
        let Ok(verified) = verify_signature(token, &keys) else {
            return Ok(None);
        };
        let Ok(claims) = serde_json::from_value::<AccessClaims>(verified.claims) else {
            return Ok(None);
        };
        let now = self.0.clock.now().unix_timestamp();
        let instance_admin = claims.scope.split(' ').any(|s| s == INSTANCE_ADMIN_SCOPE);
        let valid = verified.typ == ACCESS_TYP
            && claims.iss == self.0.issuer
            && resources.iter().any(|r| claims.aud == self.audience(*r))
            && claims.iat - SKEW <= now
            // `instance:admin` tokens never name a household.
            && !(claims.hh.is_some() && instance_admin);
        Ok(valid.then_some(claims))
    }

    /// Denies the access token `claims` until no verifier would accept it
    /// any more, with room for verifiers whose clocks lag the sweeper's.
    ///
    /// # Errors
    ///
    /// [`DbError`] when the database cannot be written.
    pub(crate) async fn revoke_jti(&self, claims: &AccessClaims) -> Result<(), DbError> {
        let expires_at = OffsetDateTime::from_unix_timestamp(claims.exp + 2 * SKEW)
            .unwrap_or(time::PrimitiveDateTime::MAX.assume_utc());
        let mut tx = self.0.db.instance_tx().await?;
        sqlx::query(
            "INSERT INTO core.revoked_jti (jti, expires_at) VALUES ($1, $2) \
             ON CONFLICT (jti) DO NOTHING",
        )
        .bind(claims.jti)
        .bind(expires_at)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Deletes the revoked `jti`s and `sid`s no access token can name any
    /// more; returns how many.
    ///
    /// # Errors
    ///
    /// [`DbError`] when the database cannot be written.
    pub async fn sweep(&self) -> Result<u64, DbError> {
        let now = self.0.clock.now();
        let mut tx = self.0.db.instance_tx().await?;
        let mut deleted = 0;
        // A revoked `sid` stays listed a full token lifetime past its
        // `expires_at`: some writers set that to the moment of revocation,
        // and an access token issued just before it lives on until
        // `exp + SKEW`, with room for verifiers whose clocks lag.
        for (sql, before) in [
            ("DELETE FROM core.revoked_jti WHERE expires_at <= $1", now),
            (
                "DELETE FROM core.revoked_sids WHERE expires_at <= $1",
                now - TOKEN_LIFETIME - time::Duration::seconds(2 * SKEW),
            ),
        ] {
            deleted += sqlx::query(sql)
                .bind(before)
                .execute(tx.conn())
                .await?
                .rows_affected();
        }
        tx.commit().await?;
        Ok(deleted)
    }

    /// The published `EdDSA` keys (access tokens use no other algorithm, so
    /// no RSA work is spent on forged ones), read at most every
    /// [`KEYS_CACHED`].
    ///
    /// One request reads them at a time. Others get the old keys until
    /// [`KEYS_USABLE`] while it does, and for as long when it fails; without
    /// usable keys they wait for it.
    async fn access_keys(&self) -> Result<Arc<[Value]>, KeyError> {
        if let Some(keys) = self.cached_keys(KEYS_CACHED) {
            return Ok(keys);
        }
        let mut failed_at = match self.0.keys_refresh.try_lock() {
            Ok(refresh) => refresh,
            Err(_) => match self.cached_keys(KEYS_USABLE) {
                Some(keys) => return Ok(keys),
                None => self.0.keys_refresh.lock().await,
            },
        };
        // The request before this one may have read them meanwhile.
        if let Some(keys) = self.cached_keys(KEYS_CACHED) {
            return Ok(keys);
        }
        let result = if failed_at.is_some_and(|at| at.elapsed() < KEYS_RETRY) {
            Err(KeyError::Crypto(
                "reading them failed a moment ago".to_owned(),
            ))
        } else {
            let read = if self.cached_keys(KEYS_USABLE).is_some() {
                // This request has something to fall back to.
                tokio::time::timeout(KEYS_RETRY, self.read_keys())
                    .await
                    .unwrap_or_else(|_| Err(KeyError::Crypto("reading them took long".to_owned())))
            } else {
                self.read_keys().await
            };
            *failed_at = read.is_err().then(std::time::Instant::now);
            read
        };
        match (result, self.cached_keys(KEYS_USABLE)) {
            (Err(error), Some(keys)) => {
                tracing::warn!(%error, "signing keys could not be read; using the cached ones");
                Ok(keys)
            }
            (result, _) => result,
        }
    }

    /// The cached keys if they were read less than `age` ago.
    fn cached_keys(&self, age: time::Duration) -> Option<Arc<[Value]>> {
        let now = self.0.clock.now();
        let cached = self.cache().clone();
        cached
            .filter(|(read_at, _)| (*read_at..*read_at + age).contains(&now))
            .map(|(_, keys)| keys)
    }

    async fn read_keys(&self) -> Result<Arc<[Value]>, KeyError> {
        let now = self.0.clock.now();
        let mut tx = self.0.db.instance_tx().await?;
        let mut keys = self.0.keys.published(&mut tx).await?;
        tx.commit().await?;
        keys.retain(|k| k["alg"] == KeyAlg::EdDSA.as_str());
        let keys: Arc<[Value]> = keys.into();
        *self.cache() = Some((now, keys.clone()));
        Ok(keys)
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, Option<(OffsetDateTime, Arc<[Value]>)>> {
        // The cache holds no invariant a panic could break.
        self.0
            .keys_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl LinkTokenIssuer for TokenVerifiers {
    fn issue<'a>(
        &'a self,
        household: HouseholdId,
        link_id: &'a GlobalId,
        scopes: &'a Scopes,
    ) -> BoxFuture<'a, Result<IssuedToken, Problem>> {
        Box::pin(async move {
            let now = self.0.clock.now();
            let key = self
                .0
                .keys
                .active(KeyAlg::EdDSA)
                .await
                .map_err(|error| Problem::internal(&error))?;
            let claims = AccessClaims {
                iss: self.0.issuer.clone(),
                sub: link_id.to_string(),
                aud: self.0.api.clone(),
                exp: (now + TOKEN_LIFETIME).unix_timestamp(),
                iat: now.unix_timestamp(),
                jti: uuid::Uuid::now_v7(),
                client_id: "share-link".to_owned(),
                scope: scopes.iter().collect::<Vec<_>>().join(" "),
                hh: Some(household.to_string()),
                kind: TokenKind::Link,
                sid: uuid::Uuid::now_v7(),
                auth_time: None,
            };
            let token =
                sign(&key, ACCESS_TYP, &claims).map_err(|error| Problem::internal(&error))?;
            Ok(IssuedToken::new(token, now + TOKEN_LIFETIME))
        })
    }
}

/// [`TokenVerifiers`] for one resource.
struct ResourceVerifier {
    tokens: TokenVerifiers,
    resource: Resource,
}

impl TokenVerifier for ResourceVerifier {
    fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async move {
            match self.tokens.principal(bearer, self.resource).await {
                Ok(Some(principal)) => Ok(principal),
                Ok(None) => Err(unauthenticated()),
                Err(error) => {
                    tracing::error!(%error, "could not verify a bearer token");
                    Err(Problem::core(CoreProblem::Internal))
                }
            }
        })
    }

    fn check_signature<'a>(
        &'a self,
        bearer: &'a str,
    ) -> BoxFuture<'a, Result<SignatureCheck, Problem>> {
        Box::pin(async move {
            if OpaqueToken::parse(OpaqueKind::PersonalAccess, bearer).is_some() {
                // `/mcp` refuses personal access tokens by their prefix.
                return Ok(match self.resource {
                    Resource::Api => SignatureCheck::Unsigned,
                    Resource::Mcp => SignatureCheck::Forged,
                });
            }
            match self.tokens.signed(bearer, &[self.resource]).await {
                Ok(None) => Ok(SignatureCheck::Forged),
                Ok(Some(claims)) if self.tokens.expired(&claims) => Ok(SignatureCheck::Expired),
                Ok(Some(_)) => Ok(SignatureCheck::Signed),
                Err(error) => {
                    tracing::error!(%error, "could not check a bearer token's signature");
                    Err(Problem::core(CoreProblem::Internal))
                }
            }
        })
    }
}

/// The principal of a personal access token: kind `user`, its own household, the
/// scopes its role still allows, and `client_id` `pat:<id>`.
fn personal_principal(resolved: ResolvedPersonalToken) -> Principal {
    let scopes = for_role(resolved.scopes, resolved.role);
    let mut principal = Principal::mint(
        PrincipalKind::User,
        Jti::new(resolved.id.to_string()),
        scopes.into_iter().collect(),
    )
    .with_account_id(resolved.account_id)
    .with_client_id(ClientId::new(format!("pat:{}", resolved.id)))
    .with_household_id(resolved.household_id);
    if let Some(role) = resolved.role {
        principal = principal.with_membership_role(role);
    }
    principal
}

fn unauthenticated() -> Problem {
    Problem::core(CoreProblem::Unauthenticated)
}

/// The principal of a checked token.
fn principal(checked: Checked) -> Result<Principal, Problem> {
    // `core:admin` follows the live role, as at issuance.
    let scopes = checked.scopes();
    let claims = checked.claims;
    let kind = match claims.kind {
        TokenKind::User => PrincipalKind::User,
        TokenKind::Agent => PrincipalKind::Agent,
        TokenKind::Service => PrincipalKind::Service,
        TokenKind::Link => return Err(unauthenticated()),
    };
    let session = SessionId::from_uuid(claims.sid).map_err(|_| unauthenticated())?;
    let mut principal = Principal::mint(
        kind,
        Jti::new(claims.jti.to_string()),
        scopes.into_iter().collect(),
    )
    .with_account_id(checked.account)
    .with_client_id(ClientId::new(claims.client_id))
    .with_session_id(session);
    if let Some(household) = checked.household {
        principal = principal.with_household_id(household);
    }
    if let Some(role) = checked.standing.role {
        principal = principal.with_membership_role(role);
    }
    if let Some(at) = claims
        .auth_time
        .and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok())
    {
        principal = principal.with_auth_time(at);
    }
    Ok(principal)
}
