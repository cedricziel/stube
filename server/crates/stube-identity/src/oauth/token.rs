//! The token endpoint (`POST /oauth/token`, the `oidc-provider` spec) with
//! the `authorization_code` and `refresh_token` grants, client
//! authentication, `/oauth/userinfo`, the device grant (`device`), and
//! revocation and introspection (`revocation`).
//!
//! Every grant runs in one instance transaction that consumes what it is
//! given (the code, or the presented refresh token) before anything is
//! issued, so a replayed code or a reused refresh token (other than a retry
//! after a lost reply, `rotation`) is noticed even under concurrency and
//! revokes the whole refresh family, whose ID is the `sid` of every access
//! token it issued. Tokens are signed before the transaction commits, with
//! keys loaded before it starts, so a signing failure consumes nothing.
//!
//! Errors use the RFC 6749 §5.2 JSON form; only rate limiting answers with
//! 429 `urn:stube:problem:rate-limited`.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use stube_db::{Db, DbError, InstanceTx};
use stube_sdk::principal::Role;
use stube_sdk::{AccountId, HouseholdId};
use subtle::ConstantTimeEq;
use time::{Duration, OffsetDateTime};
use url::Url;
use uuid::Uuid;

use crate::authn::throttle::{Bucket, RateLimited, Throttle, ThrottleError};
use crate::clock::Clock;
use crate::crypto::{OpaqueKind, OpaqueToken};
use crate::oauth::authorize::parse_role;
use crate::oauth::clients::{
    AUTH_NONE, Client, ClientError, ClientKind, Clients, GRANT_AUTHORIZATION_CODE,
    GRANT_DEVICE_CODE, GRANT_REFRESH_TOKEN, GRANT_TOKEN_EXCHANGE,
};
use crate::oauth::consent::ConsentExtensions;
use crate::oauth::metadata::issuer;
use crate::oauth::no_store;
use crate::oauth::scopes;
use crate::tokens::jwt::{
    ACCESS_TYP, AMR_DEVICE, AccessGrant, ID_TYP, TOKEN_LIFETIME, TokenKind, sign,
};
use crate::tokens::keys::{KeyAlg, KeyError, SigningKeys};
use crate::tokens::verify::{Checked, Resource, SKEW, TokenVerifiers};

pub(crate) mod by_hub;
pub mod device;
mod exchange;
mod handoff;
mod revocation;
mod rotation;

use exchange::{Exchange, Subject};

/// A refresh token unused this long expires.
pub const REFRESH_IDLE: Duration = Duration::days(30);
/// A refresh family ends this long after the authorization that began it.
pub const REFRESH_ABSOLUTE: Duration = Duration::days(90);
/// A revoked `sid` is kept until every access token it could name has
/// expired, with room for the verifiers' clock skew.
pub(crate) const REVOKED_SID_KEEP: Duration =
    Duration::seconds(TOKEN_LIFETIME.whole_seconds() + 2 * SKEW);
/// The largest token request body.
const MAX_BODY: usize = 16 * 1024;

/// The token and `UserInfo` endpoints.
#[derive(Clone)]
pub struct TokenEndpoint(Arc<Inner>);

struct Inner {
    db: Db,
    clients: Clients,
    keys: SigningKeys,
    throttle: Throttle,
    clock: Arc<dyn Clock>,
    issuer: String,
    verifiers: TokenVerifiers,
    /// Asked before an exchange issues an `/mcp` token.
    consent: ConsentExtensions,
}

impl std::fmt::Debug for TokenEndpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenEndpoint")
            .field("issuer", &self.0.issuer)
            .finish_non_exhaustive()
    }
}

/// Why a request failed.
#[derive(Debug)]
pub(crate) enum Failure {
    /// An RFC 6749 §5.2 error.
    OAuth {
        status: StatusCode,
        error: &'static str,
        description: &'static str,
    },
    /// HTTP Basic client authentication failed: `invalid_client` with a
    /// Basic challenge (RFC 6749 §5.2).
    BasicChallenge(&'static str),
    /// The client's authentication bucket is full.
    Limited(RateLimited),
    /// Something on the server failed; logged where it happened.
    Internal,
}

fn oauth(error: &'static str, description: &'static str) -> Failure {
    Failure::OAuth {
        status: if error == "invalid_client" {
            StatusCode::UNAUTHORIZED
        } else {
            StatusCode::BAD_REQUEST
        },
        error,
        description,
    }
}

fn invalid_request(description: &'static str) -> Failure {
    oauth("invalid_request", description)
}

fn invalid_grant(description: &'static str) -> Failure {
    oauth("invalid_grant", description)
}

fn invalid_client(description: &'static str) -> Failure {
    oauth("invalid_client", description)
}

fn internal(error: &dyn std::fmt::Display) -> Failure {
    tracing::error!(%error, "token endpoint failed");
    Failure::Internal
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        internal(&error)
    }
}

impl From<DbError> for Failure {
    fn from(error: DbError) -> Self {
        internal(&error)
    }
}

impl From<KeyError> for Failure {
    fn from(error: KeyError) -> Self {
        internal(&error)
    }
}

impl From<ClientError> for Failure {
    fn from(error: ClientError) -> Self {
        internal(&error)
    }
}

impl From<ThrottleError> for Failure {
    fn from(error: ThrottleError) -> Self {
        match error {
            ThrottleError::Limited(limited) => Self::Limited(limited),
            other => internal(&other),
        }
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        match self {
            Self::OAuth {
                status,
                error,
                description,
            } => no_store(
                status,
                &json!({ "error": error, "error_description": description }),
            ),
            Self::BasicChallenge(description) => {
                let mut response = no_store(
                    StatusCode::UNAUTHORIZED,
                    &json!({ "error": "invalid_client", "error_description": description }),
                );
                response.headers_mut().insert(
                    header::WWW_AUTHENTICATE,
                    HeaderValue::from_static("Basic realm=\"stube\""),
                );
                response
            }
            Self::Limited(limited) => limited.problem().into_response(),
            Self::Internal => no_store(
                StatusCode::INTERNAL_SERVER_ERROR,
                &json!({ "error": "server_error" }),
            ),
        }
    }
}

/// A form body's parameters.
struct Form(Vec<(String, String)>);

impl Form {
    /// The parameters of a request `body`, which must be form-encoded.
    fn from_request(headers: &HeaderMap, body: &[u8]) -> Result<Self, Failure> {
        let form_encoded = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .is_some_and(|v| {
                v.trim()
                    .eq_ignore_ascii_case("application/x-www-form-urlencoded")
            });
        if !form_encoded {
            return Err(invalid_request(
                "the body must be application/x-www-form-urlencoded",
            ));
        }
        Ok(Self(
            url::form_urlencoded::parse(body)
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect(),
        ))
    }

    /// The value of `name`; a repeated parameter is `invalid_request`
    /// (RFC 6749 §3.2), an empty one absent.
    fn get(&self, name: &str) -> Result<Option<&str>, Failure> {
        let mut values = self.0.iter().filter(|(k, _)| k == name);
        let first = values.next().map(|(_, v)| v.as_str());
        if values.next().is_some() {
            return Err(invalid_request("a parameter is repeated"));
        }
        Ok(first.filter(|v| !v.is_empty()))
    }

    fn require(&self, name: &str, missing: &'static str) -> Result<&str, Failure> {
        self.get(name)?.ok_or_else(|| invalid_request(missing))
    }
}

/// Username, display name, email, whether it is verified, whether the
/// account is an instance admin, its role in the household, and when the
/// household signed it out.
type StandingRow = (
    String,
    String,
    Option<String>,
    bool,
    bool,
    Option<String>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);

/// The account behind a grant, as it stands now.
pub(crate) struct Standing {
    pub(crate) role: Option<Role>,
    username: String,
    display_name: String,
    email: Option<String>,
    email_verified: bool,
    signed_out_at: Option<OffsetDateTime>,
    member_since: Option<OffsetDateTime>,
}

impl Standing {
    /// Whether a credential stored at `created_at`, by the database's clock like the
    /// membership, belongs to the current membership and not to one that ended. Not for
    /// sign-ins: one from before the account joined is good in the new household too.
    pub(crate) fn covers(&self, created_at: OffsetDateTime) -> bool {
        self.member_since.is_none_or(|since| created_at >= since)
    }

    /// Whether the household still accepts a sign-in at `auth_time`; see
    /// [`crate::sign_out::accepts`].
    pub(crate) fn accepts(&self, auth_time: Option<OffsetDateTime>) -> bool {
        crate::sign_out::accepts(self.signed_out_at, auth_time)
    }

    /// `scopes` without `core:admin` unless the live role allows it.
    pub(crate) fn allowed(&self, scopes: Vec<String>) -> Vec<String> {
        scopes::for_role(scopes, self.role)
    }

    /// The account's username, for credentials carrying it.
    pub(crate) fn username(&self) -> &str {
        &self.username
    }
}

/// What a grant issues, decided inside its transaction.
pub(crate) struct Issued {
    pub account: AccountId,
    pub household: Option<HouseholdId>,
    pub resource: String,
    pub scopes: Vec<String>,
    pub family: Uuid,
    pub auth_time: OffsetDateTime,
    pub amr: Vec<String>,
    /// The authorization request's `OpenID` Connect nonce (code grant only).
    pub nonce: Option<String>,
    /// When the grant was decided; the tokens' `iat`.
    pub at: OffsetDateTime,
    /// The access token's answer time ([`AccessClaims::answered_at`]), which
    /// sets its expiry: an exchanged one has its subject's, one from a refresh
    /// retry is later than any before it.
    ///
    /// [`AccessClaims::answered_at`]: crate::tokens::jwt::AccessClaims::answered_at
    pub answered_at: OffsetDateTime,
    pub refresh: Option<OpaqueToken>,
    pub standing: Standing,
}

/// A redeemed grant: what was issued and its signed tokens.
pub(crate) struct Granted {
    pub issued: Issued,
    pub access_token: String,
    /// The access token's lifetime in seconds.
    pub expires_in: i64,
    /// When `openid` was granted over HTTP; the in-process path signs none.
    pub id_token: Option<String>,
}

#[derive(sqlx::FromRow)]
struct CodeRow {
    client_id: String,
    account_id: AccountId,
    household_id: Option<HouseholdId>,
    redirect_uri: String,
    code_challenge: String,
    resource: String,
    scopes: Vec<String>,
    nonce: Option<String>,
    auth_time: OffsetDateTime,
    expires_at: OffsetDateTime,
    used_at: Option<OffsetDateTime>,
    family_id: Option<Uuid>,
    amr: Vec<String>,
    session_id: Uuid,
}

#[derive(sqlx::FromRow)]
struct FamilyRow {
    id: Uuid,
    client_id: String,
    account_id: AccountId,
    household_id: Option<HouseholdId>,
    resource: String,
    scopes: Vec<String>,
    auth_time: OffsetDateTime,
    absolute_expires_at: OffsetDateTime,
    revoked_at: Option<OffsetDateTime>,
    amr: Vec<String>,
    /// The presented token's.
    idle_expires_at: OffsetDateTime,
    rotated_at: Option<OffsetDateTime>,
    /// The answer time of the family's last refresh retry.
    retried_at: Option<OffsetDateTime>,
}

impl FamilyRow {
    /// [`FamilyRow::of`] once no other request holds `token`, which stays
    /// locked. Read the clock after this, not before: it may have waited.
    async fn locked(
        tx: &mut InstanceTx,
        token: &OpaqueToken,
        client: &Client,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query("SELECT 1 FROM core.refresh_tokens WHERE token_hash = $1 FOR UPDATE")
            .bind(token.hash().as_bytes().as_slice())
            .execute(tx.conn())
            .await?;
        Self::of(tx, token, client).await
    }

    /// The family of the refresh token `token` if it was issued to
    /// `client`, whatever its state.
    async fn of(
        tx: &mut InstanceTx,
        token: &OpaqueToken,
        client: &Client,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as(
            "SELECT f.id, f.client_id, f.account_id, f.household_id, f.resource, f.scopes, \
               f.auth_time, f.absolute_expires_at, f.revoked_at, f.amr, \
               t.idle_expires_at, t.rotated_at, f.retried_at \
             FROM core.refresh_tokens t JOIN core.refresh_families f ON f.id = t.family_id \
             WHERE t.token_hash = $1 AND f.client_id = $2",
        )
        .bind(token.hash().as_bytes().as_slice())
        .bind(&client.id)
        .fetch_optional(tx.conn())
        .await
    }

    /// When the presented token stops being usable: it idles out or the
    /// family ends.
    fn expires_at(&self) -> OffsetDateTime {
        self.idle_expires_at.min(self.absolute_expires_at)
    }

    /// Refuses a refresh or exchange at `now` when the server clock was set
    /// back since the token was rotated or last retried: an access token dated
    /// after those would outlive its ten minutes by as much. After a small
    /// correction the app keeps its token and asks again once the clock has
    /// caught up; after a larger one it signs in again.
    fn check_clock(&self, now: OffsetDateTime) -> Result<(), Failure> {
        let ahead = self
            .retried_at
            .max(self.rotated_at)
            .map_or(Duration::ZERO, |at| at - now);
        if ahead <= rotation::MAX_AHEAD {
            Ok(())
        } else if ahead <= TOKEN_LIFETIME {
            tracing::warn!(sid = %self.id, ahead = %ahead, "refresh delayed: the clock was set back");
            Err(Failure::OAuth {
                status: StatusCode::SERVICE_UNAVAILABLE,
                error: "temporarily_unavailable",
                description: "the server clock was set back; try again later",
            })
        } else if self.rotated_at.is_none() {
            Err(invalid_grant("the server clock was set back"))
        } else {
            // Too far for a retry, so the caller treats it as reuse.
            Ok(())
        }
    }

    /// The answer time of an access token issued at `now`: never before the
    /// last retry's, which may be a moment ahead.
    fn answer_time(&self, now: OffsetDateTime) -> OffsetDateTime {
        self.retried_at.map_or(now, |at| at.max(now))
    }
}

impl TokenEndpoint {
    /// The endpoints of the provider at `public_url`.
    #[must_use]
    pub fn new(
        db: Db,
        clients: Clients,
        keys: SigningKeys,
        public_url: &Url,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self::with_consent_extensions(
            db,
            clients,
            keys,
            public_url,
            clock,
            ConsentExtensions::default(),
        )
    }

    /// The endpoints of the provider at `public_url`, asking `consent` before
    /// an exchange issues an `/mcp` token.
    #[must_use]
    pub fn with_consent_extensions(
        db: Db,
        clients: Clients,
        keys: SigningKeys,
        public_url: &Url,
        clock: Arc<dyn Clock>,
        consent: ConsentExtensions,
    ) -> Self {
        let issuer = issuer(public_url);
        Self(Arc::new(Inner {
            verifiers: TokenVerifiers::new(db.clone(), keys.clone(), public_url, clock.clone()),
            throttle: Throttle::new(db.clone()),
            db,
            clients,
            keys,
            clock,
            issuer,
            consent,
        }))
    }

    /// `POST /oauth/token`, `/oauth/revoke` and `/oauth/introspect` and
    /// `GET`/`POST /oauth/userinfo`, callable from any origin (they take no
    /// cookies).
    pub fn router(self) -> Router {
        Router::new()
            .route("/oauth/token", post(token))
            .route("/oauth/revoke", post(revocation::revoke))
            .route("/oauth/introspect", post(revocation::introspect))
            .route("/oauth/userinfo", get(userinfo).post(userinfo))
            .layer(DefaultBodyLimit::max(MAX_BODY))
            .layer(
                tower_http::cors::CorsLayer::new()
                    .allow_origin(tower_http::cors::Any)
                    .allow_methods([http::Method::GET, http::Method::POST])
                    .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]),
            )
            .with_state(self)
    }

    async fn handle(&self, headers: &HeaderMap, body: &[u8]) -> Result<Value, Failure> {
        let form = Form::from_request(headers, body)?;
        // Share-link tokens come only from `LinkTokenIssuer`.
        if form.get("kind")? == Some("link")
            || form
                .get("requested_token_type")?
                .is_some_and(|t| t.contains("link"))
        {
            return Err(invalid_request("link tokens are not issued here"));
        }
        let grant_type = form.require("grant_type", "grant_type is missing")?;
        let client = self.authenticate(headers, &form).await?;
        // Before the grant's own parameters, which it checks again.
        let granted = match grant_type {
            GRANT_AUTHORIZATION_CODE => {
                may_use(&client, grant_type)?;
                let code = form.require("code", "code is missing")?;
                let verifier = form.require("code_verifier", "code_verifier is missing")?;
                let redirect_uri = form.require("redirect_uri", "redirect_uri is missing")?;
                self.code_grant(&client, code, verifier, redirect_uri, Caller::Http)
                    .await?
            }
            GRANT_REFRESH_TOKEN => {
                may_use(&client, grant_type)?;
                let presented = form.require("refresh_token", "refresh_token is missing")?;
                self.refresh_grant(&client, presented, form.get("scope")?, Caller::Http)
                    .await?
            }
            GRANT_DEVICE_CODE => {
                let code = form.require("device_code", "device_code is missing")?;
                self.device_grant(&client, code).await?
            }
            GRANT_TOKEN_EXCHANGE => {
                if !exchange::may_exchange(&client) {
                    return Err(unauthorized_client());
                }
                let request = Exchange::from_form(&form)?;
                self.exchange_grant(&client, request, Caller::Http).await?
            }
            _ => {
                return Err(oauth(
                    "unsupported_grant_type",
                    "the grant type is not supported",
                ));
            }
        };
        let issued = &granted.issued;
        let mut body = json!({
            "access_token": granted.access_token,
            "token_type": "Bearer",
            "expires_in": granted.expires_in,
            "scope": issued.scopes.join(" "),
        });
        if grant_type == GRANT_TOKEN_EXCHANGE {
            body["issued_token_type"] = exchange::ACCESS_TOKEN_TYPE.into();
        }
        if let Some(refresh) = &issued.refresh {
            body["refresh_token"] = refresh.expose().into();
        }
        if let Some(id_token) = granted.id_token {
            body["id_token"] = id_token.into();
        }
        Ok(body)
    }

    /// Authenticates the client: `client_secret_basic` for confidential
    /// clients, the `client_id` alone for public ones. Wrong secrets of a
    /// confidential client count in its `client_auth:client` bucket; when it
    /// is full, every attempt is refused until the window passes.
    async fn authenticate(&self, headers: &HeaderMap, form: &Form) -> Result<Client, Failure> {
        let attempted_basic = headers.contains_key(header::AUTHORIZATION);
        // Any failure after the client tried Basic carries the challenge.
        let refuse = |description: &'static str| {
            if attempted_basic {
                Failure::BasicChallenge(description)
            } else {
                invalid_client(description)
            }
        };
        let basic = basic_credentials(headers)
            .map_err(|()| refuse("the Basic credentials are malformed"))?;
        if form.get("client_secret")?.is_some() {
            return Err(refuse("client_secret_post is not supported"));
        }
        let id = match (&basic, form.get("client_id")?) {
            (Some((basic_id, _)), Some(form_id)) if basic_id != form_id => {
                return Err(invalid_request("client_id differs from the credentials"));
            }
            (Some((basic_id, _)), _) => basic_id.clone(),
            (None, Some(form_id)) => form_id.to_owned(),
            (None, None) => return Err(invalid_client("client authentication is missing")),
        };
        let Some(client) = self.0.clients.get(&id).await? else {
            return Err(refuse("unknown client"));
        };
        if client.auth_method == AUTH_NONE {
            if basic.is_some_and(|(_, secret)| !secret.is_empty()) {
                return Err(refuse("a public client has no secret"));
            }
            return Ok(client);
        }
        let Some((_, secret)) = &basic else {
            return Err(invalid_client("client authentication is missing"));
        };
        let now = self.0.clock.now();
        self.0
            .throttle
            .check(Bucket::ClientAuth, &client.id, now)
            .await?;
        if self.0.clients.verify_secret(&client.id, secret).await? {
            return Ok(client);
        }
        // Counted only after the fact, so successes never use up the bucket.
        match self
            .0
            .throttle
            .reserve(Bucket::ClientAuth, &client.id, now)
            .await
        {
            Ok(_) | Err(ThrottleError::Limited(_)) => {}
            Err(error) => return Err(error.into()),
        }
        Err(refuse("client authentication failed"))
    }

    /// Exchanges the code for `client`, which may use the grant. The
    /// tokens are signed before the transaction commits, so a signing
    /// failure leaves the code unused.
    pub(crate) async fn code_grant(
        &self,
        client: &Client,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
        caller: Caller,
    ) -> Result<Granted, Failure> {
        may_use(client, GRANT_AUTHORIZATION_CODE)?;
        let Some(code) = OpaqueToken::parse(OpaqueKind::Bare, code) else {
            return Err(invalid_grant("the code is not valid"));
        };
        let hash = code.hash();
        let now = self.0.clock.now();
        let mut tx = self.0.db.instance_tx().await?;
        let row: Option<CodeRow> = sqlx::query_as(
            "SELECT client_id, account_id, household_id, redirect_uri, code_challenge, resource, \
               scopes, nonce, auth_time, expires_at, used_at, family_id, amr, session_id \
             FROM core.authorization_codes WHERE code_hash = $1 FOR UPDATE",
        )
        .bind(hash.as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await?;
        let Some(row) = row else {
            return Err(invalid_grant("the code is not valid"));
        };
        if row.used_at.is_some() {
            // A replayed code, by any client: whoever holds it, the grant it
            // began is no longer trustworthy.
            if let Some(family) = row.family_id {
                revoke_family(&mut tx, family, now).await?;
                tracing::warn!(client = %client.id, sid = %family, "authorization code replayed; family revoked");
            }
            tx.commit().await?;
            return Err(invalid_grant("the code was already used"));
        }
        if row.client_id != client.id {
            return Err(invalid_grant("the code is not valid"));
        }
        // Locks the sign-in, so ending it waits for the family begun here.
        let signed_in: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM core.sessions WHERE id = $1 FOR KEY SHARE")
                .bind(row.session_id)
                .fetch_optional(tx.conn())
                .await?;
        let at = Some(row.auth_time);
        let standing = standing_since(&mut tx, row.account_id, row.household_id, at).await?;
        let refused = if row.expires_at <= now {
            Some(invalid_grant("the code has expired"))
        } else if row.redirect_uri != redirect_uri {
            Some(invalid_grant("redirect_uri does not match"))
        } else if !pkce_matches(verifier, &row.code_challenge) {
            Some(invalid_grant("code_verifier does not match"))
        } else if standing.is_none() {
            Some(invalid_grant("the account may no longer use this grant"))
        } else if signed_in.is_none() {
            Some(invalid_grant("the sign-in behind the code has ended"))
        } else if caller == Caller::Web && row.resource != self.api_resource() {
            Some(invalid_grant("the code is not for the API"))
        } else {
            None
        };
        // Consumed whatever follows, so a failed attempt cannot be retried;
        // a successful one records the family it began.
        let family = Uuid::now_v7();
        sqlx::query(
            "UPDATE core.authorization_codes SET used_at = $2, family_id = $3 WHERE code_hash = $1",
        )
        .bind(hash.as_bytes().as_slice())
        .bind(now)
        .bind(refused.is_none().then_some(family))
        .execute(tx.conn())
        .await?;
        if let Some(failure) = refused {
            tx.commit().await?;
            return Err(failure);
        }
        let Some(standing) = standing else {
            return Err(internal(&"standing checked above"));
        };
        let grant = Grant {
            account: row.account_id,
            household: row.household_id,
            resource: row.resource,
            scopes: row.scopes,
            auth_time: row.auth_time,
            amr: row.amr,
            nonce: row.nonce,
        };
        let issued = grant.begin(&mut tx, client, family, standing, now).await?;
        let granted = self
            .sign_tokens(&mut tx, client, issued, caller == Caller::Http)
            .await?;
        tx.commit().await?;
        Ok(granted)
    }

    /// Rebinds a `stube-web` refresh token, and the family behind it, to
    /// `household` by the token exchange (RFC 8693, design "Token exchange"):
    /// the presented token is rotated and the new one is issued for the target.
    /// Both halves of the switch happen here, so `/bff/household` reaches no
    /// HTTP endpoint.
    pub(crate) async fn switch_household_grant(
        &self,
        client: &Client,
        presented: &str,
        household: HouseholdId,
        caller: Caller,
    ) -> Result<Granted, Failure> {
        self.exchange_grant(
            client,
            Exchange {
                subject: Subject::Refresh(presented),
                household: Some(household),
                resource: None,
                scope: None,
            },
            caller,
        )
        .await
    }

    /// Rotates the `presented` refresh token of `client`, which may use the
    /// grant, narrowing the scopes to `requested` if given. Signing happens
    /// before the transaction commits, like for codes.
    ///
    /// A token rotated moments ago is accepted again while its successor is
    /// unused, for an app that never got the reply (`rotation`).
    pub(crate) async fn refresh_grant(
        &self,
        client: &Client,
        presented: &str,
        requested: Option<&str>,
        caller: Caller,
    ) -> Result<Granted, Failure> {
        may_use(client, GRANT_REFRESH_TOKEN)?;
        let Some(token) = OpaqueToken::parse(OpaqueKind::Refresh, presented) else {
            return Err(invalid_grant("the refresh token is not valid"));
        };
        let mut tx = self.0.db.instance_tx().await?;
        // Another client's token is refused without touching it.
        let Some(family) = FamilyRow::locked(&mut tx, &token, client).await? else {
            return Err(invalid_grant("the refresh token is not valid"));
        };
        let now = self.0.clock.now();
        if caller == Caller::Web && family.resource != self.api_resource() {
            return Err(invalid_grant("the refresh token is not for the API"));
        }
        // A dead family or token is refused as it is; only a live one can
        // be reused.
        if family.revoked_at.is_some() {
            return Err(invalid_grant("the refresh token was revoked"));
        }
        if family.rotated_at.is_none() && family.expires_at() <= now {
            return Err(invalid_grant("the refresh token has expired"));
        }
        family.check_clock(now)?;
        let narrowed: Option<Vec<String>> = match requested {
            Some(requested) => {
                let scopes: Vec<String> = requested
                    .split(' ')
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
                if !scopes.iter().all(|s| family.scopes.contains(s)) {
                    return Err(oauth("invalid_scope", "scope exceeds the original grant"));
                }
                (!scopes.is_empty()).then_some(scopes)
            }
            None => None,
        };
        let retried = if rotation::rotate(&mut tx, &token, now).await? {
            None
        } else if family.expires_at() > now
            && let Some(retry) = rotation::retry(&mut tx, &token, family.id, now).await?
        {
            Some(retry)
        } else {
            revoke_family(&mut tx, family.id, now).await?;
            tx.commit().await?;
            tracing::warn!(client = %client.id, sid = %family.id, "refresh token reused; family revoked");
            return Err(invalid_grant("the refresh token was already used"));
        };
        let answered_at = retried
            .as_ref()
            .map_or_else(|| family.answer_time(now), |retry| retry.answered_at);
        let at = Some(family.auth_time);
        let Some(standing) =
            standing_since(&mut tx, family.account_id, family.household_id, at).await?
        else {
            revoke_family(&mut tx, family.id, now).await?;
            tx.commit().await?;
            return Err(invalid_grant("the account may no longer use this grant"));
        };
        // `core:admin` follows the live role.
        let scopes = standing.allowed(narrowed.unwrap_or(family.scopes));
        let refresh = insert_refresh(&mut tx, family.id, now, family.absolute_expires_at).await?;
        rotation::answered_with(&mut tx, &token, &refresh).await?;
        mark_used(&mut tx, &client.id, now).await?;
        let granted = self
            .sign_tokens(
                &mut tx,
                client,
                Issued {
                    account: family.account_id,
                    household: family.household_id,
                    resource: family.resource,
                    scopes,
                    family: family.id,
                    auth_time: family.auth_time,
                    amr: family.amr,
                    nonce: None,
                    at: now,
                    answered_at,
                    refresh: Some(refresh),
                    standing,
                },
                caller == Caller::Http,
            )
            .await?;
        tx.commit().await?;
        if let Some(retry) = retried {
            tracing::info!(client = %client.id, sid = %family.id, retry = retry.count, "refresh retried after a lost reply");
        }
        Ok(granted)
    }

    /// The tokens of `issued`, with an ID token when `with_id_token` and
    /// `openid` was granted. The RS256 ID token is signed off the async
    /// workers.
    async fn sign_tokens(
        &self,
        tx: &mut InstanceTx,
        client: &Client,
        issued: Issued,
        with_id_token: bool,
    ) -> Result<Granted, Failure> {
        let now = issued.at;
        let kind = self.kind_for(&issued.resource);
        let access = AccessGrant {
            issuer: &self.0.issuer,
            account: issued.account,
            household: issued.household,
            resource: &issued.resource,
            client_id: &client.id,
            scopes: &issued.scopes,
            kind,
            sid: issued.family,
            auth_time: Some(issued.auth_time),
            device: issued.amr.iter().any(|a| a == AMR_DEVICE),
        };
        let access_key = self.0.keys.active_in(tx, KeyAlg::EdDSA).await?;
        let mut claims = access.claims(now);
        claims.exp = (issued.answered_at + TOKEN_LIFETIME).unix_timestamp();
        let expires_in = claims.exp - now.unix_timestamp();
        let access_token = sign(&access_key, ACCESS_TYP, &claims)?;
        let mut id_token = None;
        if with_id_token && issued.scopes.iter().any(|s| s == "openid") {
            let mut id = json!({
                "iss": self.0.issuer,
                "sub": issued.account.to_string(),
                "aud": client.id,
                "exp": (now + TOKEN_LIFETIME).unix_timestamp(),
                "iat": now.unix_timestamp(),
                "auth_time": issued.auth_time.unix_timestamp(),
                "sid": issued.family,
            });
            if !issued.amr.is_empty() {
                id["amr"] = issued.amr.clone().into();
            }
            if let Some(nonce) = &issued.nonce {
                id["nonce"] = nonce.as_str().into();
            }
            add_profile(&mut id, &issued.scopes, &issued.standing);
            let key = self.0.keys.active_in(tx, client.id_token_alg).await?;
            id_token = Some(
                tokio::task::spawn_blocking(move || sign(&key, ID_TYP, &id))
                    .await
                    .map_err(|e| internal(&e))??,
            );
        }
        Ok(Granted {
            issued,
            access_token,
            expires_in,
            id_token,
        })
    }

    /// The kind of the access tokens a grant for `resource` issues.
    fn kind_for(&self, resource: &str) -> TokenKind {
        if resource == self.0.verifiers.audience(Resource::Mcp) {
            TokenKind::Agent
        } else {
            TokenKind::User
        }
    }

    /// The in-process token service of `stube-web` on this endpoint's grant
    /// code.
    #[must_use]
    pub fn web_token_service(&self) -> crate::web::WebTokenService {
        let sessions =
            crate::authn::session::Sessions::new(self.0.db.clone(), self.0.clock.clone());
        crate::web::WebTokenService::new(self.clone(), sessions)
    }

    /// The client registry.
    pub(crate) fn clients(&self) -> &Clients {
        &self.0.clients
    }

    /// The `/api` resource.
    pub(crate) fn api_resource(&self) -> &str {
        self.0.verifiers.audience(Resource::Api)
    }

    /// The `/mcp` audience; its tokens carry a per-household approval.
    #[must_use]
    pub(crate) fn mcp_resource(&self) -> &str {
        self.0.verifiers.audience(Resource::Mcp)
    }

    /// The verifiers of the access tokens this endpoint issues.
    #[must_use]
    pub fn token_verifiers(&self) -> TokenVerifiers {
        self.0.verifiers.clone()
    }

    /// `stube-web`'s redirect URI.
    pub(crate) fn web_redirect_uri(&self) -> String {
        format!(
            "{}{}",
            self.0.issuer,
            crate::oauth::clients::WEB_CALLBACK_PATH
        )
    }

    /// The `UserInfo` claims for the access token `token`: `None` when the
    /// token is not valid, `Some(None)` when it lacks `openid`.
    async fn userinfo_claims(&self, token: &str) -> Result<Option<Option<Value>>, Failure> {
        let Some(Checked {
            claims,
            household,
            standing,
            ..
        }) = self
            .0
            .verifiers
            .check(token, &[Resource::Api, Resource::Mcp])
            .await?
        else {
            return Ok(None);
        };
        let scopes: Vec<String> = claims.scope.split(' ').map(str::to_owned).collect();
        if !scopes.iter().any(|s| s == "openid") {
            return Ok(Some(None));
        }
        let mut info = json!({ "sub": claims.sub });
        add_profile(&mut info, &scopes, &standing);
        // The page that approved the device said so; other apps never asked.
        if claims.amr.iter().any(|a| a == AMR_DEVICE) && scopes.iter().any(|s| s == "profile") {
            let mut tx = self.0.db.instance_tx().await?;
            info["household_name"] =
                sqlx::query_scalar::<_, String>("SELECT name FROM core.households WHERE id = $1")
                    .bind(household)
                    .fetch_optional(tx.conn())
                    .await?
                    .into();
        }
        Ok(Some(Some(info)))
    }
}

/// Adds the `profile` and `email` claims the granted `scopes` allow.
fn add_profile(claims: &mut Value, scopes: &[String], standing: &Standing) {
    if scopes.iter().any(|s| s == "profile") {
        claims["name"] = standing.display_name.as_str().into();
        claims["preferred_username"] = standing.username.as_str().into();
    }
    if scopes.iter().any(|s| s == "email")
        && let Some(email) = &standing.email
    {
        claims["email"] = email.as_str().into();
        claims["email_verified"] = standing.email_verified.into();
    }
}

async fn token(
    State(endpoint): State<TokenEndpoint>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    respond(async { endpoint.handle(&headers, &read(body)?).await }.await)
}

/// The request body; too large or unreadable is still the RFC 6749 form.
fn read(body: Result<Bytes, BytesRejection>) -> Result<Bytes, Failure> {
    body.map_err(|rejection| Failure::OAuth {
        status: rejection.status(),
        error: "invalid_request",
        description: "the request body could not be read",
    })
}

/// A protocol endpoint's JSON answer or its RFC 6749 error.
fn respond(result: Result<Value, Failure>) -> Response {
    match result {
        Ok(body) => no_store(StatusCode::OK, &body),
        Err(failure) => failure.into_response(),
    }
}

fn bearer_challenge(status: StatusCode, error: &'static str) -> Response {
    (
        status,
        [(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_str(&format!("Bearer error=\"{error}\""))
                .unwrap_or_else(|_| HeaderValue::from_static("Bearer")),
        )],
    )
        .into_response()
}

async fn userinfo(State(endpoint): State<TokenEndpoint>, headers: HeaderMap) -> Response {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.split_once(' ')
                .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        })
        .map(|(_, token)| token.trim());
    let Some(token) = token else {
        return bearer_challenge(StatusCode::UNAUTHORIZED, "invalid_token");
    };
    match endpoint.userinfo_claims(token).await {
        Ok(Some(Some(info))) => no_store(StatusCode::OK, &info),
        Ok(Some(None)) => bearer_challenge(StatusCode::FORBIDDEN, "insufficient_scope"),
        Ok(None) => bearer_challenge(StatusCode::UNAUTHORIZED, "invalid_token"),
        Err(failure) => failure.into_response(),
    }
}

/// The `client_id` and secret of an HTTP Basic `Authorization` header,
/// form-urlencoded per RFC 6749 §2.3.1; `Err` when the header is not
/// well-formed Basic credentials.
fn basic_credentials(headers: &HeaderMap) -> Result<Option<(String, String)>, ()> {
    let Some(value) = headers.get(header::AUTHORIZATION) else {
        return Ok(None);
    };
    let (scheme, encoded) = value.to_str().map_err(drop)?.split_once(' ').ok_or(())?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return Err(());
    }
    let decoded = STANDARD.decode(encoded.trim()).map_err(drop)?;
    let decoded = String::from_utf8(decoded).map_err(drop)?;
    let (id, secret) = decoded.split_once(':').ok_or(())?;
    // `&` is data here, not a pair separator.
    let unescape = |v: &str| -> Result<String, ()> {
        url::form_urlencoded::parse(format!("v={}", v.replace('&', "%26")).as_bytes())
            .next()
            .map(|(_, v)| v.into_owned())
            .ok_or(())
    };
    let id = unescape(id)?;
    if id.is_empty() {
        return Err(());
    }
    Ok(Some((id, unescape(secret)?)))
}

/// Whether `verifier` (RFC 7636 §4.1: 43–128 unreserved characters) hashes
/// to the S256 `challenge`.
fn pkce_matches(verifier: &str, challenge: &str) -> bool {
    let well_formed = (43..=128).contains(&verifier.len())
        && verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b));
    well_formed
        && URL_SAFE_NO_PAD
            .encode(Sha256::digest(verifier.as_bytes()))
            .as_bytes()
            .ct_eq(challenge.as_bytes())
            .into()
}

/// Who asks for a grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Caller {
    /// A client at `/oauth/token`: any resource, and an ID token when the
    /// scopes include `openid`.
    Http,
    /// `stube-web` in process: the REST API only, refused before anything
    /// is issued, and no ID token, which it never reads.
    Web,
}

/// `unauthorized_client` unless `client` is registered for `grant_type`.
fn may_use(client: &Client, grant_type: &str) -> Result<(), Failure> {
    if client.may_use(grant_type) {
        Ok(())
    } else {
        Err(unauthorized_client())
    }
}

fn unauthorized_client() -> Failure {
    oauth(
        "unauthorized_client",
        "the client may not use this grant type",
    )
}

/// Whether `client` gets a refresh token for `scopes`: first-party clients
/// always, others only with `offline_access`, and only clients registered
/// for the grant.
fn offers_refresh(client: &Client, scopes: &[String]) -> bool {
    client.may_use(GRANT_REFRESH_TOKEN)
        && (client.kind == ClientKind::FirstParty || scopes.iter().any(|s| s == "offline_access"))
}

/// [`standing`] for a credential from a sign-in at `auth_time`: also `None`
/// when the household signed the member out since. App passwords and personal
/// access tokens come from no sign-in, so they ask [`standing`] and
/// [`Standing::covers`].
pub(crate) async fn standing_since(
    tx: &mut InstanceTx,
    account: AccountId,
    household: Option<HouseholdId>,
    auth_time: Option<OffsetDateTime>,
) -> Result<Option<Standing>, sqlx::Error> {
    let standing = standing(tx, account, household).await?;
    Ok(standing.filter(|s| s.accepts(auth_time)))
}

/// The account's standing for a grant bound to `household`: active, and a
/// member of that live household (or, without a household, still an
/// instance admin). `None` when the grant may no longer be used.
pub(crate) async fn standing(
    tx: &mut InstanceTx,
    account: AccountId,
    household: Option<HouseholdId>,
) -> Result<Option<Standing>, sqlx::Error> {
    let row: Option<StandingRow> = sqlx::query_as(
        "SELECT a.username, a.display_name, a.email, a.email_verified, a.instance_admin, \
               (SELECT m.role FROM core.memberships m \
                  JOIN core.households h ON h.id = m.household_id \
                  LEFT JOIN core.household_settings s ON s.household_id = h.id \
                 WHERE m.account_id = a.id AND m.household_id = $2 \
                   AND h.deleted_at IS NULL AND s.suspended_at IS NULL), \
               m.signed_out_at, m.created_at \
             FROM core.accounts a \
             LEFT JOIN core.memberships m ON m.account_id = a.id AND m.household_id = $2 \
             WHERE a.id = $1 AND a.status = 'active'",
    )
    .bind(account)
    .bind(household)
    .fetch_optional(tx.conn())
    .await?;
    let Some((
        username,
        display_name,
        email,
        email_verified,
        instance_admin,
        role,
        signed_out_at,
        member_since,
    )) = row
    else {
        return Ok(None);
    };
    let role = role.as_deref().and_then(parse_role);
    let allowed = match household {
        Some(_) => role.is_some(),
        None => instance_admin,
    };
    Ok(allowed.then_some(Standing {
        role,
        username,
        display_name,
        email,
        email_verified,
        signed_out_at,
        member_since,
    }))
}

/// What a person approved, as the redeemed code recorded it.
struct Grant {
    account: AccountId,
    household: Option<HouseholdId>,
    resource: String,
    scopes: Vec<String>,
    auth_time: OffsetDateTime,
    amr: Vec<String>,
    nonce: Option<String>,
}

impl Grant {
    /// Starts the refresh family `family` for `client`, ending
    /// [`REFRESH_ABSOLUTE`] after `now`. `core:admin` follows the live role,
    /// which may have changed since the approval.
    async fn begin(
        self,
        tx: &mut InstanceTx,
        client: &Client,
        family: Uuid,
        standing: Standing,
        now: OffsetDateTime,
    ) -> Result<Issued, Failure> {
        let scopes = standing.allowed(self.scopes);
        let family_ends = now + REFRESH_ABSOLUTE;
        sqlx::query(
            "INSERT INTO core.refresh_families (id, client_id, account_id, household_id, resource, \
               scopes, auth_time, created_at, absolute_expires_at, amr) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(family)
        .bind(&client.id)
        .bind(self.account)
        .bind(self.household)
        .bind(&self.resource)
        .bind(&scopes)
        .bind(self.auth_time)
        .bind(now)
        .bind(family_ends)
        .bind(&self.amr)
        .execute(tx.conn())
        .await?;
        let refresh = if offers_refresh(client, &scopes) {
            Some(insert_refresh(tx, family, now, family_ends).await?)
        } else {
            None
        };
        mark_used(tx, &client.id, now).await?;
        Ok(Issued {
            account: self.account,
            household: self.household,
            resource: self.resource,
            scopes,
            family,
            auth_time: self.auth_time,
            amr: self.amr,
            nonce: self.nonce,
            at: now,
            answered_at: now,
            refresh,
            standing,
        })
    }
}

/// Revokes the refresh family `family` and the families linked to it, and
/// lists their IDs as revoked `sid`s, so the access tokens they issued stop
/// working too.
pub(crate) async fn revoke_family(
    tx: &mut InstanceTx,
    family: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE core.refresh_families SET revoked_at = $2 WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(family)
    .bind(now)
    .execute(tx.conn())
    .await?;
    sqlx::query(
        "INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) VALUES ($1, $2, $3) \
         ON CONFLICT (sid) DO NOTHING",
    )
    .bind(family)
    .bind(now)
    .bind(now + REVOKED_SID_KEEP)
    .execute(tx.conn())
    .await?;
    revoke_children(tx, family, now).await
}

/// Revokes the families that began as a handoff from `parent` (amendment
/// I7) and lists their IDs as revoked `sid`s. A separate statement after
/// the parent's own, so a handoff that holds the parent's row lock commits
/// its child before this looks for it.
pub(crate) async fn revoke_children(
    tx: &mut InstanceTx,
    parent: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    revoke_children_since(tx, parent, OffsetDateTime::UNIX_EPOCH, now).await
}

/// [`revoke_children`] for the families begun at `since` or later.
async fn revoke_children_since(
    tx: &mut InstanceTx,
    parent: Uuid,
    since: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "WITH revoked AS ( \
           UPDATE core.refresh_families SET revoked_at = $2 \
           WHERE parent_sid = $1 AND revoked_at IS NULL AND created_at >= $4 RETURNING id) \
         INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) \
         SELECT id, $2, $3 FROM revoked ON CONFLICT (sid) DO NOTHING",
    )
    .bind(parent)
    .bind(now)
    .bind(now + REVOKED_SID_KEEP)
    .bind(since)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Revokes the families of `client` that began as a handoff from `parent`.
async fn revoke_siblings(
    tx: &mut InstanceTx,
    parent: Uuid,
    client: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let siblings: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM core.refresh_families \
         WHERE parent_sid = $1 AND client_id = $2 AND revoked_at IS NULL",
    )
    .bind(parent)
    .bind(client)
    .fetch_all(tx.conn())
    .await?;
    for sibling in siblings {
        revoke_family(tx, sibling, now).await?;
    }
    Ok(())
}

/// Stores a new refresh token of `family`, valid until it idles out or the
/// family ends.
async fn insert_refresh(
    tx: &mut InstanceTx,
    family: Uuid,
    now: OffsetDateTime,
    family_ends: OffsetDateTime,
) -> Result<OpaqueToken, Failure> {
    let token = OpaqueToken::generate(OpaqueKind::Refresh).map_err(|e| internal(&e))?;
    sqlx::query(
        "INSERT INTO core.refresh_tokens (token_hash, family_id, issued_at, idle_expires_at) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(token.hash().as_bytes().as_slice())
    .bind(family)
    .bind(now)
    .bind((now + REFRESH_IDLE).min(family_ends))
    .execute(tx.conn())
    .await?;
    Ok(token)
}

/// Records that `client` obtained a token at `now`.
async fn mark_used(
    tx: &mut InstanceTx,
    client: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE core.oauth_clients SET last_used_at = $2 WHERE id = $1")
        .bind(client)
        .bind(now)
        .execute(tx.conn())
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256() {
        assert!(pkce_matches(
            "dBjftJeZ4CVP-mJ92ZrkzKC8TRQZbm6jM0jrlZdaGT8",
            "DzmZcb-I32eGqv06eqerygHF82lRjY3K_gBxYjLiEBs"
        ));
        assert!(!pkce_matches(
            "dBjftJeZ4CVP-mJ92ZrkzKC8TRQZbm6jM0jrlZdaGT9",
            "DzmZcb-I32eGqv06eqerygHF82lRjY3K_gBxYjLiEBs"
        ));
        // Too short, however it hashes.
        assert!(!pkce_matches(
            "abc",
            &URL_SAFE_NO_PAD.encode(Sha256::digest(b"abc"))
        ));
    }

    #[test]
    fn basic_credentials_are_form_decoded() {
        let mut headers = HeaderMap::new();
        let encoded = STANDARD.encode("my%3Aclient:s%2Bc&ret");
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("BASIC {encoded}")).unwrap_or_else(|_| unreachable!()),
        );
        let Ok(Some((id, secret))) = basic_credentials(&headers) else {
            unreachable!()
        };
        assert_eq!(id, "my:client");
        assert_eq!(secret, "s+c&ret");
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer x"));
        assert!(basic_credentials(&headers).is_err());
    }
}
