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
            let scope = TxScope::for_job(self.household, "test.activity");
            let mut tx = self.service.tx_source.begin(&scope).await.unwrap();
            sqlx::query(
                "INSERT INTO core.activities \
                 (household_id, id, type, actor_kind, actor_id, object_kind, object_id, published) \
                 VALUES ($1, $2, $3, 'core/account', $4, $5, $6, $7)",
            )
            .bind(self.household)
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
            let scope = TxScope::for_job(self.household, "test.activity");
            let mut tx = self.service.tx_source.begin(&scope).await.unwrap();
            let types = sqlx::query_scalar(
                "SELECT type FROM core.activities WHERE household_id = $1 \
                 AND object_kind = $2 AND object_id = $3 ORDER BY type",
            )
            .bind(self.household)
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

        async fn insert_old_activities(&self, count: i32) {
            let scope = TxScope::for_job(self.household, "test.activity");
            let mut tx = self.service.tx_source.begin(&scope).await.unwrap();
            sqlx::query(
                "INSERT INTO core.activities \
                 (household_id, id, type, actor_kind, actor_id, object_kind, object_id, published) \
                 SELECT $1, gen_random_uuid(), 'Create', 'core/account', gen_random_uuid(), \
                        'photos/photo', gen_random_uuid(), now() - interval '366 days' \
                 FROM generate_series(1, $2)",
            )
            .bind(self.household)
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
}
