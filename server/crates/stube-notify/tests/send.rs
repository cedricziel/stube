//! `Notify::send` against PostgreSQL (notifications-and-outbound tasks 15.2, 16.3 and 16.5).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::BTreeSet;
use std::sync::Arc;

use sqlx::PgPool;
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_notify::{Catalog, NotifyService};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::notify::{
    NewNotification, NotificationKind, Notify, NotifyError, SendOutcome, SubjectRead,
};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{AccountId, BoxFuture, GlobalId, HouseholdId, Problem};

const KIND: &str = "photos.album-photos";

struct Modules(bool);

impl HouseholdModules for Modules {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async move { Ok(self.0) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(BTreeSet::new()) })
    }
}

fn service(enabled: bool) -> NotifyService {
    let catalog: Catalog = [NotificationKind::new(KIND, "photos-albums", "New photos")]
        .into_iter()
        .collect();
    NotifyService::new(catalog, Arc::new(Modules(enabled)))
}

struct World {
    db: TestDb,
    admin: PgPool,
    household: HouseholdId,
}

async fn world() -> World {
    let db = TestDb::with_max_connections(3).await.unwrap();
    migrate(
        db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_notify::migrations(),
        ],
    )
    .await
    .unwrap();
    let admin = PgPool::connect(db.admin_url()).await.unwrap();
    let household = home(&db, "Home").await;
    World {
        db,
        admin,
        household,
    }
}

async fn home(db: &TestDb, name: &str) -> HouseholdId {
    Households::new(db.db().clone())
        .create(name)
        .await
        .unwrap()
        .id
}

async fn member(world: &World, household: HouseholdId) -> AccountId {
    let account = AccountId::new();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, 'Ann', now())",
    )
    .bind(account.uuid())
    .bind(account.uuid().to_string())
    .execute(&world.admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'member', now())",
    )
    .bind(household.uuid())
    .bind(account.uuid())
    .execute(&world.admin)
    .await
    .unwrap();
    account
}

async fn begin(world: &World, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::core(world.db.db().clone())
        .begin(&TxScope::for_job(household, "photos.album-notice"))
        .await
        .unwrap()
}

async fn rows(world: &World) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM core.notifications")
        .fetch_one(&world.admin)
        .await
        .unwrap()
}

fn notice(recipient: AccountId) -> NewNotification {
    NewNotification::new(recipient, KIND, "2 new photos")
}

#[tokio::test]
async fn recipient_outside_household_is_refused() {
    let world = world().await;
    let elsewhere = home(&world.db, "Elsewhere").await;
    let stranger = member(&world, elsewhere).await;
    let mut tx = begin(&world, world.household).await;

    let outcome = service(true).send(&mut tx, notice(stranger)).await;

    assert_eq!(outcome, Err(NotifyError::RecipientNotMember));
    tx.commit().await.unwrap();
    assert_eq!(rows(&world).await, 0);
}

#[tokio::test]
async fn all_channels_off_is_suppressed_and_writes_nothing() {
    let world = world().await;
    let ann = member(&world, world.household).await;
    sqlx::query(
        "INSERT INTO core.notification_preferences (household_id, account_id, prefs) \
         VALUES ($1, $2, '{\"categories\": {\"photos-albums\": {\"in_app\": false}}}')",
    )
    .bind(world.household.uuid())
    .bind(ann.uuid())
    .execute(&world.admin)
    .await
    .unwrap();
    let mut tx = begin(&world, world.household).await;

    let outcome = service(true).send(&mut tx, notice(ann)).await;

    assert_eq!(outcome, Ok(SendOutcome::Suppressed));
    tx.commit().await.unwrap();
    assert_eq!(rows(&world).await, 0);
}

#[tokio::test]
async fn duplicate_dedup_key_returns_existing_id() {
    let world = world().await;
    let ann = member(&world, world.household).await;
    let service = service(true);
    let mut tx = begin(&world, world.household).await;
    let first = service.send(&mut tx, notice(ann).dedup_key("k")).await;
    let Ok(SendOutcome::Stored(id)) = first else {
        panic!("{first:?}");
    };

    let again = service.send(&mut tx, notice(ann).dedup_key("k")).await;

    assert_eq!(again, Ok(SendOutcome::Deduplicated(id)));
    tx.commit().await.unwrap();
    assert_eq!(rows(&world).await, 1);
}

#[tokio::test]
async fn same_key_other_recipient_is_stored() {
    let world = world().await;
    let ann = member(&world, world.household).await;
    let ben = member(&world, world.household).await;
    let service = service(true);
    let mut tx = begin(&world, world.household).await;

    for recipient in [ann, ben] {
        let outcome = service
            .send(&mut tx, notice(recipient).dedup_key("k"))
            .await;
        assert!(matches!(outcome, Ok(SendOutcome::Stored(_))), "{outcome:?}");
    }

    tx.commit().await.unwrap();
    assert_eq!(rows(&world).await, 2);
}

#[tokio::test]
async fn rolled_back_transaction_leaves_no_row() {
    let world = world().await;
    let ann = member(&world, world.household).await;
    let mut tx = begin(&world, world.household).await;
    service(true).send(&mut tx, notice(ann)).await.unwrap();

    drop(tx);

    assert_eq!(rows(&world).await, 0);
}

#[tokio::test]
async fn module_disabled_is_refused() {
    let world = world().await;
    let ann = member(&world, world.household).await;
    let mut tx = begin(&world, world.household).await;

    let outcome = service(false).send(&mut tx, notice(ann)).await;

    assert_eq!(outcome, Err(NotifyError::ModuleDisabled));
}

#[tokio::test]
async fn notification_rows_of_other_household_are_invisible_under_rls() {
    let world = world().await;
    let ann = member(&world, world.household).await;
    let mut tx = begin(&world, world.household).await;
    service(true).send(&mut tx, notice(ann)).await.unwrap();
    sqlx::query(
        "INSERT INTO core.notification_preferences (household_id, account_id, prefs) \
         VALUES ($1, $2, '{}')",
    )
    .bind(world.household.uuid())
    .bind(ann.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let elsewhere = home(&world.db, "Elsewhere").await;
    let mut other = begin(&world, elsewhere).await;

    for table in ["core.notifications", "core.notification_preferences"] {
        let visible: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(other.conn())
                .await
                .unwrap();
        assert_eq!(visible, 0, "{table}");
    }
}

async fn unread(world: &World) -> Vec<(uuid::Uuid, String, String)> {
    sqlx::query_as(
        "SELECT account_id, kind, subject FROM core.notifications WHERE read_at IS NULL \
         ORDER BY account_id, kind, subject",
    )
    .fetch_all(&world.admin)
    .await
    .unwrap()
}

fn album() -> GlobalId {
    format!("stube:photos:album:{}", uuid::Uuid::now_v7())
        .parse()
        .unwrap()
}

fn read_by(recipient: AccountId, subject: GlobalId) -> SubjectRead {
    let mut read = SubjectRead::new(recipient, subject);
    "photos".clone_into(&mut read.module);
    read
}

#[tokio::test]
async fn subject_read_marks_only_that_recipient_subject_and_module() {
    let world = world().await;
    let ann = member(&world, world.household).await;
    let ben = member(&world, world.household).await;
    // `photos-extra` starts with the reading module's id and is another module.
    let kinds = [KIND, "photos-extra.notice", "files.notice"];
    let catalog: Catalog = kinds
        .map(|kind| NotificationKind::new(kind, "news", "News"))
        .into_iter()
        .collect();
    let service = NotifyService::new(catalog, Arc::new(Modules(true)));
    let (seen, other) = (album(), album());
    let mut tx = begin(&world, world.household).await;
    for (recipient, kind, subject) in [
        (ann, KIND, &seen),
        (ann, KIND, &other),
        (ann, "photos-extra.notice", &seen),
        (ann, "files.notice", &seen),
        (ben, KIND, &seen),
    ] {
        let mut notification = NewNotification::new(recipient, kind, "News");
        notification.subject = Some(subject.clone());
        service.send(&mut tx, notification).await.unwrap();
    }

    let marked = service
        .mark_subject_read(&mut tx, read_by(ann, seen.clone()))
        .await;

    assert_eq!(marked, Ok(1));
    tx.commit().await.unwrap();
    let left = unread(&world).await;
    assert_eq!(left.len(), 4, "{left:?}");
    assert!(
        !left.contains(&(ann.uuid(), KIND.to_owned(), seen.to_string())),
        "{left:?}"
    );
}

#[tokio::test]
async fn rolled_back_subject_read_leaves_it_unread() {
    let world = world().await;
    let ann = member(&world, world.household).await;
    let service = service(true);
    let subject = album();
    let mut tx = begin(&world, world.household).await;
    let mut notification = notice(ann);
    notification.subject = Some(subject.clone());
    service.send(&mut tx, notification).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin(&world, world.household).await;
    let marked = service
        .mark_subject_read(&mut tx, read_by(ann, subject))
        .await;
    assert_eq!(marked, Ok(1));

    drop(tx);

    assert_eq!(unread(&world).await.len(), 1);
}

#[tokio::test]
async fn subject_read_without_a_module_is_refused() {
    let world = world().await;
    let ann = member(&world, world.household).await;
    let mut tx = begin(&world, world.household).await;

    let marked = service(true)
        .mark_subject_read(&mut tx, SubjectRead::new(ann, album()))
        .await;

    assert!(matches!(marked, Err(NotifyError::Invalid(_))), "{marked:?}");
}

#[tokio::test]
async fn dismissed_notice_does_not_come_back() {
    let world = world().await;
    let ann = member(&world, world.household).await;
    let service = service(true);
    let mut tx = begin(&world, world.household).await;
    let first = service.send(&mut tx, notice(ann).dedup_key("k")).await;
    let Ok(SendOutcome::Stored(id)) = first else {
        panic!("{first:?}");
    };
    sqlx::query("UPDATE core.notifications SET dismissed_at = now()")
        .execute(tx.conn())
        .await
        .unwrap();

    let redelivered = service.send(&mut tx, notice(ann).dedup_key("k")).await;

    assert_eq!(redelivered, Ok(SendOutcome::Deduplicated(id)));
    tx.commit().await.unwrap();
    assert_eq!(rows(&world).await, 1);
}
