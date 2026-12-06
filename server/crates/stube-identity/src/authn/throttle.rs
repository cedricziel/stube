//! Fixed-window throttling (design.md §7): a counter per scope and key in
//! `core.rate_limits`, checked before credentials are evaluated and raised
//! by each counted attempt. A window starts with the first counted attempt
//! and its counter restarts once the window has passed, so nothing locks an
//! account permanently.

use std::net::IpAddr;

use stube_db::{Db, DbError};
use stube_sdk::problem::{CoreProblem, Problem};
use time::{Duration, OffsetDateTime};

/// What is counted, with its limit per window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Bucket {
    /// Failed password, TOTP or recovery-code sign-ins per submitted
    /// username: 5 per 15 minutes.
    LoginUsername,
    /// Failed sign-ins of any kind per client IP: 30 per 15 minutes.
    LoginIp,
}

impl Bucket {
    /// The `scope` column value.
    #[must_use]
    pub const fn scope(self) -> &'static str {
        match self {
            Self::LoginUsername => "login:username",
            Self::LoginIp => "login:ip",
        }
    }

    /// Counted attempts allowed per window.
    #[must_use]
    pub const fn limit(self) -> i32 {
        match self {
            Self::LoginUsername => 5,
            Self::LoginIp => 30,
        }
    }

    /// The window length.
    #[must_use]
    pub const fn window(self) -> Duration {
        match self {
            Self::LoginUsername | Self::LoginIp => Duration::minutes(15),
        }
    }
}

/// The key of a submitted username: normalized like a stored username,
/// whether or not such an account exists, so unknown names count exactly
/// like known ones. Input that is no valid username is trimmed, lowercased
/// and capped at 256 bytes.
#[must_use]
pub fn username_key(username: &str) -> String {
    crate::accounts::normalize_username(username).unwrap_or_else(|_| {
        let mut key = username.trim().to_ascii_lowercase();
        let mut end = key.len().min(256);
        while !key.is_char_boundary(end) {
            end -= 1;
        }
        key.truncate(end);
        key
    })
}

/// The key of a client IP: IPv4 addresses and IPv4-mapped IPv6 addresses
/// as IPv4, other IPv6 addresses by their /64, since one client usually
/// holds a whole /64.
#[must_use]
pub fn ip_key(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                v4.to_string()
            } else {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        }
    }
}

/// An attempt was refused because a bucket is full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimited {
    /// How long until the bucket's window ends.
    pub retry_after: Duration,
}

impl RateLimited {
    /// The 429 `urn:stube:problem:rate-limited` answer with `Retry-After` in
    /// whole seconds (at least 1).
    #[must_use]
    pub fn problem(&self) -> Problem {
        let secs = self.retry_after.whole_seconds().max(1)
            + i64::from(self.retry_after.subsec_nanoseconds() > 0);
        Problem::core(CoreProblem::RateLimited)
            .with_header(http::header::RETRY_AFTER, http::HeaderValue::from(secs))
    }
}

/// A throttled operation was refused or failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ThrottleError {
    /// A bucket is full.
    #[error("too many attempts; retry after {} s", .0.retry_after.whole_seconds())]
    Limited(RateLimited),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for ThrottleError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// The counters in `core.rate_limits`.
#[derive(Debug, Clone)]
pub struct Throttle {
    db: Db,
}

impl Throttle {
    /// Counters stored in `db`.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Fails when `bucket` is full for `key` at `now`; counts nothing.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::Limited`] with the time left in the window, or
    /// [`ThrottleError::Db`].
    pub async fn check(
        &self,
        bucket: Bucket,
        key: &str,
        now: OffsetDateTime,
    ) -> Result<(), ThrottleError> {
        let mut tx = self.db.instance_tx().await?;
        let row: Option<(OffsetDateTime, i32)> = sqlx::query_as(
            "SELECT window_start, count FROM core.rate_limits WHERE scope = $1 AND key = $2",
        )
        .bind(bucket.scope())
        .bind(key)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        match row {
            Some((start, count)) if count >= bucket.limit() && now < start + bucket.window() => {
                Err(limited(bucket, start, now))
            }
            _ => Ok(()),
        }
    }

    /// Counts one attempt in `bucket` for `key` at `now` before it is
    /// evaluated, atomically, so concurrent attempts cannot together exceed
    /// the limit. A new window starts when the last one has passed. Release
    /// the reservation with [`Self::release`] when the attempt succeeds, so
    /// only failures stay counted.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::Limited`] (nothing reserved) when the bucket is
    /// full, or [`ThrottleError::Db`].
    pub async fn reserve(
        &self,
        bucket: Bucket,
        key: &str,
        now: OffsetDateTime,
    ) -> Result<Reservation, ThrottleError> {
        let mut tx = self.db.instance_tx().await?;
        // The counter stops at limit + 1, which marks a refused attempt.
        let (start, count): (OffsetDateTime, i32) = sqlx::query_as(
            "INSERT INTO core.rate_limits AS r (scope, key, window_start, count) \
             VALUES ($1, $2, $3, 1) \
             ON CONFLICT (scope, key) DO UPDATE SET \
               count = CASE WHEN r.window_start + $4 <= $3 THEN 1 \
                            ELSE least(r.count + 1, $5 + 1) END, \
               window_start = CASE WHEN r.window_start + $4 <= $3 THEN $3 \
                                   ELSE r.window_start END \
             RETURNING window_start, count",
        )
        .bind(bucket.scope())
        .bind(key)
        .bind(now)
        .bind(bucket.window())
        .bind(bucket.limit())
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        if count > bucket.limit() {
            return Err(limited(bucket, start, now));
        }
        Ok(Reservation {
            bucket,
            key: key.to_owned(),
            window_start: start,
        })
    }

    /// Takes back a reserved attempt that succeeded; a no-op once its window
    /// has been replaced.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::Db`].
    pub async fn release(&self, reservation: Reservation) -> Result<(), ThrottleError> {
        let mut tx = self.db.instance_tx().await?;
        sqlx::query(
            "UPDATE core.rate_limits SET count = count - 1 \
             WHERE scope = $1 AND key = $2 AND window_start = $3 AND count > 0",
        )
        .bind(reservation.bucket.scope())
        .bind(&reservation.key)
        .bind(reservation.window_start)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

/// An attempt counted by [`Throttle::reserve`].
#[derive(Debug)]
#[must_use = "release a reservation whose attempt succeeded"]
pub struct Reservation {
    bucket: Bucket,
    key: String,
    window_start: OffsetDateTime,
}

fn limited(bucket: Bucket, start: OffsetDateTime, now: OffsetDateTime) -> ThrottleError {
    ThrottleError::Limited(RateLimited {
        retry_after: start + bucket.window() - now,
    })
}
