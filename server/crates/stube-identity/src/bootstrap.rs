//! First-run bootstrap (the `accounts` spec): until an active instance admin
//! with a sign-in method exists, every start creates a one-time setup token,
//! logs the `/setup` URL and writes the token to
//! `<server.data_dir>/setup-token` (mode 0600). Only the token's hash is
//! stored, in `core.one_time_links`. `/setup` with the token creates the
//! first account (instance admin) and household in one transaction and uses
//! the token up; the admin then enrols a credential in a restricted
//! session. Until that happens, setup is not done: a restart issues a new
//! token, and `/setup` resumes with the same admin instead of creating
//! another.

use crate::sign_out::end_sign_ins;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use time::OffsetDateTime;

use stube_db::{Db, DbError, InstanceTx};
use stube_sdk::AccountId;
use uuid::Uuid;
use webauthn_rs::prelude::Url;

use crate::accounts::{AccountError, Accounts, NewAccount};
use crate::crypto::{OpaqueKind, OpaqueToken, RandomError};

/// The token file's name in the data directory.
pub const TOKEN_FILE: &str = "setup-token";

/// Bootstrap failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BootstrapError {
    /// The token is unknown, or setup is done.
    #[error("setup is not available")]
    Unavailable,
    /// The token was valid but was used meanwhile (a racing submission).
    #[error("setup was completed meanwhile")]
    AlreadyUsed,
    /// The account or household could not be created as entered.
    #[error(transparent)]
    Account(AccountError),
    /// The token file could not be written.
    #[error("the setup token file could not be written: {0}")]
    File(#[from] std::io::Error),
    /// The operating system's random number generator failed.
    #[error(transparent)]
    Random(#[from] RandomError),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for BootstrapError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

impl From<AccountError> for BootstrapError {
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::Db(e) => Self::Db(e),
            other => Self::Account(other),
        }
    }
}

/// What `/setup` creates.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct FirstAdmin {
    /// The admin's username.
    pub username: String,
    /// The admin's display name.
    pub display_name: String,
    /// The first household's name.
    pub household: String,
}

impl FirstAdmin {
    /// The admin and household as entered.
    #[must_use]
    pub fn new(username: &str, display_name: &str, household: &str) -> Self {
        Self {
            username: username.into(),
            display_name: display_name.into(),
            household: household.into(),
        }
    }
}

/// The first-run bootstrap.
#[derive(Debug, Clone)]
pub struct Bootstrap {
    db: Db,
    data_dir: PathBuf,
    public_url: Url,
}

impl Bootstrap {
    /// Bootstrap for the instance at `public_url` keeping its token file in
    /// `data_dir`.
    #[must_use]
    pub fn new(db: Db, data_dir: PathBuf, public_url: Url) -> Self {
        Self {
            db,
            data_dir,
            public_url,
        }
    }

    fn token_file(&self) -> PathBuf {
        self.data_dir.join(TOKEN_FILE)
    }

    /// Runs at every start. While no active instance admin exists, replaces
    /// any earlier setup token with a new one, writes it to the token file
    /// and returns the `/setup` URL to log. Otherwise removes leftover
    /// tokens and the file and returns `None`.
    ///
    /// # Errors
    ///
    /// [`BootstrapError`] when the database, randomness or the file fails.
    pub async fn prepare(&self) -> Result<Option<String>, BootstrapError> {
        let mut tx = self.db.instance_tx().await?;
        // Two processes starting together issue one token, not two.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('stube/identity/setup', 0))")
            .execute(tx.conn())
            .await?;
        // Used tokens stay as the record of who completed setup.
        sqlx::query("DELETE FROM core.one_time_links WHERE kind = 'setup' AND used_at IS NULL")
            .execute(tx.conn())
            .await?;
        if setup_done(&mut tx).await? {
            tx.commit().await?;
            self.remove_token_file();
            return Ok(None);
        }
        let token = OpaqueToken::generate(OpaqueKind::Bare)?;
        sqlx::query(
            "INSERT INTO core.one_time_links (id, kind, token_hash) VALUES ($1, 'setup', $2)",
        )
        .bind(Uuid::now_v7())
        .bind(token.hash().as_bytes().as_slice())
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        // After the commit, so the file never holds a token that is not
        // valid; the logged URL carries the token even if the file fails.
        if let Err(error) = self.write_token_file(token.expose()) {
            tracing::warn!(%error, "could not write the setup token file; use the logged URL");
        }
        let mut url = self
            .public_url
            .join("/setup")
            .map_err(std::io::Error::other)?;
        url.set_query(Some(&format!("token={}", token.expose())));
        Ok(Some(url.to_string()))
    }

    /// The admin a token resumes: setup created it, but it has no sign-in
    /// method yet. `None` when setup has not created an admin.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Db`].
    pub async fn pending_admin(&self) -> Result<Option<AccountId>, BootstrapError> {
        let mut tx = self.db.instance_tx().await?;
        let admin = pending_admin(&mut tx).await?;
        tx.commit().await?;
        Ok(admin)
    }

    /// Whether `token` is the current, unused setup token and setup is not
    /// done.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Db`].
    pub async fn check(&self, token: &str) -> Result<bool, BootstrapError> {
        let Some(token) = OpaqueToken::parse(OpaqueKind::Bare, token) else {
            return Ok(false);
        };
        let mut tx = self.db.instance_tx().await?;
        let valid: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.one_time_links \
                            WHERE kind = 'setup' AND token_hash = $1 AND used_at IS NULL)",
        )
        .bind(token.hash().as_bytes().as_slice())
        .fetch_one(tx.conn())
        .await?;
        let valid = valid && !setup_done(&mut tx).await?;
        tx.commit().await?;
        Ok(valid)
    }

    /// Uses up `token` to create `first` as instance admin and owner of the
    /// first household, all in one transaction, then deletes the token
    /// file. When setup already created an admin that has no sign-in method
    /// yet, returns that admin instead (`first` is ignored), so a lost
    /// session never locks the instance out.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Unavailable`] for an unknown token or once setup is
    /// done, [`BootstrapError::AlreadyUsed`] for the loser of two racing
    /// submissions, or [`BootstrapError::Account`] for an invalid username,
    /// display name or household name.
    pub async fn complete(
        &self,
        token: &str,
        first: &FirstAdmin,
    ) -> Result<AccountId, BootstrapError> {
        let token =
            OpaqueToken::parse(OpaqueKind::Bare, token).ok_or(BootstrapError::Unavailable)?;
        let mut tx = self.db.instance_tx().await?;
        // Locks the token: a racing submission waits, then finds it used.
        let link: Option<(Uuid, bool)> = sqlx::query_as(
            "SELECT id, used_at IS NOT NULL FROM core.one_time_links \
             WHERE kind = 'setup' AND token_hash = $1 FOR UPDATE",
        )
        .bind(token.hash().as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await?;
        let link = match link {
            None => return Err(BootstrapError::Unavailable),
            Some((_, true)) => return Err(BootstrapError::AlreadyUsed),
            Some((id, false)) => id,
        };
        if setup_done(&mut tx).await? {
            return Err(BootstrapError::Unavailable);
        }
        if let Some(admin) = pending_admin(&mut tx).await? {
            sqlx::query(
                "UPDATE core.one_time_links SET used_at = now(), account_id = $2 WHERE id = $1",
            )
            .bind(link)
            .bind(admin)
            .execute(tx.conn())
            .await?;
            tx.commit().await?;
            self.remove_token_file();
            return Ok(admin);
        }
        let mut admin = NewAccount::person(&first.username, &first.display_name);
        admin.instance_admin = true;
        let account = Accounts::create_in(&mut tx, admin).await?;
        Accounts::create_household_in(&mut tx, account.id, &first.household).await?;
        sqlx::query(
            "UPDATE core.one_time_links SET used_at = now(), account_id = $2 WHERE id = $1",
        )
        .bind(link)
        .bind(account.id)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        self.remove_token_file();
        Ok(account.id)
    }

    /// Writes the token file atomically with mode 0600.
    fn write_token_file(&self, token: &str) -> Result<(), std::io::Error> {
        std::fs::create_dir_all(&self.data_dir)?;
        let temporary = self.data_dir.join(format!("{TOKEN_FILE}.tmp"));
        match std::fs::remove_file(&temporary) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(token.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        std::fs::rename(&temporary, self.token_file())
    }

    fn remove_token_file(&self) {
        match std::fs::remove_file(self.token_file()) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!(%error, "could not delete the setup token file");
            }
            _ => {}
        }
    }
}

/// How long a recovery link works.
const RECOVERY_LINK_LIFE: time::Duration = time::Duration::HOUR;

/// Whether the recovery link `l` of the account `a` works at `$1`. One an instance admin
/// made ends with that admin's rights, and never opens another administrator's account.
macro_rules! live_link {
    () => {
        "l.kind = 'recovery' AND l.used_at IS NULL AND l.expires_at > $1 \
         AND a.status = 'active' AND (l.issued_by IS NULL OR (NOT a.instance_admin \
           AND EXISTS (SELECT 1 FROM core.accounts i WHERE i.id = l.issued_by \
                       AND i.instance_admin AND i.status = 'active')))"
    };
}
pub(crate) use live_link;

/// A new recovery link. Its URL is a secret, so it has no `Debug`.
pub(crate) struct RecoveryLink {
    /// The `/recover/{token}` URL.
    pub(crate) url: String,
    /// When it stops working.
    pub(crate) expires_at: OffsetDateTime,
}

/// Makes a recovery link for the active person `account`, whose row `tx` has locked, and
/// records it in the audit; `issued_by` is `None` for one made on the server host.
pub(crate) async fn issue_recovery_link_in(
    tx: &mut InstanceTx,
    public_url: &Url,
    account: AccountId,
    issued_by: Option<AccountId>,
    now: OffsetDateTime,
) -> Result<RecoveryLink, BootstrapError> {
    revoke_recovery_link_in(tx, account, now).await?;
    let token = OpaqueToken::generate(OpaqueKind::Bare)?;
    // The audit entry shares the link's ID, so using the link finds it.
    let id = Uuid::now_v7();
    let expires_at = now + RECOVERY_LINK_LIFE;
    sqlx::query(
        "INSERT INTO core.one_time_links (id, kind, token_hash, account_id, issued_by, expires_at) \
         VALUES ($1, 'recovery', $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(token.hash().as_bytes().as_slice())
    .bind(account)
    .bind(issued_by)
    .bind(expires_at)
    .execute(tx.conn())
    .await?;
    sqlx::query(
        "INSERT INTO core.recovery_audit (id, account_id, issued_by, issued_at) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(account)
    .bind(issued_by)
    .bind(now)
    .execute(tx.conn())
    .await?;
    let url = public_url
        .join(&format!("/recover/{}", token.expose()))
        .map_err(std::io::Error::other)?;
    Ok(RecoveryLink {
        url: url.into(),
        expires_at,
    })
}

/// Deletes the unused recovery link of `account`; whether there was one that had not
/// expired at `now`.
pub(crate) async fn revoke_recovery_link_in(
    tx: &mut InstanceTx,
    account: AccountId,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let waiting: Vec<bool> = sqlx::query_scalar(
        "DELETE FROM core.one_time_links \
         WHERE kind = 'recovery' AND account_id = $1 AND used_at IS NULL \
         RETURNING expires_at > $2",
    )
    .bind(account)
    .bind(now)
    .fetch_all(tx.conn())
    .await?;
    Ok(waiting.contains(&true))
}

impl Bootstrap {
    /// A `/recover/{token}` URL that lets the person `username` add a sign-in method,
    /// once and within an hour; it replaces an earlier unused one. The account's recovery
    /// audit records it.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Unavailable`] when no active person has that name, or the
    /// database or randomness fails.
    pub async fn issue_recovery_link(
        &self,
        username: &str,
        now: OffsetDateTime,
    ) -> Result<String, BootstrapError> {
        let username = username.trim().to_lowercase();
        let mut tx = self.db.instance_tx().await?;
        let account: Option<AccountId> = sqlx::query_scalar(
            "SELECT id FROM core.accounts \
             WHERE username = $1 AND kind = 'person' AND status = 'active' FOR UPDATE",
        )
        .bind(username)
        .fetch_optional(tx.conn())
        .await?;
        let account = account.ok_or(BootstrapError::Unavailable)?;
        let link = issue_recovery_link_in(&mut tx, &self.public_url, account, None, now).await?;
        tx.commit().await?;
        Ok(link.url)
    }

    /// Whether `token` is an unused recovery link that still works at `now`.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Db`].
    pub async fn check_recovery_link(
        &self,
        token: &str,
        now: OffsetDateTime,
    ) -> Result<bool, BootstrapError> {
        let Some(token) = OpaqueToken::parse(OpaqueKind::Bare, token) else {
            return Ok(false);
        };
        let mut tx = self.db.instance_tx().await?;
        let valid = sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM core.one_time_links l \
                            JOIN core.accounts a ON a.id = l.account_id \
                            WHERE l.token_hash = $2 AND ",
            live_link!(),
            ")"
        ))
        .bind(now)
        .bind(token.hash().as_bytes().as_slice())
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(valid)
    }

    /// Uses up the recovery link `token`, ends the browser sessions and refresh families of
    /// its account and returns the account; `None` when the link no longer works. Every
    /// credential stays.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Db`].
    pub async fn use_recovery_link(
        &self,
        token: &str,
        now: OffsetDateTime,
    ) -> Result<Option<AccountId>, BootstrapError> {
        let Some(token) = OpaqueToken::parse(OpaqueKind::Bare, token) else {
            return Ok(None);
        };
        let mut tx = self.db.instance_tx().await?;
        let used: Option<(AccountId, Uuid, OffsetDateTime)> = sqlx::query_as(concat!(
            "UPDATE core.one_time_links l SET used_at = $1 FROM core.accounts a \
             WHERE l.token_hash = $2 AND a.id = l.account_id AND ",
            live_link!(),
            " RETURNING a.id, l.id, l.expires_at"
        ))
        .bind(now)
        .bind(token.hash().as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await?;
        if let Some((account, link, expires_at)) = used {
            // An entry from an older version has an ID of its own; its time finds it.
            sqlx::query(
                "UPDATE core.recovery_audit SET used_at = $2 \
                 WHERE id = (SELECT id FROM core.recovery_audit \
                             WHERE account_id = $1 AND used_at IS NULL \
                               AND (id = $3 OR issued_at = $4) \
                             ORDER BY id = $3 DESC, id DESC LIMIT 1)",
            )
            .bind(account)
            .bind(now)
            .bind(link)
            .bind(expires_at - RECOVERY_LINK_LIFE)
            .execute(tx.conn())
            .await?;
            end_sign_ins(&mut tx, account, None).await?;
        }
        tx.commit().await?;
        Ok(used.map(|(account, ..)| account))
    }
}

/// Whether setup is done: an active instance admin with a sign-in method
/// (an unflagged passkey or a password) exists.
async fn setup_done(tx: &mut InstanceTx) -> Result<bool, BootstrapError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.accounts a \
                        WHERE a.instance_admin AND a.status = 'active' AND ( \
                          EXISTS (SELECT 1 FROM core.passkeys p \
                                  WHERE p.account_id = a.id AND NOT p.possibly_cloned) \
                          OR EXISTS (SELECT 1 FROM core.password_credentials c \
                                     WHERE c.account_id = a.id)))",
    )
    .fetch_one(tx.conn())
    .await?)
}

/// The active instance admin a used setup token created, while it has no
/// sign-in method.
async fn pending_admin(tx: &mut InstanceTx) -> Result<Option<AccountId>, BootstrapError> {
    Ok(sqlx::query_scalar(
        "SELECT a.id FROM core.one_time_links l JOIN core.accounts a ON a.id = l.account_id \
         WHERE l.kind = 'setup' AND l.used_at IS NOT NULL \
           AND a.instance_admin AND a.status = 'active' \
         ORDER BY l.used_at LIMIT 1",
    )
    .fetch_optional(tx.conn())
    .await?)
}
