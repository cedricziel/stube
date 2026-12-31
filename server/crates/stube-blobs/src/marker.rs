//! Whether the storage is the one that holds this server's blobs. A disk that is not
//! mounted leaves an empty directory that can be written to, so the storage carries a
//! marker with an id that the database knows too, and nothing is stored without it.

use object_store::path::Path as ObjectPath;
use object_store::{ObjectStoreExt as _, PutPayload};
use stube_sdk::{BlobError, BlobHash, HouseholdId};
use uuid::Uuid;

use crate::layout::object_key;
use crate::space::store_failed;
use crate::store::BlobStore;
use crate::usage::backend;

/// The marker's key. It is outside the layout, so nothing that walks the blobs sees it.
pub const MARKER: &str = ".stube-storage";

/// How many of the oldest blobs are looked for in a storage without a marker. The oldest,
/// because newer ones may have been written to the directory below an absent disk.
const OLDEST: i64 = 20;

/// What the marker says.
enum Marker {
    /// There is none, or it holds no id.
    Missing,
    /// Made by hand: the operator says that this is the storage to use.
    Empty,
    Id(Uuid),
}

impl BlobStore {
    /// Refuses unless the storage is the one that holds this server's blobs. The first
    /// check writes the marker when it is missing and the blobs are there.
    ///
    /// # Errors
    ///
    /// [`BlobError::Unavailable`] when it is another one or cannot be read, and
    /// [`BlobError::Backend`] when the database fails.
    pub async fn check_storage(&self) -> Result<(), BlobError> {
        if !self.backend().is_marked() {
            return Ok(());
        }
        let Some(id) = self.storage_id().get() else {
            return self.recognize_storage().await;
        };
        match self.marker().await? {
            Marker::Id(found) if found == *id => Ok(()),
            _ => Err(away()),
        }
    }

    /// Returns when the object `key`, which was not found, is lost: the storage is there
    /// and does not hold it.
    ///
    /// # Errors
    ///
    /// [`BlobError::Unavailable`] when the storage is away, or was until now.
    pub(crate) async fn confirm_lost(&self, key: &ObjectPath) -> Result<(), BlobError> {
        self.check_storage().await?;
        match self.backend().store().head(key).await {
            Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(store_failed(&e)),
            Ok(_) => Err(BlobError::Unavailable(
                "the storage was away until now".into(),
            )),
        }
    }

    async fn recognize_storage(&self) -> Result<(), BlobError> {
        let known = self.recorded_id().await?;
        let marker = self.marker().await?;
        let ours = match &marker {
            Marker::Id(found) if known == Some(*found) => true,
            Marker::Empty => true,
            // After a restore the ids can differ or be gone; the blobs decide.
            Marker::Id(_) | Marker::Missing => self.holds_oldest_blobs().await?,
        };
        if !ours {
            return Err(away());
        }
        let id = match marker {
            Marker::Id(found) => {
                if known.is_some_and(|known| known != found) {
                    tracing::warn!(
                        "the storage names another server but holds this server's files: \
                         taking over its id"
                    );
                }
                self.record_id(found, true).await?
            }
            Marker::Missing | Marker::Empty => {
                let id = self.record_id(Uuid::now_v7(), false).await?;
                let content = PutPayload::from(id.to_string().into_bytes());
                self.backend()
                    .store()
                    .put(&ObjectPath::from(MARKER), content)
                    .await
                    .map_err(|e| store_failed(&e))?;
                id
            }
        };
        let _ = self.storage_id().set(id);
        Ok(())
    }

    async fn marker(&self) -> Result<Marker, BlobError> {
        let found = match self.backend().store().get(&ObjectPath::from(MARKER)).await {
            Ok(found) => found,
            Err(object_store::Error::NotFound { .. }) => return Ok(Marker::Missing),
            Err(e) => return Err(store_failed(&e)),
        };
        let bytes = found.bytes().await.map_err(|e| store_failed(&e))?;
        let text = std::str::from_utf8(&bytes).map(str::trim);
        Ok(match text {
            Ok("") => Marker::Empty,
            Ok(text) => text.parse().map_or(Marker::Missing, Marker::Id),
            Err(_) => Marker::Missing,
        })
    }

    /// Whether the database knows no blob, or one of its oldest is in the storage.
    async fn holds_oldest_blobs(&self) -> Result<bool, BlobError> {
        let mut tx = self.instance_tx().await?;
        let oldest: Vec<(HouseholdId, Vec<u8>)> = sqlx::query_as(
            "SELECT household_id, hash FROM core.blobs WHERE state = 'present' \
             ORDER BY created_at LIMIT $1",
        )
        .bind(OLDEST)
        .fetch_all(tx.conn())
        .await
        .map_err(backend)?;
        drop(tx);
        for (household, hash) in &oldest {
            let Ok(hash) = <[u8; 32]>::try_from(hash.as_slice()).map(BlobHash::from_bytes) else {
                continue;
            };
            let key = object_key(*household, &hash);
            match self.backend().store().head(&key).await {
                Ok(_) => return Ok(true),
                Err(object_store::Error::NotFound { .. }) => {}
                Err(e) => return Err(store_failed(&e)),
            }
        }
        Ok(oldest.is_empty())
    }

    async fn recorded_id(&self) -> Result<Option<Uuid>, BlobError> {
        let mut tx = self.instance_tx().await?;
        sqlx::query_scalar("SELECT id FROM core.blob_storage")
            .fetch_optional(tx.conn())
            .await
            .map_err(backend)
    }

    /// Records `id`, over a recorded one only with `replace`; the recorded one. The server
    /// and its worker may do this at the same time.
    async fn record_id(&self, id: Uuid, replace: bool) -> Result<Uuid, BlobError> {
        let mut tx = self.instance_tx().await?;
        let id = sqlx::query_scalar(
            "INSERT INTO core.blob_storage AS s (id) VALUES ($1) ON CONFLICT (only_row) \
             DO UPDATE SET id = CASE WHEN $2 THEN excluded.id ELSE s.id END RETURNING id",
        )
        .bind(id)
        .bind(replace)
        .fetch_one(tx.conn())
        .await
        .map_err(backend)?;
        tx.commit()
            .await
            .map_err(|e| BlobError::Backend(e.to_string()))?;
        Ok(id)
    }
}

fn away() -> BlobError {
    BlobError::Unavailable(format!(
        "this is not the storage of this server: {MARKER} is missing or names another one"
    ))
}
