//! Who reaches which task list and its tasks.
#![cfg(feature = "tasks")]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::Fixture;
use serde_json::{Value, json};
use stube_sdk::db::sqlx::{self, AssertSqlSafe};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write tasks:read tasks:write";
const API: &str = "/api/tasks/v1";

/// A server that lets one assistant make all calls of a test at once. A fast machine makes more
/// of them than the usual limit allows, and its answer would hide the one that is tested.
async fn setup() -> Fixture {
    let tasks = Box::new(stube_tasks::Tasks::default());
    let burst = ("STUBE_MCP__RATE_LIMIT__TOOL_CALL_BURST", "1000");
    Fixture::with_modules_and_env(vec![tasks], &[burst]).await
}

/// The rows of a list that belongs to somebody else, or IDs that nothing has.
struct Rows {
    list: Uuid,
    item: Uuid,
    chore: Uuid,
    /// One deletion for each kind of task.
    deletions: [Uuid; 2],
}

impl Rows {
    fn new() -> Self {
        let id = Uuid::now_v7;
        Self {
            list: id(),
            item: id(),
            chore: id(),
            deletions: [id(), id()],
        }
    }
}

async fn sql(f: &Fixture, statement: String) {
    let pool = f.admin_pool().await;
    sqlx::raw_sql(AssertSqlSafe(statement))
        .execute(&pool)
        .await
        .unwrap();
}

/// Lists of another member: a private one, or one that they added. Each has an open, a done
/// and a deleted task of each kind.
async fn foreign(f: &Fixture, added: bool) -> Rows {
    let rows = Rows::new();
    let (home, owner) = (f.home.uuid(), Uuid::now_v7());
    let Rows {
        list,
        item,
        chore,
        deletions: [bought, done],
    } = rows;
    let [cake, vows] = [Uuid::now_v7(), Uuid::now_v7()];
    sql(
        f,
        format!(
            "INSERT INTO m_tasks.lists(household_id,id,name,account_id,added)
               VALUES ('{home}','{list}','Surprise','{owner}',{added});
             INSERT INTO m_tasks.shopping_items(household_id,id,label,list_id,checked,deleted_at,deletion_id)
               VALUES ('{home}','{item}','Surprise ring','{list}',true,NULL,NULL),
                      ('{home}','{cake}','Surprise cake','{list}',true,now(),'{bought}');
             INSERT INTO m_tasks.chores(household_id,id,title,due_on,assignee,list_id,deleted_at,deletion_id)
               VALUES ('{home}','{chore}','Surprise dance','2026-12-29','{owner}','{list}',NULL,NULL),
                      ('{home}','{vows}','Surprise vows','2026-12-29','{owner}','{list}',now(),'{done}');"
        ),
    )
    .await;
    rows
}

/// A route, its tool and what both are given.
type Attempt = (&'static str, String, &'static str, Value);

/// A weekly task as the caller would save it.
fn weekly(f: &Fixture, more: &Value) -> Value {
    let mut task = json!({"title": "Mine", "due_on": "2026-12-30", "assignee": f.account});
    task.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    task
}

/// Everything that a caller can try with the ID of a list.
fn on_list(f: &Fixture, list: Uuid) -> Vec<Attempt> {
    vec![
        (
            "GET",
            format!("/shopping?list_id={list}"),
            "list_shopping",
            json!({"list_id": list}),
        ),
        (
            "GET",
            format!("/chores?list_id={list}"),
            "list_chores",
            json!({"list_id": list}),
        ),
        (
            "POST",
            "/shopping".into(),
            "add_item",
            json!({"label": "Mine", "list_id": list}),
        ),
        (
            "POST",
            "/chores".into(),
            "add_chore",
            weekly(f, &json!({"list_id": list})),
        ),
        (
            "POST",
            "/shopping/clear-completed".into(),
            "clear_completed",
            json!({"list_id": list}),
        ),
        (
            "PUT",
            format!("/lists/{list}"),
            "rename_list",
            json!({"id": list, "name": "Mine", "revision": 0}),
        ),
        (
            "DELETE",
            format!("/lists/{list}?revision=0"),
            "delete_list",
            json!({"id": list, "revision": 0}),
        ),
    ]
}

/// Everything that a caller can try with these IDs.
fn attempts(f: &Fixture, rows: &Rows) -> Vec<Attempt> {
    let Rows {
        list,
        item,
        chore,
        deletions,
    } = rows;
    let mut all = on_list(f, *list);
    all.extend([
        (
            "PUT",
            format!("/shopping/{item}"),
            "rename_item",
            json!({"id": item, "label": "Mine", "revision": 0}),
        ),
        (
            "PUT",
            format!("/shopping/{item}/checked"),
            "set_checked",
            json!({"id": item, "checked": false, "revision": 0}),
        ),
        (
            "DELETE",
            format!("/shopping/{item}?revision=0"),
            "delete_item",
            json!({"id": item, "revision": 0}),
        ),
        (
            "PUT",
            format!("/chores/{chore}"),
            "edit_chore",
            weekly(f, &json!({"id": chore, "revision": 0})),
        ),
        (
            "POST",
            format!("/chores/{chore}/complete"),
            "complete_chore",
            json!({"id": chore, "due_on": "2026-12-29", "take_over": true}),
        ),
        (
            "DELETE",
            format!("/chores/{chore}?revision=0"),
            "delete_chore",
            json!({"id": chore, "revision": 0}),
        ),
    ]);
    for id in deletions {
        all.push((
            "POST",
            format!("/deletions/{id}/restore"),
            "undo_delete",
            json!({"id": id}),
        ));
    }
    all
}

/// Every answer to those attempts, without what differs in each answer.
fn answers(f: &Fixture, user: &str, agent: &str, rows: &Rows) -> Vec<(&'static str, Value, Value)> {
    attempts(f, rows)
        .into_iter()
        .map(|(method, path, tool, args)| {
            let mut body = args.clone();
            if path.contains(['?', '{']) || path.matches('/').count() > 1 {
                body.as_object_mut().unwrap().remove("id");
            }
            let body = matches!(method, "POST" | "PUT").then_some(body);
            let rest = f.rest(user, method, &format!("{API}{path}"), body);
            let mut args = args;
            if !tool.starts_with("list") {
                args["idempotency_key"] = json!(Uuid::now_v7());
            }
            let called = f.mcp_agreed(agent, &format!("tasks_{tool}"), &args);
            assert_eq!(rest.status, 404, "{method} {path}: {}", rest.text);
            assert_eq!(rest.problem(), "urn:stube:problem:not-found");
            let plain = |mut problem: Value| {
                for key in ["instance", "trace_id", "request_id"] {
                    problem.as_object_mut().unwrap().remove(key);
                }
                problem
            };
            let problem = called.tool_problem();
            assert_eq!(problem["status"], 404, "{tool}: {}", called.text);
            (tool, plain(rest.body), plain(problem.clone()))
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn foreign_list_reaches_no_task() {
    for added in [false, true] {
        reaches_no_task(added).await;
    }
}

async fn reaches_no_task(added: bool) {
    let f = setup().await;
    // The owner of the household, who also runs the server.
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let everything = "SELECT jsonb_build_array(
        (SELECT jsonb_agg(l ORDER BY id) FROM m_tasks.lists l WHERE name='Surprise'),
        (SELECT jsonb_agg(i ORDER BY id) FROM m_tasks.shopping_items i),
        (SELECT jsonb_agg(c ORDER BY id) FROM m_tasks.chores c))";
    let theirs = foreign(&f, added).await;
    let pool = f.admin_pool().await;
    let before: Value = sqlx::query_scalar(everything)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        answers(&f, &user, &agent, &theirs),
        answers(&f, &user, &agent, &Rows::new())
    );
    let after: Value = sqlx::query_scalar(everything)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, before);

    for path in ["/lists", "/shopping", "/chores"] {
        let found = f.rest(&user, "GET", &format!("{API}{path}"), None);
        assert_eq!(found.status, 200, "{}", found.text);
        assert!(!found.text.contains("Surprise"), "{}", found.text);
    }
    let ids = [
        ("list", theirs.list),
        ("item", theirs.item),
        ("chore", theirs.chore),
    ]
    .map(|(kind, id)| format!("stube:tasks:{kind}:{id}"));
    let resolve = "/api/v1/objects/resolve";
    let found = f.rest(&user, "POST", resolve, Some(json!({"ids": ids})));
    assert_eq!(found.status, 200, "{}", found.text);
    assert!(!found.text.contains("Surprise"), "{}", found.text);
    f.stop().await;
}
