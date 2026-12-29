//! Deletion and tombstone expiry (search-and-activity D3.4): the `*.deleted` subscriber
//! and the recurring `core.search-purge` job.

use std::sync::Arc;
use std::time::Duration;

use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob};
use stube_sdk::{BoxFuture, Contributions};

use crate::index::{ApiHandle, SEARCH_PURGE_JOB};

/// Handles `dev.stube.*.*.deleted`: queues the object's removal at the highest revision,
/// so a late submission cannot bring it back. Types no search source declares are
/// ignored.
#[derive(Debug)]
pub(crate) struct DeletedObject(ApiHandle);

impl EventHandler for DeletedObject {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        ev: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(service) = self.0.get() else {
                return Err(code("not-ready"));
            };
            let Some(household) = tx.household_tx() else {
                return Err(code("wrong-scope"));
            };
            match service.remove_from_event(household, &ev.subject).await {
                Ok(()) => Ok(()),
                Err(error) => {
                    tracing::warn!(
                        object = %ev.subject,
                        %error,
                        "queueing a search removal failed"
                    );
                    Err(code("search-storage"))
                }
            }
        })
    }
}

/// Deletes the household's tombstones older than `[search] tombstone_days`.
#[derive(Debug)]
pub(crate) struct PurgeTombstones(ApiHandle);

impl JobHandler for PurgeTombstones {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Some(service) = handle.get() else {
                return JobOutcome::Retry {
                    after: Some(Duration::from_millis(500)),
                    code: code("not-ready"),
                };
            };
            service.purge_tombstones(&ctx).await
        })
    }
}

/// Adds the delete subscriber, the purge job kind and its daily schedule.
pub(crate) fn contribute(handle: &ApiHandle, contributions: &mut Contributions) {
    contributions.add(EventSubscriber::new(
        "core.search-object-deleted",
        ["dev.stube.*.*.deleted"],
        Arc::new(DeletedObject(handle.clone())),
    ));
    contributions.add(
        JobKind::new(SEARCH_PURGE_JOB, Arc::new(PurgeTombstones(handle.clone())))
            .lease(Duration::from_secs(120)),
    );
    contributions
        .add(RecurringJob::new(SEARCH_PURGE_JOB, SEARCH_PURGE_JOB, "0 3 * * *").per_household());
}

fn code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_jobs::KindRegistry;
    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::events::EventId;
    use stube_sdk::jobs::{JobControl, JobError, JobId, JobOutcome};
    use stube_sdk::search::{DocumentPage, DocumentSource, EmbeddingSpace, SearchSource};
    use stube_sdk::{
        BoxFuture, Capability, Contributions, GlobalId, HouseholdId, HouseholdTx, Manifest, Module,
        ModuleError as SdkModuleError, ModulesConfig, Problem, Registry, SharedMetrics, TxScope,
        TxSource,
    };
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::*;
    use stube_sdk::SearchError;

    use crate::SearchConfig;
    use crate::index::{SEARCH_INDEX_JOB, SearchService};

    const MODULE: &str = "notes";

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
            Manifest::new(MODULE, "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Search])
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), SdkModuleError> {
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

    /// The handler the tests never run through the runner.
    #[derive(Debug)]
    struct Noop;

    impl JobHandler for Noop {
        fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
            Box::pin(async { JobOutcome::Done })
        }
    }

    fn contributions() -> stube_sdk::AllContributions {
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

    fn note(object: Uuid, revision: i64, title: &str) -> stube_sdk::IndexDocument {
        let id = GlobalId::from_parts(MODULE, "note", object).unwrap();
        stube_sdk::IndexDocument::new(id, revision, title, "body", at(), at())
    }

    /// A job control that never cancels and completes without the job row.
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
        _test_db: TestDb,
        service: Arc<SearchService>,
        deleted: DeletedObject,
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
            let contributions = contributions();
            let mut registry = KindRegistry::from_contributions(&contributions, |_| true);
            registry.register(
                stube_sdk::CORE_ID,
                JobKind::new(SEARCH_INDEX_JOB, Arc::new(Noop)).lease(Duration::from_secs(30)),
            );
            registry.register(
                stube_sdk::CORE_ID,
                JobKind::new(
                    SEARCH_PURGE_JOB,
                    Arc::new(PurgeTombstones(ApiHandle::default())),
                )
                .lease(Duration::from_secs(30)),
            );
            let registry = Arc::new(registry);
            let service = Arc::new(SearchService::new(
                test_db.db().clone(),
                registry,
                &contributions,
                &SharedMetrics::default(),
                &SearchConfig::default(),
                Arc::new(crate::testing::Grants::default()),
                Arc::new(crate::testing::EnabledModules::for_sources(&contributions)),
            ));
            let handle = ApiHandle::default();
            handle.set(Arc::clone(&service));
            Self {
                tx_source: ModuleTxSource::core(test_db.db().clone()),
                deleted: DeletedObject(handle),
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

        async fn submit(
            &self,
            object: Uuid,
            revision: i64,
            title: &str,
        ) -> Result<(), SearchError> {
            let mut tx = self.begin().await;
            let result = self
                .service
                .submit(&mut tx, note(object, revision, title), false)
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

        /// Delivers `dev.stube.notes.note.deleted` for `object` through the subscriber.
        async fn deliver_delete(&self, object: Uuid) -> Result<(), ErrorCode> {
            self.deliver_delete_of(MODULE, "note", object).await
        }

        async fn deliver_delete_of(
            &self,
            module: &str,
            type_name: &str,
            object: Uuid,
        ) -> Result<(), ErrorCode> {
            let id = GlobalId::from_parts(module, type_name, object).unwrap();
            let event = EventEnvelope::new(
                EventId::new(),
                self.household,
                module,
                format!("dev.stube.{module}.{type_name}.deleted"),
                id,
                serde_json::json!({}),
                at(),
            );
            let tx = self.begin().await;
            let scope = TxScope::for_job(self.household, SEARCH_INDEX_JOB);
            let mut delivery = DeliveryTx::household(tx, scope);
            let result = self.deleted.handle(&mut delivery, &event).await;
            delivery.into_household().unwrap().commit().await.unwrap();
            result
        }

        async fn drain(&self) -> JobOutcome {
            let ctx = JobCtx::new(
                JobId::new(),
                SEARCH_INDEX_JOB,
                Some(self.household),
                1,
                Arc::new(Control),
            );
            self.service.drain(ctx).await
        }

        async fn purge(&self) -> JobOutcome {
            let ctx = JobCtx::new(
                JobId::new(),
                SEARCH_PURGE_JOB,
                Some(self.household),
                1,
                Arc::new(Control),
            );
            self.service.purge_tombstones(&ctx).await
        }

        async fn document(&self, object: Uuid) -> Option<i64> {
            let mut tx = self.begin().await;
            let revision = sqlx::query_scalar(
                "SELECT revision FROM core.search_documents WHERE object_id = $1",
            )
            .bind(object)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            revision
        }

        async fn tombstone(&self, object: Uuid) -> Option<i64> {
            let mut tx = self.begin().await;
            let revision = sqlx::query_scalar(
                "SELECT revision FROM core.search_tombstones WHERE object_id = $1",
            )
            .bind(object)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            revision
        }

        async fn pending(&self) -> i64 {
            let mut tx = self.begin().await;
            let count = sqlx::query_scalar("SELECT count(*) FROM core.search_pending")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            count
        }
    }

    #[tokio::test]
    async fn delete_event_removes_document() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();
        fixture.submit(object, 1, "gone").await.unwrap();
        fixture.drain().await;
        assert_eq!(fixture.document(object).await, Some(1));

        fixture.deliver_delete(object).await.unwrap();
        assert_eq!(fixture.drain().await, JobOutcome::Done);

        assert_eq!(fixture.document(object).await, None);
        assert_eq!(fixture.tombstone(object).await, Some(i64::MAX));
    }

    #[tokio::test]
    async fn delete_of_never_indexed_object_succeeds() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.deliver_delete(object).await.unwrap();

        assert_eq!(fixture.drain().await, JobOutcome::Done);
        assert_eq!(fixture.document(object).await, None);
        assert_eq!(fixture.tombstone(object).await, Some(i64::MAX));
    }

    #[tokio::test]
    async fn redelivered_delete_is_noop() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();
        fixture.submit(object, 1, "gone").await.unwrap();
        fixture.drain().await;

        fixture.deliver_delete(object).await.unwrap();
        fixture.drain().await;
        fixture.deliver_delete(object).await.unwrap();
        assert_eq!(fixture.drain().await, JobOutcome::Done);

        assert_eq!(fixture.document(object).await, None);
        assert_eq!(fixture.tombstone(object).await, Some(i64::MAX));
        assert_eq!(fixture.pending().await, 0);
    }

    #[tokio::test]
    async fn late_index_does_not_resurrect() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.remove(object, 7).await.unwrap();
        fixture.drain().await;
        fixture.submit(object, 6, "late").await.unwrap();
        assert_eq!(fixture.drain().await, JobOutcome::Done);

        assert_eq!(fixture.document(object).await, None);
        assert_eq!(fixture.tombstone(object).await, Some(7));
    }

    #[tokio::test]
    async fn delete_event_for_an_undeclared_type_is_ignored() {
        let fixture = Fixture::new().await;

        fixture
            .deliver_delete_of(MODULE, "folder", Uuid::now_v7())
            .await
            .unwrap();

        assert_eq!(fixture.pending().await, 0);
    }

    #[tokio::test]
    async fn purges_tombstones_after_tombstone_days() {
        let fixture = Fixture::new().await;
        let old = Uuid::now_v7();
        let fresh = Uuid::now_v7();
        // A removed collection can come back after the days that an item's tombstone lasts.
        let collection = Uuid::now_v7();
        let mut tx = fixture.begin().await;
        for (object, days) in [(old, 8), (fresh, 1), (collection, 29)] {
            sqlx::query(
                "INSERT INTO core.search_tombstones \
                   (household_id, object_id, revision, deleted_at, collection) \
                 VALUES ($1, $2, 7, now() - make_interval(days => $3), $3 = 29)",
            )
            .bind(fixture.household)
            .bind(object)
            .bind(days)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();

        assert_eq!(fixture.purge().await, JobOutcome::Done);

        assert_eq!(fixture.tombstone(old).await, None);
        assert_eq!(fixture.tombstone(fresh).await, Some(7));
        assert_eq!(fixture.tombstone(collection).await, Some(7));
    }
}
