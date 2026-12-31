//! A module checks, binds, confirms and disables its comparison through the host
//! (household-workflows D9, task 13b.1).
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "workflow_comparison/checks.rs"]
mod checks;
#[path = "common/fixture.rs"]
mod fixture;
#[path = "workflow_comparison/host_rules.rs"]
mod host_rules;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "workflow_comparison/setup.rs"]
mod setup;

use serde_json::{Value, json};
use stube_sdk::records::{
    ComparisonApproval, ComparisonApprovals, ComparisonCheck, ComparisonSource, Role,
};
use stube_sdk::{AccountId, CoreProblem, GlobalId, HouseholdId, Principal, Problem, Scopes};
use uuid::Uuid;

use fixture::{gid, principal};
use setup::{
    ACTION, CONSUMER, MAPPED_ACTION, PLAIN_CONSUMER, READ_SCOPE, RIVAL_CONSUMER, WRITE_SCOPE,
    World, approval_count, binding_count, binding_state, grant, input, insert_own_row, list,
    own_rows, table,
};

fn scoped(actor: &Principal, scopes: &[&str]) -> Principal {
    let scopes = Scopes::from_iter(scopes.iter().copied());
    actor.clone().with_scopes(scopes)
}

fn member(account: AccountId, household: HouseholdId, scopes: &[&str]) -> Principal {
    principal(account, household, scopes)
}

fn full(w: &World) -> Principal {
    member(w.f.account, w.f.home, &[READ_SCOPE, WRITE_SCOPE])
}

fn approval(
    rule: &GlobalId,
    binding: Uuid,
    source: &ComparisonSource,
    target: &GlobalId,
    body: Value,
) -> ComparisonApproval {
    ComparisonApproval {
        rule: rule.clone(),
        generation: 1,
        binding,
        consumer: CONSUMER.into(),
        source: source.clone(),
        action: ACTION.into(),
        target: target.clone(),
        input: body,
    }
}

fn check(source: &ComparisonSource, target: &GlobalId, body: Value) -> ComparisonCheck {
    ComparisonCheck {
        source: source.clone(),
        action: ACTION.into(),
        target: target.clone(),
        input: body,
    }
}

fn hidden(result: Result<(), Problem>) -> Value {
    let error = result.unwrap_err();
    assert_eq!(error.type_uri(), CoreProblem::NotFound.type_uri());
    assert_eq!(error.status(), 404);
    assert_eq!(error.detail(), None);
    serde_json::to_value(error).unwrap()
}

fn forbidden(result: Result<(), Problem>) {
    let error = result.unwrap_err();
    assert_eq!(error.type_uri(), CoreProblem::Forbidden.type_uri());
    assert_eq!(error.status(), 403);
}

fn invalid(result: Result<(), Problem>, secrets: &[String]) -> Value {
    let error = result.unwrap_err();
    assert_eq!(error.type_uri(), CoreProblem::Validation.type_uri());
    assert_eq!(error.status(), 400);
    let text = serde_json::to_string(&error).unwrap();
    for secret in secrets {
        assert!(!text.contains(secret), "value leaked in {text}");
    }
    serde_json::to_value(error).unwrap()
}

async fn checked(
    w: &World,
    approvals: &dyn ComparisonApprovals,
    actor: &Principal,
    source: &ComparisonSource,
    target: &GlobalId,
    body: Value,
) -> Result<(), Problem> {
    let mut tx = w.begin(actor).await;
    let result = approvals
        .check(actor, &mut tx, &check(source, target, body))
        .await;
    tx.rollback().await.unwrap();
    result
}

async fn checked_action(
    w: &World,
    approvals: &dyn ComparisonApprovals,
    actor: &Principal,
    source: &ComparisonSource,
    target: &GlobalId,
    action: &str,
    body: Value,
) -> Result<(), Problem> {
    let mut tx = w.begin(actor).await;
    let spec = ComparisonCheck {
        source: source.clone(),
        action: action.into(),
        target: target.clone(),
        input: body,
    };
    let result = approvals.check(actor, &mut tx, &spec).await;
    tx.rollback().await.unwrap();
    result
}

async fn confirmed(
    w: &World,
    approvals: &dyn ComparisonApprovals,
    actor: &Principal,
    spec: &ComparisonApproval,
) -> Result<(), Problem> {
    let mut tx = w.begin(actor).await;
    let result = approvals.confirm(actor, &mut tx, spec.clone()).await;
    tx.rollback().await.unwrap();
    result
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn confirm_after_bind_needs_no_other_connection() {
    let w = World::new_with_env(&[("STUBE_DATABASE__MAX_CONNECTIONS", "1")]).await;
    let actor = full(&w);
    let table = table(&w.pantry, "pantry", &actor, "Pantry").await;
    let list_a = list(&w.lists, w.f.home, w.f.account, "Groceries").await;
    let rule = gid("rules", "rule", Uuid::now_v7());
    let approvals = w.rules.comparison_approvals().unwrap();
    w.toggle("pantry", true);
    w.toggle("lists", true);

    let binding = Uuid::now_v7();
    let mut tx = w.begin(&actor).await;
    approvals
        .bind(&actor, &mut tx, &table.source, binding, 1, CONSUMER)
        .await
        .unwrap();
    let spec = approval(
        &rule,
        binding,
        &table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    );
    approvals.confirm(&actor, &mut tx, spec).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(approval_count(&w.f, binding).await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rule_and_binding_roll_back_together() {
    let w = World::new().await;
    let actor = full(&w);
    let table = table(&w.pantry, "pantry", &actor, "Pantry").await;
    let list_a = list(&w.lists, w.f.home, w.f.account, "Groceries").await;
    let rule = gid("rules", "rule", Uuid::now_v7());
    let approvals = w.rules.comparison_approvals().unwrap();

    let binding = Uuid::now_v7();
    let mut tx = w.begin(&actor).await;
    insert_own_row(&mut tx, Uuid::now_v7()).await;
    approvals
        .bind(&actor, &mut tx, &table.source, binding, 1, CONSUMER)
        .await
        .unwrap();
    let spec = approval(
        &rule,
        binding,
        &table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    );
    approvals.confirm(&actor, &mut tx, spec).await.unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(own_rows(&w.f).await, 0);
    assert_eq!(binding_count(&w.f, binding).await, 0);
    assert_eq!(approval_count(&w.f, binding).await, 0);

    let binding = Uuid::now_v7();
    let mut tx = w.begin(&actor).await;
    insert_own_row(&mut tx, Uuid::now_v7()).await;
    approvals
        .bind(&actor, &mut tx, &table.source, binding, 1, CONSUMER)
        .await
        .unwrap();
    let spec = approval(
        &rule,
        binding,
        &table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    );
    approvals.confirm(&actor, &mut tx, spec).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(own_rows(&w.f).await, 1);
    assert_eq!(binding_count(&w.f, binding).await, 1);
    assert_eq!(
        setup::approval_scopes(&w.f, binding).await,
        Some(vec![WRITE_SCOPE.to_owned()])
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn module_cannot_name_another_consumer() {
    let w = World::new().await;
    let actor = full(&w);
    let table = table(&w.pantry, "pantry", &actor, "Pantry").await;
    let list_a = list(&w.lists, w.f.home, w.f.account, "Groceries").await;
    let rule = gid("rules", "rule", Uuid::now_v7());
    let approvals = w.rules.comparison_approvals().unwrap();
    let live = Uuid::now_v7();
    let mut tx = w.begin(&actor).await;
    approvals
        .bind(&actor, &mut tx, &table.source, live, 1, CONSUMER)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut problems = Vec::new();
    for consumer in [RIVAL_CONSUMER, PLAIN_CONSUMER, "rules.missing"] {
        let binding = Uuid::now_v7();
        let mut tx = w.begin(&actor).await;
        let bind = approvals
            .bind(&actor, &mut tx, &table.source, binding, 1, consumer)
            .await;
        tx.rollback().await.unwrap();
        problems.push(hidden(bind));
        assert_eq!(binding_count(&w.f, binding).await, 0);

        let mut tx = w.begin(&actor).await;
        let disable = approvals.disable(&actor, &mut tx, live, 1, consumer).await;
        tx.rollback().await.unwrap();
        problems.push(hidden(disable));
        assert_eq!(
            binding_state(&w.f, live).await.unwrap().0,
            Some(table.source.collection.uuid())
        );

        let mut spec = approval(
            &rule,
            live,
            &table.source,
            &list_a,
            input(&list_a, "Oat milk"),
        );
        spec.consumer = consumer.into();
        problems.push(hidden(confirmed(&w, approvals, &actor, &spec).await));
        assert_eq!(approval_count(&w.f, live).await, 0);
    }

    let foreign_rule = gid("rivals", "rule", Uuid::now_v7());
    let spec = approval(
        &foreign_rule,
        live,
        &table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    );
    problems.push(hidden(confirmed(&w, approvals, &actor, &spec).await));
    assert_eq!(approval_count(&w.f, live).await, 0);

    let rival = w.rivals.comparison_approvals().unwrap();
    let rival_binding = Uuid::now_v7();
    let mut tx = World::begin_in(&w.rivals, &actor).await;
    rival
        .bind(
            &actor,
            &mut tx,
            &table.source,
            rival_binding,
            1,
            RIVAL_CONSUMER,
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let active = Some(table.source.collection.uuid());

    let mut tx = w.begin(&actor).await;
    let disable = approvals
        .disable(&actor, &mut tx, rival_binding, 1, RIVAL_CONSUMER)
        .await;
    tx.rollback().await.unwrap();
    problems.push(hidden(disable));
    assert_eq!(binding_state(&w.f, rival_binding).await.unwrap().0, active);

    let mut spoofed = approval(
        &rule,
        rival_binding,
        &table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    );
    spoofed.consumer = RIVAL_CONSUMER.into();
    problems.push(hidden(confirmed(&w, approvals, &actor, &spoofed).await));
    assert_eq!(approval_count(&w.f, rival_binding).await, 0);
    assert_eq!(binding_state(&w.f, rival_binding).await.unwrap().0, active);
    assert!(problems.windows(2).all(|pair| pair[0] == pair[1]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn input_cannot_name_another_target() {
    let w = World::new().await;
    let actor = full(&w);
    let table = table(&w.pantry, "pantry", &actor, "Pantry").await;
    let list_a = list(&w.lists, w.f.home, w.f.account, "A").await;
    let list_b = list(&w.lists, w.f.home, w.f.account, "B").await;
    let other_module = gid("tables", "list", list_a.uuid());
    let rule = gid("rules", "rule", Uuid::now_v7());
    let approvals = w.rules.comparison_approvals().unwrap();
    let live = Uuid::now_v7();
    let mut tx = w.begin(&actor).await;
    approvals
        .bind(&actor, &mut tx, &table.source, live, 1, CONSUMER)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let b = list_b.to_string();
    let a = list_a.to_string();
    let cases = vec![
        (
            list_a.clone(),
            json!({"list_id": b, "label": "secret-label"}),
            vec![list_b.to_string(), "secret-label".to_owned()],
        ),
        (
            list_a.clone(),
            json!({"list_id": a, "label": list_b.to_string()}),
            vec![list_b.to_string()],
        ),
        (
            list_a.clone(),
            json!({"list_id": "not-a-global-id", "label": "plain-label"}),
            vec!["not-a-global-id".to_owned(), "plain-label".to_owned()],
        ),
        (
            other_module.clone(),
            input(&other_module, "wrong-module-label"),
            vec![other_module.to_string(), "wrong-module-label".to_owned()],
        ),
        (
            list_a.clone(),
            json!({"list_id": a, "label": "schema-label", "extra": "hidden-extra"}),
            vec!["schema-label".to_owned(), "hidden-extra".to_owned()],
        ),
    ];

    let mut problems = Vec::new();
    for (target, body, secrets) in &cases {
        let result = checked(&w, approvals, &actor, &table.source, target, body.clone()).await;
        problems.push(invalid(result, secrets));
        let spec = approval(&rule, live, &table.source, target, body.clone());
        let result = confirmed(&w, approvals, &actor, &spec).await;
        problems.push(invalid(result, secrets));
        assert_eq!(approval_count(&w.f, live).await, 0);
        assert_eq!(binding_count(&w.f, live).await, 1);
    }

    let mut targets = serde_json::Map::new();
    targets.insert(list_b.to_string(), json!("hidden-value"));
    let mapped_body = json!({
        "list_id": list_a.to_string(),
        "targets": Value::Object(targets),
    });
    let secrets = vec![list_b.to_string(), "hidden-value".to_owned()];
    let result = checked_action(
        &w,
        approvals,
        &actor,
        &table.source,
        &list_a,
        MAPPED_ACTION,
        mapped_body.clone(),
    )
    .await;
    let mapped_check = invalid(result, &secrets);
    let mut mapped = approval(&rule, live, &table.source, &list_a, mapped_body);
    mapped.action = MAPPED_ACTION.into();
    let result = confirmed(&w, approvals, &actor, &mapped).await;
    let mapped_confirm = invalid(result, &secrets);
    assert_eq!(mapped_check, mapped_confirm);
    assert!(problems.iter().all(|problem| problem == &mapped_check));
    assert_eq!(approval_count(&w.f, live).await, 0);
    assert_eq!(binding_count(&w.f, live).await, 1);
    assert!(problems.windows(2).all(|pair| pair[0] == pair[1]));
}
