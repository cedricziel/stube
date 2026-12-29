//! The device authorization grant (RFC 8628): a TV asks for a code, a person
//! answers on their phone, and the TV's next poll gets the tokens.
//!
//! Only first-party clients may use it, for [`DEVICE_SCOPES`]: anybody can
//! start a request and send the link to somebody else, so the scopes bound
//! what a wrong answer gives away.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use http::{Extensions, HeaderMap, StatusCode};
use serde_json::json;
use stube_db::DbError;
use stube_sdk::sealer::Sealer;
use time::Duration;
use zeroize::Zeroizing;

use super::{Failure, Form, MAX_BODY, TokenEndpoint, internal, oauth, read, unauthorized_client};
use crate::authn::ip::ClientIpConfig;
use crate::authn::throttle::{Bucket, ip_key};
use crate::crypto::{OpaqueKind, OpaqueToken, RandomError, fill_random};
use crate::oauth::clients::{Client, ClientError, ClientKind, GRANT_DEVICE_CODE};
use crate::oauth::no_store;

/// All a device may ever get.
pub const DEVICE_SCOPES: [&str; 2] = ["photos:read", "music:read"];
/// How long a person has to answer a request.
pub const LIFETIME: Duration = Duration::minutes(10);
/// The seconds between two polls.
const INTERVAL_S: i32 = 5;
/// The letters of a user code: no vowels, so no words, and none that look alike
/// (RFC 8628 §6.1).
const ALPHABET: &[u8; 20] = b"BCDFGHJKLMNPQRSTVWXZ";
const USER_CODE_LEN: usize = 8;
/// `Sealer` purpose of the stored user codes. A plain hash of so few letters
/// could be searched.
const USER_CODE_PURPOSE: &str = "identity/device-user-code/v1";

/// The short code a person compares.
#[derive(Clone)]
pub struct UserCode(Zeroizing<String>);

impl fmt::Debug for UserCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("UserCode(..)")
    }
}

impl UserCode {
    fn generate() -> Result<Self, RandomError> {
        let mut code = Zeroizing::new(String::with_capacity(USER_CODE_LEN));
        while code.len() < USER_CODE_LEN {
            let mut byte = [0u8];
            fill_random(&mut byte)?;
            // The bytes past the last whole round would favour some letters.
            if byte[0] < 240 {
                code.push(char::from(ALPHABET[usize::from(byte[0]) % ALPHABET.len()]));
            }
        }
        Ok(Self(code))
    }

    /// The code a person typed, whatever its case, spaces and hyphens.
    #[must_use]
    pub fn parse(typed: &str) -> Option<Self> {
        let mut code = Zeroizing::new(String::with_capacity(USER_CODE_LEN));
        for c in typed.chars().filter(|c| *c != '-' && !c.is_whitespace()) {
            let c = c.to_ascii_uppercase();
            if code.len() == USER_CODE_LEN || !ALPHABET.iter().any(|a| char::from(*a) == c) {
                return None;
            }
            code.push(c);
        }
        (code.len() == USER_CODE_LEN).then_some(Self(code))
    }

    /// The code as people see it: `XXXX-XXXX`.
    #[must_use]
    pub fn display(&self) -> String {
        let (left, right) = self.0.split_at(USER_CODE_LEN / 2);
        format!("{left}-{right}")
    }
}

/// A request that waits for a person's answer.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DeviceRequest {
    /// Names the request; the hash of its device code.
    pub id: Vec<u8>,
    /// The app that asks.
    pub client: Client,
    /// What it asks for.
    pub scopes: Vec<String>,
}

/// A device request could not be read or answered.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DeviceError {
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
    /// The client registry failed.
    #[error(transparent)]
    Client(#[from] ClientError),
}

impl From<sqlx::Error> for DeviceError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// The requests of devices and the people's answers.
#[derive(Clone)]
pub struct DeviceGrants {
    endpoint: TokenEndpoint,
    modules: BTreeSet<String>,
    sealer: Arc<dyn Sealer>,
}

impl fmt::Debug for DeviceGrants {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceGrants").finish_non_exhaustive()
    }
}

#[derive(Clone)]
struct Endpoint {
    grants: DeviceGrants,
    client_ip: Arc<ClientIpConfig>,
}

impl DeviceGrants {
    /// Requests polled at `endpoint`, on an instance with `modules`.
    #[must_use]
    pub fn new(
        endpoint: TokenEndpoint,
        modules: BTreeSet<String>,
        sealer: Arc<dyn Sealer>,
    ) -> Self {
        Self {
            endpoint,
            modules,
            sealer,
        }
    }

    /// `POST /oauth/device_authorization`.
    pub fn router(self, client_ip: ClientIpConfig) -> Router {
        Router::new()
            .route("/oauth/device_authorization", post(authorize))
            .layer(DefaultBodyLimit::max(MAX_BODY))
            .with_state(Endpoint {
                grants: self,
                client_ip: Arc::new(client_ip),
            })
    }

    /// Stores the request in `form` and answers with its two codes.
    async fn begin(&self, headers: &HeaderMap, form: &Form) -> Result<Response, Failure> {
        let client = self.endpoint.authenticate(headers, form).await?;
        may_ask(&client)?;
        let resource = self.endpoint.api_resource();
        if form.get("resource")?.is_some_and(|r| r != resource) {
            return Err(oauth("invalid_target", "a device may only use the API"));
        }
        let scopes = self.scopes(form.get("scope")?.unwrap_or_default())?;
        let device_code = OpaqueToken::generate(OpaqueKind::Bare).map_err(|e| internal(&e))?;
        let user_code = self.store(&client, &device_code, &scopes, resource).await?;
        let page = format!("{}/device", self.endpoint.0.issuer);
        Ok(no_store(
            StatusCode::OK,
            &json!({
                "device_code": device_code.expose(),
                "user_code": user_code.display(),
                "verification_uri": page,
                "verification_uri_complete": format!("{page}?user_code={}", user_code.display()),
                "expires_in": LIFETIME.whole_seconds(),
                "interval": INTERVAL_S,
            }),
        ))
    }

    /// The scopes in `requested`, without those of modules this instance lacks.
    fn scopes(&self, requested: &str) -> Result<Vec<String>, Failure> {
        let requested: BTreeSet<&str> = requested.split(' ').filter(|s| !s.is_empty()).collect();
        if !requested.iter().all(|s| DEVICE_SCOPES.contains(s)) {
            return Err(oauth("invalid_scope", "a device may not have this scope"));
        }
        let scopes: Vec<String> = DEVICE_SCOPES
            .into_iter()
            .filter(|s| requested.contains(s))
            .filter(|s| {
                s.split_once(':')
                    .is_some_and(|(module, _)| self.modules.contains(module))
            })
            .map(str::to_owned)
            .collect();
        if scopes.is_empty() {
            return Err(oauth("invalid_scope", "the request names no usable scope"));
        }
        Ok(scopes)
    }

    async fn store(
        &self,
        client: &Client,
        device_code: &OpaqueToken,
        scopes: &[String],
        resource: &str,
    ) -> Result<UserCode, Failure> {
        let expires_at = self.endpoint.0.clock.now() + LIFETIME;
        let mut tx = self.endpoint.0.db.instance_tx().await?;
        // A code that waits already is drawn again; twice in a row means the
        // random numbers are broken.
        for _ in 0..2 {
            let user_code = UserCode::generate().map_err(|e| internal(&e))?;
            let stored = sqlx::query(
                "INSERT INTO core.device_authorizations (device_code_hash, user_code, client_id, \
                   scopes, resource, interval_s, expires_at, status) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending') \
                 ON CONFLICT (user_code) DO NOTHING",
            )
            .bind(device_code.hash().as_bytes().as_slice())
            .bind(self.hash(&user_code))
            .bind(&client.id)
            .bind(scopes)
            .bind(resource)
            .bind(INTERVAL_S)
            .bind(expires_at)
            .execute(tx.conn())
            .await?;
            if stored.rows_affected() == 1 {
                tx.commit().await?;
                return Ok(user_code);
            }
        }
        Err(internal(&"no free user code was drawn"))
    }

    /// What the `user_code` column holds for `code`.
    fn hash(&self, code: &UserCode) -> String {
        let key = self.sealer.derive(USER_CODE_PURPOSE, b"");
        URL_SAFE_NO_PAD.encode(key.mac(code.0.as_bytes()))
    }

    /// The request `code` names while it waits for an answer.
    ///
    /// # Errors
    ///
    /// [`DeviceError`].
    pub async fn find(&self, code: &UserCode) -> Result<Option<DeviceRequest>, DeviceError> {
        let mut tx = self.endpoint.0.db.instance_tx().await?;
        let row: Option<(Vec<u8>, String, Vec<String>)> = sqlx::query_as(
            "SELECT device_code_hash, client_id, scopes FROM core.device_authorizations \
             WHERE user_code = $1 AND status = 'pending' AND expires_at > $2",
        )
        .bind(self.hash(code))
        .bind(self.endpoint.0.clock.now())
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        let Some((id, client, scopes)) = row else {
            return Ok(None);
        };
        let client = self.endpoint.0.clients.get(&client).await?;
        Ok(client.map(|client| DeviceRequest { id, client, scopes }))
    }

    /// Deletes the requests that expired at least [`LIFETIME`] ago, so a device
    /// that still polls learns that its code expired; returns how many.
    ///
    /// # Errors
    ///
    /// [`DbError`].
    pub async fn sweep(&self) -> Result<u64, DbError> {
        let mut tx = self.endpoint.0.db.instance_tx().await?;
        let deleted = sqlx::query("DELETE FROM core.device_authorizations WHERE expires_at <= $1")
            .bind(self.endpoint.0.clock.now() - LIFETIME)
            .execute(tx.conn())
            .await
            .map_err(DbError::Sqlx)?
            .rows_affected();
        tx.commit().await?;
        Ok(deleted)
    }
}

/// `unauthorized_client` unless `client` may sign in with a device code.
fn may_ask(client: &Client) -> Result<(), Failure> {
    if client.kind == ClientKind::FirstParty && client.may_use(GRANT_DEVICE_CODE) {
        Ok(())
    } else {
        Err(unauthorized_client())
    }
}

async fn authorize(
    State(endpoint): State<Endpoint>,
    extensions: Extensions,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let answer = async {
        let Some(ip) = endpoint.client_ip.resolve(&extensions, &headers) else {
            return Err(internal(&"the client address is unknown"));
        };
        // Counted before anything is evaluated, failures included.
        let inner = &endpoint.grants.endpoint.0;
        let _counted = inner
            .throttle
            .reserve(Bucket::DeviceStartIp, &ip_key(ip), inner.clock.now())
            .await?;
        let form = Form::from_request(&headers, &read(body)?)?;
        endpoint.grants.begin(&headers, &form).await
    };
    answer.await.unwrap_or_else(IntoResponse::into_response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_code_uses_restricted_alphabet() {
        for _ in 0..200 {
            let code = UserCode::generate().unwrap();
            let shown = code.display();
            assert_eq!(shown.len(), 9);
            assert_eq!(shown.as_bytes()[4], b'-');
            assert!(code.0.bytes().all(|b| ALPHABET.contains(&b)), "{shown}");
            assert_eq!(*UserCode::parse(&shown).unwrap().0, *code.0);
        }
    }
}
