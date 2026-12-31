//! A client observation is never evidence of a complete backup.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, State},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use http::{Method, header::CACHE_CONTROL};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolSpec};
use stube_sdk::openapi::openapi::{
    Components, Content, Ref, Required, Response as ApiResponse, path::OperationBuilder,
    request_body::RequestBody,
};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    CoreProblem, GlobalId, HouseholdTx, IdempotencyCompletion, ModuleCtx, Principal, PrincipalKind,
    Problem, RouteMeta, RouteSpec, StoredResponse, TxScope,
};
use uuid::Uuid;

const PATH: &str = "/folders/{id}/sync-report";

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct FolderObservation {
    /// checked, pending, conflict or disconnected
    state: String,
}

#[derive(Serialize, ToSchema)]
struct FolderSyncReport {
    /// The last reported state or unknown when there is no report.
    state: String,
    received_at: Option<String>,
    stale: bool,
}

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

pub(crate) enum Access {
    View,
    Edit,
    Observe,
}

pub(crate) async fn authorize(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    p: &Principal,
    id: Uuid,
    access: Access,
) -> Result<Uuid, Problem> {
    let owner = crate::spaces::home_owner(p).ok_or_else(missing)?;
    if matches!(access, Access::Observe) && p.kind() != PrincipalKind::User {
        return Err(missing());
    }
    sqlx::query(
        "SELECT n.id FROM m_files.nodes n JOIN m_files.spaces s
        ON n.household_id=s.household_id AND n.space_id=s.id
        WHERE n.id=$1 AND n.kind='folder' AND n.origin='managed' AND NOT n.purging
        AND s.kind='home' AND s.account_id=$2 FOR SHARE OF n,s",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .ok_or_else(missing)?;
    let folder = ObjectRef::new("files/folder", id);
    let authz = ctx.authz()?;
    if !crate::history::member(ctx, tx, owner).await?
        || !crate::tree::Chain::load(tx, id)
            .await?
            .is_some_and(|chain| chain.is_live())
        || !authz.check(tx, p, "own", &folder).await?
        || !authz.check(tx, p, "view", &folder).await?
        || (!matches!(access, Access::View) && !authz.check(tx, p, "edit", &folder).await?)
    {
        return Err(missing());
    }
    Ok(owner)
}

async fn read(ctx: &ModuleCtx, p: &Principal, id: Uuid) -> Result<FolderSyncReport, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(p)?).await?;
    let owner = authorize(ctx, &mut tx, p, id, Access::View).await?;
    let row: Option<(String, OffsetDateTime, bool)> = sqlx::query_as(
        "SELECT state,received_at,received_at <= clock_timestamp()-interval '2 minutes'
         FROM m_files.sync_reports WHERE folder_id=$1 AND account_id=$2",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    if let Some((state, at, stale)) = row {
        Ok(FolderSyncReport {
            state,
            received_at: Some(
                at.format(&time::format_description::well_known::Rfc3339)
                    .map_err(|e| Problem::internal(&e))?,
            ),
            stale,
        })
    } else {
        Ok(FolderSyncReport {
            state: "unknown".into(),
            received_at: None,
            stale: true,
        })
    }
}

async fn get_report(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Response, Problem> {
    Ok((
        [(CACHE_CONTROL, "no-store")],
        Json(read(&ctx, &p, id).await?),
    )
        .into_response())
}

async fn submit(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&p)?).await?;
    let owner = authorize(&ctx, &mut tx, &p, id, Access::Observe).await?;
    if let Some(Extension(stored)) = replay {
        tx.commit().await?;
        return crate::nodes::original(stored);
    }
    let observation: FolderObservation =
        serde_json::from_slice(&body).map_err(|_| Problem::core(CoreProblem::Validation))?;
    if !matches!(
        observation.state.as_str(),
        "checked" | "conflict" | "pending" | "disconnected"
    ) {
        return Err(Problem::core(CoreProblem::Validation));
    }
    sqlx::query(
        "INSERT INTO m_files.sync_reports(household_id,folder_id,account_id,state)
        VALUES($1,$2,$3,$4) ON CONFLICT(household_id,folder_id,account_id)
        DO UPDATE SET state=excluded.state,received_at=clock_timestamp()",
    )
    .bind(tx.household().uuid())
    .bind(id)
    .bind(owner)
    .bind(observation.state)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    finish_observation(tx, completion).await
}

pub(crate) async fn finish_observation(
    mut tx: HouseholdTx,
    completion: Option<Extension<IdempotencyCompletion>>,
) -> Result<Response, Problem> {
    if let Some(Extension(completion)) = completion {
        completion
            .complete(
                tx.conn(),
                &StoredResponse {
                    status: 204,
                    headers: vec![],
                    body: Bytes::new(),
                },
            )
            .await?;
    }
    tx.commit().await?;
    Ok(http::StatusCode::NO_CONTENT.into_response())
}

pub(crate) fn routes() -> [RouteSpec; 2] {
    let mut schemas = Components::new();
    schemas
        .schemas
        .insert("FolderSyncReport".into(), FolderSyncReport::schema());
    let mut ok = ApiResponse::new("Latest client observation for this Home folder");
    ok.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name("FolderSyncReport"))).into(),
    );
    let get_op = OperationBuilder::new()
        .operation_id(Some("getFolderSyncReport"))
        .tag("files")
        .response("200", ok)
        .response("404", ApiResponse::new("No owned Home folder"))
        .build();
    let mut request = Components::new();
    request
        .schemas
        .insert("FolderObservation".into(), FolderObservation::schema());
    let post_op = OperationBuilder::new()
        .operation_id(Some("reportFolderSync"))
        .tag("files")
        .request_body(Some(
            RequestBody::builder()
                .required(Some(Required::True))
                .content(
                    "application/json",
                    Content::new(Some(Ref::from_schema_name("FolderObservation"))),
                )
                .build(),
        ))
        .response("204", ApiResponse::new("Observation recorded"))
        .response("404", ApiResponse::new("No editable Home folder"))
        .build();
    [
        RouteSpec::new(1, Method::GET, PATH, get(get_report), get_op).with_components(schemas),
        RouteSpec::new(1, Method::POST, PATH, post(submit), post_op)
            .with_components(request)
            .with_meta(
                RouteMeta::rest(&Method::POST)
                    .with_auth(stube_sdk::route::AuthMethods::Bearer)
                    .with_body_limit(256)
                    .with_idempotency(stube_sdk::route::IdempotencyMode::ReplayAuthorized),
            ),
    ]
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "sync_report",
        "Desktop sync report",
        "Last client observation for your Home folder. A completed check does not verify current sync or backup.",
    ).title_in("de", "Bericht zum Abgleich am Computer anzeigen")
        .input_schema(json!({
            "type": "object",
            "properties": {"id": {"type": "string", "description": "Global Files folder ID"}},
            "required": ["id"],
            "additionalProperties": false
        }))
        .output_schema(json!(FolderSyncReport::schema()))
        .annotations(ToolAnnotations::new(true,false,true,false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET",PATH).build()
}

pub(crate) async fn call(ctx: &ModuleCtx, p: &Principal, args: Value) -> Result<Value, Problem> {
    let id = args["id"]
        .as_str()
        .and_then(|id| id.parse::<GlobalId>().ok())
        .filter(|id| id.module() == "files" && id.type_name() == "folder")
        .ok_or_else(missing)?;
    Ok(json!(read(ctx, p, id.uuid()).await?))
}
