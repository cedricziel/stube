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

    /// The recovery-code service.
    #[must_use]
    pub fn recovery_codes(&self) -> &RecoveryCodes {
        &self.recovery
    }

    /// Reserves an attempt in the IP's bucket, then the username's: a
    /// throttled IP never touches a username's counter. Fails while either
    /// is full, releasing what it reserved.
    async fn reserve_both(
        &self,
        username: &str,
        ip: IpAddr,
    ) -> Result<[Reservation; 2], LoginError> {
        let now = self.clock.now();
        let by_ip = self
            .throttle
            .reserve(Bucket::LoginIp, &ip_key(ip), now)
            .await?;
        match self
            .throttle
            .reserve(Bucket::LoginUsername, &username_key(username), now)
            .await
        {
            Ok(by_name) => Ok([by_ip, by_name]),
            Err(e) => {
                self.release_quietly(by_ip).await;
                Err(e.into())
            }
        }
    }

    /// Takes back a reservation; a failure only leaves one extra attempt
    /// counted, so it is logged and never turns a result into an error.
    async fn release_quietly(&self, reservation: Reservation) {
        if let Err(error) = self.throttle.release(reservation).await {
            tracing::warn!(%error, "could not release a sign-in throttle reservation");
        }
    }

    /// Takes back the reservations of a successful attempt.
    async fn release_all(&self, reservations: [Reservation; 2]) {
        for reservation in reservations {
            self.release_quietly(reservation).await;
        }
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
                self.release_all(reserved).await;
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
        // An unknown name runs the same queries against an ID that matches
        // nothing, so timing does not tell whether the name exists.
        let known = account.is_some();
        let account = account.unwrap_or_else(AccountId::new);
        if !self
            .recovery
            .consume(account, code)
            .await
            .map_err(|e: RecoveryError| LoginError::Internal(e.to_string()))?
            || !known
        {
            return Err(LoginError::Failed);
        }
        self.release_all(reserved).await;
        Ok(account)
    }

    /// Reserves a `/setup` attempt from client `ip`; release it with
    /// [`Self::release`] when the token was valid, so only failures count.
    ///
    /// # Errors
    ///
    /// [`LoginError::RateLimited`] after 5 failures in 15 minutes.
    pub async fn setup_attempt(&self, ip: IpAddr) -> Result<Reservation, LoginError> {
        Ok(self
            .throttle
            .reserve(Bucket::SetupIp, &ip_key(ip), self.clock.now())
            .await?)
    }

    /// Reserves an `/invite/{token}` attempt from client `ip`; release it
    /// with [`Self::release`] when the token was valid, so only failures
    /// count.
    ///
    /// # Errors
    ///
    /// [`LoginError::RateLimited`] after 20 failures in 15 minutes.
    pub async fn invite_attempt(&self, ip: IpAddr) -> Result<Reservation, LoginError> {
        Ok(self
            .throttle
            .reserve(Bucket::InviteIp, &ip_key(ip), self.clock.now())
            .await?)
    }

    /// Counts a device setup attempt from client `ip`; release it once the link proves
    /// valid.
    ///
    /// # Errors
    ///
    /// [`LoginError::RateLimited`] after 20 failures in 15 minutes.
    pub async fn device_setup_attempt(&self, ip: IpAddr) -> Result<Reservation, LoginError> {
        Ok(self
            .throttle
            .reserve(Bucket::DeviceSetupIp, &ip_key(ip), self.clock.now())
            .await?)
    }

    /// Takes back a reservation whose attempt succeeded.
    pub async fn release(&self, reservation: Reservation) {
        self.release_quietly(reservation).await;
    }

    /// Counts the start of a passkey sign-in ceremony from client `ip`, so
    /// unauthenticated starts cannot pile up ceremony state.
    ///
    /// # Errors
    ///
    /// [`LoginError::RateLimited`] while the IP has started too many.
    pub async fn passkey_start(&self, ip: IpAddr) -> Result<(), LoginError> {
        let _counted = self
            .throttle
            .reserve(Bucket::PasskeyStartIp, &ip_key(ip), self.clock.now())
            .await?;
        Ok(())
    }

    /// Counts the start of an upstream sign-in from client `ip`: each one
    /// stores a flow and makes the server fetch the provider's discovery
    /// document.
    ///
    /// # Errors
    ///
    /// [`LoginError::RateLimited`] while the IP has started too many.
    pub async fn federated_start(&self, ip: IpAddr) -> Result<(), LoginError> {
        let _counted = self
            .throttle
            .reserve(Bucket::FederatedStartIp, &ip_key(ip), self.clock.now())
            .await?;
        Ok(())
    }

    /// Reserves a passkey attempt from client `ip` in the IP's bucket only,
    /// before the assertion is checked. Pass the reservation to
    /// [`Self::passkey_succeeded`] when the assertion verifies; a failed one
    /// stays counted.
    ///
    /// # Errors
    ///
    /// [`LoginError::RateLimited`] while the IP's bucket is full.
    pub async fn passkey_attempt(&self, ip: IpAddr) -> Result<Reservation, LoginError> {
        Ok(self
            .throttle
            .reserve(Bucket::LoginIp, &ip_key(ip), self.clock.now())
            .await?)
    }

    /// Takes back the reservation of a passkey assertion that verified.
    pub async fn passkey_succeeded(&self, reservation: Reservation) {
        self.release_quietly(reservation).await;
    }
}
