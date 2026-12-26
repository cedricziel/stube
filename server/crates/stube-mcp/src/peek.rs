//! The protocol-header checks of design D2, step 5, and the `RpcPeek` they share with
//! groups 3 and 8: buffer the body up to `mcp.max_request_bytes`, read the method and the
//! named item, and reject a request whose `Mcp-Method` or `Mcp-Name` disagrees with it.
//!
//! These are the 2026-07-28 rules; a request that announces 2025-11-25 (or negotiates it
//! with `initialize`) is not held to them, and rmcp's own version checks run after.

use std::sync::Arc;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use http::Method;
use http::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};
use stube_sdk::{CoreProblem, Problem};

use crate::aggregate::{OVERFLOW_TOOL, Rejected};
use crate::audit::Outcome;
use crate::endpoint::VERSIONS;

/// `Mcp-Method`, the request's method as the client saw it.
pub const MCP_METHOD: HeaderName = HeaderName::from_static("mcp-method");
/// `Mcp-Name`, the tool, resource or prompt the request names.
pub const MCP_NAME: HeaderName = HeaderName::from_static("mcp-name");
/// `MCP-Protocol-Version`, the revision the request speaks.
pub const MCP_PROTOCOL_VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");

/// The revision whose header rules this layer enforces.
const STRICT_VERSION: &str = "2026-07-28";

/// The middleware's state.
#[derive(Debug, Clone)]
pub struct HeaderLayer {
    /// The largest body accepted.
    pub max_request_bytes: usize,
    /// Tool calls of one `(household, client)`.
    pub tools: Arc<crate::limits::KeyedLimit>,
    /// Tool calls of one account, across its clients.
    pub account_tools: Arc<crate::limits::KeyedLimit>,
    /// The tools and the scopes they require.
    pub catalog: Arc<crate::catalog::Catalog>,
    /// OAuth metadata for insufficient-scope challenges.
    pub metadata: String,
    /// Where throttled and scope-denied calls are counted.
    pub audit: Arc<crate::audit::Audit>,
}

/// Reads the body once, checks the protocol headers against it, and hands the rebuilt
/// request on.
pub async fn check_headers(
    State(layer): State<Arc<HeaderLayer>>,
    request: Request,
    next: Next,
) -> Response {
    if request.method() != Method::POST {
        return next.run(request).await;
    }
    let version = request
        .headers()
        .get(&MCP_PROTOCOL_VERSION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let (parts, body) = request.into_parts();
    let Ok(bytes) = to_bytes(body, layer.max_request_bytes).await else {
        return Problem::core(CoreProblem::PayloadTooLarge).into_response();
    };
    // Not a JSON-RPC body; rmcp answers it.
    let Some(peek) = RpcPeek::parse(&bytes) else {
        return next
            .run(Request::from_parts(parts, Body::from(bytes)))
            .await;
    };
    if let Some(problem) = peek.problem(&parts.headers, version.as_deref()) {
        return problem;
    }
    if peek.method == "resources/read"
        && let Some(refused) = insufficient_scope(&layer, &parts.extensions, &peek)
    {
        return refused;
    }
    if peek.method == "tools/call" {
        // A tool added after the approval is not in its snapshot: unknown to the client.
        if let Some(unknown) = outside_snapshot(&parts.extensions, &peek) {
            return unknown;
        }
        if let Some(over) = over_tool_limit(&layer, &parts.extensions) {
            note_rejected(
                &layer,
                &parts.extensions,
                &peek,
                version.as_deref(),
                Outcome::RateLimited,
            );
            return over;
        }
        if let Some(refused) = insufficient_scope(&layer, &parts.extensions, &peek) {
            note_rejected(
                &layer,
                &parts.extensions,
                &peek,
                version.as_deref(),
                Outcome::DeniedScope,
            );
            return refused;
        }
    }
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}

/// Counts a rejected tool call for the audit log, under the tool's name when the global
/// catalog has it and under `*` otherwise, so a client cannot mint keys with invented names.
///
/// The household's enablement is not read here, so a tool of a module the household has
/// turned off is counted under its own name (design D7). The bearer layer guarantees the
/// principal's household, account and client, so the early returns are unreachable guards.
fn note_rejected(
    layer: &HeaderLayer,
    extensions: &http::Extensions,
    peek: &RpcPeek,
    version: Option<&str>,
    outcome: Outcome,
) {
    let Some(principal) = extensions.get::<stube_sdk::Principal>() else {
        return;
    };
    let (Some(household), Some(account), Some(client)) = (
        principal.household_id(),
        principal.account_id(),
        principal.client_id(),
    ) else {
        return;
    };
    let tool = peek
        .name
        .as_deref()
        .filter(|name| layer.catalog.entry(name).is_some())
        .unwrap_or(OVERFLOW_TOOL);
    layer.audit.note_rejected(Rejected {
        household,
        account,
        client,
        tool,
        outcome,
        protocol_version: version.unwrap_or(VERSIONS[0].as_str()),
    });
}

/// The 429 for a tool call past its client's or account's bucket.
fn over_tool_limit(layer: &HeaderLayer, extensions: &http::Extensions) -> Option<Response> {
    let principal = extensions.get::<stube_sdk::Principal>()?;
    let household = principal.household_id()?;
    let client = principal.client_id()?;
    if !layer
        .tools
        .acquire(&format!("{household}/{}", client.as_str()))
    {
        return Some(Problem::core(CoreProblem::RateLimited).into_response());
    }
    let account = principal.account_id()?;
    (!layer.account_tools.acquire(&format!("{account}")))
        .then(|| Problem::core(CoreProblem::RateLimited).into_response())
}

/// The JSON-RPC "unknown tool" answer for a tool the approval's snapshot does not name.
fn outside_snapshot(extensions: &http::Extensions, peek: &RpcPeek) -> Option<Response> {
    let approved = extensions.get::<crate::auth::Approved>()?;
    let name = peek.name.as_deref()?;
    if approved.0.tool_snapshot.iter().any(|tool| tool == name) {
        return None;
    }
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": peek.id,
        "error": {"code": -32602, "message": format!("Unknown tool: {name}")},
    })
    .to_string();
    let mut response = (http::StatusCode::OK, body).into_response();
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    Some(response)
}

/// The 403 for a tool whose scopes the caller does not hold.
fn insufficient_scope(
    layer: &HeaderLayer,
    extensions: &http::Extensions,
    peek: &RpcPeek,
) -> Option<Response> {
    let principal = extensions.get::<stube_sdk::Principal>()?;
    let name = peek.name.as_deref()?;
    let entry = if peek.method == "resources/read" {
        layer.catalog.resource(&name.parse().ok()?)?
    } else {
        layer.catalog.entry(name)?
    };
    let missing: Vec<&str> = entry
        .scopes()
        .iter()
        .map(String::as_str)
        .filter(|scope| !crate::catalog::satisfies(principal.scopes(), scope))
        .collect();
    if missing.is_empty() {
        return None;
    }
    let challenge = if peek.method == "resources/read" {
        format!(
            "Bearer error=\"insufficient_scope\", scope=\"{}\", resource_metadata=\"{}\"",
            entry.scopes().join(" "),
            layer.metadata
        )
    } else {
        format!(
            "Bearer error=\"insufficient_scope\", scope=\"{}\"",
            missing.join(" ")
        )
    };
    let mut problem = Problem::core(CoreProblem::Forbidden);
    if let Ok(value) = HeaderValue::from_str(&challenge) {
        problem = problem.with_header(http::header::WWW_AUTHENTICATE, value);
    }
    Some(problem.into_response())
}

/// What the host needs from a request body before rmcp sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcPeek {
    /// The JSON-RPC id, for an error answer.
    pub id: Value,
    /// The method.
    pub method: String,
    /// The tool, resource or prompt the params name.
    pub name: Option<String>,
}

impl RpcPeek {
    /// The peek of `bytes`, or `None` when they are not a JSON-RPC request object.
    #[must_use]
    pub fn parse(bytes: &Bytes) -> Option<Self> {
        let document: Value = serde_json::from_slice(bytes).ok()?;
        let object = document.as_object()?;
        let method = object.get("method")?.as_str()?.to_owned();
        let params = object.get("params");
        let name = params
            .and_then(|params| {
                params
                    .get(if method == "resources/read" {
                        "uri"
                    } else {
                        "name"
                    })
                    .and_then(|name| name.as_str())
            })
            .map(str::to_owned);
        Some(Self {
            id: object.get("id").cloned().unwrap_or(Value::Null),
            method,
            name,
        })
    }

    /// The `-32020` or `-32022` answer for a protocol header that disagrees with the
    /// request, if any.
    #[must_use]
    pub fn problem(&self, headers: &HeaderMap, version: Option<&str>) -> Option<Response> {
        // `initialize` negotiates the version; every other request names it.
        if self.method != "initialize" {
            let Some(version) = version else {
                return Some(self.invalid("Missing MCP-Protocol-Version header"));
            };
            if !matches!(version, "2026-07-28" | "2025-11-25") {
                return Some(self.unsupported(version));
            }
            if version != STRICT_VERSION {
                return None;
            }
        } else if version.is_some_and(|version| !matches!(version, "2026-07-28" | "2025-11-25")) {
            return None;
        }
        if version != Some(STRICT_VERSION) {
            return None;
        }
        let method = header(headers, &MCP_METHOD);
        if method.as_deref() != Some(self.method.as_str()) {
            return Some(self.invalid("Mcp-Method does not name the request's method"));
        }
        let named = matches!(
            self.method.as_str(),
            "tools/call" | "resources/read" | "prompts/get"
        );
        if named {
            let sent = header(headers, &MCP_NAME).and_then(|name| decode_name(&name));
            if sent.as_deref() != self.name.as_deref() {
                return Some(self.invalid("Mcp-Name does not name the request's item"));
            }
        }
        None
    }

    /// The HTTP 400 with a JSON-RPC `-32022` body naming both versions.
    fn unsupported(&self, requested: &str) -> Response {
        let body = json!({
            "jsonrpc": "2.0",
            "id": self.id,
            "error": {
                "code": -32022,
                "message": format!("Unsupported MCP-Protocol-Version: {requested}"),
                "data": {"supported": [STRICT_VERSION, "2025-11-25"], "requested": requested},
            },
        })
        .to_string();
        let mut response = (http::StatusCode::BAD_REQUEST, body).into_response();
        response
            .headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        response
    }

    /// The HTTP 400 with a JSON-RPC `-32020` body.
    fn invalid(&self, message: &str) -> Response {
        let body = json!({
            "jsonrpc": "2.0",
            "id": self.id,
            "error": {"code": -32020, "message": message},
        })
        .to_string();
        let mut response = (http::StatusCode::BAD_REQUEST, body).into_response();
        response
            .headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        response
    }
}

/// A header's trimmed text.
fn header(headers: &HeaderMap, name: &HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_owned())
}

/// `Mcp-Name`, decoding the `=?base64?…?=` sentinel form.
#[must_use]
pub fn decode_name(value: &str) -> Option<String> {
    let Some(inner) = value
        .strip_prefix("=?base64?")
        .and_then(|rest| rest.strip_suffix("?="))
    else {
        return Some(value.to_owned());
    };
    base64::engine::general_purpose::STANDARD
        .decode(inner)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
}
