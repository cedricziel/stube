//! The web desktop's in-process token service (client-architecture
//! amendment I2).
//!
//! `stube-web`, the backend-for-frontend, is a confidential client without a
//! secret: `/oauth/token` refuses it, and it obtains tokens only here, on
//! the same grant code as `/oauth/token`, with the same single use of codes,
//! replay revocation and live-role checks. An intercepted code is therefore
//! useless outside this process.

use std::fmt;

use stube_sdk::{AccountId, HouseholdId};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::authn::session::Sessions;
use crate::crypto::OpaqueToken;
use crate::oauth::clients::{Client, WEB_CLIENT_ID};
use crate::oauth::token::{Caller, Failure, Granted, TokenEndpoint};
use crate::tokens::jwt::TOKEN_LIFETIME;
use crate::tokens::verify::Resource;

/// An access token, redacted in `Debug`.
pub struct AccessToken(Zeroizing<String>);

impl AccessToken {
    /// The token.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken(..)")
    }
}

/// What a redeemed code or a refresh issued to `stube-web`.
#[derive(Debug)]
#[non_exhaustive]
pub struct WebGrant {
    /// The signed-in account (the access token's `sub`).
    pub account: AccountId,
    /// The household the grant is bound to; `None` for `instance:admin`.
    pub household: Option<HouseholdId>,
    /// The granted scopes, in request order.
    pub scopes: Vec<String>,
    /// The refresh family, the access token's `sid`.
    pub sid: Uuid,
    /// When the account authenticated.
    pub auth_time: OffsetDateTime,
    /// The authorization request's `OpenID` Connect nonce; `None` after a
    /// refresh.
    pub nonce: Option<String>,
    /// The access token.
    pub access_token: AccessToken,
    /// Its lifetime in seconds.
    pub expires_in: i64,
    /// The refresh token.
    pub refresh_token: Option<OpaqueToken>,
}

/// Why a token request failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WebTokenError {
    /// The grant is not valid (RFC 6749 `invalid_grant`): a code or refresh
    /// token that is unknown, used (a reused refresh token also revokes its
    /// family), revoked, expired, another client's or not for the API; a
    /// wrong verifier; or an account that may no longer use the grant.
    #[error("invalid grant: {0}")]
    InvalidGrant(&'static str),
    /// The account is not a member of the household a switch names.
    #[error("the account is not a member of the household")]
    NotAMember,
    /// The household a switch names signed the member out: only a new sign-in
    /// opens it. The presented token is unspent.
    #[error("the household needs a new sign-in")]
    SignInRequired,
    /// The server failed; logged where it happened.
    #[error("the token service failed")]
    Unavailable,
}

impl From<Failure> for WebTokenError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::OAuth {
                error: "invalid_grant",
                description,
                ..
            } => Self::InvalidGrant(description),
            // A household switch to one the account does not belong to.
            Failure::OAuth {
                error: "invalid_target",
                ..
            } => Self::NotAMember,
            Failure::OAuth {
                error: "login_required",
                ..
            } => Self::SignInRequired,
            Failure::OAuth { error, .. } => {
                tracing::error!(error, "stube-web token request refused");
                Self::Unavailable
            }
            Failure::BasicChallenge(_) | Failure::Limited(_) | Failure::Internal => {
                Self::Unavailable
            }
        }
    }
}

/// `stube-web`'s token service.
#[derive(Debug, Clone)]
pub struct WebTokenService {
    endpoint: TokenEndpoint,
    /// Identity's browser login sessions, which sign-out also ends.
    sessions: Sessions,
}

impl WebTokenService {
    pub(crate) fn new(endpoint: TokenEndpoint, sessions: Sessions) -> Self {
        Self { endpoint, sessions }
    }

    /// Redeems an authorization code issued to `stube-web` for `/api` with
    /// its PKCE `verifier`.
    ///
    /// # Errors
    ///
    /// [`WebTokenError::InvalidGrant`] for a code that is not good, and
    /// [`WebTokenError::Unavailable`] when the client may not use the grant,
    /// or the database or signing fails.
    pub async fn exchange_code(
        &self,
        code: &str,
        verifier: &str,
    ) -> Result<WebGrant, WebTokenError> {
        let client = self.client().await?;
        let redirect_uri = self.endpoint.web_redirect_uri();
        let granted = self
            .endpoint
            .code_grant(&client, code, verifier, &redirect_uri, Caller::Web)
            .await?;
        Ok(granted.into())
    }

    /// Rotates a `stube-web` refresh token, as the `refresh_token` grant of
    /// `/oauth/token` does: the presented token is used up, and presenting it
    /// again revokes the whole family unless it counts as a retry after a lost
    /// reply. The scopes stay those of the family. The caller stores the
    /// returned refresh token before using the access token; a web session must
    /// serialise its refreshes, since of two concurrent ones only the later
    /// answer works.
    ///
    /// # Errors
    ///
    /// [`WebTokenError::InvalidGrant`] for a token that is unknown, used,
    /// revoked, expired, another client's or not for the API, or whose account may no longer
    /// use the grant; [`WebTokenError::Unavailable`] when the client may not
    /// use the grant, or the database or signing fails.
    pub async fn refresh(&self, refresh_token: &str) -> Result<WebGrant, WebTokenError> {
        let client = self.client().await?;
        let granted = self
            .endpoint
            .refresh_grant(&client, refresh_token, None, Caller::Web)
            .await?;
        Ok(granted.into())
    }

    /// Rebinds a `stube-web` refresh token, and the family behind it, to
    /// `household` (design D16, household switch), rotating the token as a
    /// refresh does and issuing scopes for the account's role there. The
    /// presented token is consumed only after every check, so a refused
    /// switch leaves the session usable.
    ///
    /// # Errors
    ///
    /// [`WebTokenError::NotAMember`] for a household the account does not
    /// belong to, [`WebTokenError::InvalidGrant`] for a token that is not
    /// good, and [`WebTokenError::Unavailable`] when the client may not use
    /// the grant, or the database or signing fails.
    pub async fn switch_household(
        &self,
        refresh_token: &str,
        household: HouseholdId,
    ) -> Result<WebGrant, WebTokenError> {
        let client = self.client().await?;
        let granted = self
            .endpoint
            .switch_household_grant(&client, refresh_token, household, Caller::Web)
            .await?;
        Ok(granted.into())
    }

    /// When the refresh or sign-in behind the `/api` access token
    /// `access_token` was answered, for [`Self::exchange_handoff`]. Checks only
    /// the token itself, not whether it was revoked.
    ///
    /// # Errors
    ///
    /// [`WebTokenError::InvalidGrant`] for a token that is forged or expired,
    /// and [`WebTokenError::Unavailable`] when the keys cannot be read.
    pub async fn answered_at(&self, access_token: &str) -> Result<OffsetDateTime, WebTokenError> {
        let verifiers = self.endpoint.token_verifiers();
        match verifiers.decode(access_token, &[Resource::Api]).await {
            Ok(Some(claims)) => Ok(claims.answered_at()),
            Ok(None) => Err(WebTokenError::InvalidGrant("the access token is not valid")),
            Err(error) => {
                tracing::error!(%error, "could not read an access token");
                Err(WebTokenError::Unavailable)
            }
        }
    }

    /// Begins a `stube-web` refresh family for the webview of the General
    /// app (amendment I7, design D28), linked to the app's family
    /// `parent_sid`, for `account` in `household` and at most `scopes`. The
    /// family has its own refresh token, so the app's never reaches the web
    /// session; revoking the app's family revokes this one with it.
    /// `instance:admin` is never handed down, and `core:admin` follows the
    /// live role. `token_answered_at` is [`Self::answered_at`] of the app's
    /// access token that asked for it.
    ///
    /// # Errors
    ///
    /// [`WebTokenError::InvalidGrant`] when `parent_sid` is not a live
    /// `stube-app` family of `account` bound to `household`, when the app
    /// retried a refresh after that token was answered, when `scopes`
    /// exceed the family's, or when the account no longer belongs to the
    /// household; [`WebTokenError::Unavailable`] when the client may not use
    /// the grant, or the database or signing fails.
    pub async fn exchange_handoff(
        &self,
        parent_sid: Uuid,
        account: AccountId,
        household: HouseholdId,
        scopes: &[String],
        token_answered_at: OffsetDateTime,
    ) -> Result<WebGrant, WebTokenError> {
        let client = self.client().await?;
        let granted = self
            .endpoint
            .handoff_grant(
                &client,
                parent_sid,
                (account, household),
                scopes,
                token_answered_at,
            )
            .await?;
        Ok(granted.into())
    }

    /// Revokes `token` as `/oauth/revoke` does for `stube-web`: a refresh
    /// token revokes its whole family, whose access tokens then stop at
    /// once; an access token is revoked alone. A token that is unknown or
    /// another client's changes nothing (RFC 7009 §2.2), so a retried
    /// sign-out is harmless.
    ///
    /// # Errors
    ///
    /// [`WebTokenError::Unavailable`] when the `stube-web` client is not
    /// registered, or the database or the signing keys fail.
    pub async fn revoke(&self, token: &str) -> Result<(), WebTokenError> {
        let client = self.client().await?;
        self.endpoint.revoke_token(&client, token).await?;
        Ok(())
    }

    /// Ends the identity login session the `__Host-stube_session` cookie
    /// value `cookie_value` names, so signing out of the web desktop also
    /// signs out of identity's pages (amendment I5). A value that names no
    /// session ends nothing, so a retried sign-out is harmless.
    ///
    /// # Errors
    ///
    /// [`WebTokenError::Unavailable`] when the database fails.
    pub async fn end_browser_session(&self, cookie_value: &str) -> Result<(), WebTokenError> {
        self.sessions.end(cookie_value).await.map_err(|error| {
            tracing::error!(%error, "could not end a browser login session");
            WebTokenError::Unavailable
        })
    }

    /// The preregistered `stube-web` client.
    async fn client(&self) -> Result<Client, WebTokenError> {
        match self.endpoint.clients().get(WEB_CLIENT_ID).await {
            Ok(Some(client)) => Ok(client),
            Ok(None) => {
                tracing::error!("the stube-web client is not registered");
                Err(WebTokenError::Unavailable)
            }
            Err(error) => {
                tracing::error!(%error, "could not read the stube-web client");
                Err(WebTokenError::Unavailable)
            }
        }
    }
}

impl From<Granted> for WebGrant {
    fn from(granted: Granted) -> Self {
        let issued = granted.issued;
        Self {
            account: issued.account,
            household: issued.household,
            scopes: issued.scopes,
            sid: issued.family,
            auth_time: issued.auth_time,
            nonce: issued.nonce,
            access_token: AccessToken(Zeroizing::new(granted.access_token)),
            expires_in: TOKEN_LIFETIME.whole_seconds(),
            refresh_token: issued.refresh,
        }
    }
}
