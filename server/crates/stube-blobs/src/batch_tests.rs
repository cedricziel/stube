//! Contents stored together: all or none, within the limits, and what a stop in between
//! leaves behind.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use bytes::Bytes;
use http::StatusCode;
use object_store::ObjectStoreExt as _;
use object_store::memory::InMemory;
use stube_sdk::{BlobError, BlobMeta, QuotaScope};
use tokio::sync::{mpsc, oneshot};

use crate::commit_tests::{Asking, Holdings};
use crate::config::BlobsConfig;
use crate::layout::object_key;
use crate::store::{BlobStore, StoreSettings};
use crate::testing::Fixture;

type Writes = mpsc::UnboundedReceiver<oneshot::Sender<bool>>;

/// A store whose every write waits for the test to say whether it works.
async fn asking() -> (Fixture, Writes) {
    let (writes, asked) = mpsc::unbounded_channel();
    let inner = InMemory::new();
    let fx = Fixture::over(Arc::new(Asking { inner, writes })).await;
    (fx, asked)
}

impl Fixture {
    /// Unlike `put_batch`, dropping this stops it, as a stop of the server does.
    async fn batch(&self, contents: &[&'static str]) -> Result<Vec<BlobMeta>, BlobError> {
        let contents = contents
            .iter()
            .map(|text| Bytes::from_static(text.as_bytes()))
            .collect();
        self.store
            .store_batch(self.household, Some(self.account), contents, None)
            .await
    }

    /// Limits the household, or the account in it, to `bytes`.
    async fn limit(&self, scope: QuotaScope, bytes: i64) {
        let account = (scope == QuotaScope::Account).then(|| self.account.uuid());
        let mut tx = self.tx(self.household).await;
        sqlx::query(
            "INSERT INTO core.storage_quotas (household_id, account_id, limit_bytes, updated_by) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(self.household.uuid())
        .bind(account)
        .bind(bytes)
        .bind(self.account.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Makes every pending row look a day and more old.
    async fn age_pending(&self) {
        self.sql("UPDATE core.blobs SET pending_since = now() - interval '25 hours' WHERE state = 'pending'")
            .await;
    }

    async fn objects(&self, metas: &[&str]) -> usize {
        let mut there = 0;
        for text in metas {
            let hash = stube_sdk::BlobHash::from_bytes(*blake3::hash(text.as_bytes()).as_bytes());
            let key = object_key(self.household, &hash);
            there += usize::from(self.store.backend().store().head(&key).await.is_ok());
        }
        there
    }
}

fn holdings(blobs: &[&str], claims: i64, used: [i64; 2]) -> Holdings {
    Holdings {
        blobs: blobs.iter().map(|&state| state.into()).collect(),
        claims,
        charges: claims,
        used: used.into(),
    }
}

/// Answers `count` writes with `works`, all of them waiting at the same time.
async fn answer(asked: &mut Writes, count: usize, works: bool) {
    let mut waiting = Vec::new();
    for _ in 0..count {
        waiting.push(asked.recv().await.unwrap());
    }
    for write in waiting {
        write.send(works).unwrap();
    }
}

#[tokio::test]
async fn a_batch_answers_in_order_and_counts_each_content_once() {
    let fx = Fixture::new().await;
    fx.batch(&["two"]).await.unwrap();

    let stored = fx.batch(&["one", "two", "three", "one"]).await.unwrap();

    let sizes: Vec<u64> = stored.iter().map(|meta| meta.size).collect();
    assert_eq!(sizes, [3, 3, 5, 3]);
    assert_eq!(stored[0], stored[3]);
    assert_eq!(fx.objects(&["one", "two", "three"]).await, 3);
    let all = ["present"; 3];
    assert_eq!(fx.holdings().await, holdings(&all, 3, [11, 11]));
    assert_eq!(fx.reserved(fx.household).await, [0, 0]);
    assert_eq!(fx.batch(&[]).await.unwrap().len(), 0);
}

#[tokio::test]
async fn a_batch_over_a_limit_stores_nothing() {
    for scope in [QuotaScope::Household, QuotaScope::Account] {
        let fx = Fixture::new().await;
        fx.limit(scope, 9).await;

        let refused = fx.batch(&["12345", "67890"]).await;

        assert_eq!(refused, Err(BlobError::InsufficientStorage { scope }));
        assert_eq!(fx.holdings().await.blobs, [""; 0]);
        assert_eq!(fx.objects(&["12345", "67890"]).await, 0);
        fx.batch(&["1234", "56789"]).await.unwrap();
    }
}

#[tokio::test]
async fn batches_at_the_same_time_stay_within_the_limit() {
    for scope in [QuotaScope::Household, QuotaScope::Account] {
        let (fx, mut asked) = asking().await;
        fx.limit(scope, 25).await;
        let batches = [
            ["a1234", "b1234"],
            ["c1234", "d1234"],
            ["e1234", "f1234"],
            ["g1234", "h1234"],
        ];

        let answering = async {
            while let Some(write) = asked.recv().await {
                write.send(true).unwrap();
            }
        };
        let storing =
            futures_util::future::join_all(batches.iter().map(|contents| fx.batch(contents)));
        let results = tokio::select! {
            results = storing => results,
            () = answering => unreachable!("the store is still there"),
        };

        let stored = results.iter().filter(|result| result.is_ok()).count();
        assert!((1..=2).contains(&stored), "{results:?}");
        for refused in results.iter().filter_map(|result| result.as_ref().err()) {
            assert_eq!(*refused, BlobError::InsufficientStorage { scope });
        }
        let left = fx.holdings().await;
        let account = left.used[1];
        assert_eq!(account, i64::try_from(stored).unwrap() * 10);
        assert!(account <= 25);
        if scope == QuotaScope::Household {
            assert!(left.used[0] <= 25);
        }
        assert_eq!(fx.reserved(fx.household).await, [0, 0]);
    }
}

#[tokio::test]
async fn the_same_contents_from_two_batches_at_once_count_once() {
    let (fx, mut asked) = asking().await;

    let (one, two, ()) = tokio::join!(
        fx.batch(&["same", "other"]),
        fx.batch(&["other", "same"]),
        // Both batches have their rows before the first object is there.
        answer(&mut asked, 4, true),
    );

    assert_eq!(one.unwrap()[0], two.unwrap()[1]);
    let both = ["present"; 2];
    assert_eq!(fx.holdings().await, holdings(&both, 2, [9, 9]));
}

#[tokio::test]
async fn a_failed_write_claims_nothing_and_leaves_no_row_without_an_object() {
    let (fx, mut asked) = asking().await;

    let (failed, ()) = tokio::join!(fx.batch(&["one", "two", "three"]), async {
        let first = asked.recv().await.unwrap();
        answer(&mut asked, 2, true).await;
        first.send(false).unwrap();
    });

    assert!(
        matches!(failed, Err(BlobError::Unavailable(_))),
        "{failed:?}"
    );
    let left = fx.holdings().await;
    // The two written ones are stored and unused: the collection finds them.
    assert_eq!(left.blobs, ["present"; 2]);
    assert_eq!((left.claims, left.charges, left.used[1]), (0, 0, 0));
    assert_eq!(fx.objects(&["one", "two", "three"]).await, 2);
    // Only what is stored counts: "one" and "two", or one of them and "three".
    assert!([6, 8].contains(&left.used[0]), "{left:?}");
    assert_eq!(fx.reserved(fx.household).await, [0, 0]);
}

/// Otherwise the contents would stay, counted for the household but for no account, and an
/// account could fill the disk past its limit by making its own batches fail.
#[tokio::test]
async fn nothing_can_take_the_room_of_a_batch_that_is_being_written() {
    let (fx, mut asked) = asking().await;
    fx.limit(QuotaScope::Account, 10).await;
    let quotas = fx.store.settings().quotas;

    let (stored, upload) = tokio::join!(fx.batch(&["12345", "67890"]), async {
        let first = asked.recv().await.unwrap();
        let mut tx = fx.tx(fx.household).await;
        let upload =
            crate::usage::reserve(tx.conn(), fx.household, Some(fx.account), 1, quotas).await;
        tx.commit().await.unwrap();
        answer(&mut asked, 1, true).await;
        first.send(true).unwrap();
        upload
    });

    let all = ["present"; 2];
    assert_eq!(fx.holdings().await, holdings(&all, 2, [10, 10]));
    stored.unwrap();
    let scope = QuotaScope::Account;
    assert_eq!(upload, Err(BlobError::InsufficientStorage { scope }));
    assert_eq!(fx.reserved(fx.household).await, [0, 0]);
}

#[tokio::test]
async fn a_batch_holds_no_transaction_and_no_lock_while_it_writes() {
    let (fx, mut asked) = asking().await;

    let (stored, ()) = tokio::join!(fx.batch(&["one", "two"]), async {
        let first = asked.recv().await.unwrap();
        let mut tx = fx.tx(fx.household).await;
        // Only what the store's own role does: PostgreSQL cleans up new tables by itself, and
        // its workers lock them.
        let held: (i64, i64) = sqlx::query_as(
            "WITH own AS (SELECT pid, xact_start FROM pg_stat_activity \
                WHERE datname = current_database() AND usename = session_user \
                  AND pid <> pg_backend_pid()) \
             SELECT (SELECT count(*) FROM own WHERE xact_start IS NOT NULL), \
               (SELECT count(*) FROM pg_locks JOIN own USING (pid) \
                WHERE database = (SELECT oid FROM pg_database WHERE datname = current_database()))",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(held, (0, 0));
        answer(&mut asked, 1, true).await;
        first.send(true).unwrap();
    });

    stored.unwrap();
}

/// The person closes the app while the contents are written.
#[tokio::test]
async fn a_batch_whose_request_ends_is_finished_and_charged() {
    let (fx, mut asked) = asking().await;
    let contents = vec![Bytes::from_static(b"one"), Bytes::from_static(b"two")];
    {
        let batch = fx
            .store
            .put_batch(fx.household, Some(fx.account), contents, None);
        tokio::pin!(batch);
        tokio::select! {
            result = &mut batch => panic!("finished unasked: {result:?}"),
            first = asked.recv() => {
                first.unwrap().send(true).unwrap();
            }
        }
    }

    let finished = async {
        answer(&mut asked, 1, true).await;
        while fx.holdings().await != holdings(&["present"; 2], 2, [6, 6]) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), finished)
        .await
        .unwrap();
    assert_eq!(fx.reserved(fx.household).await, [0, 0]);
}

/// The connection ends in the middle of the last transaction, as when the database stops.
#[tokio::test]
async fn a_database_that_goes_away_at_the_end_claims_nothing() {
    let fx = Fixture::new().await;
    fx.sql(
        "CREATE FUNCTION core.stop() RETURNS trigger LANGUAGE plpgsql AS \
           $$ BEGIN PERFORM pg_terminate_backend(pg_backend_pid()); RETURN NEW; END $$; \
         CREATE TRIGGER stop AFTER INSERT ON core.blob_charges FOR EACH ROW \
           EXECUTE FUNCTION core.stop()",
    )
    .await;

    let failed = fx.batch(&["one", "two"]).await;

    assert!(failed.is_err());
    let unused = ["present"; 2];
    assert_eq!(fx.holdings().await, holdings(&unused, 0, [6, 0]));
    fx.sql("DROP FUNCTION core.stop CASCADE").await;
    fx.batch(&["one", "two"]).await.unwrap();
    assert_eq!(fx.holdings().await, holdings(&unused, 2, [6, 6]));
}

/// The server stops while it writes the objects: nothing after that point runs.
#[tokio::test]
async fn what_a_stopped_server_leaves_is_given_up_after_a_day() {
    let (fx, mut asked) = asking().await;
    {
        let batch = fx.batch(&["one", "two"]);
        tokio::pin!(batch);
        let written = async {
            asked.recv().await.unwrap().send(true).unwrap();
            let second = asked.recv().await.unwrap();
            while fx.objects(&["one", "two"]).await == 0 {
                tokio::task::yield_now().await;
            }
            second
        };
        tokio::select! {
            result = &mut batch => panic!("finished unasked: {result:?}"),
            _second = written => {}
        }
    }
    let pending = ["pending"; 2];
    assert_eq!(fx.holdings().await, holdings(&pending, 0, [6, 0]));

    assert_eq!(fx.store.abandon_stale().await.unwrap(), 0);
    assert_eq!(fx.holdings().await, holdings(&pending, 0, [6, 0]));

    fx.age_pending().await;
    assert_eq!(fx.store.abandon_stale().await.unwrap(), 2);
    assert_eq!(fx.holdings().await, holdings(&[], 0, [0, 0]));
    // The written one is left to the cleanup of orphans, which removes nothing by default.
    assert_eq!(fx.objects(&["one", "two"]).await, 1);
}

/// The database is older than the file: its row is `pending`, and the upload finished since.
#[tokio::test]
async fn a_finished_file_outlives_its_old_row_in_a_restored_database() {
    let day = Duration::from_secs(86_400);
    for (gc_delete, gc_grace, row, object) in [
        (false, 7 * day, false, true),
        (false, Duration::ZERO, false, true),
        // The row is old enough, the file is not.
        (true, 7 * day, true, true),
        (true, Duration::ZERO, false, false),
    ] {
        let case = format!("gc_delete {gc_delete}, gc_grace {gc_grace:?}");
        let fx = Fixture::new().await;
        fx.batch(&["photo"]).await.unwrap();
        fx.sql(
            "DELETE FROM core.blob_charges; DELETE FROM core.blob_claims; \
             UPDATE core.storage_usage SET used_bytes = 0 WHERE account_id IS NOT NULL; \
             UPDATE core.blobs SET state = 'pending', pending_since = now() - interval '9 days'",
        )
        .await;
        let config = BlobsConfig {
            gc_grace,
            gc_delete,
            ..BlobsConfig::default()
        };
        let store = BlobStore::new(
            fx.db.db().clone(),
            fx.store.backend().clone(),
            StoreSettings::from(&config),
        );

        assert_eq!(
            store.abandon_stale().await.unwrap(),
            u64::from(!row),
            "{case}"
        );

        let left = if row {
            holdings(&["pending"], 0, [5, 0])
        } else {
            holdings(&[], 0, [0, 0])
        };
        assert_eq!(fx.holdings().await, left, "{case}");
        assert_eq!(fx.objects(&["photo"]).await, usize::from(object), "{case}");
        // Sent again, it is stored whatever was left.
        fx.batch(&["photo"]).await.unwrap();
        assert_eq!(
            fx.holdings().await,
            holdings(&["present"], 1, [5, 5]),
            "{case}"
        );
        assert_eq!(fx.objects(&["photo"]).await, 1, "{case}");
    }
}

/// With removal on, a leftover goes with its row only after the grace.
#[tokio::test]
async fn an_old_row_waits_for_the_grace_when_files_are_removed() {
    let fx = Fixture::new().await;
    fx.batch(&["photo"]).await.unwrap();
    fx.sql(
        "DELETE FROM core.blob_charges; DELETE FROM core.blob_claims; \
         UPDATE core.blobs SET state = 'pending', pending_since = now()",
    )
    .await;
    fx.age_pending().await;
    let config = BlobsConfig {
        gc_delete: true,
        ..BlobsConfig::default()
    };
    let backend = fx.store.backend().clone();
    let store = BlobStore::new(fx.db.db().clone(), backend, StoreSettings::from(&config));

    assert_eq!(store.abandon_stale().await.unwrap(), 0);

    assert_eq!(fx.holdings().await.blobs, ["pending"]);
    assert_eq!(fx.objects(&["photo"]).await, 1);
}

#[tokio::test]
async fn the_row_of_a_slow_upload_is_never_given_up() {
    let (fx, mut asked) = asking().await;
    let id = fx.open(fx.household, 6, b"").await;

    let (status, ()) = tokio::join!(fx.finish_upload(id, Body::from("photo!")), async {
        let write = asked.recv().await.unwrap();
        fx.age_pending().await;
        assert_eq!(fx.store.abandon_stale().await.unwrap(), 0);
        assert_eq!(fx.holdings().await.blobs, ["pending"]);
        write.send(true).unwrap();
    });

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(fx.holdings().await, holdings(&["present"], 1, [6, 6]));
}

#[tokio::test]
async fn an_old_row_is_kept_while_a_new_batch_writes_it() {
    let (fx, mut asked) = asking().await;
    {
        let batch = fx.batch(&["one"]);
        tokio::pin!(batch);
        tokio::select! {
            result = &mut batch => panic!("finished unasked: {result:?}"),
            _write = asked.recv() => {}
        }
    }
    fx.age_pending().await;

    let (stored, ()) = tokio::join!(fx.batch(&["one"]), async {
        let write = asked.recv().await.unwrap();
        assert_eq!(fx.store.abandon_stale().await.unwrap(), 0);
        write.send(true).unwrap();
    });

    stored.unwrap();
    assert_eq!(fx.holdings().await, holdings(&["present"], 1, [3, 3]));
}
