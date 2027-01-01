//! A member's pantry rule works from stock to shopping list through public routes
//! (household-workflows 18).

use super::*;
use crate::fixture;
use crate::parity::Fixture;
use crate::workflow::{
    Worker, clear_item_faults, drive_retries, install_item_faults, wait_events_delivered,
};
use stube_sdk::db::sqlx::{self, PgPool};

const TABLES: &str = "/api/tables/v1/tables";
const LISTS: &str = "/api/tasks/v1/lists";
const SHOPPING: &str = "/api/tasks/v1/shopping";
const RUNS: &str = "/api/workflows/v1/runs";

#[derive(Clone, Copy)]
struct Row {
    id: Uuid,
    revision: i64,
}

struct Pantry {
    table: Uuid,
    stock: Uuid,
    minimum: Uuid,
    row: Row,
    list: Uuid,
    rule: Uuid,
}

fn key() -> String {
    Uuid::now_v7().to_string()
}

fn mutate(
    f: &Fixture,
    tok: &str,
    method: &str,
    path: &str,
    rev: Option<i64>,
    body: Option<Value>,
) -> Reply {
    let key = key();
    let text = body.map(|b| b.to_string());
    rest_request_at(&f.addr, tok, method, path, rev, Some(&key), text.as_deref())
}
fn post(f: &Fixture, tok: &str, path: &str, body: Option<Value>) -> Reply {
    mutate(f, tok, "POST", path, None, body)
}

fn post_if(f: &Fixture, tok: &str, path: &str, rev: i64, body: Option<Value>) -> Reply {
    mutate(f, tok, "POST", path, Some(rev), body)
}

fn uuid_of(value: &Value) -> Uuid {
    value.as_str().unwrap().parse().unwrap()
}

fn mcp(f: &Fixture, tok: &str, tool: &str, args: &Value) -> Reply {
    mcp_request_at(&f.addr, tok, tool, args)
}

fn no_secrets(reply: &Reply, secrets: &[&str]) {
    for secret in secrets {
        assert!(
            !reply.text.contains(secret),
            "leaked {secret}: {}",
            reply.text
        );
    }
}

fn rule_input(pantry: &Pantry, label: &str) -> Value {
    json!({
        "collection_id": format!("stube:tables:collection:{}", pantry.table),
        "row_id": format!("stube:tables:record:{}", pantry.row.id),
        "stock_field_id": format!("stube:tables:field:{}", pantry.stock),
        "minimum_field_id": format!("stube:tables:field:{}", pantry.minimum),
        "list_id": format!("stube:tasks:list:{}", pantry.list),
        "label": label,
    })
}

fn make_source(f: &Fixture, tok: &str, title: &str, item: &str, list: &str) -> Pantry {
    let made = post(f, tok, TABLES, Some(json!({"title": title})));
    assert_status(&made, 200);
    let table = uuid_of(&made.body["id"]);
    let mut rev = made.body["revision"].as_i64().unwrap();
    let mut fields = Vec::new();
    for (name, kind) in [
        ("Item", "text"),
        ("Stock", "decimal"),
        ("Minimum", "decimal"),
    ] {
        let reply = post_if(
            f,
            tok,
            &format!("{TABLES}/{table}/fields"),
            rev,
            Some(json!({"name": name, "kind": kind})),
        );
        assert_status(&reply, 200);
        rev = reply.body["revision"].as_i64().unwrap();
        fields.push(uuid_of(&reply.body["fields"][fields.len()]["id"]));
    }
    let cells = json!({
        (fields[0].to_string()): {"kind": "text", "value": item},
        (fields[1].to_string()): {"kind": "decimal", "value": "5"},
        (fields[2].to_string()): {"kind": "decimal", "value": "2"},
    });
    let added = post(
        f,
        tok,
        &format!("{TABLES}/{table}/rows"),
        Some(json!({"cells": cells})),
    );
    assert_status(&added, 200);
    let listed = f.rest(
        tok,
        "POST",
        LISTS,
        Some(json!({"name": list, "kind": "shared"})),
    );
    assert_status(&listed, 201);
    Pantry {
        table,
        stock: fields[1],
        minimum: fields[2],
        row: Row {
            id: uuid_of(&added.body["id"]),
            revision: added.body["revision"].as_i64().unwrap(),
        },
        list: local_id(&listed.body["id"]),
        rule: Uuid::nil(),
    }
}

fn create_rule(f: &Fixture, tok: &str, input: Value) -> Uuid {
    let made = post(f, tok, ROOT, Some(input.clone()));
    assert_status(&made, 201);
    let rule = local_id(&made.body["id"]);
    let on = post_if(f, tok, &format!("{ROOT}/{rule}/enable"), 1, Some(input));
    assert_status(&on, 200);
    assert_eq!(on.body["enabled"], true);
    rule
}

fn patch_stock(f: &Fixture, tok: &str, pantry: &mut Pantry, value: &str) {
    let cells = json!({(pantry.stock.to_string()): {"kind": "decimal", "value": value}});
    let reply = mutate(
        f,
        tok,
        "PATCH",
        &format!("{TABLES}/{}/rows/{}", pantry.table, pantry.row.id),
        Some(pantry.row.revision),
        Some(json!({"cells": cells})),
    );
    assert_status(&reply, 200);
    pantry.row.revision = reply.body["revision"].as_i64().unwrap();
}

fn shopping_items(f: &Fixture, tok: &str, list: Uuid) -> Vec<Value> {
    let reply = f.rest(
        tok,
        "GET",
        &format!("{SHOPPING}?list_id={list}&limit=100"),
        None,
    );
    assert_status(&reply, 200);
    reply.body["items"].as_array().unwrap().clone()
}

fn runs(f: &Fixture, tok: &str, rule: Uuid) -> Vec<Value> {
    let reply = f.rest(tok, "GET", &format!("{ROOT}/{rule}/runs?limit=100"), None);
    assert_status(&reply, 200);
    reply.body["items"].as_array().unwrap().clone()
}

async fn wait_runs(f: &Fixture, tok: &str, rule: Uuid, count: usize) -> Vec<Value> {
    fixture::wait_until("workflow runs", || async {
        let all = runs(f, tok, rule);
        (all.len() >= count).then_some(all)
    })
    .await
}

fn run_detail(f: &Fixture, tok: &str, run: Uuid) -> Reply {
    f.rest(tok, "GET", &format!("{RUNS}/{run}"), None)
}

async fn wait_settled(
    f: &Fixture,
    tok: &str,
    p: &Pantry,
    items: usize,
    count: usize,
) -> (Vec<Value>, Vec<Value>) {
    fixture::wait_until("pending shopping items and succeeded runs", || async {
        let items_now = shopping_items(f, tok, p.list);
        let runs_now = runs(f, tok, p.rule);
        (items_now.len() == items
            && runs_now.len() == count
            && runs_now.iter().all(|run| run["status"] == "succeeded"))
        .then_some((items_now, runs_now))
    })
    .await
}

fn enable_all(f: &Fixture, household: stube_sdk::HouseholdId) {
    let admin = f.token("user", "core:read core:write core:admin", "/api", household);
    setup::enable_modules(f, household, &admin);
}

async fn job_for_run(admin: &PgPool, household: stube_sdk::HouseholdId, run: Uuid) -> Uuid {
    sqlx::query_scalar(
        "SELECT id FROM core.jobs WHERE household_id = $1 AND kind = 'workflows.purchase' \
         AND payload->>'run_id' = $2 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(household)
    .bind(run.to_string())
    .fetch_one(admin)
    .await
    .unwrap()
}

async fn wait_status(f: &Fixture, tok: &str, run: Uuid, status: &str) -> Reply {
    fixture::wait_until("workflow run status", || async {
        let reply = run_detail(f, tok, run);
        (reply.body["status"] == status).then_some(reply)
    })
    .await
}

fn assert_same_rest(f: &Fixture, caller: &str, path: &str, missing: &str, secrets: &[&str]) {
    let reply = f.rest(caller, "GET", path, None);
    let absent = f.rest(caller, "GET", missing, None);
    assert_problem(&reply, 404, "urn:stube:problem:not-found");
    assert_eq!(reply.body, absent.body, "{}", reply.text);
    no_secrets(&reply, secrets);
}

fn assert_same_mcp(
    f: &Fixture,
    agent: &str,
    tool: &str,
    args: &Value,
    missing: &Value,
    secrets: &[&str],
) {
    let reply = mcp(f, agent, tool, args);
    let absent = mcp(f, agent, tool, missing);
    assert_tool_problem(&reply, 404, "urn:stube:problem:not-found");
    assert_eq!(
        reply.tool_problem(),
        absent.tool_problem(),
        "{}",
        reply.text
    );
    no_secrets(&reply, secrets);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario walks the whole pantry crossing through every step"
)]
async fn pantry_crossing_end_to_end() {
    let f = Fixture::with_modules_and_env(
        vec![
            Box::new(stube_tables::Tables::default()),
            Box::new(stube_tasks::Tasks::default()),
            Box::new(stube_workflows::Workflows::default()),
        ],
        &[("STUBE_JOBS__QUEUES__DEFAULT__RUN_IN", "worker")],
    )
    .await;
    f.own_home().await;
    enable_all(&f, f.home);
    let admin = f.admin_pool().await;
    let robin = f.new_member().await;
    f.approve_account(robin).await;
    let user = f.token_for(robin, "user", SCOPES, "/api");
    let agent = f.token_for(robin, "agent", SCOPES, "/mcp");
    let sam = f.token("user", SCOPES, "/api", f.home);
    let sam_agent = f.token("agent", SCOPES, "/mcp", f.home);

    // 1. A member makes a table, a row, a shared list and an enabled rule; nothing is added.
    let mut pantry = make_source(&f, &user, "Pantry", "Milk", "Shopping");
    let input = rule_input(&pantry, "Milk");
    pantry.rule = create_rule(&f, &user, input);
    assert_eq!(shopping_items(&f, &user, pantry.list).len(), 0);
    assert_eq!(runs(&f, &user, pantry.rule).len(), 0);

    // 2. Stock falls below its minimum: one unchecked item, one succeeded run; MCP agrees.
    let worker = Worker::start(&f);
    patch_stock(&f, &user, &mut pantry, "1");
    let (items, first_runs) = wait_settled(&f, &user, &pantry, 1, 1).await;
    assert_eq!(items[0]["label"], "Milk");
    assert_eq!(items[0]["checked"], false);
    assert_eq!(first_runs[0]["status"], "succeeded");
    assert_eq!(first_runs[0]["uncertain"], false);
    let first_run = local_id(&first_runs[0]["id"]);
    let detail = run_detail(&f, &user, first_run);
    assert_eq!(detail.body, first_runs[0]);
    let rest_list = f.rest(&user, "GET", &format!("{ROOT}/{}/runs", pantry.rule), None);
    let mcp_list = mcp(
        &f,
        &agent,
        "workflows_list_runs",
        &json!({"rule_id": pantry.rule.to_string()}),
    );
    assert!(is_success(&mcp_list), "{}", mcp_list.text);
    assert_eq!(rest_list.body, *mcp_list.structured());
    let mcp_detail = mcp(
        &f,
        &agent,
        "workflows_get_run",
        &json!({"id": first_run.to_string()}),
    );
    assert!(is_success(&mcp_detail), "{}", mcp_detail.text);
    assert_eq!(detail.body, *mcp_detail.structured());

    // 3. Edits while low and recovery add nothing; another crossing adds one; a fast pair crosses once.
    patch_stock(&f, &user, &mut pantry, "0");
    wait_events_delivered(&f, f.home).await;
    assert_eq!(shopping_items(&f, &user, pantry.list).len(), 1);
    assert_eq!(runs(&f, &user, pantry.rule).len(), 1);
    patch_stock(&f, &user, &mut pantry, "5");
    wait_events_delivered(&f, f.home).await;
    assert_eq!(shopping_items(&f, &user, pantry.list).len(), 1);
    patch_stock(&f, &user, &mut pantry, "1");
    wait_settled(&f, &user, &pantry, 2, 2).await;
    patch_stock(&f, &user, &mut pantry, "5");
    wait_events_delivered(&f, f.home).await;
    patch_stock(&f, &user, &mut pantry, "4");
    patch_stock(&f, &user, &mut pantry, "1");
    wait_settled(&f, &user, &pantry, 3, 3).await;
    wait_events_delivered(&f, f.home).await;
    assert_eq!(runs(&f, &user, pantry.rule).len(), 3);

    // 4. A transient failure fails visibly without an item; retrying over REST and MCP with the same key leaves one item.
    patch_stock(&f, &user, &mut pantry, "5");
    wait_events_delivered(&f, f.home).await;
    install_item_faults(&admin, 999_999).await;
    patch_stock(&f, &user, &mut pantry, "1");
    let failed_runs = wait_runs(&f, &user, pantry.rule, 4).await;
    let failed_run = local_id(&failed_runs[0]["id"]);
    let job = job_for_run(&admin, f.home, failed_run).await;
    drive_retries(&admin, workflow::QUEUE, job).await;
    let failed = wait_status(&f, &user, failed_run, "failed").await;
    assert_eq!(failed.body["reason"], "temporary_failure");
    assert_eq!(failed.body["uncertain"], true);
    assert_eq!(failed.body["can_retry"], true);
    assert_eq!(shopping_items(&f, &user, pantry.list).len(), 3);
    clear_item_faults(&admin).await;
    let retry_key = key();
    let retried = rest_request_at(
        &f.addr,
        &user,
        "POST",
        &format!("{RUNS}/{failed_run}/retry"),
        None,
        Some(&retry_key),
        None,
    );
    assert_status(&retried, 200);
    assert_eq!(retried.body["status"], "pending");
    wait_settled(&f, &user, &pantry, 4, 4).await;
    let mcp_retry = mcp(
        &f,
        &agent,
        "workflows_retry_run",
        &json!({"id": failed_run.to_string(), "idempotency_key": retry_key}),
    );
    assert_tool_problem(&mcp_retry, 422, "urn:stube:problem:idempotency-key-reused");
    let settled = wait_settled(&f, &user, &pantry, 4, 4).await;
    assert_eq!((settled.0.len(), settled.1.len()), (4, 4));
    worker.stop().await;

    // 5. Access to the table is revoked before execution: nothing added, run stopped, nothing private shown, retry refused.
    let mut shared = make_source(&f, &sam, "Shared pantry", "Rice", "Shared shopping");
    let table_read = f.rest(&sam, "GET", &format!("{TABLES}/{}", shared.table), None);
    let shared_table = mutate(
        &f,
        &sam,
        "PUT",
        &format!("{TABLES}/{}/members/{robin}", shared.table),
        Some(table_read.body["revision"].as_i64().unwrap()),
        Some(json!({"role": "reader"})),
    );
    assert_status(&shared_table, 200);
    let table_revision = shared_table.body["revision"].as_i64().unwrap();
    let input = rule_input(&shared, "Rice");
    let shared_rule = create_rule(&f, &user, input);
    patch_stock(&f, &sam, &mut shared, "1");
    wait_events_delivered(&f, f.home).await;
    let shared_run = local_id(&wait_runs(&f, &user, shared_rule, 1).await[0]["id"]);
    let revoked = mutate(
        &f,
        &sam,
        "DELETE",
        &format!("{TABLES}/{}/members/{robin}", shared.table),
        Some(table_revision),
        None,
    );
    assert_status(&revoked, 200);
    let worker = Worker::start(&f);
    let stopped = wait_status(&f, &user, shared_run, "stopped").await;
    let hidden_rule = f.rest(&user, "GET", &format!("{ROOT}/{shared_rule}"), None);
    assert_eq!(
        hidden_rule.body,
        json!({
            "id": format!("stube:workflows:rule:{shared_rule}"),
            "revision": 2,
            "enabled": true,
            "available": false,
        }),
        "{}",
        hidden_rule.text
    );
    assert_eq!(
        stopped.body,
        json!({
            "id": format!("stube:workflows:run:{shared_run}"),
            "rule_id": format!("stube:workflows:rule:{shared_rule}"),
            "available": false,
            "status": "stopped",
        }),
        "{}",
        stopped.text
    );
    let hidden_runs = f.rest(&user, "GET", &format!("{ROOT}/{shared_rule}/runs"), None);
    let hidden_list = f.rest(&user, "GET", ROOT, None);
    let secrets = ["Rice", "Shared pantry", "Shared shopping"];
    for reply in [&hidden_rule, &hidden_runs, &hidden_list, &stopped] {
        no_secrets(reply, &secrets);
    }
    assert_eq!(shopping_items(&f, &sam, shared.list).len(), 0);
    let refused = post(&f, &user, &format!("{RUNS}/{shared_run}/retry"), None);
    assert_problem(&refused, 403, "urn:stube:problem:forbidden");
    no_secrets(&refused, &secrets);
    let refused_mcp = mcp(
        &f,
        &agent,
        "workflows_retry_run",
        &json!({"id": shared_run.to_string(), "idempotency_key": key()}),
    );
    assert_tool_problem(&refused_mcp, 403, "urn:stube:problem:forbidden");
    no_secrets(&refused_mcp, &secrets);
    worker.stop().await;

    // 6. A second member and another household get the missing-rule not-found over REST and MCP without private values.
    f.join_other().await;
    f.own(f.other).await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    enable_all(&f, f.other);
    let other_user = f.token("user", SCOPES, "/api", f.other);
    let other_agent = f.token("agent", SCOPES, "/mcp", f.other);
    let missing_rule = Uuid::now_v7();
    let missing_run = Uuid::now_v7();
    let secrets = ["Milk", "Pantry", "Shopping"];
    for (caller, caller_agent) in [(&sam, &sam_agent), (&other_user, &other_agent)] {
        for (path, missing) in [
            (
                format!("{ROOT}/{}", pantry.rule),
                format!("{ROOT}/{missing_rule}"),
            ),
            (
                format!("{ROOT}/{}/runs", pantry.rule),
                format!("{ROOT}/{missing_rule}/runs"),
            ),
            (
                format!("{RUNS}/{first_run}"),
                format!("{RUNS}/{missing_run}"),
            ),
        ] {
            assert_same_rest(&f, caller, &path, &missing, &secrets);
        }
        for (tool, field, id, absent) in [
            ("workflows_get", "id", pantry.rule, missing_rule),
            ("workflows_list_runs", "rule_id", pantry.rule, missing_rule),
            ("workflows_get_run", "id", first_run, missing_run),
        ] {
            let args = json!({ field: id.to_string() });
            let missing = json!({ field: absent.to_string() });
            assert_same_mcp(&f, caller_agent, tool, &args, &missing, &secrets);
        }
    }

    // 7. Checking off the item Workflows added starts no further run.
    let before_items = shopping_items(&f, &user, pantry.list);
    let before_runs = runs(&f, &user, pantry.rule);
    let item = before_items
        .iter()
        .find(|item| item["checked"] == false)
        .unwrap();
    let checked = f.rest(
        &user,
        "PUT",
        &format!("{SHOPPING}/{}/checked", item["id"].as_str().unwrap()),
        Some(json!({"checked": true, "revision": item["revision"]})),
    );
    assert_status(&checked, 200);
    assert_eq!(checked.body["checked"], true);
    wait_events_delivered(&f, f.home).await;
    assert_eq!(
        shopping_items(&f, &user, pantry.list).len(),
        before_items.len()
    );
    assert_eq!(runs(&f, &user, pantry.rule).len(), before_runs.len());
    admin.close().await;
    f.stop().await;
}
