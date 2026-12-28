//! Core MCP tools (mcp-host tasks 6.2 and 6.3): `core_whoami`,
//! `core_list_households` and `core_resolve` over the real endpoint.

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

use parity::{Fixture, create_item, item_id};
use serde_json::json;

fn agent(fixture: &Fixture, scopes: &str) -> String {
    fixture.token("agent", scopes, "/mcp", fixture.home)
}

fn user(fixture: &Fixture, household: stube_sdk::HouseholdId) -> String {
    fixture.token("user", "core:read demo:read demo:write", "/api", household)
}

/// Invitations, promotions and service accounts ask for a recent sign-in over REST.
/// A tool for any of them has to ask for the same before it may be listed here.
#[tokio::test(flavor = "multi_thread")]
async fn no_tool_hands_out_lasting_access() {
    let f = Fixture::new().await;
    let reply = f.mcp_list(&agent(&f, "core:read core:write core:admin"));

    assert_eq!(reply.status, 200, "{}", reply.text);
    assert!(reply.text.contains("core_whoami"), "{}", reply.text);
    for name in reply.body["result"]["tools"].as_array().unwrap() {
        let name = name["name"].as_str().unwrap();
        for grants in ["invit", "service", "role", "promot"] {
            assert!(!name.contains(grants), "{name}");
        }
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mcp_tool_list_contains_no_upload_tools() {
    let f = Fixture::new().await;
    let reply = f.mcp_list(&agent(&f, "core:read core:write demo:read demo:write"));

    assert_eq!(reply.status, 200, "{}", reply.text);
    let tools = reply.body["result"]["tools"].as_array().unwrap();
    let upload_tools: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .filter(|name| name.to_ascii_lowercase().contains("upload"))
        .collect();
    assert!(
        upload_tools.is_empty(),
        "upload tools were listed: {upload_tools:?}"
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_memberships_and_marks_current() {
    let f = Fixture::new().await;
    f.join_other().await;
    let token = agent(&f, "core:read demo:read demo:write");

    let reply = f.mcp_call(&token, "core_list_households", &json!({}));
    let items = reply.structured()["items"].as_array().unwrap();

    assert_eq!(items.len(), 2, "{}", reply.text);
    let current: Vec<&serde_json::Value> = items
        .iter()
        .filter(|item| item["current"] == true)
        .collect();
    assert_eq!(current.len(), 1, "exactly one household is current");
    assert_eq!(current[0]["id"], f.home.to_string());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn left_household_is_absent() {
    let f = Fixture::new().await;
    f.join_other().await;
    f.leave_other().await;
    let token = agent(&f, "core:read demo:read demo:write");

    let reply = f.mcp_call(&token, "core_list_households", &json!({}));
    let items = reply.structured()["items"].as_array().unwrap();

    assert_eq!(items.len(), 1, "{}", reply.text);
    assert_eq!(items[0]["id"], f.home.to_string());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn whoami_without_core_read_is_403() {
    let f = Fixture::new().await;
    let token = agent(&f, "demo:read");

    let reply = f.mcp_call(&token, "core_whoami", &json!({}));

    assert_eq!(reply.status, 403, "{}", reply.text);
    assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn resolve_returns_visible_objects_only() {
    let f = Fixture::new().await;
    let home_item = create_item(&f, &user(&f, f.home), "Home box");
    f.join_other().await;
    let other_item = create_item(&f, &user(&f, f.other), "Other box");
    let unknown = stube_sdk::GlobalId::from_parts("demo", "item", uuid::Uuid::now_v7()).unwrap();
    let ids = json!([
        item_id(&home_item).to_string(),
        item_id(&other_item).to_string(),
        unknown.to_string()
    ]);

    let reply = f.mcp_call(
        &agent(&f, "core:read demo:read demo:write"),
        "core_resolve",
        &json!({"ids": ids}),
    );
    let result = &reply.body["result"];

    assert_eq!(result["isError"], false, "{}", reply.text);
    assert_eq!(
        result["structuredContent"]["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        result["structuredContent"]["items"][0]["id"],
        item_id(&home_item).to_string()
    );
    let not_found = result["structuredContent"]["not_found"].as_array().unwrap();
    assert_eq!(not_found.len(), 2, "{}", reply.text);
    assert!(not_found.contains(&json!(item_id(&other_item).to_string())));
    assert!(not_found.contains(&json!(unknown.to_string())));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn resolve_rejects_101_ids() {
    let f = Fixture::new().await;
    let ids: Vec<String> = (0..101)
        .map(|_| {
            stube_sdk::GlobalId::from_parts("demo", "item", uuid::Uuid::now_v7())
                .unwrap()
                .to_string()
        })
        .collect();

    let reply = f.mcp_call(
        &agent(&f, "core:read demo:read demo:write"),
        "core_resolve",
        &json!({"ids": ids}),
    );
    let result = &reply.body["result"];

    assert_eq!(result["isError"], true, "{}", reply.text);
    assert_eq!(
        result["_meta"]["dev.stube/problem"]["type"],
        "urn:stube:problem:validation"
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn households_output_is_untrusted() {
    let f = Fixture::new().await;
    let reply = f.mcp_call(
        &agent(&f, "core:read demo:read demo:write"),
        "core_list_households",
        &json!({}),
    );

    assert_eq!(
        reply.body["result"]["_meta"]["dev.stube/provenance"]["trust"], "untrusted",
        "{}",
        reply.text
    );
    assert_eq!(
        reply.body["result"]["content"][0]["annotations"]["audience"],
        json!(["assistant"])
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn resolve_requires_the_module_scope() {
    let f = Fixture::new().await;
    let item = create_item(&f, &user(&f, f.home), "Box");
    let id = item_id(&item).to_string();

    // The token holds `core:read` but not `demo:read`.
    let reply = f.mcp_call(
        &agent(&f, "core:read"),
        "core_resolve",
        &json!({"ids": [id]}),
    );
    let result = &reply.body["result"];

    assert_eq!(result["isError"], false, "{}", reply.text);
    assert!(
        result["structuredContent"]["items"]
            .as_array()
            .unwrap()
            .is_empty(),
        "{}",
        reply.text
    );
    assert_eq!(
        result["structuredContent"]["not_found"],
        json!([id]),
        "{}",
        reply.text
    );
    f.stop().await;
}
