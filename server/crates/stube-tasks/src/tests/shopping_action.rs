//! Regression tests for the Tasks shopping action (household-workflows task 2.1).
//!
//! They run the service entry `shopping_action::execute(ctx, actor, execution_key, input)`
//! and the action handler registered through the Tasks SDK contributions. The entry returns
//! the receipt's item ID, runs under the actor's principal, rechecks live membership and
//! destination on every execution and replay, and commits one item with one household-scoped
//! receipt per execution key.

use super::access::{in_time, waiting};
use super::chores::member;
use super::*;
use crate::{Store, deletions::Kind, lists, store::Hold};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use stube_sdk::{
    AllContributions, ContributionError, ContributionValidator, HouseholdTx, ModulesConfig,
    Registry, Validators,
    actions::{ActionCall, ActionError, ActionHandler},
    authz::{SubjectRef, TupleKey, TupleWrite},
    contributions::collect,
    mcp::ToolSpec,
    search::{IndexDocument, Search, SearchError, SearchPage, SearchQuery},
    web::WebBundle,
};

const ACTION: &str = "tasks.add-shopping-item";

struct Accept;

impl ContributionValidator for Accept {
    fn validate(&self, _all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        Ok(())
    }
}

pub(super) fn tasks_contributions() -> AllContributions {
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    validators.register::<ToolSpec>(Box::new(Accept)).unwrap();
    validators.register::<WebBundle>(Box::new(Accept)).unwrap();
    validators
        .register::<stube_sdk::authz::AuthzTypeDef>(Box::new(Accept))
        .unwrap();
    let mut registry = Registry::default();
    for &capability in Capability::KNOWN {
        registry.provide(capability);
    }
    registry.register(Box::new(Tasks::default())).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    collect(&order, &validators).unwrap().contributions
}

async fn create_list(ctx: &ModuleCtx, actor: &Principal, name: &str) -> Uuid {
    create_list_of(ctx, actor, name, None).await
}

async fn create_added_list(ctx: &ModuleCtx, actor: &Principal, name: &str) -> Uuid {
    create_list_of(ctx, actor, name, Some("added")).await
}

async fn create_list_of(
    ctx: &ModuleCtx,
    actor: &Principal,
    name: &str,
    kind: Option<&str>,
) -> Uuid {
    let mut store = Store::open(ctx, actor).await.unwrap();
    let list = lists::create(ctx, actor, &mut store, name, kind)
        .await
        .unwrap();
    store.into_transaction().commit().await.unwrap();
    list.id
}

async fn delete_list(ctx: &ModuleCtx, actor: &Principal, id: Uuid, revision: i64) {
    let mut store = Store::open(ctx, actor).await.unwrap();
    lists::delete(ctx, actor, &mut store, id, revision)
        .await
        .unwrap();
    store.into_transaction().commit().await.unwrap();
}

async fn delete_item(ctx: &ModuleCtx, actor: &Principal, id: Uuid, revision: i64) {
    let mut store = Store::open(ctx, actor).await.unwrap();
    crate::deletions::delete(ctx, &mut store, (Kind::Item, id), revision)
        .await
        .unwrap();
    store.into_transaction().commit().await.unwrap();
}

fn action_input(list: Uuid, label: &str) -> Value {
    json!({
        "list_id": GlobalId::from_parts("tasks", "list", list).unwrap().to_string(),
        "label": label,
    })
}

async fn purchase(
    ctx: &ModuleCtx,
    actor: &Principal,
    key: &str,
    list: Uuid,
    label: &str,
) -> Result<Uuid, Problem> {
    let input = action_input(list, label);
    crate::shopping_action::execute(ctx, actor, key, &input).await
}

fn shopping_handler(all: &AllContributions) -> &Box<dyn ActionHandler> {
    all.get::<Box<dyn ActionHandler>>()
        .find_map(|(_, handler)| (handler.descriptor().action == ACTION).then_some(handler))
        .expect("tasks contributes the shopping action")
}

async fn bound_call(
    ctx: &ModuleCtx,
    actor: &Principal,
    key: &str,
    input: Value,
) -> (ActionCall, Uuid) {
    let parent = Uuid::now_v7();
    let scope = TxScope::for_job(actor.household_id().unwrap(), "workflows.purchase");
    let mut tx = ctx.begin(&scope).await.unwrap();
    tx.set_automation_parent(Some(parent));
    let marker = Uuid::now_v7().to_string();
    sqlx::query("SELECT set_config('stube.test.action_marker', $1, true)")
        .bind(marker)
        .execute(tx.conn())
        .await
        .unwrap();
    let call = ActionCall::new(actor.clone(), key, ACTION, input)
        .unwrap()
        .with_transaction(tx)
        .unwrap();
    (call, parent)
}

async fn assert_transaction_taken(call: &ActionCall) {
    match call.take_transaction() {
        Err(ActionError::Forbidden) => {}
        Ok(Some(mut tx)) => {
            tx.rollback().await.unwrap();
            panic!("the handler left the supplied transaction untouched");
        }
        other => panic!("unexpected transaction state: {other:?}"),
    }
}

async fn require_action_marker(db: &TestDb) {
    let mut tx = db.db().instance_tx().await.unwrap();
    for statement in [
        "CREATE FUNCTION m_tasks.require_action_marker() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF coalesce(current_setting('stube.test.action_marker', true), '') = '' THEN RAISE EXCEPTION 'write outside the supplied action transaction'; END IF; RETURN NEW; END $$",
        "CREATE TRIGGER require_action_marker_item BEFORE INSERT ON m_tasks.shopping_items FOR EACH ROW EXECUTE FUNCTION m_tasks.require_action_marker()",
        "CREATE TRIGGER require_action_marker_receipt BEFORE INSERT ON m_tasks.action_receipts FOR EACH ROW EXECUTE FUNCTION m_tasks.require_action_marker()",
    ] {
        sqlx::query(statement).execute(tx.conn()).await.unwrap();
    }
    tx.commit().await.unwrap();
}

async fn share_added(
    ctx: &ModuleCtx,
    home: &TxScope,
    owner: &Principal,
    list: Uuid,
    subject: SubjectRef,
    relation: &str,
) {
    let mut tx = ctx.begin(home).await.unwrap();
    let key = TupleKey::new(ObjectRef::new("tasks/added", list), relation, subject);
    let grant = [TupleWrite::permanent(key)];
    ctx.authz()
        .unwrap()
        .write(&mut tx, owner, &grant, &[])
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn assert_problem(error: &Problem, status: u16, type_uri: &str) {
    assert_eq!(error.status().as_u16(), status);
    assert_eq!(error.type_uri(), type_uri);
}

async fn counts(ctx: &ModuleCtx, scope: &TxScope) -> (i64, i64) {
    let mut tx = ctx.begin(scope).await.unwrap();
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM shopping_items WHERE deleted_at IS NULL),
                (SELECT count(*) FROM action_receipts)",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    counts
}

#[tokio::test]
async fn shopping_action_rechecks_member_and_list() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let alex = member(&db, &a, "member").await;
    let actor = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(alex).unwrap());
    let trip = create_list(&ctx, &actor, "Trip").await;

    // The owner's private list is not a workflow destination either.
    let store = Store::open(&ctx, &actor).await.unwrap();
    let private = store.private.unwrap();
    store.into_transaction().commit().await.unwrap();
    assert_problem(
        &purchase(&ctx, &actor, "private-1", private, "Milk")
            .await
            .unwrap_err(),
        403,
        "urn:stube:problem:forbidden",
    );
    let added = create_added_list(&ctx, &actor, "Personal").await;
    assert_problem(
        &purchase(&ctx, &actor, "added-1", added, "Milk")
            .await
            .unwrap_err(),
        403,
        "urn:stube:problem:forbidden",
    );
    assert_eq!(counts(&ctx, &a).await, (0, 0));

    let first = purchase(&ctx, &actor, "run-1", trip, "Milk").await.unwrap();
    let mut tx = ctx.begin(&a).await.unwrap();
    let row: (String, bool, Option<Uuid>) = sqlx::query_as(
        "SELECT label, checked, list_id FROM shopping_items WHERE id=$1 AND deleted_at IS NULL",
    )
    .bind(first)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(row, ("Milk".to_owned(), false, Some(trip)));
    assert_eq!(counts(&ctx, &a).await, (1, 1));

    // Reusing the key for another authorized list or current household member conflicts.
    let other = create_list(&ctx, &actor, "Other").await;
    assert_problem(
        &purchase(&ctx, &actor, "run-1", other, "Milk")
            .await
            .unwrap_err(),
        409,
        "urn:stube:problem:conflict",
    );
    let sam = member(&db, &a, "member").await;
    let neighbor = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(sam).unwrap());
    assert_problem(
        &purchase(&ctx, &neighbor, "run-1", trip, "Milk")
            .await
            .unwrap_err(),
        409,
        "urn:stube:problem:conflict",
    );
    assert_eq!(counts(&ctx, &a).await, (1, 1));

    let old = create_list(&ctx, &actor, "Old").await;
    let doomed = purchase(&ctx, &actor, "run-3", old, "Eggs").await.unwrap();
    delete_item(&ctx, &actor, doomed, 0).await;
    delete_list(&ctx, &actor, old, 0).await;

    // A deleted list refuses both a fresh execution and a stored key's replay.
    for key in ["run-3", "run-4"] {
        assert_problem(
            &purchase(&ctx, &actor, key, old, "Eggs").await.unwrap_err(),
            404,
            "urn:stube:problem:not-found",
        );
    }
    assert_eq!(counts(&ctx, &a).await, (1, 2));

    // Demoted in the membership table while the bound principal still says member.
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(a.household())
        .bind(alex)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for key in ["run-1", "run-2"] {
        assert_problem(
            &purchase(&ctx, &actor, key, trip, "Milk").await.unwrap_err(),
            403,
            "urn:stube:problem:forbidden",
        );
    }
    assert_eq!(counts(&ctx, &a).await, (1, 2));

    // Removed from the membership table while the bound principal still says member.
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2")
        .bind(a.household())
        .bind(alex)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for key in ["run-1", "run-5"] {
        assert_problem(
            &purchase(&ctx, &actor, key, trip, "Milk").await.unwrap_err(),
            403,
            "urn:stube:problem:forbidden",
        );
    }
    assert_eq!(counts(&ctx, &a).await, (1, 2));
}

#[tokio::test]
async fn foreign_action_denied() {
    let (db, a, b) = fixture().await;
    let ctx = context(&db);
    let actor_a = shopper(&a, Role::Member)
        .with_account_id(AccountId::from_uuid(member(&db, &a, "member").await).unwrap());
    let actor_b = shopper(&b, Role::Member)
        .with_account_id(AccountId::from_uuid(member(&db, &b, "member").await).unwrap());
    let list_a = create_list(&ctx, &actor_a, "A list").await;
    let list_b = create_list(&ctx, &actor_b, "B list").await;

    // Another household's list is hidden exactly like an unknown one.
    for (actor, list) in [(&actor_a, list_b), (&actor_b, list_a)] {
        assert_problem(
            &purchase(&ctx, actor, "cross-1", list, "Milk")
                .await
                .unwrap_err(),
            404,
            "urn:stube:problem:not-found",
        );
    }
    assert_eq!(counts(&ctx, &a).await, (0, 0));
    assert_eq!(counts(&ctx, &b).await, (0, 0));

    let guest = shopper(&a, Role::Guest)
        .with_account_id(AccountId::from_uuid(member(&db, &a, "guest").await).unwrap());
    assert_problem(
        &purchase(&ctx, &guest, "guest-1", list_a, "Milk")
            .await
            .unwrap_err(),
        403,
        "urn:stube:problem:forbidden",
    );

    // The same execution key in two households is two independent receipts.
    let on_a = purchase(&ctx, &actor_a, "shared-key", list_a, "Milk")
        .await
        .unwrap();
    let on_b = purchase(&ctx, &actor_b, "shared-key", list_b, "Bread")
        .await
        .unwrap();
    assert_ne!(on_a, on_b);
    assert_eq!(counts(&ctx, &a).await, (1, 1));
    assert_eq!(counts(&ctx, &b).await, (1, 1));

    let mut tx = ctx.begin(&a).await.unwrap();
    default_purge(&mut tx, "tasks").await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(counts(&ctx, &a).await, (0, 0));
    assert_eq!(counts(&ctx, &b).await, (1, 1));
}

#[tokio::test]
async fn lost_ack_after_purchase_never_readds() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let actor = shopper(&a, Role::Member)
        .with_account_id(AccountId::from_uuid(member(&db, &a, "member").await).unwrap());
    let list = create_list(&ctx, &actor, "Pantry").await;
    let first = purchase(&ctx, &actor, "run-ack", list, "Rice")
        .await
        .unwrap();

    // The item and receipt committed, the acknowledgement was lost, and the item is gone.
    delete_item(&ctx, &actor, first, 0).await;
    let mut tx = ctx.begin(&a).await.unwrap();
    let removed = sqlx::query("DELETE FROM shopping_items WHERE id=$1")
        .bind(first)
        .execute(tx.conn())
        .await
        .unwrap()
        .rows_affected();
    tx.commit().await.unwrap();
    assert_eq!(removed, 1);
    assert_eq!(counts(&ctx, &a).await, (0, 1));

    // Replaying the execution key returns the stored item ID and inserts nothing.
    let replay = purchase(&ctx, &actor, "run-ack", list, "Rice")
        .await
        .unwrap();
    assert_eq!(replay, first);
    assert_eq!(counts(&ctx, &a).await, (0, 1));

    // A fresh key is a new purchase.
    let fresh = purchase(&ctx, &actor, "run-new", list, "Rice")
        .await
        .unwrap();
    assert_ne!(fresh, first);
    assert_eq!(counts(&ctx, &a).await, (1, 2));

    // Concurrent identical delivery yields one item and one receipt.
    let (one, two) = tokio::join!(
        purchase(&ctx, &actor, "run-both", list, "Bread"),
        purchase(&ctx, &actor, "run-both", list, "Bread"),
    );
    let (one, two) = (one.unwrap(), two.unwrap());
    assert_eq!(one, two);
    assert_eq!(counts(&ctx, &a).await, (2, 3));
}

#[derive(Default)]
struct RecordingSearch {
    indexed: Mutex<Vec<GlobalId>>,
    parents: Mutex<Vec<Option<Uuid>>>,
    fail: AtomicBool,
}

impl RecordingSearch {
    fn indexed(&self) -> Vec<GlobalId> {
        self.indexed.lock().unwrap().clone()
    }

    fn parents(&self) -> Vec<Option<Uuid>> {
        self.parents.lock().unwrap().clone()
    }

    fn fail(&self, fail: bool) {
        self.fail.store(fail, Ordering::SeqCst);
    }
}

impl Search for RecordingSearch {
    fn index<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        doc: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        self.indexed.lock().unwrap().push(doc.id);
        self.parents.lock().unwrap().push(tx.automation_parent());
        if self.fail.load(Ordering::SeqCst) {
            return Box::pin(async { Err(SearchError::Storage("test".to_owned())) });
        }
        Box::pin(async { Ok(()) })
    }

    fn remove<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a GlobalId,
        _: i64,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(async { Ok(()) })
    }

    fn query<'a>(
        &'a self,
        _: &'a Principal,
        _: SearchQuery,
    ) -> BoxFuture<'a, Result<SearchPage, Problem>> {
        Box::pin(async { Ok(SearchPage::new(Vec::new(), None, Vec::new(), true)) })
    }
}

#[tokio::test]
async fn shopping_action_indexes_once() {
    let (db, a, _) = fixture().await;
    let search = Arc::new(RecordingSearch::default());
    let ctx = context_with_search(&db, search.clone());
    let actor = shopper(&a, Role::Member)
        .with_account_id(AccountId::from_uuid(member(&db, &a, "member").await).unwrap());
    let list = create_list(&ctx, &actor, "Pantry").await;

    let guest = shopper(&a, Role::Guest)
        .with_account_id(AccountId::from_uuid(member(&db, &a, "guest").await).unwrap());
    assert_problem(
        &purchase(&ctx, &guest, "denied", list, "Rice")
            .await
            .unwrap_err(),
        403,
        "urn:stube:problem:forbidden",
    );
    assert_eq!(search.indexed(), Vec::<GlobalId>::new());

    let first = purchase(&ctx, &actor, "run-once", list, "Rice")
        .await
        .unwrap();
    let expected = GlobalId::from_parts("tasks", "item", first).unwrap();
    assert_eq!(search.indexed().as_slice(), std::slice::from_ref(&expected));

    let replay = purchase(&ctx, &actor, "run-once", list, "Rice")
        .await
        .unwrap();
    assert_eq!(replay, first);
    assert_eq!(search.indexed(), [expected]);
    assert_eq!(counts(&ctx, &a).await, (1, 1));
}

#[tokio::test]
async fn registered_handler_checks_scope_and_returns_global_item_id() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let account = member(&db, &a, "member").await;
    let actor = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(account).unwrap());
    let list = create_list(&ctx, &actor, "Pantry").await;
    let contributions = tasks_contributions();
    let handler = shopping_handler(&contributions);
    let input = action_input(list, "Rice");

    let read_only = Principal::mint(
        PrincipalKind::User,
        Jti::new("shopping"),
        ["tasks:read"].into_iter().collect(),
    )
    .with_account_id(AccountId::from_uuid(account).unwrap())
    .with_household_id(a.household())
    .with_membership_role(Role::Member);
    let denied = ActionCall::new(read_only, "run-scope", ACTION, input.clone()).unwrap();
    assert_eq!(
        handler.invoke(&ctx, &denied).await.unwrap_err(),
        ActionError::Forbidden
    );
    assert_eq!(counts(&ctx, &a).await, (0, 0));

    let call = ActionCall::new(actor, "run-global", ACTION, input).unwrap();
    let result = handler.invoke(&ctx, &call).await.unwrap();
    let value: Value = serde_json::from_str(&result).unwrap();
    let mut tx = ctx.begin(&a).await.unwrap();
    let rows: Vec<(Uuid, String, bool, Option<Uuid>)> = sqlx::query_as(
        "SELECT id,label,checked,list_id FROM shopping_items WHERE deleted_at IS NULL",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rows.len(), 1);
    let (id, label, checked, destination) = &rows[0];
    assert_eq!(label, "Rice");
    assert!(!*checked);
    assert_eq!(*destination, Some(list));
    assert_eq!(
        value,
        json!({"item_id": GlobalId::from_parts("tasks", "item", *id).unwrap()})
    );
    assert_eq!(counts(&ctx, &a).await, (1, 1));
}

/// A list for some people is no destination, neither for its owner nor for who can change it.
#[tokio::test]
async fn shopping_action_refuses_a_shared_list() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let mut people = Vec::new();
    for _ in 0..3 {
        let id = member(&db, &a, "member").await;
        people.push(shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(id).unwrap()));
    }
    let [owner, editor, other] = &people[..] else {
        unreachable!()
    };
    let list = create_added_list(&ctx, owner, "Move house").await;
    let refused = async |who: &Principal, status, kind| {
        let error = purchase(&ctx, who, "run-1", list, "Milk").await;
        assert_problem(&error.unwrap_err(), status, kind);
    };

    let account = editor.account_id().unwrap().uuid();
    let editor_subject = SubjectRef::new("core/account", account);
    share_added(&ctx, &a, owner, list, editor_subject, "editor").await;
    refused(owner, 403, "urn:stube:problem:forbidden").await;
    refused(editor, 403, "urn:stube:problem:forbidden").await;
    refused(other, 404, "urn:stube:problem:not-found").await;

    let home = SubjectRef::new("core/household", a.household().uuid());
    share_added(&ctx, &a, owner, list, home.with_relation("edit"), "editor").await;
    refused(other, 403, "urn:stube:problem:forbidden").await;

    // A list whose owner left and someone else took over stays personal.
    let mut tx = ctx.begin(&a).await.unwrap();
    sqlx::query("UPDATE lists SET account_id=NULL WHERE id=$1")
        .bind(list)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut store = Store::holding(&ctx, editor, Hold::Alone).await.unwrap();
    lists::take_over(&ctx, editor, &mut store, list)
        .await
        .unwrap();
    store.into_transaction().commit().await.unwrap();
    refused(editor, 403, "urn:stube:problem:forbidden").await;
    assert_eq!(counts(&ctx, &a).await, (0, 0));
}

#[tokio::test]
async fn shopping_action_preserves_parent() {
    let (db, a, _) = fixture().await;
    require_action_marker(&db).await;
    let search = Arc::new(RecordingSearch::default());
    let ctx = context_with_search(&db, search.clone());
    let account = member(&db, &a, "member").await;
    let actor = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(account).unwrap());
    let list = create_list(&ctx, &actor, "Pantry").await;

    let contributions = tasks_contributions();
    let handler = shopping_handler(&contributions);
    let (call, parent) = bound_call(&ctx, &actor, "run-parent", action_input(list, "Rice")).await;
    let probe = call.clone();
    handler.invoke(&ctx, &call).await.unwrap();
    assert_transaction_taken(&probe).await;
    assert_eq!(
        handler.invoke(&ctx, &call).await.unwrap_err(),
        ActionError::Forbidden
    );

    let mut tx = ctx.begin(&a).await.unwrap();
    let rows: Vec<(Uuid, String, bool, Option<Uuid>)> = sqlx::query_as(
        "SELECT id,label,checked,list_id FROM shopping_items WHERE deleted_at IS NULL",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    let receipt: (Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT account_id,list_id,item_id FROM action_receipts
         WHERE household_id=$1 AND execution_key=$2",
    )
    .bind(a.household())
    .bind("run-parent")
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rows.len(), 1);
    let (id, label, checked, destination) = &rows[0];
    assert_eq!(
        (label.as_str(), *checked, *destination),
        ("Rice", false, Some(list))
    );
    assert_eq!(receipt, (account, list, *id));
    assert_eq!(search.indexed().len(), 1);
    assert_eq!(search.parents(), [Some(parent)]);

    // A failed search rolls back the item and leaves no receipt.
    search.fail(true);
    let (failed, failed_parent) =
        bound_call(&ctx, &actor, "run-fail", action_input(list, "Bread")).await;
    let failed_probe = failed.clone();
    assert_eq!(
        handler.invoke(&ctx, &failed).await.unwrap_err(),
        ActionError::Internal
    );
    assert_transaction_taken(&failed_probe).await;
    assert_eq!(search.indexed().len(), 2);
    assert_eq!(search.parents().last(), Some(&Some(failed_parent)));
    assert_eq!(counts(&ctx, &a).await, (1, 1));

    // Replaying a stored key after membership ends is still refused.
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(a.household())
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (replay, _) = bound_call(&ctx, &actor, "run-parent", action_input(list, "Rice")).await;
    let replay_probe = replay.clone();
    assert_eq!(
        handler.invoke(&ctx, &replay).await.unwrap_err(),
        ActionError::Forbidden
    );
    assert_transaction_taken(&replay_probe).await;
    assert_eq!(counts(&ctx, &a).await, (1, 1));
}

#[tokio::test]
async fn foreign_action_transaction_denied() {
    let (db, a, b) = fixture().await;
    let search = Arc::new(RecordingSearch::default());
    let ctx = context_with_search(&db, search.clone());
    let actor_a = shopper(&a, Role::Member)
        .with_account_id(AccountId::from_uuid(member(&db, &a, "member").await).unwrap());
    let actor_b = shopper(&b, Role::Member)
        .with_account_id(AccountId::from_uuid(member(&db, &b, "member").await).unwrap());
    let list_b = create_list(&ctx, &actor_b, "B").await;
    let contributions = tasks_contributions();
    let handler = shopping_handler(&contributions);

    let (call, _) = bound_call(&ctx, &actor_a, "cross-tx", action_input(list_b, "Milk")).await;
    let probe = call.clone();
    assert_eq!(
        handler.invoke(&ctx, &call).await.unwrap_err(),
        ActionError::NotFound
    );
    assert_transaction_taken(&probe).await;
    assert_eq!(
        handler.invoke(&ctx, &call).await.unwrap_err(),
        ActionError::Forbidden
    );
    assert_eq!(counts(&ctx, &a).await, (0, 0));
    assert_eq!(counts(&ctx, &b).await, (0, 0));
    assert!(search.indexed().is_empty());
}

#[tokio::test]
async fn viewer_cannot_add_shopping_item() {
    let (db, a, _) = fixture().await;
    let search = Arc::new(RecordingSearch::default());
    let ctx = context_with_search(&db, search.clone());
    let owner_id = member(&db, &a, "member").await;
    let viewer_id = member(&db, &a, "member").await;
    let owner = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(owner_id).unwrap());
    let viewer =
        shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(viewer_id).unwrap());
    let list = create_added_list(&ctx, &owner, "Club").await;
    let viewer_subject = SubjectRef::new("core/account", viewer_id);
    share_added(&ctx, &a, &owner, list, viewer_subject, "viewer").await;
    let contributions = tasks_contributions();
    let handler = shopping_handler(&contributions);

    let (call, _) = bound_call(&ctx, &viewer, "viewer-1", action_input(list, "Milk")).await;
    let probe = call.clone();
    assert_eq!(
        handler.invoke(&ctx, &call).await.unwrap_err(),
        ActionError::Forbidden
    );
    assert_transaction_taken(&probe).await;
    assert_eq!(counts(&ctx, &a).await, (0, 0));
    assert!(search.indexed().is_empty());
}

#[tokio::test]
async fn waiting_purchase_rechecks_revoked_access() {
    let (db, a, _) = fixture().await;
    let search = Arc::new(RecordingSearch::default());
    let ctx = context_with_search(&db, search.clone());
    let account = member(&db, &a, "member").await;
    let actor = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(account).unwrap());
    let list = create_list(&ctx, &actor, "Pantry").await;
    let contributions = tasks_contributions();
    let handler = shopping_handler(&contributions);
    let (call, _) = bound_call(&ctx, &actor, "run-wait", action_input(list, "Milk")).await;
    let probe = call.clone();

    let mut revoke = db.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2")
        .bind(a.household())
        .bind(account)
        .execute(revoke.conn())
        .await
        .unwrap();
    let (answer, ()) = in_time(Box::pin(async {
        tokio::join!(handler.invoke(&ctx, &call), async {
            waiting(&db, 1).await;
            revoke.commit().await.unwrap();
        })
    }))
    .await;
    assert_eq!(answer.unwrap_err(), ActionError::Forbidden);
    assert_transaction_taken(&probe).await;
    assert_eq!(counts(&ctx, &a).await, (0, 0));
    assert!(search.indexed().is_empty());
}
