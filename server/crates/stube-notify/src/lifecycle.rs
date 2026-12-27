//! When notifications go (notifications-and-outbound design D13): after 90 days, with the
//! membership, the household, the module's data or the object they are about. Dismissed
//! ones go the same way.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use sqlx::AssertSqlSafe;
use stube_db::{Db, DbError, ModuleTxSource};
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, SubscriberScope,
};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob,
};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource as _};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{BoxFuture, Contributions, CoreProblem, GlobalId, HouseholdId, Problem};
use uuid::Uuid;

use crate::http::ApiHandle;

/// The daily household job that applies retention.
const PRUNE_JOB: &str = "core.notify-prune";
/// The instance job that deletes a household's rows.
const HOUSEHOLD_PURGE_JOB: &str = "core.notify-household-purge";
/// How long a notification is kept, from when it was written.
const RETENTION_DAYS: i32 = 90;
/// The rows one transaction deletes per table.
const BATCH: i64 = 1_000;

/// One transaction of retention; how many rows it removed.
async fn prune_batch(tx: &mut HouseholdTx) -> Result<u64, sqlx::Error> {
    let household = tx.household().uuid();
    let deleted = sqlx::query(
        "DELETE FROM core.notifications WHERE household_id = $1 AND id IN \
         (SELECT id FROM core.notifications WHERE household_id = $1 \
          AND created_at < now() - make_interval(days => $2) LIMIT $3)",
    )
    .bind(household)
    .bind(RETENTION_DAYS)
    .bind(BATCH)
    .execute(tx.conn())
    .await?;
    Ok(deleted.rows_affected())
}

/// Deletes what `account` left behind when its membership ended at `ended`. After a return,
/// only what was there before.
async fn remove_account(
    tx: &mut HouseholdTx,
    account: Uuid,
    ended: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let household = tx.household().uuid();
    for (table, written) in [
        ("core.notifications", "created_at"),
        ("core.notification_preferences", "updated_at"),
    ] {
        sqlx::query(AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE household_id = $1 AND account_id = $2 \
             AND ({written} <= $3 OR NOT EXISTS (SELECT 1 FROM core.memberships \
             WHERE household_id = $1 AND account_id = $2))"
        )))
        .bind(household)
        .bind(account)
        .bind(ended)
        .execute(tx.conn())
        .await?;
    }
    Ok(())
}

/// Deletes every account's notifications about `subject`.
async fn remove_subject(tx: &mut HouseholdTx, subject: &GlobalId) -> Result<(), sqlx::Error> {
    let household = tx.household().uuid();
    sqlx::query("DELETE FROM core.notifications WHERE household_id = $1 AND subject = $2")
        .bind(household)
        .bind(subject.to_string())
        .execute(tx.conn())
        .await?;
    Ok(())
}

/// Deletes the notifications of `module`'s kinds in `tx`'s household. Call it in the
/// transaction that purges the module's data, so none written after the module is on again
/// is taken.
///
/// # Errors
///
/// `internal` when the database fails.
pub async fn purge_module(tx: &mut HouseholdTx, module: &str) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query("DELETE FROM core.notifications WHERE household_id = $1 AND starts_with(kind, $2)")
        .bind(household)
        .bind(format!("{module}."))
        .execute(tx.conn())
        .await
        .map_err(|error| {
            tracing::warn!(%error, module, "purging a module's notifications failed");
            Problem::core(CoreProblem::Internal)
        })?;
    Ok(())
}

/// One batch of a deleted household's rows; `true` while some may remain.
async fn purge_household_batch(db: &Db, household: HouseholdId) -> Result<bool, DbError> {
    let mut tx = db.instance_tx().await?;
    let mut deleted = 0;
    for table in ["core.notifications", "core.notification_preferences"] {
        deleted += sqlx::query(AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE ctid IN \
             (SELECT ctid FROM {table} WHERE household_id = $1 LIMIT $2)"
        )))
        .bind(household.uuid())
        .bind(BATCH)
        .execute(tx.conn())
        .await?
        .rows_affected();
    }
    tx.commit().await?;
    Ok(deleted > 0)
}

fn code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

fn retry(name: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: code(name),
    }
}

#[derive(Debug)]
struct Prune(ApiHandle);

impl JobHandler for Prune {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Ok(api) = handle.get() else {
                return retry("not-ready");
            };
            let Some(scope) = ctx.scope() else {
                return JobOutcome::Permanent {
                    code: code("payload-invalid"),
                };
            };
            match prune(&api.db, &scope).await {
                Ok(()) => JobOutcome::Done,
                Err(error) => {
                    tracing::warn!(%error, "pruning notifications failed");
                    retry("database-error")
                }
            }
        })
    }
}

/// Retention for one household, a transaction per batch.
async fn prune(db: &Db, scope: &TxScope) -> Result<(), String> {
    let source = ModuleTxSource::core(db.clone());
    loop {
        let mut tx = source
            .begin(scope)
            .await
            .map_err(|problem| format!("{problem:?}"))?;
        let deleted = prune_batch(&mut tx)
            .await
            .map_err(|error| error.to_string())?;
        tx.commit()
            .await
            .map_err(|problem| format!("{problem:?}"))?;
        if i64::try_from(deleted).unwrap_or(BATCH) < BATCH {
            return Ok(());
        }
    }
}

/// Handles `dev.stube.core.membership.removed`.
#[derive(Debug)]
struct MemberRemoved;

impl EventHandler for MemberRemoved {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(tx) = tx.household_tx() else {
                return Err(code("wrong-scope"));
            };
            remove_account(tx, event.subject.uuid(), event.time)
                .await
                .map_err(|error| {
                    tracing::warn!(%error, "removing a former member's notifications failed");
                    code("database-error")
                })
        })
    }
}

/// Handles `dev.stube.*.*.deleted`.
#[derive(Debug)]
struct SubjectDeleted;

impl EventHandler for SubjectDeleted {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(tx) = tx.household_tx() else {
                return Err(code("wrong-scope"));
            };
            remove_subject(tx, &event.subject).await.map_err(|error| {
                tracing::warn!(%error, "removing a deleted object's notifications failed");
                code("database-error")
            })
        })
    }
}

/// Handles `dev.stube.core.household.deleted` in instance scope: enqueues the purge only.
#[derive(Debug)]
struct HouseholdDeleted(ApiHandle);

impl EventHandler for HouseholdDeleted {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Ok(api) = self.0.get() else {
                return Err(code("not-ready"));
            };
            let household = event.household;
            let payload = json!({ "household": household.uuid().to_string() }).to_string();
            stube_jobs::enqueue_instance_in(
                tx.conn(),
                &api.jobs,
                EnqueueRequest::new(HOUSEHOLD_PURGE_JOB, payload)
                    .dedup_key(format!("household-purge:{household}")),
            )
            .await
            .map(|_| ())
            .map_err(|error| {
                tracing::warn!(%household, %error, "queueing a notification purge failed");
                code("notify-storage")
            })
        })
    }
}

/// Deletes a household's rows until none remains; a repeat continues where it stopped.
#[derive(Debug)]
struct HouseholdPurge(ApiHandle);

impl JobHandler for HouseholdPurge {
    fn run(&self, _: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Ok(api) = handle.get() else {
                return retry("not-ready");
            };
            let Some(household) = household_of(&payload) else {
                return JobOutcome::Permanent {
                    code: code("payload-invalid"),
                };
            };
            loop {
                match purge_household_batch(&api.db, household).await {
                    Ok(true) => {}
                    Ok(false) => return JobOutcome::Done,
                    Err(error) => {
                        tracing::warn!(%error, %household, "household notification purge failed");
                        return retry("database-error");
                    }
                }
            }
        })
    }
}

fn household_of(payload: &str) -> Option<HouseholdId> {
    let parsed: Value = serde_json::from_str(payload).ok()?;
    let uuid = parsed.get("household")?.as_str()?.parse().ok()?;
    HouseholdId::from_uuid(uuid).ok()
}

/// Adds the lifecycle subscribers, job kinds and the daily schedule.
pub(crate) fn contribute(handle: &ApiHandle, contributions: &mut Contributions) {
    contributions.add(EventSubscriber::new(
        "core.notify-member-removed",
        ["dev.stube.core.membership.removed"],
        Arc::new(MemberRemoved),
    ));
    contributions.add(EventSubscriber::new(
        "core.notify-subject-deleted",
        ["dev.stube.*.*.deleted"],
        Arc::new(SubjectDeleted),
    ));
    contributions.add(
        EventSubscriber::new(
            "core.notify-household-deleted",
            ["dev.stube.core.household.deleted"],
            Arc::new(HouseholdDeleted(handle.clone())),
        )
        .scope(SubscriberScope::Instance),
    );
    contributions.add(
        JobKind::new(PRUNE_JOB, Arc::new(Prune(handle.clone()))).lease(Duration::from_secs(300)),
    );
    contributions.add(
        JobKind::new(
            HOUSEHOLD_PURGE_JOB,
            Arc::new(HouseholdPurge(handle.clone())),
        )
        .lease(Duration::from_secs(300)),
    );
    contributions.add(RecurringJob::new(PRUNE_JOB, PRUNE_JOB, "30 3 * * *").per_household());
}

#[cfg(test)]
mod tests {
    use sqlx::PgPool;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;

    use super::*;

    struct World {
        db: TestDb,
        admin: PgPool,
        home: HouseholdId,
        other: HouseholdId,
    }

    async fn world() -> World {
        let db = TestDb::with_max_connections(3).await.unwrap();
        migrate(
            db.db(),
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                crate::migrations(),
            ],
        )
        .await
        .unwrap();
        let admin = PgPool::connect(db.admin_url()).await.unwrap();
        let households = Households::new(db.db().clone());
        let home = households.create("Home").await.unwrap().id;
        let other = households.create("Other").await.unwrap().id;
        World {
            db,
            admin,
            home,
            other,
        }
    }

    impl World {
        async fn run(&self, sql: &'static str, binds: &[Uuid]) {
            let mut query = sqlx::query(sql);
            for bind in binds {
                query = query.bind(*bind);
            }
            query.execute(&self.admin).await.unwrap();
        }

        /// `count` notifications for `account`, written `days` ago.
        async fn seed(
            &self,
            household: HouseholdId,
            account: Uuid,
            kind: &str,
            days: i32,
            count: i32,
        ) {
            sqlx::query(
                "INSERT INTO core.notifications (household_id, id, account_id, kind, category, \
                 title, body, created_at) SELECT $1, gen_random_uuid(), $2, $3, 'c', 't', '', \
                 now() - make_interval(days => $4) FROM generate_series(1, $5)",
            )
            .bind(household.uuid())
            .bind(account)
            .bind(kind)
            .bind(days)
            .bind(count)
            .execute(&self.admin)
            .await
            .unwrap();
        }

        async fn prefs(&self, household: HouseholdId, account: Uuid) {
            self.run(
                "INSERT INTO core.notification_preferences (household_id, account_id, prefs) \
                 VALUES ($1, $2, '{}')",
                &[household.uuid(), account],
            )
            .await;
        }

        /// `(household, account, kind)` of every notification left.
        async fn left(&self) -> Vec<(Uuid, Uuid, String)> {
            sqlx::query_as(
                "SELECT household_id, account_id, kind FROM core.notifications \
                 ORDER BY household_id, account_id, kind",
            )
            .fetch_all(&self.admin)
            .await
            .unwrap()
        }

        async fn count(&self, table: &'static str) -> i64 {
            sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&self.admin)
                .await
                .unwrap()
        }

        async fn begin(&self, household: HouseholdId) -> HouseholdTx {
            ModuleTxSource::core(self.db.db().clone())
                .begin(&TxScope::for_job(household, "notify.test"))
                .await
                .unwrap()
        }
    }

    #[tokio::test]
    async fn ninety_one_day_old_notification_is_pruned() {
        let world = world().await;
        let account = Uuid::now_v7();
        world.seed(world.home, account, "a.old", 91, 1).await;
        world.seed(world.home, account, "a.kept", 89, 1).await;
        world.seed(world.other, account, "a.elsewhere", 91, 1).await;
        world
            .run("UPDATE core.notifications SET dismissed_at = now()", &[])
            .await;

        let scope = TxScope::for_job(world.home, PRUNE_JOB);
        prune(world.db.db(), &scope).await.unwrap();

        let kinds: Vec<String> = world.left().await.into_iter().map(|row| row.2).collect();
        assert_eq!(kinds.len(), 2, "{kinds:?}");
        assert!(!kinds.contains(&"a.old".to_owned()), "{kinds:?}");
    }

    #[tokio::test]
    async fn prune_deletes_at_most_one_thousand_rows_per_transaction() {
        let world = world().await;
        world
            .seed(world.home, Uuid::now_v7(), "a.old", 91, 1_001)
            .await;

        let mut removed = Vec::new();
        for _ in 0..2 {
            let mut tx = world.begin(world.home).await;
            removed.push(prune_batch(&mut tx).await.unwrap());
            tx.commit().await.unwrap();
        }

        assert_eq!(removed, [1_000, 1]);
    }

    #[tokio::test]
    async fn removal_deletes_account_rows_in_that_household_only() {
        let world = world().await;
        let (gone, stays) = (Uuid::now_v7(), Uuid::now_v7());
        for household in [world.home, world.other] {
            for account in [gone, stays] {
                world.seed(household, account, "a.news", 1, 1).await;
                world.prefs(household, account).await;
            }
        }

        let mut tx = world.begin(world.home).await;
        remove_account(&mut tx, gone, OffsetDateTime::now_utc())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert!(
            !world
                .left()
                .await
                .iter()
                .any(|row| row.0 == world.home.uuid() && row.1 == gone)
        );
        assert_eq!(world.count("core.notifications").await, 3);
        assert_eq!(world.count("core.notification_preferences").await, 3);
    }

    #[tokio::test]
    async fn a_late_removal_spares_what_came_after_the_return() {
        let world = world().await;
        let account = Uuid::now_v7();
        world
            .run(
                "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
                 VALUES ($1, 'person', 'returned', 'Ann', now())",
                &[account],
            )
            .await;
        world
            .run(
                "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
                 VALUES ($1, $2, 'member', now())",
                &[world.home.uuid(), account],
            )
            .await;
        world.seed(world.home, account, "a.before", 3, 1).await;
        world.seed(world.home, account, "a.after", 1, 1).await;

        let mut tx = world.begin(world.home).await;
        let ended = OffsetDateTime::now_utc() - Duration::from_secs(2 * 86_400);
        remove_account(&mut tx, account, ended).await.unwrap();
        tx.commit().await.unwrap();

        let kinds: Vec<String> = world.left().await.into_iter().map(|row| row.2).collect();
        assert_eq!(kinds, ["a.after"]);
    }

    #[tokio::test]
    async fn household_purge_leaves_no_rows_even_after_interruption() {
        let world = world().await;
        let account = Uuid::now_v7();
        world.seed(world.home, account, "a.news", 1, 1_500).await;
        world.seed(world.other, account, "a.news", 1, 1).await;
        world.prefs(world.home, account).await;

        // One batch, then the job stops and runs again.
        assert!(
            purge_household_batch(world.db.db(), world.home)
                .await
                .unwrap()
        );
        assert_eq!(world.count("core.notifications").await, 501);
        while purge_household_batch(world.db.db(), world.home)
            .await
            .unwrap()
        {}

        assert_eq!(world.count("core.notifications").await, 1);
        assert_eq!(world.count("core.notification_preferences").await, 0);
    }

    #[tokio::test]
    async fn module_purge_removes_only_that_modules_kinds() {
        let world = world().await;
        let account = Uuid::now_v7();
        for kind in ["photos.news", "photosx.news", "files.news"] {
            world.seed(world.home, account, kind, 1, 1).await;
        }
        world.seed(world.other, account, "photos.news", 1, 1).await;

        let mut tx = world.begin(world.home).await;
        purge_module(&mut tx, "photos").await.unwrap();
        tx.commit().await.unwrap();

        let left = world.left().await;
        let of = |household: HouseholdId| {
            left.iter()
                .filter(|row| row.0 == household.uuid())
                .map(|row| row.2.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(of(world.home), ["files.news", "photosx.news"]);
        assert_eq!(of(world.other), ["photos.news"]);
    }

    #[tokio::test]
    async fn deleted_object_removes_notifications_about_it() {
        let world = world().await;
        let gone: GlobalId = format!("stube:files:file:{}", Uuid::now_v7())
            .parse()
            .unwrap();
        for account in [Uuid::now_v7(), Uuid::now_v7()] {
            world.seed(world.home, account, "a.news", 1, 1).await;
        }
        sqlx::query("UPDATE core.notifications SET subject = $1")
            .bind(gone.to_string())
            .execute(&world.admin)
            .await
            .unwrap();
        world
            .seed(world.home, Uuid::now_v7(), "a.other", 1, 1)
            .await;

        let mut tx = world.begin(world.home).await;
        remove_subject(&mut tx, &gone).await.unwrap();
        tx.commit().await.unwrap();

        let kinds: Vec<String> = world.left().await.into_iter().map(|row| row.2).collect();
        assert_eq!(kinds, ["a.other"]);
    }
}
