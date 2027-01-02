//! Upgrading `core/authz` 0007 to 0008 keeps existing members and group access.

use std::sync::Arc;

use sqlx::{Connection, PgConnection};
use stube_db::migrate::{MigrateReport, MigrationSource, migrate};
use stube_db::testing::{TestDb, core_migrations_until};
use stube_db::{Db, ModuleTxSource};
use stube_sdk::authz::ObjectRef;
use stube_sdk::scope::{TxScope, TxSource};
use stube_sdk::{HouseholdId, Migration, Principal};
use uuid::Uuid;

use crate::engine::Engine;
use crate::test_support::{test_schema, user};

async fn migrate_pre_approval(db: &Db, authz_migrations: &'static [Migration]) {
    migrate(
        db,
        &[
            core_migrations_until(14),
            stube_identity::migrations(),
            MigrationSource::core("authz", &authz_migrations[..7]),
        ],
    )
    .await
    .unwrap();
}

async fn migrate_approvals(db: &Db, authz_migrations: &'static [Migration]) -> MigrateReport {
    migrate(
        db,
        &[
            core_migrations_until(15),
            MigrationSource::core("authz", authz_migrations),
        ],
    )
    .await
    .unwrap()
}

async fn seed_upgrade_rows(
    admin: &mut PgConnection,
    household: HouseholdId,
    account_id: Uuid,
    outsider_id: Uuid,
    group_id: Uuid,
    folder: &ObjectRef,
) {
    sqlx::query("INSERT INTO core.households (id, name) VALUES ($1, $2)")
        .bind(household.uuid())
        .bind("Home")
        .execute(&mut *admin)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, 'Member', now())",
    )
    .bind(account_id)
    .bind(format!("member_{}", account_id.simple()))
    .execute(&mut *admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'member', now())",
    )
    .bind(household.uuid())
    .bind(account_id)
    .execute(&mut *admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, 'Outsider', now())",
    )
    .bind(outsider_id)
    .bind(format!("outsider_{}", outsider_id.simple()))
    .execute(&mut *admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'member', now())",
    )
    .bind(household.uuid())
    .bind(outsider_id)
    .execute(&mut *admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.groups (id, household_id, name, created_by, created_at) \
         VALUES ($1, $2, 'Group', $3, now())",
    )
    .bind(group_id)
    .bind(household.uuid())
    .bind(account_id)
    .execute(&mut *admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, relation, \
         subject_type, subject_id, subject_relation) \
         VALUES ($1, $2, 'core/group', $3, 'member', 'core/account', $4, NULL)",
    )
    .bind(Uuid::now_v7())
    .bind(household.uuid())
    .bind(group_id)
    .bind(account_id)
    .execute(&mut *admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, relation, \
         subject_type, subject_id, subject_relation) \
         VALUES ($1, $2, $3, $4, 'viewer', 'core/group', $5, 'member')",
    )
    .bind(Uuid::now_v7())
    .bind(household.uuid())
    .bind(&folder.type_name)
    .bind(folder.id)
    .bind(group_id)
    .execute(&mut *admin)
    .await
    .unwrap();
}

async fn approval_table_exists(admin: &mut PgConnection) -> bool {
    sqlx::query_scalar("SELECT to_regclass('core.record_approvals') IS NOT NULL")
        .fetch_one(&mut *admin)
        .await
        .unwrap()
}

async fn membership_role(
    admin: &mut PgConnection,
    household: HouseholdId,
    account_id: Uuid,
) -> String {
    sqlx::query_scalar(
        "SELECT role FROM core.memberships WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household.uuid())
    .bind(account_id)
    .fetch_one(&mut *admin)
    .await
    .unwrap()
}

async fn group_row(admin: &mut PgConnection, group_id: Uuid) -> (Uuid, String, Uuid) {
    sqlx::query_as("SELECT household_id, name, created_by FROM core.groups WHERE id = $1")
        .bind(group_id)
        .fetch_one(&mut *admin)
        .await
        .unwrap()
}

async fn can_view_group_folder(
    engine: &Engine,
    db: &Db,
    household: HouseholdId,
    principal: &Principal,
    folder: &ObjectRef,
) -> bool {
    let mut tx = ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();
    let allowed = engine
        .check(&mut tx, principal, "view", folder)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    allowed
}

async fn assert_approval_schema(admin: &mut PgConnection) {
    let isolated: bool = sqlx::query_scalar(
        "SELECT relrowsecurity AND relforcerowsecurity FROM pg_class \
         WHERE oid = 'core.record_approvals'::regclass",
    )
    .fetch_one(&mut *admin)
    .await
    .unwrap();
    assert!(isolated);
    let membership_fk: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(c.oid) FROM pg_constraint c \
         WHERE c.conrelid = 'core.record_approvals'::regclass \
           AND c.confrelid = 'core.memberships'::regclass AND c.contype = 'f'",
    )
    .fetch_one(&mut *admin)
    .await
    .unwrap();
    assert!(membership_fk.contains("FOREIGN KEY"), "{membership_fk}");
}

async fn viewer_tuple_subject_relation(
    admin: &mut PgConnection,
    household: HouseholdId,
    folder: &ObjectRef,
    group_id: Uuid,
) -> Option<String> {
    sqlx::query_scalar(
        "SELECT subject_relation FROM core.authz_tuples \
         WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
           AND relation = 'viewer' AND subject_type = 'core/group' AND subject_id = $4",
    )
    .bind(household.uuid())
    .bind(&folder.type_name)
    .bind(folder.id)
    .bind(group_id)
    .fetch_one(&mut *admin)
    .await
    .unwrap()
}

async fn group_member_tuple_count(
    admin: &mut PgConnection,
    household: HouseholdId,
    group_id: Uuid,
    account_id: Uuid,
) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM core.authz_tuples \
         WHERE household_id = $1 AND object_type = 'core/group' AND object_id = $2 \
           AND relation = 'member' AND subject_type = 'core/account' AND subject_id = $3",
    )
    .bind(household.uuid())
    .bind(group_id)
    .bind(account_id)
    .fetch_one(&mut *admin)
    .await
    .unwrap()
}

#[tokio::test]
async fn approval_upgrade_keeps_members_and_groups() {
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db();
    let authz_migrations: &'static [Migration] = &super::MIGRATIONS;
    migrate_pre_approval(db, authz_migrations).await;

    let household = HouseholdId::new();
    let principal = user(household, "member");
    let account_id = principal.account_id().unwrap().uuid();
    let outsider = user(household, "member");
    let outsider_id = outsider.account_id().unwrap().uuid();
    let group_id = Uuid::now_v7();
    let folder = ObjectRef::new("files/folder", Uuid::now_v7());
    let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
    seed_upgrade_rows(
        &mut admin,
        household,
        account_id,
        outsider_id,
        group_id,
        &folder,
    )
    .await;

    assert!(!approval_table_exists(&mut admin).await);
    let membership_before = membership_role(&mut admin, household, account_id).await;
    assert_eq!(membership_before, "member");
    let group_before = group_row(&mut admin, group_id).await;
    assert_eq!(
        group_before,
        (household.uuid(), "Group".to_owned(), account_id)
    );
    let engine = Engine::without_cache(Arc::new(test_schema()));
    assert!(can_view_group_folder(&engine, db, household, &principal, &folder).await);
    assert!(!can_view_group_folder(&engine, db, household, &outsider, &folder).await);

    let upgraded = migrate_approvals(db, authz_migrations).await;
    assert_eq!(
        upgraded.applied,
        vec![
            ("core/db".to_owned(), 15u32),
            ("core/authz".to_owned(), 8u32),
            ("core/authz".to_owned(), 9u32)
        ]
    );
    assert!(approval_table_exists(&mut admin).await);
    assert_approval_schema(&mut admin).await;
    assert_eq!(
        membership_role(&mut admin, household, account_id).await,
        membership_before
    );
    assert_eq!(group_row(&mut admin, group_id).await, group_before);
    assert_eq!(
        viewer_tuple_subject_relation(&mut admin, household, &folder, group_id)
            .await
            .as_deref(),
        Some("member")
    );
    assert_eq!(
        group_member_tuple_count(&mut admin, household, group_id, account_id).await,
        1
    );
    assert!(can_view_group_folder(&engine, db, household, &principal, &folder).await);
    assert!(!can_view_group_folder(&engine, db, household, &outsider, &folder).await);
    let migrated_again = migrate_approvals(db, authz_migrations).await;
    assert_eq!(migrated_again.applied, Vec::<(String, u32)>::new());
}
