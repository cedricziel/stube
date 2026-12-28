//! Correcting and removing tasks through the authenticated server and MCP host.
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
use stube_sdk::db::sqlx;
use uuid::Uuid;

const SCOPES: &str = "core:read core:write tasks:read tasks:write";
const SHOPPING: &str = "/api/tasks/v1/shopping";

async fn setup() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_tasks::Tasks::default())]).await
}

fn item(f: &Fixture, user: &str, label: &str) -> Value {
    let reply = f.rest(user, "POST", SHOPPING, Some(json!({"label": label})));
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body
}

fn id(row: &Value) -> &str {
    row["id"].as_str().unwrap()
}

fn rows(f: &Fixture, user: &str, path: &str) -> Value {
    f.rest(user, "GET", path, None).body["items"].clone()
}

async fn demote(f: &Fixture) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn edit_item_parity() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let milk = item(&f, &user, "Mlik");
    item(&f, &user, "Bread");
    let path = format!("{SHOPPING}/{}", id(&milk));
    let second = f.other_member_token(SCOPES, "/api").await;
    let edit = |label: &str, revision: i64| {
        let body = json!({"label": label, "revision": revision});
        f.rest(&second, "PUT", &path, Some(body))
    };
    let fixed = edit(" Milk ", 0);
    assert_eq!(fixed.status, 200, "{}", fixed.text);
    assert_eq!(
        fixed.body,
        json!({"id": milk["id"], "label": "Milk", "checked": false, "revision": 1})
    );
    assert_eq!(rows(&f, &user, SHOPPING)[0], fixed.body);
    let renamed = f.mcp_call(
        &agent,
        "tasks_rename_item",
        &json!({"id": id(&milk), "label": "Oat milk", "revision": 1}),
    );
    assert_eq!(
        renamed.structured()["label"],
        "Oat milk",
        "{}",
        renamed.text
    );
    assert_eq!(&rows(&f, &user, SHOPPING)[0], renamed.structured());
    for label in [" ".to_owned(), "x".repeat(201)] {
        let invalid = edit(&label, 2);
        assert_eq!(invalid.status, 400, "{}", invalid.text);
        assert_eq!(invalid.problem(), "urn:stube:problem:validation");
    }
    let stale = edit("Cream", 1);
    assert_eq!(stale.status, 409);
    assert_eq!(stale.problem(), "urn:stube:problem:conflict");
    let stale = f.mcp_call(
        &agent,
        "tasks_rename_item",
        &json!({"id": id(&milk), "label": "Cream", "revision": 0}),
    );
    assert_eq!(stale.tool_problem()["status"], 409);
    let missing = f.rest(
        &user,
        "PUT",
        &format!("{SHOPPING}/{}", Uuid::now_v7()),
        Some(json!({"label": "Cream", "revision": 0})),
    );
    assert_eq!(missing.status, 404);
    assert_eq!(missing.problem(), "urn:stube:problem:not-found");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn edit_denied_and_retried() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let milk = item(&f, &user, "Milk");
    let path = format!("{SHOPPING}/{}", id(&milk));
    let rename = json!({"label": "Oats", "revision": 0});
    f.join_other().await;
    let foreign = f.token("user", SCOPES, "/api", f.other);
    assert_eq!(
        f.rest(&foreign, "PUT", &path, Some(rename.clone())).status,
        404
    );
    let rest = || f.rest_with_idempotency(&user, "PUT", &path, Some(rename.clone()), "name");
    let first = rest();
    assert_eq!(first.status, 200, "{}", first.text);
    assert!(rest().idempotency_replayed());
    let args =
        json!({"id": id(&milk), "label": "Soy", "revision": 1, "idempotency_key": "tool-name"});
    let tool = || f.mcp_call(&agent, "tasks_rename_item", &args);
    let renamed = tool();
    assert_eq!(renamed.structured()["revision"], 2, "{}", renamed.text);
    assert_eq!(tool().structured(), renamed.structured());
    demote(&f).await;
    let denied = rest();
    assert_eq!(denied.status, 403);
    assert_eq!(denied.problem(), "urn:stube:problem:forbidden");
    assert!(!denied.idempotency_replayed());
    assert_eq!(tool().tool_problem()["status"], 403);
    f.stop().await;
}
