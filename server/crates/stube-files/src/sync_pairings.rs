//! `ParityExemption` for POST contact. Only a user client can report its own
//! pairing or acknowledge detach. Agents must never attest to either event.
pub(crate) mod stop;

use crate::sync_report::{Access, authorize};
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
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolSpec};
use stube_sdk::openapi::openapi::{
    Components, Content, Ref, Required, Response as ApiResponse,
    path::{OperationBuilder, Parameter, ParameterIn},
    request_body::RequestBody,
};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::route::{AuthMethods, IdempotencyMode};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    CoreProblem, GlobalId, IdempotencyCompletion, ModuleCtx, Principal, Problem, RouteMeta,
    RouteSpec, StoredResponse, TxScope,
};
use uuid::Uuid;

const CONTACT: &str = "/folders/{id}/sync-pairings/{pairing}/contact";

#[derive(Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum SyncPairingContact {
    Register {
        /// Immutable preset. One of home, work, travel, shared or other.
        #[schema(pattern = "^(home|work|travel|shared|other)$")]
        label: String,
    },
    Check {},
    Stopped {},
}

async fn contact(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path((folder, pairing)): Path<(Uuid, Uuid)>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&p)?).await?;
    let owner = authorize(&ctx, &mut tx, &p, folder, Access::Observe).await?;
    let invalid = || Problem::core(CoreProblem::Validation);
    GlobalId::from_parts("files", "pairing", pairing).map_err(|_| invalid())?;
    if let Some(Extension(stored)) = replay {
        tx.commit().await?;
        return crate::nodes::original(stored);
    }
    let observation: SyncPairingContact = serde_json::from_slice(&body).map_err(|_| invalid())?;
    let household = tx.household().uuid();
    match observation {
        SyncPairingContact::Register { label } => {
            if !matches!(
                label.as_str(),
                "home" | "work" | "travel" | "shared" | "other"
            ) {
                return Err(invalid());
            }
            sqlx::query(
                "INSERT INTO m_files.sync_pairings(household_id,folder_id,account_id,pairing_id,label)
                 VALUES($1,$2,$3,$4,$5) ON CONFLICT(household_id,folder_id,account_id,pairing_id)
                 DO UPDATE SET received_at=clock_timestamp()",
            )
            .bind(household)
            .bind(folder)
            .bind(owner)
            .bind(pairing)
            .bind(label)
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
        }
        SyncPairingContact::Check {} | SyncPairingContact::Stopped {} => {
            let result = sqlx::query(
                "UPDATE m_files.sync_pairings SET received_at=clock_timestamp(),
                 state=CASE WHEN $5 THEN 'stopped' ELSE state END
                 WHERE household_id=$1 AND folder_id=$2 AND account_id=$3 AND pairing_id=$4",
            )
            .bind(household)
            .bind(folder)
            .bind(owner)
            .bind(pairing)
            .bind(matches!(observation, SyncPairingContact::Stopped {}))
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            if result.rows_affected() == 0 {
                return Err(Problem::core(CoreProblem::NotFound));
            }
        }
    }
    crate::sync_report::finish_observation(tx, completion).await
}

pub(crate) fn contact_route() -> RouteSpec {
    let mut components = Components::new();
    components
        .schemas
        .insert("SyncPairingContact".into(), SyncPairingContact::schema());
    let op = OperationBuilder::new()
        .operation_id(Some("contactSyncPairing"))
        .tag("files")
        .parameter(pairing_parameter())
        .request_body(Some(
            RequestBody::builder()
                .required(Some(Required::True))
                .content(
                    "application/json",
                    Content::new(Some(Ref::from_schema_name("SyncPairingContact"))),
                )
                .build(),
        ))
        .response(
            "204",
            ApiResponse::new("Observation recorded. Check current state before transfer."),
        )
        .response(
            "400",
            crate::scan::problem_response("Invalid pairing or observation"),
        )
        .response(
            "404",
            crate::scan::problem_response("No editable Home folder or unknown pairing"),
        )
        .build();
    RouteSpec::new(1, Method::POST, CONTACT, post(contact), op)
        .with_components(components)
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_auth(AuthMethods::Bearer)
                .with_body_limit(256)
                .with_idempotency(IdempotencyMode::ReplayAuthorized),
        )
}

fn pairing_parameter() -> Parameter {
    Parameter::builder()
        .name("pairing")
        .parameter_in(ParameterIn::Path)
        .description(Some("The pairing's UUIDv7"))
        .required(Required::True)
        .schema(Some(String::schema()))
        .build()
}

const LIST: &str = "/folders/{id}/sync-pairings";
const ONE: &str = "/folders/{id}/sync-pairings/{pairing}";

#[derive(Serialize, ToSchema)]
struct SyncPairing {
    pairing_id: String,
    /// Member-selected Mac preset.
    label: String,
    /// Server receipt time in RFC 3339.
    received_at: String,
    /// At least two minutes since contact. Silence does not imply disconnect.
    stale: bool,
    /// `reported`, `stop_requested` or `stopped`.
    state: String,
}

#[derive(Serialize, ToSchema)]
struct SyncPairings {
    items: Vec<SyncPairing>,
}

async fn read(
    ctx: &ModuleCtx,
    p: &Principal,
    folder: Uuid,
    pairing: Option<Uuid>,
) -> Result<SyncPairings, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(p)?).await?;
    let access = if pairing.is_some() {
        Access::Edit
    } else {
        Access::View
    };
    let owner = authorize(ctx, &mut tx, p, folder, access).await?;
    let rows: Vec<(Uuid, String, OffsetDateTime, bool, String)> = sqlx::query_as(
        "SELECT pairing_id, label, received_at,
                received_at <= statement_timestamp() - interval '2 minutes', state
         FROM m_files.sync_pairings WHERE household_id=$1 AND folder_id=$2 AND account_id=$3
         AND ($4::uuid IS NULL OR pairing_id=$4) ORDER BY pairing_id",
    )
    .bind(tx.household().uuid())
    .bind(folder)
    .bind(owner)
    .bind(pairing)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    if pairing.is_some() && rows.is_empty() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let mut items = Vec::with_capacity(rows.len());
    for (id, label, at, stale, state) in rows {
        items.push(SyncPairing {
            pairing_id: id.to_string(),
            label,
            received_at: at
                .format(&time::format_description::well_known::Rfc3339)
                .map_err(|e| Problem::internal(&e))?,
            stale,
            state,
        });
    }
    Ok(SyncPairings { items })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(folder): Path<Uuid>,
) -> Result<Response, Problem> {
    let result = read(&ctx, &p, folder, None).await?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(result)).into_response())
}

async fn one(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path((folder, pairing)): Path<(Uuid, Uuid)>,
) -> Result<Response, Problem> {
    let mut result = read(&ctx, &p, folder, Some(pairing)).await?;
    let row = result
        .items
        .pop()
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(row)).into_response())
}

pub(crate) fn read_routes() -> [RouteSpec; 2] {
    let operation = |name, schema, description| {
        let mut ok = ApiResponse::new("Last reported Mac pairing information");
        ok.content.insert(
            "application/json".into(),
            Content::new(Some(Ref::from_schema_name(schema))).into(),
        );
        OperationBuilder::new()
            .operation_id(Some(name))
            .tag("files")
            .description(Some(description))
            .response("200", ok)
            .response(
                "400",
                crate::scan::problem_response("The folder or pairing ID is malformed"),
            )
            .response(
                "404",
                crate::scan::problem_response("Home folder or pairing unavailable"),
            )
    };
    let mut components = Components::new();
    components
        .schemas
        .insert("SyncPairing".into(), SyncPairing::schema());
    components
        .schemas
        .insert("SyncPairings".into(), SyncPairings::schema());
    [
        RouteSpec::new(
            1,
            Method::GET,
            LIST,
            get(list),
            operation(
                "listSyncPairings",
                "SyncPairings",
                "Lists the caller's own Mac pairings for a Home folder. Silence does not prove \
                 that a Mac is disconnected.",
            )
            .build(),
        )
        .with_components(components),
        RouteSpec::new(
            1,
            Method::GET,
            ONE,
            get(one),
            operation(
                "getSyncPairing",
                "SyncPairing",
                "Returns one pairing whatever its state. Only the state `reported` permits a \
                 transfer; any other or unknown state, and any error, must block it.",
            )
            .parameter(pairing_parameter())
            .build(),
        ),
    ]
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let mut output = json!(SyncPairings::schema());
    output["properties"]["items"]["items"] = json!(SyncPairing::schema());
    ToolSpec::builder(
        "sync_pairings",
        "Mac folder pairings",
        "List reports for your Home folder or check one pairing by global ID. Contact does not prove connectivity.",
    ).title_in("de", "Gekoppelte Mac-Ordner anzeigen")
        .input_schema(json!({"type":"object","properties":{
            "id":{"type":"string","description":"Global Files folder ID"},
            "pairing":{"type":"string","description":"Global Files pairing ID"}
        },"required":["id"],"additionalProperties":false}))
        .output_schema(output)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", LIST)
        .build()
}

fn target(value: &Value, kind: &str) -> Result<Uuid, Problem> {
    value
        .as_str()
        .and_then(|id| id.parse::<GlobalId>().ok())
        .filter(|id| id.module() == "files" && id.type_name() == kind)
        .map(|id| id.uuid())
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

pub(crate) async fn call(ctx: &ModuleCtx, p: &Principal, args: Value) -> Result<Value, Problem> {
    let folder = target(&args["id"], "folder")?;
    let pairing = args
        .get("pairing")
        .map(|id| target(id, "pairing"))
        .transpose()?;
    let mut result = read(ctx, p, folder, pairing).await?;
    for row in &mut result.items {
        row.pairing_id = format!("stube:files:pairing:{}", row.pairing_id);
    }
    Ok(json!(result))
}
