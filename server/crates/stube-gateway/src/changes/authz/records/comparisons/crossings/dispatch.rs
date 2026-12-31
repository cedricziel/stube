//! Source grants serialize action transactions and inactive bindings deny writes.
use super::super::assert_hidden;
use super::{Fixture, OTHER, PANTRY, released, wait_until_blocked};
use crate::testing::{household, household_tx};
use stube_sdk::records::{Collection, ComparisonSource, Records, Role};
use stube_sdk::{GlobalId, HouseholdTx, Principal, Problem};

async fn grant_reader(fixture: &Fixture, revision: i64) -> i64 {
    let bob = fixture.house.bob.account_id().unwrap();
    let store = &fixture.store;
    let owner = &fixture.house.admin;
    let table = fixture.table;
    store
        .grant(owner, None, table, revision, bob, Some(Role::Reader))
        .await
        .unwrap()
        .revision
}

fn remove_reader(
    fixture: &Fixture,
    revision: i64,
) -> tokio::task::JoinHandle<Result<Collection, Problem>> {
    let fixture = fixture.clone();
    tokio::spawn(async move {
        let bob = fixture.house.bob.account_id().unwrap();
        let store = &fixture.store;
        let owner = &fixture.house.admin;
        let table = fixture.table;
        store.grant(owner, None, table, revision, bob, None).await
    })
}

async fn bind_bob(fixture: &Fixture, source: &ComparisonSource, generation: i64) {
    let store = &fixture.store;
    let actor = &fixture.house.bob;
    let binding = fixture.binding;
    store
        .bind_comparison(actor, source, binding, generation, PANTRY)
        .await
        .unwrap();
}

async fn backend_pid(conn: &mut sqlx::PgConnection) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(conn)
        .await
        .unwrap()
}

async fn ready() -> Fixture {
    let fixture = Fixture::new().await.with_comparisons();
    assert_eq!(grant_reader(&fixture, 4).await, 5);
    bind_bob(&fixture, &fixture.source, 1).await;
    let bob = fixture.house.bob.account_id().unwrap();
    assert_eq!(fixture.bound().await.0, bob.uuid());
    fixture
}

async fn marker_table(fixture: &Fixture) {
    let mut tx = fixture.house.db.db().instance_tx().await.unwrap();
    for sql in [
        "CREATE TABLE IF NOT EXISTS core.action_markers (
             household_id uuid NOT NULL,
             value text NOT NULL
         )",
        "SELECT core.enable_tenant_isolation('core.action_markers')",
    ] {
        sqlx::query(sql).execute(tx.conn()).await.unwrap();
    }
    tx.commit().await.unwrap();
}

async fn markers(fixture: &Fixture) -> Vec<String> {
    let mut tx = fixture.house.tx().await;
    let values: Vec<String> =
        sqlx::query_scalar("SELECT value FROM core.action_markers ORDER BY value")
            .fetch_all(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    values
}

async fn mark(tx: &mut HouseholdTx, value: &str) {
    let household = tx.household();
    sqlx::query("INSERT INTO core.action_markers (household_id, value) VALUES ($1, $2)")
        .bind(household)
        .bind(value)
        .execute(tx.conn())
        .await
        .unwrap();
}

async fn account(fixture: &Fixture, actor: &Principal) {
    let id = actor.account_id().unwrap();
    let mut tx = fixture.house.db.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id,kind,username,display_name,instance_admin,created_at)
         VALUES ($1,'person',$2,'Person',false,now())",
    )
    .bind(id)
    .bind(id.uuid().simple().to_string())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn membership(fixture: &Fixture, actor: &Principal, present: bool) {
    let mut tx = fixture.house.db.db().instance_tx().await.unwrap();
    let sql = if present {
        "INSERT INTO core.memberships (household_id, account_id, role, created_at)
         VALUES ($1, $2, 'member', now())"
    } else {
        "DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2"
    };
    let account = actor.account_id().unwrap();
    sqlx::query(sql)
        .bind(fixture.house.home)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn locked_in(
    fixture: &Fixture,
    tx: &mut HouseholdTx,
    actor: &Principal,
    generation: i64,
    consumer: &str,
    row: &GlobalId,
) -> Result<(), Problem> {
    fixture
        .store
        .lock_comparison_for_action(tx, actor, fixture.binding, generation, consumer, row)
        .await?;
    mark(tx, "allowed").await;
    Ok(())
}

async fn action(
    fixture: &Fixture,
    actor: &Principal,
    generation: i64,
    consumer: &str,
    row: &GlobalId,
) -> Result<(), Problem> {
    let mut tx = fixture.house.tx().await;
    locked_in(fixture, &mut tx, actor, generation, consumer, row).await?;
    tx.commit().await.unwrap();
    Ok(())
}

async fn lock_bob_membership(fixture: &Fixture, conn: &mut sqlx::PgConnection) -> i32 {
    let bob = fixture.house.bob.account_id().unwrap();
    let locked = sqlx::query(
        "SELECT 1 FROM core.memberships
         WHERE household_id = $1 AND account_id = $2
         FOR UPDATE",
    )
    .bind(fixture.house.home)
    .bind(bob)
    .execute(&mut *conn)
    .await
    .unwrap();
    assert_eq!(locked.rows_affected(), 1);
    backend_pid(conn).await
}

fn spawn_action(fixture: &Fixture, row: &GlobalId) -> tokio::task::JoinHandle<Result<(), Problem>> {
    let fixture = fixture.clone();
    let row = row.clone();
    tokio::spawn(async move {
        let mut tx = fixture.house.tx().await;
        let locked = locked_in(&fixture, &mut tx, &fixture.house.bob, 1, PANTRY, &row).await;
        if locked.is_ok() {
            tx.commit().await.unwrap();
        } else {
            tx.rollback().await.unwrap();
        }
        locked
    })
}

#[tokio::test]
async fn membership_removal_and_rejoin_without_regrant_denies_action() {
    let fixture = ready().await;
    marker_table(&fixture).await;
    let row = fixture.source.row.clone();
    let mut blocker = fixture.house.db.db().instance_tx().await.unwrap();
    let pid = lock_bob_membership(&fixture, blocker.conn()).await;
    let pending = spawn_action(&fixture, &row);
    wait_until_blocked(blocker.conn(), pid, 1).await;

    let bob = fixture.house.bob.account_id().unwrap();
    let delete =
        sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
            .bind(fixture.house.home)
            .bind(bob);
    assert_eq!(
        delete
            .execute(blocker.conn())
            .await
            .unwrap()
            .rows_affected(),
        1
    );
    let insert = sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at)
         VALUES ($1, $2, 'member', now())",
    )
    .bind(fixture.house.home)
    .bind(bob);
    insert.execute(blocker.conn()).await.unwrap();
    blocker.commit().await.unwrap();

    assert_hidden(released(pending).await);
    assert_eq!(markers(&fixture).await, Vec::<String>::new());
    assert_hidden(
        fixture
            .store
            .check_comparison(&fixture.house.bob, &fixture.source)
            .await,
    );
}

#[tokio::test]
async fn revoked_reader_while_blocked_on_membership_denies_action() {
    let fixture = ready().await;
    marker_table(&fixture).await;
    let row = fixture.source.row.clone();
    let mut blocker = fixture.house.db.db().instance_tx().await.unwrap();
    let pid = lock_bob_membership(&fixture, blocker.conn()).await;
    let pending = spawn_action(&fixture, &row);
    wait_until_blocked(blocker.conn(), pid, 1).await;

    let revoked = sqlx::query(
        "DELETE FROM core.authz_tuples
         WHERE household_id = $1 AND object_type = 'tables/collection' AND object_id = $2
           AND relation = 'reader' AND subject_type = 'core/account' AND subject_id = $3",
    )
    .bind(fixture.house.home)
    .bind(fixture.table)
    .bind(fixture.house.bob.account_id().unwrap())
    .execute(blocker.conn())
    .await
    .unwrap();
    assert_eq!(revoked.rows_affected(), 1);
    blocker.commit().await.unwrap();

    assert_hidden(released(pending).await);
    assert_eq!(markers(&fixture).await, Vec::<String>::new());
}

#[tokio::test]
async fn source_grant_serializes_with_action_commit() {
    let fixture = ready().await;
    marker_table(&fixture).await;
    let row = fixture.source.row.clone();
    let allowed = vec![String::from("allowed")];

    // The action holds the collection lock; the owner's grant removal waits for its commit.
    let mut tx = fixture.house.tx().await;
    locked_in(&fixture, &mut tx, &fixture.house.bob, 1, PANTRY, &row)
        .await
        .unwrap();
    let pid = backend_pid(tx.conn()).await;
    let remove = remove_reader(&fixture, 5);
    wait_until_blocked(tx.conn(), pid, 1).await;
    assert_eq!(markers(&fixture).await, Vec::<String>::new());
    tx.commit().await.unwrap();
    assert_eq!(released(remove).await.unwrap().revision, 6);
    assert_eq!(markers(&fixture).await, allowed);

    // Rolling the action back releases the lock without retaining a write.
    let revision = grant_reader(&fixture, 6).await;
    assert_eq!(revision, 7);
    let mut tx = fixture.house.tx().await;
    locked_in(&fixture, &mut tx, &fixture.house.bob, 1, PANTRY, &row)
        .await
        .unwrap();
    mark(&mut tx, "rolled-back").await;
    let pid = backend_pid(tx.conn()).await;
    let remove = remove_reader(&fixture, revision);
    wait_until_blocked(tx.conn(), pid, 1).await;
    tx.rollback().await.unwrap();
    assert_eq!(released(remove).await.unwrap().revision, 8);
    assert_eq!(markers(&fixture).await, allowed);

    // Grant removal first holds the collection lock, then the action waits and denies.
    let revision = grant_reader(&fixture, 8).await;
    assert_eq!(revision, 9);
    let mut guard = fixture.house.tx().await;
    let guarded = sqlx::query(
        "SELECT 1 FROM core.authz_tuples
         WHERE household_id = $1 AND object_type = 'tables/collection' AND object_id = $2
           AND relation = 'reader' AND subject_type = 'core/account' AND subject_id = $3
         FOR UPDATE",
    )
    .bind(fixture.house.home)
    .bind(fixture.table)
    .bind(fixture.house.bob.account_id().unwrap())
    .execute(guard.conn())
    .await
    .unwrap();
    assert_eq!(guarded.rows_affected(), 1);
    let pid = backend_pid(guard.conn()).await;
    let remove = remove_reader(&fixture, revision);
    wait_until_blocked(guard.conn(), pid, 1).await;
    let action = spawn_action(&fixture, &row);
    wait_until_blocked(guard.conn(), pid, 2).await;
    guard.commit().await.unwrap();
    assert_eq!(released(remove).await.unwrap().revision, 10);
    assert_hidden(released(action).await);
    assert_eq!(markers(&fixture).await, allowed);
}

#[tokio::test]
async fn inactive_binding_denies_action() {
    let fixture = ready().await;
    marker_table(&fixture).await;
    let fx = &fixture;
    let bob_actor = &fixture.house.bob;
    let row = fixture.source.row.clone();
    let allowed = vec![String::from("allowed")];

    let other = household(&fx.house.db, "other").await;
    let mut foreign_tx = household_tx(&fx.house.db, other).await;
    let denied = locked_in(fx, &mut foreign_tx, bob_actor, 1, PANTRY, &row).await;
    foreign_tx.rollback().await.unwrap();
    assert_hidden(denied);
    let foreign_bob = bob_actor.clone().with_household_id(other);
    assert_hidden(action(fx, &foreign_bob, 1, PANTRY, &row).await);

    assert_hidden(action(fx, bob_actor, 1, OTHER, &row).await);
    assert_hidden(action(fx, bob_actor, 2, PANTRY, &row).await);
    let wrong_module = GlobalId::from_parts("other", "record", row.uuid()).unwrap();
    let wrong_type = GlobalId::from_parts("tables", "collection", row.uuid()).unwrap();
    assert_hidden(action(fx, bob_actor, 1, PANTRY, &wrong_module).await);
    assert_hidden(action(fx, bob_actor, 1, PANTRY, &wrong_type).await);
    assert_eq!(markers(fx).await, Vec::<String>::new());

    account(fx, &fx.house.carol).await;
    membership(fx, &fx.house.carol, true).await;
    let carol = fx.house.carol.account_id().unwrap();
    let store = &fx.store;
    let owner = &fx.house.admin;
    let granted = store
        .grant(owner, None, fx.table, 5, carol, Some(Role::Reader))
        .await
        .unwrap();
    assert_eq!(granted.revision, 6);
    store
        .check_comparison(&fx.house.carol, &fx.source)
        .await
        .unwrap();
    assert_hidden(action(fx, &fx.house.carol, 1, PANTRY, &row).await);
    assert_hidden(action(fx, &fx.house.admin, 1, PANTRY, &row).await);

    let second = fx.second_row().await;
    assert_hidden(action(fx, bob_actor, 1, PANTRY, &second.row).await);

    membership(fx, bob_actor, false).await;
    assert_hidden(action(fx, bob_actor, 1, PANTRY, &row).await);
    membership(fx, bob_actor, true).await;
    assert_hidden(action(fx, bob_actor, 1, PANTRY, &row).await);
    assert_eq!(markers(fx).await, Vec::<String>::new());
    assert_eq!(grant_reader(fx, 6).await, 7);

    bind_bob(fx, &second, 2).await;
    assert_hidden(action(fx, bob_actor, 1, PANTRY, &second.row).await);
    assert_hidden(action(fx, bob_actor, 1, PANTRY, &row).await);
    assert_hidden(action(fx, bob_actor, 2, PANTRY, &row).await);
    action(fx, bob_actor, 2, PANTRY, &second.row).await.unwrap();
    assert_eq!(markers(fx).await, allowed);

    fx.store
        .disable_comparison(bob_actor, fx.binding, 2, PANTRY)
        .await
        .unwrap();
    assert_hidden(action(fx, bob_actor, 2, PANTRY, &second.row).await);
    bind_bob(fx, &fx.source, 3).await;
    fx.store
        .delete(&fx.house.admin, None, fx.table, fx.source.row.uuid(), 1)
        .await
        .unwrap();
    assert_hidden(action(fx, bob_actor, 3, PANTRY, &row).await);
    assert_eq!(markers(fx).await, allowed);
}
