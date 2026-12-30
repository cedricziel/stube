use std::sync::Arc;

use super::parity::Reply;
use super::{Fixture, SCOPES, setup, stored_file};
use serde_json::{Value, json};
use stube_sdk::db::sqlx;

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

fn write_file(f: &Fixture, token: &str, parent: &str, name: &str, key: &str) -> String {
    let made = f.mcp_call(
        token,
        "files_write",
        &json!({
            "parent": parent,
            "name": name,
            "content": "body",
            "idempotency_key": key
        }),
    );
    assert!(made.structured()["id"].is_string(), "{}", made.text);
    made.structured()["id"].as_str().unwrap().to_owned()
}

fn restore_path(id: &str) -> String {
    format!("/api/files/v1/trash/{}/restore", local_id(id))
}

async fn restored_events(f: &Fixture, id: &str, kind: &str) -> i64 {
    let pool = f.admin_pool().await;
    let query = match kind {
        "file" => {
            "SELECT count(*) FROM core.events \
             WHERE type = 'dev.stube.files.file.restored' AND subject = $1"
        }
        "folder" => {
            "SELECT count(*) FROM core.events \
             WHERE type = 'dev.stube.files.folder.restored' AND subject = $1"
        }
        _ => unreachable!(),
    };
    sqlx::query_scalar(query)
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap()
}

fn restore_forms() -> Value {
    json!({"elicitation": {"form": {}}})
}

fn restore_question(f: &Fixture, token: &str, args: &Value) -> (String, Value) {
    let asked = f.mcp_call_params(
        token,
        "files_restore",
        json!({"arguments": args}),
        &restore_forms(),
    );
    let result = &asked.body["result"];
    assert_eq!(result["resultType"], "input_required", "{}", asked.text);
    let message = result["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap()
        .to_owned();
    (message, result["requestState"].clone())
}

fn restore_answer(f: &Fixture, token: &str, args: &Value, state: &Value, agree: bool) -> Reply {
    let action = if agree { "accept" } else { "decline" };
    let params = json!({
        "arguments": args,
        "requestState": state,
        "inputResponses": {"confirm": {"action": action, "content": {"confirm": agree}}}
    });
    f.mcp_call_params(token, "files_restore", params, &restore_forms())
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

#[tokio::test(flavor = "multi_thread")]
async fn files_restore_matches_rest_for_file_and_folder() {
    let (f, user, agent, root) = setup().await;
    let docs = folder(&f, &user, &root, "Docs");
    let one = stored_file(&f, &agent, &docs, "one.txt", b"same");
    let two = stored_file(&f, &agent, &docs, "two.txt", b"same");
    trash(&f, &user, one["id"].as_str().unwrap());
    trash(&f, &user, two["id"].as_str().unwrap());

    let rest = f.rest_with_idempotency(
        &user,
        "POST",
        &restore_path(one["id"].as_str().unwrap()),
        Some(json!({})),
        "restore-rest",
    );
    assert_eq!(rest.status, 200, "{}", rest.text);
    let args = json!({"id":two["id"],"idempotency_key":"restore-mcp"});
    let mcp = f.mcp_agreed(&agent, "files_restore", &args);
    assert_eq!(mcp.structured()["id"], two["id"], "{}", mcp.text);
    let replay = f.mcp_call(&agent, "files_restore", &args);
    assert!(replay.tool_problem().is_null(), "{}", replay.text);
    assert_eq!(replay.structured(), mcp.structured());
    for field in [
        "kind",
        "space",
        "parent",
        "size",
        "media_type",
        "origin",
        "version",
        "content_version",
        "available",
    ] {
        assert_eq!(mcp.structured()[field], rest.body[field], "{field}");
    }
    assert_eq!(
        (
            rest.body["name"].as_str(),
            mcp.structured()["name"].as_str()
        ),
        (Some("one.txt"), Some("two.txt"))
    );
    assert_eq!(
        (
            rest.body["parent"].as_str(),
            mcp.structured()["parent"].as_str()
        ),
        (Some(docs.as_str()), Some(docs.as_str()))
    );
    assert_eq!(
        restored_events(&f, two["id"].as_str().unwrap(), "file").await,
        1
    );

    let old = folder(&f, &user, &root, "Old");
    let inside = stored_file(&f, &agent, &old, "inside.txt", b"body");
    trash(&f, &user, &old);
    let restored = f.mcp_agreed(
        &agent,
        "files_restore",
        &json!({"id":old,"idempotency_key":"restore-folder"}),
    );
    assert_eq!(restored.structured()["kind"], "folder", "{}", restored.text);
    assert_eq!(restored.structured()["parent"], root.as_str());
    let reachable = f.rest(
        &user,
        "GET",
        &node_path(inside["id"].as_str().unwrap()),
        None,
    );
    assert_eq!(reachable.status, 200, "{}", reachable.text);
    assert_eq!(restored_events(&f, &old, "folder").await, 1);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_restore_explicit_parent_and_conflict_rename() {
    let (f, user, agent, root) = setup().await;
    let docs = folder(&f, &user, &root, "Docs");
    let target = folder(&f, &user, &root, "Target");
    let moved = stored_file(&f, &agent, &docs, "moved.txt", b"same");
    trash(&f, &user, moved["id"].as_str().unwrap());
    let explicit = f.mcp_agreed(
        &agent,
        "files_restore",
        &json!({"id":moved["id"],"parent":target.as_str(),"idempotency_key":"restore-parent"}),
    );
    assert_eq!(
        explicit.structured()["parent"],
        target.as_str(),
        "{}",
        explicit.text
    );
    let placed = f.rest(
        &user,
        "GET",
        &node_path(moved["id"].as_str().unwrap()),
        None,
    );
    assert_eq!(placed.body["parent"], target.as_str(), "{}", placed.text);

    let clash = stored_file(&f, &agent, &docs, "clash.txt", b"old");
    trash(&f, &user, clash["id"].as_str().unwrap());
    let new = f.mcp_call(
        &agent,
        "files_write",
        &json!({"parent":docs,"name":"clash.txt","content":"new","idempotency_key":"clash-new"}),
    );
    assert!(new.structured()["id"].is_string(), "{}", new.text);
    let failed = f.mcp_agreed(
        &agent,
        "files_restore",
        &json!({"id":clash["id"],"on_conflict":"fail"}),
    );
    assert_eq!(failed.tool_problem()["status"], 409, "{}", failed.text);
    assert_eq!(
        failed.tool_problem()["type"],
        "urn:stube:problem:files:name-conflict"
    );
    let rename = json!({"id":clash["id"],"idempotency_key":"restore-clash"});
    let renamed = f.mcp_agreed(&agent, "files_restore", &rename);
    assert_eq!(
        renamed.structured()["name"],
        "clash (1).txt",
        "{}",
        renamed.text
    );
    let retry = f.mcp_call(&agent, "files_restore", &rename);
    assert!(retry.tool_problem().is_null(), "{}", retry.text);
    assert_eq!(retry.structured(), renamed.structured(), "{}", retry.text);
    assert_eq!(
        restored_events(&f, clash["id"].as_str().unwrap(), "file").await,
        1
    );
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_restore_without_delete_or_edit_is_forbidden() {
    let (f, user, agent, root) = setup().await;
    let bob = f.new_member().await;
    f.approve_account(bob).await;
    let subject = format!("stube:core:account:{}", bob.uuid());
    let made = f.rest_with_idempotency(
        &user,
        "POST",
        "/api/v1/shares",
        Some(json!({"object":root,"subject":subject,"role":"viewer"})),
        "share-root",
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let space = home_space(&f, &user, &root);
    let file = stored_file(&f, &agent, &root, "team.txt", b"body");
    let gid = file["id"].as_str().unwrap();
    trash(&f, &user, gid);
    let bob_user = f.token_for(bob, "user", SCOPES, "/api");
    let bob_agent = f.token_for(bob, "agent", SCOPES, "/mcp");
    let listed = f.rest(&bob_user, "GET", &trash_path(&space), None);
    assert_eq!(listed.status, 200, "{}", listed.text);
    assert_eq!(listed.body["items"][0]["id"], gid);

    let rest = f.rest(&bob_user, "POST", &restore_path(gid), Some(json!({})));
    assert_eq!(rest.status, 403, "{}", rest.text);
    assert_eq!(rest.body["type"], "urn:stube:problem:forbidden");
    let args = json!({"id":gid,"idempotency_key":"denied-question"});
    let (message, state) = restore_question(&f, &bob_agent, &args);
    assert!(message.contains("team.txt"), "{message}");
    let declined = restore_answer(&f, &bob_agent, &args, &state, false);
    assert_eq!(
        declined.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-declined",
        "{}",
        declined.text
    );
    let still = f.rest(&user, "GET", &node_path(gid), None);
    assert_eq!(still.status, 404, "{}", still.text);
    let (_, state) = restore_question(&f, &bob_agent, &args);
    let mcp = restore_answer(&f, &bob_agent, &args, &state, true);
    assert_eq!(mcp.tool_problem()["status"], 403, "{}", mcp.text);
    assert_eq!(mcp.tool_problem()["type"], "urn:stube:problem:forbidden");
    let still = f.rest(&user, "GET", &node_path(gid), None);
    assert_eq!(still.status, 404, "{}", still.text);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_restore_without_target_edit_is_forbidden() {
    let (f, alice, _, alice_root) = setup().await;
    let bob = f.new_member().await;
    f.approve_account(bob).await;
    let alice_folder = folder(&f, &alice, &alice_root, "Alice Folder");
    let share = f.rest_with_idempotency(
        &alice,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object":alice_folder,
            "subject":format!("stube:core:account:{}", bob.uuid()),
            "role":"viewer"
        })),
        "share-alice-folder",
    );
    assert_eq!(share.status, 201, "{}", share.text);
    let bob_user = f.token_for(bob, "user", SCOPES, "/api");
    let bob_agent = f.token_for(bob, "agent", SCOPES, "/mcp");
    let spaces = f.rest(&bob_user, "GET", "/api/files/v1/spaces", None);
    assert_eq!(spaces.status, 200, "{}", spaces.text);
    let home = spaces.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "home")
        .unwrap()
        .clone();
    let bob_space = home["id"].as_str().unwrap();
    let bob_root = home["root"].as_str().unwrap();
    let file = stored_file(&f, &bob_agent, bob_root, "bobs.txt", b"body");
    let gid = file["id"].as_str().unwrap();
    trash(&f, &bob_user, gid);

    let body = json!({"parent":alice_folder.as_str()});
    let rest = f.rest(&bob_user, "POST", &restore_path(gid), Some(body));
    assert_eq!(rest.status, 403, "{}", rest.text);
    assert_eq!(rest.body["type"], "urn:stube:problem:forbidden");
    let mcp = f.mcp_agreed(
        &bob_agent,
        "files_restore",
        &json!({"id":gid,"parent":alice_folder.as_str()}),
    );
    assert_eq!(mcp.tool_problem()["status"], 403, "{}", mcp.text);
    assert_eq!(mcp.tool_problem()["type"], "urn:stube:problem:forbidden");
    let listed = f.rest(&bob_user, "GET", &trash_path(bob_space), None);
    assert_eq!(listed.status, 200, "{}", listed.text);
    assert!(
        listed.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == gid),
        "{}",
        listed.text
    );
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_restore_needs_write_scope() {
    let (f, user, agent, root) = setup().await;
    let file = stored_file(&f, &agent, &root, "locked.txt", b"body");
    let gid = file["id"].as_str().unwrap();
    trash(&f, &user, gid);
    let read_user = f.token("user", "core:read files:read", "/api", f.home);
    let read_agent = f.token("agent", "core:read files:read", "/mcp", f.home);
    let rest = f.rest(&read_user, "POST", &restore_path(gid), Some(json!({})));
    assert_eq!(rest.status, 403, "{}", rest.text);
    assert_eq!(rest.body["type"], "urn:stube:problem:forbidden");
    let mcp = f.mcp_call(&read_agent, "files_restore", &json!({"id":gid}));
    assert_eq!(mcp.status, 403, "{}", mcp.text);
    assert_eq!(mcp.problem(), "urn:stube:problem:forbidden", "{}", mcp.text);
    assert!(!f.mcp_list(&read_agent).text.contains("files_restore"));
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_restore_replays_once_and_hides_revoked_result() {
    let (f, user, agent, root) = setup().await;
    let bob = f.new_member().await;
    f.approve_account(bob).await;
    let subject = format!("stube:core:account:{}", bob.uuid());
    let made = f.rest_with_idempotency(
        &user,
        "POST",
        "/api/v1/shares",
        Some(json!({"object":root,"subject":subject,"role":"editor"})),
        "share-root",
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let share_id = made.body["id"].as_str().unwrap();
    let file = stored_file(&f, &agent, &root, "Replay.txt", b"body");
    let gid = file["id"].as_str().unwrap();
    trash(&f, &user, gid);
    let bob_agent = f.token_for(bob, "agent", SCOPES, "/mcp");
    let args = json!({"id":gid,"idempotency_key":"restore-shared"});
    let first = f.mcp_agreed(&bob_agent, "files_restore", &args);
    assert_eq!(first.structured()["id"], gid, "{}", first.text);
    assert_eq!(restored_events(&f, gid, "file").await, 1);
    let retry = f.mcp_call(&bob_agent, "files_restore", &args);
    assert!(retry.tool_problem().is_null(), "{}", retry.text);
    assert_eq!(retry.structured(), first.structured(), "{}", retry.text);
    assert_eq!(
        restored_events(&f, gid, "file").await,
        1,
        "no second restore event"
    );

    let revoke = f.rest_with_idempotency(
        &user,
        "DELETE",
        &format!("/api/v1/shares/{share_id}"),
        None,
        "revoke-share",
    );
    assert_eq!(revoke.status, 204, "{}", revoke.text);
    let denied = f.mcp_call(&bob_agent, "files_restore", &args);
    assert_eq!(denied.tool_problem()["status"], 404, "{}", denied.text);
    assert_eq!(denied.tool_problem()["type"], "urn:stube:problem:not-found");
    assert!(!denied.text.contains("Replay.txt"), "{}", denied.text);
    assert_eq!(restored_events(&f, gid, "file").await, 1);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_restore_requires_confirmation_and_names_destinations() {
    let (f, user, agent, root) = setup().await;
    let docs = folder(&f, &user, &root, "Docs");
    let target = folder(&f, &user, &root, "Target");
    let explicit = stored_file(&f, &agent, &docs, "explicit.txt", b"body");
    let original = stored_file(&f, &agent, &docs, "original.txt", b"body");
    trash(&f, &user, explicit["id"].as_str().unwrap());
    trash(&f, &user, original["id"].as_str().unwrap());

    let refused = f.mcp_call(&agent, "files_restore", &json!({"id":explicit["id"]}));
    assert_eq!(
        refused.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-required",
        "{}",
        refused.text
    );
    assert_eq!(refused.tool_problem()["status"], 403);
    let still = f.rest(
        &user,
        "GET",
        &node_path(explicit["id"].as_str().unwrap()),
        None,
    );
    assert_eq!(still.status, 404, "{}", still.text);

    let explicit_args = json!({
        "id": explicit["id"],
        "parent": target.as_str(),
        "idempotency_key": "explicit-confirm"
    });
    let (message, state) = restore_question(&f, &agent, &explicit_args);
    assert!(
        message.contains("explicit.txt")
            && message.contains("into Target")
            && message.contains("Anyone who can view the destination folder can see this item.")
            && !message.contains(';'),
        "{message}"
    );
    let accepted = restore_answer(&f, &agent, &explicit_args, &state, true);
    assert_eq!(
        accepted.structured()["parent"],
        target.as_str(),
        "{}",
        accepted.text
    );

    let original_args = json!({
        "id": original["id"],
        "idempotency_key": "original-confirm"
    });
    let (message, state) = restore_question(&f, &agent, &original_args);
    assert!(
        message.contains("original.txt")
            && message.contains("into Docs")
            && message.contains("Home main folder")
            && message.contains("gone before you confirm")
            && message.contains("Anyone who can view the destination folder can see this item."),
        "{message}"
    );
    let declined = restore_answer(&f, &agent, &original_args, &state, false);
    assert_eq!(
        declined.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-declined",
        "{}",
        declined.text
    );
    let still = f.rest(
        &user,
        "GET",
        &node_path(original["id"].as_str().unwrap()),
        None,
    );
    assert_eq!(still.status, 404, "{}", still.text);
    let (_, state) = restore_question(&f, &agent, &original_args);
    let restored = restore_answer(&f, &agent, &original_args, &state, true);
    assert_eq!(
        restored.structured()["parent"],
        docs.as_str(),
        "{}",
        restored.text
    );
    let live = f.rest(
        &user,
        "GET",
        &node_path(original["id"].as_str().unwrap()),
        None,
    );
    assert_eq!(live.status, 200, "{}", live.text);

    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_restore_approval_fallback_and_long_names() {
    let (f, user, agent, root) = setup().await;
    let gone = folder(&f, &user, &root, "Gone");
    let fallback = stored_file(&f, &agent, &gone, "fallback.txt", b"body");
    trash(&f, &user, fallback["id"].as_str().unwrap());
    trash(&f, &user, &gone);
    let fallback_args = json!({
        "id": fallback["id"],
        "idempotency_key": "fallback-confirm"
    });
    let (message, state) = restore_question(&f, &agent, &fallback_args);
    assert!(
        message.contains("fallback.txt")
            && message.contains("Home (main folder)")
            && message.contains("Anyone who can view the destination folder can see this item."),
        "{message}"
    );
    let restored = restore_answer(&f, &agent, &fallback_args, &state, true);
    assert_eq!(
        restored.structured()["parent"],
        root.as_str(),
        "{}",
        restored.text
    );

    let long_dest_name = "é".repeat(115);
    let long_dest = f.rest_with_idempotency(
        &user,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent":root,"name":long_dest_name})),
        "long-folder",
    );
    assert_eq!(long_dest.status, 201, "{}", long_dest.text);
    let long_dest = long_dest.body["id"].as_str().unwrap().to_owned();
    let long_item_name = format!("{}.txt", "é".repeat(115));
    let long_item = f.mcp_call(
        &agent,
        "files_write",
        &json!({
            "parent": long_dest,
            "name": long_item_name,
            "content": "x",
            "idempotency_key": "long-item"
        }),
    );
    assert!(
        long_item.structured()["id"].is_string(),
        "{}",
        long_item.text
    );
    trash(&f, &user, long_item.structured()["id"].as_str().unwrap());
    let long_args = json!({
        "id": long_item.structured()["id"],
        "parent": long_dest
    });
    let (message, _) = restore_question(&f, &agent, &long_args);
    assert!(
        message.contains(&format!("{}…", "é".repeat(27))),
        "{message}"
    );
    assert!(
        message.contains(&format!("{}…", "é".repeat(60))),
        "{message}"
    );
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_restore_confirmation_re_resolves_parent_and_edit() {
    let (f, user, agent, root) = setup().await;
    let docs = folder(&f, &user, &root, "Docs");
    let moved = stored_file(&f, &agent, &docs, "nested.txt", b"body");
    trash(&f, &user, moved["id"].as_str().unwrap());
    let args = json!({"id":moved["id"],"idempotency_key":"pending-parent"});
    let (message, state) = restore_question(&f, &agent, &args);
    assert!(
        message.contains("nested.txt")
            && message.contains("Docs")
            && message.contains("Home main folder"),
        "{message}"
    );
    trash(&f, &user, &docs);
    let accepted = restore_answer(&f, &agent, &args, &state, true);
    assert_eq!(
        accepted.structured()["parent"],
        root.as_str(),
        "{}",
        accepted.text
    );
    assert_eq!(accepted.structured()["id"], moved["id"]);
    assert_eq!(
        restored_events(&f, moved["id"].as_str().unwrap(), "file").await,
        1
    );
    let live = f.rest(
        &user,
        "GET",
        &node_path(moved["id"].as_str().unwrap()),
        None,
    );
    assert_eq!(live.status, 200, "{}", live.text);
    assert_eq!(live.body["parent"], root.as_str());

    let bob = f.new_member().await;
    f.approve_account(bob).await;
    let bob_user = f.token_for(bob, "user", SCOPES, "/api");
    let bob_agent = f.token_for(bob, "agent", SCOPES, "/mcp");
    let spaces = f.rest(&bob_user, "GET", "/api/files/v1/spaces", None);
    let home = spaces.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "home")
        .unwrap()
        .clone();
    let bob_root = home["root"].as_str().unwrap();
    let bob_space = home["id"].as_str().unwrap();
    let shared = folder(&f, &user, &root, "Shared");
    let share = f.rest_with_idempotency(
        &user,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object":shared,
            "subject":format!("stube:core:account:{}", bob.uuid()),
            "role":"editor"
        })),
        "share-shared",
    );
    assert_eq!(share.status, 201, "{}", share.text);
    let share_id = share.body["id"].as_str().unwrap().to_owned();
    let bob_file = stored_file(&f, &bob_agent, bob_root, "bob.txt", b"body");
    let gid = bob_file["id"].as_str().unwrap();
    trash(&f, &bob_user, gid);
    let denied_args = json!({"id":gid,"parent":shared,"idempotency_key":"revoked-edit"});
    let (message, state) = restore_question(&f, &bob_agent, &denied_args);
    assert!(
        message.contains("bob.txt") && message.contains("Shared"),
        "{message}"
    );
    let revoke = f.rest_with_idempotency(
        &user,
        "DELETE",
        &format!("/api/v1/shares/{share_id}"),
        None,
        "revoke-shared",
    );
    assert_eq!(revoke.status, 204, "{}", revoke.text);
    let denied = restore_answer(&f, &bob_agent, &denied_args, &state, true);
    assert_eq!(denied.tool_problem()["status"], 404, "{}", denied.text);
    assert_eq!(denied.tool_problem()["type"], "urn:stube:problem:not-found");
    let still = f.rest(&bob_user, "GET", &node_path(gid), None);
    assert_eq!(still.status, 404, "{}", still.text);
    let listed = f.rest(&bob_user, "GET", &trash_path(bob_space), None);
    assert!(
        listed.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == gid),
        "{}",
        listed.text
    );
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_restore_approval_invariant_for_hidden_original_parent() {
    let (f, user, agent, root) = setup().await;
    let docs = folder(&f, &user, &root, "Docs");
    let outer = folder(&f, &user, &root, "Outer");
    let inner = folder(&f, &user, &outer, "Inner");
    let root_item = write_file(&f, &agent, &root, "Home", "root-home");
    let direct = write_file(&f, &agent, &docs, "Home", "docs-home");
    let nested = stored_file(&f, &agent, &inner, "nested.txt", b"body");
    let bob = f.new_member().await;
    f.approve_account(bob).await;
    let subject = format!("stube:core:account:{}", bob.uuid());
    for (object, key) in [
        (root_item.as_str(), "share-root-item"),
        (direct.as_str(), "share-direct"),
        (inner.as_str(), "share-inner"),
    ] {
        let share = f.rest_with_idempotency(
            &user,
            "POST",
            "/api/v1/shares",
            Some(json!({"object":object,"subject":subject,"role":"editor"})),
            key,
        );
        assert_eq!(share.status, 201, "{}", share.text);
    }
    trash(&f, &user, &root_item);
    trash(&f, &user, &direct);
    trash(&f, &user, nested["id"].as_str().unwrap());
    let bob_agent = f.token_for(bob, "agent", SCOPES, "/mcp");
    let question = |args| restore_question(&f, &bob_agent, &args).0;
    let root_before = question(json!({
        "id": &root_item, "idempotency_key": "root-before"
    }));
    let direct_before = question(json!({
        "id": &direct, "idempotency_key": "direct-before"
    }));
    let expected = |id: &str| {
        format!(
            "Restore from trash: \"Home into its original folder, or the main folder if that folder is gone. Anyone who can view the destination folder can see this item.\" ({id})"
        )
    };
    assert_eq!(root_before, expected(&root_item));
    assert_eq!(direct_before, expected(&direct));
    assert_eq!(
        root_before.replace(&root_item, "ITEM_ID"),
        direct_before.replace(&direct, "ITEM_ID")
    );

    let nested_before = question(json!({
        "id": nested["id"], "idempotency_key": "nested-before"
    }));
    assert!(
        nested_before.contains(
            "nested.txt into Inner, or the main folder if that folder is gone. Anyone who can view the destination folder can see this item."
        ),
        "{nested_before}"
    );
    trash(&f, &user, &outer);
    let nested_after = question(json!({
        "id": nested["id"], "idempotency_key": "nested-after"
    }));
    assert_eq!(nested_before, nested_after);
    trash(&f, &user, &docs);
    let direct_after = question(json!({
        "id": &direct, "idempotency_key": "direct-after"
    }));
    assert_eq!(direct_before, direct_after);
    for message in [&root_before, &direct_after, &nested_after] {
        assert!(!message.contains("Docs"), "{message}");
        assert!(!message.contains("Outer"), "{message}");
        assert!(
            message.contains("Anyone who can view the destination folder can see this item."),
            "{message}"
        );
    }
    Arc::into_inner(f).unwrap().stop().await;
}
