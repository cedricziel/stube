//! The recurring `core.search-refold` job: rewrites the documents indexed before words
//! of a name were found across separators (search-names-findable).
//!
//! Such a row has `fold = 1` (words of a name not found across separators) or `fold = 2`
//! (letters not folded, one language). A query matches it the way it was indexed until this
//! job has rebuilt its vector from the stored title and body with `core.search_tsv3`, so
//! search stays usable throughout. Nothing is read from a module and no blob is opened. A
//! household with rows of `fold = 1` also gets one reindex; one without them gets none.

use std::sync::Arc;
use std::time::Duration;

use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob};
use stube_sdk::problem::Problem;
use stube_sdk::{BoxFuture, Contributions, HouseholdTx, TxScope, TxSource};

use crate::index::{ApiHandle, SearchService, TRUNCATED_BODY, too_big};
use crate::reindex::SYSTEM_REQUESTER;

/// The recurring job kind that refolds old documents.
pub(crate) const SEARCH_REFOLD_JOB: &str = "core.search-refold";

/// The most rows one transaction rewrites.
const BATCH: i64 = 500;

#[derive(Debug)]
struct RefoldDocuments(ApiHandle);

impl JobHandler for RefoldDocuments {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Some(service) = handle.get() else {
                return JobOutcome::Retry {
                    after: Some(Duration::from_millis(500)),
                    code: code("not-ready"),
                };
            };
            service.refold(&ctx).await
        })
    }
}

/// Adds the refold job kind and its schedule. A household with nothing to rewrite pays
/// one indexed lookup every five minutes.
pub(crate) fn contribute(handle: &ApiHandle, contributions: &mut Contributions) {
    contributions.add(
        JobKind::new(SEARCH_REFOLD_JOB, Arc::new(RefoldDocuments(handle.clone())))
            .lease(Duration::from_secs(300)),
    );
    contributions.add(
        RecurringJob::new(SEARCH_REFOLD_JOB, SEARCH_REFOLD_JOB, "*/5 * * * *").per_household(),
    );
}

impl SearchService {
    /// Rewrites the household's `fold < 3` documents in batches until none is left.
    /// Rows a drain holds are skipped and picked up by the next batch; a second run
    /// beside this one takes other rows.
    pub(crate) async fn refold(&self, ctx: &JobCtx) -> JobOutcome {
        let Some(scope) = ctx.scope() else {
            return JobOutcome::Permanent {
                code: code("payload-invalid"),
            };
        };
        let mut cancelled = std::pin::pin!(ctx.cancelled());
        loop {
            let batch = tokio::select! {
                () = &mut cancelled => {
                    return JobOutcome::Retry { after: None, code: ErrorCode::CANCELLED };
                }
                batch = self.refold_step(ctx, &scope) => batch,
            };
            match batch {
                Ok(0) => return JobOutcome::Done,
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, "refolding search documents failed");
                    return JobOutcome::Retry {
                        after: None,
                        code: code("database-error"),
                    };
                }
            }
        }
    }

    /// One transaction: rewrites a batch and, when it rewrote old documents, makes sure
    /// the household is reindexed once; completes the job when nothing is left. Returns
    /// the rows rewritten. Starting the reindex in the transaction that rewrites rows
    /// means a run cut short cannot lose it.
    async fn refold_step(&self, ctx: &JobCtx, scope: &TxScope) -> Result<u64, String> {
        let mut tx = self
            .tx_source
            .begin(scope)
            .await
            .map_err(|problem| format!("{problem:?}"))?;
        let batch = refold_batch(&mut tx)
            .await
            .map_err(|error| error.to_string())?;
        let rewritten = batch.rewritten;
        if rewritten > 0 {
            if batch.first_version > 0 {
                self.reindex_once(&mut tx)
                    .await
                    .map_err(|problem| format!("{problem:?}"))?;
            }
        } else {
            ctx.complete_in(&mut tx)
                .await
                .map_err(|error| error.to_string())?;
        }
        tx.commit()
            .await
            .map_err(|problem| format!("{problem:?}"))?;
        Ok(rewritten)
    }

    /// Starts the one reindex a household gets after an upgrade, unless it had one. Only
    /// a household with documents indexed the old way gets it: a household that has
    /// none (new, or never indexed) has nothing to repair, and an automatic run there
    /// would only compete with the runs people start. A text file whose NUL characters
    /// kept it out of the index before they were dropped (search-storable-text) was
    /// never stored, so no rewrite of stored rows can bring it back; only paging the
    /// sources does. A household whose run failed is not retried; a manager can start
    /// another.
    async fn reindex_once(&self, tx: &mut HouseholdTx) -> Result<(), Problem> {
        let had_one: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.search_reindex_runs \
                            WHERE household_id = core.current_household() \
                              AND kind IS NULL AND requested_by = $1)",
        )
        .bind(SYSTEM_REQUESTER)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        if !had_one {
            self.start_system_reindex(tx).await?;
        }
        Ok(())
    }
}

/// What one batch did: the rows rewritten, and how many of them were of `fold = 1`.
struct Batch {
    rewritten: u64,
    first_version: u64,
}

/// Rewrites up to [`BATCH`] documents.
async fn refold_batch(tx: &mut HouseholdTx) -> Result<Batch, sqlx::Error> {
    let rows: Vec<(uuid::Uuid, i16)> = sqlx::query_as(
        "SELECT object_id, fold FROM core.search_documents \
         WHERE household_id = core.current_household() AND fold < 3 \
         ORDER BY object_id LIMIT $1 FOR UPDATE SKIP LOCKED",
    )
    .bind(BATCH)
    .fetch_all(tx.conn())
    .await?;
    if rows.is_empty() {
        return Ok(Batch {
            rewritten: 0,
            first_version: 0,
        });
    }
    let ids: Vec<uuid::Uuid> = rows.iter().map(|(id, _)| *id).collect();
    let first_version = rows.iter().filter(|(_, fold)| *fold < 2).count();
    sqlx::query("SAVEPOINT stube_search_refold")
        .execute(tx.conn())
        .await?;
    match rewrite(tx, &ids, None).await {
        Ok(()) => {
            sqlx::query("RELEASE SAVEPOINT stube_search_refold")
                .execute(tx.conn())
                .await?;
        }
        Err(error) if too_big(&error) => {
            sqlx::query("ROLLBACK TO SAVEPOINT stube_search_refold")
                .execute(tx.conn())
                .await?;
            for id in &ids {
                rewrite_alone(tx, *id).await?;
            }
        }
        Err(error) => return Err(error),
    }
    Ok(Batch {
        rewritten: u64::try_from(ids.len()).unwrap_or(u64::MAX),
        first_version: u64::try_from(first_version).unwrap_or(u64::MAX),
    })
}

/// One document whose folded text PostgreSQL refuses as a `tsvector`: the drain's
/// fallback, a truncated body, and failing that the title alone.
async fn rewrite_alone(tx: &mut HouseholdTx, id: uuid::Uuid) -> Result<(), sqlx::Error> {
    for limit in [None, Some(TRUNCATED_BODY), Some(0)] {
        sqlx::query("SAVEPOINT stube_search_refold_row")
            .execute(tx.conn())
            .await?;
        let limit = limit.map(|bytes| i32::try_from(bytes).unwrap_or(i32::MAX));
        match rewrite(tx, &[id], limit).await {
            Ok(()) => {
                sqlx::query("RELEASE SAVEPOINT stube_search_refold_row")
                    .execute(tx.conn())
                    .await?;
                return Ok(());
            }
            Err(error) if too_big(&error) => {
                sqlx::query("ROLLBACK TO SAVEPOINT stube_search_refold_row")
                    .execute(tx.conn())
                    .await?;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

async fn rewrite(
    tx: &mut HouseholdTx,
    ids: &[uuid::Uuid],
    body_chars: Option<i32>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE core.search_documents SET fold = 3, \
           tsv = core.search_tsv3(lang, title, CASE WHEN $2::int IS NULL THEN body \
                                              ELSE left(body, $2) END) \
         WHERE household_id = core.current_household() AND object_id = ANY($1)",
    )
    .bind(ids)
    .bind(body_chars)
    .execute(tx.conn())
    .await?;
    Ok(())
}

fn code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_jobs::KindRegistry;
    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::jobs::{JobControl, JobError, JobId};
    use stube_sdk::search::{DocumentPage, DocumentSource, EmbeddingSpace, SearchSource};
    use stube_sdk::{
        Capability, HouseholdId, HouseholdTx, Manifest, Module, ModuleError, ModulesConfig,
        Problem, Registry, SharedMetrics, TxScope,
    };

    use super::*;
    use crate::SearchConfig;
    use crate::index::SEARCH_INDEX_JOB;
    use crate::query::{Filters, lexical};

    struct NoDocuments;

    impl DocumentSource for NoDocuments {
        fn page<'a>(
            &'a self,
            _scope: &'a TxScope,
            _cursor: Option<String>,
        ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
            Box::pin(async { Ok(DocumentPage::new(Vec::new(), None)) })
        }
    }

    struct Notes;

    impl Module for Notes {
        fn manifest(&self) -> Manifest {
            Manifest::new("notes", "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Search])
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(
                SearchSource::new("notes/note", Arc::new(NoDocuments))
                    .space(EmbeddingSpace::new("clip", 4, 0.3)),
            );
            Ok(())
        }
    }

    #[derive(Debug)]
    struct Noop;

    impl JobHandler for Noop {
        fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
            Box::pin(async { JobOutcome::Done })
        }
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
        db: TestDb,
        service: Arc<SearchService>,
        household: HouseholdId,
        other: HouseholdId,
    }

    impl Fixture {
        async fn new() -> Self {
            let db = TestDb::with_max_connections(5).await.unwrap();
            migrate(
                db.db(),
                &[
                    stube_db::core_migrations(),
                    stube_jobs::migrations(),
                    crate::migrations(),
                ],
            )
            .await
            .unwrap();
            let households = Households::new(db.db().clone());
            let household = households.create("home").await.unwrap().id;
            let other = households.create("other").await.unwrap().id;
            let mut registry = Registry::default();
            registry.register(Box::new(Notes)).unwrap();
            registry.provide(Capability::Search);
            let order = registry.resolve(&ModulesConfig::default()).unwrap();
            let contributions = contributions::collect(&order, &Validators::new())
                .unwrap()
                .contributions;
            let mut kinds = KindRegistry::from_contributions(&contributions, |_| true);
            kinds.register(
                stube_sdk::CORE_ID,
                JobKind::new(SEARCH_INDEX_JOB, Arc::new(Noop)),
            );
            kinds.register(
                stube_sdk::CORE_ID,
                JobKind::new(crate::reindex::REINDEX_JOB, Arc::new(Noop)),
            );
            let service = Arc::new(SearchService::new(
                db.db().clone(),
                Arc::new(kinds),
                &contributions,
                &SharedMetrics::default(),
                &SearchConfig::default(),
                Arc::new(crate::testing::Grants::default()),
                Arc::new(crate::testing::EnabledModules::for_sources(&contributions)),
            ));
            Self {
                db,
                service,
                household,
                other,
            }
        }

        async fn begin(&self, household: HouseholdId) -> HouseholdTx {
            ModuleTxSource::core(self.db.db().clone())
                .begin(&TxScope::for_job(household, SEARCH_REFOLD_JOB))
                .await
                .unwrap()
        }

        /// `count` documents titled `<prefix>-<n>.txt` as the first version indexed
        /// them: raw text, `fold = 1`.
        async fn legacy(&self, household: HouseholdId, prefix: &str, count: i32) {
            let mut tx = self.begin(household).await;
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv) \
                 SELECT $1, gen_random_uuid(), 'notes/note', 1, $2 || '-' || n || '.txt', \
                        'body', 'simple', '{}', now(), now(), 1, \
                        to_tsvector('simple', $2 || '-' || n || '.txt') \
                 FROM generate_series(1, $3) AS n",
            )
            .bind(household)
            .bind(prefix)
            .bind(count)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn run(&self, household: HouseholdId) -> JobOutcome {
            let ctx = JobCtx::new(
                JobId::new(),
                SEARCH_REFOLD_JOB,
                Some(household),
                1,
                Arc::new(Control),
            );
            self.service.refold(&ctx).await
        }

        async fn unfolded(&self, household: HouseholdId) -> i64 {
            let mut tx = self.begin(household).await;
            let count =
                sqlx::query_scalar("SELECT count(*) FROM core.search_documents WHERE fold < 3")
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
            tx.commit().await.unwrap();
            count
        }

        async fn find(&self, household: HouseholdId, query: &str) -> usize {
            let mut tx = self.begin(household).await;
            let visible: Vec<uuid::Uuid> =
                sqlx::query_scalar("SELECT object_id FROM core.search_documents")
                    .fetch_all(tx.conn())
                    .await
                    .unwrap();
            let found = lexical(&mut tx, "simple", query, &Filters::default(), &visible, 100)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            found.len()
        }
    }

    #[tokio::test]
    async fn old_documents_are_rewritten_in_batches_and_their_words_are_found() {
        let fixture = Fixture::new().await;
        // More than two batches.
        fixture
            .legacy(fixture.household, "Mietvertrag", 1_100)
            .await;
        fixture.legacy(fixture.other, "Mietvertrag", 3).await;

        // Before: the full name finds a row, its word does not.
        assert_eq!(
            fixture.find(fixture.household, "Mietvertrag-7.txt").await,
            1
        );
        assert_eq!(fixture.find(fixture.household, "Mietvertrag").await, 0);

        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);

        assert_eq!(fixture.unfolded(fixture.household).await, 0);
        // A row of the first and of the last batch, by a word and a number of its name.
        assert_eq!(fixture.find(fixture.household, "Mietvertrag 7").await, 1);
        assert_eq!(fixture.find(fixture.household, "Mietvertrag 1100").await, 1);
        assert_eq!(
            fixture.find(fixture.household, "Mietvertrag-7.txt").await,
            1
        );
        // Another household's rows wait for its own run.
        assert_eq!(fixture.unfolded(fixture.other).await, 3);
    }

    /// What the job writes is what the indexer writes, so a row of either kind is current
    /// for the other.
    #[tokio::test]
    async fn rewritten_documents_carry_the_version_the_indexer_writes() {
        let fixture = Fixture::new().await;
        fixture.legacy(fixture.household, "doc", 2).await;

        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);

        let mut tx = fixture.begin(fixture.household).await;
        let versions: Vec<i16> =
            sqlx::query_scalar("SELECT DISTINCT fold FROM core.search_documents")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(versions, [crate::INDEX_FOLD]);
    }

    #[tokio::test]
    async fn a_run_with_nothing_to_rewrite_is_done() {
        let fixture = Fixture::new().await;

        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);
    }

    #[tokio::test]
    async fn a_body_too_big_for_a_vector_is_truncated_and_does_not_block_the_run() {
        let fixture = Fixture::new().await;
        fixture.legacy(fixture.household, "small", 2).await;
        let body = (0..100_000)
            .map(|index| format!("{index:05}abcdefghijklmno"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut tx = fixture.begin(fixture.household).await;
        sqlx::query(
            "INSERT INTO core.search_documents \
             (household_id, object_id, kind, revision, title, body, lang, facets, \
              created_at, updated_at, generation, tsv) \
             VALUES ($1, gen_random_uuid(), 'notes/note', 1, 'long.txt', $2, 'simple', '{}', \
                     now(), now(), 1, ''::tsvector)",
        )
        .bind(fixture.household)
        .bind(&body)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);

        assert_eq!(fixture.unfolded(fixture.household).await, 0);
        assert_eq!(fixture.find(fixture.household, "long").await, 1);
    }

    /// The household's reindex runs as `(requested by nobody, state)`.
    async fn runs(fixture: &Fixture, household: HouseholdId) -> Vec<(bool, String)> {
        let mut tx = fixture.begin(household).await;
        let runs = sqlx::query_as(
            "SELECT requested_by = $1, state FROM core.search_reindex_runs ORDER BY created_at",
        )
        .bind(SYSTEM_REQUESTER)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        runs
    }

    #[tokio::test]
    async fn every_household_is_reindexed_once_after_its_documents_are_rewritten() {
        let fixture = Fixture::new().await;
        fixture.legacy(fixture.household, "doc", 3).await;

        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);
        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);

        // One run for this household, none for the other, whatever the polls after it.
        assert_eq!(
            runs(&fixture, fixture.household).await,
            [(true, "queued".to_owned())]
        );
        assert_eq!(runs(&fixture, fixture.other).await, []);
    }

    /// `count` documents the current code indexed: `fold = 3`.
    async fn current(fixture: &Fixture, household: HouseholdId, count: i32) {
        fixture.legacy(household, "current", count).await;
        let mut tx = fixture.begin(household).await;
        sqlx::query("UPDATE core.search_documents SET fold = 3")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn a_new_household_gets_no_automatic_reindex() {
        let fixture = Fixture::new().await;

        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);

        assert_eq!(runs(&fixture, fixture.household).await, []);
    }

    #[tokio::test]
    async fn a_household_with_only_current_documents_gets_no_automatic_reindex() {
        let fixture = Fixture::new().await;
        current(&fixture, fixture.household, 3).await;

        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);

        assert_eq!(runs(&fixture, fixture.household).await, []);
    }

    #[tokio::test]
    async fn documents_of_fold_two_are_rewritten_without_a_reindex() {
        let fixture = Fixture::new().await;
        fixture.legacy(fixture.household, "doc", 3).await;
        let mut tx = fixture.begin(fixture.household).await;
        sqlx::query("UPDATE core.search_documents SET fold = 2")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);

        assert_eq!(fixture.unfolded(fixture.household).await, 0);
        assert_eq!(runs(&fixture, fixture.household).await, []);
    }

    #[tokio::test]
    async fn many_old_documents_start_one_reindex() {
        let fixture = Fixture::new().await;
        // Two batches, one run.
        fixture.legacy(fixture.household, "doc", 501).await;

        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);

        assert_eq!(fixture.unfolded(fixture.household).await, 0);
        assert_eq!(
            runs(&fixture, fixture.household).await,
            [(true, "queued".to_owned())]
        );
    }

    #[tokio::test]
    async fn a_run_someone_started_is_not_doubled_and_the_household_still_gets_its_own() {
        let fixture = Fixture::new().await;
        fixture.legacy(fixture.household, "first", 2).await;
        let mut tx = fixture.begin(fixture.household).await;
        sqlx::query(
            "INSERT INTO core.search_reindex_runs \
               (id, household_id, kind, generation, state, requested_by) \
             VALUES (gen_random_uuid(), $1, NULL, 2, 'running', gen_random_uuid())",
        )
        .bind(fixture.household)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);
        assert_eq!(
            runs(&fixture, fixture.household).await,
            [(false, "running".to_owned())]
        );

        let mut tx = fixture.begin(fixture.household).await;
        sqlx::query("UPDATE core.search_reindex_runs SET state = 'completed'")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        fixture.legacy(fixture.household, "second", 2).await;
        assert_eq!(fixture.run(fixture.household).await, JobOutcome::Done);
        assert_eq!(
            runs(&fixture, fixture.household).await,
            [(false, "completed".to_owned()), (true, "queued".to_owned())]
        );
    }
}
