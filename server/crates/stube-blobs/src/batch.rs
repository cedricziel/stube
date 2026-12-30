//! Several small contents stored together (design decision 5, "Batches"): the household's
//! usage row is locked, and the database waits for the disk, twice for all of them instead of
//! three times for each.
//!
//! The steps are those of a single commit, for all contents at once: one transaction checks
//! the limits and inserts the `pending` rows, the objects are written without a lock, and one
//! transaction marks them `present` and claims them. The contents are in memory, so there is
//! no staging file. The bytes stay reserved for the account until they are charged to it. What
//! a stop in between leaves is `pending` rows, which [`BlobStore::abandon_stale`] gives up, and
//! that reservation.

use std::collections::BTreeMap;

use bytes::Bytes;
use futures_util::{StreamExt as _, TryStreamExt as _, stream};
use object_store::{ObjectStoreExt as _, PutPayload};
use sha2::Digest as _;
use sqlx::PgConnection;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{AccountId, BlobError, BlobHash, BlobMeta, HouseholdId};

use crate::layout::object_key;
use crate::store::{BlobStore, add_used, lock_key, meta, problem};
use crate::usage::{self, backend};

/// How many objects are written at the same time.
const AT_ONCE: usize = 16;

/// One content of a batch.
struct Item {
    hash: BlobHash,
    sha256: [u8; 32],
    bytes: Bytes,
    size: i64,
}

impl Item {
    fn new(bytes: Bytes) -> Result<Self, BlobError> {
        Ok(Self {
            hash: BlobHash::from_bytes(*blake3::hash(&bytes).as_bytes()),
            sha256: sha2::Sha256::digest(&bytes).into(),
            size: i64::try_from(bytes.len())
                .map_err(|e| BlobError::Backend(format!("content length: {e}")))?,
            bytes,
        })
    }
}

fn total(items: &[Item]) -> u64 {
    items.iter().map(|item| item.bytes.len() as u64).sum()
}

fn hashes<'a>(items: impl IntoIterator<Item = &'a Item>) -> Vec<Vec<u8>> {
    items
        .into_iter()
        .map(|item| item.hash.as_bytes().to_vec())
        .collect()
}

impl BlobStore {
    /// Stores all of `contents` or claims none of them; what they are stored as, in order.
    ///
    /// Goes on when the caller stops waiting: contents that are written are charged to the
    /// account, and nothing stays reserved.
    pub(crate) async fn put_batch(
        &self,
        household: HouseholdId,
        account: Option<AccountId>,
        contents: Vec<Bytes>,
        media_type: Option<&str>,
    ) -> Result<Vec<BlobMeta>, BlobError> {
        let store = self.clone();
        let media_type = media_type.map(str::to_owned);
        let batch = async move {
            store
                .store_batch(household, account, contents, media_type.as_deref())
                .await
        };
        tokio::spawn(batch)
            .await
            .map_err(|e| BlobError::Backend(format!("a batch ended early: {e}")))?
    }

    pub(crate) async fn store_batch(
        &self,
        household: HouseholdId,
        account: Option<AccountId>,
        contents: Vec<Bytes>,
        media_type: Option<&str>,
    ) -> Result<Vec<BlobMeta>, BlobError> {
        let max = self.settings().max_size;
        if contents.iter().any(|bytes| bytes.len() as u64 > max) {
            return Err(BlobError::TooLarge { max });
        }
        let mut order = Vec::with_capacity(contents.len());
        // Sorted by the key of the lock, which every batch takes in this order.
        let mut items = BTreeMap::new();
        for bytes in contents {
            let item = Item::new(bytes)?;
            order.push(item.hash);
            items.insert(
                (lock_key(household, &item.hash), *item.hash.as_bytes()),
                item,
            );
        }
        let items: Vec<Item> = items.into_values().collect();
        if items.is_empty() {
            return Ok(Vec::new());
        }
        self.check_storage().await?;
        let scope = TxScope::for_job(household, "core.blobs.commit");
        let publish = self
            .decide_all(&scope, household, account, &items, media_type)
            .await?;
        // Collected first: a stream that holds the closure is not `Send` for every lifetime.
        let writes: Vec<_> = publish
            .into_iter()
            .map(|item| async move { (item, self.write(household, item).await) })
            .collect();
        let written: Vec<(&Item, Result<(), BlobError>)> = stream::iter(writes)
            .buffer_unordered(AT_ONCE)
            .collect()
            .await;
        let failed = written
            .iter()
            .find_map(|(_, result)| result.as_ref().err().cloned());
        let finished = match failed {
            Some(error) => Err(error),
            None => {
                self.finish_all(&scope, household, account, &items, &order)
                    .await
            }
        };
        if finished.is_err() {
            self.leave(&scope, household, &written).await;
            let given_back = self.give_back(&scope, household, account, &items).await;
            if let Err(error) = given_back {
                tracing::warn!(%household, %error, "could not give back what a failed batch reserved");
            }
        }
        finished
    }

    /// Checks the limits for all of `items` and inserts the rows of the new ones; which
    /// objects have to be written.
    async fn decide_all<'a>(
        &self,
        scope: &TxScope,
        household: HouseholdId,
        account: Option<AccountId>,
        items: &'a [Item],
        media_type: Option<&str>,
    ) -> Result<Vec<&'a Item>, BlobError> {
        let total = total(items);
        if total > self.backend().staging_available() {
            return Err(crate::space::full());
        }
        let mut tx = self.begin(scope).await?;
        for item in items {
            sqlx::query("SELECT pg_advisory_xact_lock($1)")
                .bind(lock_key(household, &item.hash))
                .execute(tx.conn())
                .await
                .map_err(backend)?;
        }
        let known = lock_rows(tx.conn(), household, items).await?;
        let state = |item: &Item| known.get(item.hash.as_bytes().as_slice());
        let checks: Vec<_> =
            items
                .iter()
                .filter(|item| state(item).is_some_and(|state| state == "present"))
                .map(|item| async move {
                    Ok::<_, BlobError>((item.hash, self.has(household, item).await?))
                })
                .collect();
        let checked: Vec<(BlobHash, bool)> = stream::iter(checks)
            .buffer_unordered(AT_ONCE)
            .try_collect()
            .await?;
        // The disk may have gone since the batch began.
        self.check_storage().await?;
        let publish: Vec<&Item> = items
            .iter()
            .filter(|item| !checked.contains(&(item.hash, true)))
            .collect();
        let (heal, new): (Vec<&Item>, Vec<&Item>) =
            publish.iter().partition(|item| state(item).is_some());
        sqlx::query(
            "UPDATE core.blobs SET state = 'pending', pending_since = now() \
             WHERE household_id = $1 AND hash = ANY($2)",
        )
        .bind(household.uuid())
        .bind(hashes(heal))
        .execute(tx.conn())
        .await
        .map_err(backend)?;
        insert_pending(tx.conn(), household, &new, media_type).await?;
        // The limits count everything that was sent, as for a single write: a refusal must
        // not depend on what the household already holds. The household's part becomes used
        // bytes here, the account's stays reserved until they are charged to it.
        let quotas = self.settings().quotas;
        usage::reserve(tx.conn(), household, account, total, quotas).await?;
        usage::unreserve(tx.conn(), household, None, total).await?;
        let added = new.iter().map(|item| item.size).sum();
        add_used(tx.conn(), household, None, added).await?;
        tx.commit().await.map_err(problem)?;
        Ok(publish)
    }

    /// Whether the object of a `present` row is there with the right size.
    async fn has(&self, household: HouseholdId, item: &Item) -> Result<bool, BlobError> {
        let key = object_key(household, &item.hash);
        match self.backend().store().head(&key).await {
            Ok(object) => Ok(object.size == item.bytes.len() as u64),
            Err(object_store::Error::NotFound { .. }) => Ok(false),
            Err(e) => Err(BlobError::Backend(e.to_string())),
        }
    }

    async fn write(&self, household: HouseholdId, item: &Item) -> Result<(), BlobError> {
        let key = object_key(household, &item.hash);
        self.backend()
            .store()
            .put(&key, PutPayload::from(item.bytes.clone()))
            .await
            .map_err(|e| crate::space::failed("blob store", &e))?;
        // Looked for after the marker, as for one content.
        self.check_storage().await?;
        if self.has(household, item).await? {
            Ok(())
        } else {
            Err(BlobError::Backend(format!(
                "published {key} has another size than its content"
            )))
        }
    }

    /// Marks every item `present`, claims and charges them to the account.
    async fn finish_all(
        &self,
        scope: &TxScope,
        household: HouseholdId,
        account: Option<AccountId>,
        items: &[Item],
        order: &[BlobHash],
    ) -> Result<Vec<BlobMeta>, BlobError> {
        let mut tx = self.begin(scope).await?;
        self.mark_present(&mut tx, household, items.iter()).await?;
        if let Some(account) = account {
            self.claim_all(tx.conn(), household, account, items).await?;
        }
        let mut metas = Vec::with_capacity(order.len());
        for hash in order {
            metas.push(meta(tx.conn(), household, hash).await?);
        }
        tx.commit().await.map_err(problem)?;
        Ok(metas)
    }

    async fn mark_present<'a>(
        &self,
        tx: &mut HouseholdTx,
        household: HouseholdId,
        items: impl ExactSizeIterator<Item = &'a Item>,
    ) -> Result<(), BlobError> {
        let count = items.len() as u64;
        // As for one content: sent again starts the grace of an unreferenced blob again.
        let marked = sqlx::query(
            "WITH held AS ( \
               SELECT hash FROM core.blobs WHERE household_id = $1 AND hash = ANY($2) \
                ORDER BY hash FOR UPDATE) \
             UPDATE core.blobs b SET state = 'present', last_verified_at = now(), \
               pending_since = NULL, \
               unreferenced_since = CASE WHEN b.unreferenced_since IS NOT NULL THEN now() END \
             FROM held WHERE b.household_id = $1 AND b.hash = held.hash \
               AND b.state IN ('pending', 'present')",
        )
        .bind(household.uuid())
        .bind(hashes(items))
        .execute(tx.conn())
        .await
        .map_err(backend)?;
        if marked.rows_affected() == count {
            Ok(())
        } else {
            Err(BlobError::Backend(
                "a blob of a batch left the pending state during its commit".into(),
            ))
        }
    }

    async fn claim_all(
        &self,
        conn: &mut PgConnection,
        household: HouseholdId,
        account: AccountId,
        items: &[Item],
    ) -> Result<(), BlobError> {
        // Locks the household's usage row, then the account's, as every commit does.
        usage::unreserve_account(conn, household, account, total(items)).await?;
        let ttl =
            time::Duration::try_from(self.settings().claim_ttl).unwrap_or(time::Duration::MAX);
        sqlx::query(
            "INSERT INTO core.blob_claims (household_id, hash, account_id, expires_at) \
             SELECT $1, hash, $3, now() + $4 FROM unnest($2::bytea[]) AS hash \
             ON CONFLICT (household_id, hash, account_id) \
             DO UPDATE SET expires_at = greatest(core.blob_claims.expires_at, \
                                                 excluded.expires_at)",
        )
        .bind(household.uuid())
        .bind(hashes(items))
        .bind(account.uuid())
        .bind(ttl)
        .execute(&mut *conn)
        .await
        .map_err(backend)?;
        let charged: i64 = sqlx::query_scalar(
            "WITH new AS ( \
               INSERT INTO core.blob_charges (household_id, hash, account_id) \
               SELECT $1, hash, $3 FROM unnest($2::bytea[]) AS hash \
               ON CONFLICT DO NOTHING RETURNING hash) \
             SELECT coalesce(sum(b.size), 0)::bigint FROM core.blobs b JOIN new USING (hash) \
              WHERE b.household_id = $1",
        )
        .bind(household.uuid())
        .bind(hashes(items))
        .bind(account.uuid())
        .fetch_one(&mut *conn)
        .await
        .map_err(backend)?;
        add_used(conn, household, Some(account), charged).await
    }

    /// Gives back what a failed batch still had reserved for its account.
    async fn give_back(
        &self,
        scope: &TxScope,
        household: HouseholdId,
        account: Option<AccountId>,
        items: &[Item],
    ) -> Result<(), BlobError> {
        let Some(account) = account else {
            return Ok(());
        };
        let mut tx = self.begin(scope).await?;
        usage::unreserve_account(tx.conn(), household, account, total(items)).await?;
        tx.commit().await.map_err(problem)
    }

    /// After a failed batch: gives up the rows whose object was not written, and leaves the
    /// others stored and unused, so that the collection of unused blobs finds them.
    async fn leave(
        &self,
        scope: &TxScope,
        household: HouseholdId,
        written: &[(&Item, Result<(), BlobError>)],
    ) {
        for (item, result) in written {
            let kept = match result {
                Ok(()) => self.keep_unused(scope, household, item).await,
                Err(_) => self.try_abandon(household, &item.hash, None).await,
            };
            if let Err(error) = kept {
                tracing::warn!(%household, hash = %item.hash, %error, "could not tidy up after a failed batch");
            }
        }
    }

    async fn keep_unused(
        &self,
        scope: &TxScope,
        household: HouseholdId,
        item: &Item,
    ) -> Result<(), BlobError> {
        let mut tx = self.begin(scope).await?;
        self.mark_present(&mut tx, household, std::iter::once(item))
            .await?;
        tx.commit().await.map_err(problem)
    }
}

/// Locks the rows of `items` and answers their states.
async fn lock_rows(
    conn: &mut PgConnection,
    household: HouseholdId,
    items: &[Item],
) -> Result<BTreeMap<Vec<u8>, String>, BlobError> {
    let rows: Vec<(Vec<u8>, String)> = sqlx::query_as(
        "SELECT hash, state FROM core.blobs WHERE household_id = $1 AND hash = ANY($2) \
         ORDER BY hash FOR UPDATE",
    )
    .bind(household.uuid())
    .bind(hashes(items))
    .fetch_all(conn)
    .await
    .map_err(backend)?;
    Ok(rows.into_iter().collect())
}

async fn insert_pending(
    conn: &mut PgConnection,
    household: HouseholdId,
    items: &[&Item],
    media_type: Option<&str>,
) -> Result<(), BlobError> {
    let sizes: Vec<i64> = items.iter().map(|item| item.size).collect();
    let sha256: Vec<Vec<u8>> = items.iter().map(|item| item.sha256.to_vec()).collect();
    sqlx::query(
        "INSERT INTO core.blobs \
           (household_id, hash, size, sha256, media_type, state, pending_since) \
         SELECT $1, one.hash, one.size, one.sha256, $5, 'pending', now() \
         FROM unnest($2::bytea[], $3::bigint[], $4::bytea[]) AS one(hash, size, sha256)",
    )
    .bind(household.uuid())
    .bind(hashes(items.iter().copied()))
    .bind(sizes)
    .bind(sha256)
    .bind(media_type)
    .execute(conn)
    .await
    .map_err(backend)?;
    Ok(())
}
