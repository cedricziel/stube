//! Bearer token verification (design.md §4): identity's
//! [`TokenVerifier`] for each resource it issues tokens for.
//!
//! An access token is accepted when its signature verifies against a
//! published `EdDSA` key, its `typ` is `at+jwt`, its issuer and audience
//! match and it is within its lifetime (±30 s). One instance transaction
//! then reads whether its `jti` or `sid` was revoked and how the account
//! stands now: active, and a member of the token's live, unsuspended
//! household (or, without a household, still an instance admin). The
//! membership role comes from that read, never from the token.
//!
//! The published keys are cached for [`KEYS_CACHED`], so a token whose
//! signature does not verify costs no database work. Keys are published a
//! day before they sign anything, so the cache never misses a new key.
//! Revoked `sid`s are read with the rest rather than from an in-process
//! cache, so a revocation by any instance takes effect on the next request.

use std::sync::Arc;

use serde_json::Value;
use stube_db::Db;
use stube_sdk::principal::{ClientId, INSTANCE_ADMIN_SCOPE, Jti, PrincipalKind};
use stube_sdk::{
    AccountId, BoxFuture, CoreProblem, HouseholdId, Principal, Problem, SessionId, TokenVerifier,
};
use time::OffsetDateTime;
use url::Url;

use super::jwt::{ACCESS_TYP, AccessClaims, TokenKind, verify_signature};
use super::keys::{KeyAlg, KeyError, SigningKeys};
use crate::clock::Clock;
use crate::oauth::metadata::issuer;
use crate::oauth::token::{Standing, standing};

/// Clock skew accepted on `exp` and `iat`, in seconds.
pub(crate) const SKEW: i64 = 30;
/// How long the published `EdDSA` keys are cached.
const KEYS_CACHED: time::Duration = time::Duration::seconds(60);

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
        }))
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
            && claims.exp + SKEW > now
            && claims.iat - SKEW <= now
            // Link tokens need the link's live state, which this verifier
            // does not read yet; until then none is accepted.
            && claims.kind != TokenKind::Link
            // `instance:admin` tokens never name a household.
            && !(claims.hh.is_some() && instance_admin);
        if !valid {
            return Ok(None);
        }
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
                 OR EXISTS (SELECT 1 FROM core.revoked_sids WHERE sid = $2)",
        )
        .bind(claims.jti)
        .bind(claims.sid)
        .fetch_one(tx.conn())
        .await?;
        let standing = if revoked {
            None
        } else {
            standing(&mut tx, account, household).await?
        };
        tx.commit().await?;
        Ok(standing.map(|standing| Checked {
            claims,
            account,
            household,
            standing,
        }))
    }

    /// The published `EdDSA` keys (access tokens use no other algorithm, so
    /// no RSA work is spent on forged ones), read at most every
    /// [`KEYS_CACHED`].
    async fn access_keys(&self) -> Result<Arc<[Value]>, KeyError> {
        let now = self.0.clock.now();
        let cached = self.cache().clone();
        if let Some((read_at, keys)) = cached
            && (read_at..read_at + KEYS_CACHED).contains(&now)
        {
            return Ok(keys);
        }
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

/// [`TokenVerifiers`] for one resource.
struct ResourceVerifier {
    tokens: TokenVerifiers,
    resource: Resource,
}

impl TokenVerifier for ResourceVerifier {
    fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async move {
            match self.tokens.check(bearer, &[self.resource]).await {
                Ok(Some(checked)) => principal(checked),
                Ok(None) => Err(unauthenticated()),
                Err(error) => {
                    tracing::error!(%error, "could not verify a bearer token");
                    Err(Problem::core(CoreProblem::Internal))
                }
            }
        })
    }
}

fn unauthenticated() -> Problem {
    Problem::core(CoreProblem::Unauthenticated)
}

/// The principal of a checked token.
fn principal(checked: Checked) -> Result<Principal, Problem> {
    let claims = checked.claims;
    let kind = match claims.kind {
        TokenKind::User => PrincipalKind::User,
        TokenKind::Agent => PrincipalKind::Agent,
        TokenKind::Service => PrincipalKind::Service,
        TokenKind::Link => return Err(unauthenticated()),
    };
    let session = SessionId::from_uuid(claims.sid).map_err(|_| unauthenticated())?;
    // `core:admin` follows the live role, as at issuance.
    let scopes = checked
        .standing
        .allowed(claims.scope.split(' ').map(str::to_owned).collect())
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    let mut principal = Principal::mint(kind, Jti::new(claims.jti.to_string()), scopes)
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
