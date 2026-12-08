//! Index submission (search-and-activity D3.1): `Search::index` and `Search::remove`
//! validate the document, take the household's shared advisory lock and merge the row
//! into `core.search_pending`, enqueueing the `core.search-index` job in the caller's
//! transaction.

use std::collections::BTreeMap;

use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::contributions::AllContributions;
use stube_sdk::jobs::{EnqueueRequest, Jobs};
use stube_sdk::search::{
    EmbeddingSpace, IndexDocument, Search, SearchError, SearchPage, SearchQuery, SearchSource,
};
use stube_sdk::{BoxFuture, CORE_ID, CoreProblem, GlobalId, Principal, Problem};
use uuid::Uuid;

use crate::document::StoredDocument;

/// The job kind that drains the queue.
pub const SEARCH_INDEX_JOB: &str = "core.search-index";

/// The `Search` service of the core: it queues submissions in the caller's transaction.
pub struct SearchService {
    jobs: ModuleJobs,
    /// The embedding spaces each `<module>/<type>` declares, by type.
    sources: BTreeMap<String, Vec<EmbeddingSpace>>,
}

impl std::fmt::Debug for SearchService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchService")
            .field("sources", &self.sources.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl SearchService {
    /// The service over the search sources in `contributions`, queueing jobs through
    /// `registry`.
    #[must_use]
    pub fn new(registry: &KindRegistry, contributions: &AllContributions) -> Self {
        let sources = contributions
            .get::<SearchSource>()
            .map(|(_, source)| (source.type_name.clone(), source.spaces.clone()))
            .collect();
        Self {
            jobs: ModuleJobs::new(CORE_ID, std::sync::Arc::new(registry.clone())),
            sources,
        }
    }

    /// Queues `doc` for the drain, replacing a queued row as D3's merge rule says;
    /// `refresh` marks a reindex submission, which also replaces an equal revision.
    ///
    /// # Errors
    ///
    /// [`SearchError::InvalidDocument`] when no source declares the document's type or
    /// the document breaks the contract, and [`SearchError::Storage`] when the queue
    /// cannot be written.
    pub async fn submit(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        doc: IndexDocument,
        refresh: bool,
    ) -> Result<(), SearchError> {
        let kind = format!("{}/{}", doc.id.module(), doc.id.type_name());
        let Some(spaces) = self.sources.get(&kind) else {
            return Err(SearchError::InvalidDocument(format!(
                "no search source declares `{kind}`"
            )));
        };
        doc.validate(doc.id.module(), spaces)?;
        let stored = StoredDocument::from(&doc);
        let json = serde_json::to_value(&stored)
            .map_err(|error| SearchError::Storage(error.to_string()))?;
        self.queue(
            tx,
            Submission {
                kind: &kind,
                object: doc.id.uuid(),
                revision: doc.revision,
                op: "upsert",
                refresh,
                doc: Some(json),
            },
        )
        .await
    }

    /// Queues the removal of `id` at `revision`.
    ///
    /// # Errors
    ///
    /// [`SearchError::InvalidDocument`] for a negative revision,
    /// [`SearchError::Storage`] when the queue cannot be written.
    pub async fn submit_remove(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        id: &GlobalId,
        revision: i64,
    ) -> Result<(), SearchError> {
        if revision < 0 {
            return Err(SearchError::InvalidDocument(
                "the revision must not be negative".to_owned(),
            ));
        }
        let kind = format!("{}/{}", id.module(), id.type_name());
        self.queue(
            tx,
            Submission {
                kind: &kind,
                object: id.uuid(),
                revision,
                op: "delete",
                refresh: false,
                doc: None,
            },
        )
        .await
    }

    /// The merge of D3.1: a delete wins at equal or higher revision, a queued delete
    /// only yields to a higher upsert, a refresh replaces an equal upsert, and any other
    /// upsert must be higher.
    async fn queue(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        submission: Submission<'_>,
    ) -> Result<(), SearchError> {
        let Submission {
            kind,
            object,
            revision,
            op,
            refresh,
            doc,
        } = submission;
        let household = tx.household();
        sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 0))")
            .bind(format!("core.search-index:{household}"))
            .execute(tx.conn())
            .await
            .map_err(storage)?;
        sqlx::query(
            "INSERT INTO core.search_pending AS p \
               (household_id, object_id, kind, revision, op, refresh, doc) \
             VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb) \
             ON CONFLICT (household_id, object_id) DO UPDATE SET \
               kind = excluded.kind, revision = excluded.revision, op = excluded.op, \
               refresh = excluded.refresh, doc = excluded.doc, queued_at = now() \
             WHERE CASE \
               WHEN excluded.op = 'delete' THEN excluded.revision >= p.revision \
               WHEN p.op = 'delete'          THEN excluded.revision >  p.revision \
               WHEN excluded.refresh         THEN excluded.revision >= p.revision \
               ELSE                               excluded.revision >  p.revision \
             END",
        )
        .bind(household)
        .bind(object)
        .bind(kind)
        .bind(revision)
        .bind(op)
        .bind(refresh)
        .bind(doc)
        .execute(tx.conn())
        .await
        .map_err(storage)?;
        // The drain skips rows of modules the household disabled, so they stay queued.
        self.jobs
            .enqueue(
                tx,
                EnqueueRequest::new(SEARCH_INDEX_JOB, "{}").dedup_key("drain"),
            )
            .await
            .map(|_| ())
            .map_err(|error| SearchError::Storage(error.to_string()))
    }
}

/// One row to merge into `core.search_pending`.
struct Submission<'a> {
    kind: &'a str,
    object: Uuid,
    revision: i64,
    op: &'static str,
    refresh: bool,
    doc: Option<serde_json::Value>,
}

impl Search for SearchService {
    fn index<'a>(
        &'a self,
        tx: &'a mut stube_sdk::HouseholdTx,
        doc: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(self.submit(tx, doc, false))
    }

    fn remove<'a>(
        &'a self,
        tx: &'a mut stube_sdk::HouseholdTx,
        id: &'a GlobalId,
        revision: i64,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(self.submit_remove(tx, id, revision))
    }

    fn query<'a>(
        &'a self,
        _p: &'a Principal,
        _q: SearchQuery,
    ) -> BoxFuture<'a, Result<SearchPage, Problem>> {
        // Group 6 of this change implements lexical queries; no route reaches this yet.
        Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(storage)`, which passes the error by value"
)]
fn storage(error: sqlx::Error) -> SearchError {
    SearchError::Storage(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::jobs::{JobHandler, JobKind, JobOutcome};
    use stube_sdk::search::{DocumentPage, DocumentSource, SearchSource};
    use stube_sdk::{
        BoxFuture, Capability, Contributions, HouseholdTx, Manifest, Module, ModuleError,
        ModulesConfig, Registry, TxScope, TxSource,
    };
    use time::OffsetDateTime;

    use super::*;

    const MODULE: &str = "notes";

    /// A source whose documents no test reindexes.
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

    /// A module that declares the `notes/note` search source.
    struct Notes;

    impl Module for Notes {
        fn manifest(&self) -> Manifest {
            Manifest::new(MODULE, "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Search])
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(
                SearchSource::new("notes/note", Arc::new(NoDocuments)).space(EmbeddingSpace::new(
                    "clip-vit-b32",
                    4,
                    0.3,
                )),
            );
            Ok(())
        }
    }

    /// The handler the submission tests never run.
    #[derive(Debug)]
    struct Noop;

    impl JobHandler for Noop {
        fn run(
            &self,
            _ctx: stube_sdk::jobs::JobCtx,
            _payload: String,
        ) -> BoxFuture<'static, JobOutcome> {
            Box::pin(async { JobOutcome::Done })
        }
    }

    /// The contributions of the fake `notes` module.
    fn contributions() -> AllContributions {
        let mut registry = Registry::default();
        registry.register(Box::new(Notes)).unwrap();
        registry.provide(Capability::Search);
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        contributions::collect(&order, &Validators::new())
            .unwrap()
            .contributions
    }

    fn at() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap()
    }

    fn note(object: Uuid, revision: i64, title: &str) -> IndexDocument {
        let id = GlobalId::from_parts(MODULE, "note", object).unwrap();
        IndexDocument::new(id, revision, title, "body", at(), at())
    }

    struct Fixture {
        /// Holds the throwaway database alive.
        _test_db: TestDb,
        service: Arc<SearchService>,
        tx_source: ModuleTxSource,
        household: stube_sdk::HouseholdId,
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
            let contributions = contributions();
            let mut registry = KindRegistry::from_contributions(&contributions, |_| true);
            registry.register(
                CORE_ID,
                JobKind::new(SEARCH_INDEX_JOB, Arc::new(Noop))
                    .lease(std::time::Duration::from_secs(30)),
            );
            let service = Arc::new(SearchService::new(&registry, &contributions));
            Self {
                tx_source: ModuleTxSource::core(test_db.db().clone()),
                _test_db: test_db,
                service,
                household,
            }
        }

        async fn begin(&self) -> HouseholdTx {
            self.tx_source
                .begin(&TxScope::for_job(self.household, SEARCH_INDEX_JOB))
                .await
                .unwrap()
        }

        /// Submits `note` in its own transaction and commits.
        async fn submit(
            &self,
            object: Uuid,
            revision: i64,
            title: &str,
            refresh: bool,
        ) -> Result<(), SearchError> {
            let mut tx = self.begin().await;
            let result = self
                .service
                .submit(&mut tx, note(object, revision, title), refresh)
                .await;
            tx.commit().await.unwrap();
            result
        }

        async fn remove(&self, object: Uuid, revision: i64) -> Result<(), SearchError> {
            let id = GlobalId::from_parts(MODULE, "note", object).unwrap();
            let mut tx = self.begin().await;
            let result = self.service.submit_remove(&mut tx, &id, revision).await;
            tx.commit().await.unwrap();
            result
        }

        /// The queued rows as `(revision, op, refresh)`.
        async fn pending(&self) -> Vec<(i64, String, bool)> {
            let mut tx = self.begin().await;
            let rows = sqlx::query_as(
                "SELECT revision, op, refresh FROM core.search_pending ORDER BY object_id",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            rows
        }

        async fn jobs(&self) -> i64 {
            let mut tx = self.begin().await;
            let count = sqlx::query_scalar("SELECT count(*) FROM core.jobs")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            count
        }
    }

    #[tokio::test]
    async fn rolled_back_transaction_queues_nothing() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        let mut tx = fixture.begin().await;
        fixture
            .service
            .submit(&mut tx, note(object, 1, "rolled back"), false)
            .await
            .unwrap();
        tx.rollback().await.unwrap();

        assert_eq!(fixture.pending().await, []);
        assert_eq!(fixture.jobs().await, 0);
    }

    #[tokio::test]
    async fn coalesces_to_highest_revision() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        for (revision, title) in [(1, "one"), (2, "two"), (3, "three")] {
            fixture
                .submit(object, revision, title, false)
                .await
                .unwrap();
        }

        assert_eq!(fixture.pending().await, [(3, "upsert".into(), false)]);
        let doc: Option<String> = {
            let mut tx = fixture.begin().await;
            let doc = sqlx::query_scalar("SELECT doc->>'title' FROM core.search_pending")
                .fetch_optional(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            doc
        };
        assert_eq!(doc.as_deref(), Some("three"));
    }

    #[tokio::test]
    async fn burst_enqueues_one_job() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 1, "one", false).await.unwrap();
        fixture.submit(object, 2, "two", false).await.unwrap();

        assert_eq!(fixture.jobs().await, 1);
    }

    #[tokio::test]
    async fn queued_delete_wins_over_equal_or_lower_upsert() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 5, "five", false).await.unwrap();
        fixture.remove(object, 5).await.unwrap();
        assert_eq!(fixture.pending().await, [(5, "delete".into(), false)]);

        fixture
            .submit(object, 5, "five again", false)
            .await
            .unwrap();
        fixture.submit(object, 4, "four", false).await.unwrap();
        assert_eq!(fixture.pending().await, [(5, "delete".into(), false)]);

        fixture.submit(object, 6, "six", false).await.unwrap();
        assert_eq!(fixture.pending().await, [(6, "upsert".into(), false)]);
    }

    #[tokio::test]
    async fn refresh_does_not_replace_newer_queued_upsert() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 5, "five", false).await.unwrap();
        fixture.submit(object, 4, "four", true).await.unwrap();
        assert_eq!(fixture.pending().await, [(5, "upsert".into(), false)]);

        fixture.submit(object, 5, "five again", true).await.unwrap();
        assert_eq!(fixture.pending().await, [(5, "upsert".into(), true)]);
    }

    #[tokio::test]
    async fn remove_replaces_queued_upsert_at_equal_revision() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 7, "seven", false).await.unwrap();
        fixture.remove(object, 7).await.unwrap();

        assert_eq!(fixture.pending().await, [(7, "delete".into(), false)]);
    }

    #[tokio::test]
    async fn submits_only_declared_types() {
        let fixture = Fixture::new().await;
        let id = GlobalId::from_parts(MODULE, "folder", Uuid::now_v7()).unwrap();
        let mut tx = fixture.begin().await;

        let error = fixture
            .service
            .submit(
                &mut tx,
                IndexDocument::new(id, 1, "t", "b", at(), at()),
                false,
            )
            .await
            .unwrap_err();

        assert!(matches!(error, SearchError::InvalidDocument(_)), "{error}");
        tx.commit().await.unwrap();
        assert_eq!(fixture.pending().await, []);
    }
}
