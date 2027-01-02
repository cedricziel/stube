//! Activity recording (search-and-activity D7).

use serde_json::json;
use stube_sdk::activity::{Activity, ActivityError, FeedPage, FeedQuery, NewActivity};
use stube_sdk::events::{EventType, NewEvent};
use stube_sdk::{BoxFuture, Contributions, GlobalId, Principal, Problem};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::SearchService;

const ACTIVITY_CREATED: &str = "dev.stube.core.activity.created";

/// Contributes the server-only event emitted for each recorded activity.
pub(crate) fn contribute(contributions: &mut Contributions) {
    contributions.add(EventType::new(ACTIVITY_CREATED));
}

impl SearchService {
    async fn record_activity(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        activity: NewActivity,
    ) -> Result<Uuid, ActivityError> {
        activity.validate(activity.object.module())?;
        let id = Uuid::now_v7();
        sqlx::query("SAVEPOINT stube_activity_record")
            .execute(tx.conn())
            .await
            .map_err(storage)?;

        let result = self.record_activity_inner(tx, &activity, id).await;
        match result {
            Ok(()) => {
                sqlx::query("RELEASE SAVEPOINT stube_activity_record")
                    .execute(tx.conn())
                    .await
                    .map_err(storage)?;
                Ok(id)
            }
            Err(error) => {
                sqlx::query("ROLLBACK TO SAVEPOINT stube_activity_record")
                    .execute(tx.conn())
                    .await
                    .map_err(storage)?;
                sqlx::query("RELEASE SAVEPOINT stube_activity_record")
                    .execute(tx.conn())
                    .await
                    .map_err(storage)?;
                Err(error)
            }
        }
    }

    async fn record_activity_inner(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        activity: &NewActivity,
        id: Uuid,
    ) -> Result<(), ActivityError> {
        let transaction_time: time::OffsetDateTime =
            sqlx::query_scalar("SELECT transaction_timestamp()")
                .fetch_one(tx.conn())
                .await
                .map_err(storage)?;
        let published = activity
            .published
            .map_or(transaction_time, |value| value.min(transaction_time));
        let published: time::OffsetDateTime = sqlx::query_scalar(
            "INSERT INTO core.activities \
             (household_id, id, type, actor_kind, actor_id, object_kind, object_id, \
              target_kind, target_id, origin_kind, origin_id, published) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             RETURNING published",
        )
        .bind(tx.household())
        .bind(id)
        .bind(activity.kind.as2_name())
        .bind(id_kind(&activity.actor))
        .bind(activity.actor.uuid())
        .bind(id_kind(&activity.object))
        .bind(activity.object.uuid())
        .bind(activity.target.as_ref().map(id_kind))
        .bind(activity.target.as_ref().map(GlobalId::uuid))
        .bind(activity.origin.as_ref().map(id_kind))
        .bind(activity.origin.as_ref().map(GlobalId::uuid))
        .bind(published)
        .fetch_one(tx.conn())
        .await
        .map_err(storage)?;

        let published = published
            .format(&Rfc3339)
            .map_err(|error| ActivityError::Storage(error.to_string()))?;
        let mut data = json!({
            "id": format!("urn:uuid:{id}"),
            "type": activity.kind.as2_name(),
            "actor": activity.actor.to_string(),
            "object": activity.object.to_string(),
            "published": published,
        });
        if let Some(target) = &activity.target {
            data["target"] = json!(target.to_string());
        }
        if let Some(origin) = &activity.origin {
            data["origin"] = json!(origin.to_string());
        }
        let event = NewEvent::new(ACTIVITY_CREATED, activity.object.clone(), data.to_string());
        self.events
            .as_ref()
            .ok_or_else(|| ActivityError::Storage("event publisher unavailable".to_owned()))?
            .publish(tx, event)
            .await
            .map_err(|error| ActivityError::Storage(error.to_string()))?;
        Ok(())
    }
}

fn id_kind(id: &GlobalId) -> String {
    format!("{}/{}", id.module(), id.type_name())
}

impl Activity for SearchService {
    fn record<'a>(
        &'a self,
        tx: &'a mut stube_sdk::HouseholdTx,
        activity: NewActivity,
    ) -> BoxFuture<'a, Result<Uuid, ActivityError>> {
        Box::pin(self.record_activity(tx, activity))
    }

    fn feed<'a>(
        &'a self,
        principal: &'a Principal,
        query: FeedQuery,
    ) -> BoxFuture<'a, Result<FeedPage, Problem>> {
        Box::pin(crate::feed::feed(self, principal, query))
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as map_err for SQLx failures"
)]
fn storage(error: sqlx::Error) -> ActivityError {
    stube_sdk::database::note(&error);
    ActivityError::Storage(error.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use serde_json::Value;
    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_jobs::KindRegistry;
    use stube_jobs::events::{EventTypes, ModuleEvents};
    use stube_sdk::activity::{Activity as _, ActivityError, ActivityType, NewActivity};
    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::events::EventType;
    use stube_sdk::page::Cursors;
    use stube_sdk::{
        Capability, GlobalId, Jti, ModulesConfig, Principal, PrincipalKind, Problem, Registry,
        Scopes, SharedMetrics, TxScope, TxSource,
    };
    use time::OffsetDateTime;
    use time::format_description::well_known::Rfc3339;
    use uuid::Uuid;

    use crate::{SearchConfig, SearchService};

    const CREATED: &str = "dev.stube.core.activity.created";

    pub(crate) struct Fixture {
        db: TestDb,
        tx_source: ModuleTxSource,
        household: stube_sdk::HouseholdId,
        pub(crate) service: SearchService,
        pub(crate) authz: Arc<crate::testing::Grants>,
    }

    impl Fixture {
        pub(crate) async fn new() -> Self {
            Self::with_created_event_and_modules(true, &["files", "photos"]).await
        }

        async fn without_created_event() -> Self {
            Self::with_created_event_and_modules(false, &["files", "photos"]).await
        }

        pub(crate) async fn with_enabled_modules(modules: &[&str]) -> Self {
            Self::with_created_event_and_modules(true, modules).await
        }

        async fn with_created_event_and_modules(
            register_created_event: bool,
            enabled_modules: &[&str],
        ) -> Self {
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
            sqlx::query(
                "CREATE TABLE IF NOT EXISTS core.accounts \
                 (id uuid PRIMARY KEY, display_name text NOT NULL)",
            )
            .execute(test_db.db().pool())
            .await
            .unwrap();
            sqlx::query(
                "CREATE TABLE IF NOT EXISTS core.memberships \
                 (household_id uuid NOT NULL, account_id uuid NOT NULL, \
                  PRIMARY KEY (household_id, account_id))",
            )
            .execute(test_db.db().pool())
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
            if register_created_event {
                event_types.register(stube_sdk::CORE_ID, EventType::new(CREATED));
            }
            let authz = Arc::new(crate::testing::Grants::default());
            let service = SearchService::new(
                test_db.db().clone(),
                Arc::new(KindRegistry::default()),
                &contributions,
                &SharedMetrics::default(),
                &SearchConfig::default(),
                authz.clone(),
                Arc::new(crate::testing::EnabledModules::with_ids(enabled_modules)),
            )
            .with_events(Arc::new(ModuleEvents::new(
                stube_sdk::CORE_ID,
                Arc::new(event_types),
            )))
            .with_query_services(Arc::new(contributions), Arc::new(NoCursors::default()));
            Self {
                tx_source: ModuleTxSource::core(test_db.db().clone()),
                db: test_db,
                household,
                service,
                authz,
            }
        }

        pub(crate) fn db(&self) -> &stube_db::Db {
            self.db.db()
        }

        async fn begin(&self) -> stube_sdk::HouseholdTx {
            self.tx_source
                .begin(&TxScope::for_job(self.household, "files.test"))
                .await
                .unwrap()
        }

        pub(crate) fn sample() -> NewActivity {
            NewActivity::new(
                ActivityType::Create,
                GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap(),
                GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap(),
            )
        }

        pub(crate) fn principal(&self, scopes: &[&str]) -> Principal {
            Principal::mint(
                PrincipalKind::User,
                Jti::new("activity-feed-test"),
                scopes.iter().copied().collect::<Scopes>(),
            )
            .with_household_id(self.household)
        }

        pub(crate) async fn record(&self, activity: NewActivity) {
            let mut tx = self.begin().await;
            self.service.record(&mut tx, activity).await.unwrap();
            tx.commit().await.unwrap();
        }

        pub(crate) async fn seed_hidden_photo_activities(&self, count: i64) {
            let mut tx = self.begin().await;
            sqlx::query(
                "INSERT INTO core.activities \
                 (household_id, id, type, actor_kind, actor_id, object_kind, object_id, published) \
                 SELECT $1, \
                        ('00000000-0000-7000-8000-' || lpad(sequence::text, 12, '0'))::uuid, \
                        'Create', 'core/account', $2, 'photos/photo', $3, \
                        transaction_timestamp() - sequence * interval '1 second' \
                 FROM generate_series(1, $4::bigint) AS generated(sequence)",
            )
            .bind(tx.household())
            .bind(Uuid::now_v7())
            .bind(Uuid::now_v7())
            .bind(count)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// Inserts `count` hidden Photos activities, one millisecond apart and older than `newest`.
        pub(crate) async fn seed_dense_hidden_photo_activities(
            &self,
            newest: OffsetDateTime,
            count: i64,
        ) {
            let mut tx = self.begin().await;
            sqlx::query(
                "INSERT INTO core.activities \
                 (household_id, id, type, actor_kind, actor_id, object_kind, object_id, published) \
                 SELECT $1, \
                        ('00000000-0000-7000-8000-' || lpad(sequence::text, 12, '0'))::uuid, \
                        'Create', 'core/account', $2, 'photos/photo', $3, \
                        $4::timestamptz - sequence * interval '1 millisecond' \
                 FROM generate_series(1, $5::bigint) AS generated(sequence)",
            )
            .bind(tx.household())
            .bind(Uuid::now_v7())
            .bind(Uuid::now_v7())
            .bind(newest)
            .bind(count)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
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

    #[derive(Default)]
    struct NoCursors(std::sync::Mutex<Option<(Principal, [u8; 32], Value)>>);

    impl Cursors for NoCursors {
        fn seal(
            &self,
            principal: &Principal,
            _: &str,
            fingerprint: [u8; 32],
            value: &Value,
        ) -> Result<String, Problem> {
            *self.0.lock().unwrap() = Some((principal.clone(), fingerprint, value.clone()));
            Ok("cursor".to_owned())
        }

        fn open(
            &self,
            principal: &Principal,
            _: &str,
            fingerprint: [u8; 32],
            token: &str,
        ) -> Result<Value, Problem> {
            if token == "cursor"
                && let Some((bound, bound_fingerprint, value)) = self.0.lock().unwrap().as_ref()
                && bound == principal
                && *bound_fingerprint == fingerprint
            {
                return Ok(value.clone());
            }
            Err(Problem::module(
                "search",
                "invalid-cursor",
                http::StatusCode::BAD_REQUEST,
                "Invalid test cursor",
            ))
        }
    }

    #[tokio::test]
    async fn rolled_back_transaction_records_nothing() {
        let fixture = Fixture::new().await;
        let mut tx = fixture.begin().await;
        fixture
            .service
            .record(&mut tx, Fixture::sample())
            .await
            .unwrap();
        tx.rollback().await.unwrap();

        assert_eq!(fixture.counts().await, (0, 0));
    }

    #[tokio::test]
    async fn committed_activity_emits_created_event() {
        let fixture = Fixture::new().await;
        let activity = Fixture::sample();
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
            .record(&mut tx, Fixture::sample().published(future))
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

    #[tokio::test]
    async fn publish_failure_rolls_back_activity_and_leaves_transaction_usable() {
        let fixture = Fixture::without_created_event().await;
        let mut tx = fixture.begin().await;
        let error = fixture
            .service
            .record(&mut tx, Fixture::sample())
            .await
            .unwrap_err();
        assert!(matches!(error, ActivityError::Storage(_)));

        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.activities WHERE household_id = $1")
                .bind(fixture.household)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(count, 0);
        sqlx::query("SELECT 1").execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(fixture.counts().await, (0, 0));
    }

    #[tokio::test]
    async fn event_timestamp_matches_stored_activity_precision() {
        let fixture = Fixture::new().await;
        let published =
            OffsetDateTime::from_unix_timestamp_nanos(1_700_000_000_123_456_789).unwrap();
        let mut tx = fixture.begin().await;
        let id = fixture
            .service
            .record(&mut tx, Fixture::sample().published(published))
            .await
            .unwrap();

        let (stored, event): (OffsetDateTime, String) = sqlx::query_as(
            "SELECT a.published, \
                    (SELECT e.envelope->'data'->>'published' FROM core.events e \
                     WHERE e.household_id = a.household_id \
                       AND e.envelope->'data'->>'id' = $2) \
             FROM core.activities a WHERE a.household_id = $1 AND a.id = $3",
        )
        .bind(fixture.household)
        .bind(format!("urn:uuid:{id}"))
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let event_published = OffsetDateTime::parse(&event, &Rfc3339).unwrap();
        assert_eq!(event_published, stored);
    }
}
