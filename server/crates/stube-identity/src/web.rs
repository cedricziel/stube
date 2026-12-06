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

use crate::crypto::OpaqueToken;
use crate::oauth::clients::{GRANT_AUTHORIZATION_CODE, WEB_CLIENT_ID};
use crate::oauth::token::{Failure, TokenEndpoint};
use crate::tokens::jwt::TOKEN_LIFETIME;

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

/// What a redeemed code issued to `stube-web`.
#[derive(Debug)]
#[non_exhaustive]
pub struct WebGrant {
    /// The signed-in account (the ID token's `sub`).
    pub account: AccountId,
    /// The household the grant is bound to; `None` for `instance:admin`.
    pub household: Option<HouseholdId>,
    /// The granted scopes, in request order.
    pub scopes: Vec<String>,
    /// The refresh family, the access token's `sid`.
    pub sid: Uuid,
    /// When the account authenticated.
    pub auth_time: OffsetDateTime,
    /// The authorization request's `OpenID` Connect nonce.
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
    /// The grant is not valid (RFC 6749 `invalid_grant`): unknown, used,
    /// expired, another client's, or a wrong verifier.
    #[error("invalid grant: {0}")]
    InvalidGrant(&'static str),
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
}

impl WebTokenService {
    pub(crate) fn new(endpoint: TokenEndpoint) -> Self {
        Self { endpoint }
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
        let client = match self.endpoint.clients().get(WEB_CLIENT_ID).await {
            Ok(Some(client)) => client,
            Ok(None) => {
                tracing::error!("the stube-web client is not registered");
                return Err(WebTokenError::Unavailable);
            }
            Err(error) => {
                tracing::error!(%error, "could not read the stube-web client");
                return Err(WebTokenError::Unavailable);
            }
        };
        // As `/oauth/token` checks before redeeming.
        if !client
            .grant_types
            .iter()
            .any(|g| g == GRANT_AUTHORIZATION_CODE)
        {
            tracing::error!("the stube-web client may not use the authorization code grant");
            return Err(WebTokenError::Unavailable);
        }
        let redirect_uri = self.endpoint.web_redirect_uri();
        let granted = self
            .endpoint
            .code_grant(&client, code, verifier, &redirect_uri)
            .await?;
        let issued = granted.issued;
        // The web session calls the REST API; an MCP token is no use to it.
        if issued.resource != self.endpoint.api_resource() {
            return Err(WebTokenError::InvalidGrant("the code is not for the API"));
        }
        Ok(WebGrant {
            account: issued.account,
            household: issued.household,
            scopes: issued.scopes,
            sid: issued.family,
            auth_time: issued.auth_time,
            nonce: issued.nonce,
            access_token: AccessToken(Zeroizing::new(granted.access_token)),
            expires_in: TOKEN_LIFETIME.whole_seconds(),
            refresh_token: issued.refresh,
        })
    }
}
