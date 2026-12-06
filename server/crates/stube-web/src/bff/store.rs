//! `core.web_sessions` (design D16): web sessions behind the
//! `__Host-stube_web` cookie. Only the cookie value's SHA-256 is stored, and
//! refresh tokens are sealed to their session.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::{Digest as _, Sha256};
use stube_db::DbError;
use stube_identity::crypto::fill_random;
use stube_identity::web::WebGrant;
use stube_sdk::{AccountId, HouseholdId};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::BffServices;

/// The web session cookie.
pub(crate) const COOKIE: &str = "__Host-stube_web";
/// A session unused this long ends.
pub(crate) const IDLE: Duration = Duration::days(14);
/// How often use of a session is recorded, sliding its idle deadline.
const TOUCH_EVERY: Duration = Duration::minutes(5);
/// A session ends this long after sign-in, with identity's refresh family.
pub(crate) const ABSOLUTE: Duration = Duration::days(90);
/// The sealing purpose of stored refresh tokens.
const REFRESH_PURPOSE: &str = "stube/web-session/v1";
/// What the CSRF token is the HMAC of.
const CSRF_MESSAGE: &[u8] = b"stube-web-csrf";

/// The store failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum StoreError {
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("no random bytes")]
    Random,
    #[error("could not seal the refresh token")]
    Seal,
}

impl From<sqlx::Error> for StoreError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

fn random32() -> Result<[u8; 32], StoreError> {
    let mut bytes = [0u8; 32];
    fill_random(&mut bytes).map_err(|_| StoreError::Random)?;
    Ok(bytes)
}

fn hash(cookie: &str) -> [u8; 32] {
    Sha256::digest(cookie.as_bytes()).into()
}

/// Stores a web session for the household grant `grant`; returns the cookie
/// value, which is never stored.
pub(crate) async fn create(
    bff: &BffServices,
    grant: &WebGrant,
    user_agent: Option<&str>,
) -> Result<String, StoreError> {
    let id = Uuid::now_v7();
    let cookie = URL_SAFE_NO_PAD.encode(random32()?);
    let csrf_secret = random32()?;
    let refresh = grant
        .refresh_token
        .as_ref()
        .map(|token| {
            bff.sealer
                .seal(REFRESH_PURPOSE, id.as_bytes(), token.expose().as_bytes())
                .map_err(|_| StoreError::Seal)
        })
        .transpose()?;
    let now = stube_identity::clock::Clock::now(&*bff.clock);
    let mut tx = bff.db.instance_tx().await?;
    sqlx::query(
        "INSERT INTO core.web_sessions (id, token_hash, account_id, household_id, \
           refresh_sealed, sid, scopes, auth_time, csrf_secret, created_at, last_seen_at, \
           idle_expires_at, absolute_expires_at, user_agent) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10, $11, $12, $13)",
    )
    .bind(id)
    .bind(hash(&cookie).as_slice())
    .bind(grant.account)
    .bind(grant.household)
    .bind(refresh)
    .bind(grant.sid)
    .bind(&grant.scopes)
    .bind(grant.auth_time)
    .bind(csrf_secret.as_slice())
    .bind(now)
    .bind(now + IDLE)
    .bind(now + ABSOLUTE)
    .bind(user_agent.map(|ua| ua.chars().take(512).collect::<String>()))
    .execute(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(cookie)
}

/// A live web session, as `GET /bff/session` reports it.
#[derive(Debug)]
pub(crate) struct Session {
    pub account: AccountId,
    pub household: Option<HouseholdId>,
    pub display_name: String,
    /// The account's live role in the bound household.
    pub role: String,
    pub scopes: Vec<String>,
    pub csrf_token: String,
    /// When the admin family authenticated, if the session has one.
    pub admin_auth_time: Option<OffsetDateTime>,
    pub has_admin: bool,
    pub idle_expires_at: OffsetDateTime,
}

type Row = (
    Uuid,
    OffsetDateTime,
    OffsetDateTime,
    AccountId,
    Option<HouseholdId>,
    String,
    Option<String>,
    Vec<String>,
    Vec<u8>,
    bool,
    Option<OffsetDateTime>,
    OffsetDateTime,
);

/// The live session behind `cookie`: neither idle nor past its absolute
/// lifetime, of an active account that is still a member of the bound
/// household, with a household family identity has not revoked. Use more
/// than [`TOUCH_EVERY`] after the last recorded one slides the idle deadline,
/// never past the absolute one.
pub(crate) async fn find(bff: &BffServices, cookie: &str) -> Result<Option<Session>, StoreError> {
    let now = stube_identity::clock::Clock::now(&*bff.clock);
    let mut tx = bff.db.instance_tx().await?;
    let row: Option<Row> = sqlx::query_as(
        "SELECT s.id, s.last_seen_at, s.absolute_expires_at, \
           s.account_id, s.household_id, a.display_name, \
           (SELECT m.role FROM core.memberships m \
              WHERE m.account_id = s.account_id AND m.household_id = s.household_id), \
           s.scopes, s.csrf_secret, s.admin_sid IS NOT NULL, s.admin_auth_time, s.idle_expires_at \
         FROM core.web_sessions s JOIN core.accounts a ON a.id = s.account_id \
         WHERE s.token_hash = $1 AND s.idle_expires_at > $2 AND s.absolute_expires_at > $2 \
           AND a.status = 'active' \
           AND NOT EXISTS (SELECT 1 FROM core.refresh_families f \
                            WHERE f.id = s.sid AND f.revoked_at IS NOT NULL)",
    )
    .bind(hash(cookie).as_slice())
    .bind(now)
    .fetch_optional(tx.conn())
    .await?;
    let Some((
        id,
        last_seen_at,
        absolute_expires_at,
        account,
        household,
        display_name,
        role,
        scopes,
        csrf_secret,
        has_admin,
        admin_auth_time,
        idle_expires_at,
    )) = row
    else {
        tx.commit().await?;
        return Ok(None);
    };
    let Some(role) = role else {
        tx.commit().await?;
        return Ok(None);
    };
    let mut idle_expires_at = idle_expires_at;
    if now - last_seen_at >= TOUCH_EVERY {
        idle_expires_at = (now + IDLE).min(absolute_expires_at);
        sqlx::query(
            "UPDATE core.web_sessions SET last_seen_at = $2, idle_expires_at = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .bind(idle_expires_at)
        .execute(tx.conn())
        .await?;
    }
    tx.commit().await?;
    Ok(Some(Session {
        account,
        household,
        display_name,
        role,
        scopes,
        csrf_token: csrf_token(&csrf_secret),
        admin_auth_time,
        has_admin,
        idle_expires_at,
    }))
}

/// `base64url(HMAC-SHA256(csrf_secret, "stube-web-csrf"))`.
pub(crate) fn csrf_token(secret: &[u8]) -> String {
    let mut mac = <Hmac<Sha256>>::new_from_slice(secret)
        .unwrap_or_else(|_| unreachable!("HMAC takes keys of any length"));
    mac.update(CSRF_MESSAGE);
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// Deletes the session behind `cookie`, if any.
pub(crate) async fn delete(bff: &BffServices, cookie: &str) -> Result<(), StoreError> {
    let mut tx = bff.db.instance_tx().await?;
    sqlx::query("DELETE FROM core.web_sessions WHERE token_hash = $1")
        .bind(hash(cookie).as_slice())
        .execute(tx.conn())
        .await?;
    tx.commit().await?;
    Ok(())
}
