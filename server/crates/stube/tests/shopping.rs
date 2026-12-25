//! Shopping through the authenticated server and MCP host.
#![cfg(feature = "tasks")]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::Fixture;
use serde_json::json;
use stube_sdk::db::sqlx;

const SCOPES: &str = "core:read core:write tasks:read tasks:write";
const SHOPPING: &str = "/api/tasks/v1/shopping";

async fn setup() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_tasks::Tasks::default())]).await
}

#[tokio::test(flavor = "multi_thread")]
async fn shopping_list_add_parity() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let milk = f.rest(&user, "POST", SHOPPING, Some(json!({"label":" Milk "})));
    assert_eq!(milk.status, 201, "{}", milk.text);
    assert_eq!(milk.body["label"], "Milk");
    let bread = f.mcp_call(&agent, "tasks_add_item", &json!({"label":"Bread"}));
    assert_eq!(bread.structured()["label"], "Bread", "{}", bread.text);
    let list = f.mcp_call(&agent, "tasks_list_shopping", &json!({}));
    let second = f.other_member_token(SCOPES, "/api").await;
    let page = f.rest(&second, "GET", SHOPPING, None);
    assert_eq!(page.body["items"], json!([milk.body, bread.structured()]));
    assert_eq!(list.structured(), &page.body);
    let blank = json!({"label":" "});
    let error = f.rest(&user, "POST", SHOPPING, Some(blank.clone()));
    assert_eq!(error.status, 400);
    assert_eq!(error.problem(), "urn:stube:problem:validation");
    let error = f.mcp_call(&agent, "tasks_add_item", &blank);
    assert_eq!(error.tool_problem()["status"], 400);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retry_add_once() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let add = || {
        f.rest_with_idempotency(
            &user,
            "POST",
            SHOPPING,
            Some(json!({"label":"Milk"})),
            "rest-milk",
        )
    };
    let first = add();
    assert_eq!(first.status, 201);
    let retry = add();
    assert!(retry.idempotency_replayed());
    assert_eq!(first.body, retry.body);
    let tool = || {
        f.mcp_call(
            &agent,
            "tasks_add_item",
            &json!({"label":"Bread","idempotency_key":"tool-bread"}),
        )
    };
    let bread = tool();
    assert_eq!(bread.structured()["label"], "Bread");
    assert_eq!(tool().structured(), bread.structured());
    assert_eq!(
        f.rest(&user, "GET", SHOPPING, None).body["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn revoked_replay_denied() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let rest = || {
        f.rest_with_idempotency(
            &user,
            "POST",
            SHOPPING,
            Some(json!({"label":"Milk"})),
            "rest-milk",
        )
    };
    let tool = || {
        f.mcp_call(
            &agent,
            "tasks_add_item",
            &json!({"label":"Bread","idempotency_key":"tool-bread"}),
        )
    };
    assert_eq!(rest().status, 201);
    assert_eq!(tool().structured()["label"], "Bread");
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for reply in [rest(), f.rest(&user, "GET", SHOPPING, None)] {
        assert_eq!(reply.status, 403);
        assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
        assert!(!reply.idempotency_replayed());
    }
    for reply in [
        tool(),
        f.mcp_call(&agent, "tasks_list_shopping", &json!({})),
    ] {
        assert_eq!(reply.tool_problem()["status"], 403, "{}", reply.text);
        assert_eq!(reply.tool_problem()["type"], "urn:stube:problem:forbidden");
    }
    f.stop().await;
}
