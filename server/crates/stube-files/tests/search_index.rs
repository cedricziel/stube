//! The job that keeps a node's search document: it reads the file outside a transaction, so
//! that it needs one connection at a time and a writer need not wait for it.

#![expect(clippy::unwrap_used, reason = "the tests fail by panicking")]

pub mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use common::{
    Storage, begin, context_recording, contributions_of, household, member, migrated, migrated_on,
};
use stube_db::Db;
use stube_db::testing::TestDb;
use stube_sdk::jobs::{JobControl, JobCtx, JobError, JobId, JobKind, JobOutcome};
use stube_sdk::search::{IndexDocument, Search, SearchError, SearchPage, SearchQuery};
use stube_sdk::{
    BoxFuture, GlobalId, HouseholdId, HouseholdTx, Module, ModuleCtx, Principal, Problem,
};
use uuid::Uuid;

/// The titles and texts handed to search.
#[derive(Debug, Default)]
struct Indexed(Mutex<Vec<(String, String)>>);

impl Search for Indexed {
    fn index<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        document: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        self.0
            .lock()
            .unwrap()
            .push((document.title.clone(), document.body.clone()));
        Box::pin(async { Ok(()) })
    }

    fn remove<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a GlobalId,
        _: i64,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(async { Ok(()) })
    }

    fn query<'a>(
        &'a self,
        _: &'a Principal,
        _: SearchQuery,
    ) -> BoxFuture<'a, Result<SearchPage, Problem>> {
        Box::pin(async { Ok(SearchPage::new(Vec::new(), None, Vec::new(), true)) })
    }
}

/// A text file in its owner's home folder.
async fn text_file(db: &Db, storage: &Storage) -> (HouseholdId, Uuid) {
    let home = household(db, "Home").await;
    let owner = member(db, home, "owner").await;
    let ctx = common::context_with(db, storage.handle());
    let (_, root) = common::home(&ctx, &owner).await;
    let body = Box::pin(futures_util::stream::iter([Ok(Bytes::from_static(
        b"the words of the plan",
    ))]));
    let (_, item) = stube_files::uploads::write(
        &ctx,
        &owner,
        root,
        "plan.txt",
        None,
        stube_files::tree::OnConflict::Fail,
        body,
    )
    .await
    .unwrap();
    let id: GlobalId = item.id.parse().unwrap();
    (home, id.uuid())
}

/// Runs the contributed `files.index` job for `node`, as the job loop does.
async fn index(ctx: ModuleCtx, household: HouseholdId, node: Uuid) -> JobOutcome {
    let files = stube_files::Files::default();
    files.worker_context_ready(ctx).unwrap();
    let all = contributions_of(files);
    let (_, kind) = all
        .get::<JobKind>()
        .find(|(_, kind)| kind.kind == "files.index")
        .unwrap();
    let job = JobCtx::new(
        JobId::new(),
        "files.index",
        Some(household),
        1,
        Arc::new(NeverCancelled),
    );
    let payload = format!(r#"{{"id":"stube:files:file:{node}","revision":1}}"#);
    kind.handler.run(job, payload).await
}

#[derive(Debug)]
struct NeverCancelled;

impl JobControl for NeverCancelled {
    fn cancelled(&self) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }

    fn complete_in<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn a_text_file_is_indexed_on_one_connection() {
    let test_db = migrated_on(1).await;
    let storage = Storage::unlimited(test_db.db());
    let (home, node) = text_file(test_db.db(), &storage).await;
    let found = Arc::new(Indexed::default());
    let (ctx, _, _) = context_recording(
        test_db.db(),
        storage.handle(),
        serde_json::Value::Null,
        found.clone(),
    );

    assert_eq!(index(ctx, home, node).await, JobOutcome::Done);
    let found = found.0.lock().unwrap();
    assert_eq!(
        *found,
        [("plan.txt".to_owned(), "the words of the plan".to_owned())]
    );
}

/// While the job reads the file, the node is renamed: the job must neither hold the rename
/// up nor write what it read, and asks for another run.
#[tokio::test]
async fn a_node_changed_while_its_file_is_read_is_left_to_the_next_run() {
    let test_db = migrated().await;
    let storage = Storage::unlimited(test_db.db());
    let (home, node) = text_file(test_db.db(), &storage).await;
    let found = Arc::new(Indexed::default());
    let (ctx, _, jobs) = context_recording(
        test_db.db(),
        storage.handle(),
        serde_json::Value::Null,
        found.clone(),
    );
    // Reading the content waits for this lock: the job stands still while it reads.
    let mut stall = begin(test_db.db(), home).await;
    sqlx::query("LOCK TABLE core.blobs IN ACCESS EXCLUSIVE MODE")
        .execute(stall.conn())
        .await
        .unwrap();
    let job = tokio::spawn(index(ctx, home, node));
    wait_for_a_blocked_query(&test_db).await;

    let mut tx = begin(test_db.db(), home).await;
    sqlx::query("SET LOCAL lock_timeout = '5s'")
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE m_files.nodes SET name = 'new.txt', name_key = 'new.txt', \
         version = core.next_version(version) WHERE id = $1",
    )
    .bind(node)
    .execute(tx.conn())
    .await
    .expect("a rename does not wait for the job that reads the file");
    tx.commit().await.unwrap();
    stall.rollback().await.unwrap();

    assert_eq!(job.await.unwrap(), JobOutcome::Done);
    assert_eq!(*found.0.lock().unwrap(), []);
    let next = jobs.of_kind("files.index");
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].dedup_key, Some(format!("node:{node}")));
}

async fn wait_for_a_blocked_query(db: &TestDb) {
    for _ in 0..500 {
        let mut tx = db.db().instance_tx().await.unwrap();
        let blocked: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        if blocked > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    unreachable!("the job never came to read the file");
}
