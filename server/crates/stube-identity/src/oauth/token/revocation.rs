//! `POST /oauth/revoke` (RFC 7009) and `POST /oauth/introspect` (RFC 7662).
//!
//! Both authenticate the client as the token endpoint does and act only on
//! tokens issued to it. Anything else, unknown or foreign tokens, personal
//! access tokens and app passwords among them, is a revocation without
//! effect and an inactive token, so neither endpoint tells a client whether
//! someone else's token exists.

use axum::body::Bytes;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::response::Response;
use http::HeaderMap;
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    Failure, FamilyRow, Form, TokenEndpoint, read, respond, revoke_family, standing_since,
};
use crate::crypto::{OpaqueKind, OpaqueToken};
use crate::oauth::clients::Client;
use crate::tokens::jwt::TokenKind;
use crate::tokens::verify::Resource;

/// Both resources: a client may revoke or introspect a token for either.
const RESOURCES: [Resource; 2] = [Resource::Api, Resource::Mcp];

/// The RFC 7662 answer for an active token; nothing beyond what the spec
/// lists.
#[derive(Serialize)]
struct Introspected {
    active: bool,
    sub: String,
    client_id: String,
    scope: String,
    aud: String,
    exp: i64,
    kind: TokenKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    hh: Option<String>,
}

impl TokenEndpoint {
    /// Revokes `token` if it is a refresh or access token of `client`.
    pub(crate) async fn revoke_token(&self, client: &Client, token: &str) -> Result<(), Failure> {
        if let Some(refresh) = OpaqueToken::parse(OpaqueKind::Refresh, token) {
            let mut tx = self.0.db.instance_tx().await?;
            if let Some(family) = FamilyRow::of(&mut tx, &refresh, client).await? {
                revoke_family(&mut tx, family.id, self.0.clock.now()).await?;
            }
            tx.commit().await?;
        } else if let Some(claims) = self.0.verifiers.decode(token, &RESOURCES).await?
            && claims.client_id == client.id
        {
            self.0.verifiers.revoke_jti(&claims).await?;
        }
        Ok(())
    }

    /// The RFC 7662 answer for `token` as `client` asks: active only for a
    /// live token of that client whose account may still use it.
    async fn introspect_token(&self, client: &Client, token: &str) -> Result<Value, Failure> {
        let active = if let Some(refresh) = OpaqueToken::parse(OpaqueKind::Refresh, token) {
            self.introspect_refresh(client, &refresh).await?
        } else {
            self.0
                .verifiers
                .check(token, &RESOURCES)
                .await?
                // The verifiers' skew is for other clocks; the issuer
                // reports its own token inactive once it has expired.
                .filter(|checked| {
                    checked.claims.client_id == client.id
                        && checked.claims.exp > self.0.clock.now().unix_timestamp()
                })
                .map(|checked| Introspected {
                    active: true,
                    scope: checked.scopes().join(" "),
                    sub: checked.claims.sub,
                    client_id: checked.claims.client_id,
                    aud: checked.claims.aud,
                    exp: checked.claims.exp,
                    kind: checked.claims.kind,
                    hh: checked.claims.hh,
                })
        };
        Ok(match active {
            Some(active) => json!(active),
            None => json!({ "active": false }),
        })
    }

    /// The answer for a refresh token of `client` that is neither revoked,
    /// rotated nor expired, and whose account may still use the grant.
    async fn introspect_refresh(
        &self,
        client: &Client,
        refresh: &OpaqueToken,
    ) -> Result<Option<Introspected>, Failure> {
        let now = self.0.clock.now();
        let mut tx = self.0.db.instance_tx().await?;
        let family = FamilyRow::of(&mut tx, refresh, client)
            .await?
            .filter(|f| f.revoked_at.is_none() && f.rotated_at.is_none() && f.expires_at() > now);
        let standing = match &family {
            Some(f) => {
                standing_since(&mut tx, f.account_id, f.household_id, Some(f.auth_time)).await?
            }
            None => None,
        };
        tx.commit().await?;
        let (Some(family), Some(standing)) = (family, standing) else {
            return Ok(None);
        };
        let exp = family.expires_at().unix_timestamp();
        Ok(Some(Introspected {
            active: true,
            sub: family.account_id.to_string(),
            client_id: family.client_id,
            scope: standing.allowed(family.scopes).join(" "),
            exp,
            kind: self.kind_for(&family.resource),
            aud: family.resource,
            hh: family.household_id.map(|h| h.to_string()),
        }))
    }

    /// The authenticated client of a form request and its `token`.
    async fn client_and_token(
        &self,
        headers: &HeaderMap,
        body: Result<Bytes, BytesRejection>,
    ) -> Result<(Client, String), Failure> {
        let form = Form::from_request(headers, &read(body)?)?;
        let client = self.authenticate(headers, &form).await?;
        let token = form.require("token", "token is missing")?.to_owned();
        Ok((client, token))
    }
}

/// `POST /oauth/revoke`: 200 whenever the client authenticated and named a
/// token.
pub(super) async fn revoke(
    State(endpoint): State<TokenEndpoint>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    respond(
        async {
            let (client, token) = endpoint.client_and_token(&headers, body).await?;
            endpoint.revoke_token(&client, &token).await?;
            Ok(json!({}))
        }
        .await,
    )
}

/// `POST /oauth/introspect`.
pub(super) async fn introspect(
    State(endpoint): State<TokenEndpoint>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    respond(
        async {
            let (client, token) = endpoint.client_and_token(&headers, body).await?;
            endpoint.introspect_token(&client, &token).await
        }
        .await,
    )
}
