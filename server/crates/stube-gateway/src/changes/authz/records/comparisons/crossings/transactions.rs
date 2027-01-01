//! Caller transactions commit or roll back comparison checks, bindings and disables.
use super::super::assert_hidden;
use super::{Fixture, OTHER, PANTRY, released, wait_until_blocked};
use crate::testing::{household, household_tx};
use serde_json::json;
use stube_db::records::RecordStore;
use stube_sdk::records::{ComparisonApproval, Records, Role};
use stube_sdk::{CoreProblem, GlobalId, Principal, Scopes};
use uuid::Uuid;

const ACTION: &str = "tasks.add-shopping-item";
const REQUIRED: &[&str] = &["tasks:write"];

fn scoped(principal: &Principal, scopes: &[&str]) -> Principal {
    let scopes = Scopes::from_iter(scopes.iter().copied());
    principal.clone().with_scopes(scopes)
}

fn approval(fixture: &Fixture, binding: Uuid, generation: i64) -> ComparisonApproval {
    let (rule, target) = (
        GlobalId::from_parts("workflows", "rule", Uuid::now_v7()).unwrap(),
        GlobalId::from_parts("tasks", "list", Uuid::now_v7()).unwrap(),
    );
    let input = json!({"list_id": target.to_string(), "label": "Oat milk"});
    ComparisonApproval {
        rule,
        generation,
        binding,
        consumer: PANTRY.into(),
        source: fixture.source.clone(),
        action: ACTION.into(),
        target,
        input,
    }
}

async fn binding_count(fixture: &Fixture, binding: Uuid) -> i64 {
    let mut tx = fixture.house.tx().await;
    let query =
        sqlx::query_scalar("SELECT count(*) FROM core.record_comparisons WHERE binding_id = $1")
            .bind(binding);
    let count = query.fetch_one(tx.conn()).await.unwrap();
    tx.rollback().await.unwrap();
    count
}

async fn approval_count(fixture: &Fixture, binding: Uuid) -> i64 {
    let mut tx = fixture.house.tx().await;
    let query =
        sqlx::query_scalar("SELECT count(*) FROM core.record_approvals WHERE binding_id = $1")
            .bind(binding);
    let count = query.fetch_one(tx.conn()).await.unwrap();
    tx.rollback().await.unwrap();
    count
}

#[tokio::test]
async fn bind_and_disable_roll_back_with_the_caller() {
    let fixture = Fixture::new().await.with_comparisons();
    let source = fixture.source.clone();
    let owner = &fixture.house.admin;
    let store = &fixture.store;
    let binding = fixture.binding;

    let mut tx = fixture.house.tx().await;
    store
        .bind_comparison_in(&mut tx, owner, &source, binding, 1, PANTRY)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(binding_count(&fixture, binding).await, 0);

    let mut tx = fixture.house.tx().await;
    store
        .bind_comparison_in(&mut tx, owner, &source, binding, 1, PANTRY)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let active = fixture.expected_binding(&source, 1);
    assert_eq!(fixture.bound().await, active);

    let mut tx = fixture.house.tx().await;
    RecordStore::disable_comparison_in(&mut tx, owner, binding, 1, PANTRY)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(fixture.bound().await, active);

    let fresh = Uuid::now_v7();
    let actor = scoped(owner, REQUIRED);
    let spec = approval(&fixture, fresh, 1);
    let mut tx = fixture.house.tx().await;
    store
        .bind_comparison_in(&mut tx, owner, &source, fresh, 1, PANTRY)
        .await
        .unwrap();
    store
        .confirm_comparison_in(&mut tx, &actor, &spec, REQUIRED)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(binding_count(&fixture, fresh).await, 0);
    assert_eq!(approval_count(&fixture, fresh).await, 0);

    let mut tx = fixture.house.tx().await;
    store
        .bind_comparison_in(&mut tx, owner, &source, fresh, 1, PANTRY)
        .await
        .unwrap();
    store
        .confirm_comparison_in(&mut tx, &actor, &spec, REQUIRED)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(approval_count(&fixture, fresh).await, 1);

    let mut tx = fixture.house.tx().await;
    RecordStore::disable_comparison_in(&mut tx, owner, fresh, 1, PANTRY)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(approval_count(&fixture, fresh).await, 1);

    let mut tx = fixture.house.tx().await;
    RecordStore::disable_comparison_in(&mut tx, owner, fresh, 1, PANTRY)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(approval_count(&fixture, fresh).await, 0);
}

#[tokio::test]
async fn creator_disables_without_the_source_store() {
    let fixture = Fixture::new().await.with_comparisons();
    let source = fixture.source.clone();
    let store = &fixture.store;
    let admin = &fixture.house.admin;
    let bob = &fixture.house.bob;
    let bob_account = bob.account_id().unwrap();
    let granted = store
        .grant(
            admin,
            None,
            fixture.table,
            4,
            bob_account,
            Some(Role::Reader),
        )
        .await
        .unwrap();
    assert_eq!(granted.revision, 5);
    store
        .bind_comparison(bob, &source, fixture.binding, 1, PANTRY)
        .await
        .unwrap();
    let actor = scoped(bob, REQUIRED);
    let spec = approval(&fixture, fixture.binding, 1);
    let mut tx = fixture.house.tx().await;
    store
        .confirm_comparison_in(&mut tx, &actor, &spec, REQUIRED)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(approval_count(&fixture, fixture.binding).await, 1);
    let revoked = store
        .grant(admin, None, fixture.table, 5, bob_account, None)
        .await
        .unwrap();
    assert_eq!(revoked.revision, 6);

    let active = fixture.bound().await;
    let mut tx = fixture.house.tx().await;
    let other_member =
        RecordStore::disable_comparison_in(&mut tx, admin, fixture.binding, 1, PANTRY).await;
    tx.rollback().await.unwrap();
    let mut tx = fixture.house.tx().await;
    let other_consumer =
        RecordStore::disable_comparison_in(&mut tx, bob, fixture.binding, 1, OTHER).await;
    tx.rollback().await.unwrap();
    let other = household(&fixture.house.db, "other").await;
    let foreign = bob.clone().with_household_id(other);
    let mut tx = household_tx(&fixture.house.db, other).await;
    let other_household =
        RecordStore::disable_comparison_in(&mut tx, &foreign, fixture.binding, 1, PANTRY).await;
    tx.rollback().await.unwrap();
    let errors = [other_member, other_consumer, other_household].map(|result| {
        assert_hidden(result.clone());
        serde_json::to_value(result.unwrap_err()).unwrap()
    });
    assert_eq!(errors[0], errors[1]);
    assert_eq!(errors[0], errors[2]);
    assert_eq!(fixture.bound().await, active);

    let mut tx = fixture.house.tx().await;
    RecordStore::disable_comparison_in(&mut tx, bob, fixture.binding, 1, PANTRY)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let disabled = fixture.consumer_state().await;
    assert_eq!(disabled, (Some(PANTRY.to_owned()), 1, None));

    let mut tx = fixture.house.tx().await;
    RecordStore::disable_comparison_in(&mut tx, bob, fixture.binding, 1, PANTRY)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let mut tx = fixture.house.tx().await;
    let stale = RecordStore::disable_comparison_in(&mut tx, bob, fixture.binding, 2, PANTRY).await;
    tx.rollback().await.unwrap();
    let error = stale.unwrap_err();
    assert_eq!(error.type_uri(), CoreProblem::PreconditionFailed.type_uri());
    assert_eq!(error.status(), 412);
}

#[tokio::test]
async fn supplied_transaction_of_another_household_is_refused() {
    let fixture = Fixture::new().await.with_comparisons();
    let source = fixture.source.clone();
    let store = &fixture.store;
    let admin = &fixture.house.admin;
    let other = household(&fixture.house.db, "other").await;
    let foreign = admin.clone().with_household_id(other);

    let mut tx = household_tx(&fixture.house.db, other).await;
    let check = store.check_comparison_in(&mut tx, admin, &source).await;
    assert_hidden(check);
    let bind = store
        .bind_comparison_in(&mut tx, admin, &source, fixture.binding, 1, PANTRY)
        .await;
    assert_hidden(bind);
    tx.rollback().await.unwrap();

    let mut tx = fixture.house.tx().await;
    let check = store.check_comparison_in(&mut tx, &foreign, &source).await;
    assert_hidden(check);
    let bind = store
        .bind_comparison_in(&mut tx, &foreign, &source, fixture.binding, 1, PANTRY)
        .await;
    assert_hidden(bind);
    tx.rollback().await.unwrap();
    assert_eq!(binding_count(&fixture, fixture.binding).await, 0);

    fixture.bind(&source, 1).await;
    let active = fixture.bound().await;
    let mut tx = fixture.house.tx().await;
    let disable =
        RecordStore::disable_comparison_in(&mut tx, &foreign, fixture.binding, 1, PANTRY).await;
    assert_hidden(disable);
    tx.rollback().await.unwrap();
    assert_eq!(fixture.bound().await, active);
}

#[tokio::test]
async fn edit_and_member_removal_do_not_deadlock() {
    let fixture = Fixture::new().await.with_comparisons();
    let source = fixture.source.clone();
    let admin = &fixture.house.admin;
    let bob = &fixture.house.bob;
    let bob_account = bob.account_id().unwrap();
    let granted = fixture
        .store
        .grant(
            admin,
            None,
            fixture.table,
            4,
            bob_account,
            Some(Role::Reader),
        )
        .await
        .unwrap();
    assert_eq!(granted.revision, 5);
    fixture
        .store
        .bind_comparison(bob, &source, fixture.binding, 1, PANTRY)
        .await
        .unwrap();
    let actor = scoped(bob, REQUIRED);
    let spec = approval(&fixture, fixture.binding, 1);
    let mut tx = fixture.house.tx().await;
    fixture
        .store
        .confirm_comparison_in(&mut tx, &actor, &spec, REQUIRED)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(approval_count(&fixture, fixture.binding).await, 1);

    let mut edit = fixture.house.tx().await;
    fixture
        .store
        .bind_comparison_in(&mut edit, bob, &source, fixture.binding, 2, PANTRY)
        .await
        .unwrap();
    let edit_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(edit.conn())
        .await
        .unwrap();
    let remover = {
        let task = fixture.clone();
        tokio::spawn(async move {
            let mut tx = task.house.tx().await;
            sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
                .bind(task.house.home)
                .bind(bob_account)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        })
    };
    wait_until_blocked(edit.conn(), edit_pid, 1).await;

    let second = approval(&fixture, fixture.binding, 2);
    fixture
        .store
        .confirm_comparison_in(&mut edit, &actor, &second, REQUIRED)
        .await
        .unwrap();
    edit.commit().await.unwrap();
    released(remover).await;
    assert_eq!(approval_count(&fixture, fixture.binding).await, 0);
}
