//! How an upload finishes, or does not (design decision 5): two uploads of the same
//! content, a transaction that fails, a crash and a request that goes away.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use axum::Extension;
use axum::body::Body;
use axum::extract::Path;
use bytes::Bytes;
use futures_util::stream::BoxStream;
use http::StatusCode;
use object_store::memory::InMemory;
use object_store::path::Path as ObjectPath;
use object_store::{
    CopyOptions, GetOptions, GetResult, ListResult, MultipartUpload, ObjectMeta, ObjectStore,
    ObjectStoreExt as _, PutMultipartOptions, PutOptions, PutPayload, PutResult,
};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use crate::append::{Held, Quota};
use crate::marker::MARKER;
use crate::testing::{Fixture, append_headers};

/// Objects in memory whose every write waits for the test to say whether it works.
#[derive(Debug)]
pub(crate) struct Asking {
    pub(crate) inner: InMemory,
    pub(crate) writes: mpsc::UnboundedSender<oneshot::Sender<bool>>,
}

impl fmt::Display for Asking {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Asking")
    }
}

#[async_trait]
impl ObjectStore for Asking {
    async fn put_opts(
        &self,
        location: &ObjectPath,
        payload: PutPayload,
        opts: PutOptions,
    ) -> object_store::Result<PutResult> {
        let (answer, works) = oneshot::channel();
        self.writes.send(answer).unwrap();
        if works.await.unwrap() {
            return self.inner.put_opts(location, payload, opts).await;
        }
        Err(object_store::Error::Generic {
            store: "asking",
            source: "refused".into(),
        })
    }

    async fn put_multipart_opts(
        &self,
        location: &ObjectPath,
        opts: PutMultipartOptions,
    ) -> object_store::Result<Box<dyn MultipartUpload>> {
        self.inner.put_multipart_opts(location, opts).await
    }

    async fn get_opts(
        &self,
        location: &ObjectPath,
        options: GetOptions,
    ) -> object_store::Result<GetResult> {
        self.inner.get_opts(location, options).await
    }

    fn delete_stream(
        &self,
        locations: BoxStream<'static, object_store::Result<ObjectPath>>,
    ) -> BoxStream<'static, object_store::Result<ObjectPath>> {
        self.inner.delete_stream(locations)
    }

    fn list(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> BoxStream<'static, object_store::Result<ObjectMeta>> {
        self.inner.list(prefix)
    }

    async fn list_with_delimiter(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> object_store::Result<ListResult> {
        self.inner.list_with_delimiter(prefix).await
    }

    async fn copy_opts(
        &self,
        from: &ObjectPath,
        to: &ObjectPath,
        options: CopyOptions,
    ) -> object_store::Result<()> {
        self.inner.copy_opts(from, to, options).await
    }
}

/// Makes the transaction that finishes an upload fail.
const REFUSE_COMPLETION: &str = "CREATE FUNCTION core.refuse() RETURNS trigger LANGUAGE plpgsql AS \
           $$ BEGIN RAISE 'refused'; END $$; \
         CREATE TRIGGER refuse BEFORE UPDATE ON core.uploads FOR EACH ROW \
           WHEN (NEW.state = 'complete') EXECUTE FUNCTION core.refuse()";

/// What the household holds: its blob rows' states, its claims and charges, and the used
/// bytes of the household and the account.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Holdings {
    pub(crate) blobs: Vec<String>,
    pub(crate) claims: i64,
    pub(crate) charges: i64,
    pub(crate) used: Vec<i64>,
}

impl Fixture {
    pub(crate) async fn holdings(&self) -> Holdings {
        let mut tx = self.tx(self.household).await;
        let blobs = sqlx::query_scalar("SELECT state FROM core.blobs ORDER BY hash")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        let (claims, charges) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM core.blob_claims), \
                    (SELECT count(*) FROM core.blob_charges)",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let used = sqlx::query_scalar(
            "SELECT used_bytes FROM core.storage_usage ORDER BY account_id NULLS FIRST",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        Holdings {
            blobs,
            claims,
            charges,
            used,
        }
    }

    /// Sends `body` as the last append of the empty upload `id`; the answer's status.
    pub(crate) async fn finish_upload(&self, id: Uuid, body: Body) -> StatusCode {
        crate::append::append(
            Extension(self.handle.clone()),
            self.principal().await,
            Path(id.to_string()),
            append_headers(0, true),
            body,
        )
        .await
        .map_or_else(|problem| problem.status(), |response| response.status())
    }

    /// Runs the recovery, which must not fail; what it completed and failed.
    async fn recover(&self) -> (u64, u64) {
        let recovered = self.store.recover_uploads().await.unwrap();
        (recovered.completed, recovered.failed)
    }

    /// An upload of `photo!` whose finishing transaction failed: its content is staged,
    /// its hash recorded and its blob row `pending`.
    async fn interrupted(&self) -> Uuid {
        let id = self.open(self.household, 6, b"").await;
        self.sql(REFUSE_COMPLETION).await;
        let status = self.finish_upload(id, Body::from("photo!")).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        self.sql("DROP FUNCTION core.refuse CASCADE").await;
        id
    }

    pub(crate) async fn sql(&self, statement: &'static str) {
        let mut tx = self.tx(self.household).await;
        sqlx::raw_sql(statement).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn a_failed_publish_keeps_the_pending_row_of_another_upload_of_the_same_content() {
    let (writes, mut asked) = mpsc::unbounded_channel();
    let fx = Fixture::over(Arc::new(Asking {
        inner: InMemory::new(),
        writes,
    }))
    .await;
    let failing = fx.open(fx.household, 6, b"").await;
    let working = fx.open(fx.household, 6, b"").await;

    let test = async {
        // Both are past the decide step before either write is answered.
        let first = asked.recv().await.unwrap();
        let second = asked.recv().await.unwrap();
        (first, second)
    };
    let one = fx.finish_upload(failing, Body::from("photo!"));
    let two = fx.finish_upload(working, Body::from("photo!"));
    tokio::pin!(one, two);
    let mut test = Box::pin(test);
    let (first, second) = tokio::select! {
        writes = &mut test => writes,
        status = &mut one => panic!("finished unasked: {status}"),
        status = &mut two => panic!("finished unasked: {status}"),
    };
    // Either upload may have asked first: fail one, then see who it was.
    first.send(false).unwrap();
    let (survivor, lost) = tokio::select! {
        status = &mut one => {
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            (working, failing)
        }
        status = &mut two => {
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            (failing, working)
        }
    };
    assert_eq!(fx.holdings().await.blobs, ["pending"]);
    second.send(true).unwrap();
    let status = if survivor == working {
        two.await
    } else {
        one.await
    };

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        fx.holdings().await,
        Holdings {
            blobs: vec!["present".into()],
            claims: 1,
            charges: 1,
            used: vec![6, 6],
        }
    );
    // The other one can still be resumed.
    assert_eq!(fx.state(fx.household, lost).await, "committing");
    assert!(fx.staged(fx.household, lost).exists());
    assert_eq!(fx.reserved(fx.household).await, [6, 6]);
}

#[tokio::test]
async fn content_sent_again_starts_its_grace_again() {
    let fx = Fixture::new().await;
    let first = fx.open(fx.household, 6, b"").await;
    assert_eq!(
        fx.finish_upload(first, Body::from("photo!")).await,
        StatusCode::CREATED
    );
    // Nothing refers to it, and has not for longer than any grace.
    fx.sql("UPDATE core.blobs SET unreferenced_since = now() - interval '30 days'")
        .await;

    let again = fx.open(fx.household, 6, b"").await;
    assert_eq!(
        fx.finish_upload(again, Body::from("photo!")).await,
        StatusCode::CREATED
    );

    // Whoever sent it has yet to refer to it: a collection must not take it first.
    let mut tx = fx.tx(fx.household).await;
    let fresh: bool =
        sqlx::query_scalar("SELECT unreferenced_since > now() - interval '1 hour' FROM core.blobs")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert!(fresh);
}

#[tokio::test]
async fn a_failed_publish_alone_takes_its_pending_row_back() {
    let (writes, mut asked) = mpsc::unbounded_channel();
    let fx = Fixture::over(Arc::new(Asking {
        inner: InMemory::new(),
        writes,
    }))
    .await;
    let id = fx.open(fx.household, 6, b"").await;

    let (status, ()) = tokio::join!(fx.finish_upload(id, Body::from("photo!")), async {
        asked.recv().await.unwrap().send(false).unwrap();
    });

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let holdings = fx.holdings().await;
    assert!(holdings.blobs.is_empty(), "{holdings:?}");
    assert_eq!(holdings.used, [0, 0]);
    assert_eq!(fx.state(fx.household, id).await, "committing");
}

/// A write below an absent disk works, and its content is hidden once the disk is back.
#[tokio::test]
async fn an_upload_is_not_stored_when_the_disk_goes_away_while_it_is_written() {
    let (writes, mut asked) = mpsc::unbounded_channel();
    let objects = Arc::new(Asking {
        inner: InMemory::new(),
        writes,
    });
    let fx = Fixture::with_backend(objects, |backend| backend.with_marker()).await;
    let (ready, ()) = tokio::join!(fx.store.check_storage(), async {
        asked.recv().await.unwrap().send(true).unwrap();
    });
    ready.unwrap();
    let id = fx.open(fx.household, 6, b"").await;
    let marker = ObjectPath::from(MARKER);

    let (status, ()) = tokio::join!(fx.finish_upload(id, Body::from("photo!")), async {
        let write = asked.recv().await.unwrap();
        let objects = fx.store.backend().store();
        objects.delete(&marker).await.unwrap();
        write.send(true).unwrap();
    });

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(fx.holdings().await.blobs, Vec::<String>::new());
    assert_eq!(
        std::fs::read(fx.staged(fx.household, id)).unwrap(),
        b"photo!"
    );
}

#[tokio::test]
async fn an_upload_waits_open_for_the_disk_and_is_then_completed() {
    let objects = Arc::new(InMemory::new());
    let fx = Fixture::with_backend(objects.clone(), |backend| backend.with_marker()).await;
    fx.store.check_storage().await.unwrap();
    let id = fx.open(fx.household, 6, b"").await;
    let marker = ObjectPath::from(MARKER);
    let content = objects.get(&marker).await.unwrap().bytes().await.unwrap();
    objects.delete(&marker).await.unwrap();

    let status = fx.finish_upload(id, Body::from("photo!")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(fx.state(fx.household, id).await, "open");
    assert_eq!(fx.head(id).await, StatusCode::NO_CONTENT);

    objects.put(&marker, content.into()).await.unwrap();
    let last = crate::append::append(
        Extension(fx.handle.clone()),
        fx.principal().await,
        Path(id.to_string()),
        append_headers(6, true),
        Body::empty(),
    )
    .await;
    assert!(last.is_ok(), "{last:?}");
    assert_eq!(fx.holdings().await.blobs, ["present"]);
}

/// The recovery gives up on what it cannot store in time, but not while it is not its fault.
#[tokio::test]
async fn an_interrupted_upload_is_not_given_up_while_the_disk_is_away() {
    let objects = Arc::new(InMemory::new());
    let fx = Fixture::with_backend(objects.clone(), |backend| backend.with_marker()).await;
    let id = fx.interrupted().await;
    fx.age(id).await;
    objects.delete(&ObjectPath::from(MARKER)).await.unwrap();

    assert!(fx.store.recover_uploads().await.is_err());

    assert_eq!(fx.state(fx.household, id).await, "committing");
    assert!(fx.staged(fx.household, id).exists());
}

/// A sync that fails is a failed write of the store, and nothing counts as stored before it.
#[tokio::test]
async fn a_file_is_stored_only_once_it_is_on_the_disk() {
    let (writes, mut asked) = mpsc::unbounded_channel();
    let fx = Fixture::over(Arc::new(Asking {
        inner: InMemory::new(),
        writes,
    }))
    .await;
    let id = fx.open(fx.household, 6, b"").await;
    let staged = fx.staged(fx.household, id);

    let (status, ()) = tokio::join!(fx.finish_upload(id, Body::from("photo!")), async {
        let write = asked.recv().await.unwrap();
        assert_eq!(fx.holdings().await.blobs, ["pending"]);
        assert_eq!(std::fs::read(&staged).unwrap(), b"photo!");
        write.send(false).unwrap();
    });
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(fx.holdings().await.blobs, Vec::<String>::new());
    assert_eq!(std::fs::read(&staged).unwrap(), b"photo!");

    let (recovered, ()) = tokio::join!(fx.recover(), async {
        let write = asked.recv().await.unwrap();
        assert_eq!(fx.holdings().await.blobs, ["pending"]);
        assert!(staged.exists());
        write.send(true).unwrap();
    });
    assert_eq!(recovered, (1, 0));
    assert_eq!(fx.holdings().await.blobs, ["present"]);
    assert!(!staged.exists());
}

#[tokio::test]
async fn a_failed_finish_leaves_the_upload_whole_and_charges_nothing() {
    let fx = Fixture::new().await;
    let id = fx.open(fx.household, 6, b"").await;
    fx.sql(REFUSE_COMPLETION).await;

    let status = fx.finish_upload(id, Body::from("photo!")).await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(fx.state(fx.household, id).await, "committing");
    assert_eq!(
        std::fs::read(fx.staged(fx.household, id)).unwrap(),
        b"photo!"
    );
    assert_eq!(fx.reserved(fx.household).await, [6, 6]);
    // The blob is the household's from the decide step on, but nobody has it yet.
    assert_eq!(
        fx.holdings().await,
        Holdings {
            blobs: vec!["pending".into()],
            claims: 0,
            charges: 0,
            used: vec![6, 0],
        }
    );
}

#[tokio::test]
async fn a_reservation_left_by_a_crash_goes_with_its_upload() {
    let fx = Fixture::new().await;
    let id = fx.open_with(fx.household, None, b"").await;
    let mut quota = Quota::new(fx.store.clone(), fx.household, fx.account, id, true);
    quota.grow_to(10).await.unwrap();
    // A crash: nothing after the reservation runs, not even the drop.
    std::mem::forget(quota);
    assert!(fx.reserved(fx.household).await.iter().all(|&n| n >= 10));
    fx.age(id).await;

    assert_eq!(fx.store.expire_uploads().await.unwrap(), 1);

    assert_eq!(fx.reserved(fx.household).await, [0, 0]);
}

#[tokio::test]
async fn an_append_cancelled_midway_releases_its_reservation_once() {
    let fx = Fixture::new().await;
    fx.open(fx.household, 1 << 30, b"").await;
    let id = fx.open_with(fx.household, None, b"").await;
    let mut quota = Quota::new(fx.store.clone(), fx.household, fx.account, id, true);
    quota.grow_to(10).await.unwrap();
    let scope = stube_sdk::TxScope::for_job(fx.household, "core.blobs.test");

    assert!(
        fx.store
            .cancel_upload(&scope, fx.account, id)
            .await
            .unwrap()
    );
    quota.release().await;

    assert_eq!(fx.reserved(fx.household).await, [1 << 30, 1 << 30]);
}

#[tokio::test]
async fn a_single_request_upload_holds_its_lock_until_the_request_ends() {
    let fx = Fixture::new().await;
    let (chunks, mut arriving) = mpsc::channel::<Bytes>(1);
    let (reading, read) = oneshot::channel();
    let mut reading = Some(reading);
    let body = Body::from_stream(futures_util::stream::poll_fn(move |cx| {
        if let Some(reading) = reading.take() {
            let _ = reading.send(());
        }
        arriving
            .poll_recv(cx)
            .map(|chunk| chunk.map(Ok::<_, std::io::Error>))
    }));
    let mut headers = append_headers(0, true);
    headers.remove("upload-offset");
    let request = tokio::spawn(crate::upload::create(
        Extension(fx.handle.clone()),
        fx.principal().await,
        headers,
        body,
    ));
    read.await.unwrap();
    let mut tx = fx.tx(fx.household).await;
    let (id, state): (Uuid, String) = sqlx::query_as("SELECT id, state FROM core.uploads")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    drop(tx);
    assert_eq!(state, "committing");
    assert!(
        Held::try_take(fx.household, id).is_none(),
        "nobody holds it"
    );

    // The connection drops: the request goes, and the lock with it.
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());

    assert!(chunks.is_closed(), "the request still reads its body");
    assert!(Held::try_take(fx.household, id).is_some());
    assert_eq!(fx.state(fx.household, id).await, "committing");
    assert_eq!(fx.holdings().await.blobs, Vec::<String>::new());
}

/// Everything `photo!` holds once one account uploaded it.
fn stored() -> Holdings {
    Holdings {
        blobs: vec!["present".into()],
        claims: 1,
        charges: 1,
        used: vec![6, 6],
    }
}

/// What is left when an upload of `photo!` failed.
fn nothing() -> Holdings {
    Holdings {
        blobs: Vec::new(),
        claims: 0,
        charges: 0,
        used: vec![0, 0],
    }
}

#[tokio::test]
async fn committing_upload_resumes_from_staging_after_crash() {
    let fx = Fixture::new().await;
    let id = fx.interrupted().await;

    assert_eq!(fx.recover().await, (1, 0));

    assert_eq!(fx.state(fx.household, id).await, "complete");
    assert_eq!(fx.holdings().await, stored());
    assert_eq!(fx.reserved(fx.household).await, [0, 0]);
    assert!(!fx.staged(fx.household, id).exists());
    // Another run changes nothing.
    assert_eq!(fx.recover().await, (0, 0));
    assert_eq!(fx.holdings().await, stored());
}

#[tokio::test]
async fn a_committing_upload_without_a_recorded_hash_resumes_when_its_file_is_whole() {
    let fx = Fixture::new().await;
    fx.open(fx.household, 6, b"photo!").await;
    fx.sql("UPDATE core.uploads SET state = 'committing', \"offset\" = 6")
        .await;

    assert_eq!(fx.recover().await, (1, 0));

    assert_eq!(fx.holdings().await, stored());
    assert_eq!(fx.reserved(fx.household).await, [0, 0]);
}

#[tokio::test]
async fn a_single_request_upload_cut_short_by_a_crash_is_not_stored() {
    let fx = Fixture::new().await;
    // Its body was still arriving: `committing`, with no offset and no hash.
    let id = fx.open_with(fx.household, None, b"pho").await;
    fx.store
        .reserve_for_upload(fx.household, fx.account, id, 6)
        .await
        .unwrap();
    fx.sql("UPDATE core.uploads SET state = 'committing'").await;

    assert_eq!(fx.recover().await, (0, 1));

    assert_eq!(fx.state(fx.household, id).await, "failed");
    assert_eq!(fx.head(id).await, StatusCode::NOT_FOUND);
    assert!(!fx.staged(fx.household, id).exists());
    assert_eq!(fx.holdings().await, nothing());
    assert_eq!(fx.reserved(fx.household).await, [0, 0]);
}

#[tokio::test]
async fn a_committing_upload_whose_file_is_gone_fails_and_takes_its_pending_row_back() {
    let fx = Fixture::new().await;
    let id = fx.interrupted().await;
    std::fs::remove_file(fx.staged(fx.household, id)).unwrap();

    assert_eq!(fx.recover().await, (0, 1));

    assert_eq!(fx.state(fx.household, id).await, "failed");
    assert_eq!(fx.holdings().await, nothing());
    assert_eq!(fx.reserved(fx.household).await, [0, 0]);
}

#[tokio::test]
async fn a_lost_upload_leaves_the_pending_row_another_one_is_committing() {
    let fx = Fixture::new().await;
    let lost = fx.interrupted().await;
    let other = fx.interrupted().await;
    std::fs::remove_file(fx.staged(fx.household, lost)).unwrap();
    // A request still works on the other one.
    let busy = Held::try_take(fx.household, other).unwrap();

    assert_eq!(fx.recover().await, (0, 1));

    assert_eq!(fx.state(fx.household, lost).await, "failed");
    assert_eq!(fx.state(fx.household, other).await, "committing");
    assert_eq!(fx.holdings().await.blobs, ["pending"]);
    assert_eq!(fx.reserved(fx.household).await, [6, 6]);

    drop(busy);
    assert_eq!(fx.recover().await, (1, 0));
    assert_eq!(fx.holdings().await, stored());
}

#[tokio::test]
async fn a_photo_already_stored_stays_when_its_upload_cannot_be_completed() {
    let fx = Fixture::new().await;
    // An earlier server stored the photo and then failed to mark the upload.
    let id = fx.open(fx.household, 6, b"").await;
    assert_eq!(
        fx.finish_upload(id, Body::from("photo!")).await,
        StatusCode::CREATED
    );
    fx.sql("UPDATE core.uploads SET state = 'committing', result_hash = NULL")
        .await;

    assert_eq!(fx.recover().await, (0, 1));

    assert_eq!(fx.state(fx.household, id).await, "failed");
    assert_eq!(fx.holdings().await, stored());
}

#[tokio::test]
async fn an_upload_that_cannot_be_stored_is_retried_until_it_expires() {
    let fx = Fixture::new().await;
    let id = fx.interrupted().await;
    fx.sql(REFUSE_COMPLETION).await;

    assert!(fx.store.recover_uploads().await.is_err());
    assert_eq!(fx.state(fx.household, id).await, "committing");
    assert!(fx.staged(fx.household, id).exists());

    fx.age(id).await;
    assert_eq!(fx.recover().await, (0, 1));

    assert_eq!(fx.state(fx.household, id).await, "failed");
    assert!(!fx.staged(fx.household, id).exists());
    assert_eq!(fx.holdings().await, nothing());
    assert_eq!(fx.reserved(fx.household).await, [0, 0]);
}

#[tokio::test]
async fn a_committing_upload_that_is_not_what_the_client_declared_fails() {
    for change in [
        "UPDATE core.uploads SET state = 'committing', \"offset\" = 6, length = 7",
        "UPDATE core.uploads SET state = 'committing', \"offset\" = 6, \
         expect_blake3 = decode(repeat('00', 32), 'hex')",
        "UPDATE core.uploads SET state = 'committing', \"offset\" = 6, \
         expect_sha256 = decode(repeat('00', 32), 'hex')",
    ] {
        let fx = Fixture::new().await;
        let id = fx.open(fx.household, 6, b"photo!").await;
        fx.sql(change).await;

        assert_eq!(fx.recover().await, (0, 1), "{change}");

        assert_eq!(fx.state(fx.household, id).await, "failed", "{change}");
        assert!(!fx.staged(fx.household, id).exists(), "{change}");
        assert_eq!(fx.holdings().await, nothing(), "{change}");
        assert_eq!(fx.reserved(fx.household).await, [0, 0], "{change}");
    }
}
