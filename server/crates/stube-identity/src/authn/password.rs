//! Password plus TOTP credentials (the `authentication` spec): a password is
//! held only together with an enrolled TOTP authenticator. Passwords are
//! hashed with Argon2id (m = 19456 KiB, t = 2, p = 1); the TOTP secret is
//! sealed with the instance `Sealer`. Sign-in checks the password against a
//! dummy hash when the username has no password, so every attempt costs one
//! Argon2 verification.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use argon2::{Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version};
use stube_db::{Db, DbError, InstanceTx};
use stube_sdk::AccountId;
use stube_sdk::sealer::{SealError, Sealer};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

use super::totp::TotpSecret;
use crate::clock::Clock;
use crate::crypto::{RandomError, fill_random};

/// The hash verified when a username has no password: Argon2id with the
/// same parameters over a random password nobody knows, so a missing user
/// costs exactly what a present one does, from the first attempt on.
const DUMMY_PHC: &str = "$argon2id$v=19$m=19456,t=2,p=1$VcDEGNEk1QkslCH6M9pSAw$20V8ROceYqHm2gu+H8uGG78F/BTGIhHyQ86uf2HXNS0";

/// Argon2 runs at most this many at once (one per CPU); further attempts
/// wait. Each run holds 19 MiB, so unbounded concurrency could exhaust
/// memory.
static ARGON2_PERMITS: LazyLock<Semaphore> = LazyLock::new(|| {
    Semaphore::new(std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get))
});

/// Runs `work` (an Argon2 hash or verification) on the blocking pool under
/// [`ARGON2_PERMITS`].
async fn run_argon2<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, PasswordError> + Send + 'static,
) -> Result<T, PasswordError> {
    let _permit = ARGON2_PERMITS
        .acquire()
        .await
        .map_err(|e| PasswordError::Internal(e.to_string()))?;
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| PasswordError::Internal(e.to_string()))?
}

/// `Sealer` purpose of the TOTP secret; the context is the account ID.
pub const TOTP_SEAL_PURPOSE: &str = "identity/totp-secret/v1";
/// Shortest password, in characters.
pub const MIN_PASSWORD_CHARS: usize = 12;
/// Longest password, in characters.
pub const MAX_PASSWORD_CHARS: usize = 128;
const SALT_LEN: usize = 16;

/// Setting or checking a password failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PasswordError {
    /// Fewer than 12 characters.
    #[error("a password has at least 12 characters")]
    TooShort,
    /// More than 128 characters.
    #[error("a password has at most 128 characters")]
    TooLong,
    /// The code does not confirm the authenticator being enrolled.
    #[error("the TOTP code does not match the new authenticator")]
    InvalidTotpCode,
    /// The account does not exist.
    #[error("no such account")]
    NotFound,
    /// Username, password or TOTP code is wrong, or the account cannot sign
    /// in; deliberately not more specific.
    #[error("sign-in failed")]
    LoginFailed,
    /// Hashing, sealing or randomness failed.
    #[error("credential processing failed: {0}")]
    Internal(String),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for PasswordError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

impl From<SealError> for PasswordError {
    fn from(error: SealError) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<RandomError> for PasswordError {
    fn from(error: RandomError) -> Self {
        Self::Internal(error.to_string())
    }
}

/// Argon2id with the design's parameters.
fn argon2() -> Result<Argon2<'static>, PasswordError> {
    let params =
        Params::new(19_456, 2, 1, None).map_err(|e| PasswordError::Internal(e.to_string()))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

/// Hashes `password` with a fresh salt, off the async runtime.
async fn hash(password: Zeroizing<String>) -> Result<String, PasswordError> {
    let mut salt = [0u8; SALT_LEN];
    fill_random(&mut salt)?;
    run_argon2(move || {
        argon2()?
            .hash_password_with_salt(password.as_bytes(), &salt)
            .map(|phc| phc.to_string())
            .map_err(|e| PasswordError::Internal(e.to_string()))
    })
    .await
}

/// Password credentials of accounts.
#[derive(Clone)]
pub struct Passwords {
    db: Db,
    sealer: Arc<dyn Sealer>,
    clock: Arc<dyn Clock>,
    verifications: Arc<AtomicU64>,
}

impl std::fmt::Debug for Passwords {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Passwords")
            .field("verifications", &self.hash_verifications())
            .finish_non_exhaustive()
    }
}

/// A first password, ready to be saved with the account it is for.
pub struct PreparedPassword {
    account: AccountId,
    phc: String,
    totp_sealed: Vec<u8>,
    totp_step: i64,
}

impl std::fmt::Debug for PreparedPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedPassword").finish_non_exhaustive()
    }
}

impl PreparedPassword {
    pub(crate) const fn account(&self) -> AccountId {
        self.account
    }

    pub(crate) async fn insert_in(
        &self,
        tx: &mut InstanceTx,
        now: time::OffsetDateTime,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO core.password_credentials \
               (account_id, phc, totp_secret_sealed, totp_last_step, updated_at) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(self.account)
        .bind(&self.phc)
        .bind(&self.totp_sealed)
        .bind(self.totp_step)
        .bind(now)
        .execute(tx.conn())
        .await?;
        Ok(())
    }
}

fn check_length(password: &str) -> Result<(), PasswordError> {
    let chars = password.chars().count();
    if chars < MIN_PASSWORD_CHARS {
        return Err(PasswordError::TooShort);
    }
    if chars > MAX_PASSWORD_CHARS {
        return Err(PasswordError::TooLong);
    }
    Ok(())
}

impl Passwords {
    /// The service on `db`, sealing with `sealer`.
    #[must_use]
    pub fn new(db: Db, sealer: Arc<dyn Sealer>, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            sealer,
            clock,
            verifications: Arc::new(AtomicU64::new(0)),
        }
    }

    /// How many Argon2 verifications this service ran; every sign-in attempt
    /// runs exactly one.
    #[must_use]
    pub fn hash_verifications(&self) -> u64 {
        self.verifications.load(Ordering::Relaxed)
    }

    /// Whether `account` has a password credential.
    ///
    /// # Errors
    ///
    /// [`PasswordError::Db`].
    pub async fn has_password(&self, account: AccountId) -> Result<bool, PasswordError> {
        let mut tx = self.db.instance_tx().await?;
        let has = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.password_credentials WHERE account_id = $1)",
        )
        .bind(account)
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(has)
    }

    /// Sets `account`'s password together with the TOTP authenticator
    /// `secret`, confirmed by `code`; replaces any previous password and
    /// authenticator. When the authenticator stays the same, the code must
    /// belong to a step later than the last one accepted, so re-enrolling
    /// cannot replay a spent code.
    ///
    /// # Errors
    ///
    /// [`PasswordError::TooShort`], [`PasswordError::TooLong`],
    /// [`PasswordError::InvalidTotpCode`] or [`PasswordError::NotFound`].
    pub async fn set(
        &self,
        account: AccountId,
        password: &str,
        secret: &TotpSecret,
        code: &str,
    ) -> Result<(), PasswordError> {
        check_length(password)?;
        let phc = hash(Zeroizing::new(password.to_owned())).await?;
        let sealed = self.sealer.seal(
            TOTP_SEAL_PURPOSE,
            account.uuid().as_bytes(),
            secret.as_bytes(),
        )?;
        let mut tx = self.db.instance_tx().await?;
        let person: Option<AccountId> = sqlx::query_scalar(
            "SELECT id FROM core.accounts WHERE id = $1 AND kind = 'person' FOR SHARE",
        )
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
        if person.is_none() {
            return Err(PasswordError::NotFound);
        }
        // Whoever knew the old password may have made them.
        crate::sign_out::end_device_setups(&mut tx, Some(account), None).await?;
        // The replay floor carries over only for the same authenticator: a
        // new secret's codes have never been used.
        let stored: Option<(i64, Vec<u8>)> = sqlx::query_as(
            "SELECT totp_last_step, totp_secret_sealed FROM core.password_credentials \
             WHERE account_id = $1 FOR UPDATE",
        )
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
        let last_step = stored.map_or(0, |(last_step, sealed)| {
            let same = self
                .sealer
                .open(TOTP_SEAL_PURPOSE, account.uuid().as_bytes(), &sealed)
                .map(Zeroizing::new)
                .is_ok_and(|old| bool::from(old.as_slice().ct_eq(secret.as_bytes())));
            if same { last_step } else { 0 }
        });
        let step = secret
            .verify(code, self.clock.now_unix(), last_step)
            .ok_or(PasswordError::InvalidTotpCode)?;
        sqlx::query(
            "INSERT INTO core.password_credentials \
               (account_id, phc, totp_secret_sealed, totp_last_step, updated_at) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (account_id) DO UPDATE SET phc = EXCLUDED.phc, \
               totp_secret_sealed = EXCLUDED.totp_secret_sealed, \
               totp_last_step = EXCLUDED.totp_last_step, updated_at = EXCLUDED.updated_at",
        )
        .bind(account)
        .bind(phc)
        .bind(sealed)
        .bind(step)
        .bind(self.clock.now())
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The password and authenticator of an account that does not exist yet, checked and
    /// hashed but not stored: see [`PreparedPassword`].
    ///
    /// # Errors
    ///
    /// [`PasswordError::TooShort`], [`PasswordError::TooLong`] or
    /// [`PasswordError::InvalidTotpCode`].
    pub async fn prepare_first(
        &self,
        account: AccountId,
        password: &str,
        secret: &TotpSecret,
        code: &str,
    ) -> Result<PreparedPassword, PasswordError> {
        check_length(password)?;
        let totp_step = secret
            .verify(code, self.clock.now_unix(), 0)
            .ok_or(PasswordError::InvalidTotpCode)?;
        Ok(PreparedPassword {
            account,
            phc: hash(Zeroizing::new(password.to_owned())).await?,
            totp_sealed: self.sealer.seal(
                TOTP_SEAL_PURPOSE,
                account.uuid().as_bytes(),
                secret.as_bytes(),
            )?,
            totp_step,
        })
    }

    /// Checks username, password and TOTP code together and returns the
    /// account. The code is spent: it never verifies again.
    ///
    /// # Errors
    ///
    /// [`PasswordError::LoginFailed`] for any wrong, unknown or disabled
    /// input, after one Argon2 verification either way; also when the stored
    /// secret cannot be opened (logged), so a broken key never confirms a
    /// password. [`PasswordError::Db`] when the database fails.
    pub async fn verify(
        &self,
        username: &str,
        password: &str,
        code: &str,
    ) -> Result<AccountId, PasswordError> {
        let stored: Option<(AccountId, String, Vec<u8>, i64)> =
            match crate::accounts::normalize_username(username) {
                Ok(username) => {
                    let mut tx = self.db.instance_tx().await?;
                    let row = sqlx::query_as(
                        "SELECT a.id, p.phc, p.totp_secret_sealed, p.totp_last_step \
                         FROM core.accounts a JOIN core.password_credentials p \
                           ON p.account_id = a.id \
                         WHERE a.username = $1 AND a.status = 'active' AND a.kind = 'person'",
                    )
                    .bind(username)
                    .fetch_optional(tx.conn())
                    .await?;
                    tx.commit().await?;
                    row
                }
                Err(_) => None,
            };
        let Some((account, phc, sealed, last_step)) = stored else {
            self.check(password, DUMMY_PHC.to_owned()).await?;
            return Err(PasswordError::LoginFailed);
        };
        if !self.check(password, phc.clone()).await? {
            return Err(PasswordError::LoginFailed);
        }
        let opened = self
            .sealer
            .open(TOTP_SEAL_PURPOSE, account.uuid().as_bytes(), &sealed)
            .map(Zeroizing::new);
        let Some(secret) = opened.ok().and_then(|bytes| TotpSecret::from_bytes(&bytes)) else {
            tracing::error!(%account, "stored TOTP secret does not open; refusing password sign-in");
            return Err(PasswordError::LoginFailed);
        };
        let Some(step) = secret.verify(code, self.clock.now_unix(), last_step) else {
            return Err(PasswordError::LoginFailed);
        };
        // Spends the step atomically, and only if the credential read above
        // is still the stored one and the account is still active: a
        // concurrent sign-in with the same code, a password change or a
        // disable during hashing makes this sign-in fail.
        let mut tx = self.db.instance_tx().await?;
        let spent = sqlx::query(
            "UPDATE core.password_credentials p SET totp_last_step = $2 \
             FROM core.accounts a \
             WHERE p.account_id = $1 AND a.id = p.account_id AND p.totp_last_step < $2 \
               AND p.phc = $3 AND p.totp_secret_sealed = $4 \
               AND a.status = 'active' AND a.kind = 'person'",
        )
        .bind(account)
        .bind(step)
        .bind(phc)
        .bind(sealed)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        if spent.rows_affected() == 1 {
            Ok(account)
        } else {
            Err(PasswordError::LoginFailed)
        }
    }

    /// Verifies `password` against `phc`, off the async runtime.
    async fn check(&self, password: &str, phc: String) -> Result<bool, PasswordError> {
        let password = Zeroizing::new(password.to_owned());
        self.verifications.fetch_add(1, Ordering::Relaxed);
        run_argon2(move || {
            Ok(argon2()?
                .verify_password(password.as_bytes(), phc.as_str())
                .is_ok())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dummy_hash_costs_what_a_real_hash_costs() {
        let params = DUMMY_PHC.split('$').nth(3).unwrap();
        assert_eq!(params, "m=19456,t=2,p=1");
        assert!(DUMMY_PHC.starts_with("$argon2id$v=19$"));
        let argon2 = argon2().unwrap();
        assert_eq!(
            argon2.params().m_cost(),
            19_456,
            "dummy and real hashes must use one parameter set"
        );
        assert!(argon2.verify_password(b"", DUMMY_PHC).is_err());
    }
}
