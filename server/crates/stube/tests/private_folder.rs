//! Rebuild a private family share on a managed Home copy (Files task 32.1a).
#![cfg(feature = "files")]
#![expect(
    clippy::unwrap_used,
    reason = "unexpected response shapes fail the test"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_sdk::GlobalId;

const SCOPES: &str = "core:read core:write files:read files:write";
const SHARES: &str = "/api/v1/shares";

fn id(item: &Value) -> GlobalId {
    item["id"].as_str().unwrap().parse().unwrap()
}

fn upload(f: &Fixture, token: &str, text: &str) -> Value {
    let reply = f.rest_with_headers(
        token,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", text.len().to_string()),
            ("Content-Type", "text/plain".to_owned()),
        ],
        Some(text),
    );
    assert_eq!(reply.status, 201, "{}", reply.text);
    json!({"blob": reply.body["blake3"]})
}

fn create(f: &Fixture, owner: &str, path: &str, body: Value, key: &str) -> GlobalId {
    let reply = f.rest_with_idempotency(owner, "POST", path, Some(body), key);
    assert_eq!(reply.status, 201, "{}", reply.text);
    id(&reply.body)
}

fn received(f: &Fixture, token: &str) -> Value {
    let reply = f.rest(token, "GET", "/api/v1/shares?subject=me", None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body["items"].clone()
}

fn hidden(reply: &Reply) {
    assert_eq!(reply.status, 404, "{}", reply.text);
    assert_eq!(reply.body["type"], "urn:stube:problem:not-found");
}

fn contents(f: &Fixture, token: &str, path: &str, expected: &str) {
    let reply = f.rest(token, "GET", path, None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    assert_eq!(reply.text, expected);
}

fn home_copy(f: &Fixture, owner: &str) -> (GlobalId, GlobalId) {
    let spaces = f.rest(owner, "GET", "/api/files/v1/spaces", None);
    assert_eq!(spaces.status, 200, "{}", spaces.text);
    let root = &spaces.body["items"][0]["root"];
    let source = create(
        f,
        owner,
        "/api/files/v1/folders",
        json!({"parent": root, "name": "Original"}),
        "original",
    );
    let mut file = upload(f, owner, "Sunday");
    file["parent"] = json!(source.to_string());
    file["name"] = json!("plans.txt");
    let original = create(f, owner, "/api/files/v1/files", file, "plans");
    let copy = create(
        f,
        owner,
        &format!("/api/files/v1/nodes/{}/copy", source.uuid()),
        json!({"parent": root, "name": "Trial"}),
        "copy",
    );
    (copy, original)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_folder_editor_loses_access_on_revocation() {
    let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
    let owner = f.token_for(f.account, "user", SCOPES, "/api");
    let member = f.new_member().await;
    let editor = f.token_for(member, "user", SCOPES, "/api");
    let third = f.other_member_token(SCOPES, "/api").await;
    let (copy, original) = home_copy(&f, &owner);
    let children = format!("/api/files/v1/folders/{}/children", copy.uuid());
    let source = format!("/api/files/v1/files/{}/content", original.uuid());
    for token in [&editor, &third] {
        hidden(&f.rest(token, "GET", &children, None));
    }

    let share = create(
        &f,
        &owner,
        SHARES,
        json!({
            "object": copy.to_string(),
            "subject": format!("stube:core:account:{}", member.uuid()),
            "role": "editor",
        }),
        "invite",
    );
    assert_eq!(received(&f, &editor)[0]["object"]["id"], copy.to_string());
    assert_eq!(received(&f, &third), json!([]));
    let listing = f.rest(&editor, "GET", &children, None);
    assert_eq!(listing.status, 200, "{}", listing.text);
    let file = id(&listing.body["items"][0]);
    assert_ne!(file, original);
    let content = format!("/api/files/v1/files/{}/content", file.uuid());
    contents(&f, &editor, &content, "Sunday");
    hidden(&f.rest(&editor, "GET", &source, None));
    hidden(&f.rest(&third, "GET", &children, None));
    hidden(&f.rest(&third, "GET", &content, None));
    let unrelated = upload(&f, &third, "Wednesday");
    hidden(&f.rest(&third, "PUT", &content, Some(unrelated)));

    let node = format!("/api/files/v1/nodes/{}", file.uuid());
    let rename = |name: &str| f.rest(&editor, "PATCH", &node, Some(json!({"name": name})));
    let renamed = rename("meeting.txt");
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    assert_eq!(renamed.body["name"], "meeting.txt");

    let edit = upload(&f, &editor, "Monday");
    let saved = f.rest(&editor, "PUT", &content, Some(edit));
    assert_eq!(saved.status, 200, "{}", saved.text);
    contents(&f, &owner, &content, "Monday");

    // A completed upload does not authorize attaching it after access ends.
    let pending = upload(&f, &editor, "Tuesday");
    let revoked = f.rest_with_idempotency(
        &owner,
        "DELETE",
        &format!("{SHARES}/{share}"),
        None,
        "revoke",
    );
    assert_eq!(revoked.status, 204, "{}", revoked.text);
    assert_eq!(received(&f, &editor), json!([]));
    hidden(&f.rest(&editor, "GET", &children, None));
    hidden(&f.rest(&editor, "GET", &content, None));
    hidden(&rename("late.txt"));
    hidden(&f.rest(&editor, "PUT", &content, Some(pending)));
    contents(&f, &owner, &content, "Monday");
    contents(&f, &owner, &source, "Sunday");
    for (item, expected) in [(file, "meeting.txt"), (original, "plans.txt")] {
        let path = format!("/api/files/v1/nodes/{}", item.uuid());
        let reply = f.rest(&owner, "GET", &path, None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        assert_eq!(reply.body["name"], expected);
    }
    f.stop().await;
}

fn upload_request(f: &Fixture, owner: &str) -> String {
    let (folder, _) = home_copy(f, owner);
    create(
        f,
        owner,
        "/api/v1/share-links",
        json!({"object":folder.to_string(),"role":"uploader"}),
        "request",
    )
    .to_string()
}

fn accept_revoke(f: &Fixture, owner: &str, args: &Value, asked: &Reply) -> Reply {
    assert_eq!(
        asked.body["result"]["resultType"], "input_required",
        "{}",
        asked.text
    );
    f.mcp_call_params(
        owner,
        "core_revoke_share_link",
        json!({
            "arguments":args,
            "requestState":asked.body["result"]["requestState"],
            "inputResponses":{"confirm":{"action":"accept","content":{"confirm":true}}}
        }),
        &json!({"elicitation":{"form":{}}}),
    )
}

fn confirmed_revoke(f: &Fixture, owner: &str, args: &Value) -> Reply {
    let asked = f.mcp_call_as(
        owner,
        "core_revoke_share_link",
        args,
        &json!({"elicitation":{"form":{}}}),
    );
    accept_revoke(f, owner, args, &asked)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revoke_link_parity() {
    use stube_db::ModuleTxSource;
    use stube_sdk::scope::{TxScope, TxSource as _};
    let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let id = upload_request(&f, &user);
    let tool = "core_revoke_share_link";
    let args = json!({"id":id,"idempotency_key":"stop"});
    let scopes = "core:write files:write";
    let owner = f.token("agent", scopes, "/mcp", f.home);
    let restricted = f.token("agent", "core:write files:read", "/mcp", f.home);
    let member = f.new_member().await;
    f.approve_account(member).await;
    let other = f.token_for(member, "agent", scopes, "/mcp");
    let hidden_link = f.rest_with_idempotency(
        &f.token_for(member, "user", SCOPES, "/api"),
        "DELETE",
        &format!("/api/v1/share-links/{id}"),
        None,
        "denied",
    );
    hidden(&hidden_link);
    let limited = f.token_for(member, "agent", "core:write files:read", "/mcp");
    let unknown = format!("stube:core:link:{}", uuid::Uuid::now_v7());
    for candidate in [&id, &unknown] {
        let reply = confirmed_revoke(
            &f,
            &limited,
            &json!({"id":candidate,"idempotency_key":candidate}),
        );
        assert_eq!(
            reply.tool_problem()["type"],
            hidden_link.problem(),
            "{}",
            reply.text
        );
    }
    let read = f.token("agent", "core:read files:write", "/mcp", f.home);
    assert_eq!(f.mcp_call(&read, tool, &args).status, 403);
    let missing = f.mcp_call(&owner, tool, &json!({"id":id}));
    assert_eq!(
        missing.tool_problem()["type"],
        "urn:stube:problem:validation",
        "{}",
        missing.text
    );
    for (token, problem) in [
        (&restricted, "urn:stube:problem:forbidden"),
        (&other, hidden_link.problem()),
    ] {
        let denied = confirmed_revoke(&f, token, &args);
        assert_eq!(denied.tool_problem()["type"], problem, "{}", denied.text);
    }
    let listed = f.mcp_call(&owner, "core_list_my_links", &json!({}));
    assert_eq!(listed.structured()["items"][0]["id"], id, "{}", listed.text);
    let links = || {
        f.rest(&user, "GET", "/api/v1/share-links?mine=true", None)
            .body
    };
    assert_eq!(links()["items"][0]["id"], id);
    let result = confirmed_revoke(&f, &owner, &args);
    assert_eq!(
        result.structured(),
        &json!({"revoked":true}),
        "{}",
        result.text
    );
    assert_eq!(links()["items"], json!([]));
    let replayed = f.mcp_call(&owner, tool, &args);
    assert_eq!(
        replayed.structured(),
        result.structured(),
        "{}",
        replayed.text
    );
    let denied = f.mcp_call(&restricted, tool, &args);
    assert_eq!(
        denied.tool_problem()["type"],
        "urn:stube:problem:forbidden",
        "{}",
        denied.text
    );
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "links.test"))
        .await
        .unwrap();
    let count: i64 = stube_sdk::db::sqlx::query_scalar(
        "SELECT count(*) FROM core.authz_audit WHERE action = 'link.revoked'",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(count, 1);
    tx.commit().await.unwrap();
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revoke_link_confirmation() {
    let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let id = upload_request(&f, &user);
    // The fixture grants unattended writes. Link revocation must still ask.
    let owner = f.token("agent", "core:write files:write", "/mcp", f.home);
    let args = json!({"id":id,"idempotency_key":"stop"});
    let tool = "core_revoke_share_link";
    let invalid = f.mcp_call(
        &owner,
        tool,
        &json!({
            "id":"https://example.invalid/#synthetic-bearer", "idempotency_key":"invalid"
        }),
    );
    assert_eq!(
        invalid.tool_problem()["type"],
        "urn:stube:problem:validation"
    );
    assert!(!invalid.text.contains("synthetic-bearer"));
    let refused = f.mcp_call(&owner, tool, &args);
    assert_eq!(
        refused.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-required",
        "{}",
        refused.text
    );
    let forms = json!({"elicitation":{"form":{}}});
    let asked = f.mcp_call_as(&owner, tool, &args, &forms);
    let question = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    assert_eq!(
        question,
        &format!("Revoke share link: link {id}"),
        "{}",
        asked.text
    );
    assert_eq!(
        f.rest(&user, "GET", "/api/v1/share-links?mine=true", None)
            .body["items"][0]["id"],
        id
    );
    let confirmed = accept_revoke(&f, &owner, &args, &asked);
    assert_eq!(
        confirmed.structured(),
        &json!({"revoked":true}),
        "{}",
        confirmed.text
    );
    let retry = f.mcp_call(&owner, tool, &args);
    assert_eq!(retry.structured(), confirmed.structured(), "{}", retry.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revoke_link_after_approval_narrows() {
    use stube_db::ModuleTxSource;
    use stube_sdk::scope::{TxScope, TxSource as _};
    let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", "core:write files:write", "/mcp", f.home);
    let id = upload_request(&f, &user);
    let tool = "core_revoke_share_link";
    let args = json!({"id":id,"idempotency_key":"stop"});
    let listed = f.mcp_call(&agent, "core_list_my_links", &json!({}));
    assert_eq!(listed.structured()["items"][0]["id"], id);
    let previous = create(
        &f,
        &user,
        "/api/v1/share-links",
        json!({"object":listed.structured()["items"][0]["object"]["id"],"role":"uploader"}),
        "previous",
    );
    let replay = json!({"id":previous.to_string(),"idempotency_key":"previous-stop"});
    let first = confirmed_revoke(&f, &agent, &replay);
    assert_eq!(
        first.structured(),
        &json!({"revoked":true}),
        "{}",
        first.text
    );
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "links.test"))
        .await
        .unwrap();
    stube_sdk::db::sqlx::query("UPDATE core.mcp_approvals SET scopes = ARRAY['core:write'] WHERE household_id = $1 AND account_id = $2")
        .bind(f.home).bind(f.account.uuid()).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    let retried = f.mcp_call(&agent, tool, &replay);
    assert_eq!(
        retried.tool_problem()["type"],
        "urn:stube:problem:forbidden",
        "{}",
        retried.text
    );
    let denied = confirmed_revoke(&f, &agent, &args);
    assert_eq!(
        denied.tool_problem()["type"],
        "urn:stube:problem:forbidden",
        "{}",
        denied.text
    );
    assert_eq!(
        f.rest(&user, "GET", "/api/v1/share-links?mine=true", None)
            .body["items"][0]["id"],
        id
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_share_listing_parity() {
    let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", "core:read files:read", "/mcp", f.home);
    let (folder, _) = home_copy(&f, &owner);
    let member = f.new_member().await;
    f.approve_account(member).await;
    let subject = format!("stube:core:account:{}", member.uuid());
    let share = create(
        &f,
        &owner,
        SHARES,
        json!({
            "object":folder.to_string(),"subject":subject,"role":"viewer"
        }),
        "invite",
    );
    let path = format!("{SHARES}?object={folder}");
    let args = json!({"object":folder.to_string()});
    let tool = "core_list_shares";
    let rest = f.rest(&owner, "GET", &path, None);
    assert_eq!(rest.body["items"][0]["id"], share.to_string());
    let page = f.mcp_call(&agent, tool, &args);
    assert_eq!(page.structured(), &rest.body, "{}", page.text);
    let viewer = f.token_for(member, "user", SCOPES, "/api");
    let denied = f.rest(&viewer, "GET", &path, None);
    assert_eq!(denied.status, 403);
    for token in [
        f.token_for(member, "agent", SCOPES, "/mcp"),
        f.token("agent", "core:read", "/mcp", f.home),
    ] {
        let reply = f.mcp_call(&token, tool, &args);
        assert_eq!(
            reply.tool_problem()["type"],
            denied.problem(),
            "{}",
            reply.text
        );
    }
    f.stop().await;
}
