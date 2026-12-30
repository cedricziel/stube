//! The recurring `core.search-versions` job: rebuilds the documents of a type whose source
//! declared a higher document version (`SearchSource::version`), once per household and
//! without anyone starting a reindex (search-source-versions).
//!
//! A household records, per type, the version its documents were built to. After an
//! upgrade a source that declares more than the record gets one reindex of that type, and
//! the record moves up in the transaction that starts it: a restart, a failed run or the
//! next poll never starts it again, and a manager can still start a run by hand. Search
//! keeps answering from the old documents while the run rewrites them. A type an upgrade
//! added, whose objects exist but none is indexed, is rebuilt the same way.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob};
use stube_sdk::problem::Problem;
use stube_sdk::{BoxFuture, Contributions, HouseholdTx, TxSource};
use uuid::Uuid;

use crate::index::{ApiHandle, SearchService};
use crate::reindex::SYSTEM_REQUESTER;

/// How long after a run gave up the job starts the rebuild again; each failure in a row
/// doubles it, up to a day.
const FIRST_RETRY_WAIT: Duration = Duration::from_secs(3600);
const LAST_RETRY_WAIT: Duration = Duration::from_secs(24 * 3600);

/// How old a run without a job must be before it is failed: the run and its job are
/// written in one transaction, so this only covers clocks and slow commits.
const JOB_GRACE_MINUTES: i32 = 10;

/// The recurring job kind that starts the reindexes a version bump asks for.
pub(crate) const SEARCH_VERSIONS_JOB: &str = "core.search-versions";

#[derive(Debug)]
struct SourceVersions(ApiHandle);

impl JobHandler for SourceVersions {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Some(service) = handle.get() else {
                return JobOutcome::Retry {
                    after: Some(Duration::from_millis(500)),
                    code: code("not-ready"),
                };
            };
            service.apply_source_versions(&ctx).await
        })
    }
}

/// Adds the job kind and its schedule. A household whose sources are all at their
/// recorded version pays one indexed lookup every five minutes.
pub(crate) fn contribute(handle: &ApiHandle, contributions: &mut Contributions) {
    contributions.add(
        JobKind::new(
            SEARCH_VERSIONS_JOB,
            Arc::new(SourceVersions(handle.clone())),
        )
        .lease(Duration::from_secs(120)),
    );
    contributions.add(
        RecurringJob::new(SEARCH_VERSIONS_JOB, SEARCH_VERSIONS_JOB, "*/5 * * * *").per_household(),
    );
}

impl SearchService {
    /// One transaction: for every type of an enabled module whose declared version is
    /// above the household's record, starts one reindex of that type and records the new
    /// version; completes the job. A type the household has no documents of, whose
    /// source pages none either, is only recorded: whatever it indexes later is written by the
    /// current code. One whose source pages objects is rebuilt once.
    pub(crate) async fn apply_source_versions(&self, ctx: &JobCtx) -> JobOutcome {
        let Some(scope) = ctx.scope() else {
            return JobOutcome::Permanent {
                code: code("payload-invalid"),
            };
        };
        match self.source_versions_step(ctx, &scope).await {
            Ok(()) => JobOutcome::Done,
            Err(error) => {
                tracing::warn!(%error, "applying search source versions failed");
                JobOutcome::Retry {
                    after: None,
                    code: code("database-error"),
                }
            }
        }
    }

    async fn source_versions_step(
        &self,
        ctx: &JobCtx,
        scope: &stube_sdk::TxScope,
    ) -> Result<(), String> {
        let enabled = self
            .household_modules
            .enabled_set(scope.household())
            .await
            .map_err(|problem| format!("{problem:?}"))?;
        let mut tx = self
            .tx_source
            .begin(scope)
            .await
            .map_err(|problem| format!("{problem:?}"))?;
        self.fail_runs_without_a_job(&mut tx).await?;
        let recorded: BTreeMap<String, i32> =
            sqlx::query_as("SELECT kind, version FROM core.search_source_versions")
                .fetch_all(tx.conn())
                .await
                .map_err(|error| error.to_string())?
                .into_iter()
                .collect();
        for (kind, declared) in &self.source_versions {
            let module = kind
                .split_once('/')
                .map_or(kind.as_str(), |(module, _)| module);
            if !enabled.contains(module) {
                continue;
            }
            let declared = i32::try_from(*declared).unwrap_or(i32::MAX);
            let indexed = has_documents(&mut tx, kind).await?;
            // A type an upgrade added has objects and no document: the source pages them. A
            // source that fails leaves its type unrecorded for the next poll and holds back
            // no other type.
            let unindexed = if recorded.contains_key(kind) || indexed {
                false
            } else {
                match self.source_pages_a_document(scope, kind).await {
                    Ok(pages) => pages,
                    Err(error) => {
                        tracing::warn!(%error, "a search source failed; its version waits");
                        continue;
                    }
                }
            };
            let held = match recorded.get(kind) {
                Some(held) => *held,
                // Never recorded: a household with documents of the type predates the
                // record and holds the first version; one whose source pages nothing has
                // nothing to rebuild.
                None if indexed => 1,
                None if unindexed => 0,
                None => declared,
            };
            if held >= declared {
                if recorded.get(kind).is_none_or(|row| *row < declared) {
                    record(&mut tx, kind, declared).await?;
                }
                // The record only says the rebuild was started: one that gave up leaves
                // old documents, so it starts again, later each time.
                if self.rebuild_gave_up_and_is_due(&mut tx, kind).await? {
                    self.start_kind_reindex(&mut tx, kind)
                        .await
                        .map_err(|problem| format!("{problem:?}"))?;
                }
                continue;
            }
            if indexed || unindexed {
                if self.kind_run_active(&mut tx, kind).await? {
                    // Its run is not over; the next poll starts the rebuild.
                    continue;
                }
                self.start_kind_reindex(&mut tx, kind)
                    .await
                    .map_err(|problem| format!("{problem:?}"))?;
            }
            record(&mut tx, kind, declared).await?;
        }
        ctx.complete_in(&mut tx)
            .await
            .map_err(|error| error.to_string())?;
        tx.commit().await.map_err(|problem| format!("{problem:?}"))
    }

    /// Fails the runs that are queued or running while their job is gone: a job whose
    /// attempts were all used up by lost leases ends without telling its run, and a run
    /// stuck so blocks every later run of its type, even a manager's. One warning each.
    async fn fail_runs_without_a_job(&self, tx: &mut HouseholdTx) -> Result<(), String> {
        let failed: Vec<(Uuid, Option<String>)> = sqlx::query_as(
            "UPDATE core.search_reindex_runs r SET state = 'failed', finished_at = now(), \
                    error = 'reindex job ended' \
             WHERE r.household_id = core.current_household() \
               AND r.state IN ('queued', 'running') \
               AND r.created_at < now() - make_interval(mins => $1) \
               AND NOT EXISTS (SELECT 1 FROM core.jobs j \
                               WHERE j.household_id = r.household_id AND j.kind = ANY($2) \
                                 AND j.payload ->> 'run_id' = r.id::text \
                                 AND j.state IN ('scheduled', 'pending', 'running')) \
             RETURNING r.id, r.kind",
        )
        .bind(JOB_GRACE_MINUTES)
        .bind([crate::reindex::RUN_JOB, crate::reindex::REINDEX_JOB].as_slice())
        .fetch_all(tx.conn())
        .await
        .map_err(|error| error.to_string())?;
        for (run, kind) in failed {
            tracing::warn!(%run, kind = kind.as_deref().unwrap_or("*"), "search reindex ended without finishing");
        }
        Ok(())
    }

    /// Whether the latest run of `kind` was started by this job and failed, and the wait
    /// after it is over: an hour after the first failure, doubling with each failure in a
    /// row up to a day, so a source that always fails is tried once a day at most. A run a
    /// manager started is theirs to start again.
    async fn rebuild_gave_up_and_is_due(
        &self,
        tx: &mut HouseholdTx,
        kind: &str,
    ) -> Result<bool, String> {
        let latest: Vec<(bool, String, f64)> = sqlx::query_as(
            "SELECT requested_by = $2, state, \
                    extract(epoch FROM now() - coalesce(finished_at, created_at))::float8 \
             FROM core.search_reindex_runs \
             WHERE household_id = core.current_household() AND kind = $1 \
             ORDER BY created_at DESC, id DESC LIMIT 12",
        )
        .bind(kind)
        .bind(SYSTEM_REQUESTER)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| error.to_string())?;
        let failures = latest
            .iter()
            .take_while(|(by_job, state, _)| *by_job && state == "failed")
            .count();
        let Some((_, _, age)) = latest.first().filter(|_| failures > 0) else {
            return Ok(false);
        };
        let wait = (FIRST_RETRY_WAIT
            * 2_u32.saturating_pow(u32::try_from(failures - 1).unwrap_or(u32::MAX)))
        .min(LAST_RETRY_WAIT);
        Ok(*age >= wait.as_secs_f64())
    }

    /// Whether the source of `kind` pages at least one document for the household, which
    /// is what an upgrade that added the type leaves unindexed.
    async fn source_pages_a_document(
        &self,
        scope: &stube_sdk::TxScope,
        kind: &str,
    ) -> Result<bool, String> {
        let Some(source) = self.document_sources.get(kind) else {
            return Ok(false);
        };
        source
            .page(scope, None)
            .await
            .map(|page| !page.documents.is_empty())
            .map_err(|problem| format!("source {kind} failed: {problem:?}"))
    }

    async fn kind_run_active(&self, tx: &mut HouseholdTx, kind: &str) -> Result<bool, String> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.search_reindex_runs \
                            WHERE household_id = core.current_household() AND kind = $1 \
                              AND state IN ('queued', 'running'))",
        )
        .bind(kind)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| error.to_string())
    }

    /// Starts a run over one type, requested by nobody.
    async fn start_kind_reindex(&self, tx: &mut HouseholdTx, kind: &str) -> Result<(), Problem> {
        let generation = crate::reindex::next_generation(tx).await?;
        self.enqueue_reindex(tx, SYSTEM_REQUESTER, generation, Some(kind))
            .await
            .map(|_| ())
    }
}

async fn has_documents(tx: &mut HouseholdTx, kind: &str) -> Result<bool, String> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.search_documents \
                        WHERE household_id = core.current_household() AND kind = $1)",
    )
    .bind(kind)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| error.to_string())
}

async fn record(tx: &mut HouseholdTx, kind: &str, version: i32) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO core.search_source_versions (household_id, kind, version) \
         VALUES (core.current_household(), $1, $2) \
         ON CONFLICT (household_id, kind) DO UPDATE SET version = GREATEST(excluded.version, \
             core.search_source_versions.version)",
    )
    .bind(kind)
    .bind(version)
    .execute(tx.conn())
    .await
    .map(|_| ())
    .map_err(|error| error.to_string())
}

fn code(name: &'static str) -> ErrorCode {
    crate::index::error_code(name)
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
    use stube_sdk::search::{DocumentPage, DocumentSource, SearchSource};
    use stube_sdk::{
        Capability, HouseholdId, Manifest, Module, ModuleError, ModulesConfig, SharedMetrics,
        TxScope,
    };

    use uuid::Uuid;

    use super::*;
    use crate::SearchConfig;
    use crate::index::SEARCH_INDEX_JOB;
    use crate::refold::SEARCH_REFOLD_JOB;

    const RUN_JOB: &str = "core.search-run";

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

    /// The households whose `archive/item` objects exist, though none is indexed yet.
    static HAS_OBJECTS: std::sync::Mutex<Vec<HouseholdId>> = std::sync::Mutex::new(Vec::new());

    /// The households whose `broken/item` source fails when asked for its documents.
    static FAILS: std::sync::Mutex<Vec<HouseholdId>> = std::sync::Mutex::new(Vec::new());

    /// A module whose source fails for the households in [`FAILS`].
    struct Broken;

    impl Module for Broken {
        fn manifest(&self) -> Manifest {
            Manifest::new("broken", "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Search])
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(SearchSource::new("broken/item", Arc::new(Failing)));
            Ok(())
        }
    }

    struct Failing;

    impl DocumentSource for Failing {
        fn page<'a>(
            &'a self,
            scope: &'a TxScope,
            _cursor: Option<String>,
        ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
            let fails = FAILS.lock().unwrap().contains(&scope.household());
            Box::pin(async move {
                if fails {
                    Err(Problem::core(stube_sdk::CoreProblem::Internal))
                } else {
                    Ok(DocumentPage::new(Vec::new(), None))
                }
            })
        }
    }

    /// A module whose type was added by an upgrade.
    struct Archive;

    impl Module for Archive {
        fn manifest(&self) -> Manifest {
            Manifest::new("archive", "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Search])
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(SearchSource::new(
                "archive/item",
                Arc::new(OneDocument("archive/item")),
            ));
            Ok(())
        }
    }

    /// A source that pages one document of its type, as an upgraded module's source does for
    /// the objects its households created before the type was indexed.
    struct OneDocument(&'static str);

    impl DocumentSource for OneDocument {
        fn page<'a>(
            &'a self,
            scope: &'a TxScope,
            cursor: Option<String>,
        ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
            let kind = self.0;
            let present =
                cursor.is_none() && HAS_OBJECTS.lock().unwrap().contains(&scope.household());
            Box::pin(async move {
                let documents = if present {
                    let (module, type_name) = kind.split_once('/').unwrap();
                    let id =
                        stube_sdk::GlobalId::from_parts(module, type_name, uuid::Uuid::now_v7())
                            .unwrap();
                    let now = time::OffsetDateTime::now_utc();
                    vec![stube_sdk::search::IndexDocument::new(
                        id, 1, "t", "b", now, now,
                    )]
                } else {
                    Vec::new()
                };
                Ok(DocumentPage::new(documents, None))
            })
        }
    }

    /// A module `notes` with three types: `note` at version 2, `memo` at 3, `plain` at 1.
    struct Notes;

    impl Module for Notes {
        fn manifest(&self) -> Manifest {
            Manifest::new("notes", "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Search])
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            for (kind, version) in [("notes/note", 2), ("notes/memo", 3), ("notes/plain", 1)] {
                c.add(SearchSource::new(kind, Arc::new(NoDocuments)).version(version));
            }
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
            let mut registry = stube_sdk::Registry::default();
            registry.register(Box::new(Notes)).unwrap();
            registry.register(Box::new(Archive)).unwrap();
            registry.register(Box::new(Broken)).unwrap();
            registry.provide(Capability::Search);
            let order = registry.resolve(&ModulesConfig::default()).unwrap();
            let contributions = contributions::collect(&order, &Validators::new())
                .unwrap()
                .contributions;
            let mut kinds = KindRegistry::from_contributions(&contributions, |_| true);
            for job in [SEARCH_INDEX_JOB, crate::reindex::REINDEX_JOB, RUN_JOB] {
                kinds.register(stube_sdk::CORE_ID, JobKind::new(job, Arc::new(Noop)));
            }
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
                .begin(&TxScope::for_job(household, SEARCH_VERSIONS_JOB))
                .await
                .unwrap()
        }

        async fn exec(&self, household: HouseholdId, sql: &'static str, bind: &str) {
            let mut tx = self.begin(household).await;
            sqlx::query(sql)
                .bind(household)
                .bind(bind)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// A document of `kind`, indexed by whatever version.
        async fn document(&self, household: HouseholdId, kind: &str) {
            self.exec(
                household,
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv) \
                 VALUES ($1, gen_random_uuid(), $2, 1, 't', 'b', 'simple', '{}', now(), now(), \
                         1, ''::tsvector)",
                kind,
            )
            .await;
        }

        async fn record(&self, household: HouseholdId, kind: &str, version: i32) {
            let mut tx = self.begin(household).await;
            sqlx::query(
                "INSERT INTO core.search_source_versions (household_id, kind, version) \
                 VALUES ($1, $2, $3)",
            )
            .bind(household)
            .bind(kind)
            .bind(version)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn run(&self, household: HouseholdId) -> JobOutcome {
            let ctx = JobCtx::new(
                JobId::new(),
                SEARCH_VERSIONS_JOB,
                Some(household),
                1,
                Arc::new(Control),
            );
            self.service.apply_source_versions(&ctx).await
        }

        /// The household's runs as `(kind, requested by nobody, state)`, oldest first.
        async fn runs(&self, household: HouseholdId) -> Vec<(Option<String>, bool, String)> {
            let mut tx = self.begin(household).await;
            let runs = sqlx::query_as(
                "SELECT kind, requested_by = $1, state FROM core.search_reindex_runs \
                 WHERE kind IS NULL OR kind LIKE 'notes/%' ORDER BY created_at, kind",
            )
            .bind(SYSTEM_REQUESTER)
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            runs
        }

        async fn recorded(&self, household: HouseholdId) -> Vec<(String, i32)> {
            let mut tx = self.begin(household).await;
            let rows = sqlx::query_as(
                "SELECT kind, version FROM core.search_source_versions \
                 WHERE kind LIKE 'notes/%' ORDER BY kind",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            rows
        }

        async fn broken(&self, household: HouseholdId) -> Option<i32> {
            let mut tx = self.begin(household).await;
            let version = sqlx::query_scalar(
                "SELECT version FROM core.search_source_versions WHERE kind = 'broken/item'",
            )
            .fetch_optional(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            version
        }

        /// What was recorded and started for `archive/item`.
        async fn archive(&self, household: HouseholdId) -> (Option<i32>, Vec<String>) {
            let mut tx = self.begin(household).await;
            let version = sqlx::query_scalar(
                "SELECT version FROM core.search_source_versions WHERE kind = 'archive/item'",
            )
            .fetch_optional(tx.conn())
            .await
            .unwrap();
            let runs = sqlx::query_scalar(
                "SELECT state FROM core.search_reindex_runs WHERE kind = 'archive/item'",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            (version, runs)
        }
    }

    impl Fixture {
        /// Marks every run of `kind` failed, `hours` hours ago.
        async fn fail_runs(&self, household: HouseholdId, kind: &'static str, hours: i32) {
            let mut tx = self.begin(household).await;
            sqlx::query(
                "UPDATE core.search_reindex_runs SET state = 'failed', \
                 finished_at = now() - make_interval(hours => $3) \
                 WHERE household_id = $1 AND kind = $2",
            )
            .bind(household)
            .bind(kind)
            .bind(hours)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// A failed run of `kind` that ended `hours` hours ago, started by `by`.
        async fn failed_run(
            &self,
            household: HouseholdId,
            kind: &'static str,
            hours: i32,
            by: Uuid,
        ) {
            let mut tx = self.begin(household).await;
            sqlx::query(
                "INSERT INTO core.search_reindex_runs \
                   (id, household_id, kind, generation, state, requested_by, created_at, finished_at) \
                 VALUES ($1, $2, $3, 2, 'failed', $4, \
                         now() - make_interval(hours => $5 + 1), now() - make_interval(hours => $5))",
            )
            .bind(Uuid::now_v7())
            .bind(household)
            .bind(kind)
            .bind(by)
            .bind(hours)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// Ends the reindex job of every run, as ten lost leases would, and ages the runs.
        async fn orphan_runs(&self, household: HouseholdId, minutes: i32) {
            let mut tx = self.begin(household).await;
            sqlx::query(
                "UPDATE core.jobs SET state = 'dead' WHERE household_id = $1 AND kind = $2",
            )
            .bind(household)
            .bind(crate::reindex::REINDEX_JOB)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "UPDATE core.search_reindex_runs SET state = 'running', \
                 created_at = now() - make_interval(mins => $2) WHERE household_id = $1",
            )
            .bind(household)
            .bind(minutes)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
    }

    fn run_of(kind: &str, state: &str) -> (Option<String>, bool, String) {
        (Some(kind.to_owned()), true, state.to_owned())
    }

    #[tokio::test]
    async fn a_raised_version_starts_one_reindex_of_its_kind() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;
        f.document(f.household, "notes/plain").await;

        assert_eq!(f.run(f.household).await, JobOutcome::Done);

        // `plain` is at version 1, which every household that has documents holds.
        assert_eq!(f.runs(f.household).await, [run_of("notes/note", "queued")]);
        assert_eq!(
            f.recorded(f.household).await,
            [
                ("notes/memo".to_owned(), 3),
                ("notes/note".to_owned(), 2),
                ("notes/plain".to_owned(), 1)
            ]
        );
        assert_eq!(f.runs(f.other).await, []);
    }

    #[tokio::test]
    async fn the_run_is_not_repeated_after_a_poll_a_restart_or_a_fresh_failure() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;

        f.run(f.household).await;
        f.run(f.household).await;
        // A run that failed just now is not started again at once.
        f.exec(
            f.household,
            "UPDATE core.search_reindex_runs SET state = 'failed' WHERE household_id = $1 AND kind = $2",
            "notes/note",
        )
        .await;
        f.run(f.household).await;

        assert_eq!(f.runs(f.household).await, [run_of("notes/note", "failed")]);
    }

    #[tokio::test]
    async fn a_run_the_job_started_and_that_failed_starts_again_an_hour_later() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;
        f.run(f.household).await;
        f.fail_runs(f.household, "notes/note", 2).await;

        f.run(f.household).await;
        f.run(f.household).await;

        // One new run, however often the job polls.
        assert_eq!(
            f.runs(f.household).await,
            [
                run_of("notes/note", "failed"),
                run_of("notes/note", "queued")
            ]
        );
    }

    #[tokio::test]
    async fn the_wait_grows_with_each_failure() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;
        f.record(f.household, "notes/note", 2).await;
        // Two failures in a row: two hours.
        f.failed_run(f.household, "notes/note", 5, SYSTEM_REQUESTER)
            .await;
        f.failed_run(f.household, "notes/note", 1, SYSTEM_REQUESTER)
            .await;
        f.run(f.household).await;
        assert_eq!(
            f.runs(f.household).await.len(),
            2,
            "one hour after the second failure"
        );

        f.fail_runs(f.household, "notes/note", 3).await;
        f.run(f.household).await;
        assert_eq!(f.runs(f.household).await.len(), 3, "three hours after it");
    }

    #[tokio::test]
    async fn a_source_that_always_fails_is_tried_once_a_day_at_most() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;
        f.record(f.household, "notes/note", 2).await;
        for step in (0..8).rev() {
            f.failed_run(f.household, "notes/note", 23 + 3 * step, SYSTEM_REQUESTER)
                .await;
        }

        f.run(f.household).await;
        assert_eq!(
            f.runs(f.household).await.len(),
            8,
            "23 hours after the last of many"
        );

        f.fail_runs(f.household, "notes/note", 25).await;
        f.run(f.household).await;
        assert_eq!(f.runs(f.household).await.len(), 9, "25 hours after it");
    }

    /// A type an upgrade added has no document until its first run finishes.
    #[tokio::test]
    async fn a_failed_run_of_a_type_without_documents_starts_again_too() {
        let f = Fixture::new().await;
        f.record(f.household, "notes/note", 2).await;
        f.failed_run(f.household, "notes/note", 2, SYSTEM_REQUESTER)
            .await;

        f.run(f.household).await;

        assert_eq!(f.runs(f.household).await.len(), 2);
    }

    #[tokio::test]
    async fn a_run_a_manager_started_and_that_failed_is_left_to_the_manager() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;
        f.record(f.household, "notes/note", 2).await;
        f.failed_run(f.household, "notes/note", 30, Uuid::now_v7())
            .await;

        f.run(f.household).await;

        assert_eq!(f.runs(f.household).await.len(), 1);
    }

    #[tokio::test]
    async fn a_run_whose_job_ended_is_failed_so_it_neither_blocks_nor_stays_running() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;
        f.run(f.household).await;
        f.orphan_runs(f.household, 30).await;

        f.run(f.household).await;
        assert_eq!(f.runs(f.household).await, [run_of("notes/note", "failed")]);

        // It then waits like any failed run, and starts again after the hour.
        f.fail_runs(f.household, "notes/note", 2).await;
        f.run(f.household).await;
        assert_eq!(
            f.runs(f.household).await,
            [
                run_of("notes/note", "failed"),
                run_of("notes/note", "queued")
            ]
        );
    }

    /// Both kinds of job are looked up: the one of a person's run, and the older one that it
    /// had before.
    #[tokio::test]
    async fn a_persons_run_is_failed_only_when_its_job_ended() {
        for job in [RUN_JOB, crate::reindex::REINDEX_JOB] {
            let f = Fixture::new().await;
            f.document(f.household, "notes/note").await;
            f.record(f.household, "notes/note", 2).await;
            let (person, run) = (Uuid::now_v7(), Uuid::now_v7());
            let mut tx = f.begin(f.household).await;
            sqlx::query(
                "INSERT INTO core.search_reindex_runs \
                   (id, household_id, kind, generation, state, requested_by, created_at) \
                 VALUES ($1, $2, 'notes/note', 2, 'running', $3, now() - interval '30 minutes')",
            )
            .bind(run)
            .bind(f.household)
            .bind(person)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
                 VALUES ($1, $2, 'default', $3, 'core', jsonb_build_object('run_id', $4::text), \
                         'pending')",
            )
            .bind(Uuid::now_v7())
            .bind(f.household)
            .bind(job)
            .bind(run.to_string())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let run_in = |state: &str| (Some("notes/note".to_owned()), false, state.to_owned());

            f.run(f.household).await;
            assert_eq!(f.runs(f.household).await, [run_in("running")], "{job}");

            let mut tx = f.begin(f.household).await;
            sqlx::query("UPDATE core.jobs SET state = 'dead' WHERE kind = $1")
                .bind(job)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            f.run(f.household).await;
            assert_eq!(f.runs(f.household).await, [run_in("failed")], "{job}");
        }
    }

    #[tokio::test]
    async fn a_run_just_started_is_not_taken_for_one_whose_job_ended() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;
        f.run(f.household).await;
        f.orphan_runs(f.household, 0).await;

        f.run(f.household).await;

        assert_eq!(f.runs(f.household).await, [run_of("notes/note", "running")]);
    }

    #[tokio::test]
    async fn a_household_without_documents_gets_no_run_now_or_later() {
        let f = Fixture::new().await;

        f.run(f.household).await;
        // New documents are written by the current code.
        f.document(f.household, "notes/note").await;
        f.run(f.household).await;

        assert_eq!(f.runs(f.household).await, []);
        assert_eq!(f.recorded(f.household).await.len(), 3);
    }

    #[tokio::test]
    async fn a_type_added_by_an_upgrade_is_indexed_once_for_a_household_that_has_its_objects() {
        let f = Fixture::new().await;
        HAS_OBJECTS.lock().unwrap().push(f.household);

        f.run(f.household).await;
        f.run(f.household).await;
        f.run(f.other).await;

        // The household whose source pages objects gets one run and a record, with no document
        // in the index; the one whose source pages none is only recorded.
        assert_eq!(
            f.archive(f.household).await,
            (Some(1), vec!["queued".to_owned()])
        );
        assert_eq!(f.archive(f.other).await, (Some(1), Vec::new()));
    }

    #[tokio::test]
    async fn a_source_that_fails_does_not_hold_back_the_other_types() {
        let f = Fixture::new().await;
        FAILS.lock().unwrap().push(f.household);
        f.document(f.household, "notes/note").await;

        assert_eq!(f.run(f.household).await, JobOutcome::Done);

        // `notes/note` is rebuilt although `broken/item` sorts before it and failed; the
        // failing type stays unrecorded so the next poll asks its source again.
        assert_eq!(f.runs(f.household).await, [run_of("notes/note", "queued")]);
        assert_eq!(f.broken(f.household).await, None);
    }

    #[tokio::test]
    async fn several_raised_versions_give_one_run_per_kind() {
        let f = Fixture::new().await;
        for kind in ["notes/note", "notes/memo", "notes/plain"] {
            f.document(f.household, kind).await;
        }

        f.run(f.household).await;
        f.run(f.household).await;

        let mut kinds: Vec<_> = f
            .runs(f.household)
            .await
            .into_iter()
            .map(|(kind, _, _)| kind.unwrap())
            .collect();
        kinds.sort();
        assert_eq!(kinds, ["notes/memo", "notes/note"]);
    }

    #[tokio::test]
    async fn a_kind_at_its_recorded_version_is_left_alone() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;
        f.record(f.household, "notes/note", 2).await;

        f.run(f.household).await;

        assert_eq!(f.runs(f.household).await, []);
    }

    #[tokio::test]
    async fn a_lower_record_with_documents_starts_a_run() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/memo").await;
        f.record(f.household, "notes/memo", 2).await;

        f.run(f.household).await;

        assert_eq!(f.runs(f.household).await, [run_of("notes/memo", "queued")]);
        assert!(
            f.recorded(f.household)
                .await
                .contains(&("notes/memo".to_owned(), 3))
        );
    }

    #[tokio::test]
    async fn a_run_still_active_for_the_kind_delays_the_rebuild_instead_of_failing_the_poll() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;
        f.run(f.household).await;
        // The version is recorded, so a later bump can be told apart from this one.
        f.exec(
            f.household,
            "UPDATE core.search_source_versions SET version = 1 WHERE household_id = $1 AND kind = $2",
            "notes/note",
        )
        .await;

        // The first run is still queued.
        assert_eq!(f.run(f.household).await, JobOutcome::Done);

        assert_eq!(f.runs(f.household).await, [run_of("notes/note", "queued")]);
        f.exec(
            f.household,
            "UPDATE core.search_reindex_runs SET state = 'completed' WHERE household_id = $1 AND kind = $2",
            "notes/note",
        )
        .await;
        f.run(f.household).await;
        assert_eq!(
            f.runs(f.household).await,
            [
                run_of("notes/note", "completed"),
                run_of("notes/note", "queued")
            ]
        );
    }

    /// The refold job starts one whole-household run, and the runs a version bump started
    /// do not count as that one.
    #[tokio::test]
    async fn a_run_for_a_kind_does_not_use_up_the_refold_runs_reindex() {
        let f = Fixture::new().await;
        f.document(f.household, "notes/note").await;
        f.run(f.household).await;
        let ctx = JobCtx::new(
            JobId::new(),
            SEARCH_REFOLD_JOB,
            Some(f.household),
            1,
            Arc::new(Control),
        );

        // A document of fold 1 makes the refold job start its run.
        f.exec(
            f.household,
            "UPDATE core.search_documents SET fold = 1 WHERE household_id = $1 AND kind = $2",
            "notes/note",
        )
        .await;
        assert_eq!(f.service.refold(&ctx).await, JobOutcome::Done);

        let runs = f.runs(f.household).await;
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert!(runs.iter().any(|(kind, _, _)| kind.is_none()), "{runs:?}");
    }
}
