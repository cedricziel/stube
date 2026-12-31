//! Earlier saves of a file: every one of a Markdown note, one of any other file in
//! a Home. Who is shown which is one rule, `shown!`: a save displaced from a Home
//! is that owner's alone, and one made in a shared space is for whoever may edit
//! the file while it is there.
use crate::tree::Chain;
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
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
    CoreProblem, FieldError, GlobalId, Grant, HouseholdTx, IdempotencyCompletion, ModuleCtx,
    PageRequest, Principal, Problem, RouteMeta, RouteSpec, StoredResponse, TxScope,
    query_fingerprint,
};
use uuid::Uuid;

/// The saves of file `$1` shown to account `$2` while the file is in space `$3`.
/// A note's single save from before the update stays in `previous_versions`.
macro_rules! shown {
    () => {
        "(SELECT id, file_id, space_id, owner_account, content_version, saved_at, saved_by, \
            replaced_at, size, media_type, blob_hash, written_by FROM m_files.note_versions \
          UNION ALL \
          SELECT file_id, file_id, NULL::uuid, account_id, content_version, NULL::timestamptz, \
            NULL::uuid, replaced_at, size, media_type, blob_hash, written_by FROM m_files.previous_versions) v \
         WHERE v.file_id = $1 AND (v.owner_account = $2 \
           OR (v.owner_account IS NULL AND v.space_id = $3))"
    };
}

/// The last text of a note before its version `version`, when the caller is shown that save. The
/// caller has checked the access to the note itself.
pub(crate) async fn text_before(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    version: i64,
) -> Result<Option<String>, Problem> {
    let Some(account) = crate::spaces::home_owner(principal) else {
        return Ok(None);
    };
    let mut tx = ctx.begin(scope).await?;
    let found: Option<(Uuid, Vec<u8>)> = sqlx::query_as(concat!(
        "SELECT v.id, v.blob_hash FROM ",
        shown!(),
        " AND v.content_version < $4 ORDER BY v.content_version DESC LIMIT 1"
    ))
    .bind(id)
    .bind(account)
    .bind(space_of(&mut tx, id).await?)
    .bind(version)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    let Some((save, hash)) = found else {
        return Ok(None);
    };
    let hash = crate::uploads::blake3_of(&hash).ok_or_else(missing)?;
    crate::note_index::text(ctx, scope, &crate::history::object(save)?, &hash).await
}

async fn space_of(tx: &mut HouseholdTx, id: Uuid) -> Result<Option<Uuid>, Problem> {
    sqlx::query_scalar(
        "SELECT space_id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))
}

#[derive(Serialize, ToSchema)]
struct FileVersions {
    content_etag: String,
    /// The present contents, which are no earlier save yet.
    current: CurrentSave,
    /// The newest save shown, for clients that read only one.
    previous: Option<PreviousSave>,
    items: Vec<SavedVersion>,
    next_cursor: Option<String>,
    /// Every save of this file is kept, not just the newest.
    keeps_all: bool,
}

#[derive(Serialize, ToSchema)]
struct SavedVersion {
    version: i64,
    size: i64,
    replaced_at: String,
    /// When these bytes were saved; unknown for a save from before the update.
    saved_at: Option<String>,
    /// The account that saved them, when known.
    saved_by: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct CurrentSave {
    size: i64,
    saved_at: String,
    /// The account that saved them, when known.
    saved_by: Option<String>,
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

/// When, how large and by whom the present contents were saved, as `history::keep` records it.
type Present = (i64, OffsetDateTime, Option<Uuid>);

async fn present(tx: &mut HouseholdTx, id: Uuid) -> Result<CurrentSave, Problem> {
    let (size, saved_at, saved_by): Present = sqlx::query_as(
        "SELECT coalesce(size, 0), coalesce(content_modified_at, modified_at), content_modified_by \
         FROM m_files.nodes WHERE id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(CurrentSave {
        size,
        saved_at: rfc3339(saved_at)?,
        saved_by: saved_by.map(|account| account.to_string()),
    })
}

fn rfc3339(at: OffsetDateTime) -> Result<String, Problem> {
    at.format(&time::format_description::well_known::Rfc3339)
        .map_err(|e| Problem::internal(&e))
}

/// What a caller may see of a file's history.
struct Access {
    content_version: i64,
    account: Uuid,
    space: Uuid,
    /// The file is a note, or shows versions saved where it is now.
    keeps_all: bool,
}

async fn authorize(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    p: &Principal,
    id: Uuid,
) -> Result<Access, Problem> {
    let account = crate::spaces::home_owner(p).ok_or_else(missing)?;
    let (content_version, space, home, markdown): (i64, Uuid, Option<Uuid>, bool) =
        sqlx::query_as(concat!(
            "SELECT n.content_version, n.space_id, s.account_id, ",
            crate::history::markdown!(),
            " FROM m_files.nodes n JOIN m_files.spaces s
           ON s.id = n.space_id AND s.household_id = n.household_id
         WHERE n.id = $1 AND n.kind = 'file' AND n.origin = 'managed' AND NOT n.purging
           AND n.guarded_version IS DISTINCT FROM 0
         FOR UPDATE OF n FOR SHARE OF s",
        ))
        .bind(id)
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
        || !authz.check(tx, p, "view", &file).await?
        || !authz.check(tx, p, "edit", &file).await?
    {
        return Err(missing());
    }
    // Whether the caller is shown anything, and anything saved where the file is.
    let (any, here): (bool, bool) = sqlx::query_as(concat!(
        "SELECT count(*) > 0, coalesce(bool_or(v.space_id = $3), false) FROM ",
        shown!()
    ))
    .bind(id)
    .bind(account)
    .bind(space)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let keeps_all = markdown || here;
    let owns = home == Some(account) && authz.check(tx, p, "own", &file).await?;
    // Somebody else's Home note shows nothing but the saves made in your own.
    let allowed = owns || any || (keeps_all && home.is_none_or(|home| home == account));
    if !allowed {
        return Err(missing());
    }
    Ok(Access {
        content_version,
        account,
        space,
        keeps_all,
    })
}

/// Up to `limit` shown saves older than `before`, newest first.
async fn saves(
    tx: &mut HouseholdTx,
    access: &Access,
    id: Uuid,
    before: Option<i64>,
    limit: i64,
) -> Result<Vec<SavedVersion>, Problem> {
    type Row = (
        i64,
        i64,
        OffsetDateTime,
        Option<OffsetDateTime>,
        Option<Uuid>,
    );
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT v.content_version, v.size, v.replaced_at, v.saved_at, v.saved_by FROM ",
        shown!(),
        " AND ($4::bigint IS NULL OR v.content_version < $4) \
         ORDER BY v.content_version DESC LIMIT $5"
    ))
    .bind(id)
    .bind(access.account)
    .bind(access.space)
    .bind(before)
    .bind(limit)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    rows.into_iter()
        .map(|(version, size, replaced_at, saved_at, saved_by)| {
            Ok(SavedVersion {
                version,
                size,
                replaced_at: rfc3339(replaced_at)?,
                saved_at: saved_at.map(rfc3339).transpose()?,
                saved_by: saved_by.map(|account| account.to_string()),
            })
        })
        .collect()
}

async fn read(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    p: &Principal,
    access: &Access,
    id: Uuid,
    page: &PageRequest,
) -> Result<FileVersions, Problem> {
    let op = format!("files/{id}/versions");
    let fingerprint = query_fingerprint(&id)?;
    let before = page
        .cursor
        .as_deref()
        .map(|cursor| {
            ctx.cursors()
                .open(p, &op, fingerprint, cursor)?
                .as_i64()
                .ok_or_else(|| {
                    Problem::validation([FieldError::new("/cursor", "not a versions cursor")])
                })
        })
        .transpose()?;
    let limit = i64::from(page.limit());
    let mut items = saves(tx, access, id, before, limit + 1).await?;
    let next_cursor = if i64::try_from(items.len()).unwrap_or(i64::MAX) > limit {
        items.pop();
        items
            .last()
            .map(|last| {
                ctx.cursors()
                    .seal(p, &op, fingerprint, &json!(last.version))
            })
            .transpose()?
    } else {
        None
    };
    // `previous` is the newest save on every page, for clients that read only it.
    let previous = match before {
        None => items.first().map(PreviousSave::from),
        Some(_) => saves(tx, access, id, None, 1)
            .await?
            .first()
            .map(PreviousSave::from),
    };
    Ok(FileVersions {
        content_etag: format!("\"{}\"", access.content_version),
        current: present(tx, id).await?,
        previous,
        items,
        next_cursor,
        keeps_all: access.keeps_all,
    })
}

impl From<&SavedVersion> for PreviousSave {
    fn from(save: &SavedVersion) -> Self {
        Self {
            version: save.version,
            size: save.size,
            replaced_at: save.replaced_at.clone(),
        }
    }
}

async fn list(
    ctx: &ModuleCtx,
    p: &Principal,
    id: Uuid,
    page: &PageRequest,
) -> Result<FileVersions, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(p)?).await?;
    let access = authorize(ctx, &mut tx, p, id).await?;
    let result = read(ctx, &mut tx, p, &access, id, page).await?;
    tx.commit().await?;
    Ok(result)
}

async fn list_route(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    Query(page): Query<PageRequest>,
) -> Result<Json<FileVersions>, Problem> {
    list(&ctx, &p, id, &page).await.map(Json)
}

const LIST: &str = "/files/{id}/versions";
const TEXT: &str = "/files/{id}/versions/{version}/text";

#[derive(Serialize, ToSchema)]
struct VersionText {
    version: i64,
    /// Null when the save is no UTF-8 text, is longer than 1 MiB or cannot be read now.
    text: Option<String>,
}

/// What the save `version` says, for whoever the list shows it to.
async fn told(
    ctx: &ModuleCtx,
    p: &Principal,
    id: Uuid,
    version: i64,
) -> Result<VersionText, Problem> {
    let scope = TxScope::from_principal(p)?;
    let mut tx = ctx.begin(&scope).await?;
    let access = authorize(ctx, &mut tx, p, id).await?;
    let (save, hash): (Uuid, Vec<u8>) = sqlx::query_as(concat!(
        "SELECT v.id, v.blob_hash FROM ",
        shown!(),
        " AND v.content_version = $4"
    ))
    .bind(id)
    .bind(access.account)
    .bind(access.space)
    .bind(version)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .ok_or_else(missing)?;
    tx.commit().await?;
    let hash = crate::uploads::blake3_of(&hash).ok_or_else(missing)?;
    let save = crate::history::object(save)?;
    let text = crate::note_index::text(ctx, &scope, &save, &hash).await?;
    Ok(VersionText { version, text })
}

async fn text_route(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path((id, version)): Path<(Uuid, i64)>,
) -> Result<Json<VersionText>, Problem> {
    told(&ctx, &p, id, version).await.map(Json)
}

pub(crate) fn text_route_spec() -> RouteSpec {
    let mut components = Components::new();
    components
        .schemas
        .insert("VersionText".into(), VersionText::schema());
    let mut response = ApiResponse::new("The text of that save");
    response.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name("VersionText"))).into(),
    );
    let operation = OperationBuilder::new()
        .operation_id(Some("readFileVersionText"))
        .tag("files")
        .parameter(parameter("id", ParameterIn::Path, "The file’s UUID"))
        .parameter(parameter(
            "version",
            ParameterIn::Path,
            "A save number listed for this file UUID",
        ))
        .response("200", response)
        .response("404", ApiResponse::new("No such save that you may see"))
        .build();
    RouteSpec::new(1, Method::GET, TEXT, get(text_route), operation).with_components(components)
}

pub(crate) fn text_tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "version_text",
        "Read an earlier save",
        "Returns the text of one save that files_versions lists, without restoring it. The text is null when the save is no text or longer than 1 MiB.",
    ).title_in("de", "Frühere Version lesen")
    .input_schema(json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "Global Files file ID"},
            "version": {"type": "integer"}
        },
        "required": ["id", "version"],
        "additionalProperties": false
    }))
    .output_schema(json!(VersionText::schema()))
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", TEXT)
    .build()
}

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

pub(crate) fn query(name: &str, schema: Type, description: &str) -> Parameter {
    Parameter::builder()
        .name(name)
        .parameter_in(ParameterIn::Query)
        .description(Some(description))
        .schema(Some(Schema::Object(
            ObjectBuilder::new().schema_type(schema).build(),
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
        .insert("CurrentSave".into(), CurrentSave::schema());
    components
        .schemas
        .insert("PreviousSave".into(), PreviousSave::schema());
    components
        .schemas
        .insert("SavedVersion".into(), SavedVersion::schema());
    let mut response = ApiResponse::new("Current content tag and earlier saves, newest first");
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
            .parameter(query("cursor", Type::String, "The last page's next_cursor"))
            .parameter(query(
                "limit",
                Type::Integer,
                "Saves per page, 50 unless given, at most 200",
            ))
            .response("200", response)
            .response("404", ApiResponse::new("No history you may see"))
            .build(),
    )
    .with_components(components)
}

fn output() -> Value {
    let mut schema = json!(FileVersions::schema());
    schema["properties"]["previous"] = json!({"anyOf":[PreviousSave::schema(),{"type":"null"}]});
    // A tool's schema stands alone, so it cannot point at the document's components.
    schema["properties"]["current"] = json!(CurrentSave::schema());
    schema["properties"]["items"] = json!({"type":"array","items":SavedVersion::schema()});
    schema
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "versions",
        "Earlier saves",
        "Lists earlier saves of a file, newest first, with the current content tag and who saved the present contents. Every save of a Markdown note is kept; other files in your Home keep one. Pass next_cursor as cursor to continue.",
    ).title_in("de", "Frühere Versionen anzeigen")
    .input_schema(json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "Global Files file ID"},
            "cursor": {"type": "string"},
            "limit": {"type": "integer"}
        },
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
        "versions" => {
            let page = serde_json::from_value(args.clone())
                .map_err(|e| Problem::validation([FieldError::new("/limit", e.to_string())]))?;
            Ok(json!(list(ctx, p, file.uuid(), &page).await?))
        }
        "version_text" => {
            let version = args["version"].as_i64().unwrap_or_default();
            Ok(json!(told(ctx, p, file.uuid(), version).await?))
        }
        "restore_version" => {
            let mut tx = ctx.begin(call.scope()).await?;
            let access = authorize(ctx, &mut tx, p, file.uuid()).await?;
            if let Some(ToolReplay::Stored(value)) = call.replay() {
                tx.commit().await?;
                return Ok(value.clone());
            }
            let selection = Selection {
                id: file.uuid(),
                version: args["version"].as_i64().unwrap_or_default(),
                tag: args["if_match"].as_str().unwrap_or_default(),
            };
            let result = json!(swap(ctx, &mut tx, p, selection, access).await?);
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
    access: Access,
) -> Result<FileVersions, Problem> {
    let stale = || Problem::core(CoreProblem::PreconditionFailed);
    let id = selection.id;
    if selection.tag != format!("\"{}\"", access.content_version) {
        return Err(stale());
    }
    crate::dav::locks::check_rest_lock(tx, p, id).await?;
    let (source, bytes, size, media_type, writer): (
        Uuid,
        Vec<u8>,
        i64,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(concat!(
        "SELECT v.id, v.blob_hash, v.size, v.media_type, v.written_by FROM ",
        shown!(),
        " AND v.content_version = $4"
    ))
    .bind(id)
    .bind(access.account)
    .bind(access.space)
    .bind(selection.version)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .ok_or_else(stale)?;
    let hash = crate::uploads::blake3_of(&bytes).ok_or_else(missing)?;
    let file = crate::uploads::writable_file(ctx, tx, p, id).await?;
    let previous = file.previous.as_ref().ok_or_else(missing)?;
    let source = crate::history::object(source)?;
    // The blob store requires a view grant on the source. It exists only
    // inside this transaction, after live authorization, never on a share.
    let parent: Uuid = sqlx::query_scalar("SELECT parent_id FROM m_files.nodes WHERE id=$1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    let authz = ctx.authz()?;
    // Someone who may edit only this file has no right on its folder.
    let folder = ObjectRef::new("files/folder", parent);
    let beside = if authz.check(tx, p, "edit", &folder).await? {
        SubjectRef::new("files/folder", parent)
    } else {
        SubjectRef::new("files/file", id)
    };
    let key = TupleKey::new(ObjectRef::from(&source), "parent", beside);
    authz
        .write(tx, p, &[TupleWrite::permanent(key.clone())], &[])
        .await?;
    let grant = Grant::Via(&source);
    crate::uploads::refer(ctx, tx, p, id, &hash, grant, &file.hint, Some(previous)).await?;
    authz.write(tx, p, &[], &[key]).await?;
    let content = crate::uploads::Settled {
        hash: &hash,
        size,
        media_type: media_type.as_deref(),
        written_by: writer,
    };
    crate::uploads::put_settled(tx, p, id, content).await?;
    crate::uploads::published(ctx, tx, p, id, crate::events::Verb::Updated).await?;
    let access = Access {
        content_version: access.content_version + 1,
        ..access
    };
    read(ctx, tx, p, &access, id, &PageRequest::default()).await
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
    let access = authorize(&ctx, &mut tx, &p, id).await?;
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
    let result = swap(&ctx, &mut tx, &p, Selection { id, version, tag }, access).await?;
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
        "Restore an earlier save",
        "Replace the current contents with the selected save. Current recipients can read the restored contents. The displaced contents become the newest earlier save.",
    ).title_in("de", "Frühere Version wiederherstellen")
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
            "A save number listed for this file UUID",
        ))
        .parameter(parameter(
            "If-Match",
            ParameterIn::Header,
            "The current quoted content_etag from listFileVersions",
        ))
        .response("200", response)
        .response("404", ApiResponse::new("No history you may see"))
        .response(
            "412",
            ApiResponse::new("Select a listed save with the current content tag"),
        )
        .build();
    RouteSpec::new(1, Method::POST, RESTORE, post(restore_route), operation).with_meta(
        RouteMeta::rest(&Method::POST)
            .with_idempotency(stube_sdk::route::IdempotencyMode::ReplayAuthorized),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_earlier_text_is_marked_as_written_by_people() {
        let trust = text_tool().unwrap().output_trust;
        assert_eq!(trust, OutputTrust::UserControlled);
    }
}
