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
const LISTS: &str = "/api/tasks/v1/lists";
const UNASKED: &str = "urn:stube:problem:mcp:confirmation-required";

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
        assert_eq!(reply.status, 404);
        assert_eq!(reply.problem(), "urn:stube:problem:not-found");
        assert!(!reply.idempotency_replayed());
    }
    for reply in tools() {
        assert_eq!(reply.tool_problem()["status"], 404, "{}", reply.text);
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
async fn clear_completed_and_undo() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let trip = f.rest(
        &user,
        "POST",
        "/api/tasks/v1/lists",
        Some(json!({"name": "Trip"})),
    );
    let trip = trip.body["id"].as_str().unwrap();
    let check = |row: &Value| {
        let path = format!("{SHOPPING}/{}/checked", id(row));
        let body = json!({"checked": true, "revision": 0});
        assert_eq!(f.rest(&user, "PUT", &path, Some(body)).status, 200);
    };
    check(&item(&f, &user, "Milk"));
    item(&f, &user, "Bread");
    let tent = f.rest(
        &user,
        "POST",
        SHOPPING,
        Some(json!({"label": "Tent", "list_id": trip})),
    );
    check(&tent.body);
    let clear = format!("{SHOPPING}/clear-completed");
    let cleared = f.rest(&user, "POST", &clear, Some(json!({})));
    assert_eq!(cleared.status, 200, "{}", cleared.text);
    assert_eq!(cleared.body["count"], 1);
    assert_eq!(labels(&f, &user, SHOPPING), ["Bread"]);
    let trip_path = format!("{SHOPPING}?list_id={trip}");
    assert_eq!(labels(&f, &user, &trip_path), ["Tent"]);
    assert_eq!(undo(&f, &user, &cleared.body).body, json!({"restored": 1}));
    assert_eq!(labels(&f, &user, SHOPPING), ["Milk", "Bread"]);
    assert_eq!(rows(&f, &user, SHOPPING)[0]["checked"], true);
    let named = f.mcp_call(
        &agent,
        "tasks_clear_completed",
        &json!({"list_id": trip, "idempotency_key": "trip"}),
    );
    assert_eq!(named.structured()["count"], 1, "{}", named.text);
    assert_eq!(labels(&f, &user, &trip_path), Vec::<String>::new());
    let empty = f.rest(&user, "POST", &clear, Some(json!({"list_id": trip})));
    assert_eq!(empty.body["count"], 0);
    let foreign = f.rest(
        &user,
        "POST",
        &clear,
        Some(json!({"list_id": Uuid::now_v7()})),
    );
    assert_eq!(foreign.status, 404);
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
    let clear = || {
        f.mcp_call(
            &agent,
            "tasks_clear_completed",
            &json!({"idempotency_key": "clear"}),
        )
    };
    assert_eq!(clear().structured()["count"], 0);
    demote(&f).await;
    for reply in [
        remove(),
        back(),
        f.rest(&user, "DELETE", &chore_path, None),
        f.rest(
            &user,
            "POST",
            &format!("{SHOPPING}/clear-completed"),
            Some(json!({})),
        ),
    ] {
        assert_eq!(reply.status, 404, "{}", reply.text);
        assert_eq!(reply.problem(), "urn:stube:problem:not-found");
        assert!(!reply.idempotency_replayed());
    }
    for reply in [
        tool(),
        clear(),
        f.mcp_call(&agent, "tasks_undo_delete", &restore),
    ] {
        assert_eq!(reply.tool_problem()["status"], 404, "{}", reply.text);
    }
    // A guest cannot allow an app to delete without asking, so Tasks never gets this one.
    let unasked = f.mcp_call(
        &agent,
        "tasks_delete_item",
        &json!({"id": id(&milk), "revision": 2, "idempotency_key": "denied"}),
    );
    assert_eq!(unasked.tool_problem()["type"], UNASKED, "{}", unasked.text);
    f.stop().await;
}

fn list(f: &Fixture, user: &str, name: &str) -> Value {
    let reply = f.rest(user, "POST", LISTS, Some(json!({"name": name})));
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body
}

fn names(f: &Fixture, user: &str) -> Vec<String> {
    rows(f, user, LISTS)
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap().to_owned())
        .collect()
}

fn add_to(f: &Fixture, user: &str, list: &Value, label: &str) -> Value {
    let body = json!({"label": label, "list_id": list["id"]});
    let reply = f.rest(user, "POST", SHOPPING, Some(body));
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body
}

fn delete_path(row: &Value) -> String {
    format!("{LISTS}/{}?revision={}", id(row), row["revision"])
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_empty_list_parity() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let trip = list(&f, &user, "Trip");
    let party = list(&f, &user, "Party");
    assert_eq!(trip["deletable"], true);
    for row in rows(&f, &user, LISTS).as_array().unwrap() {
        let named = row["legacy"].is_null() && row["kind"] == "shared";
        assert_eq!(row["deletable"], named, "{row}");
    }
    let gone = f.rest(&user, "DELETE", &delete_path(&trip), None);
    assert_eq!(gone.status, 200, "{}", gone.text);
    assert_eq!(gone.body, json!({"id": trip["id"]}));
    assert!(!names(&f, &user).contains(&"Trip".to_owned()));
    let filtered = format!("{SHOPPING}?list_id={}", id(&trip));
    let rename = format!("{LISTS}/{}", id(&trip));
    for (method, target, body) in [
        ("GET", filtered, None),
        (
            "POST",
            SHOPPING.to_owned(),
            Some(json!({"label": "Tent", "list_id": trip["id"]})),
        ),
        ("PUT", rename, Some(json!({"name": "Camp", "revision": 1}))),
        ("DELETE", delete_path(&trip), None),
    ] {
        let missing = f.rest(&user, method, &target, body);
        assert_eq!(missing.status, 404, "{method} {target}: {}", missing.text);
    }
    let deleted = f.mcp_agreed(
        &agent,
        "tasks_delete_list",
        &json!({"id": id(&party), "revision": 0, "idempotency_key": "party"}),
    );
    assert_eq!(deleted.structured()["id"], party["id"], "{}", deleted.text);
    assert!(!names(&f, &user).contains(&"Party".to_owned()));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_list_refusals() {
    const NOT_EMPTY: &str = "urn:stube:problem:tasks:list-not-empty";
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let trip = list(&f, &user, "Trip");
    let refused = |problem: &str| {
        let reply = f.rest(&user, "DELETE", &delete_path(&trip), None);
        assert_eq!(reply.status, 409, "{}", reply.text);
        assert_eq!(reply.problem(), problem);
    };
    let tent = add_to(&f, &user, &trip, "Tent");
    refused(NOT_EMPTY);
    let tent_path = format!("{SHOPPING}/{}", id(&tent));
    f.rest(
        &user,
        "PUT",
        &format!("{tent_path}/checked"),
        Some(json!({"checked": true, "revision": 0})),
    );
    refused(NOT_EMPTY);
    let tool = f.mcp_agreed(
        &agent,
        "tasks_delete_list",
        &json!({"id": id(&trip), "revision": 0, "idempotency_key": "full"}),
    );
    assert_eq!(tool.tool_problem()["type"], NOT_EMPTY, "{}", tool.text);
    f.rest(&user, "DELETE", &format!("{tent_path}?revision=1"), None);
    let pack = json!({"title": "Pack", "due_on": "2026-12-29", "assignee": f.account,
        "list_id": trip["id"]});
    assert_eq!(f.rest(&user, "POST", CHORES, Some(pack)).status, 201);
    refused(NOT_EMPTY);
    for row in rows(&f, &user, LISTS).as_array().unwrap() {
        if row["legacy"].is_string() {
            let original = f.rest(&user, "DELETE", &delete_path(row), None);
            assert_eq!(
                original.problem(),
                "urn:stube:problem:tasks:default-list",
                "{}",
                original.text
            );
        }
    }
    let spare = list(&f, &user, "Spare");
    let stale = format!("{LISTS}/{}?revision=9", id(&spare));
    assert_eq!(
        f.rest(&user, "DELETE", &stale, None).problem(),
        "urn:stube:problem:conflict"
    );
    f.join_other().await;
    let foreign = f.token("user", SCOPES, "/api", f.other);
    let path = delete_path(&spare);
    assert_eq!(f.rest(&foreign, "DELETE", &path, None).status, 404);
    let remove = || f.rest_with_idempotency(&user, "DELETE", &path, None, "spare");
    let first = remove();
    assert_eq!(first.status, 200, "{}", first.text);
    assert!(remove().idempotency_replayed());
    demote(&f).await;
    let denied = remove();
    assert_eq!(denied.status, 404, "{}", denied.text);
    let denied = f.mcp_call(
        &agent,
        "tasks_delete_list",
        &json!({"id": id(&trip), "revision": 0, "idempotency_key": "guest"}),
    );
    assert_eq!(denied.tool_problem()["type"], UNASKED, "{}", denied.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_revives_list() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let trip = list(&f, &user, "Trip");
    let tent = add_to(&f, &user, &trip, "Tent");
    let gone = f.rest(
        &user,
        "DELETE",
        &format!("{SHOPPING}/{}?revision=0", id(&tent)),
        None,
    );
    let removed = f.rest(&user, "DELETE", &delete_path(&trip), None);
    assert_eq!(removed.status, 200, "{}", removed.text);
    assert_eq!(undo(&f, &user, &gone.body).body, json!({"restored": 1}));
    let lists = rows(&f, &user, LISTS);
    let back = lists
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == trip["id"])
        .unwrap();
    assert_eq!(back["revision"], 2);
    assert_eq!(
        labels(&f, &user, &format!("{SHOPPING}?list_id={}", id(&trip))),
        ["Tent"]
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn purge_removes_expired_deletions() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let milk = item(&f, &user, "Milk");
    let bread = item(&f, &user, "Bread");
    let bins = chore(&f, &user, "Bins");
    let remove = |path: String| {
        f.rest(&user, "DELETE", &format!("{path}?revision=0"), None)
            .body
    };
    let old = remove(format!("{SHOPPING}/{}", id(&milk)));
    let recent = remove(format!("{SHOPPING}/{}", id(&bread)));
    let old_chore = remove(format!("{CHORES}/{}", id(&bins)));
    // A list goes once its tasks have, 30 days after it was deleted itself.
    let trip = list(&f, &user, "Trip");
    let tent = add_to(&f, &user, &trip, "Tent");
    remove(format!("{SHOPPING}/{}", id(&tent)));
    let spare = list(&f, &user, "Spare");
    for row in [&trip, &spare] {
        assert_eq!(f.rest(&user, "DELETE", &delete_path(row), None).status, 200);
    }
    let admin = sqlx::PgPool::connect(f.admin_url()).await.unwrap();
    for sql in [
        "UPDATE m_tasks.shopping_items SET deleted_at = now() - interval '31 days' WHERE label = 'Milk'",
        "UPDATE m_tasks.shopping_items SET deleted_at = now() - interval '29 days' WHERE label = 'Bread'",
        "UPDATE m_tasks.chores SET deleted_at = now() - interval '31 days'",
        "UPDATE m_tasks.shopping_items SET deleted_at = now() - interval '31 days' WHERE label = 'Tent'",
        "UPDATE m_tasks.lists SET deleted_at = now() - interval '31 days' WHERE name = 'Trip'",
    ] {
        sqlx::query(sql).execute(&admin).await.unwrap();
    }
    assert_eq!(undo(&f, &user, &old).status, 404);
    assert_eq!(undo(&f, &user, &old_chore).status, 404);
    let mut tx = f.db().instance_tx().await.unwrap();
    let due = sqlx::query(
        "UPDATE core.job_schedules SET next_run_at = now() WHERE name = 'tasks.purge-deleted'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(due.rows_affected(), 1, "the daily purge is scheduled");
    let count = "SELECT (SELECT count(*) FROM m_tasks.shopping_items)
        + (SELECT count(*) FROM m_tasks.chores)
        + (SELECT count(*) FROM m_tasks.lists WHERE legacy IS NULL AND account_id IS NULL)";
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let left: i64 = sqlx::query_scalar(count).fetch_one(&admin).await.unwrap();
        // Bread and the Spare list are still within their 30 days.
        if left == 2 {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "{left} rows left");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(undo(&f, &user, &recent).body, json!({"restored": 1}));
    f.stop().await;
}
