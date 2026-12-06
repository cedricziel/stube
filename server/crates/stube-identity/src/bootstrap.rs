//! First-run bootstrap (the `accounts` spec): while no active instance admin
//! exists, every start creates a one-time setup token, logs the `/setup` URL
//! and writes the token to `<server.data_dir>/setup-token` (mode 0600). Only
//! the token's hash is stored, in `core.one_time_links`. `/setup` with the
//! token creates the first account (instance admin) and household in one
//! transaction and uses the token up.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use stube_db::{Db, DbError};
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
    /// The token is unknown or used, or an instance admin exists.
    #[error("setup is not available")]
    Unavailable,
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
        sqlx::query("DELETE FROM core.one_time_links WHERE kind = 'setup'")
            .execute(tx.conn())
            .await?;
        if admin_exists(&mut tx).await? {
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
        // The file first: a token nobody can read must not become the
        // only valid one.
        self.write_token_file(token.expose())?;
        tx.commit().await?;
        let mut url = self
            .public_url
            .join("/setup")
            .map_err(std::io::Error::other)?;
        url.set_query(Some(&format!("token={}", token.expose())));
        Ok(Some(url.to_string()))
    }

    /// Whether setup is done: an active instance admin exists.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Db`].
    pub async fn is_done(&self) -> Result<bool, BootstrapError> {
        let mut tx = self.db.instance_tx().await?;
        let done = admin_exists(&mut tx).await?;
        tx.commit().await?;
        Ok(done)
    }

    /// Whether `token` is the current, unused setup token and no admin
    /// exists yet.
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
        let valid = valid && !admin_exists(&mut tx).await?;
        tx.commit().await?;
        Ok(valid)
    }

    /// Uses up `token` to create `first` as instance admin and owner of the
    /// first household, all in one transaction, then deletes the token
    /// file.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Unavailable`] for an unknown or used token or once
    /// an admin exists (also for the loser of two racing submissions), or
    /// [`BootstrapError::Account`] for an invalid username, display name or
    /// household name.
    pub async fn complete(
        &self,
        token: &str,
        first: &FirstAdmin,
    ) -> Result<AccountId, BootstrapError> {
        let token =
            OpaqueToken::parse(OpaqueKind::Bare, token).ok_or(BootstrapError::Unavailable)?;
        let mut tx = self.db.instance_tx().await?;
        // Locks the token: a racing submission waits, then finds it used.
        let link: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM core.one_time_links \
             WHERE kind = 'setup' AND token_hash = $1 AND used_at IS NULL FOR UPDATE",
        )
        .bind(token.hash().as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await?;
        let Some(link) = link else {
            return Err(BootstrapError::Unavailable);
        };
        if admin_exists(&mut tx).await? {
            return Err(BootstrapError::Unavailable);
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

async fn admin_exists(tx: &mut stube_db::InstanceTx) -> Result<bool, BootstrapError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.accounts WHERE instance_admin AND status = 'active')",
    )
    .fetch_one(tx.conn())
    .await?)
}
