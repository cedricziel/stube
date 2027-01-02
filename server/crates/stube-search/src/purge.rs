//! Deleting a module's search rows (search-and-activity D9): [`purge_module`], run inside
//! the module purge's transaction.

use std::sync::Arc;
use std::time::Duration;

use sqlx::AssertSqlSafe;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::{BoxFuture, Contributions, CoreProblem, HouseholdTx, Problem};

/// No longer enqueued. It and the `core.search-module-purged` subscriber stay as no-ops,
/// so that a job or a delivery position of an earlier build is neither an unknown kind nor
/// a stuck lane; remove both one release after [`purge_module`] shipped.
pub(crate) const SEARCH_MODULE_PURGE_JOB: &str = "core.search-module-purge";

/// The tables that carry a module's kind, for the module purge, in the order it deletes
/// them. Embeddings go with their documents.
///
/// The queue comes first: deleting a row a drain has claimed waits for that drain, and the
/// later statements then see what it indexed.
const MODULE_TABLES: [(&str, &str); 5] = [
    ("core.search_pending", "kind"),
    ("core.search_tombstones", "kind"),
    ("core.search_documents", "kind"),
    ("core.search_source_versions", "kind"),
    ("core.activities", "object_kind"),
];

/// Deletes the search documents, tombstones, queued rows and activities of `module` in
/// `tx`'s household. Call it in the transaction that purges the module's data, under the
/// module's lock, so nothing is left to delete once the module can be turned on again.
///
/// # Errors
///
/// `internal` when the database fails.
pub async fn purge_module(tx: &mut HouseholdTx, module: &str) -> Result<(), Problem> {
    for (table, column) in MODULE_TABLES {
        let sql =
            format!("DELETE FROM {table} WHERE household_id = $1 AND starts_with({column}, $2)");
        sqlx::query(AssertSqlSafe(sql))
            .bind(tx.household())
            .bind(format!("{module}/"))
            .execute(tx.conn())
            .await
            .map_err(|error| {
                tracing::warn!(%error, module, "purging a module's search rows failed");
                Problem::core(CoreProblem::Internal)
            })?;
    }
    Ok(())
}

/// Takes `dev.stube.core.module.purged` and does nothing; see [`SEARCH_MODULE_PURGE_JOB`].
#[derive(Debug)]
pub(crate) struct ModulePurged;

impl EventHandler for ModulePurged {
    fn handle<'a>(
        &'a self,
        _: &'a mut DeliveryTx,
        _: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async { Ok(()) })
    }
}

/// Succeeds without deleting: the module may be on again. See
/// [`SEARCH_MODULE_PURGE_JOB`].
#[derive(Debug)]
pub(crate) struct ModulePurge;

impl JobHandler for ModulePurge {
    fn run(&self, _: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async { JobOutcome::Done })
    }
}

/// Adds the left-over subscriber and its job kind.
pub(crate) fn contribute(contributions: &mut Contributions) {
    contributions.add(EventSubscriber::new(
        "core.search-module-purged",
        ["dev.stube.core.module.purged"],
        Arc::new(ModulePurged),
    ));
    contributions.add(
        JobKind::new(SEARCH_MODULE_PURGE_JOB, Arc::new(ModulePurge))
            .lease(Duration::from_secs(300)),
    );
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_sdk::jobs::{JobControl, JobError, JobId, JobOutcome};
    use stube_sdk::{GlobalId, HouseholdId, TxScope};
    use time::OffsetDateTime;
    use uuid::Uuid;

    use stube_sdk::TxSource as _;
    use stube_sdk::search::IndexDocument;

    use super::*;
    use crate::document::StoredDocument;
    use crate::index::{SEARCH_INDEX_JOB, apply_row, claim};

    fn at() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap()
    }

    #[derive(Debug)]
    struct Control;

    impl JobControl for Control {
        fn cancelled(&self) -> BoxFuture<'static, ()> {
            Box::pin(std::future::pending())
        }

        fn complete_in<'a>(
            &'a self,
            _tx: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    struct Fixture {
        /// Holds the throwaway database alive.
        _test_db: TestDb,
        db: stube_db::Db,
        tx_source: ModuleTxSource,
        household: HouseholdId,
    }

    impl Fixture {
        async fn new() -> Self {
            let test_db = TestDb::with_max_connections(5).await.unwrap();
            migrate(
                test_db.db(),
                &[
                    stube_db::core_migrations(),
                    stube_jobs::migrations(),
                    crate::migrations(),
                ],
            )
            .await
            .unwrap();
            let household = Households::new(test_db.db().clone())
                .create("home")
                .await
                .unwrap()
                .id;
            Self {
                tx_source: ModuleTxSource::core(test_db.db().clone()),
                db: test_db.db().clone(),
                _test_db: test_db,
                household,
            }
        }

        fn db(&self) -> &stube_db::Db {
            &self.db
        }

        async fn begin(&self) -> HouseholdTx {
            self.tx_source
                .begin(&TxScope::for_job(self.household, SEARCH_INDEX_JOB))
                .await
                .unwrap()
        }

        async fn purge_module(&self, module: &str) {
            let mut tx = self.begin().await;
            purge_module(&mut tx, module).await.unwrap();
            tx.commit().await.unwrap();
        }

        async fn counts(&self, table: &str) -> i64 {
            let mut tx = self.begin().await;
            let count = sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            count
        }

        /// `rows` tombstones, plus one row of `kind` in every module table.
        async fn insert_module_rows(&self, kind: &str, rows: i32) {
            let mut tx = self.begin().await;
            sqlx::query(
                "INSERT INTO core.search_tombstones (household_id, object_id, revision, kind) \
                 SELECT $1, gen_random_uuid(), 1, $3 FROM generate_series(1, $2)",
            )
            .bind(self.household)
            .bind(rows)
            .bind(kind)
            .execute(tx.conn())
            .await
            .unwrap();
            let object = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO core.search_documents (household_id, object_id, kind, revision, \
                 title, body, lang, created_at, updated_at, generation, tsv) \
                 VALUES ($1, $2, $3, 1, 't', 'b', 'simple', now(), now(), 1, ''::tsvector)",
            )
            .bind(self.household)
            .bind(object)
            .bind(kind)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.search_pending (household_id, object_id, kind, revision, op) \
                 VALUES ($1, $2, $3, 1, 'upsert')",
            )
            .bind(self.household)
            .bind(object)
            .bind(kind)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.activities (household_id, id, type, actor_kind, actor_id, \
                 object_kind, object_id, published) \
                 VALUES ($1, gen_random_uuid(), 'Create', 'core/account', gen_random_uuid(), \
                 $2, $3, now())",
            )
            .bind(self.household)
            .bind(kind)
            .bind(object)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
    }

    #[tokio::test]
    async fn module_purge_removes_only_that_module() {
        let fixture = Fixture::new().await;
        fixture.insert_module_rows("notes/note", 1).await;
        fixture.insert_module_rows("photos/photo", 1).await;

        fixture.purge_module("notes").await;
        assert_eq!(fixture.counts("core.search_documents").await, 1);
        assert_eq!(fixture.counts("core.search_tombstones").await, 1);
        assert_eq!(fixture.counts("core.search_pending").await, 1);
        assert_eq!(fixture.counts("core.activities").await, 1);
        let mut tx = fixture.begin().await;
        let kind: String = sqlx::query_scalar("SELECT kind FROM core.search_documents")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(kind, "photos/photo");
        tx.commit().await.unwrap();
    }

    /// What an earlier build queued may run after the module is on again.
    #[tokio::test]
    async fn a_left_over_module_purge_job_deletes_nothing() {
        let fixture = Fixture::new().await;
        fixture.insert_module_rows("notes/note", 1).await;
        let ctx = JobCtx::new(
            JobId::new(),
            SEARCH_MODULE_PURGE_JOB,
            Some(fixture.household),
            1,
            Arc::new(Control),
        );

        let outcome = ModulePurge
            .run(ctx, r#"{"module":"notes"}"#.to_owned())
            .await;

        assert_eq!(outcome, JobOutcome::Done);
        assert_eq!(fixture.counts("core.search_documents").await, 1);
    }

    /// The index worker commits a document it claimed before the purge looked.
    #[tokio::test]
    async fn a_purge_waits_for_a_drain_and_removes_what_it_indexed() {
        let fixture = Fixture::new().await;
        let now = at();
        let document = IndexDocument::new(
            GlobalId::from_parts("notes", "note", Uuid::now_v7()).unwrap(),
            1,
            "title",
            "body",
            now,
            now,
        );
        let mut drain = fixture.begin().await;
        sqlx::query(
            "INSERT INTO core.search_pending (household_id, object_id, kind, revision, op, doc) \
             VALUES ($1, $2, 'notes/note', 1, 'upsert', $3)",
        )
        .bind(fixture.household)
        .bind(document.id.uuid())
        .bind(serde_json::to_value(StoredDocument::from(&document)).unwrap())
        .execute(drain.conn())
        .await
        .unwrap();
        drain.commit().await.unwrap();
        let mut drain = fixture.begin().await;
        let rows = claim(&mut drain, fixture.household, &[]).await.unwrap();
        for row in &rows {
            apply_row(&mut drain, row, 1, "simple").await.unwrap();
        }

        let purge = fixture.purge_module("notes");
        let commit = async {
            let mut conn = fixture.db().pool().acquire().await.unwrap();
            tokio::time::timeout(Duration::from_secs(8), async {
                while !sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                      WHERE datname = current_database() AND wait_event_type = 'Lock')",
                )
                .fetch_one(&mut *conn)
                .await
                .unwrap()
                {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
            drain.commit().await.unwrap();
        };
        tokio::join!(purge, commit);

        assert_eq!(rows.len(), 1);
        assert_eq!(fixture.counts("core.search_documents").await, 0);
        assert_eq!(fixture.counts("core.search_pending").await, 0);
    }
}
