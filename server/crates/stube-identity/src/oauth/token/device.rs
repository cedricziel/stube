//! The device authorization grant (RFC 8628): a TV asks for a code, a person
//! answers on their phone, and the TV's next poll gets the tokens.
//!
//! Only first-party clients may use it, for [`DEVICE_SCOPES`] and the names in
//! [`NAME_SCOPES`]: anybody can start a request and send the link to somebody
//! else, so the scopes bound what a wrong answer gives away.

use std::collections::BTreeSet;
use std::fmt;
use std::net::IpAddr;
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
use stube_sdk::{AccountId, HouseholdId, SessionId};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::by_hub::ByHub;
use super::{
    Failure, Form, Grant, Granted, MAX_BODY, TokenEndpoint, internal, invalid_grant, oauth, read,
    standing_since, unauthorized_client,
};
use crate::authn::ip::ClientIpConfig;
use crate::authn::throttle::{Bucket, ThrottleError, ip_key};
use crate::crypto::{OpaqueKind, OpaqueToken, RandomError, fill_random};
use crate::oauth::clients::{Client, ClientError, ClientKind, GRANT_DEVICE_CODE};
use crate::oauth::no_store;
use crate::tokens::jwt::AMR_DEVICE;

/// The libraries a device may open.
pub const DEVICE_SCOPES: [&str; 2] = ["photos:read", "music:read"];
/// What a device may have beside a library, to say whose it shows.
pub const NAME_SCOPES: [&str; 2] = ["openid", "profile"];
/// How long a person has to answer a request.
pub const LIFETIME: Duration = Duration::minutes(10);
/// The seconds between two polls, and what each poll that comes too early adds.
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

/// A person's approval of a request.
#[derive(Debug, Clone, Copy)]
pub struct Approval {
    account: AccountId,
    household: HouseholdId,
    session: SessionId,
    auth_time: OffsetDateTime,
}

impl Approval {
    /// `account` allows the request in `household`, from the browser sign-in
    /// `session` made at `auth_time`.
    #[must_use]
    pub const fn new(
        account: AccountId,
        household: HouseholdId,
        session: SessionId,
        auth_time: OffsetDateTime,
    ) -> Self {
        Self {
            account,
            household,
            session,
            auth_time,
        }
    }
}

/// What became of an approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Decided {
    /// The device's next poll gets its tokens.
    Approved,
    /// The request expired or was answered already.
    Gone,
    /// The person may not use the household, or their sign-in ended.
    NotAllowed,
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
    /// Too many wrong codes, or the count failed.
    #[error(transparent)]
    Throttle(#[from] ThrottleError),
}

impl From<sqlx::Error> for DeviceError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// The requests of devices and the people's answers.
#[derive(Clone)]
pub struct DeviceGrants {
    pub(super) endpoint: TokenEndpoint,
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
        // Hub asks for the codes of these, so no link can.
        if ByHub::of(&client.id).is_some() {
            return Err(unauthorized_client());
        }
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

    /// The address devices reach this server at.
    pub(crate) fn issuer(&self) -> &str {
        &self.endpoint.0.issuer
    }

    /// Whether this instance has the module that `scope` opens.
    pub(super) fn has_module_of(&self, scope: &str) -> bool {
        scope
            .split_once(':')
            .is_some_and(|(module, _)| self.modules.contains(module))
    }

    /// The scopes in `requested`, without those of modules this instance lacks.
    fn scopes(&self, requested: &str) -> Result<Vec<String>, Failure> {
        let requested: BTreeSet<&str> = requested.split(' ').filter(|s| !s.is_empty()).collect();
        let known = |s: &&str| DEVICE_SCOPES.contains(s) || NAME_SCOPES.contains(s);
        if !requested.iter().all(known) {
            return Err(oauth("invalid_scope", "a device may not have this scope"));
        }
        let mut scopes: Vec<String> = DEVICE_SCOPES
            .into_iter()
            .filter(|s| requested.contains(s))
            .filter(|s| self.has_module_of(s))
            .map(str::to_owned)
            .collect();
        if scopes.is_empty() {
            return Err(oauth("invalid_scope", "the request names no usable scope"));
        }
        let names = NAME_SCOPES.into_iter().filter(|s| requested.contains(s));
        scopes.extend(names.map(str::to_owned));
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

    /// [`Self::find`] for what a person in the browser session `session` at
    /// `ip` typed. Only a code that names no request stays counted.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Throttle`] after 10 wrong codes in 15 minutes from the
    /// session or the address, or another [`DeviceError`].
    pub async fn look_up(
        &self,
        typed: &str,
        session: SessionId,
        ip: IpAddr,
    ) -> Result<Option<(UserCode, DeviceRequest)>, DeviceError> {
        let inner = &self.endpoint.0;
        let now = inner.clock.now();
        // Counted first, so that attempts at the same time cannot pass the limit.
        let by_ip = inner
            .throttle
            .reserve(Bucket::DeviceIp, &ip_key(ip), now)
            .await?;
        let by_session = match inner
            .throttle
            .reserve(Bucket::DeviceSession, &session.to_string(), now)
            .await
        {
            Ok(reservation) => reservation,
            Err(error) => {
                inner.throttle.release(by_ip).await?;
                return Err(error.into());
            }
        };
        let Some(code) = UserCode::parse(typed) else {
            return Ok(None);
        };
        let Some(request) = self.find(&code).await? else {
            return Ok(None);
        };
        inner.throttle.release(by_ip).await?;
        inner.throttle.release(by_session).await?;
        Ok(Some((code, request)))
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

    /// Records that the person allowed the request `id`. The device gets its tokens
    /// when it polls, if the person may still use the household then.
    ///
    /// # Errors
    ///
    /// [`DeviceError`].
    pub async fn approve(&self, id: &[u8], approval: &Approval) -> Result<Decided, DeviceError> {
        let (account, household) = (approval.account, Some(approval.household));
        let mut tx = self.endpoint.0.db.instance_tx().await?;
        // Held until the approval is stored, so ending the sign-in waits for it
        // and ends it too.
        let signed_in: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM core.sessions WHERE id = $1 AND account_id = $2 FOR KEY SHARE",
        )
        .bind(approval.session)
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
        let standing =
            standing_since(&mut tx, account, household, Some(approval.auth_time)).await?;
        if signed_in.is_none() || standing.is_none() {
            return Ok(Decided::NotAllowed);
        }
        let updated = sqlx::query(
            "UPDATE core.device_authorizations \
             SET status = 'approved', account_id = $2, household_id = $3, auth_time = $4 \
             WHERE device_code_hash = $1 AND status = 'pending' AND expires_at > $5",
        )
        .bind(id)
        .bind(account)
        .bind(household)
        .bind(approval.auth_time)
        .bind(self.endpoint.0.clock.now())
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(if updated.rows_affected() == 1 {
            Decided::Approved
        } else {
            Decided::Gone
        })
    }

    /// Records that the person refused the request `id`; `false` when it expired or
    /// was answered already.
    ///
    /// # Errors
    ///
    /// [`DeviceError`].
    pub async fn deny(&self, id: &[u8]) -> Result<bool, DeviceError> {
        let mut tx = self.endpoint.0.db.instance_tx().await?;
        let updated = sqlx::query(
            "UPDATE core.device_authorizations SET status = 'denied' \
             WHERE device_code_hash = $1 AND status = 'pending' AND expires_at > $2",
        )
        .bind(id)
        .bind(self.endpoint.0.clock.now())
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(updated.rows_affected() == 1)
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

#[derive(sqlx::FromRow)]
struct Polled {
    status: String,
    scopes: Vec<String>,
    resource: String,
    interval_s: i32,
    last_poll_at: Option<OffsetDateTime>,
    expires_at: OffsetDateTime,
    account_id: Option<AccountId>,
    household_id: Option<HouseholdId>,
    auth_time: Option<OffsetDateTime>,
}

impl TokenEndpoint {
    /// Answers a poll of `client` with the device code `presented`.
    pub(super) async fn device_grant(
        &self,
        client: &Client,
        presented: &str,
    ) -> Result<Granted, Failure> {
        may_ask(client)?;
        if let Some(by_hub) = ByHub::of(&client.id) {
            return self.by_hub_grant(by_hub, client, presented).await;
        }
        let not_valid = || invalid_grant("the device code is not valid");
        let code = OpaqueToken::parse(OpaqueKind::Bare, presented).ok_or_else(not_valid)?;
        let id = code.hash();
        let mut tx = self.0.db.instance_tx().await?;
        // Of two polls the second waits here and then finds the code used.
        let row: Option<Polled> = sqlx::query_as(
            "SELECT status, scopes, resource, interval_s, last_poll_at, expires_at, account_id, \
               household_id, auth_time \
             FROM core.device_authorizations \
             WHERE device_code_hash = $1 AND client_id = $2 FOR UPDATE",
        )
        .bind(id.as_bytes().as_slice())
        .bind(&client.id)
        .fetch_optional(tx.conn())
        .await?;
        let row = row
            .filter(|row| row.status != "consumed")
            .ok_or_else(not_valid)?;
        let now = self.0.clock.now();
        if row.expires_at <= now {
            return Err(oauth("expired_token", "nobody answered in time"));
        }
        if row.status == "denied" {
            return Err(oauth("access_denied", "the person refused"));
        }
        let (Some(account), Some(auth_time)) = (row.account_id, row.auth_time) else {
            let early = row
                .last_poll_at
                .is_some_and(|last| now - last < Duration::seconds(i64::from(row.interval_s)));
            sqlx::query(
                "UPDATE core.device_authorizations \
                 SET last_poll_at = $2, interval_s = interval_s + $3 WHERE device_code_hash = $1",
            )
            .bind(id.as_bytes().as_slice())
            .bind(now)
            .bind(if early { INTERVAL_S } else { 0 })
            .execute(tx.conn())
            .await?;
            tx.commit().await?;
            return Err(if early {
                oauth("slow_down", "wait 5 seconds longer between polls")
            } else {
                oauth("authorization_pending", "nobody has answered yet")
            });
        };
        sqlx::query(
            "UPDATE core.device_authorizations SET status = 'consumed' WHERE device_code_hash = $1",
        )
        .bind(id.as_bytes().as_slice())
        .execute(tx.conn())
        .await?;
        let standing = standing_since(&mut tx, account, row.household_id, Some(auth_time)).await?;
        let Some(standing) = standing else {
            tx.commit().await?;
            return Err(invalid_grant("the account may no longer use this grant"));
        };
        let grant = Grant {
            account,
            household: row.household_id,
            resource: row.resource,
            scopes: row.scopes,
            auth_time,
            amr: vec![AMR_DEVICE.to_owned()],
            nonce: None,
        };
        let issued = grant
            .begin(&mut tx, client, Uuid::now_v7(), standing, now)
            .await?;
        let granted = self.sign_tokens(&mut tx, client, issued, true).await?;
        tx.commit().await?;
        tracing::info!(client = %client.id, sid = %granted.issued.family, "a device signed in");
        Ok(granted)
    }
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
