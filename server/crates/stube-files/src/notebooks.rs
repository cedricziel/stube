//! Notebooks (notes-app D2 and D3): folders marked to open in Notes, and the flat list of
//! what is in one.

use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json};
use http::header::ETAG;
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::authz::{MAX_BATCH, ObjectRef, SubjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{
    IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec,
};
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{
    Components, Content, Ref, RefOr, Required, Response as ApiResponse, Schema,
};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::route::IdempotencyMode;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    CoreProblem, ETag, FieldError, HouseholdTx, IfNoneMatch, ModuleCtx, PageRequest, Principal,
    Problem, RouteMeta, RouteSpec, StoredResponse, TxScope, query_fingerprint,
};
use uuid::Uuid;

use crate::folders::{self, NewFolder};
use crate::names::{Name, name_key};
use crate::scan::problem_response;
use crate::tree::{AuthzView, Chain, Kind, MAX_DEPTH, global_id};

const ALL: &str = "/notebooks";
const ONE: &str = "/notebooks/{id}";
const NOTES: &str = "/notebooks/{id}/notes";

/// The most notes and folders in one page.
const PAGE: u32 = 2_000;

/// A folder that opens as a notebook.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Notebook {
    /// The folder's global ID.
    pub id: String,
    /// The folder's name.
    pub name: String,
    /// It is in the caller's own Home.
    pub own: bool,
    /// Somebody else may open it.
    pub shared: bool,
    /// The caller may change it.
    pub can_edit: bool,
}

/// The notebooks a person may open.
#[derive(Debug, Serialize, ToSchema)]
pub struct Notebooks {
    /// The caller's own first, then by name.
    pub items: Vec<Notebook>,
}

/// The body of `POST /notebooks`: a new one by `name`, or an existing `folder`.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewNotebook {
    /// The name of a new folder in the caller's Home.
    pub name: Option<String>,
    /// The global ID of an existing folder.
    pub folder: Option<String>,
    /// With `name`: answer a notebook already in the caller's Home, or use the folder of
    /// that name, before making one.
    #[serde(default)]
    pub ensure: bool,
}

/// A note, or a folder inside a notebook.
#[derive(Debug, Serialize, ToSchema)]
pub struct NotebookEntry {
    /// The global ID.
    pub id: String,
    /// The global ID of the folder it is in.
    pub parent: String,
    /// `folder` or `file`.
    pub kind: String,
    /// The name.
    pub name: String,
    /// When it last changed, in RFC 3339.
    pub modified_at: String,
}

/// One page of a notebook, in no order a person would expect.
#[derive(Debug, Serialize, ToSchema)]
pub struct NotebookNotes {
    /// Notes and folders. A folder may come after what is in it.
    pub items: Vec<NotebookEntry>,
    /// The cursor of the next page.
    pub next_cursor: Option<String>,
}

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn folder(id: Uuid) -> ObjectRef {
    ObjectRef::new(Kind::Folder.type_name(), id)
}

/// The account that has notebooks; a view link has none.
pub(crate) fn member(principal: &Principal) -> Result<Uuid, Problem> {
    crate::spaces::home_owner(principal).ok_or_else(|| Problem::core(CoreProblem::Forbidden))
}

/// The notebooks `principal` may open, the oldest first. Of `only`, when given.
async fn load(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    only: Option<Uuid>,
) -> Result<Vec<Notebook>, Problem> {
    let account = member(principal)?;
    let rows: Vec<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT n.id, n.name, coalesce(s.kind = 'home' AND s.account_id = $1, false) \
         FROM m_files.notebooks b \
         JOIN m_files.nodes n ON n.household_id = b.household_id AND n.id = b.folder_id \
         JOIN m_files.spaces s ON s.household_id = n.household_id AND s.id = n.space_id \
         WHERE b.household_id = core.current_household() AND ($2::uuid IS NULL OR n.id = $2) \
         ORDER BY b.created_at, n.id",
    )
    .bind(account)
    .bind(only)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let authz = ctx.authz()?;
    let mut found = Vec::new();
    for rows in rows.chunks(MAX_BATCH) {
        let ids: Vec<Uuid> = rows.iter().map(|row| row.0).collect();
        let chains = Chain::load_many(tx, &ids).await?;
        let objects: Vec<ObjectRef> = ids.iter().copied().map(folder).collect();
        let view = authz.check_batch(tx, principal, "view", &objects).await?;
        let edit = authz.check_batch(tx, principal, "edit", &objects).await?;
        for (((id, name, own), object), (view, can_edit)) in
            rows.iter().zip(&objects).zip(view.into_iter().zip(edit))
        {
            if !view || !chains.get(id).is_some_and(Chain::is_live) {
                continue;
            }
            let shared = !own
                || authz.list_subjects(tx, object, "view").await?
                    != [SubjectRef::new("core/account", account)];
            found.push(Notebook {
                id: global_id(Kind::Folder, *id),
                name: name.clone(),
                own: *own,
                shared,
                can_edit,
            });
        }
    }
    Ok(found)
}

/// The caller's notebooks. It never makes one.
async fn list(ctx: &ModuleCtx, principal: &Principal) -> Result<Notebooks, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(principal)?).await?;
    let mut items = load(ctx, &mut tx, principal, None).await?;
    tx.commit().await?;
    items.sort_by_cached_key(|book| (!book.own, name_key(&book.name)));
    Ok(Notebooks { items })
}

/// Makes a folder a notebook. `true` when it was not one before.
async fn create_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    request: NewNotebook,
) -> Result<(bool, Notebook), Problem> {
    let account = member(principal)?;
    let id = match (request.name, request.folder) {
        (None, Some(id)) if !request.ensure => crate::nodes::node_id(&id)?,
        (Some(name), None) => {
            let home = crate::spaces::home_root(ctx, tx, principal)
                .await?
                .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
            if request.ensure {
                // Two windows opened at once take turns and end with one notebook.
                sqlx::query(
                    "SELECT id FROM m_files.spaces WHERE household_id = core.current_household() \
                     AND kind = 'home' AND account_id = $1 FOR UPDATE",
                )
                .bind(account)
                .execute(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
                let mine = load(ctx, tx, principal, None).await?;
                if let Some(book) = mine.into_iter().find(|book| book.own) {
                    return Ok((false, book));
                }
                let name = Name::parse(&name, "/name")?;
                folders::descend_or_create(ctx, tx, principal, home, name).await?
            } else {
                let new = NewFolder {
                    private_home_only: false,
                    parent: Some(global_id(Kind::Folder, home)),
                    name: Some(name),
                    space: None,
                    path: None,
                    ensure: false,
                };
                crate::nodes::node_id(&folders::create_in(ctx, tx, principal, new).await?.1.id)?
            }
        }
        _ => {
            return Err(Problem::validation([FieldError::new(
                "/name",
                "give either `name` or `folder`; `ensure` goes with `name`",
            )]));
        }
    };
    let chain = Chain::load(tx, id)
        .await?
        .filter(Chain::is_live)
        .ok_or_else(missing)?;
    let authz = ctx.authz()?;
    authz
        .access(tx, principal, "edit", &chain.node().object())
        .await?
        .require()?;
    if chain.node().kind == Kind::File {
        return Err(folders::not_a_folder());
    }
    if chain.node().parent.is_none() {
        return Err(Problem::validation([FieldError::new(
            "/folder",
            "must be a folder inside a space, not the space itself",
        )]));
    }
    if crate::mounts::external(tx, id).await? {
        return Err(crate::mounts::read_only());
    }
    let made = sqlx::query(
        "INSERT INTO m_files.notebooks (household_id, folder_id, created_by) \
         VALUES (core.current_household(), $1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(account)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .rows_affected()
        == 1;
    let book = load(ctx, tx, principal, Some(id))
        .await?
        .pop()
        .ok_or_else(missing)?;
    Ok((made, book))
}

/// Takes the mark away and leaves the folder and its files.
async fn remove_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<(), Problem> {
    member(principal)?;
    ctx.authz()?
        .access(tx, principal, "edit", &folder(id))
        .await?
        .require()?;
    sqlx::query(
        "DELETE FROM m_files.notebooks \
         WHERE household_id = core.current_household() AND folder_id = $1",
    )
    .bind(id)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// The folder of notebook `id`, when `principal` may view it.
pub(crate) async fn require(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<(), Problem> {
    member(principal)?;
    let marked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_files.notebooks \
         WHERE household_id = core.current_household() AND folder_id = $1)",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let view = AuthzView {
        authz: ctx.authz()?,
        principal,
    };
    let Some(chain) = Chain::load(tx, id).await? else {
        return Err(missing());
    };
    if !marked || !chain.is_live() || chain.visible(tx, &view).await?.is_none() {
        return Err(missing());
    }
    Ok(())
}

/// SQL: the live notes and folders below folder `$1`, at most `$2` levels, without dot names.
/// `inside!(pictures)` has the pictures in place of the notes.
macro_rules! inside {
    () => {
        $crate::notebooks::inside!(@ $crate::history::markdown!())
    };
    (pictures) => {
        $crate::notebooks::inside!(@ "n.media_type LIKE 'image/%'")
    };
    (@ $($files:tt)+) => {
        concat!(
            "WITH RECURSIVE inside AS ( \
               SELECT id, parent_id, kind, name, modified_at, 0 AS depth FROM m_files.nodes \
                WHERE household_id = core.current_household() AND id = $1 \
               UNION ALL \
               SELECT n.id, n.parent_id, n.kind, n.name, n.modified_at, i.depth + 1 \
                 FROM inside i JOIN m_files.nodes n \
                   ON n.household_id = core.current_household() AND n.parent_id = i.id \
                WHERE i.depth < $2 AND i.kind = 'folder' AND n.trashed_at IS NULL \
                  AND n.origin = 'managed' AND n.name NOT LIKE '.%' \
                  AND (n.kind = 'folder' OR ",
            $($files)+,
            ")) "
        )
    };
}
pub(crate) use inside;

pub(crate) fn levels() -> i32 {
    i32::try_from(MAX_DEPTH).unwrap_or(i32::MAX)
}

/// Changes when anything in the list does. A person with one shared folder may not read the
/// changes of the space around it, so the list says itself whether it is still the same.
async fn tag(tx: &mut HouseholdTx, id: Uuid) -> Result<String, Problem> {
    sqlx::query_scalar(concat!(
        inside!(),
        "SELECT md5(coalesce(string_agg(concat_ws('/', id, parent_id, name, modified_at), '/' \
           ORDER BY id), '')) FROM inside WHERE depth > 0"
    ))
    .bind(id)
    .bind(levels())
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))
}

/// Which files of a notebook to list, always with the folders.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Show {
    #[default]
    Notes,
    Pictures,
}

/// SQL: one page of `inside`, those that hold tag `$5` if it is given.
macro_rules! page {
    ($($files:tt)*) => {
        concat!(
            inside!($($files)*),
            "SELECT id, parent_id, kind, name, modified_at FROM inside \
              WHERE depth > 0 AND ($3::uuid IS NULL OR id > $3) \
                AND ($5::text IS NULL OR EXISTS (SELECT 1 FROM m_files.note_marks m \
                      WHERE m.household_id = core.current_household() AND m.note_id = inside.id \
                        AND m.kind = 'tag' AND m.key = $5)) \
              ORDER BY id LIMIT $4"
        )
    };
}

/// What to list of a notebook.
#[derive(Debug, Deserialize)]
struct Wanted {
    #[serde(flatten)]
    page: PageRequest,
    /// Only notes that hold this tag, written without `#`.
    tag: Option<String>,
    #[serde(default)]
    show: Show,
}

/// What is in notebook `id`. Whoever may view a folder may view everything below it, so
/// one check answers for the whole list.
async fn notes(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    Wanted { page, tag, show }: &Wanted,
) -> Result<NotebookNotes, Problem> {
    let operation = format!("notebooks/{id}/notes");
    let fingerprint = query_fingerprint(&(id, tag, show))?;
    let after = page
        .cursor
        .as_deref()
        .map(|cursor| {
            let last = ctx
                .cursors()
                .open(principal, &operation, fingerprint, cursor)?;
            serde_json::from_value::<Uuid>(last)
                .map_err(|e| Problem::validation([FieldError::new("/cursor", e.to_string())]))
        })
        .transpose()?;
    let limit = usize::try_from(page.limit.unwrap_or(PAGE).clamp(1, PAGE)).unwrap_or(1);
    let mut rows: Vec<(Uuid, Uuid, String, String, OffsetDateTime)> = sqlx::query_as(match show {
        Show::Notes => page!(),
        Show::Pictures => page!(pictures),
    })
    .bind(id)
    .bind(levels())
    .bind(after)
    .bind(i64::try_from(limit + 1).unwrap_or(i64::MAX))
    .bind(tag.as_deref().map(name_key))
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next_cursor = match rows.last() {
        Some(last) if more => {
            Some(
                ctx.cursors()
                    .seal(principal, &operation, fingerprint, &json!(last.0))?,
            )
        }
        _ => None,
    };
    let items = rows
        .into_iter()
        .map(|(id, parent, kind, name, modified)| {
            Ok(NotebookEntry {
                id: global_id(Kind::parse(&kind)?, id),
                parent: global_id(Kind::Folder, parent),
                kind,
                name,
                modified_at: modified
                    .format(&Rfc3339)
                    .map_err(|e| Problem::internal(&e))?,
            })
        })
        .collect::<Result<_, Problem>>()?;
    Ok(NotebookNotes { items, next_cursor })
}

async fn list_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
) -> Result<Json<Notebooks>, Problem> {
    Ok(Json(list(&ctx, &principal).await?))
}

async fn create_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    replay: Option<Extension<StoredResponse>>,
    body: axum::body::Bytes,
) -> Result<Response, Problem> {
    let request: NewNotebook = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
    if let Some(Extension(stored)) = replay {
        if stored.status < 300 {
            let saved: Value =
                serde_json::from_slice(&stored.body).map_err(|e| Problem::internal(&e))?;
            still_visible(&ctx, &mut tx, &principal, &saved).await?;
        }
        return crate::nodes::original(stored);
    }
    let (made, book) = create_in(&ctx, &mut tx, &principal, request).await?;
    tx.commit().await?;
    let status = if made {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(book)).into_response())
}

/// A repeated answer names a folder, so it needs the same access as a new one.
async fn still_visible(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    saved: &Value,
) -> Result<(), Problem> {
    let id = crate::nodes::node_id(saved["id"].as_str().unwrap_or_default())?;
    crate::nodes::item_in(ctx, tx, principal, id)
        .await
        .map(drop)
}

async fn remove_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
    remove_in(&ctx, &mut tx, &principal, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn notes_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    Query(wanted): Query<Wanted>,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
    require(&ctx, &mut tx, &principal, id).await?;
    if wanted.tag.is_some() || wanted.show == Show::Pictures {
        let body = notes(&ctx, &mut tx, &principal, id, &wanted).await?;
        tx.commit().await?;
        return Ok(Json(body).into_response());
    }
    let etag =
        ETag::new(tag(&mut tx, id).await?).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    if let Err(same) = if_none_match.check(&etag) {
        return Ok(same.into_response());
    }
    let body = notes(&ctx, &mut tx, &principal, id, &wanted).await?;
    tx.commit().await?;
    Ok(([(ETAG, etag.header_value())], Json(body)).into_response())
}

pub(crate) fn answer(description: &str, schema: &str) -> ApiResponse {
    let mut response = ApiResponse::new(description);
    response.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name(schema))).into(),
    );
    response
}

fn query(name: &str, description: &str, schema: impl Into<RefOr<Schema>>) -> Parameter {
    Parameter::builder()
        .name(name)
        .parameter_in(ParameterIn::Query)
        .required(Required::False)
        .description(Some(description))
        .schema(Some(schema))
        .build()
}

/// The notebook routes of `/api/files/v1`.
pub(crate) fn routes() -> [RouteSpec; 4] {
    let op = |id: &str, description: &str| {
        OperationBuilder::new()
            .operation_id(Some(id))
            .tag("files")
            .description(Some(description))
    };
    let mut listed = Components::new();
    listed.schemas.insert("Notebook".into(), Notebook::schema());
    listed
        .schemas
        .insert("Notebooks".into(), Notebooks::schema());
    let mut made = Components::new();
    made.schemas
        .insert("NewNotebook".into(), NewNotebook::schema());
    let mut read = Components::new();
    read.schemas
        .insert("NotebookEntry".into(), NotebookEntry::schema());
    read.schemas
        .insert("NotebookNotes".into(), NotebookNotes::schema());
    let list = op(
        "listNotebooks",
        "The folders that open as notebooks in Notes and that the caller may view. Reading \
         never makes one.",
    )
    .response("200", answer("The notebooks", "Notebooks"))
    .build();
    let create = op(
        "createNotebook",
        "Makes a folder a notebook: a new one in the caller's Home by `name`, or an existing \
         `folder` the caller may edit. With `ensure`, a notebook already in the caller's Home \
         is answered instead.",
    )
    .request_body(Some(
        RequestBody::builder()
            .required(Some(Required::True))
            .content(
                "application/json",
                Content::new(Some(Ref::from_schema_name("NewNotebook"))),
            )
            .build(),
    ))
    .response("200", answer("It already was a notebook", "Notebook"))
    .response("201", answer("The folder is a notebook now", "Notebook"))
    .response("404", problem_response("No such folder"))
    .response(
        "409",
        problem_response("The name is taken, or the item is a file"),
    )
    .build();
    let remove = op(
        "removeNotebook",
        "Takes the folder out of Notes. The folder and every file in it stay.",
    )
    .response("204", ApiResponse::new("The folder is no notebook"))
    .response("404", problem_response("No such folder"))
    .build();
    let notes = op(
        "listNotes",
        "Every note and folder of a notebook as one flat list. Names that start with a dot \
         are left out with everything below them. The `ETag` stands for the whole list, \
         whichever page is asked for, so `If-None-Match` tells whether anything changed. With \
         `tag` only the notes that hold it are listed, and with `show=pictures` the pictures and \
         folders, both without an `ETag`.",
    )
    .parameter(query(
        "cursor",
        "The `next_cursor` of the page before",
        String::schema(),
    ))
    .parameter(query("limit", "At most 2000, the default", u32::schema()))
    .parameter(query(
        "tag",
        "Only notes that hold this tag, written without `#`",
        String::schema(),
    ))
    .parameter(query(
        "show",
        "`notes`, the default, or `pictures`",
        String::schema(),
    ))
    .response("200", answer("One page", "NotebookNotes"))
    .response("304", ApiResponse::new("Nothing in the list changed"))
    .response("404", problem_response("No such notebook"))
    .build();
    [
        RouteSpec::new(1, Method::GET, ALL, get(list_route), list).with_components(listed),
        RouteSpec::new(1, Method::POST, ALL, post(create_route), create)
            .with_components(made)
            .with_meta(
                RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
            ),
        RouteSpec::new(1, Method::DELETE, ONE, delete(remove_route), remove),
        RouteSpec::new(1, Method::GET, NOTES, get(notes_route), notes).with_components(read),
    ]
}

pub(crate) fn tools() -> Result<[ToolSpec; 4], IncompleteTool> {
    let id = json!({"type":"string","description":"The notebook's global folder ID"});
    let mut books = json!(Notebooks::schema());
    books["properties"]["items"]["items"] = json!(Notebook::schema());
    let mut entries = json!(NotebookNotes::schema());
    entries["properties"]["items"]["items"] = json!(NotebookEntry::schema());
    Ok([
        ToolSpec::builder(
            "list_notebooks",
            "Notebooks",
            "Lists the notebooks you may open. A notebook is a folder of Markdown files.",
        )
        .input_schema(json!({"type":"object","properties":{},"additionalProperties":false}))
        .output_schema(books)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", ALL)
        .build()?,
        ToolSpec::builder(
            "create_notebook",
            "New notebook",
            "Makes a notebook: a new private folder in your Home by name, or an existing folder by global ID.",
        )
        .input_schema(json!({"type":"object","additionalProperties":false,"properties":{
            "name":{"type":"string"},
            "folder":{"type":"string","description":"Global Files folder ID"},
            "ensure":{"type":"boolean","description":"With name: use a notebook already in your Home first"}}}))
        .output_schema(json!(Notebook::schema()))
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, false, false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("POST", ALL)
        .build()?,
        ToolSpec::builder(
            "remove_notebook",
            "Remove notebook",
            "Takes a folder out of Notes. The folder and its files stay.",
        )
        .input_schema(json!({"type":"object","required":["id"],"additionalProperties":false,
            "properties":{"id":id}}))
        .output_schema(json!({"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}))
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, true, false))
        .output_trust(OutputTrust::Trusted)
        .rest_counterpart("DELETE", ONE)
        .build()?,
        ToolSpec::builder(
            "list_notes",
            "Notes in a notebook",
            "Lists every note and folder of a notebook, or only the notes that hold a tag. Read a note with files_read. Pass next_cursor as cursor to continue.",
        )
        .input_schema(json!({"type":"object","required":["id"],"additionalProperties":false,
            "properties":{"id":id,"cursor":{"type":"string"},
            "tag":{"type":"string","description":"A tag without #"},
            "show":{"enum":["notes","pictures"],"description":"Pictures in place of notes"},
            "limit":{"type":"integer","minimum":1,"maximum":PAGE}}}))
        .output_schema(entries)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", NOTES)
        .build()?,
    ])
}

/// Runs a notebook tool.
pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    mut args: Value,
) -> Result<Value, Problem> {
    let principal = call.principal();
    let parse = |e: serde_json::Error| Problem::validation([FieldError::new("", e.to_string())]);
    match action {
        "list_notebooks" => return Ok(json!(list(ctx, principal).await?)),
        "list_notes" => {
            let id = crate::nodes::node_id(args["id"].as_str().unwrap_or_default())?;
            if let Some(fields) = args.as_object_mut() {
                fields.remove("id");
            }
            let wanted: Wanted = serde_json::from_value(args).map_err(parse)?;
            let mut tx = ctx.begin(call.scope()).await?;
            require(ctx, &mut tx, principal, id).await?;
            let body = notes(ctx, &mut tx, principal, id, &wanted).await?;
            tx.commit().await?;
            return Ok(json!(body));
        }
        _ => {}
    }
    let mut tx = ctx.begin(call.scope()).await?;
    if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_visible(ctx, &mut tx, principal, value).await?;
        return Ok(value.clone());
    }
    let value = if action == "create_notebook" {
        let request = serde_json::from_value(args).map_err(parse)?;
        json!(create_in(ctx, &mut tx, principal, request).await?.1)
    } else {
        let id = crate::nodes::node_id(args["id"].as_str().unwrap_or_default())?;
        remove_in(ctx, &mut tx, principal, id).await?;
        json!({"id": global_id(Kind::Folder, id)})
    };
    if let Some(replay) = call.replay() {
        replay.complete(&mut tx, &value).await?;
    }
    tx.commit().await?;
    Ok(value)
}
