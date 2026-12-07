//! The `/mcp` endpoint (mcp-host tasks 2.2 and 2.3): both protocol versions, the guard,
//! the protocol headers and the discovery document.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use stube_mcp::config::McpConfig;
use stube_mcp::endpoint;
use tower::ServiceExt;

const ORIGIN: &str = "http://127.0.0.1:8080";

fn router() -> axum::Router {
    endpoint::router(
        &McpConfig::default(),
        ORIGIN,
        std::sync::Arc::new(std::collections::HashMap::new()),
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
        std::sync::Arc::new(std::collections::HashMap::new()),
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
