//! The `/mcp` endpoint (mcp-host design D1, D2 and D13): one rmcp service serving both
//! protocol versions, mounted behind the Origin/Host guard.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use http::header::{ALLOW, HeaderValue, ORIGIN};
use http::{Method, StatusCode};
use rmcp::ServerHandler;
use rmcp::model::{Implementation, ProtocolVersion, ServerCapabilities, ServerConfig};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use stube_sdk::{CoreProblem, Problem};

use crate::config::McpConfig;

/// The server's `name` in `initialize`, which `Mcp-Name` must echo.
pub const SERVER_NAME: &str = "stube";

/// The revisions this host implements, newest first (design D1).
pub const VERSIONS: [ProtocolVersion; 2] =
    [ProtocolVersion::V_2026_07_28, ProtocolVersion::V_2025_11_25];

/// The MCP server. Group 2 serves discovery only; tools arrive with their groups.
#[derive(Debug, Clone)]
pub struct StubeMcp {
    info: ServerConfig,
}

impl StubeMcp {
    /// A server advertising tools, resources, prompts and subscriptions.
    #[must_use]
    pub fn new() -> Self {
        let capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_prompts()
            .enable_resources_subscribe()
            .build();
        Self {
            info: ServerConfig::new(capabilities)
                .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
                .with_protocol_version(ProtocolVersion::V_2026_07_28),
        }
    }
}

impl Default for StubeMcp {
    fn default() -> Self {
        Self::new()
    }
}

impl ServerHandler for StubeMcp {
    fn get_info(&self) -> ServerConfig {
        self.info.clone()
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&VERSIONS)
    }
}

/// The `/mcp` router: the rmcp service behind the guard, ready to be nested at `/mcp`.
///
/// `allowed_origins` is the server's own origin plus `[mcp].allowed_origins`.
#[expect(
    clippy::implicit_hasher,
    reason = "the catalog is built once with the default hasher"
)]
pub fn router(
    config: &McpConfig,
    server_origin: &str,
    catalog: Arc<HashMap<String, Vec<String>>>,
) -> Router {
    let mut allowed = vec![server_origin.to_owned()];
    allowed.extend(config.allowed_origins.iter().cloned());
    // rmcp compares the `Host` header against bare hosts, and `Origin` against origins.
    let mut hosts = vec![
        server_origin
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .to_owned(),
    ];
    hosts.extend(config.allowed_origins.iter().map(|origin| {
        origin
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .to_owned()
    }));
    let server = StreamableHttpService::new(
        || Ok(StubeMcp::new()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(true)
            .with_json_response(true)
            .with_sse_keep_alive(Some(std::time::Duration::from_secs(15)))
            .with_stateless_protocol_metadata_required(false)
            .with_max_request_body_bytes(config.max_request_bytes)
            .with_allowed_hosts(hosts)
            .with_allowed_origins(allowed.clone()),
    );
    let headers = Arc::new(crate::peek::HeaderLayer {
        max_request_bytes: config.max_request_bytes,
        tools: Arc::new(crate::limits::KeyedLimit::new(
            config.rate_limit.tool_calls_per_minute,
            config.rate_limit.tool_call_burst,
        )),
        account_tools: Arc::new(crate::limits::KeyedLimit::new(
            config.rate_limit.account_tool_calls_per_minute,
            config.rate_limit.tool_call_burst,
        )),
        catalog,
    });
    Router::new()
        .fallback_service(server)
        .layer(middleware::from_fn_with_state(
            headers,
            crate::peek::check_headers,
        ))
        .layer(middleware::from_fn(guard))
        .with_state(())
}

/// The Origin/Host guard (design D2, step 1): a foreign `Origin` is `forbidden`, and a
/// safe request without a legacy session is `method-not-allowed`.
async fn guard(request: Request, next: Next) -> Response {
    if let Some(origin) = request.headers().get(ORIGIN) {
        let host = request
            .headers()
            .get(http::header::HOST)
            .and_then(|host| host.to_str().ok())
            .unwrap_or_default();
        let own = format!("http://{host}");
        let secure = format!("https://{host}");
        let allowed = origin.to_str().is_ok_and(|origin| {
            origin == own
                || origin == secure
                // A same-origin request can also be written without a scheme.
                || origin.trim_start_matches("http://").trim_start_matches("https://") == host
        });
        if !allowed {
            return Problem::core(CoreProblem::Forbidden).into_response();
        }
    }
    let method = request.method().clone();
    if matches!(method, Method::GET | Method::DELETE)
        && !request.headers().contains_key("mcp-session-id")
    {
        return (
            StatusCode::METHOD_NOT_ALLOWED,
            [(ALLOW, HeaderValue::from_static("POST"))],
            Problem::core(CoreProblem::MethodNotAllowed),
        )
            .into_response();
    }
    next.run(request).await
}
