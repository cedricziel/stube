//! Finding lists, items and chores through household search on the real server.
#![cfg(feature = "tasks")]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::time::Duration;

use parity::Fixture;
use serde_json::{Value, json};
use stube_db::ModuleTxSource;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{TxScope, TxSource as _};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write tasks:read tasks:write";
const API: &str = "/api/tasks/v1";

async fn setup() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_tasks::Tasks::default())]).await
}

fn send(f: &Fixture, user: &str, method: &str, path: &str, body: Option<Value>) -> Value {
    let reply = f.rest(user, method, &format!("{API}{path}"), body);
    assert!(reply.status < 300, "{method} {path}: {}", reply.text);
    reply.body
}

/// A list holding one item and one chore.
fn seed(f: &Fixture, user: &str) -> (Value, Value, Value) {
    let list = send(f, user, "POST", "/lists", Some(json!({"name": "Glacier"})));
    let item = json!({"label": "Crampons", "list_id": list["id"]});
    let item = send(f, user, "POST", "/shopping", Some(item));
    let chore = json!({"title": "Waxing", "due_on": "2026-12-29", "assignee": f.account,
        "list_id": list["id"]});
    let chore = send(f, user, "POST", "/chores", Some(chore));
    (list, item, chore)
}

/// The hits for `query` as `type local-id deep-link title`.
fn hits(f: &Fixture, user: &str, query: &str) -> Vec<String> {
    let reply = f.rest(
        user,
        "GET",
        &format!("/api/v1/search?mode=lexical&query={query}"),
        None,
    );
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| {
            let text = |field: &str| hit[field].as_str().unwrap().to_owned();
            let id = text("id");
            let local = id.rsplit(':').next().unwrap();
            format!(
                "{} {local} {} {}",
                text("type"),
                text("deep_link"),
                text("title")
            )
        })
        .collect()
}

/// Waits until the index job has made `query` answer `want`.
async fn finds(f: &Fixture, user: &str, query: &str, want: &[String]) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while hits(f, user, query) != want {
        assert!(
            tokio::time::Instant::now() < deadline,
            "{query}: {:?}",
            hits(f, user, query)
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn hit(kind: &str, row: &Value, list: &Value, title: &str) -> String {
    let id = row["id"].as_str().unwrap();
    let list = list["id"].as_str().unwrap();
    format!("tasks/{kind} {id} /tasks/lists/stube:tasks:list:{list} {title}")
}

fn id(row: &Value) -> &str {
    row["id"].as_str().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn tasks_are_searchable() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let (list, item, chore) = seed(&f, &user);
    let found = hit("list", &list, &list, "Glacier");
    finds(&f, &user, "Glacier", &[found]).await;
    finds(
        &f,
        &user,
        "Crampons",
        &[hit("item", &item, &list, "Crampons")],
    )
    .await;
    finds(
        &f,
        &user,
        "Waxing",
        &[hit("chore", &chore, &list, "Waxing")],
    )
    .await;

    let path = format!("/lists/{}", id(&list));
    let body = json!({"name": "Summit", "revision": 0});
    send(&f, &user, "PUT", &path, Some(body));
    let path = format!("/shopping/{}", id(&item));
    let body = json!({"label": "Harness", "revision": 0});
    send(&f, &user, "PUT", &path, Some(body));
    let path = format!("/chores/{}", id(&chore));
    let body = json!({"title": "Sharpening", "due_on": "2026-12-29",
        "assignee": f.account, "revision": 0});
    send(&f, &user, "PUT", &path, Some(body));
    finds(&f, &user, "Summit", &[hit("list", &list, &list, "Summit")]).await;
    finds(
        &f,
        &user,
        "Harness",
        &[hit("item", &item, &list, "Harness")],
    )
    .await;
    let found = hit("chore", &chore, &list, "Sharpening");
    finds(&f, &user, "Sharpening", &[found]).await;
    for old in ["Glacier", "Crampons", "Waxing"] {
        finds(&f, &user, old, &[]).await;
    }

    // The original lists appear with their first read.
    let lists = send(&f, &user, "GET", "/lists", None);
    let chores = lists["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["legacy"] == "chores")
        .unwrap();
    finds(
        &f,
        &user,
        "Chores",
        &[hit("list", chores, chores, "Chores")],
    )
    .await;
    f.stop().await;
}

/// A client with German words shows the German name of a first list that nobody renamed,
/// and knows it by this text of the hit.
#[tokio::test(flavor = "multi_thread")]
async fn an_untouched_first_list_is_found_under_its_german_name() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let lists = send(&f, &user, "GET", "/lists", None);
    let first = |legacy: &str| {
        lists["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["legacy"] == legacy)
            .unwrap()
            .clone()
    };
    for (legacy, german, stored) in [
        ("shopping", "Einkaufen", "Shopping"),
        ("chores", "Hausarbeit", "Chores"),
    ] {
        let list = first(legacy);
        finds(&f, &user, german, &[hit("list", &list, &list, stored)]).await;
        let reply = f.rest(
            &user,
            "GET",
            &format!("/api/v1/search?mode=lexical&query={german}"),
            None,
        );
        let snippet = reply.body["items"][0]["snippet"].as_str().unwrap();
        assert_eq!(snippet.replace("<b>", "").replace("</b>", ""), german);
    }

    let shopping = first("shopping");
    let path = format!("/lists/{}", id(&shopping));
    let body = json!({"name": "Markt", "revision": shopping["revision"]});
    send(&f, &user, "PUT", &path, Some(body));
    finds(
        &f,
        &user,
        "Markt",
        &[hit("list", &shopping, &shopping, "Markt")],
    )
    .await;
    finds(&f, &user, "Einkaufen", &[]).await;
    // Only the household's first lists have a German name, whatever others are called.
    let own = send(
        &f,
        &user,
        "POST",
        "/lists",
        Some(json!({"name": "Shopping"})),
    );
    finds(
        &f,
        &user,
        "Shopping",
        &[hit("list", &own, &own, "Shopping")],
    )
    .await;
    finds(&f, &user, "Einkaufen", &[]).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn search_follows_delete_and_undo() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let (list, item, chore) = seed(&f, &user);
    let crampons = [hit("item", &item, &list, "Crampons")];
    let waxing = [hit("chore", &chore, &list, "Waxing")];
    let glacier = [hit("list", &list, &list, "Glacier")];
    finds(&f, &user, "Crampons", &crampons).await;

    let path = format!("/shopping/{}/checked", id(&item));
    let body = json!({"checked": true, "revision": 0});
    send(&f, &user, "PUT", &path, Some(body));
    let clear = json!({"list_id": list["id"]});
    let cleared = send(&f, &user, "POST", "/shopping/clear-completed", Some(clear));
    finds(&f, &user, "Crampons", &[]).await;
    let path = format!("/chores/{}?revision=0", id(&chore));
    let removed = send(&f, &user, "DELETE", &path, None);
    finds(&f, &user, "Waxing", &[]).await;
    let path = format!("/lists/{}?revision=0", id(&list));
    send(&f, &user, "DELETE", &path, None);
    finds(&f, &user, "Glacier", &[]).await;

    let undo = |deletion: &Value| {
        let id = deletion["deletion_id"].as_str().unwrap();
        send(&f, &user, "POST", &format!("/deletions/{id}/restore"), None)
    };
    undo(&removed);
    finds(&f, &user, "Waxing", &waxing).await;
    // The list came back with its task.
    finds(&f, &user, "Glacier", &glacier).await;
    undo(&cleared);
    finds(&f, &user, "Crampons", &crampons).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn search_hides_tasks_from_guests() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let (list, item, _) = seed(&f, &user);
    finds(
        &f,
        &user,
        "Crampons",
        &[hit("item", &item, &list, "Crampons")],
    )
    .await;
    f.join_other().await;
    let foreign = f.token("user", SCOPES, "/api", f.other);
    for query in ["Glacier", "Crampons", "Waxing"] {
        assert_eq!(hits(&f, &foreign, query), Vec::<String>::new());
    }
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for query in ["Glacier", "Crampons", "Waxing"] {
        assert_eq!(hits(&f, &user, query), Vec::<String>::new());
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn existing_tasks_are_indexed() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let (list, item, chore) = seed(&f, &user);
    let crampons = [hit("item", &item, &list, "Crampons")];
    finds(&f, &user, "Crampons", &crampons).await;

    // The household as it was before the upgrade: tasks, and no document or version.
    let mut search = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "search.test"))
        .await
        .unwrap();
    for table in ["core.search_documents", "core.search_source_versions"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE kind LIKE 'tasks/%'"
        )))
        .execute(search.conn())
        .await
        .unwrap();
    }
    search.commit().await.unwrap();
    finds(&f, &user, "Crampons", &[]).await;

    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         VALUES ($2, $1, 'default', 'core.search-versions', 'core', '{}', 'pending')",
    )
    .bind(f.home)
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs', 'default')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    finds(&f, &user, "Crampons", &crampons).await;
    finds(
        &f,
        &user,
        "Waxing",
        &[hit("chore", &chore, &list, "Waxing")],
    )
    .await;
    finds(
        &f,
        &user,
        "Glacier",
        &[hit("list", &list, &list, "Glacier")],
    )
    .await;
    f.stop().await;
}
