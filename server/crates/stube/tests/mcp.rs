//! The MCP endpoint as the server mounts it (mcp-host task 2.3): the discovery document
//! names it, and the transport answers under `/mcp` when `[mcp].enabled` is set.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::io::{Read as _, Write as _};
use std::time::Duration;

use axum::Router;
use inprocess::{base_env, serve, sources, wait_ready};
use stube::server;
use stube_db::testing::TestDb;
use tempfile::TempDir;

/// Starts a server with `[mcp]` enabled, returning its address and the handle that keeps
/// it running.
async fn start(db: &TestDb, dir: &TempDir) -> (String, inprocess::Running) {
    let addr = format!("127.0.0.1:{}", net::closed_port());
    let mut env = base_env(db, &addr);
    env.push(("STUBE_MCP__ENABLED", "true".to_owned()));
    let loaded = server::load(&sources(&env, dir), Vec::new()).unwrap();
    let running = serve(loaded, Router::new());
    wait_ready(&addr).await;
    (addr, running)
}

/// One raw POST with a JSON body; returns status and body.
fn post(addr: &str, path: &str, body: &str) -> (u16, String) {
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .unwrap_or(0);
    (status, response)
}

#[tokio::test(flavor = "multi_thread")]
async fn discovery_document_lists_mcp_endpoint() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (addr, _running) = start(&db, &dir).await;

    let document = net::get(&addr, "/.well-known/stube").unwrap();

    assert!(
        document.contains("\"mcp\":{\"endpoint\":\"/mcp\"}"),
        "{document}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn mcp_endpoint_requires_an_agent_token() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (addr, _running) = start(&db, &dir).await;
    let body = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "1"},
        },
    })
    .to_string();

    let (status, response) = post(&addr, "/mcp", &body);

    assert_eq!(status, 401, "{response}");
    assert!(
        response.contains("resource_metadata=\"http://")
            && response.contains("/.well-known/oauth-protected-resource/mcp"),
        "{response}"
    );
}
