//! What the store does while its disk is not mounted: the directory is there, and empty.
//! Whoever is told that a file is stored may delete the original.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::path::PathBuf;

use bytes::Bytes;
use futures_util::StreamExt;
use stube_blobs::BlobsConfig;
use stube_blobs::backend::Backend;
use stube_blobs::layout::object_key;
use stube_blobs::marker::MARKER;
use stube_blobs::store::{BlobStore, StoreSettings};
use stube_db::testing::TestDb;
use stube_sdk::{BlobError, BlobHash, Blobs, ByteRange, ByteStream, HouseholdId, TxScope};

struct Server {
    db: TestDb,
    data: tempfile::TempDir,
    home: HouseholdId,
    store: BlobStore,
}

impl Server {
    async fn new() -> Self {
        let db = common::migrated().await;
        let home = common::household(db.db(), "Home").await;
        let data = tempfile::tempdir().unwrap();
        let store = start(&db, &data).await;
        Self {
            db,
            data,
            home,
            store,
        }
    }

    async fn restart(&mut self) {
        self.store = start(&self.db, &self.data).await;
    }

    fn blobs(&self) -> PathBuf {
        self.data.path().join("blobs")
    }

    /// Takes the disk away. What it was mounted on stays, and is empty.
    fn unmount(&self) {
        std::fs::rename(self.blobs(), self.data.path().join("disk")).unwrap();
        std::fs::create_dir(self.blobs()).unwrap();
    }

    /// Brings the disk back, over whatever was written below it meanwhile.
    fn mount(&self) {
        std::fs::rename(self.blobs(), self.data.path().join("hidden")).unwrap();
        std::fs::rename(self.data.path().join("disk"), self.blobs()).unwrap();
    }

    fn marker(&self) -> PathBuf {
        self.blobs().join(MARKER)
    }

    fn object(&self, hash: &BlobHash) -> PathBuf {
        self.blobs().join(object_key(self.home, hash).as_ref())
    }

    /// Makes the server one that never had a marker, as before the update that brought it.
    async fn forget_marker(&self) {
        std::fs::remove_file(self.marker()).unwrap();
        self.record("TRUNCATE core.blob_storage").await;
    }

    async fn record(&self, change: &'static str) {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query(change).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn recorded(&self) -> String {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query_scalar("SELECT id::text FROM core.blob_storage")
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    async fn put(&self, content: &'static str) -> Result<BlobHash, BlobError> {
        let body: ByteStream = Box::pin(futures_util::stream::iter([Ok(Bytes::from(content))]));
        self.store
            .for_module("files", common::Views::none())
            .put(&self.scope(), body, None, Some("text/plain"))
            .await
            .map(|(meta, _)| meta.hash)
    }

    async fn read(&self, hash: &BlobHash) -> Result<Vec<u8>, BlobError> {
        let mut body = self
            .store
            .read(&self.scope(), hash, ByteRange::Full)
            .await?
            .body;
        let mut bytes = Vec::new();
        while let Some(chunk) = body.next().await {
            bytes.extend_from_slice(&chunk.unwrap());
        }
        Ok(bytes)
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.home, "files.test")
    }
}

fn refused(result: &Result<BlobHash, BlobError>) -> bool {
    matches!(result, Err(BlobError::Unavailable(_)))
}

async fn start(db: &TestDb, data: &tempfile::TempDir) -> BlobStore {
    let config = BlobsConfig::default();
    let backend = Backend::open(&config, data.path()).await.unwrap();
    BlobStore::new(db.db().clone(), backend, StoreSettings::from(&config))
}

#[tokio::test]
async fn what_is_stored_is_there_when_the_disk_comes_back() {
    let server = Server::new().await;
    server.put("before").await.unwrap();

    server.unmount();
    let sent = server.put("holiday").await;
    server.mount();

    if let Ok(hash) = sent {
        assert_eq!(server.read(&hash).await.as_deref(), Ok(&b"holiday"[..]));
    }
}

#[tokio::test]
async fn what_is_stored_after_a_start_without_the_disk_is_there_later() {
    let mut server = Server::new().await;
    server.put("before").await.unwrap();

    server.unmount();
    server.restart().await;
    let sent = server.put("holiday").await;
    server.mount();
    server.restart().await;

    if let Ok(hash) = sent {
        assert_eq!(server.read(&hash).await.as_deref(), Ok(&b"holiday"[..]));
    }
}

#[tokio::test]
async fn uploads_wait_for_the_disk_and_go_on_without_a_restart() {
    let mut server = Server::new().await;
    server.put("before").await.unwrap();

    server.unmount();
    assert!(refused(&server.put("holiday").await));
    // Content that is stored already is not confirmed either.
    assert!(refused(&server.put("before").await));
    server.restart().await;
    assert!(refused(&server.put("holiday").await));
    // A second start finds what the first one left in the directory.
    server.restart().await;
    assert!(refused(&server.put("holiday").await));
    server.mount();

    let hash = server.put("holiday").await.unwrap();
    assert_eq!(server.read(&hash).await.as_deref(), Ok(&b"holiday"[..]));
}

#[tokio::test]
async fn several_contents_at_once_wait_for_the_disk_too() {
    let server = Server::new().await;
    server.put("before").await.unwrap();
    let blobs = server.store.for_module("notes", common::Views::none());
    let both = || vec![Bytes::from("one"), Bytes::from("two")];

    server.unmount();
    let sent = blobs.put_all(&server.scope(), both(), None).await;
    server.mount();

    assert!(matches!(sent, Err(BlobError::Unavailable(_))), "{sent:?}");
    let metas = blobs.put_all(&server.scope(), both(), None).await.unwrap();
    assert_eq!(
        server.read(&metas[1].0.hash).await.as_deref(),
        Ok(&b"two"[..])
    );
}

#[tokio::test]
async fn a_new_server_marks_its_storage() {
    let server = Server::new().await;

    server.store.check_storage().await.unwrap();

    assert!(server.marker().is_file());
}

/// A household that has stored nothing yet must be able to start, whatever happened to its
/// storage: there is nothing to compare it with, and nothing to lose.
#[tokio::test]
async fn a_server_without_files_starts_on_an_empty_storage() {
    let mut server = Server::new().await;
    server.store.check_storage().await.unwrap();
    let id = std::fs::read(server.marker()).unwrap();
    std::fs::remove_file(server.marker()).unwrap();

    server.restart().await;
    server.put("first").await.unwrap();

    assert_eq!(std::fs::read(server.marker()).unwrap(), id);
}

#[tokio::test]
async fn a_server_from_before_the_marker_goes_on_after_the_update() {
    let mut server = Server::new().await;
    let lost = server.put("lost long ago").await.unwrap();
    server.put("before").await.unwrap();
    std::fs::remove_file(server.object(&lost)).unwrap();
    server.forget_marker().await;

    server.restart().await;
    server.store.check_storage().await.unwrap();

    assert!(server.marker().is_file());
    server.put("holiday").await.unwrap();
}

#[tokio::test]
async fn an_update_while_the_disk_is_away_waits_for_it() {
    let mut server = Server::new().await;
    server.put("before").await.unwrap();
    server.forget_marker().await;

    server.unmount();
    server.restart().await;
    assert!(refused(&server.put("holiday").await));
    assert!(!server.marker().exists());
    server.mount();

    server.put("holiday").await.unwrap();
    assert!(server.marker().is_file());
}

#[tokio::test]
async fn a_restored_storage_without_the_marker_gets_it_back() {
    let mut server = Server::new().await;
    server.put("before").await.unwrap();
    let id = std::fs::read(server.marker()).unwrap();
    // A backup holds the blobs and the database with the id, not the marker.
    std::fs::remove_file(server.marker()).unwrap();

    server.restart().await;
    server.put("holiday").await.unwrap();

    assert_eq!(std::fs::read(server.marker()).unwrap(), id);
}

#[tokio::test]
async fn a_database_without_an_id_takes_the_one_of_its_storage() {
    let mut server = Server::new().await;
    server.put("before").await.unwrap();
    let id = std::fs::read(server.marker()).unwrap();
    server.record("TRUNCATE core.blob_storage").await;

    server.restart().await;
    server.put("holiday").await.unwrap();

    assert_eq!(std::fs::read(server.marker()).unwrap(), id);
    assert_eq!(server.recorded().await.as_bytes(), id);
}

#[tokio::test]
async fn a_database_with_another_id_takes_the_one_of_the_storage_with_its_files() {
    let mut server = Server::new().await;
    server.put("before").await.unwrap();
    let id = std::fs::read(server.marker()).unwrap();
    server
        .record("UPDATE core.blob_storage SET id = gen_random_uuid()")
        .await;

    server.restart().await;
    server.put("holiday").await.unwrap();

    assert_eq!(std::fs::read(server.marker()).unwrap(), id);
    assert_eq!(server.recorded().await.as_bytes(), id);
}

#[tokio::test]
async fn a_damaged_marker_beside_the_files_is_written_again() {
    let mut server = Server::new().await;
    server.put("before").await.unwrap();
    let id = std::fs::read(server.marker()).unwrap();
    std::fs::write(server.marker(), "not an id").unwrap();

    server.restart().await;
    server.put("holiday").await.unwrap();

    assert_eq!(std::fs::read(server.marker()).unwrap(), id);
}

#[tokio::test]
async fn the_storage_of_another_server_is_not_used() {
    let mut server = Server::new().await;
    server.put("before").await.unwrap();
    let mut other = Server::new().await;
    other.put("theirs").await.unwrap();

    server.unmount();
    std::fs::copy(other.marker(), server.marker()).unwrap();
    assert!(refused(&server.put("holiday").await));
    server.restart().await;
    assert!(refused(&server.put("holiday").await));

    // Also not by a server that has no id yet.
    other.forget_marker().await;
    std::fs::rename(other.blobs(), other.data.path().join("disk")).unwrap();
    std::fs::create_dir(other.blobs()).unwrap();
    std::fs::copy(server.data.path().join("disk").join(MARKER), other.marker()).unwrap();
    other.restart().await;
    assert!(refused(&other.put("holiday").await));
}

#[tokio::test]
async fn an_empty_marker_made_by_hand_accepts_a_new_storage() {
    let mut server = Server::new().await;
    let old = server.put("before").await.unwrap();

    server.unmount();
    std::fs::write(server.marker(), "").unwrap();
    server.restart().await;
    let hash = server.put("holiday").await.unwrap();

    assert_ne!(std::fs::read(server.marker()).unwrap(), b"");
    // What the old storage held is lost, not away for a moment.
    assert_eq!(server.read(&old).await, Err(BlobError::Corrupted));
    assert_eq!(server.read(&hash).await.as_deref(), Ok(&b"holiday"[..]));
}

#[tokio::test]
async fn cleaning_up_stops_while_the_disk_is_away() {
    let server = Server::new().await;
    server.put("before").await.unwrap();
    assert_eq!(
        server.store.collect_orphans(&|| false).await.unwrap().found,
        0
    );

    server.unmount();
    let orphans = server.store.collect_orphans(&|| false).await;

    assert!(matches!(orphans, Err(BlobError::Unavailable(_))));
}

#[tokio::test]
async fn a_file_is_not_called_damaged_while_the_disk_is_away() {
    let mut server = Server::new().await;
    let hash = server.put("holiday").await.unwrap();

    server.unmount();
    let read = server.read(&hash).await;
    assert!(matches!(read, Err(BlobError::Unavailable(_))), "{read:?}");
    server.restart().await;
    let read = server.read(&hash).await;
    assert!(matches!(read, Err(BlobError::Unavailable(_))), "{read:?}");
    server.mount();

    assert_eq!(server.read(&hash).await.as_deref(), Ok(&b"holiday"[..]));
}

#[tokio::test]
async fn one_lost_file_is_called_damaged_and_the_others_are_read() {
    let server = Server::new().await;
    let lost = server.put("lost").await.unwrap();
    let kept = server.put("kept").await.unwrap();
    std::fs::remove_file(server.object(&lost)).unwrap();

    assert_eq!(server.read(&lost).await, Err(BlobError::Corrupted));
    assert_eq!(server.read(&kept).await.as_deref(), Ok(&b"kept"[..]));
}
