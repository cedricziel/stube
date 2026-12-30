use std::sync::Arc;

use super::{Fixture, SCOPES, setup, stored_file};
use serde_json::{Value, json};

fn local_id(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

fn trash_path(space: &str) -> String {
    format!("/api/files/v1/spaces/{space}/trash")
}

fn node_path(id: &str) -> String {
    format!("/api/files/v1/nodes/{}", local_id(id))
}

fn home_space(f: &Fixture, token: &str, root: &str) -> String {
    let spaces = f.rest(token, "GET", "/api/files/v1/spaces", None);
    assert_eq!(spaces.status, 200, "{}", spaces.text);
    spaces.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|space| space["root"] == root)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn folder(f: &Fixture, token: &str, parent: &str, name: &str) -> String {
    let made = f.rest_with_idempotency(
        token,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent":parent,"name":name})),
        name,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    made.body["id"].as_str().unwrap().to_owned()
}

fn trash(f: &Fixture, token: &str, id: &str) {
    let reply = f.rest(token, "DELETE", &node_path(id), None);
    assert_eq!(reply.status, 204, "{}", reply.text);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_list_trash_matches_rest_with_pages() {
    let (f, user, agent, root) = setup().await;
    let outer = folder(&f, &user, &root, "Outer");
    let inner = folder(&f, &user, &outer, "Inner");
    let leaf = folder(&f, &user, &inner, "Leaf");
    let mut ids = Vec::new();
    for (parent, name) in [(&leaf, "One.txt"), (&root, "Two.txt"), (&root, "Three.txt")] {
        let made = f.mcp_call(
            &agent,
            "files_write",
            &json!({"parent":parent,"name":name,"content":name}),
        );
        assert!(made.structured()["id"].is_string(), "{}", made.text);
        ids.push(made.structured()["id"].as_str().unwrap().to_owned());
    }
    let listing = f.mcp_call(&agent, "files_list", &json!({"folder":root}));
    let item = listing.structured()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "Three.txt")
        .unwrap();
    let space = item["space"].as_str().unwrap().to_owned();
    assert_eq!(space, home_space(&f, &user, &root));
    for id in &ids {
        trash(&f, &user, id);
    }
    let path = trash_path(&space);
    let first = f.rest(&user, "GET", &format!("{path}?limit=2"), None);
    assert_eq!(first.status, 200, "{}", first.text);
    let items = first.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(
        (items[0]["name"].as_str(), items[1]["name"].as_str()),
        (Some("Three.txt"), Some("Two.txt"))
    );
    for field in [
        "original_path",
        "original_ancestor_ids",
        "trashed_at",
        "trashed_by",
        "purge_at",
    ] {
        assert!(items[0].get(field).is_some(), "missing {field}");
    }
    let cursor = first.body["next_cursor"].as_str().unwrap();
    let mcp = f.mcp_call(
        &agent,
        "files_list_trash",
        &json!({"space":space,"limit":2}),
    );
    assert_eq!(
        mcp.structured()["items"],
        first.body["items"],
        "{}",
        mcp.text
    );
    assert!(mcp.structured()["next_cursor"].is_string(), "{}", mcp.text);

    let second = f.rest(
        &user,
        "GET",
        &format!("{path}?limit=2&cursor={cursor}"),
        None,
    );
    assert_eq!(second.status, 200, "{}", second.text);
    assert_eq!(second.body["items"][0]["name"], "One.txt");
    assert_eq!(
        second.body["items"][0]["original_path"],
        "Home/Outer/Inner/Leaf/"
    );
    let ancestors = json!([root, outer, inner, leaf]);
    assert_eq!(second.body["items"][0]["parent"], leaf);
    assert_eq!(second.body["items"][0]["original_ancestor_ids"], ancestors);
    assert_eq!(second.body["next_cursor"], Value::Null);
    let next = f.mcp_call(
        &agent,
        "files_list_trash",
        &json!({"space":space,"limit":2,"cursor":cursor}),
    );
    assert_eq!(
        next.structured()["items"],
        second.body["items"],
        "{}",
        next.text
    );
    assert_eq!(
        next.structured()["items"][0]["original_path"],
        "Home/Outer/Inner/Leaf/"
    );
    assert_eq!(next.structured()["items"][0]["parent"], leaf);
    assert_eq!(
        next.structured()["items"][0]["original_ancestor_ids"],
        ancestors
    );
    assert_eq!(next.structured()["next_cursor"], Value::Null);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_list_trash_without_view_is_not_found() {
    let (f, owner, _, root) = setup().await;
    let space = home_space(&f, &owner, &root);
    let other = f.new_member().await;
    f.approve_account(other).await;
    let user = f.token_for(other, "user", SCOPES, "/api");
    let agent = f.token_for(other, "agent", SCOPES, "/mcp");

    let rest = f.rest(&user, "GET", &trash_path(&space), None);
    assert_eq!(rest.status, 404, "{}", rest.text);
    assert_eq!(rest.body["type"], "urn:stube:problem:not-found");
    let mcp = f.mcp_call(&agent, "files_list_trash", &json!({"space":space}));
    assert_eq!(mcp.tool_problem()["status"], 404, "{}", mcp.text);
    assert_eq!(mcp.tool_problem()["type"], "urn:stube:problem:not-found");
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_list_trash_works_with_read_only_scope() {
    let (f, owner, agent, root) = setup().await;
    let made = stored_file(&f, &agent, &root, "read.txt", b"body");
    trash(&f, &owner, made["id"].as_str().unwrap());
    let space = home_space(&f, &owner, &root);
    let user = f.token("user", "core:read files:read", "/api", f.home);
    let reader = f.token("agent", "core:read files:read", "/mcp", f.home);

    let rest = f.rest(&user, "GET", &trash_path(&space), None);
    assert_eq!(rest.status, 200, "{}", rest.text);
    let mcp = f.mcp_call(&reader, "files_list_trash", &json!({"space":space}));
    assert_eq!(
        mcp.structured()["items"],
        rest.body["items"],
        "{}",
        mcp.text
    );
    let listed = f.mcp_list(&reader);
    assert!(listed.text.contains("files_list_trash"), "{}", listed.text);
    assert!(!listed.text.contains("files_restore"), "{}", listed.text);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_list_trash_defaults_to_own_home_with_only_file_trashed() {
    let (f, user, agent, root) = setup().await;
    let made = stored_file(&f, &agent, &root, "only.txt", b"body");
    let gid = made["id"].as_str().unwrap();
    trash(&f, &user, gid);
    let mcp = f.mcp_call(&agent, "files_list_trash", &json!({}));
    let items = mcp.structured()["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", mcp.text);
    assert_eq!(items[0]["id"], gid);
    let space = home_space(&f, &user, &root);
    let rest = f.rest(&user, "GET", &trash_path(&space), None);
    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(items, rest.body["items"].as_array().unwrap());

    let other = f.new_member().await;
    f.approve_account(other).await;
    let other_agent = f.token_for(other, "agent", SCOPES, "/mcp");
    let empty = f.mcp_call(&other_agent, "files_list_trash", &json!({}));
    assert_eq!(empty.structured()["items"], json!([]), "{}", empty.text);
    Arc::into_inner(f).unwrap().stop().await;
}
