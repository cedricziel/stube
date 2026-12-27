//! The render job, with a decoder that writes a fixed preview.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use stube_blobs::store::StoreSettings;
use stube_blobs::{Backend, BlobsConfig};
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sandbox::Failure;
use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{HouseholdId, Thumbnail, Thumbnails};
use stube_testkit::fakes::TempScratch;

use super::*;
use crate::ModuleThumbnails;

/// A 4 by 3 picture, as far as its header says.
const PICTURE: &str = "GIF89a\x04\x00\x03\x00 a picture";
/// What the fake decoder writes: a 2 by 1 WebP that announces and carries EXIF.
const WRITTEN: &[u8] = b"RIFF\x32\0\0\0WEBPVP8X\x0a\0\0\0\x08\0\0\0\x01\0\0\0\0\0\
VP8 \x06\0\0\0small!EXIF\x06\0\0\0where!";
/// What is stored of it.
const PREVIEW: &[u8] = b"RIFF\x24\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\x01\0\0\0\0\0\
VP8 \x06\0\0\0small!";

#[derive(Default)]
struct Writes(AtomicUsize);

impl Decode for Writes {
    fn preview<'a>(
        &'a self,
        _: &'a Path,
        output_dir: &'a Path,
        _: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            tokio::fs::write(output_dir.join(OUTPUT), WRITTEN)
                .await
                .map_err(|_| Failure::Retry("write"))
        })
    }
}

/// No module here shares blobs, so nothing is asked.
#[derive(Debug)]
struct NoAuthz;

impl Authz for NoAuthz {
    fn check<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a str,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        unreachable!()
    }

    fn check_batch_as<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: stube_sdk::AccountId,
        _: &'a str,
        _: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        unreachable!()
    }

    fn check_batch<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a str,
        _: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        unreachable!()
    }

    fn access<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a str,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<Access, AuthzError>> {
        unreachable!()
    }

    fn list_objects<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a str,
        _: &'a str,
        _: Option<&'a str>,
        _: u16,
    ) -> BoxFuture<'a, Result<ListedObjects, AuthzError>> {
        unreachable!()
    }

    fn list_subjects<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a ObjectRef,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
        unreachable!()
    }

    fn write<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a [TupleWrite],
        _: &'a [TupleKey],
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        unreachable!()
    }

    fn remove_object<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        unreachable!()
    }

    fn acl_epoch<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, AuthzError>> {
        unreachable!()
    }
}

struct Fixture {
    _db: TestDb,
    store: BlobStore,
    files: Arc<dyn Blobs>,
    home: HouseholdId,
    decoder: Arc<Writes>,
    renderer: Renderer,
    _staging: tempfile::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let db = TestDb::new().await.unwrap();
        migrate(
            db.db(),
            &[
                stube_db::core_migrations(),
                stube_blobs::migrations(),
                stube_jobs::migrations(),
                crate::migrations(),
            ],
        )
        .await
        .unwrap();
        let staging = tempfile::tempdir().unwrap();
        let store = BlobStore::new(
            db.db().clone(),
            Backend::in_memory(staging.path().to_owned()),
            StoreSettings::from(&BlobsConfig::default()),
        );
        let home = Households::new(db.db().clone())
            .create("Home")
            .await
            .unwrap()
            .id;
        let decoder = Arc::new(Writes::default());
        let renderer = Renderer {
            store: store.clone(),
            blobs: Arc::new(store.for_module(CORE_ID, Arc::new(NoAuthz))),
            scratch: Arc::new(TempScratch::new()),
            decode: decoder.clone(),
            max_pixels: 100,
        };
        Self {
            files: Arc::new(store.for_module("files", Arc::new(NoAuthz))),
            _db: db,
            store,
            home,
            decoder,
            renderer,
            _staging: staging,
        }
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.home, "files.test")
    }

    /// A file referencing `bytes`.
    async fn file(&self, bytes: &str) -> (GlobalId, BlobHash) {
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let body = futures_util::stream::iter([Ok(bytes.to_owned().into())]);
        let (meta, receipt) = self
            .files
            .put(&self.scope(), Box::pin(body), None, None)
            .await
            .unwrap();
        let mut tx = self.store.begin(&self.scope()).await.unwrap();
        self.files
            .reference_scoped(&mut tx, &self.scope(), &meta.hash, &file, &receipt, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (file, meta.hash)
    }

    async fn ask(&self, (file, hash): &(GlobalId, BlobHash)) -> Thumbnail {
        ModuleThumbnails::new(self.store.clone(), "files")
            .request(&self.scope(), file, hash, "image/gif")
            .await
            .unwrap()
    }

    async fn value<T>(&self, query: &'static str) -> T
    where
        T: Send + Unpin + sqlx::Type<sqlx::Postgres>,
        for<'r> T: sqlx::Decode<'r, sqlx::Postgres>,
    {
        let mut tx = self.store.begin(&self.scope()).await.unwrap();
        sqlx::query_scalar(query)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    async fn row(&self) -> Uuid {
        self.value("SELECT id FROM core.thumbnails").await
    }

    async fn render(&self) {
        let id = self.row().await;
        self.renderer
            .render(&self.scope(), id, Box::pin(std::future::pending()))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn one_file_and_content_is_decoded_once() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;

    f.ask(&file).await;
    f.ask(&file).await;
    let mut tx = f.store.begin(&f.scope()).await.unwrap();
    sqlx::query("UPDATE core.jobs SET state = 'running'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    f.ask(&file).await;

    let jobs: i64 = f
        .value("SELECT count(*) FROM core.jobs WHERE queue = 'thumbnails'")
        .await;
    assert_eq!(jobs, 1);
}

#[tokio::test]
async fn a_job_that_is_gone_is_queued_again() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    let mut tx = f.store.begin(&f.scope()).await.unwrap();
    sqlx::query("DELETE FROM core.jobs")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    f.ask(&file).await;

    let jobs: i64 = f.value("SELECT count(*) FROM core.jobs").await;
    assert_eq!(jobs, 1);
}

#[tokio::test]
async fn a_finished_job_makes_the_preview_ready_and_forgets_who_asked() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    let mut tx = f.store.begin(&f.scope()).await.unwrap();
    sqlx::query("UPDATE core.thumbnails SET requested_by = id")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    f.render().await;

    let Thumbnail::Ready {
        width,
        height,
        data,
        ..
    } = f.ask(&file).await
    else {
        panic!("not ready");
    };
    assert_eq!((width, height, &data[..]), (2, 1, PREVIEW));
    let asker: Option<Uuid> = f.value("SELECT requested_by FROM core.thumbnails").await;
    assert_eq!(asker, None);
}

#[tokio::test]
async fn nothing_is_decoded_without_a_size_under_the_limit() {
    for bytes in ["GIF89a\x40\x01\x00\x01 too large", "no header at all"] {
        let f = Fixture::new().await;
        let file = f.file(bytes).await;
        f.ask(&file).await;

        f.render().await;

        assert_eq!(f.ask(&file).await, Thumbnail::Unavailable, "{bytes}");
        assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0, "{bytes}");
    }
}

#[tokio::test]
async fn a_file_that_dropped_the_content_gets_no_preview() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    let id = f.row().await;
    let mut tx = f.store.begin(&f.scope()).await.unwrap();
    f.files.release(&mut tx, &file.0, None).await.unwrap();
    tx.commit().await.unwrap();

    f.renderer
        .render(&f.scope(), id, Box::pin(std::future::pending()))
        .await
        .unwrap();

    let rows: i64 = f.value("SELECT count(*) FROM core.thumbnails").await;
    assert_eq!(rows, 0);
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
}
