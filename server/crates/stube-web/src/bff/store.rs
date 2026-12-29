//! `core.web_sessions` (design D16): web sessions behind the
//! `__Host-stube_web` cookie. Only the cookie value's SHA-256 is stored, and
//! refresh tokens are sealed to their session.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::{Digest as _, Sha256};
use stube_db::{DbError, InstanceTx};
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
/// The sealing purpose of stored admin-family refresh tokens, so that neither
/// column's token opens as the other's.
const ADMIN_REFRESH_PURPOSE: &str = "stube/web-session/admin/v1";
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
    #[error("a stored refresh token does not open")]
    Open,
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

/// The SHA-256 of `cookie`, base64url, as a sign-in flow names its session.
pub(crate) fn cookie_hash(cookie: &str) -> String {
    URL_SAFE_NO_PAD.encode(hash(cookie))
}

/// Stores a web session for the household grant `grant`; returns its id and
/// the cookie value, which is never stored.
pub(crate) async fn create(
    bff: &BffServices,
    grant: &WebGrant,
    user_agent: Option<&str>,
) -> Result<(Uuid, String), StoreError> {
    let id = Uuid::now_v7();
    let cookie = URL_SAFE_NO_PAD.encode(random32()?);
    let csrf_secret = random32()?;
    let refresh = grant
        .refresh_token
        .as_ref()
        .map(|token| {
            bff.sealer
                .seal(
                    Family::Household.purpose(),
                    id.as_bytes(),
                    token.expose().as_bytes(),
                )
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
    Ok((id, cookie))
}

/// A live web session, as `GET /bff/session` reports it.
#[derive(Debug)]
pub(crate) struct Session {
    pub id: Uuid,
    pub account: AccountId,
    pub household: Option<HouseholdId>,
    pub display_name: String,
    /// The language the person chose, if any.
    pub language: Option<String>,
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
    find_hashed(bff, &hash(cookie)).await
}

/// [`find`] for the cookie whose SHA-256 is `token_hash`.
pub(crate) async fn find_hashed(
    bff: &BffServices,
    token_hash: &[u8],
) -> Result<Option<Session>, StoreError> {
    let now = stube_identity::clock::Clock::now(&*bff.clock);
    let mut tx = bff.db.instance_tx().await?;
    let row: Option<Row> = sqlx::query_as(
        "SELECT s.id, s.last_seen_at, s.absolute_expires_at, \
           s.account_id, s.household_id, a.display_name, a.language, \
           (SELECT m.role FROM core.memberships m \
              WHERE m.account_id = s.account_id AND m.household_id = s.household_id), \
           s.scopes, s.csrf_secret, s.admin_sid IS NOT NULL, s.admin_auth_time, s.idle_expires_at \
         FROM core.web_sessions s JOIN core.accounts a ON a.id = s.account_id \
         WHERE s.token_hash = $1 AND s.idle_expires_at > $2 AND s.absolute_expires_at > $2 \
           AND a.status = 'active' \
           AND NOT EXISTS (SELECT 1 FROM core.refresh_families f \
                            WHERE f.id = s.sid AND f.revoked_at IS NOT NULL)",
    )
    .bind(token_hash)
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
        language,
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
    let idle_expires_at = touch(
        &mut tx,
        id,
        now,
        (last_seen_at, idle_expires_at, absolute_expires_at),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(Session {
        id,
        account,
        household,
        display_name,
        language,
        role,
        scopes,
        csrf_token: csrf_token(&csrf_secret),
        admin_auth_time,
        has_admin,
        idle_expires_at,
    }))
}

/// Records use of session `id` at `now` if more than [`TOUCH_EVERY`] passed
/// since the recorded one, sliding the idle deadline but never past the
/// absolute one; returns the idle deadline.
async fn touch(
    tx: &mut InstanceTx,
    id: Uuid,
    now: OffsetDateTime,
    (last_seen_at, idle_expires_at, absolute_expires_at): (
        OffsetDateTime,
        OffsetDateTime,
        OffsetDateTime,
    ),
) -> Result<OffsetDateTime, StoreError> {
    if now - last_seen_at < TOUCH_EVERY {
        return Ok(idle_expires_at);
    }
    let idle_expires_at = (now + IDLE).min(absolute_expires_at);
    sqlx::query(
        "UPDATE core.web_sessions SET last_seen_at = $2, idle_expires_at = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(now)
    .bind(idle_expires_at)
    .execute(tx.conn())
    .await?;
    Ok(idle_expires_at)
}

/// A token family of a web session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Family {
    /// The household family, which every session has.
    Household,
    /// The instance-admin family, after an admin sign-in.
    Admin,
}

impl Family {
    fn purpose(self) -> &'static str {
        match self {
            Self::Household => REFRESH_PURPOSE,
            Self::Admin => ADMIN_REFRESH_PURPOSE,
        }
    }
}

/// A web session as an API request uses it.
#[derive(Debug)]
pub(crate) struct ApiSession {
    pub id: Uuid,
    /// The household family.
    pub sid: Option<Uuid>,
    /// The admin family, if the session has one.
    pub admin_sid: Option<Uuid>,
    pub csrf_token: String,
}

type ApiRow = (
    Uuid,
    OffsetDateTime,
    OffsetDateTime,
    OffsetDateTime,
    Vec<u8>,
    Option<Uuid>,
    Option<Uuid>,
);

/// The session behind `cookie` for an API request, recording its use as
/// [`find`] does. A session past its idle or absolute expiry is deleted.
/// Whether its account and families are still good is for identity to say,
/// at the next refresh and when verifying the access token.
pub(crate) async fn for_api(
    bff: &BffServices,
    cookie: &str,
) -> Result<Option<ApiSession>, StoreError> {
    let now = stube_identity::clock::Clock::now(&*bff.clock);
    let mut tx = bff.db.instance_tx().await?;
    let row: Option<ApiRow> = sqlx::query_as(
        "SELECT id, last_seen_at, idle_expires_at, absolute_expires_at, csrf_secret, \
               sid, admin_sid \
             FROM core.web_sessions WHERE token_hash = $1",
    )
    .bind(hash(cookie).as_slice())
    .fetch_optional(tx.conn())
    .await?;
    let Some((id, last_seen_at, idle_expires_at, absolute_expires_at, csrf_secret, sid, admin_sid)) =
        row
    else {
        tx.commit().await?;
        return Ok(None);
    };
    if idle_expires_at <= now || absolute_expires_at <= now {
        delete_id(&mut tx, id).await?;
        tx.commit().await?;
        return Ok(None);
    }
    touch(
        &mut tx,
        id,
        now,
        (last_seen_at, idle_expires_at, absolute_expires_at),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(ApiSession {
        id,
        sid,
        admin_sid,
        csrf_token: csrf_token(&csrf_secret),
    }))
}

/// Locks session `id`'s row until `tx` ends and opens `family`'s refresh
/// token; `None` when the session or the family is gone.
pub(crate) async fn lock_refresh(
    bff: &BffServices,
    tx: &mut InstanceTx,
    id: Uuid,
    family: Family,
) -> Result<Option<zeroize::Zeroizing<String>>, StoreError> {
    let query = match family {
        Family::Household => {
            "SELECT refresh_sealed FROM core.web_sessions WHERE id = $1 FOR UPDATE"
        }
        Family::Admin => {
            "SELECT admin_refresh_sealed FROM core.web_sessions WHERE id = $1 FOR UPDATE"
        }
    };
    let sealed: Option<Option<Vec<u8>>> = sqlx::query_scalar(query)
        .bind(id)
        .fetch_optional(tx.conn())
        .await?;
    let Some(sealed) = sealed.flatten() else {
        return Ok(None);
    };
    let opened = bff
        .sealer
        .open(family.purpose(), id.as_bytes(), &sealed)
        .map_err(|_| StoreError::Open)?;
    String::from_utf8(opened)
        .map(|token| Some(zeroize::Zeroizing::new(token)))
        .map_err(|_| StoreError::Open)
}

/// Stores `family`'s rotated refresh token `token` of session `id`.
pub(crate) async fn store_refresh(
    bff: &BffServices,
    tx: &mut InstanceTx,
    id: Uuid,
    family: Family,
    token: &str,
) -> Result<(), StoreError> {
    let sealed = bff
        .sealer
        .seal(family.purpose(), id.as_bytes(), token.as_bytes())
        .map_err(|_| StoreError::Seal)?;
    let query = match family {
        Family::Household => "UPDATE core.web_sessions SET refresh_sealed = $2 WHERE id = $1",
        Family::Admin => "UPDATE core.web_sessions SET admin_refresh_sealed = $2 WHERE id = $1",
    };
    sqlx::query(query)
        .bind(id)
        .bind(sealed)
        .execute(tx.conn())
        .await?;
    Ok(())
}

/// Puts `grant`'s family, whose refresh token is `refresh`, in place of
/// `family` of session `id`, under a lock on its row; returns the refresh token of the family it replaces, if
/// that opens, or `None` (outer) when the session is gone. Replacing the
/// household family also replaces the session's scopes.
pub(crate) async fn replace_family(
    bff: &BffServices,
    id: Uuid,
    family: Family,
    grant: &WebGrant,
    refresh: &str,
) -> Result<Option<Option<zeroize::Zeroizing<String>>>, StoreError> {
    let sealed = bff
        .sealer
        .seal(family.purpose(), id.as_bytes(), refresh.as_bytes())
        .map_err(|_| StoreError::Seal)?;
    let mut tx = bff.db.instance_tx().await?;
    let old = match lock_refresh(bff, &mut tx, id, family).await {
        Ok(old) => old,
        Err(StoreError::Open) => None,
        Err(error) => return Err(error),
    };
    let query = match family {
        Family::Household => {
            "UPDATE core.web_sessions SET refresh_sealed = $2, sid = $3, auth_time = $4, \
               scopes = $5 WHERE id = $1"
        }
        Family::Admin => {
            "UPDATE core.web_sessions SET admin_refresh_sealed = $2, admin_sid = $3, \
               admin_auth_time = $4 WHERE id = $1"
        }
    };
    let mut update = sqlx::query(query)
        .bind(id)
        .bind(sealed)
        .bind(grant.sid)
        .bind(grant.auth_time);
    if family == Family::Household {
        update = update.bind(&grant.scopes);
    }
    let replaced = update.execute(tx.conn()).await?.rows_affected() == 1;
    tx.commit().await?;
    Ok(replaced.then_some(old))
}

/// Ends `family` of session `id`, whose refresh identity refused: the
/// session, for the household family; the admin columns, for the admin one.
pub(crate) async fn drop_family(
    tx: &mut InstanceTx,
    id: Uuid,
    family: Family,
) -> Result<(), StoreError> {
    match family {
        Family::Household => delete_id(tx, id).await,
        Family::Admin => {
            sqlx::query(
                "UPDATE core.web_sessions SET admin_refresh_sealed = NULL, admin_sid = NULL, \
                   admin_auth_time = NULL WHERE id = $1",
            )
            .bind(id)
            .execute(tx.conn())
            .await?;
            Ok(())
        }
    }
}

pub(crate) async fn delete_id(tx: &mut InstanceTx, id: Uuid) -> Result<(), StoreError> {
    sqlx::query("DELETE FROM core.web_sessions WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await?;
    Ok(())
}

/// `base64url(HMAC-SHA256(csrf_secret, "stube-web-csrf"))`.
pub(crate) fn csrf_token(secret: &[u8]) -> String {
    let mut mac = <Hmac<Sha256>>::new_from_slice(secret)
        .unwrap_or_else(|_| unreachable!("HMAC takes keys of any length"));
    mac.update(CSRF_MESSAGE);
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// Locks a live session behind `cookie` until `tx` ends and returns its id,
/// bound household and CSRF token; `None` without one, or when it is past its
/// idle or absolute lifetime.
pub(crate) async fn lock_for_switch(
    tx: &mut InstanceTx,
    cookie: &str,
    now: OffsetDateTime,
) -> Result<Option<(Uuid, Option<HouseholdId>, String)>, StoreError> {
    let row: Option<(Uuid, Option<HouseholdId>, Vec<u8>)> = sqlx::query_as(
        "SELECT id, household_id, csrf_secret FROM core.web_sessions \
         WHERE token_hash = $1 AND idle_expires_at > $2 AND absolute_expires_at > $2 \
         FOR UPDATE",
    )
    .bind(hash(cookie).as_slice())
    .bind(now)
    .fetch_optional(tx.conn())
    .await?;
    Ok(row.map(|(id, household, secret)| (id, household, csrf_token(&secret))))
}

/// Rebinds session `id` to `household`: its stored refresh token is `refresh`,
/// the family keeps its id, and `scopes` follow the account's role there.
pub(crate) async fn bind_household(
    bff: &BffServices,
    tx: &mut InstanceTx,
    id: Uuid,
    household: HouseholdId,
    refresh: &str,
    scopes: &[String],
) -> Result<(), StoreError> {
    let sealed = bff
        .sealer
        .seal(
            Family::Household.purpose(),
            id.as_bytes(),
            refresh.as_bytes(),
        )
        .map_err(|_| StoreError::Seal)?;
    sqlx::query(
        "UPDATE core.web_sessions SET household_id = $2, refresh_sealed = $3, scopes = $4 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(household)
    .bind(sealed)
    .bind(scopes)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Locks the session behind `cookie` until `tx` ends, expired or not, and
/// returns its id and CSRF token; `None` without one.
pub(crate) async fn lock_for_logout(
    tx: &mut InstanceTx,
    cookie: &str,
) -> Result<Option<(Uuid, String)>, StoreError> {
    let row: Option<(Uuid, Vec<u8>)> = sqlx::query_as(
        "SELECT id, csrf_secret FROM core.web_sessions WHERE token_hash = $1 FOR UPDATE",
    )
    .bind(hash(cookie).as_slice())
    .fetch_optional(tx.conn())
    .await?;
    Ok(row.map(|(id, secret)| (id, csrf_token(&secret))))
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
