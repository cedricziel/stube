//! The `/mcp` endpoint (mcp-host design D1, D2 and D13): one rmcp service serving both
//! protocol versions, mounted behind the Origin/Host guard.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Instant;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use http::header::{ALLOW, HeaderValue, ORIGIN};
use http::{Method, StatusCode};
use rmcp::ServerHandler;
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult,
    PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer};
use stube_sdk::{CoreProblem, Principal, Problem};

use crate::audit::{Audit, Entry};
use crate::catalog::{Catalog, Enablement, TTL_MS, View};
use crate::config::McpConfig;
use crate::confirm::{Asking, Caller, Confirm};
use crate::pipeline::{CallCtx, Dispatch, Gate, Pipeline};
use crate::published;
use crate::sessions::{Sessions, own_session};

/// The server's `name` in `initialize`, which `Mcp-Name` must echo.
pub const SERVER_NAME: &str = "stube";

/// The revisions this host implements, newest first (design D1).
pub const VERSIONS: [ProtocolVersion; 2] =
    [ProtocolVersion::V_2026_07_28, ProtocolVersion::V_2025_11_25];

/// The MCP server: discovery, and the tool catalog the request's scopes, household and
/// approval narrow.
#[derive(Debug, Clone)]
pub struct StubeMcp {
    info: ServerConfig,
    catalog: Arc<Catalog>,
    enablement: Arc<Enablement>,
    pipeline: Arc<Pipeline>,
    audit: Arc<Audit>,
}

impl StubeMcp {
    /// A server advertising tools, resources, prompts and subscriptions, listing
    /// `catalog`'s tools for the modules `enablement` reports on.
    #[must_use]
    pub fn new(
        catalog: Arc<Catalog>,
        enablement: Arc<Enablement>,
        dispatch: Arc<dyn Dispatch>,
        audit: Arc<Audit>,
    ) -> Self {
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
            pipeline: Arc::new(Pipeline::new(Arc::clone(&catalog), dispatch)),
            catalog,
            enablement,
            audit,
        }
    }

    /// What the request may see: its scopes, the household's modules and the approval's
    /// snapshot.
    async fn view(&self, context: &RequestContext<RoleServer>) -> Result<View, ErrorData> {
        let (principal, approval) = request_parts(context)?;
        let household = principal
            .household_id()
            .ok_or_else(|| ErrorData::internal_error("the request has no household", None))?;
        let enabled = self
            .enablement
            .enabled(household, Instant::now())
            .await
            .map_err(|_| {
                ErrorData::internal_error("could not read the household's modules", None)
            })?;
        Ok(View::new(
            principal.scopes().clone(),
            enabled,
            approval.0.tool_snapshot.clone(),
        ))
    }
}

impl ServerHandler for StubeMcp {
    fn get_info(&self) -> ServerConfig {
        self.info.clone()
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&VERSIONS)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let (principal, approval) = request_parts(&context)?;
        let household = principal
            .household_id()
            .ok_or_else(|| ErrorData::internal_error("the request has no household", None))?;
        let enabled = self
            .enablement
            .enabled(household, Instant::now())
            .await
            .map_err(|_| {
                ErrorData::internal_error("could not read the household's modules", None)
            })?;
        let view = View::new(
            principal.scopes().clone(),
            enabled,
            approval.0.tool_snapshot.clone(),
        );
        let tools = self
            .catalog
            .list(&view)
            .filter_map(|entry| entry.tool().map(|spec| tool(entry.name(), spec)))
            .collect();
        // D3: clients cache the list for five minutes, private to this token.
        Ok(ListToolsResult::with_all_items(tools)
            .with_ttl_ms(TTL_MS)
            .with_cache_scope(CacheScope::Private))
    }

    async fn read_resource(
        &self,
        request: rmcp::model::ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<rmcp::model::ReadResourceResponse, ErrorData> {
        use futures_util::FutureExt as _;
        let missing = || resource_error(Problem::core(CoreProblem::NotFound));
        let id = request
            .uri
            .parse::<stube_sdk::GlobalId>()
            .map_err(|_| missing())?;
        let entry = self.catalog.resource(&id).ok_or_else(missing)?;
        let (principal, approval) = request_parts(&context)?;
        let granted = approval.0.scopes.iter().cloned().collect();
        if !entry.visible(&self.view(&context).await?)
            || !entry
                .scopes()
                .iter()
                .all(|scope| crate::catalog::satisfies(&granted, scope))
        {
            return Err(missing());
        }
        let scope = stube_sdk::TxScope::from_principal(principal).map_err(|_| missing())?;
        let caller = principal
            .clone()
            .with_scopes(entry.call_scopes(principal.scopes()));
        let ctx = CallCtx::new(caller, scope, context.ct.clone());
        let contents = std::panic::AssertUnwindSafe(async {
            self.pipeline.dispatch.read_resource(&ctx, id).await
        })
        .catch_unwind()
        .await
        .map_err(|_| ErrorData::internal_error("resource read failed", None))?
        .map_err(resource_error)?;
        resource_result(&request.uri, contents)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let (principal, _) = request_parts(&context)?;
        let household = principal
            .household_id()
            .ok_or_else(|| ErrorData::internal_error("the request has no household", None))?;
        // Who to audit is settled before the tool can run: no call goes unrecorded.
        let (Some(account), Some(client)) = (
            principal.account_id(),
            principal
                .client_id()
                .filter(|client| !client.as_str().is_empty()),
        ) else {
            return Err(ErrorData::internal_error(
                "the request has no account or client",
                None,
            ));
        };
        let view = self.view(&context).await?;
        // A request's scope, so a tool's write is refused like a REST write when the
        // household turns the module off while the call runs (core-foundation D14).
        let scope = stube_sdk::TxScope::from_principal(principal)
            .map_err(|_| ErrorData::internal_error("the request has no household", None))?;
        let caller = match self.catalog.entry(&request.name) {
            Some(entry) => principal
                .clone()
                .with_scopes(entry.call_scopes(principal.scopes())),
            None => principal.clone(),
        };
        let ctx = CallCtx::new(caller, scope, context.ct.clone());
        let args = request.arguments.map_or_else(
            || serde_json::Value::Object(serde_json::Map::new()),
            serde_json::Value::Object,
        );
        let arguments_hmac = self.audit.arguments_hmac(&args);
        // Without the extension there is no gate, and nothing destructive runs.
        let gate = context
            .extensions
            .get::<http::request::Parts>()
            .and_then(|parts| parts.extensions.get::<Arc<Confirm>>())
            .map(|confirm| Gate {
                confirm,
                caller: Caller {
                    principal,
                    asking: asking(&context),
                    state: request.request_state.as_deref(),
                    responses: request.input_responses.as_ref(),
                },
                audit: &self.audit,
            });
        let started = Instant::now();
        let (result, verdict) = crate::replay::Call {
            pipeline: &self.pipeline,
            name: &request.name,
            view: &view,
            ctx: &ctx,
            audit: &self.audit,
            gate,
            request: &context,
        }
        .run(args)
        .await;
        if let Some(verdict) = verdict {
            let verdict = verdict.or_cancelled(context.ct.is_cancelled());
            self.audit
                .record(Entry {
                    household,
                    account,
                    client: client.clone(),
                    tool: request.name.to_string(),
                    arguments_hmac,
                    outcome: verdict.outcome,
                    problem_type: verdict.problem_type,
                    protocol_version: protocol_version(&context),
                    duration_ms: i32::try_from(started.elapsed().as_millis()).unwrap_or(i32::MAX),
                    count: 1,
                })
                .await;
        }
        result
    }
}

/// How the client can be asked: with the form mode of `elicitation` (an empty capability
/// means forms), by the rules of the revision it speaks.
fn asking(context: &RequestContext<RoleServer>) -> Asking<'_> {
    let forms = context
        .client_capabilities()
        .and_then(|capabilities| capabilities.elicitation)
        .is_some_and(|elicitation| elicitation.form.is_some() || elicitation.url.is_none());
    if !forms {
        Asking::Never
    } else if protocol_version(context).as_str() >= ProtocolVersion::V_2026_07_28.as_str() {
        Asking::Again
    } else {
        Asking::Waiting(context)
    }
}

fn resource_error(problem: Problem) -> ErrorData {
    if problem.status().is_server_error() {
        return ErrorData::internal_error("resource read failed", None);
    }
    let safe = if problem.status() == StatusCode::PAYLOAD_TOO_LARGE {
        problem
    } else {
        Problem::core(CoreProblem::NotFound)
    };
    ErrorData::resource_not_found(safe.title().to_owned(), Some(serde_json::json!(safe)))
}

fn resource_result(
    uri: &str,
    data: stube_sdk::mcp::ResourceContents,
) -> Result<rmcp::model::ReadResourceResponse, ErrorData> {
    use base64::Engine as _;
    use rmcp::model::{MetaObject, ReadResourceResult, ResourceContents};
    let invalid = || ErrorData::internal_error("invalid resource contents", None);
    if data.uri != uri {
        return Err(invalid());
    }
    let content = match (data.text, data.blob) {
        (Some(text), None) => ResourceContents::text(text, uri),
        (None, Some(bytes)) => {
            ResourceContents::blob(base64::engine::general_purpose::STANDARD.encode(bytes), uri)
        }
        _ => return Err(invalid()),
    };
    let mut meta = MetaObject::new();
    meta.insert(
        crate::pipeline::PROVENANCE_META.to_owned(),
        serde_json::json!({"trust":"untrusted","sources":[uri]}),
    );
    let mut result = ReadResourceResult::new(vec![
        content
            .with_mime_type(data.mime_type)
            .with_meta(meta.clone()),
    ])
    .with_ttl_ms(0)
    .with_cache_scope(CacheScope::Private);
    result.meta = Some(meta);
    Ok(result.into())
}

/// The revision the request speaks: its `MCP-Protocol-Version` header, else the version
/// negotiated for the session or named in `_meta`, else the newest this host implements.
fn protocol_version(context: &RequestContext<RoleServer>) -> String {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|parts| parts.headers.get(&crate::peek::MCP_PROTOCOL_VERSION))
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .or_else(|| {
            context
                .protocol_version()
                .map(|version| version.as_str().to_owned())
        })
        .unwrap_or_else(|| VERSIONS[0].as_str().to_owned())
}

/// The caller and approval the bearer layer attached to the HTTP request.
fn request_parts(
    context: &RequestContext<RoleServer>,
) -> Result<(&Principal, &crate::auth::Approved), ErrorData> {
    let parts = context
        .extensions
        .get::<http::request::Parts>()
        .ok_or_else(|| ErrorData::internal_error("the request has no HTTP parts", None))?;
    let principal = parts
        .extensions
        .get::<Principal>()
        .ok_or_else(|| ErrorData::internal_error("the request is not authenticated", None))?;
    let approval = parts
        .extensions
        .get::<crate::auth::Approved>()
        .ok_or_else(|| ErrorData::internal_error("the request has no approval", None))?;
    Ok((principal, approval))
}

/// One catalog entry as MCP describes it, with all four hints (design D3).
fn tool(name: &str, spec: &stube_sdk::mcp::ToolSpec) -> Tool {
    let mut schema = spec.input_schema.clone();
    if spec.transactional_replay && !spec.annotations.read_only {
        schema["properties"]["idempotency_key"] =
            serde_json::json!({"type":"string","minLength":1,"maxLength":255});
        if spec.annotations.destructive {
            if let Some(required) = schema["required"].as_array_mut() {
                required.push(serde_json::json!("idempotency_key"));
            } else {
                schema["required"] = serde_json::json!(["idempotency_key"]);
            }
        }
    }
    let input_schema = schema.as_object().cloned().unwrap_or_default();
    let mut tool = Tool::new(name.to_owned(), spec.description.clone(), input_schema)
        .with_title(spec.title.clone())
        .with_annotations(ToolAnnotations::from_raw(
            Some(spec.title.clone()),
            Some(spec.annotations.read_only),
            Some(spec.annotations.destructive),
            Some(spec.annotations.idempotent),
            Some(spec.annotations.open_world),
        ));
    if let Some(output) = spec.output_schema.as_object() {
        tool = tool.with_raw_output_schema(Arc::new(published::output(output)));
    }
    tool
}

/// The `/mcp` router: the rmcp service behind the guard, ready to be nested at `/mcp`.
///
/// `allowed_origins` is the server's own origin plus `[mcp].allowed_origins`.
pub fn router(
    config: &McpConfig,
    server_origin: &str,
    catalog: Arc<Catalog>,
    enablement: Arc<Enablement>,
    dispatch: Arc<dyn Dispatch>,
    audit: Arc<Audit>,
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
    let catalog_for_service = Arc::clone(&catalog);
    let audit_for_service = Arc::clone(&audit);
    let manager = Arc::new(LocalSessionManager::default());
    let sessions = Arc::new(Sessions::new(Arc::clone(&manager)));
    let server = StreamableHttpService::new(
        move || {
            Ok(StubeMcp::new(
                Arc::clone(&catalog_for_service),
                Arc::clone(&enablement),
                Arc::clone(&dispatch),
                Arc::clone(&audit_for_service),
            ))
        },
        manager,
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
        metadata: format!("{server_origin}/.well-known/oauth-protected-resource/mcp"),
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
        audit,
    });
    Router::new()
        .fallback_service(server)
        .layer(middleware::from_fn_with_state(
            headers,
            crate::peek::check_headers,
        ))
        .layer(middleware::from_fn_with_state(sessions, own_session))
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
