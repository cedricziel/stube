//! Private observations from the Photos app's upload ledger.

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{Method, StatusCode};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::ModuleCtx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required, response::Response};
use stube_sdk::principal::{Principal, PrincipalKind};
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::TxScope;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::http::{json_response, problem_response};

const PATH: &str = "/phone-backups";

/// Resource counts for the selected, accessible media. A completed scan can still have failures.
#[derive(Serialize, Deserialize, ToSchema, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
struct PhotosPhoneBackup {
    /// Random backup enrollment UUID.
    #[schema(value_type = String, format = "uuid")]
    device_id: Uuid,
    /// Phone observation time in Unix milliseconds.
    observed_ms: i64,
    /// Last run to reach the end of its scan, in Unix milliseconds.
    last_completed_ms: Option<i64>,
    /// Whether the latest run reached the end of its scan.
    completed: bool,
    done: i32,
    failed: i32,
    queued: i32,
    skipped: i32,
    unread_shared: i32,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PhotosReportPhoneBackup {
    /// The household of the upload ledger. Must match the signed-in household.
    household: String,
    report: PhotosPhoneBackup,
}

#[derive(Serialize, ToSchema)]
struct PhotosPhoneBackups {
    reports: Vec<PhotosPhoneBackup>,
}

fn account(principal: &Principal) -> Result<Uuid, Problem> {
    principal
        .account_id()
        .filter(|_| crate::albums::holds_role(principal))
        .map(|id| id.uuid())
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))
}

async fn list(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
) -> Result<PhotosPhoneBackups, Problem> {
    let owner = account(principal)?;
    let mut tx = ctx.begin(scope).await?;
    let reports = sqlx::query_as(
        "SELECT device_id, observed_ms, last_completed_ms, completed, done, failed, queued, \
         skipped, unread_shared FROM m_photos.phone_backups WHERE account_id = $1 \
         ORDER BY observed_ms DESC, device_id LIMIT 50",
    )
    .bind(owner)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(PhotosPhoneBackups { reports })
}

async fn read(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
) -> Result<Json<PhotosPhoneBackups>, Problem> {
    let scope = TxScope::from_principal(&principal)?;
    list(&ctx, &scope, &principal).await.map(Json)
}

async fn record(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    if principal.kind() != PrincipalKind::User {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let owner = account(&principal)?;
    let request: PhotosReportPhoneBackup = serde_json::from_slice(&body)
        .map_err(|_| Problem::validation([FieldError::new("", "Invalid phone backup report")]))?;
    if request.household != principal.household_id().to_string() {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let r = request.report;
    let now = time::OffsetDateTime::now_utc().unix_timestamp() * 1000;
    if !(1..=now + 300_000).contains(&r.observed_ms)
        || r.last_completed_ms
            .is_some_and(|ms| !(1..=r.observed_ms).contains(&ms))
        || (r.completed && r.last_completed_ms.is_none())
        || [r.done, r.failed, r.queued, r.skipped, r.unread_shared]
            .into_iter()
            .any(|n| n < 0)
    {
        return Err(Problem::validation([FieldError::new(
            "",
            "Invalid phone backup times or counts",
        )]));
    }
    let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
    sqlx::query(
        "INSERT INTO m_photos.phone_backups AS p (household_id, account_id, device_id, \
         observed_ms, last_completed_ms, completed, done, failed, queued, skipped, unread_shared) \
         VALUES (core.current_household(), $1,$2,$3,$4,$5,$6,$7,$8,$9,$10) \
         ON CONFLICT (household_id, account_id, device_id) DO UPDATE SET \
         observed_ms = excluded.observed_ms, last_completed_ms = excluded.last_completed_ms, \
         completed = excluded.completed, done = excluded.done, failed = excluded.failed, \
         queued = excluded.queued, skipped = excluded.skipped, unread_shared = excluded.unread_shared \
         WHERE p.observed_ms < excluded.observed_ms",
    )
    .bind(owner)
    .bind(r.device_id)
    .bind(r.observed_ms)
    .bind(r.last_completed_ms)
    .bind(r.completed)
    .bind(r.done)
    .bind(r.failed)
    .bind(r.queued)
    .bind(r.skipped)
    .bind(r.unread_shared)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) fn routes() -> [RouteSpec; 2] {
    let mut components = Components::new();
    components
        .schemas
        .insert("PhotosPhoneBackup".into(), PhotosPhoneBackup::schema());
    components
        .schemas
        .insert("PhotosPhoneBackups".into(), PhotosPhoneBackups::schema());
    components.schemas.insert(
        "PhotosReportPhoneBackup".into(),
        PhotosReportPhoneBackup::schema(),
    );
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".into(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name(
            "PhotosReportPhoneBackup",
        ))))
        .into(),
    );
    let write = OperationBuilder::new().tag("photos").operation_id(Some("reportPhoneBackup"))
        .description(Some("Records a newer observation from the caller's phone. Only the device can observe its ledger, so agents cannot submit reports."))
        .request_body(Some(body))
        .response("204", Response::new("Observation processed"))
        .response("400", problem_response("Invalid observation"))
        .response("403", problem_response("Requires a signed-in household member"))
        .build();
    let get_reports = OperationBuilder::new().tag("photos").operation_id(Some("listPhoneBackups"))
        .description(Some("Latest self-reported backup counts for the caller's 50 most recently reporting phones."))
        .response("200", json_response("Phone reports", "PhotosPhoneBackups"))
        .response("403", problem_response("Requires a household member"))
        .build();
    [
        RouteSpec::new(1, Method::GET, PATH, get(read), get_reports)
            .with_components(components.clone())
            .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read)),
        RouteSpec::new(1, Method::POST, PATH, post(record), write)
            .with_components(components)
            .with_meta(RouteMeta::rest(&Method::POST).with_scope(ScopeLevel::Write)),
    ]
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let mut output = serde_json::to_value(PhotosPhoneBackups::schema()).unwrap_or_default();
    output["properties"]["reports"]["items"] =
        serde_json::to_value(PhotosPhoneBackup::schema()).unwrap_or_default();
    ToolSpec::builder(
        "list_phone_backups",
        "Check phone backups",
        "Latest reports from up to 50 of your phones. Times are Unix milliseconds. \
         Missing reports or scans at least 24 hours old cannot confirm recent coverage. \
         For incomplete scans or missed resources, open Backup on the source phone to review and retry.",
    ).title_in("de", "Sicherungen vom Handy prüfen")
        .input_schema(json!({"type":"object","properties":{},"additionalProperties":false}))
        .output_schema(output)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", PATH)
        .build()
}

pub(crate) async fn call_tool(ctx: &ModuleCtx, tool: &dyn ToolCallCtx) -> Result<Value, Problem> {
    let result = list(ctx, tool.scope(), tool.principal()).await?;
    serde_json::to_value(result).map_err(|error| Problem::internal(&error))
}
