//! Password plus TOTP credentials (the `authentication` spec): a password is
//! held only together with an enrolled TOTP authenticator. Passwords are
//! hashed with Argon2id (m = 19456 KiB, t = 2, p = 1); the TOTP secret is
//! sealed with the instance `Sealer`. Sign-in checks the password against a
//! dummy hash when the username has no password, so every attempt costs one
//! Argon2 verification.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use argon2::{Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use stube_db::{Db, DbError};
use stube_sdk::AccountId;
use stube_sdk::sealer::{SealError, Sealer};
use tokio::sync::OnceCell;
use zeroize::Zeroizing;

use super::totp::TotpSecret;
use crate::clock::Clock;
use crate::crypto::{RandomError, fill_random};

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
    tokio::task::spawn_blocking(move || {
        argon2()?
            .hash_password_with_salt(password.as_bytes(), &salt)
            .map(|phc| phc.to_string())
            .map_err(|e| PasswordError::Internal(e.to_string()))
    })
    .await
    .map_err(|e| PasswordError::Internal(e.to_string()))?
}

/// Password credentials of accounts.
#[derive(Clone)]
pub struct Passwords {
    db: Db,
    sealer: Arc<dyn Sealer>,
    clock: Arc<dyn Clock>,
    /// Hash of a random password, verified when no real hash exists.
    dummy: Arc<OnceCell<String>>,
    verifications: Arc<AtomicU64>,
}

impl std::fmt::Debug for Passwords {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Passwords")
            .field("verifications", &self.hash_verifications())
            .finish_non_exhaustive()
    }
}

impl Passwords {
    /// The service on `db`, sealing with `sealer`.
    #[must_use]
    pub fn new(db: Db, sealer: Arc<dyn Sealer>, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            sealer,
            clock,
            dummy: Arc::new(OnceCell::new()),
            verifications: Arc::new(AtomicU64::new(0)),
        }
    }

    /// How many Argon2 verifications this service ran; every sign-in attempt
    /// runs exactly one.
    #[must_use]
    pub fn hash_verifications(&self) -> u64 {
        self.verifications.load(Ordering::Relaxed)
    }

    /// Sets `account`'s password together with the TOTP authenticator
    /// `secret`, confirmed by `code`; replaces any previous password and
    /// authenticator.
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
        let chars = password.chars().count();
        if chars < MIN_PASSWORD_CHARS {
            return Err(PasswordError::TooShort);
        }
        if chars > MAX_PASSWORD_CHARS {
            return Err(PasswordError::TooLong);
        }
        let step = secret
            .verify(code, self.clock.now_unix(), 0)
            .ok_or(PasswordError::InvalidTotpCode)?;
        let phc = hash(Zeroizing::new(password.to_owned())).await?;
        let sealed = self.sealer.seal(
            TOTP_SEAL_PURPOSE,
            account.uuid().as_bytes(),
            secret.as_bytes(),
        )?;
        let mut tx = self.db.instance_tx().await?;
        let inserted = sqlx::query(
            "INSERT INTO core.password_credentials \
               (account_id, phc, totp_secret_sealed, totp_last_step, updated_at) \
             SELECT id, $2, $3, $4, $5 FROM core.accounts WHERE id = $1 AND kind = 'person' \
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
        if inserted.rows_affected() == 0 {
            return Err(PasswordError::NotFound);
        }
        tx.commit().await?;
        Ok(())
    }

    /// Checks username, password and TOTP code together and returns the
    /// account. The code is spent: it never verifies again.
    ///
    /// # Errors
    ///
    /// [`PasswordError::LoginFailed`] for any wrong, unknown or disabled
    /// input, after one Argon2 verification either way.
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
            let dummy = self.dummy_hash().await?.clone();
            self.check(password, dummy).await?;
            return Err(PasswordError::LoginFailed);
        };
        if !self.check(password, phc).await? {
            return Err(PasswordError::LoginFailed);
        }
        let secret = TotpSecret::from_bytes(&Zeroizing::new(self.sealer.open(
            TOTP_SEAL_PURPOSE,
            account.uuid().as_bytes(),
            &sealed,
        )?))
        .ok_or_else(|| PasswordError::Internal("stored TOTP secret has the wrong length".into()))?;
        let Some(step) = secret.verify(code, self.clock.now_unix(), last_step) else {
            return Err(PasswordError::LoginFailed);
        };
        // Spends the step atomically: a concurrent sign-in with the same code
        // finds the step already taken.
        let mut tx = self.db.instance_tx().await?;
        let spent = sqlx::query(
            "UPDATE core.password_credentials SET totp_last_step = $2 \
             WHERE account_id = $1 AND totp_last_step < $2",
        )
        .bind(account)
        .bind(step)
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
        tokio::task::spawn_blocking(move || {
            Ok(argon2()?
                .verify_password(password.as_bytes(), phc.as_str())
                .is_ok())
        })
        .await
        .map_err(|e| PasswordError::Internal(e.to_string()))?
    }

    async fn dummy_hash(&self) -> Result<&String, PasswordError> {
        self.dummy
            .get_or_try_init(|| async {
                let mut random = [0u8; 32];
                fill_random(&mut random)?;
                hash(Zeroizing::new(URL_SAFE_NO_PAD.encode(random))).await
            })
            .await
    }
}
