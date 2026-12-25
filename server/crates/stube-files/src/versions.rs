//! Owner-only recovery of the previous distinct save of a Home file.
use crate::tree::Chain;
use axum::{
    Extension, Json,
    extract::{Path, State},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use http::Method;
use serde::Serialize;
use serde_json::{Value, json};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{
    IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec,
};
use stube_sdk::openapi::openapi::{
    Components, Content, Ref, Response as ApiResponse, path::OperationBuilder,
};
use stube_sdk::openapi::openapi::{
    Required,
    path::{Parameter, ParameterIn},
    schema::{ObjectBuilder, Schema, Type},
};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    CoreProblem, GlobalId, Grant, HouseholdTx, IdempotencyCompletion, ModuleCtx, Principal,
    Problem, RouteMeta, RouteSpec, StoredResponse, TxScope,
};
use uuid::Uuid;

#[derive(Serialize, ToSchema)]
struct FileVersions {
    content_etag: String,
    previous: Option<PreviousSave>,
}

#[derive(Serialize, ToSchema)]
struct PreviousSave {
    version: i64,
    size: i64,
    replaced_at: String,
}

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

async fn authorize(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    p: &Principal,
    id: Uuid,
) -> Result<i64, Problem> {
    let account = crate::spaces::home_owner(p).ok_or_else(missing)?;
    let version: i64 = sqlx::query_scalar(
        "SELECT n.content_version FROM m_files.nodes n JOIN m_files.spaces s
           ON s.id = n.space_id AND s.household_id = n.household_id
         WHERE n.id = $1 AND n.kind = 'file' AND n.origin = 'managed'
           AND s.kind = 'home' AND s.account_id = $2 AND NOT n.purging
           AND n.guarded_version IS DISTINCT FROM 0
         FOR UPDATE OF n FOR SHARE OF s",
    )
    .bind(id)
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .ok_or_else(missing)?;
    let file = ObjectRef::new("files/file", id);
    let authz = ctx.authz()?;
    if !crate::history::member(ctx, tx, account).await?
        || !Chain::load(tx, id)
            .await?
            .is_some_and(|chain| chain.is_live())
        || !authz.check(tx, p, "own", &file).await?
        || !authz.check(tx, p, "view", &file).await?
        || !authz.check(tx, p, "edit", &file).await?
    {
        return Err(missing());
    }
    Ok(version)
}

async fn read(
    tx: &mut HouseholdTx,
    p: &Principal,
    id: Uuid,
    version: i64,
) -> Result<FileVersions, Problem> {
    let row: Option<(i64, i64, OffsetDateTime)> = sqlx::query_as(
        "SELECT content_version,size,replaced_at FROM m_files.previous_versions
         WHERE file_id = $1 AND account_id = $2",
    )
    .bind(id)
    .bind(crate::spaces::home_owner(p))
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let previous = if let Some((version, size, at)) = row {
        Some(PreviousSave {
            version,
            size,
            replaced_at: at
                .format(&time::format_description::well_known::Rfc3339)
                .map_err(|e| Problem::internal(&e))?,
        })
    } else {
        None
    };
    Ok(FileVersions {
        content_etag: format!("\"{version}\""),
        previous,
    })
}

async fn list(ctx: &ModuleCtx, p: &Principal, id: Uuid) -> Result<FileVersions, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(p)?).await?;
    let version = authorize(ctx, &mut tx, p, id).await?;
    let result = read(&mut tx, p, id, version).await?;
    tx.commit().await?;
    Ok(result)
}

async fn list_route(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<FileVersions>, Problem> {
    list(&ctx, &p, id).await.map(Json)
}

const LIST: &str = "/files/{id}/versions";

fn parameter(name: &str, location: ParameterIn, description: &str) -> Parameter {
    Parameter::builder()
        .name(name)
        .parameter_in(location)
        .description(Some(description))
        .required(Required::True)
        .schema(Some(Schema::Object(
            ObjectBuilder::new().schema_type(Type::String).build(),
        )))
        .build()
}

pub(crate) fn route() -> RouteSpec {
    let mut components = Components::new();
    components
        .schemas
        .insert("FileVersions".into(), FileVersions::schema());
    components
        .schemas
        .insert("PreviousSave".into(), PreviousSave::schema());
    let mut response = ApiResponse::new("Current content tag and the previous save, if available");
    response.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name("FileVersions"))).into(),
    );
    RouteSpec::new(
        1,
        Method::GET,
        LIST,
        get(list_route),
        OperationBuilder::new()
            .operation_id(Some("listFileVersions"))
            .tag("files")
            .parameter(parameter("id", ParameterIn::Path, "The file’s UUID"))
            .response("200", response)
            .response("404", ApiResponse::new("No editable Home file"))
            .build(),
    )
    .with_components(components)
}

fn output() -> Value {
    let mut schema = json!(FileVersions::schema());
    schema["properties"]["previous"] = json!({"anyOf":[PreviousSave::schema(),{"type":"null"}]});
    schema
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "versions",
        "Previous save",
        "Shows the previous distinct save and current content tag of a file in your Home.",
    )
    .input_schema(json!({
        "type": "object",
        "properties": {"id": {"type": "string", "description": "Global Files file ID"}},
        "required": ["id"],
        "additionalProperties": false
    }))
    .output_schema(output())
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::Trusted)
    .rest_counterpart("GET", LIST)
    .build()
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    let p = call.principal();
    let file = args["id"]
        .as_str()
        .and_then(|id| id.parse::<GlobalId>().ok())
        .filter(|id| id.module() == "files" && id.type_name() == "file")
        .ok_or_else(missing)?;
    match action {
        "versions" => Ok(json!(list(ctx, p, file.uuid()).await?)),
        "restore_version" => {
            let mut tx = ctx.begin(call.scope()).await?;
            let current = authorize(ctx, &mut tx, p, file.uuid()).await?;
            if let Some(ToolReplay::Stored(value)) = call.replay() {
                tx.commit().await?;
                return Ok(value.clone());
            }
            let selection = Selection {
                id: file.uuid(),
                version: args["version"].as_i64().unwrap_or_default(),
                tag: args["if_match"].as_str().unwrap_or_default(),
            };
            let result = json!(swap(ctx, &mut tx, p, selection, current).await?);
            if let Some(replay) = call.replay() {
                replay.complete(&mut tx, &result).await?;
            }
            tx.commit().await?;
            Ok(result)
        }
        _ => Err(missing()),
    }
}

struct Selection<'a> {
    id: Uuid,
    version: i64,
    tag: &'a str,
}

async fn swap(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    p: &Principal,
    selection: Selection<'_>,
    current: i64,
) -> Result<FileVersions, Problem> {
    let stale = || Problem::core(CoreProblem::PreconditionFailed);
    let id = selection.id;
    if selection.tag != format!("\"{current}\"") {
        return Err(stale());
    }
    crate::dav::locks::check_rest_lock(tx, p, id).await?;
    let account = crate::spaces::home_owner(p).ok_or_else(missing)?;
    let (bytes, size, media_type): (Vec<u8>, i64, Option<String>) = sqlx::query_as(
        "SELECT blob_hash,size,media_type FROM m_files.previous_versions
         WHERE file_id=$1 AND account_id=$2 AND content_version=$3 FOR UPDATE",
    )
    .bind(id)
    .bind(account)
    .bind(selection.version)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .ok_or_else(stale)?;
    let hash = crate::uploads::blake3_of(&bytes).ok_or_else(missing)?;
    let file = crate::uploads::writable_file(ctx, tx, p, id).await?;
    let previous = file.previous.as_ref().ok_or_else(missing)?;
    let source = crate::history::object(id)?;
    // The blob store requires a view grant on the source. It exists only
    // inside this transaction, after live authorization, never on a share.
    let parent: Uuid = sqlx::query_scalar("SELECT parent_id FROM m_files.nodes WHERE id=$1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    let key = TupleKey::new(
        ObjectRef::from(&source),
        "parent",
        SubjectRef::new("files/folder", parent),
    );
    let authz = ctx.authz()?;
    authz
        .write(tx, p, &[TupleWrite::permanent(key.clone())], &[])
        .await?;
    crate::uploads::attach(
        ctx,
        tx,
        p,
        id,
        &hash,
        Grant::Via(&source),
        &file.hint,
        None,
        Some((previous, media_type.as_deref())),
    )
    .await?;
    authz.write(tx, p, &[], &[key]).await?;
    sqlx::query("UPDATE m_files.nodes SET size=$2,media_type=$3 WHERE id=$1")
        .bind(id)
        .bind(size)
        .bind(media_type)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    crate::uploads::published(ctx, tx, p, id, crate::events::Verb::Updated).await?;
    read(tx, p, id, current + 1).await
}

async fn restore_route(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path((id, version)): Path<(Uuid, i64)>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    headers: http::HeaderMap,
) -> Result<Response, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&p)?).await?;
    let current = authorize(&ctx, &mut tx, &p, id).await?;
    if let Some(Extension(stored)) = replay {
        tx.commit().await?;
        let mut response = Response::builder().status(stored.status);
        for (name, value) in &stored.headers {
            response = response.header(name, value);
        }
        let mut response = response
            .body(axum::body::Body::from(stored.body.clone()))
            .map_err(|e| Problem::internal(&e))?;
        response.extensions_mut().insert(stored);
        return Ok(response);
    }
    let mut tags = headers.get_all(http::header::IF_MATCH).iter();
    let tag = tags
        .next()
        .filter(|_| tags.next().is_none())
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let result = swap(&ctx, &mut tx, &p, Selection { id, version, tag }, current).await?;
    let etag =
        http::HeaderValue::from_str(&result.content_etag).map_err(|e| Problem::internal(&e))?;
    if let Some(Extension(completion)) = completion {
        let response = StoredResponse {
            status: 200,
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("etag".into(), result.content_etag.clone()),
            ],
            body: serde_json::to_vec(&result)
                .map_err(|e| Problem::internal(&e))?
                .into(),
        };
        completion.complete(tx.conn(), &response).await?;
    }
    tx.commit().await?;
    Ok(([(http::header::ETAG, etag)], Json(result)).into_response())
}

const RESTORE: &str = "/files/{id}/versions/{version}/restore";

pub(crate) fn restore_tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "restore_version",
        "Restore previous save",
        "Replace the current contents with the selected save. Current recipients can read the restored contents. The displaced save becomes the previous one.",
    )
    .input_schema(json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "Global Files file ID"},
            "version": {"type": "integer"},
            "if_match": {"type": "string", "description": "Current quoted content_etag from files_versions"}
        },
        "required": ["id", "version", "if_match"],
        "additionalProperties": false
    }))
    .output_schema(output())
    .transactional_replay()
    .annotations(ToolAnnotations::new(false, true, true, false))
    .output_trust(OutputTrust::Trusted)
    .rest_counterpart("POST", RESTORE)
    .build()
}

pub(crate) fn restore_route_spec() -> RouteSpec {
    use stube_sdk::openapi::openapi::header::Header;
    let mut response = ApiResponse::new("Updated content tag and the displaced save");
    response.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name("FileVersions"))).into(),
    );
    response.headers.insert(
        "ETag".into(),
        Header::new(Schema::Object(
            ObjectBuilder::new().schema_type(Type::String).build(),
        ))
        .into(),
    );
    let operation = OperationBuilder::new()
        .operation_id(Some("restoreFileVersion"))
        .tag("files")
        .parameter(parameter("id", ParameterIn::Path, "The file’s UUID"))
        .parameter(parameter(
            "version",
            ParameterIn::Path,
            "The previous save number listed for this file UUID",
        ))
        .parameter(parameter(
            "If-Match",
            ParameterIn::Header,
            "The current quoted content_etag from listFileVersions",
        ))
        .response("200", response)
        .response("404", ApiResponse::new("No editable Home file"))
        .response(
            "412",
            ApiResponse::new("Select a previous save with the current content tag"),
        )
        .build();
    RouteSpec::new(1, Method::POST, RESTORE, post(restore_route), operation).with_meta(
        RouteMeta::rest(&Method::POST)
            .with_idempotency(stube_sdk::route::IdempotencyMode::ReplayAuthorized),
    )
}
