//! Browser sessions of the server-rendered pages (the `authentication`
//! spec): a `__Host-stube_session` cookie holding 256 random bits, of which
//! only the SHA-256 hash is stored. A session ends after 7 days without
//! use or 30 days after sign-in, and only for an active person account.
//! Sessions authenticate the pages only, never `/api` or `/mcp`.

use std::net::IpAddr;
use std::sync::Arc;

use http::HeaderValue;
use stube_db::{Db, DbError};
use stube_sdk::{AccountId, SessionId};
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

use crate::accounts::Language;
use crate::clock::Clock;
use crate::crypto::{OpaqueKind, OpaqueToken, RandomError, fill_random};

/// The session cookie's name; the `__Host-` prefix makes browsers require
/// `Secure`, `Path=/` and no `Domain`.
pub const SESSION_COOKIE: &str = "__Host-stube_session";
/// A session ends after this long without use.
pub const IDLE_TIMEOUT: Duration = Duration::days(7);
/// A session ends this long after sign-in, used or not.
pub const ABSOLUTE_TIMEOUT: Duration = Duration::days(30);
/// `last_seen_at` is written at most this often.
const TOUCH_INTERVAL: Duration = Duration::minutes(1);
/// How long a pending authorization request is kept.
pub const PENDING_LIFETIME: Duration = Duration::minutes(10);
/// Most pending authorization requests a session keeps.
pub const MAX_PENDING: usize = 5;
/// Longest stored `User-Agent`, in bytes.
const MAX_USER_AGENT: usize = 512;

/// How the session's account authenticated (the `amr` claim values of
/// `OpenID` Connect).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Amr {
    /// A passkey (hardware-protected key).
    Hwk,
    /// A password.
    Pwd,
    /// A one-time password (TOTP).
    Otp,
    /// An upstream identity provider.
    Fed,
    /// A recovery code or link.
    Rec,
}

impl Amr {
    /// The `amr` claim value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hwk => "hwk",
            Self::Pwd => "pwd",
            Self::Otp => "otp",
            Self::Fed => "fed",
            Self::Rec => "rec",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "hwk" => Self::Hwk,
            "pwd" => Self::Pwd,
            "otp" => Self::Otp,
            "fed" => Self::Fed,
            "rec" => Self::Rec,
            _ => return None,
        })
    }
}

/// An entry kept with a session, as [`Sessions::take_pending`] returns it.
#[derive(Debug, Clone)]
pub struct Pending {
    /// The kept value.
    pub value: serde_json::Value,
    /// When it was first kept (Unix seconds); its expiry follows.
    at: i64,
}

/// A session to create after a successful sign-in.
#[derive(Debug, Clone)]
pub struct NewSession {
    /// The signed-in account.
    pub account: AccountId,
    /// Whether the session reaches only `/account/security` (recovery).
    pub restricted: bool,
    /// How the account authenticated.
    pub amr: Vec<Amr>,
    /// When it authenticated.
    pub auth_time: OffsetDateTime,
    /// The client IP.
    pub ip: Option<IpAddr>,
    /// The client's `User-Agent`.
    pub user_agent: Option<String>,
}

/// A live browser session. Deliberately not `PartialEq`: it carries the
/// CSRF secret.
#[derive(Clone)]
#[non_exhaustive]
pub struct Session {
    /// The session's ID.
    pub id: SessionId,
    /// The signed-in account.
    pub account: AccountId,
    /// Whether the session reaches only `/account/security`.
    pub restricted: bool,
    /// How the account authenticated.
    pub amr: Vec<Amr>,
    /// When it last authenticated.
    pub auth_time: OffsetDateTime,
    /// When the session began.
    pub created_at: OffsetDateTime,
    csrf_secret: Zeroizing<Vec<u8>>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("id", &self.id)
            .field("account", &self.account)
            .field("restricted", &self.restricted)
            .finish_non_exhaustive()
    }
}

impl Session {
    /// The per-session secret the pages derive CSRF tokens from.
    #[must_use]
    pub fn csrf_secret(&self) -> &[u8] {
        &self.csrf_secret
    }
}

/// A session operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SessionError {
    /// The operating system's random number generator failed.
    #[error(transparent)]
    Random(#[from] RandomError),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for SessionError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

type SessionRow = (
    SessionId,
    AccountId,
    bool,
    Vec<String>,
    OffsetDateTime,
    Vec<u8>,
    OffsetDateTime,
    OffsetDateTime,
);

/// Browser sessions.
#[derive(Debug, Clone)]
pub struct Sessions {
    db: Db,
    clock: Arc<dyn Clock>,
}

impl Sessions {
    /// Sessions stored in `db`.
    #[must_use]
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    /// Starts a session and returns its cookie value (shown to the browser
    /// only) and the session.
    ///
    /// # Errors
    ///
    /// [`SessionError`].
    pub async fn create(&self, new: NewSession) -> Result<(OpaqueToken, Session), SessionError> {
        let token = OpaqueToken::generate(OpaqueKind::Bare)?;
        let mut csrf_secret = Zeroizing::new(vec![0u8; 32]);
        fill_random(&mut csrf_secret)?;
        let now = self.clock.now();
        let id = SessionId::new();
        let amr: Vec<&str> = new.amr.iter().map(|a| a.as_str()).collect();
        let user_agent = new.user_agent.map(|mut ua| {
            let mut end = ua.len().min(MAX_USER_AGENT);
            while !ua.is_char_boundary(end) {
                end -= 1;
            }
            ua.truncate(end);
            ua
        });
        let mut tx = self.db.instance_tx().await?;
        // Sessions whose browser never came back expire here.
        sqlx::query("DELETE FROM core.sessions WHERE last_seen_at <= $1 OR created_at <= $2")
            .bind(now - IDLE_TIMEOUT)
            .bind(now - ABSOLUTE_TIMEOUT)
            .execute(tx.conn())
            .await?;
        sqlx::query(
            "INSERT INTO core.sessions (id, token_hash, account_id, restricted, amr, auth_time, \
               csrf_secret, created_at, last_seen_at, ip, user_agent) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $9, $10)",
        )
        .bind(id)
        .bind(token.hash().as_bytes().as_slice())
        .bind(new.account)
        .bind(new.restricted)
        .bind(&amr)
        .bind(new.auth_time)
        .bind(csrf_secret.as_slice())
        .bind(now)
        .bind(new.ip.map(ipnet::IpNet::from))
        .bind(user_agent)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        let session = Session {
            id,
            account: new.account,
            restricted: new.restricted,
            amr: new.amr,
            auth_time: new.auth_time,
            created_at: now,
            csrf_secret,
        };
        Ok((token, session))
    }

    /// The live session the cookie value `presented` names, marking it used.
    /// An expired session is deleted; a session of a disabled or deleted
    /// account is ignored.
    ///
    /// # Errors
    ///
    /// [`SessionError::Db`].
    pub async fn lookup(&self, presented: &str) -> Result<Option<Session>, SessionError> {
        let Some(token) = OpaqueToken::parse(OpaqueKind::Bare, presented) else {
            return Ok(None);
        };
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        let row: Option<SessionRow> = sqlx::query_as(
            "SELECT s.id, s.account_id, s.restricted, s.amr, s.auth_time, s.csrf_secret, \
                    s.created_at, s.last_seen_at \
             FROM core.sessions s JOIN core.accounts a ON a.id = s.account_id \
             WHERE s.token_hash = $1 AND a.status = 'active' AND a.kind = 'person' \
             FOR UPDATE OF s",
        )
        .bind(token.hash().as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await?;
        let Some((id, account, restricted, amr, auth_time, csrf_secret, created_at, last_seen)) =
            row
        else {
            tx.commit().await?;
            return Ok(None);
        };
        if now >= last_seen + IDLE_TIMEOUT || now >= created_at + ABSOLUTE_TIMEOUT {
            sqlx::query("DELETE FROM core.sessions WHERE id = $1")
                .bind(id)
                .execute(tx.conn())
                .await?;
            tx.commit().await?;
            return Ok(None);
        }
        if now >= last_seen + TOUCH_INTERVAL {
            sqlx::query("UPDATE core.sessions SET last_seen_at = $2 WHERE id = $1")
                .bind(id)
                .bind(now)
                .execute(tx.conn())
                .await?;
        }
        tx.commit().await?;
        Ok(Some(Session {
            id,
            account,
            restricted,
            amr: amr.iter().filter_map(|a| Amr::parse(a)).collect(),
            auth_time,
            created_at,
            csrf_secret: Zeroizing::new(csrf_secret),
        }))
    }

    /// The language of the account that the cookie value `presented` signs in, without marking
    /// the session used; [`Language::Device`] without a live session.
    ///
    /// # Errors
    ///
    /// [`SessionError::Db`].
    pub(crate) async fn language(&self, presented: &str) -> Result<Language, SessionError> {
        let Some(token) = OpaqueToken::parse(OpaqueKind::Bare, presented) else {
            return Ok(Language::Device);
        };
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        let tag: Option<String> = sqlx::query_scalar(
            "SELECT a.language FROM core.sessions s JOIN core.accounts a ON a.id = s.account_id \
             WHERE s.token_hash = $1 AND a.status = 'active' \
               AND s.last_seen_at > $2 AND s.created_at > $3",
        )
        .bind(token.hash().as_bytes().as_slice())
        .bind(now - IDLE_TIMEOUT)
        .bind(now - ABSOLUTE_TIMEOUT)
        .fetch_optional(tx.conn())
        .await?
        .flatten();
        tx.commit().await?;
        Ok(Language::stored(tag.as_deref()))
    }

    /// Makes a restricted session full after it enrolled a first credential
    /// by `amr`. The enrolled method is added to the session's `amr`, and
    /// `auth_time` stays the time of the recovery sign-in: the session did
    /// not authenticate with the new credential.
    ///
    /// # Errors
    ///
    /// [`SessionError::Db`].
    pub async fn upgrade(&self, id: SessionId, amr: &[Amr]) -> Result<(), SessionError> {
        let amr: Vec<&str> = amr.iter().map(|a| a.as_str()).collect();
        let mut tx = self.db.instance_tx().await?;
        sqlx::query(
            "UPDATE core.sessions SET restricted = false, amr = amr || $2 \
             WHERE id = $1 AND restricted",
        )
        .bind(id)
        .bind(&amr)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Ends the session the cookie value `presented` names, if any.
    ///
    /// # Errors
    ///
    /// [`SessionError::Db`].
    pub async fn end(&self, presented: &str) -> Result<(), SessionError> {
        let Some(token) = OpaqueToken::parse(OpaqueKind::Bare, presented) else {
            return Ok(());
        };
        let mut tx = self.db.instance_tx().await?;
        sqlx::query("DELETE FROM core.sessions WHERE token_hash = $1")
            .bind(token.hash().as_bytes().as_slice())
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Keeps `value` with the session under `key` (a pending authorization
    /// request, design.md §10) for [`PENDING_LIFETIME`]. Expired entries are
    /// dropped and at most [`MAX_PENDING`] are kept, the newest.
    ///
    /// # Errors
    ///
    /// [`SessionError::Db`].
    pub async fn put_pending(
        &self,
        id: SessionId,
        key: &str,
        value: serde_json::Value,
    ) -> Result<(), SessionError> {
        self.store_pending(id, key, value, None).await
    }

    /// Puts back an entry [`Self::take_pending`] returned, keeping its
    /// original expiry.
    ///
    /// # Errors
    ///
    /// [`SessionError::Db`].
    pub async fn restore_pending(
        &self,
        id: SessionId,
        key: &str,
        pending: Pending,
    ) -> Result<(), SessionError> {
        self.store_pending(id, key, pending.value, Some(pending.at))
            .await
    }

    async fn store_pending(
        &self,
        id: SessionId,
        key: &str,
        value: serde_json::Value,
        at: Option<i64>,
    ) -> Result<(), SessionError> {
        let mut tx = self.db.instance_tx().await?;
        let pending: Option<Option<serde_json::Value>> =
            sqlx::query_scalar("SELECT pending FROM core.sessions WHERE id = $1 FOR UPDATE")
                .bind(id)
                .fetch_optional(tx.conn())
                .await?;
        // Read after the lock, so a wait cannot keep an expired entry.
        let now = self.clock.now().unix_timestamp();
        let live = |at: i64| now - at < PENDING_LIFETIME.whole_seconds();
        let mut entries: Vec<(String, i64, serde_json::Value)> = pending
            .flatten()
            .and_then(|p| match p {
                serde_json::Value::Object(map) => Some(map),
                _ => None,
            })
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(k, v)| {
                let at = v.get("at")?.as_i64()?;
                (k != key && live(at)).then(|| (k, at, v.get("value").cloned().unwrap_or_default()))
            })
            .collect();
        entries.sort_by_key(|(_, at, _)| std::cmp::Reverse(*at));
        entries.truncate(MAX_PENDING - 1);
        let at = at.unwrap_or(now);
        if live(at) {
            entries.push((key.to_owned(), at, value));
        }
        let map: serde_json::Map<String, serde_json::Value> = entries
            .into_iter()
            .map(|(k, at, v)| (k, serde_json::json!({ "at": at, "value": v })))
            .collect();
        sqlx::query("UPDATE core.sessions SET pending = $2 WHERE id = $1")
            .bind(id)
            .bind(serde_json::Value::Object(map))
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Removes and returns the entry kept under `key`, unless it expired.
    ///
    /// # Errors
    ///
    /// [`SessionError::Db`].
    pub async fn take_pending(
        &self,
        id: SessionId,
        key: &str,
    ) -> Result<Option<Pending>, SessionError> {
        let mut tx = self.db.instance_tx().await?;
        let entry: Option<Option<serde_json::Value>> =
            sqlx::query_scalar("SELECT pending -> $2 FROM core.sessions WHERE id = $1 FOR UPDATE")
                .bind(id)
                .bind(key)
                .fetch_optional(tx.conn())
                .await?;
        let now = self.clock.now().unix_timestamp();
        sqlx::query("UPDATE core.sessions SET pending = pending - $2 WHERE id = $1")
            .bind(id)
            .bind(key)
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(entry.flatten().and_then(|entry| {
            let at = entry.get("at")?.as_i64()?;
            (now - at < PENDING_LIFETIME.whole_seconds()).then_some(())?;
            Some(Pending {
                value: entry.get("value")?.clone(),
                at,
            })
        }))
    }

    /// The `Set-Cookie` value that stores `token` for the session's
    /// absolute lifetime.
    #[must_use]
    pub fn cookie(token: &OpaqueToken) -> HeaderValue {
        let mut header = set_cookie(token.expose(), ABSOLUTE_TIMEOUT.whole_seconds());
        header.set_sensitive(true);
        header
    }

    /// The `Set-Cookie` value that removes the session cookie.
    #[must_use]
    pub fn clear_cookie() -> HeaderValue {
        set_cookie("", 0)
    }
}

/// `Set-Cookie` for the session cookie with `value` (base64url or empty).
#[expect(
    clippy::expect_used,
    reason = "the name, attributes and base64url values are all valid header bytes"
)]
fn set_cookie(value: &str, max_age: i64) -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={max_age}"
    ))
    .expect("a session cookie is a valid header value")
}
