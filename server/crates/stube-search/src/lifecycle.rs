//! Activity cleanup for object deletion and retention (search-and-activity D9).

use std::sync::Arc;
use std::time::Duration;

use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob};
use stube_sdk::{BoxFuture, Contributions, TxSource};

use crate::index::ApiHandle;

/// Recurring household job that removes activities past the configured retention.
pub(crate) const ACTIVITY_PURGE_JOB: &str = "core.activity-purge";

/// One transaction of the retention job removes at most this many rows.
const ACTIVITY_PURGE_BATCH: i64 = 10_000;

/// Removes non-delete history after an object is deleted. Delete activities stay as
/// tombstones, rendered through their origin.
#[derive(Debug)]
struct ActivityObjectDeleted(ApiHandle);

impl EventHandler for ActivityObjectDeleted {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(_service) = self.0.get() else {
                return Err(error_code("not-ready"));
            };
            let Some(tx) = tx.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            let kind = format!("{}/{}", event.subject.module(), event.subject.type_name());
            if let Err(error) = sqlx::query(
                "DELETE FROM core.activities WHERE household_id = $1 AND object_kind = $2 \
                 AND object_id = $3 AND type <> 'Delete'",
            )
            .bind(tx.household())
            .bind(kind)
            .bind(event.subject.uuid())
            .execute(tx.conn())
            .await
            {
                tracing::warn!(%error, object = %event.subject, "deleting object activity failed");
                return Err(error_code("database-error"));
            }
            Ok(())
        })
    }
}

/// Deletes old activities in household-scoped batches and completes the recurring job.
#[derive(Debug)]
struct ActivityPurge(ApiHandle);

impl JobHandler for ActivityPurge {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Some(service) = handle.get() else {
                return JobOutcome::Retry {
                    after: Some(Duration::from_millis(500)),
                    code: error_code("not-ready"),
                };
            };
            let Some(household) = ctx.household() else {
                return JobOutcome::Permanent {
                    code: error_code("payload-invalid"),
                };
            };
            let Some(scope) = ctx.scope() else {
                return JobOutcome::Permanent {
                    code: error_code("payload-invalid"),
                };
            };
            let retention_days =
                i32::try_from(service.activity_retention_days()).unwrap_or(i32::MAX);
            loop {
                let mut tx = match service.tx_source.begin(&scope).await {
                    Ok(tx) => tx,
                    Err(problem) => {
                        tracing::warn!(problem = ?problem, %household, "starting activity purge failed");
                        return JobOutcome::Retry {
                            after: None,
                            code: error_code("database-error"),
                        };
                    }
                };
                let deleted = sqlx::query(
                    "DELETE FROM core.activities WHERE ctid IN \
                     (SELECT ctid FROM core.activities WHERE household_id = $1 \
                      AND published < now() - make_interval(days => $2) LIMIT $3)",
                )
                .bind(household)
                .bind(retention_days)
                .bind(ACTIVITY_PURGE_BATCH)
                .execute(tx.conn())
                .await;
                let deleted = match deleted {
                    Ok(done) => done.rows_affected(),
                    Err(error) => {
                        tracing::warn!(%error, %household, "purging old activities failed");
                        return JobOutcome::Retry {
                            after: None,
                            code: error_code("database-error"),
                        };
                    }
                };
                if deleted == 0 {
                    if let Err(error) = ctx.complete_in(&mut tx).await {
                        tracing::warn!(%error, %household, "completing activity purge failed");
                        return JobOutcome::Retry {
                            after: None,
                            code: error_code("database-error"),
                        };
                    }
                    return match tx.commit().await {
                        Ok(()) => JobOutcome::Done,
                        Err(problem) => {
                            tracing::warn!(problem = ?problem, %household, "committing activity purge failed");
                            JobOutcome::Retry {
                                after: None,
                                code: error_code("database-error"),
                            }
                        }
                    };
                }
                if let Err(problem) = tx.commit().await {
                    tracing::warn!(problem = ?problem, %household, "committing activity purge batch failed");
                    return JobOutcome::Retry {
                        after: None,
                        code: error_code("database-error"),
                    };
                }
            }
        })
    }
}

/// Adds activity deletion and daily retention contributions.
pub(crate) fn contribute(handle: &ApiHandle, contributions: &mut Contributions) {
    contributions.add(EventSubscriber::new(
        "core.activity-object-deleted",
        ["dev.stube.*.*.deleted"],
        Arc::new(ActivityObjectDeleted(handle.clone())),
    ));
    contributions.add(
        JobKind::new(ACTIVITY_PURGE_JOB, Arc::new(ActivityPurge(handle.clone())))
            .lease(Duration::from_secs(300)),
    );
    contributions.add(
        RecurringJob::new(ACTIVITY_PURGE_JOB, ACTIVITY_PURGE_JOB, "0 4 * * *").per_household(),
    );
}

fn error_code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_jobs::KindRegistry;
    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventId};
    use stube_sdk::jobs::{JobControl, JobCtx, JobError, JobId, JobOutcome};
    use stube_sdk::{BoxFuture, GlobalId, SharedMetrics, TxScope, TxSource};
    use time::{Duration, OffsetDateTime};
    use uuid::Uuid;

    use super::*;
    use crate::SearchConfig;

    fn contributions() -> stube_sdk::AllContributions {
        let registry = stube_sdk::Registry::default();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();
        contributions::collect(&order, &Validators::new())
            .unwrap()
            .contributions
    }
    use crate::index::SearchService;

    struct Fixture {
        _test_db: TestDb,
        service: Arc<SearchService>,
        handle: ApiHandle,
        household: stube_sdk::HouseholdId,
    }

    impl Fixture {
        async fn new(config: SearchConfig) -> Self {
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
            let service = Arc::new(SearchService::new(
                test_db.db().clone(),
                Arc::new(KindRegistry::default()),
                &contributions,
                &SharedMetrics::default(),
                &config,
                Arc::new(crate::testing::Grants::default()),
                Arc::new(crate::testing::EnabledModules::default()),
            ));
            let handle = ApiHandle::default();
            handle.set(Arc::clone(&service));
            Self {
                _test_db: test_db,
                service,
                handle,
                household,
            }
        }

        async fn insert_activity(&self, kind: &str, object: &GlobalId, published: OffsetDateTime) {
            self.insert_activity_in(self.household, kind, object, published)
                .await;
        }

        async fn insert_activity_in(
            &self,
            household: stube_sdk::HouseholdId,
            kind: &str,
            object: &GlobalId,
            published: OffsetDateTime,
        ) {
            let scope = TxScope::for_job(household, "test.activity");
            let mut tx = self.service.tx_source.begin(&scope).await.unwrap();
            sqlx::query(
                "INSERT INTO core.activities \
                 (household_id, id, type, actor_kind, actor_id, object_kind, object_id, published) \
                 VALUES ($1, $2, $3, 'core/account', $4, $5, $6, $7)",
            )
            .bind(household)
            .bind(Uuid::now_v7())
            .bind(kind)
            .bind(Uuid::now_v7())
            .bind(format!("{}/{}", object.module(), object.type_name()))
            .bind(object.uuid())
            .bind(published)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn activity_types(&self, object: &GlobalId) -> Vec<String> {
            self.activity_types_in(self.household, object).await
        }

        async fn activity_types_in(
            &self,
            household: stube_sdk::HouseholdId,
            object: &GlobalId,
        ) -> Vec<String> {
            let scope = TxScope::for_job(household, "test.activity");
            let mut tx = self.service.tx_source.begin(&scope).await.unwrap();
            let types = sqlx::query_scalar(
                "SELECT type FROM core.activities WHERE household_id = $1 \
                 AND object_kind = $2 AND object_id = $3 ORDER BY type",
            )
            .bind(household)
            .bind(format!("{}/{}", object.module(), object.type_name()))
            .bind(object.uuid())
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            types
        }

        async fn activity_count(&self) -> i64 {
            let scope = TxScope::for_job(self.household, "test.activity");
            let mut tx = self.service.tx_source.begin(&scope).await.unwrap();
            let count =
                sqlx::query_scalar("SELECT count(*) FROM core.activities WHERE household_id = $1")
                    .bind(self.household)
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
            tx.commit().await.unwrap();
            count
        }

        async fn activity_count_in(&self, household: stube_sdk::HouseholdId) -> i64 {
            let scope = TxScope::for_job(household, "test.activity");
            let mut tx = self.service.tx_source.begin(&scope).await.unwrap();
            let count =
                sqlx::query_scalar("SELECT count(*) FROM core.activities WHERE household_id = $1")
                    .bind(household)
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
            tx.commit().await.unwrap();
            count
        }

        async fn insert_old_activities(&self, count: i32) {
            self.insert_old_activities_in(self.household, count).await;
        }

        async fn insert_old_activities_in(&self, household: stube_sdk::HouseholdId, count: i32) {
            let scope = TxScope::for_job(household, "test.activity");
            let mut tx = self.service.tx_source.begin(&scope).await.unwrap();
            sqlx::query(
                "INSERT INTO core.activities \
                 (household_id, id, type, actor_kind, actor_id, object_kind, object_id, published) \
                 SELECT $1, gen_random_uuid(), 'Create', 'core/account', gen_random_uuid(), \
                        'photos/photo', gen_random_uuid(), now() - interval '366 days' \
                 FROM generate_series(1, $2)",
            )
            .bind(household)
            .bind(count)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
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
            _tx: &'a mut stube_sdk::HouseholdTx,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[derive(Debug)]
    struct CancelledControl;

    impl JobControl for CancelledControl {
        fn cancelled(&self) -> BoxFuture<'static, ()> {
            Box::pin(async {})
        }

        fn complete_in<'a>(
            &'a self,
            _tx: &'a mut stube_sdk::HouseholdTx,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn object(id: Uuid) -> GlobalId {
        GlobalId::from_parts("photos", "photo", id).unwrap()
    }

    #[tokio::test]
    async fn delete_keeps_only_delete_activity() {
        let fixture = Fixture::new(SearchConfig::default()).await;
        let object = object(Uuid::now_v7());
        for kind in ["Create", "Update", "Delete"] {
            fixture
                .insert_activity(kind, &object, OffsetDateTime::now_utc())
                .await;
        }
        let event = EventEnvelope::new(
            EventId::new(),
            fixture.household,
            "photos",
            "dev.stube.photos.photo.deleted",
            object.clone(),
            serde_json::json!({}),
            OffsetDateTime::now_utc(),
        );
        let scope = TxScope::for_job(fixture.household, "test.activity");
        let tx = fixture.service.tx_source.begin(&scope).await.unwrap();
        let mut delivery = DeliveryTx::household(tx, scope);
        ActivityObjectDeleted(fixture.handle.clone())
            .handle(&mut delivery, &event)
            .await
            .unwrap();
        delivery.into_household().unwrap().commit().await.unwrap();

        assert_eq!(fixture.activity_types(&object).await, ["Delete"]);
    }

    #[tokio::test]
    async fn delete_does_not_touch_another_households_activity() {
        let fixture = Fixture::new(SearchConfig::default()).await;
        let other_household = Households::new(fixture._test_db.db().clone())
            .create("other")
            .await
            .unwrap()
            .id;
        let object = object(Uuid::now_v7());
        fixture
            .insert_activity("Create", &object, OffsetDateTime::now_utc())
            .await;
        fixture
            .insert_activity_in(
                other_household,
                "Create",
                &object,
                OffsetDateTime::now_utc(),
            )
            .await;
        let event = EventEnvelope::new(
            EventId::new(),
            fixture.household,
            "photos",
            "dev.stube.photos.photo.deleted",
            object.clone(),
            serde_json::json!({}),
            OffsetDateTime::now_utc(),
        );
        let scope = TxScope::for_job(fixture.household, "test.activity");
        let tx = fixture.service.tx_source.begin(&scope).await.unwrap();
        let mut delivery = DeliveryTx::household(tx, scope);
        ActivityObjectDeleted(fixture.handle.clone())
            .handle(&mut delivery, &event)
            .await
            .unwrap();
        delivery.into_household().unwrap().commit().await.unwrap();

        assert!(fixture.activity_types(&object).await.is_empty());
        assert_eq!(
            fixture.activity_types_in(other_household, &object).await,
            ["Create"]
        );
    }

    #[tokio::test]
    async fn purges_older_than_retention() {
        let fixture = Fixture::new(SearchConfig::default()).await;
        fixture.insert_old_activities(10_001).await;
        let photo = object(Uuid::now_v7());
        fixture
            .insert_activity(
                "Create",
                &photo,
                OffsetDateTime::now_utc() - Duration::days(366),
            )
            .await;
        fixture
            .insert_activity(
                "Update",
                &object(Uuid::now_v7()),
                OffsetDateTime::now_utc() - Duration::days(30),
            )
            .await;
        let ctx = JobCtx::new(
            JobId::new(),
            ACTIVITY_PURGE_JOB,
            Some(fixture.household),
            1,
            Arc::new(Control),
        );

        assert_eq!(
            ActivityPurge(fixture.handle.clone())
                .run(ctx, "{}".to_owned())
                .await,
            JobOutcome::Done
        );
        assert!(fixture.activity_types(&photo).await.is_empty());
        assert_eq!(fixture.activity_count().await, 1);
    }

    #[tokio::test]
    async fn retention_purge_does_not_touch_another_household() {
        let fixture = Fixture::new(SearchConfig::default()).await;
        let other_household = Households::new(fixture._test_db.db().clone())
            .create("other")
            .await
            .unwrap()
            .id;
        fixture.insert_old_activities(1).await;
        fixture.insert_old_activities_in(other_household, 1).await;
        let ctx = JobCtx::new(
            JobId::new(),
            ACTIVITY_PURGE_JOB,
            Some(fixture.household),
            1,
            Arc::new(Control),
        );

        assert_eq!(
            ActivityPurge(fixture.handle.clone())
                .run(ctx, "{}".to_owned())
                .await,
            JobOutcome::Done
        );
        assert_eq!(fixture.activity_count().await, 0);
        assert_eq!(fixture.activity_count_in(other_household).await, 1);
    }

    #[tokio::test]
    async fn retention_purge_stops_when_cancelled() {
        let fixture = Fixture::new(SearchConfig::default()).await;
        fixture.insert_old_activities(1).await;
        let ctx = JobCtx::new(
            JobId::new(),
            ACTIVITY_PURGE_JOB,
            Some(fixture.household),
            1,
            Arc::new(CancelledControl),
        );

        assert!(matches!(
            ActivityPurge(fixture.handle.clone())
                .run(ctx, "{}".to_owned())
                .await,
            JobOutcome::Retry {
                code: ErrorCode::CANCELLED,
                ..
            }
        ));
        assert_eq!(fixture.activity_count().await, 1);
    }
}
