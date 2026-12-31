//! Generation approvals are host-only rows bound to one exact active comparison.
use super::super::assert_hidden;
use super::{Fixture, OTHER, PANTRY, edit, released, wait_until_blocked};
use crate::testing::{household, household_tx};
use serde_json::{Value, json};
use sqlx::Connection as _;
use stube_sdk::records::{ComparisonApproval, Grant, Records, Role};
use stube_sdk::{CoreProblem, GlobalId, Principal, Problem, Scopes};
use uuid::Uuid;

type Done = Result<(), Problem>;
const ACTION: &str = "tasks.add-shopping-item";
const REQUIRED: &[&str] = &["tasks:write"];
const APPROVAL: &str =
    "SELECT to_jsonb(a) FROM core.record_approvals a WHERE household_id = $1 AND binding_id = $2";
const RLS: &str = "SELECT (SELECT relforcerowsecurity FROM pg_class WHERE oid = 'core.record_approvals'::regclass) AND (SELECT count(*) FROM core.record_approvals) = 0";
const RECEIPTS: &str = "SELECT approval_id FROM core.record_crossings WHERE household_id = $1 AND binding_id = $2 ORDER BY revision";
const LEAVE: &str = "DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2";
const REJOIN: &str = "INSERT INTO core.memberships (household_id, account_id, role, created_at) VALUES ($1, $2, 'member', now())";

fn gid(module: &str, type_name: &str) -> GlobalId {
    GlobalId::from_parts(module, type_name, Uuid::now_v7()).unwrap()
}

fn scoped(principal: &Principal, scopes: &[&str]) -> Principal {
    let scopes = Scopes::from_iter(scopes.iter().copied());
    principal.clone().with_scopes(scopes)
}

fn approval(fixture: &Fixture, generation: i64) -> ComparisonApproval {
    let (rule, target) = (gid("workflows", "rule"), gid("tasks", "list"));
    let input = json!({"list_id": target.to_string(), "label": "Oat milk"});
    ComparisonApproval {
        rule,
        generation,
        binding: fixture.binding,
        consumer: PANTRY.into(),
        source: fixture.source.clone(),
        action: ACTION.into(),
        target,
        input,
    }
}

async fn grant(fixture: &Fixture, revision: i64, role: Option<Role>) -> i64 {
    let bob = fixture.house.bob.account_id().unwrap();
    let admin = &fixture.house.admin;
    let call = fixture
        .store
        .grant(admin, None, fixture.table, revision, bob, role);
    call.await.unwrap().revision
}

async fn ready() -> Fixture {
    let fixture = Fixture::new().await.with_comparisons();
    assert_eq!(grant(&fixture, 4, Some(Role::Reader)).await, 5);
    let (store, bob) = (&fixture.store, &fixture.house.bob);
    let bound = store.bind_comparison(bob, &fixture.source, fixture.binding, 1, PANTRY);
    bound.await.unwrap();
    fixture
}

async fn ready_owner() -> Fixture {
    let fixture = Fixture::new().await.with_comparisons();
    let owner = &fixture.house.admin;
    let bound = fixture
        .store
        .bind_comparison(owner, &fixture.source, fixture.binding, 1, PANTRY);
    bound.await.unwrap();
    fixture
}

async fn confirm_with(
    fixture: &Fixture,
    actor: &Principal,
    approval: &ComparisonApproval,
    scopes: &[&str],
) -> Done {
    let mut tx = fixture.house.tx().await;
    let call = fixture
        .store
        .confirm_comparison_in(&mut tx, actor, approval, scopes);
    let result = call.await;
    if result.is_ok() {
        tx.commit().await.unwrap();
    } else {
        tx.rollback().await.unwrap();
    }
    result
}

async fn admin_exec(fixture: &Fixture, statements: &[&'static str]) {
    let mut admin = sqlx::PgConnection::connect(fixture.house.db.admin_url())
        .await
        .unwrap();
    for statement in statements {
        sqlx::query(*statement).execute(&mut admin).await.unwrap();
    }
}

async fn approval_row(fixture: &Fixture) -> Option<Value> {
    let mut tx = fixture.house.tx().await;
    let sql = sqlx::query_scalar(APPROVAL)
        .bind(fixture.house.home)
        .bind(fixture.binding);
    let row: Option<Value> = sql.fetch_optional(tx.conn()).await.unwrap();
    tx.rollback().await.unwrap();
    row
}

async fn receipt_approvals(fixture: &Fixture) -> Vec<Option<Uuid>> {
    let mut tx = fixture.house.tx().await;
    let sql = sqlx::query_scalar(RECEIPTS)
        .bind(fixture.house.home)
        .bind(fixture.binding);
    let rows: Vec<Option<Uuid>> = sql.fetch_all(tx.conn()).await.unwrap();
    tx.rollback().await.unwrap();
    rows
}

fn approval_id(row: &Value) -> Uuid {
    let raw = row["approval_id"].as_str().unwrap();
    Uuid::parse_str(raw).unwrap()
}

fn approved_scopes(row: &Value) -> Vec<String> {
    serde_json::from_value(row["approved_scopes"].clone()).unwrap()
}

fn assert_scope_ceiling(row: &Value) {
    let expected: Vec<String> = REQUIRED.iter().map(|scope| (*scope).to_owned()).collect();
    assert_eq!(approved_scopes(row), expected);
}

async fn leave_and_rejoin(fixture: &Fixture, actor: &Principal) {
    let account = actor.account_id().unwrap();
    let mut tx = fixture.house.db.db().instance_tx().await.unwrap();
    for sql in [LEAVE, REJOIN] {
        let query = sqlx::query(sql).bind(fixture.house.home).bind(account);
        query.execute(tx.conn()).await.unwrap();
    }
    tx.commit().await.unwrap();
}

fn forbid(result: Done) {
    let error = result.unwrap_err();
    assert_eq!(
        (error.type_uri(), error.status()),
        (
            CoreProblem::Forbidden.type_uri(),
            CoreProblem::Forbidden.status()
        )
    );
}

#[tokio::test]
async fn approval_confirmation_is_transactional_and_idempotent() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);

    let mut tx = fixture.house.tx().await;
    let call = fixture
        .store
        .confirm_comparison_in(&mut tx, &actor, &approval_spec, REQUIRED);
    call.await.unwrap();
    tx.rollback().await.unwrap();
    assert!(approval_row(&fixture).await.is_none());

    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let saved = approval_row(&fixture).await.unwrap();
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    assert_eq!(approval_row(&fixture).await.as_ref(), Some(&saved));
    let owner = scoped(&fixture.house.admin, &["tasks:write"]);
    assert_hidden(confirm_with(&fixture, &owner, &approval_spec, REQUIRED).await);
    assert_eq!(approval_row(&fixture).await.as_ref(), Some(&saved));
}

#[tokio::test]
async fn approval_keeps_only_the_confirmed_scope_ceiling() {
    let fixture = ready().await;
    let bob = &fixture.house.bob;
    let extra = scoped(bob, &["tasks:write", "instance:admin"]);
    let limited = scoped(bob, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);

    forbid(confirm_with(&fixture, &extra, &approval_spec, &[]).await);
    let unscoped = scoped(bob, &["workflows:read"]);
    forbid(confirm_with(&fixture, &unscoped, &approval_spec, REQUIRED).await);
    let extra_required = ["tasks:write", "instance:admin"];
    forbid(confirm_with(&fixture, &limited, &approval_spec, &extra_required).await);
    assert!(approval_row(&fixture).await.is_none());

    confirm_with(&fixture, &extra, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let saved = approval_row(&fixture).await.unwrap();
    assert_scope_ceiling(&saved);
}

#[tokio::test]
async fn approval_cannot_change_its_rule_action_target_or_input() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let saved = approval_row(&fixture).await.unwrap();

    let second = fixture.second_row().await;
    let input = json!({"list_id": approval_spec.target.to_string(), "label": "Almond milk"});
    let input_changed = ComparisonApproval {
        input,
        ..approval_spec.clone()
    };
    let mut target_changed = approval_spec.clone();
    target_changed.target = gid("tasks", "list");
    let mut rule_changed = approval_spec.clone();
    rule_changed.rule = gid("workflows", "rule");
    let mut action_changed = approval_spec.clone();
    action_changed.action = "tasks.add-chore".into();
    for candidate in [input_changed, target_changed, rule_changed, action_changed] {
        let error = confirm_with(&fixture, &actor, &candidate, REQUIRED)
            .await
            .unwrap_err();
        assert!(matches!(error.status().as_u16(), 400 | 404 | 409));
        assert_eq!(approval_row(&fixture).await.as_ref(), Some(&saved));
    }

    let mut consumer_changed = approval_spec.clone();
    consumer_changed.consumer = OTHER.into();
    let mut swapped = approval_spec.clone();
    std::mem::swap(&mut swapped.source.stock, &mut swapped.source.minimum);
    let mut source_changed = approval_spec.clone();
    source_changed.source = second;
    let mut future = approval_spec;
    future.generation = 2;
    for candidate in [consumer_changed, swapped, source_changed, future] {
        assert_hidden(confirm_with(&fixture, &actor, &candidate, REQUIRED).await);
        assert_eq!(approval_row(&fixture).await.as_ref(), Some(&saved));
    }
}

#[tokio::test]
async fn approval_is_isolated_to_its_household() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let saved = approval_row(&fixture).await.unwrap();

    let other = household(&fixture.house.db, "other").await;
    let mut foreign = household_tx(&fixture.house.db, other).await;
    let rls = sqlx::query_scalar(RLS);
    let isolated: bool = rls.fetch_one(foreign.conn()).await.unwrap();
    assert!(isolated);
    let denied =
        fixture
            .store
            .confirm_comparison_in(&mut foreign, &actor, &approval_spec, REQUIRED);
    assert_hidden(denied.await);
    foreign.rollback().await.unwrap();
    assert_eq!(approval_row(&fixture).await.as_ref(), Some(&saved));
}

#[tokio::test]
async fn approval_cannot_move_to_another_generation() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let saved = approval_row(&fixture).await.unwrap();

    let second = fixture.second_row().await;
    let store = &fixture.store;
    let bob = &fixture.house.bob;
    let rebind = store.bind_comparison(bob, &second, fixture.binding, 2, PANTRY);
    rebind.await.unwrap();
    assert!(approval_row(&fixture).await.is_none());
    assert_hidden(confirm_with(&fixture, &actor, &approval_spec, REQUIRED).await);

    let mut moved = approval_spec.clone();
    moved.generation = 2;
    moved.source = second;
    confirm_with(&fixture, &actor, &moved, REQUIRED)
        .await
        .unwrap();
    let moved_row = approval_row(&fixture).await.unwrap();
    assert_ne!(approval_id(&moved_row), approval_id(&saved));
    let disable = store.disable_comparison(bob, fixture.binding, 2, PANTRY);
    disable.await.unwrap();
    assert!(approval_row(&fixture).await.is_none());
    assert_hidden(confirm_with(&fixture, &actor, &moved, REQUIRED).await);

    let restored = store.bind_comparison(bob, &approval_spec.source, fixture.binding, 3, PANTRY);
    restored.await.unwrap();
    let mut again = approval_spec.clone();
    again.generation = 3;
    assert!(approval_row(&fixture).await.is_none());
    confirm_with(&fixture, &actor, &again, REQUIRED)
        .await
        .unwrap();
    let owner = &fixture.house.admin;
    let row = approval_spec.source.row.uuid();
    let deleted = store.delete(owner, None, fixture.table, row, 1);
    deleted.await.unwrap();
    assert!(approval_row(&fixture).await.is_none());
    assert_hidden(confirm_with(&fixture, &actor, &again, REQUIRED).await);
}

#[tokio::test]
async fn revoked_grant_purges_approval_and_fresh_confirmation_is_distinct() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let old_id = approval_id(&approval_row(&fixture).await.unwrap());

    assert_eq!(grant(&fixture, 5, None).await, 6);
    assert!(approval_row(&fixture).await.is_none());
    assert_hidden(confirm_with(&fixture, &actor, &approval_spec, REQUIRED).await);
    assert_eq!(grant(&fixture, 6, Some(Role::Reader)).await, 7);
    assert!(approval_row(&fixture).await.is_none());
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let fresh = approval_row(&fixture).await.unwrap();
    assert_ne!(approval_id(&fresh), old_id);
    assert_scope_ceiling(&fresh);
}

#[tokio::test]
async fn fresh_approval_does_not_revive_earlier_receipts() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let old_id = approval_id(&approval_row(&fixture).await.unwrap());
    let row = fixture.source.row.uuid();
    let stock = fixture.source.stock.uuid();
    let revision = fixture.patch(row, 1, edit(stock, "2")).await;
    assert_eq!(receipt_approvals(&fixture).await, vec![Some(old_id)]);

    assert_eq!(grant(&fixture, 5, None).await, 6);
    assert!(approval_row(&fixture).await.is_none());
    let revision = fixture.patch(row, revision, edit(stock, "4")).await;
    let revision = fixture.patch(row, revision, edit(stock, "2")).await;
    assert_eq!(receipt_approvals(&fixture).await, vec![Some(old_id), None]);

    assert_eq!(grant(&fixture, 6, Some(Role::Reader)).await, 7);
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let fresh = approval_row(&fixture).await.unwrap();
    let fresh_id = approval_id(&fresh);
    assert_ne!(fresh_id, old_id);
    assert_eq!(receipt_approvals(&fixture).await, vec![Some(old_id), None]);
    let revision = fixture.patch(row, revision, edit(stock, "4")).await;
    fixture.patch(row, revision, edit(stock, "2")).await;
    assert_eq!(
        receipt_approvals(&fixture).await,
        vec![Some(old_id), None, Some(fresh_id)]
    );
}

#[tokio::test]
async fn reader_rejoin_purges_grant_and_requires_regrant_before_fresh_approval() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let old_id = approval_id(&approval_row(&fixture).await.unwrap());

    leave_and_rejoin(&fixture, &fixture.house.bob).await;
    assert!(approval_row(&fixture).await.is_none());
    let grants = fixture
        .store
        .grants(&fixture.house.admin, fixture.table)
        .await
        .unwrap();
    assert_eq!(grants, Vec::<Grant>::new());
    assert_hidden(confirm_with(&fixture, &actor, &approval_spec, REQUIRED).await);
    assert!(approval_row(&fixture).await.is_none());

    assert_eq!(grant(&fixture, 5, Some(Role::Reader)).await, 6);
    assert!(approval_row(&fixture).await.is_none());
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let fresh = approval_row(&fixture).await.unwrap();
    assert_ne!(approval_id(&fresh), old_id);
    assert_scope_ceiling(&fresh);
}

#[tokio::test]
async fn expired_reader_grant_denies_confirmation_waiting_on_collection_lock() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);

    let mut blocker = fixture.house.tx().await;
    let lock = sqlx::query(
        "SELECT id FROM core.record_collections WHERE module = 'tables' AND id = $1 FOR UPDATE",
    );
    lock.bind(fixture.table)
        .execute(blocker.conn())
        .await
        .unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(blocker.conn())
        .await
        .unwrap();

    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let pending = {
        let fixture = fixture.clone();
        tokio::spawn(async move {
            let mut tx = fixture.house.tx().await;
            let started: String = sqlx::query_scalar("SELECT now()::text")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            started_tx.send(started).unwrap();
            let result = fixture
                .store
                .confirm_comparison_in(&mut tx, &actor, &approval_spec, REQUIRED)
                .await;
            if result.is_ok() {
                tx.commit().await.unwrap();
            } else {
                tx.rollback().await.unwrap();
            }
            result
        })
    };
    let started: String = started_rx.await.unwrap();
    wait_until_blocked(blocker.conn(), pid, 1).await;

    let expiry: String = sqlx::query_scalar(
        "UPDATE core.authz_tuples
         SET expires_at = $4::timestamptz + interval '1 millisecond'
         WHERE household_id = $1 AND object_type = 'tables/collection'
           AND object_id = $2 AND relation = 'reader'
           AND subject_type = 'core/account' AND subject_id = $3
         RETURNING expires_at::text",
    )
    .bind(fixture.house.home)
    .bind(fixture.table)
    .bind(fixture.house.bob.account_id().unwrap())
    .bind(&started)
    .fetch_one(blocker.conn())
    .await
    .unwrap();
    loop {
        let passed: bool = sqlx::query_scalar("SELECT clock_timestamp() > $1::timestamptz")
            .bind(&expiry)
            .fetch_one(blocker.conn())
            .await
            .unwrap();
        if passed {
            break;
        }
        tokio::task::yield_now().await;
    }
    blocker.commit().await.unwrap();

    assert_hidden(released(pending).await);
    assert!(approval_row(&fixture).await.is_none());
}

#[tokio::test]
async fn owner_rejoin_restores_access_without_reviving_old_approval() {
    let fixture = ready_owner().await;
    let actor = scoped(&fixture.house.admin, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let old_id = approval_id(&approval_row(&fixture).await.unwrap());

    leave_and_rejoin(&fixture, &fixture.house.admin).await;
    assert!(approval_row(&fixture).await.is_none());
    fixture
        .store
        .check_comparison(&fixture.house.admin, &fixture.source)
        .await
        .unwrap();
    assert!(approval_row(&fixture).await.is_none());

    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let fresh = approval_row(&fixture).await.unwrap();
    assert_ne!(approval_id(&fresh), old_id);
    assert_scope_ceiling(&fresh);
}

#[tokio::test]
async fn expired_reader_grant_denies_idempotent_confirmation_waiting_on_approval_lock() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    let approval_spec = approval(&fixture, 1);
    confirm_with(&fixture, &actor, &approval_spec, REQUIRED)
        .await
        .unwrap();
    let saved = approval_row(&fixture).await.unwrap();
    let tuple_id = Uuid::parse_str(saved["tuple_id"].as_str().unwrap()).unwrap();

    let expiry: String = {
        let mut expiry_tx = fixture.house.tx().await;
        let expiry: String = sqlx::query_scalar(
            "UPDATE core.authz_tuples
             SET expires_at = clock_timestamp() + interval '2 seconds'
             WHERE household_id = $1 AND id = $2
             RETURNING expires_at::text",
        )
        .bind(fixture.house.home)
        .bind(tuple_id)
        .fetch_one(expiry_tx.conn())
        .await
        .unwrap();
        expiry_tx.commit().await.unwrap();
        expiry
    };

    let mut blocker = fixture.house.tx().await;
    let lock = sqlx::query(
        "SELECT binding_id FROM core.record_approvals
         WHERE household_id = $1 AND binding_id = $2 FOR UPDATE",
    );
    lock.bind(fixture.house.home)
        .bind(fixture.binding)
        .execute(blocker.conn())
        .await
        .unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(blocker.conn())
        .await
        .unwrap();

    let pending = {
        let fixture = fixture.clone();
        tokio::spawn(async move { confirm_with(&fixture, &actor, &approval_spec, REQUIRED).await })
    };
    wait_until_blocked(blocker.conn(), pid, 1).await;
    let remaining = sqlx::query(
        "SELECT pg_sleep(GREATEST(0, EXTRACT(EPOCH FROM ($1::timestamptz - clock_timestamp()))) + 0.05)",
    );
    remaining
        .bind(&expiry)
        .execute(blocker.conn())
        .await
        .unwrap();
    blocker.commit().await.unwrap();

    assert_hidden(released(pending).await);
    assert_eq!(approval_row(&fixture).await.as_ref(), Some(&saved));
}

#[tokio::test]
async fn approval_grant_trigger_denial_is_hidden() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    admin_exec(
        &fixture,
        &[
            "CREATE FUNCTION core.test_lapse_approval_grant() RETURNS trigger
             LANGUAGE plpgsql SECURITY DEFINER AS $$
             BEGIN
               DELETE FROM core.authz_tuples
                WHERE household_id = NEW.household_id AND id = NEW.tuple_id
                  AND object_type = NEW.module || '/collection'
                  AND object_id = NEW.collection_id
                  AND relation IN ('reader', 'editor')
                  AND subject_type = 'core/account' AND subject_id = NEW.creator_id
                  AND subject_relation IS NULL;
               RETURN NEW;
             END $$",
            "CREATE TRIGGER approval_grant_lapses BEFORE INSERT ON core.record_approvals
             FOR EACH ROW EXECUTE FUNCTION core.test_lapse_approval_grant()",
        ],
    )
    .await;

    assert_hidden(confirm_with(&fixture, &actor, &approval(&fixture, 1), REQUIRED).await);
    assert!(approval_row(&fixture).await.is_none());
    assert_eq!(
        fixture
            .store
            .grants(&fixture.house.admin, fixture.table)
            .await
            .unwrap(),
        vec![Grant {
            account_id: fixture.house.bob.account_id().unwrap(),
            role: Role::Reader,
        }]
    );
}

#[tokio::test]
async fn other_approval_trigger_denials_stay_internal() {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, &["tasks:write"]);
    admin_exec(
        &fixture,
        &[
            "CREATE FUNCTION core.test_refuse_owner_approval() RETURNS trigger
             LANGUAGE plpgsql AS $$
             BEGIN
               RAISE EXCEPTION USING ERRCODE = 'P0001',
                 MESSAGE = 'owner approval cannot name a grant tuple';
             END $$",
            "CREATE TRIGGER test_refuse_owner_approval BEFORE INSERT ON core.record_approvals
             FOR EACH ROW EXECUTE FUNCTION core.test_refuse_owner_approval()",
        ],
    )
    .await;

    let error = confirm_with(&fixture, &actor, &approval(&fixture, 1), REQUIRED)
        .await
        .unwrap_err();
    assert_eq!(
        (error.type_uri(), error.status()),
        (
            CoreProblem::Internal.type_uri(),
            http::StatusCode::INTERNAL_SERVER_ERROR
        )
    );
    assert!(approval_row(&fixture).await.is_none());
}

mod handoff;
mod matched_delivery;
