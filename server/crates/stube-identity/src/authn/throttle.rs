//! Fixed-window throttling (design.md §7): a counter per scope and key in
//! `core.rate_limits`, checked before credentials are evaluated (app
//! passwords: after) and raised by each counted attempt. A window starts with the first counted attempt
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
    /// Failed app-password sign-ins per submitted username: 5 per 15 minutes.
    /// Counted after the lookup, so no bucket blocks a valid app password.
    AppPasswordUsername,
    /// Passkey sign-ins started per client IP: 60 per 15 minutes.
    PasskeyStartIp,
    /// Upstream sign-ins started per client IP: 60 per 15 minutes. Apart from
    /// passkeys, because any website can make a browser start one.
    FederatedStartIp,
    /// Failed `/setup` attempts per client IP: 5 per 15 minutes.
    SetupIp,
    /// Failed `/invite/{token}` attempts per client IP: 20 per 15 minutes.
    InviteIp,
    /// Dynamic client registrations per client IP: 10 per hour.
    DcrIp,
    /// Client ID Metadata Document fetches per client IP: 20 per hour.
    CimdIp,
    /// Failed client authentications per client ID: 10 per minute.
    ClientAuth,
    /// Webview handoff codes issued per account: 10 per minute. Every code
    /// counts, used or not.
    WebHandoff,
    /// Codes for the Watch asked for per account: 10 per minute, used or not.
    WatchSignIn,
    /// Codes for the Files app and Finder asked for per account: 10 per minute,
    /// used or not.
    FilesProviderSignIn,
    /// Device setup links made per account: 10 per minute, used or not.
    DeviceSetupAccount,
    /// Failed `/device-setup` attempts per client IP: 20 per 15 minutes.
    DeviceSetupIp,
    /// Device codes asked for per client IP: 20 per 15 minutes.
    DeviceStartIp,
    /// Wrong codes on `/device` per client IP: 10 per 15 minutes.
    DeviceIp,
    /// Wrong codes on `/device` per browser session: 10 per 15 minutes.
    DeviceSession,
}

impl Bucket {
    /// Every bucket.
    pub const ALL: [Self; 18] = [
        Self::LoginUsername,
        Self::LoginIp,
        Self::AppPasswordUsername,
        Self::PasskeyStartIp,
        Self::FederatedStartIp,
        Self::SetupIp,
        Self::InviteIp,
        Self::DcrIp,
        Self::CimdIp,
        Self::ClientAuth,
        Self::WebHandoff,
        Self::WatchSignIn,
        Self::FilesProviderSignIn,
        Self::DeviceSetupAccount,
        Self::DeviceSetupIp,
        Self::DeviceStartIp,
        Self::DeviceIp,
        Self::DeviceSession,
    ];

    /// The `scope` column value.
    #[must_use]
    pub const fn scope(self) -> &'static str {
        match self {
            Self::LoginUsername => "login:username",
            Self::LoginIp => "login:ip",
            Self::AppPasswordUsername => "app_password:username",
            Self::PasskeyStartIp => "passkey_start:ip",
            Self::FederatedStartIp => "federated_start:ip",
            Self::SetupIp => "setup:ip",
            Self::InviteIp => "invite:ip",
            Self::DcrIp => "dcr:ip",
            Self::CimdIp => "cimd:ip",
            Self::ClientAuth => "client_auth:client",
            Self::WebHandoff => "web_handoff:account",
            Self::WatchSignIn => "watch_sign_in:account",
            Self::FilesProviderSignIn => "files_provider_sign_in:account",
            Self::DeviceSetupAccount => "device_setup:account",
            Self::DeviceSetupIp => "device_setup:ip",
            Self::DeviceStartIp => "device_start:ip",
            Self::DeviceIp => "device:ip",
            Self::DeviceSession => "device:session",
        }
    }

    /// Counted attempts allowed per window.
    #[must_use]
    pub const fn limit(self) -> i32 {
        match self {
            Self::LoginUsername | Self::AppPasswordUsername | Self::SetupIp => 5,
            Self::DcrIp
            | Self::ClientAuth
            | Self::WebHandoff
            | Self::WatchSignIn
            | Self::FilesProviderSignIn
            | Self::DeviceSetupAccount
            | Self::DeviceIp
            | Self::DeviceSession => 10,
            Self::CimdIp | Self::InviteIp | Self::DeviceSetupIp | Self::DeviceStartIp => 20,
            Self::LoginIp => 30,
            Self::PasskeyStartIp | Self::FederatedStartIp => 60,
        }
    }

    /// The window length.
    #[must_use]
    pub const fn window(self) -> Duration {
        match self {
            Self::LoginUsername
            | Self::LoginIp
            | Self::AppPasswordUsername
            | Self::PasskeyStartIp
            | Self::FederatedStartIp
            | Self::SetupIp
            | Self::InviteIp
            | Self::DeviceSetupIp
            | Self::DeviceStartIp
            | Self::DeviceIp
            | Self::DeviceSession => Duration::minutes(15),
            Self::DcrIp | Self::CimdIp => Duration::hours(1),
            Self::ClientAuth
            | Self::WebHandoff
            | Self::WatchSignIn
            | Self::FilesProviderSignIn
            | Self::DeviceSetupAccount => Duration::minutes(1),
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
        Problem::core(CoreProblem::RateLimited)
            .with_header(http::header::RETRY_AFTER, self.retry_after_header())
    }

    /// The `Retry-After` value: whole seconds, rounded up, at least 1.
    #[must_use]
    pub fn retry_after_header(&self) -> http::HeaderValue {
        let secs = (self.retry_after.whole_seconds()
            + i64::from(self.retry_after.subsec_nanoseconds() > 0))
        .max(1);
        http::HeaderValue::from(secs)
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
    /// the limit. A new window starts when the last one has passed. A full
    /// bucket counts nothing. Release the reservation with [`Self::release`]
    /// when the attempt succeeds, so only failures stay counted.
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
        // The conflict update runs only for an expired window or a counter
        // below the limit; otherwise no row comes back and nothing changes.
        let reserved: Option<OffsetDateTime> = sqlx::query_scalar(
            "INSERT INTO core.rate_limits AS r (scope, key, window_start, count) \
             VALUES ($1, $2, $3, 1) \
             ON CONFLICT (scope, key) DO UPDATE SET \
               count = CASE WHEN r.window_start + $4 <= $3 THEN 1 ELSE r.count + 1 END, \
               window_start = CASE WHEN r.window_start + $4 <= $3 THEN $3 \
                                   ELSE r.window_start END \
             WHERE r.window_start + $4 <= $3 OR r.count < $5 \
             RETURNING window_start",
        )
        .bind(bucket.scope())
        .bind(key)
        .bind(now)
        .bind(bucket.window())
        .bind(bucket.limit())
        .fetch_optional(tx.conn())
        .await?;
        let result = if let Some(window_start) = reserved {
            Ok(Reservation {
                bucket,
                key: key.to_owned(),
                window_start,
            })
        } else {
            let start: OffsetDateTime = sqlx::query_scalar(
                "SELECT window_start FROM core.rate_limits WHERE scope = $1 AND key = $2",
            )
            .bind(bucket.scope())
            .bind(key)
            .fetch_one(tx.conn())
            .await?;
            Err(limited(bucket, start, now))
        };
        tx.commit().await?;
        result
    }

    /// Takes back a reserved attempt that succeeded; a no-op once its window
    /// has been replaced. A counter back at zero is deleted.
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
        sqlx::query("DELETE FROM core.rate_limits WHERE scope = $1 AND key = $2 AND count = 0")
            .bind(reservation.bucket.scope())
            .bind(&reservation.key)
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Deletes every counter whose window ended before `now`; returns how
    /// many. Run periodically so failures with distinct keys cannot grow the
    /// table without bound.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::Db`].
    pub async fn sweep(&self, now: OffsetDateTime) -> Result<u64, ThrottleError> {
        let mut deleted = 0;
        let mut tx = self.db.instance_tx().await?;
        for bucket in Bucket::ALL {
            deleted += sqlx::query(
                "DELETE FROM core.rate_limits WHERE scope = $1 AND window_start + $2 <= $3",
            )
            .bind(bucket.scope())
            .bind(bucket.window())
            .bind(now)
            .execute(tx.conn())
            .await?
            .rows_affected();
        }
        tx.commit().await?;
        Ok(deleted)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_rounds_up_to_whole_seconds() {
        let header = |retry_after: Duration| {
            let response =
                axum::response::IntoResponse::into_response(RateLimited { retry_after }.problem());
            assert_eq!(response.status(), http::StatusCode::TOO_MANY_REQUESTS);
            response.headers()[http::header::RETRY_AFTER]
                .to_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(header(Duration::milliseconds(400)), "1");
        assert_eq!(header(Duration::ZERO), "1");
        assert_eq!(header(Duration::seconds(10)), "10");
        assert_eq!(header(Duration::milliseconds(10_001)), "11");
    }

    #[test]
    fn ipv6_clients_share_their_64() {
        let a: IpAddr = "2001:db8:1:2:aaaa::1".parse().unwrap();
        let b: IpAddr = "2001:db8:1:2:bbbb::2".parse().unwrap();
        let c: IpAddr = "2001:db8:1:3::1".parse().unwrap();
        assert_eq!(ip_key(a), ip_key(b));
        assert_ne!(ip_key(a), ip_key(c));
        let mapped: IpAddr = "::ffff:192.0.2.1".parse().unwrap();
        assert_eq!(ip_key(mapped), "192.0.2.1");
    }
}
