//! The upstream sign-in (the `federation` spec, "Upstream login flow"): an
//! authorization code flow with PKCE, `state` and `nonce`. The flow is kept
//! in the database and bound to the browser that started it by a cookie, so
//! a callback URL opened anywhere else finds nothing.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use stube_db::{Db, DbError};
use stube_sdk::sealer::Sealer;
use stube_sdk::{AccountId, SessionId};
use time::{Duration, OffsetDateTime};
use url::{Url, form_urlencoded};
use zeroize::Zeroizing;

use super::id_token::{self, Expected, InvalidIdToken, SKEW};
use super::providers::{Provider, ProviderError, Providers};
use super::{DiscoveryError, Metadata, Upstream, discover};
use crate::clock::Clock;
use crate::crypto::{OpaqueKind, OpaqueToken, RandomError};
use crate::egress::EgressError;

/// How long a person may take at the provider.
pub const FLOW_LIFETIME: Duration = Duration::minutes(10);

/// An upstream sign-in failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FlowError {
    /// No enabled provider has the slug.
    #[error("no such provider")]
    UnknownProvider,
    /// The callback belongs to no live sign-in of this browser.
    #[error("the callback matches no sign-in this browser started")]
    UnknownFlow,
    /// The provider refused, or answered something that does not verify.
    #[error("the provider's answer was refused: {0}")]
    Refused(String),
    /// The provider was asked to authenticate the person again and did not
    /// say that it had.
    #[error("the provider did not confirm a new sign-in")]
    NotFresh,
    /// The provider cannot be reached.
    #[error("the provider cannot be reached: {0}")]
    Unreachable(String),
    /// Reading the provider's configuration failed.
    #[error(transparent)]
    Provider(ProviderError),
    /// The operating system's random number generator failed.
    #[error(transparent)]
    Random(#[from] RandomError),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for FlowError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

impl From<ProviderError> for FlowError {
    fn from(error: ProviderError) -> Self {
        match error {
            ProviderError::NotFound => Self::UnknownProvider,
            error => Self::Provider(error),
        }
    }
}

impl From<DiscoveryError> for FlowError {
    fn from(error: DiscoveryError) -> Self {
        Self::Unreachable(error.to_string())
    }
}

impl From<EgressError> for FlowError {
    fn from(error: EgressError) -> Self {
        match error {
            EgressError::Status(400..=499) => Self::Refused(error.to_string()),
            error => Self::Unreachable(error.to_string()),
        }
    }
}

impl From<InvalidIdToken> for FlowError {
    fn from(error: InvalidIdToken) -> Self {
        Self::Refused(error.to_string())
    }
}

/// A callback that signs nobody in.
#[derive(Debug, thiserror::Error)]
#[error("{error}")]
#[non_exhaustive]
pub struct Refusal {
    /// Why.
    pub error: FlowError,
    /// Where the sign-in was going, as far as known, so another way to sign
    /// in still gets there.
    pub next: String,
}

impl<E: Into<FlowError>> From<E> for Refusal {
    fn from(error: E) -> Self {
        Self {
            error: error.into(),
            next: String::new(),
        }
    }
}

/// What an upstream sign-in is for.
#[derive(Debug, Clone, Default)]
pub struct Purpose {
    /// The session linking an identity; `None` to sign in.
    pub link: Option<SessionId>,
    /// Where to go afterwards; empty for the default.
    pub next: String,
    /// Whether the provider must authenticate the person again even when it
    /// still knows them.
    pub fresh: bool,
}

/// The name a browser may keep the sign-in with `state` under: of no use to
/// find the sign-in or to answer it. `None` when `state` is malformed.
#[must_use]
pub fn flow_id(state: &str) -> Option<String> {
    OpaqueToken::parse(OpaqueKind::Bare, state).map(|state| id_of(&state))
}

fn id_of(state: &OpaqueToken) -> String {
    let mut id = [0; 8];
    id.copy_from_slice(&state.hash().as_bytes()[..8]);
    format!("{:016x}", u64::from_be_bytes(id))
}

/// A started sign-in.
#[derive(Debug)]
pub struct Started {
    /// Its [`flow_id`].
    pub id: String,
    /// Where to send the browser.
    pub location: Url,
    /// The value of the cookie binding the flow to the browser.
    pub browser: OpaqueToken,
}

/// The query of a callback.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Callback {
    /// The flow's `state`.
    #[serde(default)]
    pub state: String,
    /// The authorization code.
    pub code: Option<String>,
    /// The provider's error code.
    pub error: Option<String>,
    /// The issuer answering (RFC 9207).
    pub iss: Option<String>,
}

/// An identity the provider vouched for.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Identity {
    /// The provider.
    pub provider: Provider,
    /// The person there.
    pub sub: String,
    /// Their address there, for display.
    pub email: Option<String>,
    /// What to call them on a page.
    pub label: String,
    /// When they last proved who they are, as far as known.
    pub auth_time: OffsetDateTime,
    /// What the sign-in was for.
    pub purpose: Purpose,
}

/// A started sign-in, read back.
#[derive(sqlx::FromRow)]
struct FlowRow {
    session_id: Option<SessionId>,
    nonce: String,
    code_verifier: String,
    next: String,
    fresh: bool,
    created_at: OffsetDateTime,
}

/// Upstream sign-in and the identities linked to accounts.
#[derive(Clone)]
pub struct Federation {
    pub(super) db: Db,
    pub(super) clock: Arc<dyn Clock>,
    providers: Providers,
    upstream: Arc<dyn Upstream>,
    public_url: Url,
}

impl std::fmt::Debug for Federation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Federation").finish_non_exhaustive()
    }
}

impl Federation {
    /// Sign-in at `public_url` through providers reached over `upstream`.
    #[must_use]
    pub fn new(
        db: Db,
        sealer: Arc<dyn Sealer>,
        upstream: Arc<dyn Upstream>,
        public_url: Url,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            providers: Providers::new(db.clone(), sealer, upstream.clone()),
            db,
            clock,
            upstream,
            public_url,
        }
    }

    /// The configured providers.
    #[must_use]
    pub const fn providers(&self) -> &Providers {
        &self.providers
    }

    /// The providers people can sign in through, by name.
    ///
    /// # Errors
    ///
    /// [`FlowError::Provider`].
    pub async fn enabled(&self) -> Result<Vec<Provider>, FlowError> {
        let mut providers = self.providers.list().await?;
        providers.retain(|provider| provider.enabled);
        Ok(providers)
    }

    /// The redirect URI registered at the provider `slug`.
    fn redirect_uri(&self, slug: &str) -> String {
        format!(
            "{}/login/federated/{slug}/callback",
            self.public_url.origin().ascii_serialization()
        )
    }

    /// The provider `slug`, if people can sign in through it.
    ///
    /// # Errors
    ///
    /// [`FlowError::UnknownProvider`] for an unknown or disabled one.
    pub async fn provider(&self, slug: &str) -> Result<Provider, FlowError> {
        let (provider, _) = self.providers.for_sign_in(slug).await?;
        Ok(provider)
    }

    /// Starts a sign-in at `provider`.
    ///
    /// # Errors
    ///
    /// [`FlowError::Unreachable`].
    pub async fn start(&self, provider: &Provider, purpose: Purpose) -> Result<Started, FlowError> {
        let metadata = discover(self.upstream.as_ref(), &provider.issuer).await?;
        let state = OpaqueToken::generate(OpaqueKind::Bare)?;
        let browser = OpaqueToken::generate(OpaqueKind::Bare)?;
        let nonce = OpaqueToken::generate(OpaqueKind::Bare)?;
        let verifier = OpaqueToken::generate(OpaqueKind::Bare)?;
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        // Sign-ins that never came back expire here.
        sqlx::query("DELETE FROM core.federated_flows WHERE created_at <= $1")
            .bind(now - FLOW_LIFETIME)
            .execute(tx.conn())
            .await?;
        sqlx::query(
            "INSERT INTO core.federated_flows (state_hash, browser_hash, provider_id, session_id, \
               nonce, code_verifier, next, fresh, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(state.hash().as_bytes().as_slice())
        .bind(browser.hash().as_bytes().as_slice())
        .bind(provider.id)
        .bind(purpose.link)
        .bind(nonce.expose())
        .bind(verifier.expose())
        .bind(&purpose.next)
        .bind(purpose.fresh)
        .bind(now)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;

        let mut location = metadata.authorization_endpoint;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.expose().as_bytes()));
        location
            .query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &provider.client_id)
            .append_pair("redirect_uri", &self.redirect_uri(&provider.slug))
            .append_pair("scope", &provider.scopes.join(" "))
            .append_pair("state", state.expose())
            .append_pair("nonce", nonce.expose())
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        if purpose.fresh {
            location.query_pairs_mut().append_pair("max_age", "0");
        }
        Ok(Started {
            id: id_of(&state),
            location,
            browser,
        })
    }

    /// Finishes the sign-in `callback` answers, for the browser holding the
    /// cookie `browser`. The flow is spent whatever the outcome.
    ///
    /// # Errors
    ///
    /// [`Refusal`].
    pub async fn finish(
        &self,
        slug: &str,
        browser: Option<&str>,
        callback: &Callback,
    ) -> Result<Identity, Refusal> {
        let parse = |value: &str| OpaqueToken::parse(OpaqueKind::Bare, value);
        let (Some(state), Some(browser)) = (parse(&callback.state), browser.and_then(parse)) else {
            return Err(FlowError::UnknownFlow.into());
        };
        let (provider, secret) = self.providers.for_sign_in(slug).await?;
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        let row: Option<FlowRow> = sqlx::query_as(
            "DELETE FROM core.federated_flows \
             WHERE state_hash = $1 AND browser_hash = $2 AND provider_id = $3 AND created_at > $4 \
             RETURNING session_id, nonce, code_verifier, next, fresh, created_at",
        )
        .bind(state.hash().as_bytes().as_slice())
        .bind(browser.hash().as_bytes().as_slice())
        .bind(provider.id)
        .bind(now - FLOW_LIFETIME)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        let flow = row.ok_or(FlowError::UnknownFlow)?;
        let secret = secret.as_ref().map(|secret| secret.as_str());
        self.verify(provider, secret, callback, &flow, now)
            .await
            .map_err(|error| Refusal {
                error,
                next: flow.next,
            })
    }

    /// Redeems and checks what `provider` answered to `flow`.
    async fn verify(
        &self,
        provider: Provider,
        secret: Option<&str>,
        callback: &Callback,
        flow: &FlowRow,
        now: OffsetDateTime,
    ) -> Result<Identity, FlowError> {
        if callback
            .iss
            .as_ref()
            .is_some_and(|iss| *iss != provider.issuer)
        {
            return Err(FlowError::Refused("another issuer answered".into()));
        }
        if let Some(error) = &callback.error {
            // Anybody can send this, and it ends up in the log.
            let error = error.chars().filter(|c| !c.is_control()).take(100);
            return Err(FlowError::Refused(error.collect()));
        }
        let code = callback
            .code
            .as_deref()
            .ok_or_else(|| FlowError::Refused("no code".into()))?;
        let metadata = discover(self.upstream.as_ref(), &provider.issuer).await?;
        let token = self
            .redeem(&provider, secret, &metadata, code, &flow.code_verifier)
            .await?;
        let jwks = self.upstream.get(&metadata.jwks_uri).await?;
        let jwks: Jwks = serde_json::from_slice(&jwks.body)
            .map_err(|_| FlowError::Refused("the provider's keys are malformed".into()))?;
        let claims = id_token::verify(
            &token,
            &jwks.keys,
            &Expected {
                issuer: &provider.issuer,
                client_id: &provider.client_id,
                nonce: &flow.nonce,
                now,
            },
        )?;
        let auth_time = signed_in_at(claims.auth_time, flow.fresh, flow.created_at, now)?;
        let short = |value: String| value.chars().take(255).collect::<String>();
        let email = claims.email.map(short);
        let label = claims
            .preferred_username
            .map(short)
            .or_else(|| email.clone())
            .unwrap_or_else(|| claims.sub.clone());
        Ok(Identity {
            provider,
            sub: claims.sub,
            email,
            label,
            auth_time,
            purpose: Purpose {
                link: flow.session_id,
                next: flow.next.clone(),
                fresh: flow.fresh,
            },
        })
    }

    /// Redeems `code` for an ID token (RFC 6749 §4.1.3).
    async fn redeem(
        &self,
        provider: &Provider,
        secret: Option<&str>,
        metadata: &Metadata,
        code: &str,
        verifier: &str,
    ) -> Result<String, FlowError> {
        let redirect_uri = self.redirect_uri(&provider.slug);
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri.as_str()),
            ("code_verifier", verifier),
        ];
        let basic = match secret {
            Some(secret) if metadata.takes_basic() => {
                // RFC 6749 §2.3.1: both parts are form-encoded first.
                let encode = |value: &str| {
                    form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>()
                };
                let pair = Zeroizing::new(format!(
                    "{}:{}",
                    encode(&provider.client_id),
                    encode(secret)
                ));
                Some(Zeroizing::new(format!("Basic {}", STANDARD.encode(&*pair))))
            }
            secret => {
                form.push(("client_id", &provider.client_id));
                form.extend(secret.map(|secret| ("client_secret", secret)));
                None
            }
        };
        let form = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        let answer = self
            .upstream
            .post_form(
                &metadata.token_endpoint,
                form,
                basic.as_ref().map(|value| value.as_str()),
            )
            .await?;
        let answer: TokenAnswer = serde_json::from_slice(&answer.body)
            .map_err(|_| FlowError::Refused("the token answer has no ID token".into()))?;
        Ok(answer.id_token)
    }

    /// The active account linked to `sub` at `iss`; an identity is never
    /// matched by its email address.
    ///
    /// # Errors
    ///
    /// [`FlowError::Db`].
    pub async fn account(&self, iss: &str, sub: &str) -> Result<Option<AccountId>, FlowError> {
        let mut tx = self.db.instance_tx().await?;
        let account = sqlx::query_scalar(
            "SELECT a.id FROM core.federated_identities f \
             JOIN core.accounts a ON a.id = f.account_id \
             WHERE f.iss = $1 AND f.sub = $2 AND a.status = 'active' AND a.kind = 'person'",
        )
        .bind(iss)
        .bind(sub)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(account)
    }
}

#[derive(Deserialize)]
struct Jwks {
    keys: Vec<Value>,
}

#[derive(Deserialize)]
struct TokenAnswer {
    id_token: String,
}

/// When the person proved who they are. A provider that still knew them
/// answers without asking, so its `auth_time` counts, not the time of the
/// answer; without one it is the Unix epoch, too old for any `max_age`. A
/// `fresh` sign-in must come with an `auth_time` since `started`.
fn signed_in_at(
    auth_time: Option<i64>,
    fresh: bool,
    started: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<OffsetDateTime, FlowError> {
    let claimed = auth_time.and_then(|at| OffsetDateTime::from_unix_timestamp(at).ok());
    if fresh {
        return match claimed {
            Some(at) if at >= started - SKEW => Ok(now),
            _ => Err(FlowError::NotFresh),
        };
    }
    Ok(claimed.unwrap_or(OffsetDateTime::UNIX_EPOCH).min(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_reported_authentication_counts_as_recent() {
        let started = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let now = started + Duration::seconds(20);
        let hour_ago = (started - Duration::hours(1)).unix_timestamp();
        let just_now = (started + Duration::seconds(10)).unix_timestamp();
        let at = |claim, fresh| signed_in_at(claim, fresh, started, now);

        assert_eq!(
            at(Some(hour_ago), false).unwrap().unix_timestamp(),
            hour_ago
        );
        assert_eq!(at(None, false).unwrap(), OffsetDateTime::UNIX_EPOCH);
        assert_eq!(at(Some(i64::from(u32::MAX)), false).unwrap(), now);
        assert_eq!(at(Some(just_now), true).unwrap(), now);
        assert!(matches!(at(Some(hour_ago), true), Err(FlowError::NotFresh)));
        assert!(matches!(at(None, true), Err(FlowError::NotFresh)));
    }
}
