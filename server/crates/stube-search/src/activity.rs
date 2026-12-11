#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::Value;
    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_jobs::KindRegistry;
    use stube_jobs::events::{EventTypes, ModuleEvents};
    use stube_sdk::activity::{Activity as _, ActivityType, NewActivity};
    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::events::EventType;
    use stube_sdk::{
        Capability, GlobalId, ModulesConfig, Registry, SharedMetrics, TxScope, TxSource,
    };
    use time::OffsetDateTime;
    use uuid::Uuid;

    use crate::{SearchConfig, SearchService};

    const CREATED: &str = "dev.stube.core.activity.created";

    struct Fixture {
        _test_db: TestDb,
        tx_source: ModuleTxSource,
        household: stube_sdk::HouseholdId,
        service: SearchService,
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
                .create("activity")
                .await
                .unwrap()
                .id;
            let mut registry = Registry::default();
            registry.provide(Capability::Events);
            let order = registry.resolve(&ModulesConfig::default()).unwrap();
            let contributions = contributions::collect(&order, &Validators::new())
                .unwrap()
                .contributions;
            let mut event_types = EventTypes::default();
            event_types.register(stube_sdk::CORE_ID, EventType::new(CREATED));
            let service = SearchService::new(
                test_db.db().clone(),
                Arc::new(KindRegistry::default()),
                &contributions,
                &SharedMetrics::default(),
                &SearchConfig::default(),
                Arc::new(crate::testing::Grants::default()),
                Arc::new(crate::testing::EnabledModules::default()),
            )
            .with_events(Arc::new(ModuleEvents::new(
                stube_sdk::CORE_ID,
                Arc::new(event_types),
            )));
            Self {
                tx_source: ModuleTxSource::core(test_db.db().clone()),
                _test_db: test_db,
                household,
                service,
            }
        }

        async fn begin(&self) -> stube_sdk::HouseholdTx {
            self.tx_source
                .begin(&TxScope::for_job(self.household, "files.test"))
                .await
                .unwrap()
        }

        fn sample(&self) -> NewActivity {
            NewActivity::new(
                ActivityType::Create,
                GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap(),
                GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap(),
            )
        }

        async fn counts(&self) -> (i64, i64) {
            let mut tx = self.begin().await;
            let activities =
                sqlx::query_scalar("SELECT count(*) FROM core.activities WHERE household_id = $1")
                    .bind(self.household)
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
            let events = sqlx::query_scalar(
                "SELECT count(*) FROM core.events WHERE household_id = $1 AND type = $2",
            )
            .bind(self.household)
            .bind(CREATED)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            (activities, events)
        }
    }

    #[tokio::test]
    async fn rolled_back_transaction_records_nothing() {
        let fixture = Fixture::new().await;
        let mut tx = fixture.begin().await;
        fixture
            .service
            .record(&mut tx, fixture.sample())
            .await
            .unwrap();
        tx.rollback().await.unwrap();

        assert_eq!(fixture.counts().await, (0, 0));
    }

    #[tokio::test]
    async fn committed_activity_emits_created_event() {
        let fixture = Fixture::new().await;
        let activity = fixture.sample();
        let object = activity.object.to_string();
        let mut tx = fixture.begin().await;
        let id = fixture.service.record(&mut tx, activity).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = fixture.begin().await;
        let data: Value = sqlx::query_scalar(
            "SELECT envelope->'data' FROM core.events WHERE household_id = $1 AND type = $2",
        )
        .bind(fixture.household)
        .bind(CREATED)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(data["id"], format!("urn:uuid:{id}"));
        assert_eq!(data["type"], "Create");
        assert_eq!(data["object"], object);
    }

    #[tokio::test]
    async fn future_published_is_clamped() {
        let fixture = Fixture::new().await;
        let future = OffsetDateTime::now_utc() + time::Duration::days(30);
        let mut tx = fixture.begin().await;
        fixture
            .service
            .record(&mut tx, fixture.sample().published(future))
            .await
            .unwrap();
        let clamped: bool = sqlx::query_scalar(
            "SELECT published = transaction_timestamp() FROM core.activities WHERE household_id = $1",
        )
        .bind(fixture.household)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert!(clamped);
    }
}
