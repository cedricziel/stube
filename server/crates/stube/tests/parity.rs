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

use parity::{Fixture, create_item, item_id, project, route_extra_scopes, tool_names, tools};
use serde_json::json;

/// Every tool the parity cases drive.
const CASES: [&str; 4] = [
    "demo_get",
    "core_whoami",
    "core_list_households",
    "core_resolve",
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
