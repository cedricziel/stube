//! The quota a write holds while it stages and commits (design decision 5): reserved as
//! the bytes arrive, so an over-quota write fails before it fills the staging disk, and
//! given back however the write ends, even when its future is dropped.

use std::path::PathBuf;

use stube_sdk::{AccountId, BlobError, BlobMeta, HouseholdId, TxScope};
use uuid::Uuid;

use crate::staging::Staged;
use crate::store::{BlobStore, Commit, Completing, problem};
use crate::usage;

/// How much more a growing write reserves at once, so a large write needs one quota
/// statement per 8 MiB rather than one per chunk.
const STEP: u64 = 8 * 1024 * 1024;

/// Bytes reserved for one write in `household` (and for `account`), with the write's
/// staging file. Dropped before [`Reservation::commit`] or [`Reservation::abort`]
/// finishes, it gives the bytes back and removes the file in a background task.
#[derive(Debug)]
pub struct Reservation {
    store: BlobStore,
    household: HouseholdId,
    account: Option<AccountId>,
    /// The upload this write belongs to, whose row then holds the bytes too.
    upload: Option<(AccountId, Uuid)>,
    path: PathBuf,
    bytes: u64,
    armed: bool,
}

impl Reservation {
    /// An empty reservation for a write staged at `path`.
    #[must_use]
    pub const fn new(
        store: BlobStore,
        household: HouseholdId,
        account: Option<AccountId>,
        path: PathBuf,
    ) -> Self {
        Self {
            store,
            household,
            account,
            upload: None,
            path,
            bytes: 0,
            armed: true,
        }
    }

    /// An empty reservation for the single-request upload `id`, staged at `path`.
    pub(crate) const fn for_upload(
        store: BlobStore,
        household: HouseholdId,
        account: AccountId,
        id: Uuid,
        path: PathBuf,
    ) -> Self {
        Self {
            store,
            household,
            account: Some(account),
            upload: Some((account, id)),
            path,
            bytes: 0,
            armed: true,
        }
    }

    /// The bytes reserved so far.
    #[must_use]
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Makes sure at least `total` bytes are reserved, taking up to 8 MiB more at a
    /// time and exactly what is missing when a quota has no room for the step.
    ///
    /// # Errors
    ///
    /// [`BlobError::InsufficientStorage`] when a quota has no room for `total`.
    pub async fn grow_to(&mut self, total: u64) -> Result<(), BlobError> {
        let Some(missing) = total.checked_sub(self.bytes).filter(|&n| n > 0) else {
            return Ok(());
        };
        let step = missing.max(STEP);
        match self.reserve(step).await {
            Err(BlobError::InsufficientStorage { .. }) if step > missing => {
                self.reserve(missing).await
            }
            other => other,
        }
    }

    async fn reserve(&mut self, bytes: u64) -> Result<(), BlobError> {
        // The staging volume, not just the quotas, bounds what this write may hold.
        if self.bytes.saturating_add(bytes) > self.store.settings().staging_available {
            return Err(BlobError::InsufficientStorage {
                scope: stube_sdk::QuotaScope::Instance,
            });
        }
        if let Some((account, id)) = self.upload {
            self.store
                .reserve_for_upload(self.household, account, id, bytes)
                .await?;
            self.bytes += bytes;
            return Ok(());
        }
        let scope = TxScope::for_job(self.household, "core.blobs.reserve");
        let quotas = self.store.settings().quotas;
        let mut tx = self.store.begin(&scope).await?;
        usage::reserve(tx.conn(), self.household, self.account, bytes, quotas).await?;
        tx.commit().await.map_err(problem)?;
        self.bytes += bytes;
        Ok(())
    }

    /// Commits `staged` with this reservation, which the commit releases; on failure the
    /// reservation is given back and the staging file removed.
    ///
    /// # Errors
    ///
    /// The commit's error.
    pub async fn commit(
        mut self,
        staged: &Staged,
        media_type: Option<&str>,
    ) -> Result<BlobMeta, BlobError> {
        let commit = Commit {
            household: self.household,
            account: self.account,
            staged,
            media_type,
            reserved: self.bytes,
            upload: None,
        };
        let result = self.store.commit(commit).await;
        match result {
            Ok(_) => self.armed = false,
            Err(_) => self.abort().await,
        }
        result
    }

    /// Completes the upload `id` this reservation was made for, returning its completion.
    /// From here on the upload's row owns the bytes and the staging file, so a failure or
    /// a dropped request leaves both for the expiry job to resume.
    ///
    /// # Errors
    ///
    /// The commit's error.
    pub(crate) async fn complete(
        mut self,
        staged: &Staged,
        account: AccountId,
        media_type: Option<&str>,
        id: Uuid,
    ) -> Result<serde_json::Value, BlobError> {
        self.armed = false;
        self.store
            .complete(
                self.household,
                account,
                staged,
                media_type,
                Completing { id, replay: None },
            )
            .await
    }

    /// Gives the reservation back and removes the staging file.
    pub async fn abort(mut self) {
        self.armed = false;
        release(
            self.store.clone(),
            self.household,
            self.account,
            self.upload,
            self.bytes,
            self.path.clone(),
        )
        .await;
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let cleanup = release(
            self.store.clone(),
            self.household,
            self.account,
            self.upload,
            self.bytes,
            std::mem::take(&mut self.path),
        );
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            drop(runtime.spawn(cleanup));
        } else {
            tracing::warn!(
                household = %self.household,
                bytes = self.bytes,
                "blob write dropped outside a runtime; scrub reconciles its reservation"
            );
        }
    }
}

/// Removes the staging file and gives `bytes` back; failures are logged, and scrub
/// reconciles the counters.
async fn release(
    store: BlobStore,
    household: HouseholdId,
    account: Option<AccountId>,
    upload: Option<(AccountId, Uuid)>,
    bytes: u64,
    path: PathBuf,
) {
    if !path.as_os_str().is_empty() {
        match tokio::fs::remove_file(&path).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!(path = %path.display(), error = %e, "could not remove staging file");
            }
            _ => {}
        }
    }
    if bytes == 0 {
        return;
    }
    let scope = TxScope::for_job(household, "core.blobs.reserve");
    let result = async {
        if let Some((account, id)) = upload {
            return store
                .release_for_upload(household, account, id, bytes)
                .await;
        }
        let mut tx = store.begin(&scope).await?;
        usage::unreserve(tx.conn(), household, account, bytes).await?;
        tx.commit().await.map_err(problem)
    };
    if let Err(error) = result.await {
        tracing::warn!(%household, bytes, %error, "could not give back a blob reservation");
    }
}
