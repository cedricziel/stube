use super::*;
use stube_sdk::db::sqlx;

const RESOLVE: &str = "/api/v1/objects/resolve";

fn global(id: &str) -> String {
    format!("stube:tables:collection:{id}")
}

fn resolved(f: &Fixture, who: &Member<'_>, ids: &[String]) -> Value {
    let args = json!({"ids": ids});
    let rest = f.rest(&who.user, "POST", RESOLVE, Some(args.clone()));
    assert_eq!(rest.status, 200, "{}", rest.text);
    let mcp = f.mcp_call(&who.agent, "core_resolve", &args);
    assert!(
        mcp.body["result"]["isError"] != true && mcp.body.get("result").is_some(),
        "{}",
        mcp.text
    );
    assert_eq!(mcp.structured(), &rest.body, "{}", mcp.text);
    rest.body
}

fn assert_table(item: &Value, id: &str, title: &str) {
    assert_eq!(item["id"], global(id));
    assert_eq!(item["type"], "tables/collection");
    assert_eq!(item["title"], title);
    assert_eq!(item["icon"], "grid");
    assert_eq!(item["deep_link"], format!("/tables/table/{id}"));
    assert_eq!(item.get("subtitle"), None);
    assert!(
        item["updated_at"]
            .as_str()
            .is_some_and(|value| !value.is_empty()),
        "{item}"
    );
}

async fn reader<'a>(f: &'a Fixture, table_id: &str, revision: i64) -> (Member<'a>, Value) {
    let account = f.new_member().await;
    f.approve_account(account).await;
    let owner = Member::new(f, f.account);
    let shared = owner.change(true, false, (table_id, account, revision), Some("reader"));
    assert_eq!(shared["revision"].as_i64(), Some(revision + 1), "{shared}");
    (Member::new(f, account), shared)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn owner_and_reader_resolve_the_table_by_name() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let table = owner.write("tables_create", json!({"title":"Pantry"}), false);
    let id = table["id"].as_str().unwrap();
    let (reader, _) = reader(&f, id, table["revision"].as_i64().unwrap()).await;

    for who in [&owner, &reader] {
        let found = resolved(&f, who, &[global(id)]);
        assert_eq!(found["not_found"], json!([]), "{found}");
        let items = found["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{found}");
        assert_table(&items[0], id, "Pantry");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hidden_foreign_and_unscoped_tables_are_not_found() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let table = owner.write("tables_create", json!({"title":"Secret pantry"}), false);
    let id = table["id"].as_str().unwrap();
    let shown = resolved(&f, &owner, &[global(id)]);
    assert_table(&shown["items"][0], id, "Secret pantry");

    let unknown = global(&Uuid::now_v7().to_string());
    let outsider_account = f.new_member().await;
    f.approve_account(outsider_account).await;
    let outsider = Member::new(&f, outsider_account);
    let hidden = resolved(&f, &outsider, &[global(id), unknown.clone()]);
    assert_eq!(hidden["items"], json!([]), "{hidden}");
    assert_eq!(
        hidden["not_found"],
        json!([global(id), unknown]),
        "{hidden}"
    );

    // The same table from another household resolves as not found.
    f.join_other().await;
    toggle(&f, f.other, true).await;
    f.approve_client_in(f.account, CLIENT, f.other).await;
    let foreign = Member {
        f: &f,
        user: f.token("user", SCOPES, "/api", f.other),
        agent: f.token("agent", SCOPES, "/mcp", f.other),
    };
    let elsewhere = resolved(&f, &foreign, &[global(id)]);
    assert_eq!(elsewhere["items"], json!([]), "{elsewhere}");
    assert_eq!(elsewhere["not_found"], json!([global(id)]), "{elsewhere}");

    // Without tables:read the table stays an ID even when tables:write is held.
    let unreadable = Member {
        f: &f,
        user: f.token("user", "core:read tables:write", "/api", f.home),
        agent: f.token("agent", "core:read tables:write", "/mcp", f.home),
    };
    let unnamed = resolved(&f, &unreadable, &[global(id)]);
    assert_eq!(unnamed["items"], json!([]), "{unnamed}");
    assert_eq!(unnamed["not_found"], json!([global(id)]), "{unnamed}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deleted_and_disabled_tables_are_not_found() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let table = owner.write("tables_create", json!({"title":"Ghost"}), false);
    let id = table["id"].as_str().unwrap();
    let shown = resolved(&f, &owner, &[global(id)]);
    assert_table(&shown["items"][0], id, "Ghost");

    let admin = f.admin_pool().await;
    sqlx::query("DELETE FROM core.record_collections WHERE module = 'tables' AND id = $1")
        .bind(Uuid::parse_str(id).unwrap())
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let deleted = resolved(&f, &owner, &[global(id)]);
    assert_eq!(deleted["items"], json!([]), "{deleted}");
    assert_eq!(deleted["not_found"], json!([global(id)]), "{deleted}");

    let live = owner.write("tables_create", json!({"title":"Inventory"}), false);
    let live_id = live["id"].as_str().unwrap();
    let shown = resolved(&f, &owner, &[global(live_id)]);
    assert_table(&shown["items"][0], live_id, "Inventory");
    toggle(&f, f.home, false).await;
    let off = resolved(&f, &owner, &[global(live_id)]);
    assert_eq!(off["items"], json!([]), "{off}");
    assert_eq!(off["not_found"], json!([global(live_id)]), "{off}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn batch_with_hidden_table_still_returns_the_visible_one() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let hidden = owner.write("tables_create", json!({"title":"Hidden pantry"}), false);
    let visible = owner.write("tables_create", json!({"title":"Shared pantry"}), false);
    let (reader, _) = reader(
        &f,
        visible["id"].as_str().unwrap(),
        visible["revision"].as_i64().unwrap(),
    )
    .await;
    let hidden_id = hidden["id"].as_str().unwrap();
    let visible_id = visible["id"].as_str().unwrap();

    let found = resolved(&f, &reader, &[global(hidden_id), global(visible_id)]);
    let items = found["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{found}");
    assert_table(&items[0], visible_id, "Shared pantry");
    assert_eq!(found["not_found"], json!([global(hidden_id)]), "{found}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn table_is_not_newly_shareable_or_searchable() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let table = owner.write("tables_create", json!({"title":"Not shareable"}), false);
    let id = table["id"].as_str().unwrap();
    let shown = resolved(&f, &owner, &[global(id)]);
    assert_table(&shown["items"][0], id, "Not shareable");

    let subject = f.new_member().await;
    for (path, body) in [
        (
            "/api/v1/shares",
            json!({
                "object": global(id),
                "subject": format!("stube:core:account:{subject}"),
                "role": "viewer",
            }),
        ),
        (
            "/api/v1/share-links",
            json!({"object": global(id), "role": "viewer"}),
        ),
    ] {
        let refused = f.rest(&owner.user, "POST", path, Some(body));
        assert!(
            refused.status == 403 || refused.status == 404,
            "{path}: {} {}",
            refused.status,
            refused.text
        );
    }
    let search = f.rest(
        &owner.user,
        "GET",
        "/api/v1/search?query=Not%20shareable",
        None,
    );
    assert_eq!(search.status, 200, "{}", search.text);
    assert!(
        !search.text.contains(id),
        "a table newly appeared in search: {}",
        search.text
    );
    f.stop().await;
}
