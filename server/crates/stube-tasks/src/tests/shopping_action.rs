//! Regression tests for the Tasks shopping action (household-workflows task 2.1).
//!
//! They run the service entry `shopping_action::execute(ctx, actor, execution_key, input)`
//! and the action handler registered through the Tasks SDK contributions. The entry returns
//! the receipt's item ID, runs under the actor's principal, rechecks live membership and
//! destination on every execution and replay, and commits one item with one household-scoped
//! receipt per execution key.

use super::chores::member;
use super::*;
use crate::{Store, deletions::Kind, lists};
use std::sync::Mutex;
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
}

impl RecordingSearch {
    fn indexed(&self) -> Vec<GlobalId> {
        self.indexed.lock().unwrap().clone()
    }
}

impl Search for RecordingSearch {
    fn index<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        doc: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        self.indexed.lock().unwrap().push(doc.id);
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
    let handler = contributions
        .get::<Box<dyn ActionHandler>>()
        .find_map(|(_, handler)| (handler.descriptor().action == ACTION).then_some(handler))
        .expect("tasks contributes the shopping action");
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
    let share = |subject| {
        let object = ObjectRef::new("tasks/added", list);
        [TupleWrite::permanent(TupleKey::new(
            object, "editor", subject,
        ))]
    };
    let grant = async |subject| {
        let mut tx = ctx.begin(&a).await.unwrap();
        let authz = ctx.authz().unwrap();
        authz
            .write(&mut tx, owner, &share(subject), &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    let refused = async |who: &Principal, status, kind| {
        let error = purchase(&ctx, who, "run-1", list, "Milk").await;
        assert_problem(&error.unwrap_err(), status, kind);
    };

    let account = editor.account_id().unwrap().uuid();
    grant(SubjectRef::new("core/account", account)).await;
    refused(owner, 403, "urn:stube:problem:forbidden").await;
    refused(editor, 403, "urn:stube:problem:forbidden").await;
    refused(other, 404, "urn:stube:problem:not-found").await;

    let home = SubjectRef::new("core/household", a.household().uuid());
    grant(home.with_relation("edit")).await;
    refused(other, 403, "urn:stube:problem:forbidden").await;
    assert_eq!(counts(&ctx, &a).await, (0, 0));
}
