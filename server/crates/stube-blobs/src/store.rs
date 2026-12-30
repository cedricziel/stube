//! The commit sequence every blob goes through, from an upload or from `put` (design
//! decision 5, steps 3 to 5): decide under the per-blob advisory lock, publish without
//! any lock or transaction, then finish.

use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use object_store::{ObjectStoreExt, PutPayload, WriteMultipart};
use sqlx::PgConnection;
use stube_db::{Db, InstanceTx, ModuleTxSource};
use stube_sdk::events::{Events, NewEvent};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{AccountId, BlobError, BlobHash, BlobMeta, GlobalId, HouseholdId};
use time::OffsetDateTime;
use tokio::io::AsyncReadExt;

use crate::backend::Backend;
use crate::config::BlobsConfig;
use crate::layout::object_key;
use crate::space;
use crate::staging::Staged;
use crate::usage::{self, DefaultQuotas, backend};

/// Content up to this size is published with one `put`, larger content in parts.
const SINGLE_PUT: u64 = 8 * 1024 * 1024;
/// The size of each part.
const PART: usize = 8 * 1024 * 1024;
/// The size of each read from the staging file while publishing in parts.
const READ: usize = 1024 * 1024;

/// The settings the store applies, from `[blobs]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreSettings {
    /// `blobs.max_upload_size`.
    pub max_size: u64,
    /// `blobs.claim_ttl`.
    pub claim_ttl: Duration,
    /// `blobs.upload_expiry`.
    pub upload_expiry: Duration,
    /// `blobs.gc_grace`.
    pub gc_grace: Duration,
    /// `blobs.gc_delete`.
    pub gc_delete: bool,
    /// The default quotas.
    pub quotas: DefaultQuotas,
}

impl From<&BlobsConfig> for StoreSettings {
    fn from(config: &BlobsConfig) -> Self {
        Self {
            max_size: config.max_upload_size.0,
            claim_ttl: config.claim_ttl,
            upload_expiry: config.upload_expiry,
            gc_grace: config.gc_grace,
            gc_delete: config.gc_delete,
            quotas: DefaultQuotas {
                household: config.default_household_quota,
                account: config.default_account_quota,
            },
        }
    }
}

/// The blob store: the database rows and the backend's objects, kept in step.
#[derive(Debug, Clone)]
pub struct BlobStore {
    inner: Arc<Inner>,
}

struct Inner {
    db: Db,
    tx: ModuleTxSource,
    backend: Backend,
    settings: StoreSettings,
    /// The core's event service, for `blob.corrupted`; set once the host built it.
    events: OnceLock<Arc<dyn Events>>,
    /// What the last collection could free.
    reclaimable: crate::gc::Reclaimable,
    orphans: crate::orphans::State,
    /// The id of the storage's marker, once the storage was recognized.
    storage_id: OnceLock<uuid::Uuid>,
}

impl fmt::Debug for Inner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inner")
            .field("backend", &self.backend)
            .field("settings", &self.settings)
            .field("events", &self.events.get().is_some())
            .finish_non_exhaustive()
    }
}

/// One commit: content staged for `household`, with `reserved` bytes reserved for it at
/// both quota levels, claimed and charged to `account` when set.
#[derive(Debug, Clone, Copy)]
pub struct Commit<'a> {
    /// The household.
    pub household: HouseholdId,
    /// The account that uploads it; `None` for jobs.
    pub account: Option<AccountId>,
    /// The staged content.
    pub staged: &'a Staged,
    /// The media type the writer gave.
    pub media_type: Option<&'a str>,
    /// The bytes reserved for this write, released when it finishes.
    pub reserved: u64,
    /// The upload this commit completes, which owns its own reservation.
    pub upload: Option<Completing<'a>>,
}

/// The `committing` upload a commit completes.
#[derive(Debug, Clone, Copy)]
pub struct Completing<'a> {
    /// The upload.
    pub id: uuid::Uuid,
    /// The append that completed it, to replay.
    pub(crate) replay: Option<&'a crate::append::Idem>,
}

impl Completing<'_> {
    /// Upload `id`, with no append to replay.
    pub(crate) const fn new(id: uuid::Uuid) -> Self {
        Self { id, replay: None }
    }
}

/// What the decide step found.
enum Decision {
    /// The object is stored and intact: finish in the same transaction.
    Deduplicated,
    /// The object must be (re)written first.
    Publish,
}

/// The advisory-lock key of `hash` in `household`: the first 8 bytes of
/// `blake3(household ‖ hash)`, read as a big-endian `i64`.
#[must_use]
pub fn lock_key(household: HouseholdId, hash: &BlobHash) -> i64 {
    let mut hasher = blake3::Hasher::new();
    hasher.update(household.uuid().as_bytes());
    hasher.update(hash.as_bytes());
    let digest = hasher.finalize();
    let mut first = [0; 8];
    first.copy_from_slice(&digest.as_bytes()[..8]);
    i64::from_be_bytes(first)
}

impl BlobStore {
    /// A store over `db` and `backend`.
    #[must_use]
    pub fn new(db: Db, backend: Backend, settings: StoreSettings) -> Self {
        Self {
            inner: Arc::new(Inner {
                tx: ModuleTxSource::core(db.clone()),
                db,
                backend,
                settings,
                events: OnceLock::new(),
                reclaimable: crate::gc::Reclaimable::default(),
                orphans: crate::orphans::State::default(),
                storage_id: OnceLock::new(),
            }),
        }
    }

    /// The settings.
    #[must_use]
    pub fn settings(&self) -> StoreSettings {
        self.inner.settings
    }

    /// The backend.
    #[must_use]
    pub fn backend(&self) -> &Backend {
        &self.inner.backend
    }

    /// Publishes `blob.corrupted` through `events`; later calls change nothing.
    pub fn set_events(&self, events: Arc<dyn Events>) {
        let _ = self.inner.events.set(events);
    }

    /// A transaction bound to `scope`'s household, on the core tables.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database fails.
    pub async fn begin(&self, scope: &TxScope) -> Result<HouseholdTx, BlobError> {
        self.inner.tx.begin(scope).await.map_err(problem)
    }

    /// A transaction over the rows of every household, for the instance jobs and the
    /// core services that count across households.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database fails.
    pub async fn instance_tx(&self) -> Result<InstanceTx, BlobError> {
        self.inner
            .db
            .instance_tx()
            .await
            .map_err(|error| BlobError::Backend(error.to_string()))
    }

    pub(crate) fn storage_id(&self) -> &OnceLock<uuid::Uuid> {
        &self.inner.storage_id
    }

    pub(crate) fn orphan_state(&self) -> &crate::orphans::State {
        &self.inner.orphans
    }

    pub(crate) fn reclaimable(&self) -> &crate::gc::Reclaimable {
        &self.inner.reclaimable
    }

    /// Whether `owner`, an object of any module, references `hash` in `tx`'s household.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database fails.
    pub async fn referenced(
        &self,
        tx: &mut HouseholdTx,
        hash: &BlobHash,
        owner: &GlobalId,
    ) -> Result<bool, BlobError> {
        crate::refs::references(tx, hash, owner).await
    }

    /// Drops every reference of `owner`, for the core's own owners.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database fails.
    pub async fn release(&self, tx: &mut HouseholdTx, owner: &GlobalId) -> Result<(), BlobError> {
        crate::refs::release(tx, owner, None).await.map(|_| ())
    }

    /// Commits staged content: stores it once per household, marks it present, claims
    /// and charges it to the account, and releases the reservation. The staging file is
    /// removed once the commit is durable.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database or the backend fails; the reservation
    /// is then still held, and the caller releases it.
    pub async fn commit(&self, commit: Commit<'_>) -> Result<BlobMeta, BlobError> {
        self.commit_with(commit).await.map(|(meta, _)| meta)
    }

    /// [`BlobStore::commit`] for `upload`, which it marks `complete` in the transaction
    /// that finishes the blob; returns the completion the upload answers with. After an
    /// error the upload is still `committing`, with its reservation and staging file.
    pub(crate) async fn complete(
        &self,
        household: HouseholdId,
        account: AccountId,
        staged: &Staged,
        media_type: Option<&str>,
        upload: Completing<'_>,
    ) -> Result<serde_json::Value, BlobError> {
        let (_, completion) = self
            .commit_with(Commit {
                household,
                account: Some(account),
                staged,
                media_type,
                reserved: 0,
                upload: Some(upload),
            })
            .await?;
        completion.ok_or_else(|| BlobError::Backend("an upload finished unanswered".into()))
    }

    async fn commit_with(
        &self,
        commit: Commit<'_>,
    ) -> Result<(BlobMeta, Option<serde_json::Value>), BlobError> {
        let scope = TxScope::for_job(commit.household, "core.blobs.commit");
        let hash = commit.staged.digests.blake3;

        self.check_storage().await?;
        let mut tx = self.begin(&scope).await?;
        if matches!(self.decide(&mut tx, &commit).await?, Decision::Publish) {
            // Committing releases the advisory lock; the bytes go out without it.
            tx.commit().await.map_err(problem)?;
            if let Err(e) = self.publish(commit.household, commit.staged).await {
                self.abandon(
                    commit.household,
                    &hash,
                    commit.upload.map(|upload| upload.id),
                )
                .await;
                return Err(e);
            }
            tx = self.begin(&scope).await?;
        }
        let completion = self.finish(&mut tx, &commit).await?;
        let meta = meta(tx.conn(), commit.household, &hash).await?;
        tx.commit().await.map_err(problem)?;
        // A leftover staging file is only disk space; the expiry job removes it.
        commit.staged.remove().await.ok();
        Ok((meta, completion))
    }

    /// Step 3: under the per-blob advisory lock, inserts a `pending` row for new
    /// content, or decides between dedup and healing for a known one. Before a publish it
    /// records the hash on the upload, so a recovery finds the row this leaves behind.
    ///
    /// Every transaction here locks in this order: the advisory lock, the blob row, the
    /// upload row, the household's usage row, the account's usage row.
    async fn decide(
        &self,
        tx: &mut HouseholdTx,
        commit: &Commit<'_>,
    ) -> Result<Decision, BlobError> {
        let household = commit.household;
        let staged = commit.staged;
        let hash = staged.digests.blake3;
        let conn = tx.conn();
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(lock_key(household, &hash))
            .execute(&mut *conn)
            .await
            .map_err(backend)?;
        let state: Option<String> = sqlx::query_scalar(
            "SELECT state FROM core.blobs WHERE household_id = $1 AND hash = $2 FOR UPDATE",
        )
        .bind(household.uuid())
        .bind(hash.as_bytes().as_slice())
        .fetch_optional(&mut *conn)
        .await
        .map_err(backend)?;

        match state.as_deref() {
            None => {
                let size = i64::try_from(staged.len).map_err(|_| BlobError::TooLarge {
                    max: self.inner.settings.max_size,
                })?;
                sqlx::query(
                    "INSERT INTO core.blobs \
                     (household_id, hash, size, sha256, media_type, state, pending_since) \
                     VALUES ($1, $2, $3, $4, $5, 'pending', now())",
                )
                .bind(household.uuid())
                .bind(hash.as_bytes().as_slice())
                .bind(size)
                .bind(staged.digests.sha256.as_slice())
                .bind(commit.media_type)
                .execute(&mut *conn)
                .await
                .map_err(backend)?;
                record_hash(conn, commit).await?;
                add_used(conn, household, None, size).await?;
                Ok(Decision::Publish)
            }
            Some("present") => {
                let key = object_key(household, &hash);
                let found = self.inner.backend.store().head(&key).await;
                // The disk may have gone since the commit began.
                self.check_storage().await?;
                match found {
                    Ok(object) if object.size == staged.len => Ok(Decision::Deduplicated),
                    Ok(_) | Err(object_store::Error::NotFound { .. }) => {
                        set_pending(conn, household, &hash).await?;
                        record_hash(conn, commit).await?;
                        Ok(Decision::Publish)
                    }
                    Err(e) => Err(BlobError::Backend(e.to_string())),
                }
            }
            // For a `pending` row the time starts again, so that a leftover of an earlier
            // commit is not given up as old while this one writes it.
            Some(_) => {
                set_pending(conn, household, &hash).await?;
                record_hash(conn, commit).await?;
                Ok(Decision::Publish)
            }
        }
    }

    /// Step 4: writes the staged file to its key and checks the stored size. Holds no
    /// lock and no transaction; content-addressed writes are idempotent.
    async fn publish(&self, household: HouseholdId, staged: &Staged) -> Result<(), BlobError> {
        let store = self.inner.backend.store();
        let key = object_key(household, &staged.digests.blake3);
        if !self.inner.backend.can_publish(staged.len) {
            return Err(space::full());
        }
        let io = |e: std::io::Error| space::failed("staging file", &e);
        let os = |e: object_store::Error| space::failed("blob store", &e);
        let mut file = tokio::fs::File::open(&staged.path).await.map_err(io)?;
        if staged.len <= SINGLE_PUT {
            let mut bytes = Vec::with_capacity(usize::try_from(staged.len).unwrap_or(0));
            file.read_to_end(&mut bytes).await.map_err(io)?;
            store.put(&key, PutPayload::from(bytes)).await.map_err(os)?;
        } else {
            let upload = store.put_multipart(&key).await.map_err(os)?;
            let mut writer = WriteMultipart::new_with_chunk_size(upload, PART);
            let mut buffer = vec![0; READ];
            let written = async {
                loop {
                    let n = file.read(&mut buffer).await.map_err(io)?;
                    if n == 0 {
                        return Ok(());
                    }
                    writer.wait_for_capacity(2).await.map_err(os)?;
                    writer.write(&buffer[..n]);
                }
            }
            .await;
            if let Err(e) = written {
                // Leaves no incomplete multipart upload behind on S3.
                writer.abort().await.ok();
                return Err(e);
            }
            writer.finish().await.map_err(os)?;
        }
        // Looked for after the marker: what went below an absent disk is hidden once the
        // disk is back.
        self.check_storage().await?;
        let stored = store.head(&key).await.map_err(os)?;
        if stored.size == staged.len {
            Ok(())
        } else {
            Err(BlobError::Backend(format!(
                "published {key} has {} bytes, expected {}",
                stored.size, staged.len
            )))
        }
    }

    /// Marks `hash` corrupt after a read found its object altered, and publishes
    /// `dev.stube.core.blob.corrupted` with the owners that referenced it. A row that is
    /// no longer `present` (healed or collected meanwhile) is left alone.
    pub(crate) async fn corrupt(
        &self,
        household: HouseholdId,
        hash: &BlobHash,
        seen: Option<OffsetDateTime>,
    ) -> Result<(), BlobError> {
        let scope = TxScope::for_job(household, "core.blobs.read");
        let mut tx = self.begin(&scope).await?;
        // The same lock the commit sequence takes, so no publish starts while the object
        // is re-checked and the row is not in the middle of a heal.
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(lock_key(household, hash))
            .execute(tx.conn())
            .await
            .map_err(backend)?;
        let row: Option<(String, Option<OffsetDateTime>, i64)> = sqlx::query_as(
            "SELECT state, last_verified_at, size FROM core.blobs \
             WHERE household_id = $1 AND hash = $2 FOR UPDATE",
        )
        .bind(household.uuid())
        .bind(hash.as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await
        .map_err(backend)?;
        // Gone or already handled, or being healed right now: nothing to mark.
        let Some((state, verified_at, size)) = row else {
            return tx.commit().await.map_err(problem);
        };
        if state != "present" {
            return tx.commit().await.map_err(problem);
        }
        // Another commit finished since this read opened the object. If it replaced the
        // bytes, they may be the blob now; confirm against the object itself, because a
        // same-size dedup bumps this value without touching them.
        if verified_at != seen
            && self
                .object_matches(household, hash, u64::try_from(size).unwrap_or(0))
                .await?
        {
            return tx.commit().await.map_err(problem);
        }
        sqlx::query(
            "UPDATE core.blobs SET state = 'corrupt', pending_since = NULL \
             WHERE household_id = $1 AND hash = $2 AND state = 'present'",
        )
        .bind(household.uuid())
        .bind(hash.as_bytes().as_slice())
        .execute(tx.conn())
        .await
        .map_err(backend)?;
        if let Some(events) = self.inner.events.get() {
            let owners: Vec<String> = sqlx::query_as::<_, (String, String, uuid::Uuid)>(
                "SELECT owner_module, owner_type, owner_id FROM core.blob_refs \
                 WHERE household_id = $1 AND hash = $2",
            )
            .bind(household.uuid())
            .bind(hash.as_bytes().as_slice())
            .fetch_all(tx.conn())
            .await
            .map_err(backend)?
            .into_iter()
            .filter_map(|(module, ty, id)| GlobalId::from_parts(&module, &ty, id).ok())
            .map(|owner| owner.to_string())
            .collect();
            let data = serde_json::json!({
                "blake3": hash.to_string(),
                "size": size,
                "state": "corrupt",
                "owners": owners,
            })
            .to_string();
            let subject = GlobalId::from_parts(stube_sdk::CORE_ID, "household", household.uuid())
                .map_err(|e| BlobError::Backend(e.to_string()))?;
            if let Err(error) = events
                .publish(&mut tx, NewEvent::new(crate::BLOB_CORRUPTED, subject, data))
                .await
            {
                tracing::warn!(%household, %hash, %error, "could not publish blob.corrupted");
            }
        }
        tx.commit().await.map_err(problem)
    }

    /// Gives up a commit whose publish failed: under the blob's lock, deletes the
    /// `pending` row it inserted (and its household bytes) unless something holds the
    /// blob or another upload is committing it; a held blob goes back to `missing`, for
    /// the next upload to heal. `upload` is the one that failed, which does not count as
    /// another. Failures are logged, scrub reconciles what is left.
    pub(crate) async fn abandon(
        &self,
        household: HouseholdId,
        hash: &BlobHash,
        upload: Option<uuid::Uuid>,
    ) {
        if let Err(error) = self.try_abandon(household, hash, upload).await {
            tracing::warn!(%household, %hash, %error, "could not give up a failed blob commit");
        }
    }

    /// [`BlobStore::abandon`], for a caller that tries again after a failure.
    pub(crate) async fn try_abandon(
        &self,
        household: HouseholdId,
        hash: &BlobHash,
        upload: Option<uuid::Uuid>,
    ) -> Result<(), BlobError> {
        let scope = TxScope::for_job(household, "core.blobs.commit");
        let mut tx = self.begin(&scope).await?;
        let conn = tx.conn();
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(lock_key(household, hash))
            .execute(&mut *conn)
            .await
            .map_err(backend)?;
        release_pending(conn, household, hash, upload).await?;
        tx.commit().await.map_err(problem)
    }

    /// Step 5: marks the blob present, claims and charges it to the account, releases the
    /// reservation and completes the upload, whose completion it returns.
    async fn finish(
        &self,
        tx: &mut HouseholdTx,
        commit: &Commit<'_>,
    ) -> Result<Option<serde_json::Value>, BlobError> {
        let household = commit.household;
        let hash = commit.staged.digests.blake3;
        let conn = tx.conn();
        // Sent again is used again: an unreferenced blob starts its grace over, so that it
        // cannot be collected before the sender refers to it.
        let marked = sqlx::query(
            "UPDATE core.blobs SET state = 'present', last_verified_at = now(), \
             pending_since = NULL, \
             unreferenced_since = CASE WHEN unreferenced_since IS NOT NULL THEN now() END \
             WHERE household_id = $1 AND hash = $2 AND state IN ('pending', 'present')",
        )
        .bind(household.uuid())
        .bind(hash.as_bytes().as_slice())
        .execute(&mut *conn)
        .await
        .map_err(backend)?;
        if marked.rows_affected() != 1 {
            // Another commit gave the row up, or a read found it corrupt, meanwhile.
            return Err(BlobError::Backend(format!(
                "blob {hash} left the pending state during its commit"
            )));
        }
        // Before the charge: this locks the household's usage row, then the account's.
        let held = match commit.upload {
            Some(upload) => committing_reservation(conn, household, upload.id).await?,
            None => commit.reserved,
        };
        usage::unreserve(conn, household, commit.account, held).await?;
        let mut claimed = None;
        if let Some(account) = commit.account {
            let ttl = time::Duration::try_from(self.inner.settings.claim_ttl)
                .unwrap_or(time::Duration::MAX);
            let expires_at: OffsetDateTime = sqlx::query_scalar(
                "INSERT INTO core.blob_claims (household_id, hash, account_id, expires_at) \
                 VALUES ($1, $2, $3, now() + $4) \
                 ON CONFLICT (household_id, hash, account_id) \
                 DO UPDATE SET expires_at = greatest(core.blob_claims.expires_at, \
                                                     excluded.expires_at) \
                 RETURNING expires_at",
            )
            .bind(household.uuid())
            .bind(hash.as_bytes().as_slice())
            .bind(account.uuid())
            .bind(ttl)
            .fetch_one(&mut *conn)
            .await
            .map_err(backend)?;
            claimed = Some(expires_at);
            charge(conn, household, account, &hash).await?;
        }
        let Some(upload) = commit.upload else {
            return Ok(None);
        };
        let completion = crate::upload::completion(
            upload.id,
            commit.staged,
            commit.media_type,
            claimed.unwrap_or_else(OffsetDateTime::now_utc),
        )?;
        mark_complete(conn, household, upload, commit.staged, &completion).await?;
        // The upload is a blob now: announce it in the same transaction that finishes it.
        if let Some(events) = self.inner.events.get() {
            let subject = GlobalId::from_parts(stube_sdk::CORE_ID, "upload", upload.id)
                .map_err(|e| BlobError::Backend(e.to_string()))?;
            let data = serde_json::json!({
                "blake3": hash.to_string(),
                "size": commit.staged.len,
                "media_type": commit.media_type,
                "account": commit.account.map(|account| account.to_string()),
            })
            .to_string();
            if let Err(error) = events
                .publish(tx, NewEvent::new(crate::UPLOAD_COMPLETED, subject, data))
                .await
            {
                tracing::warn!(%household, %hash, %error, "could not publish upload.completed");
            }
        }
        Ok(Some(completion))
    }
}

/// Deletes the `pending` row of `hash` with its household bytes unless something holds the
/// blob or an upload other than `upload` is committing it; a held one becomes `missing`.
/// Whether the row went. The caller holds the blob's advisory lock.
pub(crate) async fn release_pending(
    conn: &mut PgConnection,
    household: HouseholdId,
    hash: &BlobHash,
    upload: Option<uuid::Uuid>,
) -> Result<bool, BlobError> {
    let gone = sqlx::query(
        "WITH gone AS ( \
           DELETE FROM core.blobs b \
            WHERE b.household_id = $1 AND b.hash = $2 AND b.state = 'pending' \
              AND NOT EXISTS (SELECT 1 FROM core.blob_refs r \
                               WHERE r.household_id = $1 AND r.hash = $2) \
              AND NOT EXISTS (SELECT 1 FROM core.blob_claims c \
                               WHERE c.household_id = $1 AND c.hash = $2) \
              AND NOT EXISTS (SELECT 1 FROM core.blob_charges c \
                               WHERE c.household_id = $1 AND c.hash = $2) \
              AND NOT EXISTS (SELECT 1 FROM core.uploads u \
                               WHERE u.household_id = $1 AND u.result_hash = $2 \
                                 AND u.state = 'committing' \
                                 AND u.id IS DISTINCT FROM $3) \
           RETURNING b.size) \
         UPDATE core.storage_usage u \
            SET used_bytes = greatest(u.used_bytes - gone.size, 0) \
           FROM gone WHERE u.household_id = $1 AND u.account_id IS NULL",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .bind(upload)
    .execute(&mut *conn)
    .await
    .map_err(backend)?;
    sqlx::query(
        "UPDATE core.blobs SET state = 'missing', pending_since = NULL \
         WHERE household_id = $1 AND hash = $2 AND state = 'pending' \
           AND NOT EXISTS (SELECT 1 FROM core.uploads u \
                            WHERE u.household_id = $1 AND u.result_hash = $2 \
                              AND u.state = 'committing' \
                              AND u.id IS DISTINCT FROM $3)",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .bind(upload)
    .execute(&mut *conn)
    .await
    .map_err(backend)?;
    Ok(gone.rows_affected() > 0)
}

/// Records on the commit's upload which blob it is about to publish.
async fn record_hash(conn: &mut PgConnection, commit: &Commit<'_>) -> Result<(), BlobError> {
    let Some(upload) = commit.upload else {
        return Ok(());
    };
    let recorded = sqlx::query(
        "UPDATE core.uploads SET result_hash = $3 \
         WHERE household_id = $1 AND id = $2 AND state = 'committing'",
    )
    .bind(commit.household.uuid())
    .bind(upload.id)
    .bind(commit.staged.digests.blake3.as_bytes().as_slice())
    .execute(conn)
    .await
    .map_err(backend)?;
    if recorded.rows_affected() == 1 {
        Ok(())
    } else {
        Err(not_committing())
    }
}

/// Locks the `committing` upload `id` and returns what it has reserved.
async fn committing_reservation(
    conn: &mut PgConnection,
    household: HouseholdId,
    id: uuid::Uuid,
) -> Result<u64, BlobError> {
    let reserved: Option<i64> = sqlx::query_scalar(
        "SELECT reserved FROM core.uploads \
         WHERE household_id = $1 AND id = $2 AND state = 'committing' FOR UPDATE",
    )
    .bind(household.uuid())
    .bind(id)
    .fetch_optional(conn)
    .await
    .map_err(backend)?;
    let reserved = reserved.ok_or_else(not_committing)?;
    Ok(u64::try_from(reserved).unwrap_or(0))
}

/// Marks the upload [`committing_reservation`] locked `complete`, with its answer.
async fn mark_complete(
    conn: &mut PgConnection,
    household: HouseholdId,
    upload: Completing<'_>,
    staged: &Staged,
    completion: &serde_json::Value,
) -> Result<(), BlobError> {
    sqlx::query(
        "UPDATE core.uploads \
         SET state = 'complete', \"offset\" = $3, reserved = 0, result_hash = $4, \
             last_response = $5, last_activity_at = now(), \
             last_idem_key = coalesce($6, last_idem_key), last_fp = coalesce($7, last_fp) \
         WHERE household_id = $1 AND id = $2",
    )
    .bind(household.uuid())
    .bind(upload.id)
    .bind(i64::try_from(staged.len).unwrap_or(i64::MAX))
    .bind(staged.digests.blake3.as_bytes().as_slice())
    .bind(completion)
    .bind(upload.replay.map(|idem| idem.key.as_str()))
    .bind(upload.replay.map(|idem| idem.fingerprint.as_slice()))
    .execute(conn)
    .await
    .map_err(backend)?;
    Ok(())
}

fn not_committing() -> BlobError {
    BlobError::Backend("upload left its committing state".into())
}

/// Charges `hash` to `account` unless it already pays for it, adding its size to the
/// account's usage only for a new charge; whether the charge is new.
pub(crate) async fn charge(
    conn: &mut PgConnection,
    household: HouseholdId,
    account: AccountId,
    hash: &BlobHash,
) -> Result<bool, BlobError> {
    let size: Option<i64> = sqlx::query_scalar(
        "WITH new AS ( \
           INSERT INTO core.blob_charges (household_id, hash, account_id) VALUES ($1, $2, $3) \
           ON CONFLICT DO NOTHING RETURNING hash) \
         SELECT b.size FROM core.blobs b JOIN new USING (hash) WHERE b.household_id = $1",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .bind(account.uuid())
    .fetch_optional(&mut *conn)
    .await
    .map_err(backend)?;
    match size {
        Some(size) => add_used(conn, household, Some(account), size)
            .await
            .map(|()| true),
        None => Ok(false),
    }
}

/// Adds `bytes` to one level's used bytes, creating its usage row if needed.
pub(crate) async fn add_used(
    conn: &mut PgConnection,
    household: HouseholdId,
    account: Option<AccountId>,
    bytes: i64,
) -> Result<(), BlobError> {
    sqlx::query(
        "INSERT INTO core.storage_usage (household_id, account_id, used_bytes) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (household_id, account_id) \
         DO UPDATE SET used_bytes = core.storage_usage.used_bytes + excluded.used_bytes",
    )
    .bind(household.uuid())
    .bind(account.map(|a| a.uuid()))
    .bind(bytes)
    .execute(conn)
    .await
    .map_err(backend)?;
    Ok(())
}

async fn set_pending(
    conn: &mut PgConnection,
    household: HouseholdId,
    hash: &BlobHash,
) -> Result<(), BlobError> {
    sqlx::query(
        "UPDATE core.blobs SET state = 'pending', pending_since = now() \
         WHERE household_id = $1 AND hash = $2",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .execute(conn)
    .await
    .map_err(backend)?;
    Ok(())
}

/// The stored metadata of `hash`.
pub(crate) async fn meta(
    conn: &mut PgConnection,
    household: HouseholdId,
    hash: &BlobHash,
) -> Result<BlobMeta, BlobError> {
    let row: Option<(i64, Vec<u8>, Option<String>, OffsetDateTime)> = sqlx::query_as(
        "SELECT size, sha256, media_type, created_at FROM core.blobs \
         WHERE household_id = $1 AND hash = $2",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .fetch_optional(conn)
    .await
    .map_err(backend)?;
    let (size, sha256, media_type, created_at) = row.ok_or(BlobError::NotFound)?;
    let sha256 = <[u8; 32]>::try_from(sha256.as_slice())
        .map_err(|_| BlobError::Backend("stored sha256 is not 32 bytes".into()))?;
    Ok(BlobMeta::new(
        *hash,
        u64::try_from(size).unwrap_or(0),
        sha256,
        media_type,
        created_at,
    ))
}

/// A failed transaction as a blob error; the cause is already logged.
#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(problem)`, which passes the error by value"
)]
pub(crate) fn problem(problem: stube_sdk::Problem) -> BlobError {
    BlobError::Backend(format!("transaction: {}", problem.status()))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use bytes::Bytes;
    use object_store::memory::InMemory;
    use object_store::path::Path as ObjectPath;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_sdk::ByteStream;
    use stube_sdk::events::{EventError, EventId, Events, NewEvent};
    use stube_sdk::scope::HouseholdTx;

    use super::*;
    use crate::layout::object_key;
    use crate::store::Commit;
    use crate::usage::DefaultQuotas;

    /// Records the event types published through it.
    #[derive(Debug, Default)]
    struct Recorded(Mutex<Vec<String>>);

    impl Events for Recorded {
        fn publish<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            ev: NewEvent,
        ) -> stube_sdk::BoxFuture<'a, Result<EventId, EventError>> {
            self.0.lock().unwrap().push(ev.type_);
            Box::pin(async { Ok(EventId::new()) })
        }

        fn lanes_passed<'a>(
            &'a self,
            _: &'a TxScope,
            _: EventId,
        ) -> stube_sdk::BoxFuture<'a, Result<bool, EventError>> {
            Box::pin(async { Ok(true) })
        }
    }

    struct Fixture {
        _db: TestDb,
        store: BlobStore,
        events: Arc<Recorded>,
        household: HouseholdId,
        staging: tempfile::TempDir,
    }

    impl Fixture {
        async fn new() -> Self {
            Self::with_available(u64::MAX).await
        }

        async fn with_available(available: u64) -> Self {
            Self::with_free_space(Arc::new(std::sync::atomic::AtomicU64::new(available))).await
        }

        async fn with_free_space(free: Arc<std::sync::atomic::AtomicU64>) -> Self {
            Self::with_backend(|backend| backend.with_free_space(free)).await
        }

        async fn with_backend(change: impl FnOnce(Backend) -> Backend) -> Self {
            let test_db = TestDb::new().await.unwrap();
            migrate(
                test_db.db(),
                &[stube_db::core_migrations(), crate::migrations()],
            )
            .await
            .unwrap();
            let household = Households::new(test_db.db().clone())
                .create("H")
                .await
                .unwrap()
                .id;
            let staging = tempfile::tempdir().unwrap();
            let store = BlobStore::new(
                test_db.db().clone(),
                change(Backend::from_parts(
                    Arc::new(InMemory::new()),
                    staging.path().to_owned(),
                )),
                StoreSettings {
                    max_size: 1 << 30,
                    claim_ttl: Duration::from_secs(86_400),
                    upload_expiry: Duration::from_secs(86_400),
                    gc_grace: Duration::from_secs(7 * 86_400),
                    gc_delete: false,
                    quotas: DefaultQuotas {
                        household: crate::config::Quota::Unlimited,
                        account: crate::config::Quota::Unlimited,
                    },
                },
            );
            let events = Arc::new(Recorded::default());
            store.set_events(events.clone());
            Self {
                _db: test_db,
                store,
                events,
                household,
                staging,
            }
        }

        /// Commits `content` as a job of the core, returning its hash and generation.
        async fn stored(&self, content: &'static [u8]) -> (BlobHash, Option<OffsetDateTime>) {
            let staging = tempfile::tempdir().unwrap();
            let path = staging.path().join("staged");
            let mut writer = crate::staging::StagedWriter::create(path).await.unwrap();
            let body: ByteStream = Box::pin(futures_util::stream::iter([Ok(Bytes::from_static(
                content,
            ))]));
            writer.append(body, None).await.unwrap();
            let staged = writer.finish().await.unwrap();
            let meta = self
                .store
                .commit(Commit {
                    household: self.household,
                    account: None,
                    staged: &staged,
                    media_type: None,
                    reserved: 0,
                    upload: None,
                })
                .await
                .unwrap();
            let scope = TxScope::for_job(self.household, "core.blobs.test");
            let (_, _, verified_at) = self.store.read_meta(&scope, &meta.hash).await.unwrap();
            (meta.hash, verified_at)
        }

        /// Replaces the object on the backend.
        async fn alter(&self, hash: &BlobHash, content: &'static [u8]) {
            self.store
                .backend()
                .store()
                .put(
                    &object_key(self.household, hash),
                    PutPayload::from_static(content),
                )
                .await
                .unwrap();
        }

        async fn state(&self) -> String {
            let scope = TxScope::for_job(self.household, "core.blobs.test");
            let mut tx = self.store.begin(&scope).await.unwrap();
            let state: String = sqlx::query_scalar("SELECT state FROM core.blobs")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            state
        }

        /// Bumps `last_verified_at` as a heal (or a same-size dedup) would.
        async fn verify_now(&self) {
            let scope = TxScope::for_job(self.household, "core.blobs.test");
            let mut tx = self.store.begin(&scope).await.unwrap();
            sqlx::query("UPDATE core.blobs SET last_verified_at = now()")
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        async fn corrupt(
            &self,
            hash: &BlobHash,
            seen: Option<OffsetDateTime>,
        ) -> Result<(), BlobError> {
            self.store.corrupt(self.household, hash, seen).await
        }
    }

    #[tokio::test]
    async fn a_heal_that_finished_meanwhile_is_not_marked_corrupt() {
        let fx = Fixture::new().await;
        let (hash, seen) = fx.stored(b"0123456789abcdef").await;
        // The read streamed the object, then an upload healed it with the right bytes and
        // its finish bumped the generation.
        fx.alter(&hash, b"fedcba9876543210").await;
        fx.alter(&hash, b"0123456789abcdef").await;
        fx.verify_now().await;

        fx.corrupt(&hash, seen).await.unwrap();

        assert_eq!(fx.state().await, "present");
        assert!(fx.events.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_dedup_that_kept_the_bytes_is_still_marked_corrupt() {
        let fx = Fixture::new().await;
        let (hash, seen) = fx.stored(b"0123456789abcdef").await;
        // A same-size dedup bumps the generation without replacing the altered bytes.
        fx.alter(&hash, b"fedcba9876543210").await;
        fx.verify_now().await;

        fx.corrupt(&hash, seen).await.unwrap();

        assert_eq!(fx.state().await, "corrupt");
        assert_eq!(
            fx.events.0.lock().unwrap().as_slice(),
            [crate::BLOB_CORRUPTED]
        );
    }

    #[tokio::test]
    async fn nothing_is_marked_corrupt_while_the_disk_is_away() {
        let fx = Fixture::with_backend(Backend::with_marker).await;
        let (hash, seen) = fx.stored(b"0123456789abcdef").await;
        fx.verify_now().await;
        let objects = fx.store.backend().store();
        let object = object_key(fx.household, &hash);
        objects.delete(&object).await.unwrap();
        let marker = ObjectPath::from(crate::marker::MARKER);
        let id = objects.get(&marker).await.unwrap().bytes().await.unwrap();
        objects.delete(&marker).await.unwrap();

        assert!(fx.corrupt(&hash, seen).await.is_err());
        assert_eq!(fx.state().await, "present");

        // With the disk there, the object alone is missing.
        objects.put(&marker, id.into()).await.unwrap();
        fx.corrupt(&hash, seen).await.unwrap();
        assert_eq!(fx.state().await, "corrupt");
    }

    #[tokio::test]
    async fn an_unchanged_generation_is_marked_corrupt_without_a_re_read() {
        let fx = Fixture::new().await;
        let (hash, seen) = fx.stored(b"0123456789abcdef").await;
        fx.alter(&hash, b"fedcba9876543210").await;

        fx.corrupt(&hash, seen).await.unwrap();

        assert_eq!(fx.state().await, "corrupt");
    }

    #[tokio::test]
    async fn space_is_checked_as_bytes_arrive() {
        let free = Arc::new(std::sync::atomic::AtomicU64::new(1 << 30));
        let fx = Fixture::with_free_space(free.clone()).await;
        let reservation = || {
            let path = fx.staging.path().join(uuid::Uuid::now_v7().to_string());
            crate::reservation::Reservation::new(fx.store.clone(), fx.household, None, path)
        };
        let mut before = reservation();
        before.grow_to(100).await.unwrap();
        before.abort().await;

        free.store(10, std::sync::atomic::Ordering::Relaxed);
        let mut full = reservation();
        assert_eq!(
            full.grow_to(100).await.unwrap_err(),
            BlobError::InsufficientStorage {
                scope: stube_sdk::QuotaScope::Instance
            }
        );
        full.abort().await;

        free.store(1 << 30, std::sync::atomic::Ordering::Relaxed);
        let mut after = reservation();
        after.grow_to(100).await.unwrap();
        after.abort().await;
    }

    #[tokio::test]
    async fn staging_space_below_reservation_is_507_scope_instance() {
        let fx = Fixture::with_available(4).await;
        let scope = TxScope::for_job(fx.household, "core.blobs.test");
        let creation = crate::upload::Creation {
            complete: false,
            length: Some(100),
            media_type: None,
            idempotency: None,
        };

        let error = fx
            .store
            .insert_upload(&scope, AccountId::new(), "client", &creation, 100, &[0])
            .await
            .unwrap_err();

        assert_eq!(
            error,
            BlobError::InsufficientStorage {
                scope: stube_sdk::QuotaScope::Instance
            }
        );
    }
}
