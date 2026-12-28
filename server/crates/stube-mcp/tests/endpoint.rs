//! The `/mcp` endpoint (mcp-host tasks 2.2 and 2.3): both protocol versions, the guard,
//! the protocol headers and the discovery document.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use stube_mcp::catalog::{Catalog, Enablement};
use stube_mcp::config::McpConfig;
use stube_mcp::endpoint;
use tower::ServiceExt;

const ORIGIN: &str = "http://127.0.0.1:8080";

/// A household registry that turns nothing on beyond `core`.
struct NoModules;

impl stube_sdk::household_modules::HouseholdModules for NoModules {
    fn is_enabled<'a>(
        &'a self,
        _: stube_sdk::HouseholdId,
        _: &'a str,
    ) -> stube_sdk::BoxFuture<'a, Result<bool, stube_sdk::Problem>> {
        Box::pin(async { Ok(false) })
    }

    fn enabled_set(
        &self,
        _: stube_sdk::HouseholdId,
    ) -> stube_sdk::BoxFuture<'_, Result<std::collections::BTreeSet<String>, stube_sdk::Problem>>
    {
        Box::pin(async { Ok(std::collections::BTreeSet::new()) })
    }
}

fn catalog() -> std::sync::Arc<Catalog> {
    std::sync::Arc::new(Catalog::default())
}

fn enablement() -> std::sync::Arc<Enablement> {
    std::sync::Arc::new(Enablement::new(std::sync::Arc::new(NoModules)))
}

/// A dispatcher for tests that never reach a module.
struct NoDispatch;

impl stube_mcp::pipeline::Dispatch for NoDispatch {
    fn call<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a dyn stube_sdk::mcp::ToolCallCtx,
        _: serde_json::Value,
    ) -> stube_sdk::BoxFuture<'a, Result<serde_json::Value, stube_sdk::Problem>> {
        Box::pin(async { Err(stube_sdk::Problem::core(stube_sdk::CoreProblem::NotFound)) })
    }
}

/// An audit log that keeps its rows in memory.
fn audit() -> std::sync::Arc<stube_mcp::audit::Audit> {
    let sealer = stube_db::sealer::PgSealer::new(stube_db::sealer::KeyRing::generate(1).unwrap().0);
    std::sync::Arc::new(stube_mcp::audit::Audit::new(
        std::sync::Arc::new(stube_mcp::audit::Memory::default()),
        &sealer,
    ))
}

fn dispatch() -> std::sync::Arc<dyn stube_mcp::pipeline::Dispatch> {
    std::sync::Arc::new(NoDispatch)
}

fn router() -> axum::Router {
    endpoint::router(
        &McpConfig::default(),
        ORIGIN,
        catalog(),
        enablement(),
        dispatch(),
        audit(),
    )
}

/// One POST to `/mcp`.
async fn post(
    body: serde_json::Value,
    headers: &[(&str, String)],
) -> (StatusCode, http::HeaderMap, Vec<u8>) {
    let mut request = Request::post("/mcp")
        .header(header::HOST, "127.0.0.1:8080")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream");
    for (name, value) in headers {
        request = request.header(*name, value.clone());
    }
    let response = router()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap()
        .to_vec();
    (status, headers, body)
}

/// The JSON-RPC answer, which may arrive as the last event of an SSE stream.
fn body_json(body: &[u8]) -> serde_json::Value {
    let text = String::from_utf8_lossy(body);
    let events: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("data:").map(str::trim))
        .filter(|data| !data.is_empty())
        .collect();
    let last = events.last().copied();
    serde_json::from_str(last.unwrap_or(&text)).unwrap_or(serde_json::Value::Null)
}

fn initialize(version: &str) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": version,
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "1"},
        },
    })
}

#[tokio::test]
async fn foreign_origin_is_403_problem() {
    let (status, headers, _) = post(
        initialize("2025-11-25"),
        &[("origin", "https://evil.example".to_owned())],
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "application/problem+json"
    );
}

#[tokio::test]
async fn absent_origin_passes() {
    let (status, _, body) = post(initialize("2025-11-25"), &[]).await;

    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
}

#[tokio::test]
async fn get_without_session_is_405_problem() {
    let request = Request::get("/mcp")
        .header(header::HOST, "127.0.0.1:8080")
        .body(Body::empty())
        .unwrap();

    let response = router().oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(response.headers().get(header::ALLOW).unwrap(), "POST");
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/problem+json"
    );
}

#[tokio::test]
async fn initialize_with_older_version_negotiates_2025_11_25() {
    let (status, _, body) = post(initialize("2025-11-25"), &[]).await;

    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let document = body_json(&body);
    assert!(
        document["result"].is_object(),
        "invalid: {}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(document["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(document["result"]["serverInfo"]["name"], "stube");
}

#[tokio::test]
async fn server_discover_lists_both_versions_and_subscribe() {
    let (status, _, body) = post(
        serde_json::json!({
            "jsonrpc": "2.0", "id": 2, "method": "server/discover",
            "params": {"_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
            }},
        }),
        &[
            ("mcp-protocol-version", "2026-07-28".to_owned()),
            ("mcp-method", "server/discover".to_owned()),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let document = body_json(&body);
    let versions: Vec<String> = document["result"]["supportedVersions"]
        .as_array()
        .unwrap_or_else(|| panic!("no versions in {}", String::from_utf8_lossy(&body)))
        .iter()
        .map(|version| version.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(versions, ["2026-07-28", "2025-11-25"]);
    assert_eq!(
        document["result"]["capabilities"]["resources"]["subscribe"],
        true
    );
}

#[tokio::test]
async fn unknown_version_returns_32022_with_supported_list() {
    let (status, _, body) = post(
        serde_json::json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
        &[("mcp-protocol-version", "2025-03-26".to_owned())],
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    let document = body_json(&body);
    assert_eq!(document["error"]["code"], -32022);
    assert_eq!(
        document["error"]["data"]["supported"],
        serde_json::json!(["2026-07-28", "2025-11-25"])
    );
    assert_eq!(document["error"]["data"]["requested"], "2025-03-26");
}

#[tokio::test]
async fn missing_protocol_header_returns_32020() {
    let (status, _, body) = post(
        serde_json::json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list"}),
        &[],
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body_json(&body)["error"]["code"], -32020);
}

#[tokio::test]
async fn mcp_name_mismatch_returns_32020() {
    let (status, _, body) = post(
        serde_json::json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": {"name": "core_resolve", "arguments": {}},
        }),
        &[
            ("mcp-protocol-version", "2026-07-28".to_owned()),
            ("mcp-method", "tools/call".to_owned()),
            ("mcp-name", "core_whoami".to_owned()),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body_json(&body)["error"]["code"], -32020);
}

#[tokio::test]
async fn base64_mcp_name_is_decoded() {
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode("core_resolve");

    assert_eq!(
        stube_mcp::peek::decode_name(&format!("=?base64?{encoded}?=")).as_deref(),
        Some("core_resolve")
    );
    assert_eq!(
        stube_mcp::peek::decode_name("core_resolve").as_deref(),
        Some("core_resolve")
    );
}

#[tokio::test]
async fn oversized_chunked_body_is_413_problem() {
    let config = McpConfig {
        max_request_bytes: 8,
        ..McpConfig::default()
    };
    let router = endpoint::router(
        &config,
        ORIGIN,
        catalog(),
        enablement(),
        dispatch(),
        audit(),
    );
    let body = Body::from_stream(futures_util::stream::iter([
        Ok::<_, std::io::Error>("{\"jsonrpc\":\"2.0\","),
        Ok("\"id\":1,\"method\":\"tools/list\"}"),
    ]));
    let request = Request::post("/mcp")
        .header(header::HOST, "127.0.0.1:8080")
        .header(header::CONTENT_TYPE, "application/json")
        .header("transfer-encoding", "chunked")
        .body(body)
        .unwrap();

    let response = router.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/problem+json"
    );
}

/// A tool with the schemas MCP requires.
fn demo_tool(action: &str, read_only: bool) -> stube_sdk::mcp::ToolSpec {
    stube_sdk::mcp::ToolSpec::builder(action, "Demo", "Does a demo thing")
        .input_schema(serde_json::json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false,
        }))
        .output_schema(serde_json::json!({"type": "object"}))
        .annotations(stube_sdk::mcp::ToolAnnotations::new(
            read_only, false, read_only, false,
        ))
        .build()
        .unwrap()
}

/// A household registry with `demo` on.
struct DemoOn;

impl stube_sdk::household_modules::HouseholdModules for DemoOn {
    fn is_enabled<'a>(
        &'a self,
        _: stube_sdk::HouseholdId,
        module: &'a str,
    ) -> stube_sdk::BoxFuture<'a, Result<bool, stube_sdk::Problem>> {
        Box::pin(async move { Ok(module == "demo") })
    }

    fn enabled_set(
        &self,
        _: stube_sdk::HouseholdId,
    ) -> stube_sdk::BoxFuture<'_, Result<std::collections::BTreeSet<String>, stube_sdk::Problem>>
    {
        Box::pin(async { Ok(std::collections::BTreeSet::from(["demo".to_owned()])) })
    }
}

#[tokio::test]
async fn tools_list_is_filtered_by_scope_and_approval() {
    let catalog = std::sync::Arc::new(Catalog::new([
        ("demo_get".to_owned(), demo_tool("get", true)),
        // Read-only and in a scope the token holds, but not in the approval's snapshot.
        ("demo_peek".to_owned(), demo_tool("peek", true)),
        ("demo_create".to_owned(), demo_tool("create", false)),
    ]));
    let enablement = std::sync::Arc::new(Enablement::new(std::sync::Arc::new(DemoOn)));
    let app = endpoint::router(
        &McpConfig::default(),
        ORIGIN,
        catalog,
        enablement,
        dispatch(),
        audit(),
    );
    let principal = stube_sdk::Principal::mint(
        stube_sdk::PrincipalKind::Agent,
        stube_sdk::Jti::new("t"),
        stube_sdk::principal::Scopes::from_iter(["demo:read"]),
    )
    .with_household_id(stube_sdk::HouseholdId::new())
    .with_account_id(stube_sdk::AccountId::new())
    .with_client_id(stube_sdk::ClientId::new("agent"));
    let approval = stube_mcp::auth::Approved(std::sync::Arc::new(stube_mcp::approvals::Approval {
        tool_snapshot: vec!["demo_get".to_owned(), "demo_create".to_owned()],
        scopes: vec!["demo:read".to_owned()],
        unattended_writes: false,
        version: 1,
    }));
    let mut request = Request::post("/mcp")
        .header(header::HOST, "127.0.0.1:8080")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/list")
        .body(Body::from(
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/list",
                "params": {"_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {},
                }},
            })
            .to_string(),
        ))
        .unwrap();
    request.extensions_mut().insert(principal);
    request.extensions_mut().insert(approval);

    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let document = body_json(&body);
    let tools = document["result"]["tools"].as_array().unwrap();

    assert_eq!(tools.len(), 1, "{document}");
    assert_eq!(tools[0]["name"], "demo_get");
    assert_eq!(document["result"]["ttlMs"], 300_000);
    assert_eq!(document["result"]["cacheScope"], "private");
    for hint in [
        "readOnlyHint",
        "destructiveHint",
        "idempotentHint",
        "openWorldHint",
    ] {
        assert!(tools[0]["annotations"].get(hint).is_some(), "{document}");
    }
}

/// An agent of `household` holding `scopes`.
fn agent(household: stube_sdk::HouseholdId, scopes: &[&str]) -> stube_sdk::Principal {
    stube_sdk::Principal::mint(
        stube_sdk::PrincipalKind::Agent,
        stube_sdk::Jti::new("t"),
        stube_sdk::principal::Scopes::from_iter(scopes.iter().copied()),
    )
    .with_household_id(household)
    .with_account_id(stube_sdk::AccountId::new())
    .with_client_id(stube_sdk::ClientId::new("agent"))
}

/// An approval whose snapshot names `tools`.
fn approval(tools: &[&str]) -> stube_mcp::auth::Approved {
    stube_mcp::auth::Approved(std::sync::Arc::new(stube_mcp::approvals::Approval {
        tool_snapshot: tools.iter().map(|tool| (*tool).to_owned()).collect(),
        scopes: vec!["demo:read".to_owned()],
        unattended_writes: false,
        version: 1,
    }))
}

/// A `tools/call` for `tool` as the 2026-07-28 rules require it.
fn tool_call(tool: &str) -> Request<Body> {
    Request::post("/mcp")
        .header(header::HOST, "127.0.0.1:8080")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/call")
        .header("mcp-name", tool)
        .body(Body::from(
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": tool,
                    "arguments": {},
                    "_meta": {
                        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                        "io.modelcontextprotocol/clientCapabilities": {},
                    },
                },
            })
            .to_string(),
        ))
        .unwrap()
}

/// A dispatcher that answers one item.
struct ItemDispatch;

impl stube_mcp::pipeline::Dispatch for ItemDispatch {
    fn read_resource<'a>(
        &'a self,
        _: &'a dyn stube_sdk::mcp::ToolCallCtx,
        id: stube_sdk::GlobalId,
    ) -> stube_sdk::BoxFuture<'a, Result<stube_sdk::mcp::ResourceContents, stube_sdk::Problem>>
    {
        Box::pin(async move {
            Ok(stube_sdk::mcp::ResourceContents::text(
                id.to_string(),
                "text/plain",
                "Box",
            ))
        })
    }

    fn call<'a>(
        &'a self,
        owner: &'a str,
        action: &'a str,
        _: &'a dyn stube_sdk::mcp::ToolCallCtx,
        _: serde_json::Value,
    ) -> stube_sdk::BoxFuture<'a, Result<serde_json::Value, stube_sdk::Problem>> {
        Box::pin(async move {
            assert_eq!(owner, "demo");
            assert_eq!(action, "get");
            Ok(serde_json::json!({"id": "stube:demo:item:x", "name": "Box"}))
        })
    }
}

#[tokio::test]
async fn call_tool_is_structured_and_mirrored() {
    let catalog = std::sync::Arc::new(Catalog::new([(
        "demo_get".to_owned(),
        demo_tool("get", true),
    )]));
    let enablement = std::sync::Arc::new(Enablement::new(std::sync::Arc::new(DemoOn)));
    let app = endpoint::router(
        &McpConfig::default(),
        ORIGIN,
        catalog,
        enablement,
        std::sync::Arc::new(ItemDispatch),
        audit(),
    );
    let household = stube_sdk::HouseholdId::new();
    let mut request = tool_call("demo_get");
    request
        .extensions_mut()
        .insert(agent(household, &["demo:read"]));
    request.extensions_mut().insert(approval(&["demo_get"]));

    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let document = body_json(&body);
    let result = &document["result"];

    assert_eq!(result["isError"], false, "{document}");
    assert_eq!(
        result["structuredContent"],
        serde_json::json!({"id": "stube:demo:item:x", "name": "Box"})
    );
    assert_eq!(
        result["content"][0]["text"],
        serde_json::to_string_pretty(
            &serde_json::json!({"id": "stube:demo:item:x", "name": "Box"})
        )
        .unwrap()
    );
    assert_eq!(
        result["_meta"]["dev.stube/provenance"]["trust"], "untrusted",
        "{document}"
    );
    assert_eq!(
        result["content"][0]["annotations"]["audience"],
        serde_json::json!(["assistant"])
    );
}

/// A dispatcher that answers with the scopes the module is handed.
struct ScopeDispatch;

impl stube_mcp::pipeline::Dispatch for ScopeDispatch {
    fn call<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        ctx: &'a dyn stube_sdk::mcp::ToolCallCtx,
        _: serde_json::Value,
    ) -> stube_sdk::BoxFuture<'a, Result<serde_json::Value, stube_sdk::Problem>> {
        let scopes: Vec<String> = ctx.principal().scopes().iter().map(str::to_owned).collect();
        Box::pin(async move { Ok(serde_json::json!({"id": "x", "name": scopes.join(" ")})) })
    }
}

/// Calls the read tool `demo_get` as an agent holding `scopes`, approved for `snapshot`.
async fn call_read_tool(scopes: &[&str], snapshot: &[&str]) -> (StatusCode, serde_json::Value) {
    let app = endpoint::router(
        &McpConfig::default(),
        ORIGIN,
        std::sync::Arc::new(Catalog::new([(
            "demo_get".to_owned(),
            demo_tool("get", true),
        )])),
        std::sync::Arc::new(Enablement::new(std::sync::Arc::new(DemoOn))),
        std::sync::Arc::new(ScopeDispatch),
        audit(),
    );
    let mut request = tool_call("demo_get");
    request
        .extensions_mut()
        .insert(agent(stube_sdk::HouseholdId::new(), scopes));
    request.extensions_mut().insert(approval(snapshot));
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, body_json(&body))
}

#[tokio::test]
async fn write_scope_runs_the_read_tool_with_the_read_scope_it_declares() {
    let (status, document) = call_read_tool(&["demo:write", "files:write"], &["demo_get"]).await;

    assert_eq!(status, StatusCode::OK, "{document}");
    // The module checks scopes itself, so it is handed `demo:read`; `files:read` is not
    // what this tool declares and stays out.
    assert_eq!(
        document["result"]["structuredContent"]["name"], "demo:read demo:write files:write",
        "{document}"
    );
}

#[tokio::test]
async fn another_areas_write_or_an_admin_scope_does_not_run_a_read_tool() {
    for scope in ["files:write", "core:write", "core:admin", "instance:admin"] {
        let (status, document) = call_read_tool(&[scope], &["demo_get"]).await;

        assert_eq!(status, StatusCode::FORBIDDEN, "{scope}: {document}");
    }
}

#[tokio::test]
async fn an_older_approval_does_not_gain_the_read_tool() {
    let (status, document) = call_read_tool(&["demo:write"], &["demo_create"]).await;

    assert_eq!(status, StatusCode::OK, "{document}");
    assert_eq!(document["error"]["code"], -32602, "{document}");
}

async fn read_resource(
    uri: &str,
    scopes: &[&str],
    snapshot: &[&str],
    enabled: bool,
) -> (StatusCode, serde_json::Value) {
    use std::sync::Arc;
    let catalog =
        Catalog::new([("demo_read".to_owned(), demo_tool("read", true))]).with_resources([(
            "demo",
            &stube_sdk::mcp::ResourceSpec::new("item", "text/plain", false),
        )]);
    let app = endpoint::router(
        &McpConfig::default(),
        ORIGIN,
        Arc::new(catalog),
        if enabled {
            Arc::new(Enablement::new(Arc::new(DemoOn)))
        } else {
            enablement()
        },
        Arc::new(ItemDispatch),
        audit(),
    );
    let mut request = Request::post("/mcp")
        .header(header::HOST, "127.0.0.1:8080")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "resources/read")
        .header("mcp-name", uri)
        .body(Body::from(
            serde_json::json!({"jsonrpc":"2.0","id":1,"method":"resources/read",
            "params":{"uri":uri,"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28",
            "io.modelcontextprotocol/clientCapabilities":{}}}})
            .to_string(),
        ))
        .unwrap();
    request
        .extensions_mut()
        .insert(agent(stube_sdk::HouseholdId::new(), scopes));
    request.extensions_mut().insert(approval(snapshot));
    let response = app.oneshot(request).await.unwrap();
    if response.status() == StatusCode::FORBIDDEN {
        let challenge = response.headers()[header::WWW_AUTHENTICATE]
            .to_str()
            .unwrap();
        assert!(challenge.contains("scope=\"demo:read\""));
        assert!(challenge.contains(&format!(
            "resource_metadata=\"{ORIGIN}/.well-known/oauth-protected-resource/mcp\""
        )));
    }
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, body_json(&body))
}

#[tokio::test]
async fn registered_resource_requires_current_read_access() {
    let uri = "stube:demo:item:01927b28-20fc-766a-a8e3-d6520ad00001";
    let approved = &["demo_read"][..];
    let (_, reply) = read_resource(uri, &["demo:write"], approved, true).await;
    let content = &reply["result"]["contents"][0];
    assert_eq!(content["text"], "Box", "{reply}");
    assert_eq!(content["uri"], uri);
    assert_eq!(
        content["_meta"]["dev.stube/provenance"],
        serde_json::json!({"trust":"untrusted","sources":[uri]})
    );
    assert_eq!(reply["result"]["ttlMs"], 0);
    assert_eq!(
        read_resource(uri, &["other:read"], approved, true).await.0,
        StatusCode::FORBIDDEN
    );
    for (name, snapshot, enabled) in [
        (uri, &[][..], true),
        (uri, approved, false),
        ("file:///etc/hosts", approved, true),
        (
            "stube:demo:other:01927b28-20fc-766a-a8e3-d6520ad00001",
            approved,
            true,
        ),
    ] {
        let (_, reply) = read_resource(name, &["demo:read"], snapshot, enabled).await;
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
        assert_eq!(
            reply["error"]["data"]["type"],
            "urn:stube:problem:not-found"
        );
    }
}
