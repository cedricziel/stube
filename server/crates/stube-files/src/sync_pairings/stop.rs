use super::{Access, authorize, pairing_parameter, target};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, State},
    response::{IntoResponse, Response},
    routing::post,
};
use http::Method;
use serde::Serialize;
use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{
    IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec,
};
use stube_sdk::openapi::openapi::{
    Components, Content, Ref, Response as ApiResponse, path::OperationBuilder,
};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::route::IdempotencyMode;
use stube_sdk::{
    CoreProblem, HouseholdTx, IdempotencyCompletion, ModuleCtx, Principal, PrincipalKind, Problem,
    RouteMeta, RouteSpec, StoredResponse, TxScope,
};
use uuid::Uuid;

const STOP: &str = "/folders/{id}/sync-pairings/{pairing}/stop";

#[derive(Serialize, ToSchema)]
struct SyncPairingStop {
    /// `stop_requested` until the Mac acknowledges disconnect, then `stopped`.
    state: String,
}

async fn stop(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    p: &Principal,
    folder: Uuid,
    pairing: Uuid,
    replay: bool,
) -> Result<SyncPairingStop, Problem> {
    let owner = authorize(ctx, tx, p, folder, Access::Edit).await?;
    let household = tx.household().uuid();
    let mut state: String = sqlx::query_scalar(
        "SELECT state FROM m_files.sync_pairings
         WHERE household_id=$1 AND folder_id=$2 AND account_id=$3 AND pairing_id=$4 FOR UPDATE",
    )
    .bind(household)
    .bind(folder)
    .bind(owner)
    .bind(pairing)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if !replay && state == "reported" {
        state = sqlx::query_scalar(
            "UPDATE m_files.sync_pairings SET state='stop_requested'
             WHERE household_id=$1 AND folder_id=$2 AND account_id=$3 AND pairing_id=$4
             RETURNING state",
        )
        .bind(household)
        .bind(folder)
        .bind(owner)
        .bind(pairing)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    }
    Ok(SyncPairingStop { state })
}

async fn request(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path((folder, pairing)): Path<(Uuid, Uuid)>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    if p.kind() != PrincipalKind::User {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    if !body.is_empty() || (completion.is_none() && replay.is_none()) {
        return Err(Problem::core(CoreProblem::Validation));
    }
    let mut tx = ctx.begin(&TxScope::from_principal(&p)?).await?;
    let result = stop(&ctx, &mut tx, &p, folder, pairing, replay.is_some()).await?;
    if let Some(Extension(stored)) = replay {
        tx.commit().await?;
        return crate::nodes::original(stored);
    }
    let Extension(ticket) = completion.ok_or_else(|| Problem::core(CoreProblem::Validation))?;
    ticket
        .complete(
            tx.conn(),
            &StoredResponse {
                status: 200,
                headers: vec![("content-type".into(), "application/json".into())],
                body: serde_json::to_vec(&result)
                    .map_err(|e| Problem::internal(&e))?
                    .into(),
            },
        )
        .await?;
    tx.commit().await?;
    Ok(Json(result).into_response())
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: Value,
) -> Result<Value, Problem> {
    let folder = target(&args["id"], "folder")?;
    let pairing = target(&args["pairing"], "pairing")?;
    let replay = call
        .replay()
        .ok_or_else(|| Problem::core(CoreProblem::Validation))?;
    let mut tx = ctx.begin(call.scope()).await?;
    let result = stop(
        ctx,
        &mut tx,
        call.principal(),
        folder,
        pairing,
        matches!(replay, ToolReplay::Stored(_)),
    )
    .await?;
    let value = if let ToolReplay::Stored(value) = replay {
        value.clone()
    } else {
        let value = json!(result);
        replay.complete(&mut tx, &value).await?;
        value
    };
    tx.commit().await?;
    Ok(value)
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "stop_sync_pairing",
        "Stop folder sync on one Mac. The Mac keeps its copies",
        "Request disconnect on the next check. The Mac may continue syncing until it receives the request.",
    ).title_in("de", "Ordnerabgleich auf einem Mac beenden. Der Mac behält seine Kopien")
        .input_schema(json!({"type":"object","properties":{
            "id":{"type":"string","description":"Global Files folder ID"},
            "pairing":{"type":"string","description":"Global Files pairing ID"}
        },"required":["id","pairing"],"additionalProperties":false}))
        .output_schema(json!(SyncPairingStop::schema()))
        .annotations(ToolAnnotations::new(false, true, true, false))
        .always_confirm()
        .transactional_replay()
        .output_trust(OutputTrust::Trusted)
        .rest_counterpart("POST", STOP)
        .build()
}

pub(crate) fn route() -> RouteSpec {
    let mut components = Components::new();
    components
        .schemas
        .insert("SyncPairingStop".into(), SyncPairingStop::schema());
    let mut ok = ApiResponse::new("Disconnect requested or already acknowledged");
    ok.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name("SyncPairingStop"))).into(),
    );
    let op = OperationBuilder::new()
        .operation_id(Some("stopSyncPairing"))
        .tag("files")
        .description(Some(
            "Requires Idempotency-Key and an empty body. The Mac keeps its copies.",
        ))
        .parameter(pairing_parameter())
        .response("200", ok)
        .response(
            "400",
            crate::scan::problem_response("Missing key or unexpected body"),
        )
        .response(
            "404",
            crate::scan::problem_response("No editable Home folder or unknown pairing"),
        )
        .build();
    RouteSpec::new(1, Method::POST, STOP, post(request), op)
        .with_components(components)
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_body_limit(256)
                .with_idempotency(IdempotencyMode::ReplayAuthorized),
        )
}
