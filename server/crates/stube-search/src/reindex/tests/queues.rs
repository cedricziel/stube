//! The queues of the search jobs, with the claim loops of a server: what a rebuild leaves
//! to others, and what is left when a drain ends early.

use std::time::Duration;

use sqlx::{Connection as _, Executor as _};
use stube_jobs::config::{JobsConfig, QueueConfig};
use stube_jobs::runtime::{Role, Runtime};
use stube_jobs::subscriptions::Subscriptions;
use stube_sdk::jobs::{EnqueueRequest, JobCtx, Jobs as _};

use super::*;
use crate::index::SEARCH_INDEX_JOB;

/// The title of the one document of a rebuild that the test holds back.
const HELD: &str = "held";
/// The title of the other documents of a rebuild.
const REBUILT: &str = "rebuilt";
/// Documents enough for several turns of a drain.
const MANY: usize = 4000;

impl Fixture {
    /// The claim loops of a server. The queues of search have their places by default.
    /// The shared queue has two, which a rebuild and one of its drains would fill.
    fn serve(&self) -> Runtime {
        let queues = ["default", super::super::REBUILD_QUEUE, crate::index::QUEUE];
        let mut config = JobsConfig::default();
        config
            .queues
            .insert("default".to_owned(), QueueConfig::served(2));
        Runtime::start(
            self.db.db().clone(),
            &self.kinds,
            Arc::new(Subscriptions::new()),
            &SharedMetrics::default(),
            &config,
            &Role::Worker {
                queues: queues.map(str::to_owned).to_vec(),
                concurrency: None,
            },
        )
    }

    async fn admin_sql(&self, statement: &'static str) {
        let mut admin = sqlx::PgConnection::connect(self.db.admin_url())
            .await
            .unwrap();
        admin.execute(statement).await.unwrap();
    }

    /// Keeps the document [`HELD`] from being indexed while the returned connection is
    /// open: the drain that claims it waits, with its batch.
    async fn hold_one_document(&self) -> sqlx::PgConnection {
        self.admin_sql(
            "CREATE FUNCTION held() RETURNS trigger LANGUAGE plpgsql AS \
               $$ BEGIN PERFORM pg_advisory_xact_lock_shared(1); RETURN NEW; END $$; \
             CREATE TRIGGER held BEFORE INSERT OR UPDATE ON core.search_documents \
               FOR EACH ROW WHEN (NEW.title = 'held') EXECUTE FUNCTION held();",
        )
        .await;
        let mut hold = sqlx::PgConnection::connect(self.db.admin_url())
            .await
            .unwrap();
        hold.execute("SELECT pg_advisory_lock(1)").await.unwrap();
        hold
    }

    async fn tx_in(&self, household: HouseholdId) -> HouseholdTx {
        stube_db::ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(household, "test"))
            .await
            .unwrap()
    }

    /// Adds a document in `household`, as after a change by a person.
    async fn add_in(&self, household: HouseholdId, title: &str) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = self.tx_in(household).await;
        let document = note(id, 1, title);
        self.service.submit(&mut tx, document, false).await.unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// Queues `count` documents, as a rebuild does.
    async fn queue_many(&self, count: usize) {
        let mut tx = self.household_tx().await;
        self.queue_many_in(&mut tx, count).await;
        tx.commit().await.unwrap();
    }

    async fn queue_many_in(&self, tx: &mut HouseholdTx, count: usize) {
        for _ in 0..count {
            let document = note(Uuid::now_v7(), 1, REBUILT);
            self.service.submit(tx, document, true).await.unwrap();
        }
    }

    async fn is_indexed(&self, household: HouseholdId, id: Uuid) -> bool {
        let mut tx = self.tx_in(household).await;
        let indexed = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.search_documents WHERE object_id = $1)",
        )
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        indexed
    }

    async fn wait_until_indexed(&self, household: HouseholdId, id: Uuid) {
        wait("the document was never indexed", async || {
            self.is_indexed(household, id).await
        })
        .await;
    }

    async fn run_state(&self, id: Uuid) -> String {
        let mut tx = self.household_tx().await;
        let state = sqlx::query_scalar("SELECT state FROM core.search_reindex_runs WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        state
    }

    /// How many jobs of `kind` are in `state`.
    async fn count_jobs(&self, kind: &str, state: &str) -> i64 {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM core.jobs WHERE kind = $1 AND state::text = $2",
        )
        .bind(kind)
        .bind(state)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    }

    /// A rebuild that has read its source and cannot end: a drain waits with its first
    /// batch, another one has a place beside it, and many documents are still to index.
    async fn rebuild_that_goes_on(&self) -> (Uuid, Arc<PageGate>, sqlx::PgConnection) {
        let hold = self.hold_one_document().await;
        let gate = self.source.pause_first_page();
        let run = self.start().await;
        gate.entered.wait().await;
        // First in the queue, so the first batch has it.
        let mut tx = self.household_tx().await;
        let first = note(Uuid::now_v7(), 1, HELD);
        self.service.submit(&mut tx, first, true).await.unwrap();
        self.queue_many_in(&mut tx, MANY).await;
        tx.commit().await.unwrap();
        self.waits_for_a_lock("advisory").await;
        // A change starts the next drain, which takes what the first one left.
        let changed = self.add_in(self.household, "changed").await;
        self.wait_until_indexed(self.household, changed).await;
        (run, gate, hold)
    }

    /// Lets every drain wait in its first statement.
    async fn hold_drains(&self) -> HouseholdTx {
        let mut tx = self.household_tx().await;
        self.service.generation_exclusive(&mut tx).await.unwrap();
        tx
    }

    /// Waits until a drain waits for a lock of the kind `event`.
    async fn waits_for_a_lock(&self, event: &'static str) {
        wait("no drain waits", async || {
            let mut tx = self.db.db().instance_tx().await.unwrap();
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock' \
                   AND (wait_event = $1 OR $1 = 'any') \
                   AND query LIKE '%core.search_%'",
            )
            .bind(event)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            waiting > 0
        })
        .await;
    }

    async fn drain_waits(&self) {
        self.waits_for_a_lock("any").await;
    }

    async fn failed_drains(&self) -> i64 {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        let failed =
            sqlx::query_scalar("SELECT count(*) FROM core.jobs WHERE error_code IS NOT NULL")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        failed
    }
}

async fn wait(what: &str, done: impl AsyncFn() -> bool) {
    let waiting = async {
        while !done().await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), waiting)
        .await
        .expect(what);
}

#[tokio::test(flavor = "multi_thread")]
async fn new_documents_and_other_jobs_do_not_wait_for_a_rebuild() {
    let fixture = Fixture::new().await;
    let server = fixture.serve();
    let (run, gate, hold) = fixture.rebuild_that_goes_on().await;

    let added = fixture.add_in(fixture.household, "just added").await;
    let mut tx = fixture.household_tx().await;
    let other = EnqueueRequest::new(OTHER_JOB, "{}");
    fixture.service.jobs.enqueue(&mut tx, other).await.unwrap();
    tx.commit().await.unwrap();
    fixture.wait_until_indexed(fixture.household, added).await;
    wait("the other job never ran", async || {
        fixture.count_jobs(OTHER_JOB, "succeeded").await == 1
    })
    .await;

    assert_eq!(fixture.run_state(run).await, "running");
    assert!(fixture.pending().await > 0, "the rebuild was already over");
    gate.release.wait().await;
    hold.close().await.unwrap();
    drop(server);
}

#[tokio::test(flavor = "multi_thread")]
async fn another_household_does_not_wait_for_a_rebuild() {
    let fixture = Fixture::new().await;
    let other = Households::new(fixture.db.db().clone())
        .create("other")
        .await
        .unwrap()
        .id;
    let server = fixture.serve();
    let (run, gate, hold) = fixture.rebuild_that_goes_on().await;

    let added = fixture.add_in(other, "just added").await;
    fixture.wait_until_indexed(other, added).await;

    assert_eq!(fixture.run_state(run).await, "running");
    assert!(fixture.pending().await > 0, "the rebuild was already over");
    gate.release.wait().await;
    hold.close().await.unwrap();
    drop(server);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rebuild_ends_while_changes_keep_coming() {
    let fixture = Fixture::new().await;
    let documents = (0..1000).map(|_| note(Uuid::now_v7(), 1, REBUILT));
    fixture.source.replace(documents.collect());
    let server = fixture.serve();
    let run = fixture.start().await;

    let mut added = Vec::new();
    let ending = tokio::time::timeout(Duration::from_secs(60), async {
        while fixture.run_state(run).await != "completed" {
            added.push(fixture.add_in(fixture.household, "changed").await);
        }
    });
    ending.await.expect("the rebuild never ended");

    assert!(added.len() > 10, "only {} changes were made", added.len());
    for id in added {
        fixture.wait_until_indexed(fixture.household, id).await;
    }
    drop(server);
}

#[tokio::test]
async fn a_drain_leaves_the_rest_to_a_new_job_after_its_turn() {
    let fixture = Fixture::new().await;
    fixture.queue_many(1001).await;
    fixture.admin_sql("DELETE FROM core.jobs").await;
    let ctx = JobCtx::new(
        JobId::new(),
        SEARCH_INDEX_JOB,
        Some(fixture.household),
        1,
        Arc::new(Control),
    );

    assert_eq!(fixture.service.drain(ctx).await, JobOutcome::Done);

    assert_eq!(fixture.pending().await, 1);
    assert_eq!(fixture.count_jobs(SEARCH_INDEX_JOB, "scheduled").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_written_while_a_drain_fails_is_indexed() {
    let fixture = Fixture::new().await;
    let hold = fixture.hold_drains().await;
    let server = fixture.serve();
    let before = fixture.add_in(fixture.household, "before").await;
    fixture.drain_waits().await;
    let during = fixture.add_in(fixture.household, "during").await;

    fixture
        .admin_sql(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock' \
               AND query LIKE '%core.search_settings%'",
        )
        .await;
    wait("the drain did not fail", async || {
        fixture.failed_drains().await > 0
    })
    .await;
    hold.commit().await.unwrap();

    fixture.wait_until_indexed(fixture.household, before).await;
    fixture.wait_until_indexed(fixture.household, during).await;
    drop(server);
}

/// The first server is a drain that is dropped in the middle of its work, which is what a
/// killed process leaves behind: a running job without anyone who runs it.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_written_while_the_server_stops_is_indexed_after_the_start() {
    let fixture = Fixture::new().await;
    let before = fixture.add_in(fixture.household, "before").await;
    let mut tx = fixture.db.db().instance_tx().await.unwrap();
    stube_jobs::queue::promote_due(&mut tx).await.unwrap();
    let claimed = stube_jobs::queue::claim(&mut tx, crate::index::QUEUE, &fixture.kinds, 1);
    let claimed = claimed.await.unwrap().remove(0);
    tx.commit().await.unwrap();
    let hold = fixture.hold_drains().await;
    let service = Arc::clone(&fixture.service);
    let ctx = JobCtx::new(
        claimed.id,
        SEARCH_INDEX_JOB,
        Some(fixture.household),
        1,
        Arc::new(Control),
    );
    let stopped = tokio::spawn(async move { service.drain(ctx).await });
    fixture.drain_waits().await;
    let during = fixture.add_in(fixture.household, "during").await;
    stopped.abort();
    assert!(stopped.await.unwrap_err().is_cancelled());
    hold.commit().await.unwrap();
    fixture
        .admin_sql("UPDATE core.jobs SET lease_expires_at = now() - interval '1 hour'")
        .await;

    let server = fixture.serve();

    fixture.wait_until_indexed(fixture.household, before).await;
    fixture.wait_until_indexed(fixture.household, during).await;
    wait("the stopped job never ended", async || {
        fixture.count_jobs(SEARCH_INDEX_JOB, "running").await == 0
    })
    .await;
    drop(server);
}

/// Older servers wrote every search job for the queue `default`.
#[tokio::test(flavor = "multi_thread")]
async fn search_jobs_of_an_older_server_still_run() {
    let fixture = Fixture::new().await;
    let rebuilt = Uuid::now_v7();
    fixture.source.replace(vec![note(rebuilt, 1, REBUILT)]);
    let run = fixture.start().await;
    let added = fixture.add_in(fixture.household, "just added").await;
    fixture
        .admin_sql("UPDATE core.jobs SET queue = 'default', state = 'pending'")
        .await;

    let server = fixture.serve();

    fixture.wait_until_indexed(fixture.household, added).await;
    wait("the rebuild never ended", async || {
        fixture.run_state(run).await == "completed"
    })
    .await;
    assert!(fixture.is_indexed(fixture.household, rebuilt).await);
    drop(server);
}
