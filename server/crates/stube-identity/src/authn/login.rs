//! Sign-in with throttling (the `authentication` spec): every attempt is
//! counted in its buckets before any credential is evaluated, atomically, so
//! parallel attempts cannot exceed a limit; a successful attempt takes its
//! count back, so only failures stay counted. Password and recovery-code failures count per
//! submitted username and per client IP; passkey failures only per IP, so
//! password guessing never blocks passkey sign-in.

use std::net::IpAddr;
use std::sync::Arc;

use stube_db::Db;
use stube_sdk::AccountId;

use super::password::{PasswordError, Passwords};
use super::recovery::{RecoveryCodes, RecoveryError};
use super::throttle::{
    Bucket, RateLimited, Reservation, Throttle, ThrottleError, ip_key, username_key,
};
use crate::accounts::Accounts;
use crate::clock::Clock;

/// A sign-in attempt did not succeed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LoginError {
    /// Wrong, unknown or disabled; deliberately not more specific.
    #[error("sign-in failed")]
    Failed,
    /// Too many failures; credentials were not evaluated.
    #[error("too many attempts")]
    RateLimited(RateLimited),
    /// Storage or crypto failed.
    #[error("sign-in could not be processed: {0}")]
    Internal(String),
}

impl From<ThrottleError> for LoginError {
    fn from(error: ThrottleError) -> Self {
        match error {
            ThrottleError::Limited(limited) => Self::RateLimited(limited),
            other => Self::Internal(other.to_string()),
        }
    }
}

/// Throttled sign-in with each credential kind.
#[derive(Debug, Clone)]
pub struct Login {
    db: Db,
    passwords: Passwords,
    recovery: RecoveryCodes,
    throttle: Throttle,
    clock: Arc<dyn Clock>,
}

impl Login {
    /// Sign-in over these credential services.
    #[must_use]
    pub fn new(
        db: Db,
        passwords: Passwords,
        recovery: RecoveryCodes,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            throttle: Throttle::new(db.clone()),
            db,
            passwords,
            recovery,
            clock,
        }
    }

    /// The password service.
    #[must_use]
    pub fn passwords(&self) -> &Passwords {
        &self.passwords
    }

    /// Reserves an attempt in the username's and the IP's buckets, or
    /// fails while either is full (releasing the other).
    async fn reserve_both(
        &self,
        username: &str,
        ip: IpAddr,
    ) -> Result<[Reservation; 2], LoginError> {
        let now = self.clock.now();
        let by_name = self
            .throttle
            .reserve(Bucket::LoginUsername, &username_key(username), now)
            .await?;
        match self
            .throttle
            .reserve(Bucket::LoginIp, &ip_key(ip), now)
            .await
        {
            Ok(by_ip) => Ok([by_name, by_ip]),
            Err(e) => {
                self.throttle.release(by_name).await?;
                Err(e.into())
            }
        }
    }

    /// Takes back both reservations of a successful attempt.
    async fn release_all(&self, reservations: [Reservation; 2]) -> Result<(), LoginError> {
        for reservation in reservations {
            self.throttle.release(reservation).await?;
        }
        Ok(())
    }

    /// Signs in with username, password and TOTP code from client `ip`.
    ///
    /// # Errors
    ///
    /// [`LoginError::RateLimited`] before any credential check while a bucket
    /// is full, [`LoginError::Failed`] for any wrong input (counted), or
    /// [`LoginError::Internal`].
    pub async fn password(
        &self,
        username: &str,
        password: &str,
        code: &str,
        ip: IpAddr,
    ) -> Result<AccountId, LoginError> {
        let reserved = self.reserve_both(username, ip).await?;
        match self.passwords.verify(username, password, code).await {
            Ok(account) => {
                self.release_all(reserved).await?;
                Ok(account)
            }
            // Internal failures stay counted too: they never confirm a guess.
            Err(PasswordError::LoginFailed) => Err(LoginError::Failed),
            Err(other) => Err(LoginError::Internal(other.to_string())),
        }
    }

    /// Signs in with username and a recovery code (spending it) from client
    /// `ip`. The caller grants only a restricted session.
    ///
    /// # Errors
    ///
    /// As [`Self::password`].
    pub async fn recovery(
        &self,
        username: &str,
        code: &str,
        ip: IpAddr,
    ) -> Result<AccountId, LoginError> {
        let reserved = self.reserve_both(username, ip).await?;
        let account = Accounts::new(self.db.clone())
            .id_by_username(username)
            .await
            .map_err(|e| LoginError::Internal(e.to_string()))?;
        let Some(account) = account else {
            return Err(LoginError::Failed);
        };
        if !self
            .recovery
            .consume(account, code)
            .await
            .map_err(|e: RecoveryError| LoginError::Internal(e.to_string()))?
        {
            return Err(LoginError::Failed);
        }
        self.release_all(reserved).await?;
        Ok(account)
    }

    /// Whether a passkey assertion from client `ip` may be checked: only
    /// the IP's bucket applies.
    ///
    /// # Errors
    ///
    /// [`LoginError::RateLimited`] while the IP's bucket is full.
    pub async fn passkey_allowed(&self, ip: IpAddr) -> Result<(), LoginError> {
        self.throttle
            .check(Bucket::LoginIp, &ip_key(ip), self.clock.now())
            .await?;
        Ok(())
    }

    /// Counts a failed passkey assertion from client `ip`, against the IP
    /// only.
    ///
    /// # Errors
    ///
    /// [`LoginError::Internal`] when the database fails.
    pub async fn passkey_failed(&self, ip: IpAddr) -> Result<(), LoginError> {
        // Counted and kept; a full bucket just stays full.
        match self
            .throttle
            .reserve(Bucket::LoginIp, &ip_key(ip), self.clock.now())
            .await
        {
            Ok(_) | Err(ThrottleError::Limited(_)) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
