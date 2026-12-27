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
const CHORES: &str = "/api/tasks/v1/chores";

async fn setup() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_tasks::Tasks::default())]).await
}

fn item(f: &Fixture, user: &str, label: &str) -> Value {
    let reply = f.rest(user, "POST", SHOPPING, Some(json!({"label": label})));
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body
}

fn chore(f: &Fixture, user: &str, title: &str) -> Value {
    let body = json!({"title": title, "due_on": "2026-12-29", "assignee": f.account});
    let reply = f.rest(user, "POST", CHORES, Some(body));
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
async fn edit_chore_parity() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let sam = f.new_member().await;
    let bins = chore(&f, &user, "Bnis");
    assert_eq!(bins["revision"], 0);
    let path = format!("{CHORES}/{}", id(&bins));
    // A mistaken completion is corrected by putting the date back.
    let done = f.rest(
        &user,
        "POST",
        &format!("{path}/complete"),
        Some(json!({"due_on": "2026-12-29", "take_over": false})),
    );
    assert_eq!(done.body["revision"], 1, "{}", done.text);
    let body = json!({"title": " Bins ", "due_on": "2026-12-29", "assignee": sam, "revision": 1});
    let fixed = f.rest(&user, "PUT", &path, Some(body.clone()));
    assert_eq!(fixed.status, 200, "{}", fixed.text);
    let expected = json!({"id": bins["id"], "title": "Bins", "due_on": "2026-12-29",
        "assignee": sam, "revision": 2});
    assert_eq!(fixed.body, expected);
    assert_eq!(rows(&f, &user, CHORES), json!([expected]));
    let edited = f.mcp_call(
        &agent,
        "tasks_edit_chore",
        &json!({"id": id(&bins), "title": "Recycling", "due_on": "2027-01-02",
            "assignee": f.account, "revision": 2}),
    );
    assert_eq!(edited.structured()["revision"], 3, "{}", edited.text);
    assert_eq!(rows(&f, &user, CHORES), json!([edited.structured()]));
    for (field, value) in [
        ("title", json!(" ")),
        ("due_on", json!("2026-02-29")),
        ("assignee", json!(stube_sdk::AccountId::new())),
    ] {
        let mut bad = body.clone();
        bad["revision"] = json!(3);
        bad[field] = value;
        let invalid = f.rest(&user, "PUT", &path, Some(bad));
        assert_eq!(invalid.status, 400, "{field}: {}", invalid.text);
        assert_eq!(invalid.problem(), "urn:stube:problem:validation");
    }
    let stale = f.rest(&user, "PUT", &path, Some(body.clone()));
    assert_eq!(stale.status, 409);
    assert_eq!(stale.problem(), "urn:stube:problem:conflict");
    let missing = f.rest(
        &user,
        "PUT",
        &format!("{CHORES}/{}", Uuid::now_v7()),
        Some(body),
    );
    assert_eq!(missing.status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn edit_denied_and_retried() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let milk = item(&f, &user, "Milk");
    let bins = chore(&f, &user, "Bins");
    let item_path = format!("{SHOPPING}/{}", id(&milk));
    let chore_path = format!("{CHORES}/{}", id(&bins));
    let rename = json!({"label": "Oats", "revision": 0});
    let edit = json!({"title": "Recycling", "due_on": "2027-01-02", "assignee": f.account,
        "revision": 0});
    f.join_other().await;
    let foreign = f.token("user", SCOPES, "/api", f.other);
    for (path, body) in [(&item_path, &rename), (&chore_path, &edit)] {
        assert_eq!(
            f.rest(&foreign, "PUT", path, Some(body.clone())).status,
            404
        );
    }
    let rest_item =
        || f.rest_with_idempotency(&user, "PUT", &item_path, Some(rename.clone()), "name");
    let rest_chore =
        || f.rest_with_idempotency(&user, "PUT", &chore_path, Some(edit.clone()), "chore");
    for reply in [rest_item(), rest_chore()] {
        assert_eq!(reply.status, 200, "{}", reply.text);
    }
    assert!(rest_item().idempotency_replayed());
    assert!(rest_chore().idempotency_replayed());
    let mut item_args = json!({"id": id(&milk), "label": "Soy", "revision": 1});
    item_args["idempotency_key"] = json!("tool-name");
    let mut chore_args = edit.clone();
    chore_args["id"] = json!(id(&bins));
    chore_args["revision"] = json!(1);
    chore_args["idempotency_key"] = json!("tool-chore");
    let tools = || {
        [
            f.mcp_call(&agent, "tasks_rename_item", &item_args),
            f.mcp_call(&agent, "tasks_edit_chore", &chore_args),
        ]
    };
    let first = tools();
    assert_eq!(first[0].structured()["revision"], 2, "{}", first[0].text);
    assert_eq!(first[1].structured()["revision"], 2, "{}", first[1].text);
    for (again, first) in tools().iter().zip(&first) {
        assert_eq!(again.structured(), first.structured());
    }
    demote(&f).await;
    for reply in [rest_item(), rest_chore()] {
        assert_eq!(reply.status, 403);
        assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
        assert!(!reply.idempotency_replayed());
    }
    for reply in tools() {
        assert_eq!(reply.tool_problem()["status"], 403, "{}", reply.text);
    }
    f.stop().await;
}

const RESTORE: &str = "/api/tasks/v1/deletions";

fn undo(f: &Fixture, user: &str, deletion: &Value) -> parity::Reply {
    let path = format!(
        "{RESTORE}/{}/restore",
        deletion["deletion_id"].as_str().unwrap()
    );
    f.rest(user, "POST", &path, None)
}

fn labels(f: &Fixture, user: &str, path: &str) -> Vec<String> {
    let field = if path.starts_with(CHORES) {
        "title"
    } else {
        "label"
    };
    rows(f, user, path)
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row[field].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_and_undo_parity() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let milk = item(&f, &user, "Milk");
    item(&f, &user, "Bread");
    let bins = chore(&f, &user, "Bins");
    let path = format!("{SHOPPING}/{}", id(&milk));
    let stale = f.rest(&user, "DELETE", &format!("{path}?revision=9"), None);
    assert_eq!(stale.status, 409, "{}", stale.text);
    assert_eq!(stale.problem(), "urn:stube:problem:conflict");
    let gone = f.rest(&user, "DELETE", &format!("{path}?revision=0"), None);
    assert_eq!(gone.status, 200, "{}", gone.text);
    assert_eq!(gone.body["count"], 1);
    assert_eq!(labels(&f, &user, SHOPPING), ["Bread"]);
    for (method, target, body) in [
        ("DELETE", format!("{path}?revision=1"), None),
        (
            "PUT",
            path.clone(),
            Some(json!({"label":"Oats","revision":1})),
        ),
        (
            "PUT",
            format!("{path}/checked"),
            Some(json!({"checked":true,"revision":1})),
        ),
    ] {
        let missing = f.rest(&user, method, &target, body);
        assert_eq!(missing.status, 404, "{method} {target}: {}", missing.text);
    }
    let back = undo(&f, &user, &gone.body);
    assert_eq!(back.status, 200, "{}", back.text);
    assert_eq!(back.body, json!({"restored": 1}));
    assert_eq!(labels(&f, &user, SHOPPING), ["Milk", "Bread"]);
    assert_eq!(undo(&f, &user, &gone.body).body, json!({"restored": 0}));

    let deleted = f.mcp_call(
        &agent,
        "tasks_delete_chore",
        &json!({"id": id(&bins), "revision": 0, "idempotency_key": "bins"}),
    );
    assert_eq!(deleted.structured()["count"], 1, "{}", deleted.text);
    assert_eq!(labels(&f, &user, CHORES), Vec::<String>::new());
    let complete = f.rest(
        &user,
        "POST",
        &format!("{CHORES}/{}/complete", id(&bins)),
        Some(json!({"due_on": "2026-12-29", "take_over": false})),
    );
    assert_eq!(complete.status, 404);
    let restored = f.mcp_call(
        &agent,
        "tasks_undo_delete",
        &json!({"id": deleted.structured()["deletion_id"]}),
    );
    assert_eq!(restored.structured()["restored"], 1, "{}", restored.text);
    assert_eq!(labels(&f, &user, CHORES), ["Bins"]);
    let item_gone = f.mcp_call(
        &agent,
        "tasks_delete_item",
        &json!({"id": id(&milk), "idempotency_key": "milk",
            "revision": rows(&f, &user, SHOPPING)[0]["revision"]}),
    );
    assert_eq!(item_gone.structured()["count"], 1, "{}", item_gone.text);
    assert_eq!(labels(&f, &user, SHOPPING), ["Bread"]);
    let unknown = f.rest(
        &user,
        "POST",
        &format!("{RESTORE}/{}/restore", Uuid::now_v7()),
        None,
    );
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.problem(), "urn:stube:problem:not-found");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deletion_denied_and_retried() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let milk = item(&f, &user, "Milk");
    let bins = chore(&f, &user, "Bins");
    let item_path = format!("{SHOPPING}/{}?revision=0", id(&milk));
    let chore_path = format!("{CHORES}/{}?revision=0", id(&bins));
    f.join_other().await;
    let foreign = f.token("user", SCOPES, "/api", f.other);
    assert_eq!(f.rest(&foreign, "DELETE", &item_path, None).status, 404);
    assert_eq!(f.rest(&foreign, "DELETE", &chore_path, None).status, 404);
    let remove = || f.rest_with_idempotency(&user, "DELETE", &item_path, None, "remove-milk");
    let first = remove();
    assert_eq!(first.status, 200, "{}", first.text);
    let again = remove();
    assert!(again.idempotency_replayed());
    assert_eq!(again.body, first.body);
    assert_eq!(undo(&f, &foreign, &first.body).status, 404);
    assert_eq!(labels(&f, &user, SHOPPING).len(), 0);
    let path = format!(
        "{RESTORE}/{}/restore",
        first.body["deletion_id"].as_str().unwrap()
    );
    let back = || f.rest_with_idempotency(&user, "POST", &path, None, "undo-milk");
    assert_eq!(back().body, json!({"restored": 1}));
    assert_eq!(back().body, json!({"restored": 1}));
    let args = json!({"id": id(&bins), "revision": 0, "idempotency_key": "remove-bins"});
    let tool = || f.mcp_call(&agent, "tasks_delete_chore", &args);
    let deleted = tool();
    assert_eq!(
        tool().structured(),
        deleted.structured(),
        "{}",
        deleted.text
    );
    let restore = json!({"id": deleted.structured()["deletion_id"], "idempotency_key": "undo"});
    demote(&f).await;
    for reply in [remove(), back(), f.rest(&user, "DELETE", &chore_path, None)] {
        assert_eq!(reply.status, 403, "{}", reply.text);
        assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
        assert!(!reply.idempotency_replayed());
    }
    for reply in [
        tool(),
        f.mcp_call(&agent, "tasks_undo_delete", &restore),
        f.mcp_call(
            &agent,
            "tasks_delete_item",
            &json!({"id": id(&milk), "revision": 2, "idempotency_key": "denied"}),
        ),
    ] {
        assert_eq!(reply.tool_problem()["status"], 403, "{}", reply.text);
    }
    f.stop().await;
}
