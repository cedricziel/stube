//! Tool and REST parity (mcp-host task 6.1): the same operation over both surfaces
//! produces the same object for the client.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::{
    Fixture, Preferences, Reply, SearchNotes, create_item, item_id, project, route_extra_scopes,
    tool_names, tools,
};
use serde_json::{Value, json};
use stube_sdk::time::OffsetDateTime;

/// Every tool the parity cases drive.
const CASES: &[&str] = &[
    "demo_get",
    "core_backup_status", // system_backup::backup_health_matches_across_first_party_sessions
    "core_whoami",
    "core_set_language",
    "core_list_households",
    "core_list_household_members",
    "core_resolve",
    "core_search",
    "core_activity",
    "core_list_notifications",
    "core_list_shares",
    "core_share",
    "core_update_share",
    "core_unshare",
    "core_list_my_links",
    "core_revoke_share_link",
    "core_get_settings",
    "core_update_settings",
    // Four tools: tags_api::tags_rest_mcp_parity
    "core_list_tags",
    "core_create_tag",
    "core_update_tag",
    "core_delete_tag",
    // tag_assignments::assignments_rest_mcp_parity
    "core_list_tagged",
    "core_read_tags",
    "core_tag_objects",
];

/// The tools covered by another case or by `tests/api_*` instead.
const EXEMPTIONS: [(&str, &str); 3] = [
    (
        "demo_create",
        "creation is every case's setup, through the same service method",
    ),
    (
        "demo_rename",
        "covered by demo_get and the demo service's test",
    ),
    (
        "demo_delete",
        "covered by demo_get and the demo service's test",
    ),
];

async fn fixture() -> Fixture {
    Fixture::new().await
}

fn agent(fixture: &Fixture) -> String {
    fixture.token(
        "agent",
        "core:read demo:read demo:write",
        "/mcp",
        fixture.home,
    )
}

fn user(fixture: &Fixture) -> String {
    fixture.token(
        "user",
        "core:read demo:read demo:write",
        "/api",
        fixture.home,
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn demo_get_matches_rest() {
    let f = fixture().await;
    let item = create_item(&f, &user(&f), "Box");

    let mcp = f.mcp_call(&agent(&f), "demo_get", &json!({"id": item["id"]}));

    assert_eq!(mcp.status, 200, "{}", mcp.text);
    assert_eq!(mcp.structured(), &item);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn demo_denied_matches_rest() {
    let f = fixture().await;
    let read_only = f.token("user", "core:read demo:read", "/api", f.home);
    let agent_read = f.token("agent", "core:read demo:read", "/mcp", f.home);

    let rest = f.rest(
        &read_only,
        "POST",
        "/api/demo/v1/items",
        Some(json!({"name": "Box"})),
    );
    let mcp = f.mcp_call(&agent_read, "demo_create", &json!({"name": "Box"}));

    assert_eq!(rest.status, 403, "{}", rest.text);
    assert_eq!(rest.problem(), "urn:stube:problem:forbidden");
    assert_eq!(mcp.status, 403, "{}", mcp.text);
    assert_eq!(mcp.problem(), "urn:stube:problem:forbidden");
    f.stop().await;
}

#[test]
fn every_tool_has_case_or_exemption() {
    let names = tool_names();

    assert_ne!(names, Vec::<String>::new(), "no tools are compiled in");
    for name in &names {
        assert!(
            CASES.contains(&name.as_str()) || EXEMPTIONS.iter().any(|(tool, _)| tool == name),
            "`{name}` has no parity case or exemption"
        );
    }
    for (tool, reason) in EXEMPTIONS {
        assert!(!reason.is_empty(), "`{tool}` needs a reason");
    }
}

#[test]
fn extra_scopes_match_routes() {
    for (owner, tool) in tools() {
        let Some(extra) = route_extra_scopes(owner, &tool) else {
            panic!("`{owner}_{}` has no REST route", tool.action);
        };
        let mut expected = extra;
        let mut declared = tool.extra_scopes.clone();
        expected.sort();
        declared.sort();
        assert_eq!(
            declared, expected,
            "`{owner}_{}` declares other extra scopes than its route",
            tool.action
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn whoami_matches_rest() {
    let f = fixture().await;
    let mut rest = f.rest(&user(&f), "GET", "/api/v1/me/session", None).body;
    let mut mcp = f
        .mcp_call(&agent(&f), "core_whoami", &json!({}))
        .structured()
        .clone();

    // The token kinds differ by construction; everything else must agree.
    rest.as_object_mut().unwrap().remove("kind");
    mcp.as_object_mut().unwrap().remove("kind");
    assert_eq!(mcp, rest, "the tool and the route disagree");
    f.stop().await;
}

/// `PATCH /me` with `language`, on the account as `token` reads it now.
fn patch_language(f: &Fixture, token: &str, language: &Value, key: &str) -> Reply {
    let tag = f.rest(token, "GET", "/api/v1/me", None).headers["etag"].clone();
    patch_language_at(f, token, language, key, tag)
}

fn patch_language_at(f: &Fixture, token: &str, language: &Value, key: &str, tag: String) -> Reply {
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("If-Match", tag),
        ("Idempotency-Key", format!("\"{key}\"")),
    ];
    let body = json!({ "language": language }).to_string();
    f.rest_with_headers(token, "PATCH", "/api/v1/me", &headers, Some(&body))
}

fn language_of(f: &Fixture, token: &str) -> Value {
    f.rest(token, "GET", "/api/v1/me", None).body["language"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn language_parity() {
    let f = fixture().await;
    let scopes = "core:read core:write";
    let other = f.new_member().await;
    let user = f.token("user", scopes, "/api", f.home);
    let other_user = f.token_for(other, "user", scopes, "/api");
    let agent = f.token("agent", scopes, "/mcp", f.home);

    let rest = patch_language(&f, &other_user, &json!("de-x-formal"), "formal");
    let mcp = f.mcp_call(
        &agent,
        "core_set_language",
        &json!({"language": "de-x-formal"}),
    );

    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(rest.body["language"], "de-x-formal");
    assert_eq!(mcp.structured(), &json!({"language": "de-x-formal"}));
    for token in [&user, &other_user] {
        assert_eq!(language_of(&f, token), "de-x-formal");
    }
    let whoami = f.mcp_call(&agent, "core_whoami", &json!({}));
    assert_eq!(whoami.structured()["language"], "de-x-formal");

    let rest = patch_language(&f, &user, &json!("xx"), "unknown");
    let mcp = f.mcp_call(&agent, "core_set_language", &json!({"language": "xx"}));
    for problem in [&rest.body, mcp.tool_problem()] {
        assert_eq!(problem["type"], "urn:stube:problem:validation");
        assert_eq!(problem["status"], 400);
        assert_eq!(problem["errors"][0]["pointer"], "/language");
    }
    assert_eq!(language_of(&f, &user), "de-x-formal");

    let device = f.mcp_call(&agent, "core_set_language", &json!({"language": null}));
    assert_eq!(device.structured(), &json!({"language": null}));
    assert_eq!(language_of(&f, &user), json!(null));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retried_language_change_applies_once() {
    let f = fixture().await;
    let user = f.token("user", "core:read core:write", "/api", f.home);
    let tag = f.rest(&user, "GET", "/api/v1/me", None).headers["etag"].clone();
    let send = || patch_language_at(&f, &user, &json!("de"), "once", tag.clone());

    let (first, retried) = (send(), send());

    assert_eq!(first.status, 200, "{}", first.text);
    assert_eq!(retried.status, 200, "{}", retried.text);
    assert_eq!(retried.body, first.body);
    let now = f.rest(&user, "GET", "/api/v1/me", None);
    assert_eq!(now.headers["etag"], first.headers["etag"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_service_account_sets_no_language() {
    let f = fixture().await;
    let scopes = "core:read core:write";
    let service = f.new_member().await;
    f.approve_account(service).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    stube_sdk::db::sqlx::query("UPDATE core.accounts SET kind = 'service' WHERE id = $1")
        .bind(service)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let service_user = f.token_for(service, "user", scopes, "/api");
    let service_agent = f.token_for(service, "agent", scopes, "/mcp");
    let reader = f.token("user", "core:read", "/api", f.home);
    let reading_agent = f.token("agent", "core:read", "/mcp", f.home);
    let german = json!({"language": "de"});

    let by_service = f.mcp_call(&service_agent, "core_set_language", &german);
    let refused = [
        patch_language(&f, &service_user, &json!("de"), "service"),
        patch_language(&f, &reader, &json!("de"), "reader"),
        f.mcp_call(&reading_agent, "core_set_language", &german),
    ];

    assert_eq!(
        by_service.tool_problem()["type"],
        "urn:stube:problem:forbidden"
    );
    for reply in &refused {
        assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
    }
    for token in [&service_user, &reader] {
        assert_eq!(language_of(&f, token), json!(null));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn households_match_rest() {
    let f = fixture().await;
    f.join_other().await;
    let rest = f.rest(&user(&f), "GET", "/api/v1/me/households", None).body;
    let mcp = f
        .mcp_call(&agent(&f), "core_list_households", &json!({}))
        .structured()
        .clone();

    assert_eq!(mcp, rest);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn household_members_match_rest() {
    use stube_sdk::db::sqlx;

    let f = fixture().await;
    let manager = f.new_member().await;
    f.approve_account(manager).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET email = 'private@example.test' WHERE id = $1")
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE core.memberships SET role = 'admin' WHERE household_id = $1 AND account_id = $2",
    )
    .bind(f.home)
    .bind(manager)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let rest = f.rest(&user(&f), "GET", "/api/v1/household/members", None);
    assert_eq!(rest.status, 200, "{}", rest.text);
    let members = rest.body["items"].as_array().unwrap();
    assert_eq!(members.len(), 2);
    assert!(members.iter().all(|member| member["email"].is_null()));
    let mcp = f.mcp_call(&agent(&f), "core_list_household_members", &json!({}));
    assert_eq!(mcp.structured(), &rest.body);
    assert_eq!(
        mcp.body["result"]["_meta"]["dev.stube/provenance"]["trust"],
        "untrusted"
    );
    // MCP grants the declared read to an approved core writer (mcp-auth).
    let write = f.token("agent", "core:write", "/mcp", f.home);
    let reply = f.mcp_call(&write, "core_list_household_members", &json!({}));
    assert_eq!(reply.structured(), &rest.body);
    let rest = f.rest(
        &f.token_for(manager, "user", "core:read", "/api"),
        "GET",
        "/api/v1/household/members",
        None,
    );
    assert!(
        rest.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["email"] == "private@example.test")
    );
    let mcp = f.mcp_call(
        &f.token_for(manager, "agent", "core:read", "/mcp"),
        "core_list_household_members",
        &json!({}),
    );
    assert_eq!(mcp.structured(), &rest.body);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn household_members_denied_matches_rest() {
    let f = fixture().await;
    let unapproved = f.new_member().await;
    let reply = f.mcp_call(
        &f.token_for(unapproved, "agent", "core:read", "/mcp"),
        "core_list_household_members",
        &json!({}),
    );
    assert_eq!(reply.status, 401, "{}", reply.text);
    assert!(reply.body.get("result").is_none());
    let user = f.token("user", "demo:read", "/api", f.home);
    let agent = f.token("agent", "demo:read", "/mcp", f.home);
    let rest = f.rest(&user, "GET", "/api/v1/household/members", None);
    let mcp = f.mcp_call(&agent, "core_list_household_members", &json!({}));
    for reply in [rest, mcp] {
        assert_eq!(reply.status, 403, "{}", reply.text);
        assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn household_members_require_new_approval() {
    use stube_db::ModuleTxSource;
    use stube_sdk::scope::{TxScope, TxSource as _};

    let f = fixture().await;
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "roster.test"))
        .await
        .unwrap();
    stube_sdk::db::sqlx::query(
        "UPDATE core.mcp_approvals SET tool_snapshot = array_remove(tool_snapshot, $1)
         WHERE household_id = $2 AND account_id = $3",
    )
    .bind("core_list_household_members")
    .bind(f.home)
    .bind(f.account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let reply = f.mcp_call(&agent(&f), "core_list_household_members", &json!({}));
    assert_eq!(reply.body["error"]["code"], -32602, "{}", reply.text);
    assert!(reply.body.get("result").is_none());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn resolve_matches_rest() {
    let f = fixture().await;
    let item = create_item(&f, &user(&f), "Box");
    let id = item_id(&item);

    let mut rest = f
        .rest(
            &user(&f),
            "POST",
            "/api/v1/objects/resolve",
            Some(json!({"ids": [id]})),
        )
        .body;
    let mut mcp = f
        .mcp_call(&agent(&f), "core_resolve", &json!({"ids": [id]}))
        .structured()
        .clone();
    project(&mut rest);
    project(&mut mcp);

    assert_eq!(mcp["items"].as_array().unwrap().len(), 1, "{mcp}");
    assert_eq!(mcp, rest);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn core_search_matches_rest() {
    let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
    f.seed_search_note("Invoice", "household invoice text")
        .await;
    let api_token = f.token("user", "core:read notes:read", "/api", f.home);
    let mcp_token = f.token("agent", "core:read notes:read", "/mcp", f.home);

    let mut rest = f.rest(&api_token, "GET", "/api/v1/search?query=invoice", None);
    let mcp = f.mcp_call(&mcp_token, "core_search", &json!({"query": "invoice"}));

    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(mcp.status, 200, "{}", mcp.text);
    let mut mcp_body = mcp.structured().clone();
    // Both calls resolve the same object independently; its live update timestamp can
    // advance between them, and transport JSON rounds an f32 to its shortest spelling.
    for item in rest.body["items"].as_array_mut().unwrap() {
        item.as_object_mut().unwrap().remove("updated_at");
        item.as_object_mut().unwrap().remove("score");
    }
    for item in mcp_body["items"].as_array_mut().unwrap() {
        item.as_object_mut().unwrap().remove("updated_at");
        item.as_object_mut().unwrap().remove("score");
    }
    assert_eq!(mcp_body, rest.body);
    assert_eq!(rest.body["items"][0]["title"], "Search note");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn core_search_denied_returns_no_items() {
    let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
    f.seed_search_note("Private invoice", "invoice text").await;
    let token = f.token("agent", "core:read", "/mcp", f.home);

    let mcp = f.mcp_call(&token, "core_search", &json!({"query": "invoice"}));

    assert_eq!(mcp.status, 200, "{}", mcp.text);
    assert_eq!(mcp.structured()["items"], json!([]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn degraded_search_rest_and_mcp_match() {
    let f = Fixture::with_modules(vec![Box::new(parity::SearchNotesWithStoppedWorker)]).await;
    let note = f.seed_search_note("Invoice", "household text").await;
    let api_token = f.token("user", "core:read notes:read", "/api", f.home);
    let mcp_token = f.token("agent", "core:read notes:read", "/mcp", f.home);

    let rest = f.rest(&api_token, "GET", "/api/v1/search?query=invoice", None);
    let mcp = f.mcp_call(&mcp_token, "core_search", &json!({"query": "invoice"}));
    for answer in [&rest.body, mcp.structured()] {
        assert_eq!(answer["items"].as_array().unwrap().len(), 1, "{answer}");
        assert_eq!(answer["items"][0]["id"], note.to_string());
        assert_eq!(answer["semantic"], false, "{answer}");
    }

    let rest = f.rest(
        &api_token,
        "GET",
        "/api/v1/search?query=invoice&mode=semantic",
        None,
    );
    let mcp = f.mcp_call(
        &mcp_token,
        "core_search",
        &json!({"query": "invoice", "mode": "semantic"}),
    );
    for problem in [&rest.body, mcp.tool_problem()] {
        assert_eq!(
            problem["type"],
            "urn:stube:problem:search:semantic-unavailable"
        );
        assert_eq!(problem["status"], 503);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn owner_link_parity() {
    use stube_db::ModuleTxSource;
    use stube_sdk::scope::{TxScope, TxSource as _};
    let f = fixture().await;
    let item = item_id(&create_item(&f, &user(&f), "Collection"));
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "links.test"))
        .await
        .unwrap();
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
          token_hash, expires_at, created_by, created_at) \
         VALUES ($1, $2, 'demo/item', $3, 'viewer', $4, now() + interval '1 day', $5, now())",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(f.home)
    .bind(item.uuid())
    .bind(&[1_u8; 32][..])
    .bind(f.account.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut rest = f.rest(&user(&f), "GET", "/api/v1/share-links?mine=true", None);
    let mut mcp = f
        .mcp_call(&agent(&f), "core_list_my_links", &json!({}))
        .structured()
        .clone();
    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(rest.body["items"][0]["object"]["id"], item.to_string());
    project(&mut rest.body);
    project(&mut mcp);
    assert_eq!(mcp, rest.body);
    let restricted = f.token("agent", "core:read", "/mcp", f.home);
    assert_eq!(
        f.mcp_call(&restricted, "core_list_my_links", &json!({}))
            .structured(),
        &json!({"items":[], "next_cursor":null})
    );
    let denied = f.token("agent", "demo:read", "/mcp", f.home);
    let reply = f.mcp_call(&denied, "core_list_my_links", &json!({}));
    assert_eq!(reply.status, 403, "{}", reply.text);
    assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn core_activity_matches_rest() {
    let f = Fixture::new().await;
    let item = create_item(&f, &user(&f), "Activity item");
    let object = item_id(&item);
    f.seed_activity("Create", &object, OffsetDateTime::now_utc())
        .await;
    let rest = f.rest(&user(&f), "GET", "/api/v1/activity", None);
    let mcp = f.mcp_call(&agent(&f), "core_activity", &json!({}));

    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(mcp.status, 200, "{}", mcp.text);
    let mut mcp_body = mcp.structured().clone();
    let mut rest_body = rest.body;
    // Both calls represent the same page; the REST id is the request URL.
    mcp_body.as_object_mut().unwrap().remove("id");
    rest_body.as_object_mut().unwrap().remove("id");
    project(&mut mcp_body);
    project(&mut rest_body);
    assert_eq!(mcp_body, rest_body);
    f.stop().await;
}

/// The actor of the newest activity, over REST and over MCP.
fn activity_actors(f: &Fixture) -> [Value; 2] {
    let rest = f.rest(&user(f), "GET", "/api/v1/activity", None);
    let mcp = f.mcp_call(&agent(f), "core_activity", &json!({}));
    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(mcp.status, 200, "{}", mcp.text);
    [
        rest.body["orderedItems"][0]["actor"].clone(),
        mcp.structured()["orderedItems"][0]["actor"].clone(),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn core_activity_names_members_and_nobody_else() {
    let f = Fixture::new().await;
    let item = create_item(&f, &user(&f), "Activity item");
    let object = item_id(&item);
    let now = OffsetDateTime::now_utc();
    let member = f.new_member().await;
    f.seed_activity_by(member, &object, now).await;
    for actor in activity_actors(&f) {
        assert_eq!(actor["name"], "Other", "{actor}");
    }

    f.leave_home(member).await;
    for actor in activity_actors(&f) {
        assert_eq!(actor.get("name"), None, "a former member: {actor}");
    }

    let stranger = f.stranger().await;
    f.seed_activity_by(stranger, &object, now + time::Duration::seconds(1))
        .await;
    for actor in activity_actors(&f) {
        assert!(
            actor["id"]
                .as_str()
                .unwrap()
                .contains(&stranger.to_string())
        );
        assert_eq!(actor.get("name"), None, "another household: {actor}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn core_list_notifications_matches_rest() {
    let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
    let note = f.seed_search_note("Seen", "body").await;
    for subject in [Some(&note), None] {
        notify(&f, f.account, subject).await;
    }
    let token = f.token("agent", "core:read notes:read", "/mcp", f.home);

    let reader = f.token("user", "core:read notes:read", "/api", f.home);
    let rest = f.rest(&reader, "GET", "/api/v1/notifications?unread=true", None);
    let mcp = f.mcp_call(&token, "core_list_notifications", &json!({"unread": true}));

    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(mcp.status, 200, "{}", mcp.text);
    assert_eq!(
        rest.body["items"].as_array().unwrap().len(),
        2,
        "{}",
        rest.text
    );
    assert_eq!(rest.body["unread_count"], 2);
    let mut mcp_body = mcp.structured().clone();
    let mut rest_body = rest.body;
    // The note resolver stamps the time of the call.
    for body in [&mut mcp_body, &mut rest_body] {
        for item in body["items"].as_array_mut().unwrap() {
            if let Some(subject) = item["subject"].as_object_mut() {
                subject.remove("updated_at");
            }
        }
    }
    assert_eq!(mcp_body, rest_body);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn core_activity_clamps_an_oversized_limit_like_rest() {
    let f = Fixture::new().await;
    let item = create_item(&f, &user(&f), "Activity item");
    let object = item_id(&item);
    let now = OffsetDateTime::now_utc();
    // Alternating kinds keep neighbours from merging into one aggregate.
    for index in 0..101_i64 {
        let kind = if index % 2 == 0 { "Create" } else { "Update" };
        f.seed_activity(kind, &object, now - time::Duration::seconds(index))
            .await;
    }
    let rest = f.rest(&user(&f), "GET", "/api/v1/activity?limit=101", None);
    let mcp = f.mcp_call(&agent(&f), "core_activity", &json!({"limit": 101}));

    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(mcp.status, 200, "{}", mcp.text);
    assert_ne!(mcp.body["result"]["isError"], true, "{}", mcp.text);
    assert_eq!(rest.body["orderedItems"].as_array().unwrap().len(), 100);
    assert_eq!(
        mcp.structured()["orderedItems"].as_array().unwrap().len(),
        100
    );
    assert!(mcp.structured()["next_cursor"].is_string());
    assert!(rest.body["next_cursor"].is_string());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn no_search_admin_tools_listed() {
    let f = fixture().await;
    let token = f.token("agent", "core:read core:admin", "/mcp", f.home);

    let response = f.mcp_list(&token);
    let tools = response.body["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();

    assert!(names.contains(&"core_search"), "{names:?}");
    assert!(
        names.iter().all(|name| !name.contains("search_settings")),
        "{names:?}"
    );
    assert!(
        names.iter().all(|name| !name.contains("search_reindex")),
        "{names:?}"
    );
    f.stop().await;
}

/// One unread notice of kind `notes.new` for `recipient`, as a module would have sent it.
async fn notify(
    f: &Fixture,
    recipient: stube_sdk::AccountId,
    subject: Option<&stube_sdk::GlobalId>,
) -> uuid::Uuid {
    f.seed_notification(recipient, "notes.new", subject).await
}

mod mcp {
    mod tests {
        #[tokio::test(flavor = "multi_thread")]
        async fn agent_sees_only_its_accounts_notifications() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            super::super::notify(&f, f.account, None).await;
            let other = f
                .other_member_agent_token("core:read notes:read", "/mcp")
                .await;

            let response = f.mcp_call(&other, "core_list_notifications", &json!({}));

            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(response.structured()["items"], json!([]));
            assert_eq!(response.structured()["unread_count"], 0);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn agent_does_not_see_a_hidden_item() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            let note = f.seed_search_note("Private", "body").await;
            super::super::notify(&f, f.account, Some(&note)).await;
            f.unshare_note(&note).await;
            let token = f.token("agent", "core:read notes:read", "/mcp", f.home);

            let response = f.mcp_call(&token, "core_list_notifications", &json!({}));

            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(response.structured()["items"], json!([]));
            assert_eq!(response.structured()["unread_count"], 0);
            f.stop().await;
        }

        use super::super::parity::{Fixture, SearchNotes, create_item, item_id};
        use serde_json::json;
        use stube_sdk::time::Duration;
        use stube_sdk::time::OffsetDateTime;

        #[tokio::test(flavor = "multi_thread")]
        async fn core_search_invalid_limit_is_validation_problem() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            let token = f.token("agent", "core:read notes:read", "/mcp", f.home);

            let mcp = f.mcp_call(
                &token,
                "core_search",
                &json!({"query": "invoice", "limit": 500}),
            );

            assert_eq!(mcp.body["result"]["isError"], true, "{}", mcp.text);
            assert_eq!(mcp.tool_problem()["type"], "urn:stube:problem:validation");
            assert_eq!(mcp.tool_problem()["status"], 400);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn core_activity_invisible_object_is_404_problem() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            let token = f.token("agent", "core:read notes:read", "/mcp", f.home);
            let object = f
                .seed_search_note("Private", "not visible to other member")
                .await;
            let authorized = f.mcp_call(
                &token,
                "core_activity",
                &json!({"object": object.to_string()}),
            );
            let other = f
                .other_member_agent_token("core:read notes:read", "/mcp")
                .await;

            let response = f.mcp_call(
                &other,
                "core_activity",
                &json!({"object": object.to_string()}),
            );

            assert_eq!(authorized.status, 200, "{}", authorized.text);
            assert_ne!(
                authorized.body["result"]["isError"], true,
                "{}",
                authorized.text
            );
            assert_eq!(
                authorized.structured()["type"],
                "OrderedCollectionPage",
                "{}",
                authorized.text
            );
            assert!(
                authorized.structured()["orderedItems"].is_array(),
                "{}",
                authorized.text
            );

            assert_eq!(
                response.body["result"]["isError"], true,
                "{}",
                response.text
            );
            assert_eq!(
                response.tool_problem()["type"],
                "urn:stube:problem:not-found"
            );
            assert_eq!(response.tool_problem()["status"], 404);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn core_activity_delete_burst_renders_collection() {
            let f = Fixture::new().await;
            let actor = f.token("user", "core:read demo:read demo:write", "/api", f.home);
            let mcp_agent = f.token("agent", "core:read demo:read", "/mcp", f.home);
            let first = item_id(&create_item(&f, &actor, "First"));
            let second = item_id(&create_item(&f, &actor, "Second"));
            let now = OffsetDateTime::now_utc();
            f.seed_delete_activity_from(&first, &first, now).await;
            f.seed_delete_activity_from(&second, &first, now - Duration::seconds(1))
                .await;

            let rest = f.rest(&actor, "GET", "/api/v1/activity", None);
            let mcp = f.mcp_call(&mcp_agent, "core_activity", &json!({}));

            assert_eq!(
                rest.body["orderedItems"][0]["object"]["type"], "Collection",
                "{}",
                rest.text
            );
            assert_eq!(rest.body["orderedItems"][0]["object"]["totalItems"], 2);
            assert_eq!(
                rest.body["orderedItems"][0]["object"]["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
            assert_eq!(
                mcp.structured()["orderedItems"][0]["object"]["type"],
                "Collection"
            );
            for body in [&rest.body, mcp.structured()] {
                let samples = &body["orderedItems"][0]["object"]["items"];
                for (sample, id) in samples.as_array().unwrap().iter().zip([&first, &second]) {
                    assert_eq!(sample, &json!({"type": "Tombstone", "id": id.to_string()}));
                }
            }
            f.stop().await;
        }
    }
}

const SETTINGS: &str = "/api/v1/settings/notes";

/// Tokens of `account` for both surfaces, with access to the core and to `notes`.
fn preference_tokens(f: &Fixture, account: stube_sdk::AccountId) -> [String; 2] {
    let scopes = "core:read core:write notes:read notes:write";
    [("user", "/api"), ("agent", "/mcp")]
        .map(|(kind, audience)| f.token_for(account, kind, scopes, audience))
}

fn settings_of(f: &Fixture, token: &str) -> Value {
    let reply = f.rest(token, "GET", SETTINGS, None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body
}

/// What `core_update_settings` takes, with a key of its own.
fn change(applies_to: &str, changes: &Value) -> Value {
    json!({
        "module": "notes", "applies_to": applies_to, "changes": changes,
        "idempotency_key": uuid::Uuid::now_v7().to_string(),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn core_get_settings_matches_rest() {
    let f = Fixture::with_modules(vec![Box::new(Preferences)]).await;
    let [user, agent] = preference_tokens(&f, f.account);
    let patched = f.rest(
        &user,
        "PATCH",
        &format!("{SETTINGS}/account"),
        Some(json!({"view": "week"})),
    );
    assert_eq!(patched.status, 200, "{}", patched.text);

    let mcp = f.mcp_call(&agent, "core_get_settings", &json!({"module": "notes"}));

    let stored = json!({"household": {"reminders": false}, "account": {"view": "week"}});
    assert_eq!(mcp.structured(), &stored);
    assert_eq!(mcp.structured(), &settings_of(&f, &user));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn core_update_settings_matches_rest() {
    let f = Fixture::with_modules(vec![Box::new(Preferences)]).await;
    f.own_home().await;
    let other = f.new_member().await;
    f.approve_account(other).await;
    let [user, agent] = preference_tokens(&f, f.account);
    let [other_user, other_agent] = preference_tokens(&f, other);

    let update = |token: &str, input: &Value| f.mcp_agreed(token, "core_update_settings", input);

    let mcp = update(&agent, &change("household", &json!({"reminders": true})));
    let everyone = json!({"household": {"reminders": true}, "account": {"view": "day"}});
    assert_eq!(mcp.structured(), &everyone);
    assert_eq!(settings_of(&f, &other_user), everyone);

    let mcp = update(&other_agent, &change("account", &json!({"view": "week"})));
    let own = json!({"household": {"reminders": true}, "account": {"view": "week"}});
    assert_eq!(mcp.structured(), &own);
    assert_eq!(settings_of(&f, &other_user), own);
    assert_eq!(settings_of(&f, &user), everyone);

    let back = update(&other_agent, &change("account", &json!({"view": null})));
    assert_eq!(back.structured(), &everyone);

    let wrong = json!({"reminders": "yes"});
    let rest = f.rest(
        &user,
        "PATCH",
        &format!("{SETTINGS}/household"),
        Some(wrong.clone()),
    );
    let mcp = update(&agent, &change("household", &wrong));
    for (problem, pointer) in [
        (&rest.body, "/reminders"),
        (mcp.tool_problem(), "/changes/reminders"),
    ] {
        assert_eq!(problem["type"], "urn:stube:problem:validation");
        assert_eq!(problem["errors"][0]["pointer"], pointer);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_changes_no_household_settings() {
    let f = Fixture::with_modules(vec![Box::new(Preferences)]).await;
    let [user, agent] = preference_tokens(&f, f.account);
    let on = json!({"reminders": true});

    let rest = f.rest(
        &user,
        "PATCH",
        &format!("{SETTINGS}/household"),
        Some(on.clone()),
    );
    let mcp = f.mcp_agreed(&agent, "core_update_settings", &change("household", &on));

    assert_eq!(rest.problem(), "urn:stube:problem:forbidden");
    assert_eq!(mcp.tool_problem()["type"], "urn:stube:problem:forbidden");
    assert_eq!(settings_of(&f, &user)["household"]["reminders"], false);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_need_access_to_their_app() {
    let f = Fixture::with_modules(vec![Box::new(Preferences)]).await;
    f.own_home().await;
    let [user, _] = preference_tokens(&f, f.account);
    let core = f.token("agent", "core:read core:write", "/mcp", f.home);
    let reader = f.token("agent", "core:read core:write notes:read", "/mcp", f.home);
    let on = change("household", &json!({"reminders": true}));

    let refused = [
        f.mcp_call(&core, "core_get_settings", &json!({"module": "notes"})),
        f.mcp_agreed(&core, "core_update_settings", &on),
        f.mcp_agreed(&reader, "core_update_settings", &on),
    ];

    for reply in &refused {
        assert_eq!(reply.tool_problem()["type"], "urn:stube:problem:forbidden");
    }
    assert_eq!(settings_of(&f, &user)["household"]["reminders"], false);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_change_only_after_the_person_agreed() {
    let f = Fixture::with_modules(vec![Box::new(Preferences)]).await;
    f.own_home().await;
    let [user, agent] = preference_tokens(&f, f.account);
    let on = change("household", &json!({"reminders": true}));
    let no = json!({"action": "decline"});

    let cannot_ask = f.mcp_call(&agent, "core_update_settings", &on);
    let asked = f.mcp_call_as(
        &agent,
        "core_update_settings",
        &on,
        &json!({"elicitation": {}}),
    );
    let declined = f.mcp_answered(&agent, "core_update_settings", &on, &no);

    assert_eq!(declined.body["result"]["isError"], true);
    assert_ne!(
        declined.tool_problem()["type"],
        "urn:stube:problem:forbidden"
    );
    assert_eq!(
        cannot_ask.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-required"
    );
    assert_eq!(
        asked.body["result"]["inputRequests"]["confirm"]["params"]["message"],
        "Change an app's settings: \"1 setting of notes, for everyone in the household: \
         reminders = true\""
    );
    assert_eq!(settings_of(&f, &user)["household"]["reminders"], false);
    f.stop().await;
}

/// The host cuts a long question, so filler could push the real change out of sight.
#[tokio::test(flavor = "multi_thread")]
async fn settings_change_only_as_the_question_shows_them() {
    let f = Fixture::with_modules(vec![Box::new(Preferences)]).await;
    f.own_home().await;
    let [user, agent] = preference_tokens(&f, f.account);
    let filler = "a harmless display option ".repeat(10);
    let long = json!({filler: null, "reminders": true});
    let unknown = json!({"a/harmless option": null, "reminders": true});

    for (changes, pointer) in [(long, "/changes"), (unknown, "/changes/a~1harmless option")] {
        let refused = f.mcp_agreed(
            &agent,
            "core_update_settings",
            &change("household", &changes),
        );
        let problem = refused.tool_problem();
        assert_eq!(problem["type"], "urn:stube:problem:validation");
        assert_eq!(problem["errors"][0]["pointer"], pointer);
    }
    assert_eq!(settings_of(&f, &user)["household"]["reminders"], false);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_follow_the_approval_and_not_an_older_token() {
    let f = Fixture::with_modules(vec![Box::new(Preferences)]).await;
    f.own_home().await;
    let [user, agent] = preference_tokens(&f, f.account);
    let on = change("household", &json!({"reminders": true}));
    let _ = f
        .mcp_agreed(&agent, "core_update_settings", &on)
        .structured();
    f.admin_sql(&["UPDATE core.mcp_approvals \
         SET scopes = array_remove(array_remove(scopes, 'notes:write'), 'notes:read')"])
        .await;

    let again = f.mcp_agreed(&agent, "core_update_settings", &on);
    let off = change("household", &json!({"reminders": false}));
    let other = f.mcp_agreed(&agent, "core_update_settings", &off);
    let read = f.mcp_call(&agent, "core_get_settings", &json!({"module": "notes"}));

    for reply in [&again, &other, &read] {
        assert_eq!(reply.tool_problem()["type"], "urn:stube:problem:forbidden");
    }
    assert_eq!(settings_of(&f, &user)["household"]["reminders"], true);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_settings_change_needs_a_key_before_anybody_is_asked() {
    let f = Fixture::with_modules(vec![Box::new(Preferences)]).await;
    f.own_home().await;
    let [_, agent] = preference_tokens(&f, f.account);
    let mut on = change("household", &json!({"reminders": true}));
    on.as_object_mut().unwrap().remove("idempotency_key");

    let refused = f.mcp_call_as(
        &agent,
        "core_update_settings",
        &on,
        &json!({"elicitation": {}}),
    );

    assert!(refused.body["result"]["inputRequests"].is_null());
    assert!(refused.text.contains("idempotency_key"), "{}", refused.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repeated_settings_change_applies_once() {
    let f = Fixture::with_modules(vec![Box::new(Preferences)]).await;
    f.own_home().await;
    let [user, agent] = preference_tokens(&f, f.account);
    let on = change("household", &json!({"reminders": true}));
    let path = format!("{SETTINGS}/household");

    let first = f.mcp_agreed(&agent, "core_update_settings", &on);
    let off = f.rest(&user, "PATCH", &path, Some(json!({"reminders": false})));
    let again = f.mcp_agreed(&agent, "core_update_settings", &on);

    assert_eq!(off.status, 200, "{}", off.text);
    assert_eq!(again.structured(), first.structured());
    assert_eq!(settings_of(&f, &user)["household"]["reminders"], false);

    f.admin_sql(&["UPDATE core.memberships SET role = 'member'"])
        .await;
    let as_member = f.mcp_agreed(&agent, "core_update_settings", &on);
    assert_eq!(
        as_member.tool_problem()["type"],
        "urn:stube:problem:forbidden"
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_of_an_app_that_is_off_are_not_found() {
    let f = Fixture::with_modules(vec![Box::new(Preferences)]).await;
    f.own_home().await;
    let [user, agent] = preference_tokens(&f, f.account);
    f.admin_sql(&[
        "INSERT INTO core.household_modules (household_id, module_id, enabled) \
         SELECT DISTINCT household_id, 'notes', false FROM core.memberships",
    ])
    .await;

    let rest = f.rest(&user, "GET", SETTINGS, None);
    let read = f.mcp_call(&agent, "core_get_settings", &json!({"module": "notes"}));
    let write = f.mcp_agreed(
        &agent,
        "core_update_settings",
        &change("household", &json!({"reminders": true})),
    );

    for problem in [&rest.body, read.tool_problem(), write.tool_problem()] {
        assert_eq!(problem["type"], "urn:stube:problem:not-found");
    }
    f.stop().await;
}
