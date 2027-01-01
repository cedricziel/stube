//! How photos are being looked after: `GET /status` and `photos_status`. That is what photo
//! intelligence says of itself (photo-intelligence design D0 and D12), and how far the photos
//! in mounted folders are (files design D29).

use axum::Json;
use axum::extract::State;
use axum::http::Method;
use axum::routing::get;
use serde::Serialize;
use serde_json::{Value, json};
use stube_sdk::ModuleCtx;
use stube_sdk::authz::ObjectRef;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::Components;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::principal::Principal;
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::TxScope;
use utoipa::ToSchema;

use crate::http::{json_response, problem_response};
use crate::intelligence::Hook;

const PATH: &str = "/status";

/// How the household's photos are being looked after.
#[derive(Debug, Serialize, ToSchema)]
struct PhotosStatus {
    /// Null on a server that cannot read photos.
    intelligence: Option<PhotosIntelligence>,
    /// Photos and videos in mounted folders; null unless the caller manages the household and it has some.
    mounted: Option<MountedPhotos>,
}

/// How far Photos is with the photos and videos in mounted folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub(crate) struct MountedPhotos {
    /// All photos and videos in mounted folders.
    #[schema(minimum = 0)]
    pub(crate) total: i64,
    /// Those that are not read yet.
    #[schema(minimum = 0)]
    pub(crate) waiting: i64,
    /// Whether they wait because their previews would take the room that is kept for uploads.
    pub(crate) waits_for_room: bool,
}

/// What reads the photos, so that they are found by what they show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct PhotosIntelligence {
    /// Finding photos by what they show.
    pub semantic: PhotosSemantic,
    /// Finding the people in photos. A server from before leaves it out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub faces: Option<PhotosFaces>,
    /// Only for people who manage the household.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub worker: Option<PhotosWorker>,
}

/// Finding photos by what they show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct PhotosSemantic {
    /// Whether the household has it switched on.
    pub enabled: bool,
    /// Whether the photos that were there before are still being read for the first time, so
    /// that a search can miss some.
    pub reading: bool,
}

/// Finding the people in photos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct PhotosFaces {
    /// Whether the household has it switched on.
    pub enabled: bool,
    /// Only for people who manage the household.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub data: Option<PhotosFaceData>,
}

/// What is stored about faces, also while it is switched off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PhotosFaceData {
    /// Nothing.
    None,
    /// Faces or people.
    Stored,
    /// All of it is being deleted.
    Deleting,
}

/// The photo worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct PhotosWorker {
    /// How it is.
    pub state: PhotosWorkerState,
}

/// How the photo worker is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PhotosWorkerState {
    /// The server has none.
    NotConfigured,
    /// It can read photos.
    Ready,
    /// It cannot read photos now, for example while it starts.
    Degraded,
    /// It has not answered for ten minutes.
    Unreachable,
}

async fn status(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    hook: &Hook,
) -> Result<PhotosStatus, Problem> {
    let household = match (principal.account_id(), principal.membership_role()) {
        (Some(_), Some(_)) => principal.household_id(),
        _ => None,
    };
    let household = household.ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let mut tx = ctx.begin(scope).await?;
    let object = ObjectRef::new("core/household", household.uuid());
    let authz = ctx.authz()?;
    let manages = authz.check(&mut tx, principal, "manage", &object).await?;
    let (total, waiting) = if manages {
        crate::mounted::progress(&mut tx).await?
    } else {
        (0, 0)
    };
    // Asking the worker takes up to two seconds, so no transaction stays open for it.
    tx.commit().await?;
    let mounted = if total == 0 {
        None
    } else {
        let waits_for_room = waiting > 0 && crate::mounted::waits_for_room(household);
        Some(MountedPhotos {
            total,
            waiting,
            waits_for_room,
        })
    };
    let intelligence = match hook {
        Some(hook) => Some(hook.status(scope, manages).await?),
        None => None,
    };
    Ok(PhotosStatus {
        intelligence,
        mounted,
    })
}

pub(crate) fn route(hook: &Hook) -> RouteSpec {
    let mut components = Components::new();
    for (name, schema) in [
        ("PhotosStatus", PhotosStatus::schema()),
        ("MountedPhotos", MountedPhotos::schema()),
        ("PhotosIntelligence", PhotosIntelligence::schema()),
        ("PhotosSemantic", PhotosSemantic::schema()),
        ("PhotosFaces", PhotosFaces::schema()),
        ("PhotosFaceData", PhotosFaceData::schema()),
        ("PhotosWorker", PhotosWorker::schema()),
        ("PhotosWorkerState", PhotosWorkerState::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    let operation = OperationBuilder::new()
        .tag("photos")
        .operation_id(Some("getPhotosStatus"))
        .description(Some(
            "Whether photos are found by what they show, and whether some are still being read. \
             People who manage the household also learn how the photo worker is, and how many \
             photos and videos in mounted folders are read.",
        ))
        .response("200", json_response("The status", "PhotosStatus"))
        .response(
            "403",
            problem_response("Requires a member or a guest of the household"),
        )
        .build();
    let hook = hook.clone();
    let read = move |State(ctx): State<ModuleCtx>, principal: HouseholdPrincipal| {
        let hook = hook.clone();
        async move {
            let scope = TxScope::from_principal(&principal)?;
            status(&ctx, &scope, &principal, &hook).await.map(Json)
        }
    };
    RouteSpec::new(1, Method::GET, PATH, get(read), operation)
        .with_components(components)
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read))
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let states = ["not-configured", "ready", "degraded", "unreachable"];
    ToolSpec::builder(
        "status",
        "Check how photos are read",
        "Says whether photos are found by what they show (`semantic.enabled`), and whether the \
         library is still being read for the first time (`semantic.reading`), so that a search \
         can miss photos. `faces.enabled` says whether people are recognised in photos. For \
         people who manage the household `faces.data` says whether faces are stored, \
         `worker.state` how the photo worker is, and `mounted` how many photos and videos in \
         mounted folders there are (`total`), how many are not read yet (`waiting`), and whether \
         they wait until the server has more room \
         (`waits_for_room`).",
    )
    .title_in("de", "Prüfen, wie Fotos ausgewertet werden")
    .input_schema(json!({"type": "object", "properties": {}, "additionalProperties": false}))
    .output_schema(json!({
        "type": "object",
        "properties": {"intelligence": {
            "type": ["object", "null"],
            "properties": {
                "semantic": {
                    "type": "object",
                    "properties": {
                        "enabled": {"type": "boolean"},
                        "reading": {"type": "boolean"},
                    },
                    "required": ["enabled", "reading"],
                },
                "faces": {
                    "type": "object",
                    "properties": {
                        "enabled": {"type": "boolean"},
                        "data": {"type": "string", "enum": ["none", "stored", "deleting"]},
                    },
                    "required": ["enabled"],
                },
                "worker": {
                    "type": "object",
                    "properties": {"state": {"type": "string", "enum": states}},
                    "required": ["state"],
                },
            },
            "required": ["semantic"],
        }, "mounted": {
            "type": ["object", "null"],
            "properties": {
                "total": {"type": "integer", "minimum": 0},
                "waiting": {"type": "integer", "minimum": 0},
                "waits_for_room": {"type": "boolean"},
            },
            "required": ["total", "waiting", "waits_for_room"],
        }},
        "required": ["intelligence", "mounted"],
    }))
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::Trusted)
    .rest_counterpart("GET", PATH)
    .build()
}

pub(crate) async fn call_tool(
    ctx: &ModuleCtx,
    tool: &dyn ToolCallCtx,
    hook: &Hook,
) -> Result<Value, Problem> {
    let answer = status(ctx, tool.scope(), tool.principal(), hook).await?;
    serde_json::to_value(answer).map_err(|error| Problem::internal(&error))
}
