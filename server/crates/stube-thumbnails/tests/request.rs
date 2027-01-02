//! `request`: who may ask, and what the answer may tell (change `shared-thumbnails`).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::sync::Arc;
use std::time::Duration;

use stube_blobs::store::{BlobStore, StoreSettings};
use stube_blobs::{Backend, BlobsConfig};
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{
    BlobError, BlobHash, Blobs, CORE_ID, GlobalId, HouseholdId, Thumbnail, ThumbnailSize,
    Thumbnails,
};
use stube_thumbnails::ModuleThumbnails;
use uuid::Uuid;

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
    ) -> stube_sdk::BoxFuture<'a, Result<bool, AuthzError>> {
        unreachable!()
    }

    fn check_batch_as<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: stube_sdk::AccountId,
        _: &'a str,
        _: &'a [ObjectRef],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        unreachable!()
    }

    fn check_batch<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a str,
        _: &'a [ObjectRef],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        unreachable!()
    }

    fn access<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a str,
        _: &'a ObjectRef,
    ) -> stube_sdk::BoxFuture<'a, Result<Access, AuthzError>> {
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
    ) -> stube_sdk::BoxFuture<'a, Result<ListedObjects, AuthzError>> {
        unreachable!()
    }

    fn list_subjects<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a ObjectRef,
        _: &'a str,
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
        unreachable!()
    }

    fn write<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a [TupleWrite],
        _: &'a [TupleKey],
    ) -> stube_sdk::BoxFuture<'a, Result<(), AuthzError>> {
        unreachable!()
    }

    fn remove_object<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a ObjectRef,
    ) -> stube_sdk::BoxFuture<'a, Result<(), AuthzError>> {
        unreachable!()
    }

    fn acl_epoch<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
    ) -> stube_sdk::BoxFuture<'a, Result<u64, AuthzError>> {
        unreachable!()
    }
}

struct Fixture {
    db: TestDb,
    store: BlobStore,
    home: HouseholdId,
    _staging: tempfile::TempDir,
}

/// The pool's size, as `TestDb::new` makes it.
const CONNECTIONS: usize = 5;

impl Fixture {
    async fn new() -> Self {
        let db = TestDb::new().await.unwrap();
        migrate(
            db.db(),
            &[
                stube_db::core_migrations(),
                stube_blobs::migrations(),
                stube_jobs::migrations(),
                stube_thumbnails::migrations(),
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
        Self {
            db,
            store,
            home,
            _staging: staging,
        }
    }

    fn thumbnails(&self) -> ModuleThumbnails {
        ModuleThumbnails::new(self.store.clone(), "files", Arc::new(NoAuthz))
    }

    /// Stores `bytes` for `module` and makes `owner` reference them.
    async fn keep(&self, module: &'static str, owner: &GlobalId, bytes: &str) -> BlobHash {
        let blobs = self.store.for_module(module, Arc::new(NoAuthz));
        let scope = TxScope::for_job(self.home, "files.test");
        let body = futures_util::stream::iter([Ok(bytes.to_owned().into())]);
        let (meta, receipt) = blobs.put(&scope, Box::pin(body), None, None).await.unwrap();
        let mut tx = self.store.begin(&scope).await.unwrap();
        blobs
            .reference_scoped(&mut tx, &scope, &meta.hash, owner, &receipt, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        meta.hash
    }

    async fn ask(
        &self,
        household: HouseholdId,
        owner: &GlobalId,
        hash: &BlobHash,
        media_type: &str,
    ) -> Result<Thumbnail, BlobError> {
        let scope = TxScope::for_job(household, "files.test");
        self.thumbnails()
            .request(&scope, owner, hash, media_type)
            .await
    }

    /// Repeats `ask` until `owner` has a preview in the queue. On a loaded machine a
    /// request can miss its turn to queue: it answers "pending" and the client asks again.
    async fn until_queued(
        &self,
        owner: &GlobalId,
        ask: impl AsyncFn() -> Result<Thumbnail, BlobError>,
    ) {
        for asked in 0.. {
            let mut tx = self.db.db().instance_tx().await.unwrap();
            let queued: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM core.thumbnails WHERE owner_id = $1)",
            )
            .bind(owner.uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
            drop(tx);
            if queued {
                return;
            }
            assert!(asked < 20, "20 requests queued no preview");
            assert_eq!(ask().await.unwrap(), Thumbnail::Pending);
        }
    }

    /// Asks for a preview not made yet until it is in the queue.
    async fn queue(&self, owner: &GlobalId, hash: &BlobHash, media_type: &str) {
        self.until_queued(owner, async || {
            self.ask(self.home, owner, hash, media_type).await
        })
        .await;
    }

    /// Sets every row of `owner` as `set` says, in place of the job.
    async fn settle(&self, owner: &GlobalId, set: &str) -> Uuid {
        let mut tx = self
            .store
            .begin(&TxScope::for_job(self.home, "files.test"))
            .await
            .unwrap();
        let id = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "UPDATE core.thumbnails SET {set} WHERE owner_id = $1 RETURNING id"
        )))
        .bind(owner.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn rows(&self) -> i64 {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query_scalar("SELECT count(*) FROM core.thumbnails")
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }
}

fn file() -> GlobalId {
    GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap()
}

#[tokio::test]
async fn a_module_gets_no_preview_of_content_it_does_not_reference() {
    let f = Fixture::new().await;
    let (mine, other) = (file(), file());
    let hash = f.keep("files", &mine, "a picture").await;

    let unreferenced = f.ask(f.home, &other, &hash, "image/jpeg").await;
    let foreign = GlobalId::from_parts("photos", "asset", Uuid::now_v7()).unwrap();
    let foreign = f.ask(f.home, &foreign, &hash, "image/jpeg").await;

    assert!(matches!(unreferenced, Err(BlobError::NotFound)));
    assert!(matches!(foreign, Err(BlobError::ForeignOwner)));
    assert_eq!(f.rows().await, 0);
}

#[tokio::test]
async fn another_household_has_no_preview() {
    let f = Fixture::new().await;
    let mine = file();
    let hash = f.keep("files", &mine, "a picture").await;
    let other = Households::new(f.db.db().clone())
        .create("Elsewhere")
        .await
        .unwrap()
        .id;

    let asked = f.ask(other, &mine, &hash, "image/jpeg").await;

    assert!(matches!(asked, Err(BlobError::NotFound)));
    assert_eq!(f.rows().await, 0);
}

#[tokio::test]
async fn another_household_has_no_large_preview() {
    let f = Fixture::new().await;
    let (mine, unrelated) = (file(), file());
    let hash = f.keep("files", &mine, "a picture").await;
    let photo = GlobalId::from_parts("photos", "asset", Uuid::now_v7()).unwrap();
    let other = Households::new(f.db.db().clone())
        .create("Elsewhere")
        .await
        .unwrap()
        .id;
    let ask = async |household, owner| {
        f.thumbnails()
            .request_sized(
                &TxScope::for_job(household, "files.test"),
                owner,
                &hash,
                "image/jpeg",
                ThumbnailSize::Large,
            )
            .await
    };

    // Once before the picture was asked for in its own household, and once after.
    for rows in [0, 1] {
        let elsewhere = ask(other, &mine).await;
        assert!(matches!(elsewhere, Err(BlobError::NotFound)));
        assert!(matches!(
            ask(f.home, &unrelated).await,
            Err(BlobError::NotFound)
        ));
        assert!(matches!(
            ask(f.home, &photo).await,
            Err(BlobError::ForeignOwner)
        ));
        assert_eq!(f.rows().await, rows);
        f.until_queued(&mine, async || ask(f.home, &mine).await)
            .await;
    }
}

#[tokio::test]
async fn an_uploaded_copy_of_a_private_picture_looks_never_seen() {
    let f = Fixture::new().await;
    for (content, state) in [
        ("still pending", "state = 'pending'"),
        (
            "made",
            "state = 'ready', thumb_hash = source_hash, width = 1, height = 1",
        ),
        ("broken", "state = 'failed'"),
    ] {
        let private = file();
        let hash = f.keep("files", &private, content).await;
        f.queue(&private, &hash, "image/jpeg").await;
        f.settle(&private, state).await;
        let copy = file();
        f.keep("files", &copy, content).await;
        let fresh = file();
        let unseen = f.keep("files", &fresh, &format!("unseen {content}")).await;

        let copied = f.ask(f.home, &copy, &hash, "image/jpeg").await.unwrap();
        let never = f.ask(f.home, &fresh, &unseen, "image/jpeg").await.unwrap();

        assert_eq!(copied, never, "{content}");
        assert_eq!(copied, Thumbnail::Pending, "{content}");
    }
}

#[tokio::test]
async fn a_finished_preview_is_returned_with_its_bytes() {
    let f = Fixture::new().await;
    let mine = file();
    let hash = f.keep("files", &mine, "a picture").await;
    f.queue(&mine, &hash, "image/heic").await;
    let row = f.settle(&mine, "asked_at = now()").await;
    let preview = GlobalId::from_parts(CORE_ID, "thumbnail", row).unwrap();
    let thumb = f.keep(CORE_ID, &preview, "small").await;
    f.settle(
        &mine,
        &format!("state = 'ready', width = 4, height = 3, thumb_hash = '\\x{thumb}'"),
    )
    .await;

    let asked = f.ask(f.home, &mine, &hash, "image/heic").await.unwrap();

    assert_eq!(
        asked,
        Thumbnail::Ready {
            hash: thumb,
            width: 4,
            height: 3,
            data: "small".into(),
        }
    );
}

#[tokio::test]
async fn a_failure_of_the_server_is_forgotten_after_its_time() {
    let f = Fixture::new().await;
    let mine = file();
    let hash = f.keep("files", &mine, "a picture").await;
    f.queue(&mine, &hash, "image/png").await;

    f.settle(
        &mine,
        "state = 'failed', retry_at = now() + interval '1 hour'",
    )
    .await;
    let early = f.ask(f.home, &mine, &hash, "image/png").await.unwrap();
    f.settle(&mine, "retry_at = now() - interval '1 second'")
        .await;
    let later = f.ask(f.home, &mine, &hash, "image/png").await.unwrap();

    assert_eq!(early, Thumbnail::Unavailable);
    assert_eq!(later, Thumbnail::Pending);
}

#[tokio::test]
async fn a_type_without_previews_queues_nothing() {
    let f = Fixture::new().await;
    let mine = file();
    let hash = f.keep("files", &mine, "a song").await;

    let asked = f.ask(f.home, &mine, &hash, "audio/mp4").await.unwrap();

    assert_eq!(asked, Thumbnail::Unavailable);
    assert_eq!(f.rows().await, 0);
}

/// Asks for the preview of each of `files` at the same time.
async fn at_once(f: &Fixture, files: &[(GlobalId, BlobHash)]) -> Vec<Thumbnail> {
    let asked = files
        .iter()
        .map(|(owner, hash)| f.ask(f.home, owner, hash, "image/jpeg"));
    let all = futures_util::future::join_all(asked);
    let answers = tokio::time::timeout(Duration::from_secs(30), all).await;
    assert!(
        answers.is_ok(),
        "the requests wait for each other's connections"
    );
    answers.unwrap().into_iter().map(Result::unwrap).collect()
}

/// `count` files, each with other content.
async fn files(f: &Fixture, count: usize) -> Vec<(GlobalId, BlobHash)> {
    let mut files = Vec::new();
    for n in 0..count {
        let owner = file();
        let hash = f.keep("files", &owner, &format!("picture {n}")).await;
        files.push((owner, hash));
    }
    files
}

#[tokio::test]
async fn more_made_previews_than_connections_are_asked_for_at_once() {
    let f = Fixture::new().await;
    // A screenful of a long list.
    let files = files(&f, 48).await;
    for (owner, hash) in &files {
        f.queue(owner, hash, "image/jpeg").await;
        let row = f.settle(owner, "asked_at = now()").await;
        let preview = GlobalId::from_parts(CORE_ID, "thumbnail", row).unwrap();
        let thumb = f.keep(CORE_ID, &preview, &format!("small {row}")).await;
        f.settle(
            owner,
            &format!("state = 'ready', width = 4, height = 3, thumb_hash = '\\x{thumb}'"),
        )
        .await;
    }

    let answers = at_once(&f, &files).await;

    assert!(
        answers
            .iter()
            .all(|answer| matches!(answer, Thumbnail::Ready { .. })),
        "{answers:?}"
    );
}

#[tokio::test]
async fn more_unmade_previews_than_connections_are_asked_for_at_once() {
    let f = Fixture::new().await;
    // More files than the pool has connections.
    let files = files(&f, CONNECTIONS * 2 + 2).await;

    let answers = at_once(&f, &files).await;

    assert_eq!(answers, vec![Thumbnail::Pending; files.len()]);
    for (owner, hash) in &files {
        f.queue(owner, hash, "image/jpeg").await;
    }
    assert_eq!(f.rows().await, i64::try_from(files.len()).unwrap());
}
