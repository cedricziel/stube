//! Folder listing (files task 7.1, design D5 and D27): live children the caller may view,
//! sorted, with sealed cursors.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Extension, Json};
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    ChangeKind, CoreProblem, HouseholdTx, ModuleCtx, Page, PageRequest, Problem, RouteSpec,
    TxScope, query_fingerprint,
};
use uuid::Uuid;

use crate::items::{ChildCount, NODE_COLUMNS, NodeItem, NodeRow};
use crate::names::Name;
use crate::tree::{AuthzView, Chain, Kind, OnConflict, Resolved, ViewCheck, resolve_name};

/// How children are ordered within the folders and the files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    /// By case-folded name (the default).
    #[default]
    Name,
    /// By modification time.
    Modified,
    /// By size.
    Size,
}

/// The direction of [`Sort`]; folders still come before files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// Smallest or oldest first (the default).
    #[default]
    Asc,
    /// Largest or newest first.
    Desc,
}

/// The query of `GET /folders/{id}/children`.
#[derive(Debug, Default, Deserialize)]
pub struct ChildrenQuery {
    /// `cursor` and `limit`.
    #[serde(flatten)]
    pub page: PageRequest,
    /// The sort key.
    #[serde(default)]
    pub sort: Sort,
    /// The sort direction.
    #[serde(default)]
    pub order: Order,
}

/// What a cursor holds: the last row's kind, sort value and id.
#[derive(Debug, Serialize, Deserialize)]
struct Keyset {
    kind: String,
    key: serde_json::Value,
    id: Uuid,
}

/// The operation a folder's cursors are bound to.
fn op(id: Uuid) -> String {
    format!("folders/{id}/children")
}

/// `GET /folders/{id}/children`: the live children the caller may view, folders first.
///
/// # Errors
///
/// `not-found` for an invisible, trashed or missing folder, `409 files:not-a-folder` for a
/// file, `validation` for a cursor that is not this request's.
pub async fn children(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    query: ChildrenQuery,
) -> Result<Page<NodeItem>, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let mut page = children_in(ctx, &mut tx, principal, id, &query).await?;
    tx.commit().await?;
    crate::scan_text::apply_switch(ctx, &scope, &mut page.items).await?;
    Ok(page)
}

/// [`children`] in `tx`, before the household's switch for reading scans is applied to
/// [`NodeItem::scan_text`].
///
/// # Errors
///
/// As [`children`].
async fn children_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    query: &ChildrenQuery,
) -> Result<Page<NodeItem>, Problem> {
    let Some(chain) = Chain::load(tx, id).await? else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    if chain.visible(tx, &view).await?.is_none() || !chain.is_live() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    if chain.node().kind == Kind::File {
        return Err(Problem::module(
            "files",
            "not-a-folder",
            StatusCode::CONFLICT,
            "This item is a file, not a folder",
        ));
    }

    let (rows, next_cursor) = page_rows(ctx, tx, principal, id, query).await?;

    let objects: Vec<stube_sdk::authz::ObjectRef> = rows
        .iter()
        .map(|row| stube_sdk::authz::ObjectRef::new(format!("files/{}", row.1), row.0))
        .collect();
    let visible = view.can_view(tx, &objects).await?;
    let mut items = rows
        .into_iter()
        .zip(visible)
        .filter(|(_, shown)| *shown)
        .map(|(row, _)| Ok((row.0, NodeItem::from_row(row)?.shown_to(principal))))
        .collect::<Result<Vec<_>, Problem>>()?;
    count_children(tx, &mut items).await?;
    let mut items: Vec<NodeItem> = items.into_iter().map(|(_, item)| item).collect();
    crate::scan_text::describe(tx, principal, &mut items).await?;
    Ok(Page { items, next_cursor })
}

/// Sets [`NodeItem::child_count`] on the folders among `items`, in one query.
///
/// The caller has checked that each is visible. View is inherited downward, so whoever may
/// view a folder may view everything a count includes. An empty external folder gets no
/// count: the mount may not have been read yet.
async fn count_children(
    tx: &mut HouseholdTx,
    items: &mut [(Uuid, NodeItem)],
) -> Result<(), Problem> {
    let folders: Vec<Uuid> = items
        .iter()
        .filter(|(_, item)| item.kind == "folder")
        .map(|(id, _)| *id)
        .collect();
    if folders.is_empty() {
        return Ok(());
    }
    let counts: Vec<(Uuid, i64, Option<i64>)> = sqlx::query_as(
        "SELECT p.id, s.shown, \
           CASE WHEN s.shown < $2 THEN \
             (SELECT count(*) FROM (SELECT 1 FROM m_files.nodes n \
                WHERE n.household_id = core.current_household() AND n.parent_id = p.id \
                  AND n.trashed_at IS NULL AND n.name_key LIKE '.%' LIMIT $2) h) \
           END \
         FROM unnest($1::uuid[]) AS p(id) \
         CROSS JOIN LATERAL (SELECT count(*) AS shown FROM (SELECT 1 FROM m_files.nodes n \
              WHERE n.household_id = core.current_household() AND n.parent_id = p.id \
                AND n.trashed_at IS NULL AND n.name_key NOT LIKE '.%' LIMIT $2) l) s",
    )
    .bind(&folders)
    .bind(i64::from(ChildCount::CAP))
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let counts: HashMap<Uuid, (i64, Option<i64>)> = counts
        .into_iter()
        .map(|(id, shown, hidden)| (id, (shown, hidden)))
        .collect();
    let capped = |n: i64| u32::try_from(n).unwrap_or(ChildCount::CAP);
    for (id, item) in items {
        if let Some(&(shown, hidden)) = counts.get(id)
            && (item.origin != "external" || shown + hidden.unwrap_or(0) > 0)
        {
            item.child_count = Some(ChildCount {
                shown: capped(shown),
                hidden: hidden.map(capped),
            });
        }
    }
    Ok(())
}

/// One page of child rows after the cursor, and the cursor of the row after it.
async fn page_rows(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    query: &ChildrenQuery,
) -> Result<(Vec<NodeRow>, Option<String>), Problem> {
    let query_fp = query_fingerprint(&(id, query.sort, query.order))?;
    let after = query
        .page
        .cursor
        .as_deref()
        .map(|cursor| {
            ctx.cursors()
                .open(principal, &op(id), query_fp, cursor)
                .and_then(|keyset| {
                    serde_json::from_value::<Keyset>(keyset).map_err(|e| {
                        Problem::validation([stube_sdk::FieldError::new("/cursor", e.to_string())])
                    })
                })
        })
        .transpose()?;
    let limit = usize::try_from(query.page.limit()).unwrap_or(usize::MAX);

    let (column, comparison, direction) = match (query.sort, query.order) {
        (Sort::Name, Order::Asc) => ("name_key", ">", "ASC"),
        (Sort::Name, Order::Desc) => ("name_key", "<", "DESC"),
        (Sort::Modified, Order::Asc) => ("modified_at", ">", "ASC"),
        (Sort::Modified, Order::Desc) => ("modified_at", "<", "DESC"),
        (Sort::Size, Order::Asc) => ("size", ">", "ASC"),
        (Sort::Size, Order::Desc) => ("size", "<", "DESC"),
    };
    // Only the fixed strings above reach the SQL; every value stays bound.
    let sql = format!(
        "SELECT {NODE_COLUMNS} FROM m_files.nodes \
         WHERE household_id = core.current_household() AND parent_id = $1 \
           AND trashed_at IS NULL \
           AND ($2::text IS NULL OR kind < $2 \
                OR (kind = $2 AND ({column}, id) {comparison} ($3, $4))) \
         ORDER BY kind DESC, {column} {direction}, id {direction} \
         LIMIT $5"
    );
    let after_kind = after.as_ref().map(|k| k.kind.clone());
    let after_id = after.as_ref().map_or(Uuid::nil(), |k| k.id);
    let mut request = sqlx::query_as::<_, NodeRow>(sqlx::AssertSqlSafe(sql.clone()))
        .bind(id)
        .bind(after_kind);
    request = match query.sort {
        Sort::Name => request.bind(
            after
                .as_ref()
                .and_then(|k| k.key.as_str())
                .unwrap_or_default()
                .to_owned(),
        ),
        Sort::Modified => request.bind(
            after
                .as_ref()
                .and_then(|k| k.key.as_str())
                .and_then(|value| OffsetDateTime::parse(value, &Rfc3339).ok())
                .unwrap_or(OffsetDateTime::UNIX_EPOCH),
        ),
        Sort::Size => request.bind(
            after
                .as_ref()
                .and_then(|k| k.key.as_i64())
                .unwrap_or_default(),
        ),
    };
    let mut rows = request
        .bind(after_id)
        .bind(i64::try_from(limit + 1).unwrap_or(i64::MAX))
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    let next_cursor = if rows.len() > limit {
        rows.truncate(limit);
        rows.last()
            .map(|last| seal_cursor(ctx, principal, id, query_fp, query.sort, last))
            .transpose()?
    } else {
        None
    };

    Ok((rows, next_cursor))
}

/// The cursor of `row` for this folder, sort and direction.
fn seal_cursor(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    query_fp: [u8; 32],
    sort: Sort,
    row: &NodeRow,
) -> Result<String, Problem> {
    let (kind, name, size, modified) = (&row.1, &row.4, row.5, row.8);
    let key = match sort {
        Sort::Name => serde_json::Value::String(crate::names::name_key(name)),
        Sort::Modified => serde_json::Value::String(
            modified
                .format(&Rfc3339)
                .map_err(|e| Problem::internal(&e))?,
        ),
        Sort::Size => serde_json::Value::from(size),
    };
    let keyset = serde_json::to_value(Keyset {
        kind: kind.clone(),
        key,
        id: row.0,
    })
    .map_err(|e| Problem::internal(&e))?;
    ctx.cursors().seal(principal, &op(id), query_fp, &keyset)
}

/// A folder's page and the space's change state at the time of the listing (D11).
#[derive(Debug, Serialize)]
struct ChildrenBody {
    /// The live children, folders first.
    items: Vec<NodeItem>,
    /// The cursor of the next page.
    next_cursor: Option<String>,
    /// The space's current state, to pass to `GET /spaces/{id}/changes`.
    state: String,
}

/// `GET /folders/{id}/children`.
async fn children_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    Query(query): Query<ChildrenQuery>,
) -> Result<Json<ChildrenBody>, Problem> {
    let scope = TxScope::from_principal(&principal)?;
    let mut tx = ctx.begin(&scope).await?;
    // The state is taken before the page's rows, so the page holds every change up to it.
    let state = crate::changes::state_of_node(&ctx, &mut tx, &principal, id).await?;
    let mut page = children_in(&ctx, &mut tx, &principal, id, &query).await?;
    tx.commit().await?;
    crate::scan_text::apply_switch(&ctx, &scope, &mut page.items).await?;
    Ok(Json(ChildrenBody {
        items: page.items,
        next_cursor: page.next_cursor,
        state: state.as_str().to_owned(),
    }))
}

/// The folder routes of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let op = OperationBuilder::new()
        .operation_id(Some("listFolderChildren"))
        .description(Some(
            "The live children of a folder. A folder among them carries `child_count`: \
             `shown` counts its entries whose name does not start with a dot, `hidden` those \
             whose name does, both without the trash. Each stops at 1000, which means 1000 \
             or more; `hidden` is left out when `shown` is 1000. Add them for a total that \
             includes hidden entries, and read a sum of 1000 or more the same way. An empty folder of an external mount has no \
             `child_count`. A PDF without a text layer carries `scan_text`, which says whether \
             its printed words were read: `waiting`, `read`, `partial`, `no-words`, `failed` or \
             `off`.",
        ))
        .tag("files")
        .build();
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/folders/{id}/children",
            get(children_route),
            op,
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/folders",
            post(create_route),
            OperationBuilder::new()
                .operation_id(Some("createFolder"))
                .description(Some("Set private_home_only to true to require a fresh folder under the caller’s private Home. Incompatible with ensure."))
                .tag("files")
                .build(),
        ).with_meta(stube_sdk::RouteMeta::rest(&Method::POST).with_idempotency(stube_sdk::route::IdempotencyMode::ReplayAuthorized)),
    ]
}

/// The body of `POST /folders`: either `{parent, name}` or `{space, path, ensure}`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewFolder {
    /// Require a fresh creation in the caller's private Home.
    #[serde(default)]
    pub private_home_only: bool,
    /// The parent folder's global ID; with `name`, creates one folder.
    pub parent: Option<String>,
    /// The new folder's name; with `parent`, creates one folder.
    pub name: Option<String>,
    /// `"home"` or a space id; with `path` and `ensure`, creates every missing folder.
    pub space: Option<String>,
    /// A `/`-separated path below the space root; with `space` and `ensure`.
    pub path: Option<String>,
    /// Like `mkdir -p`: reuse existing folders along `path` and answer 200.
    #[serde(default)]
    pub ensure: bool,
}

/// `POST /folders`: creates one folder, or every missing folder of a path with `ensure`.
///
/// # Errors
///
/// `forbidden` without `edit` on the parent, `not-found` for an invisible parent,
/// `409 files:name-conflict` for a taken name, `409 files:too-deep` past the depth limit,
/// `validation` for a malformed body or path.
pub async fn create(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    request: NewFolder,
) -> Result<(StatusCode, NodeItem), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let created = create_in(ctx, &mut tx, principal, request).await?;
    tx.commit().await?;
    Ok(created)
}

/// [`create`] in `tx`.
///
/// # Errors
///
/// As [`create`].
pub async fn create_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    request: NewFolder,
) -> Result<(StatusCode, NodeItem), Problem> {
    if request.private_home_only && request.ensure {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    if request.ensure {
        let space = request.space.as_deref().ok_or_else(|| {
            Problem::validation([stube_sdk::FieldError::new(
                "/space",
                "required with `ensure`",
            )])
        })?;
        let path = request.path.as_deref().ok_or_else(|| {
            Problem::validation([stube_sdk::FieldError::new(
                "/path",
                "required with `ensure`",
            )])
        })?;
        if request.parent.is_some() || request.name.is_some() {
            return Err(Problem::validation([stube_sdk::FieldError::new(
                "/parent",
                "`ensure` takes `space` and `path`, not `parent` and `name`",
            )]));
        }
        let root = if space == "home" {
            crate::spaces::home_root(ctx, tx, principal)
                .await?
                .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?
        } else {
            let id = Uuid::parse_str(space).map_err(|_| {
                Problem::validation([stube_sdk::FieldError::new(
                    "/space",
                    "use \"home\" or a space id",
                )])
            })?;
            crate::spaces::root_of(tx, id).await?
        };
        // Access first: a space the caller cannot see must be `not-found` whatever the
        // path holds, or a malformed segment would reveal that the space exists.
        ctx.authz()?
            .access(tx, principal, "edit", &folder(root))
            .await?
            .require()?;
        let mut current = root;
        for segment in path.split('/') {
            let name = Name::parse(segment, "/path")?;
            current = descend_or_create(ctx, tx, principal, current, name).await?;
        }
        let item = NodeItem::from_row(crate::nodes::row(tx, current).await?)?;
        return Ok((StatusCode::OK, item));
    }

    let parent = request
        .parent
        .as_deref()
        .ok_or_else(|| Problem::validation([stube_sdk::FieldError::new("/parent", "required")]))
        .and_then(|raw| crate::nodes::creation_parent(raw, request.private_home_only))?;
    let name = Name::parse(
        request.name.as_deref().ok_or_else(|| {
            Problem::validation([stube_sdk::FieldError::new("/name", "required")])
        })?,
        "/name",
    )?;
    if request.private_home_only {
        crate::nodes::require_private(ctx, tx, principal, parent).await?;
    }
    let Some(chain) = Chain::load(tx, parent).await? else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    if !chain.is_live() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    if chain.node().kind == Kind::File {
        return Err(not_a_folder());
    }
    ctx.authz()?
        .access(tx, principal, "edit", &folder(parent))
        .await?
        .require()?;
    chain.check_room_below(1)?;
    let Resolved::Free(name) =
        resolve_name(tx, parent, name, None, OnConflict::Fail, false).await?
    else {
        return Err(Problem::internal(&UnexpectedReplace));
    };
    let id = insert_folder(ctx, tx, principal, parent, &name).await?;
    created(ctx, tx, principal, id).await?;
    Ok((
        StatusCode::CREATED,
        NodeItem::from_row(crate::nodes::row(tx, id).await?)?,
    ))
}

/// The live child of `parent` with `key`, if any.
async fn child(
    tx: &mut HouseholdTx,
    parent: Uuid,
    key: &str,
) -> Result<Option<(Uuid, Kind)>, Problem> {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, kind FROM m_files.nodes \
         WHERE household_id = core.current_household() AND parent_id = $1 AND name_key = $2 \
           AND trashed_at IS NULL AND (origin = 'managed' OR ext_path = '')",
    )
    .bind(parent)
    .bind(key)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    row.map(|(id, kind)| Ok((id, Kind::parse(&kind)?)))
        .transpose()
}

/// The existing folder `name` below `parent`, or a new one; `mkdir -p` for one segment.
pub(crate) async fn descend_or_create(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    parent: Uuid,
    name: Name,
) -> Result<Uuid, Problem> {
    let Some(chain) = Chain::load(tx, parent).await? else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    if !chain.is_live() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    ctx.authz()?
        .access(tx, principal, "edit", &folder(parent))
        .await?
        .require()?;
    if let Some((id, kind)) = child(tx, parent, name.key()).await? {
        return match kind {
            Kind::Folder => Ok(id),
            Kind::File => Err(not_a_folder()),
        };
    }
    chain.check_room_below(1)?;
    let Resolved::Free(name) =
        resolve_name(tx, parent, name, None, OnConflict::Fail, false).await?
    else {
        return Err(Problem::internal(&UnexpectedReplace));
    };
    let id = insert_folder(ctx, tx, principal, parent, &name).await?;
    created(ctx, tx, principal, id).await?;
    Ok(id)
}

/// Records a new folder in its space's changes and publishes its `created` event.
async fn created(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
) -> Result<(), Problem> {
    crate::events::node(
        ctx,
        tx,
        Some(principal),
        crate::events::FOLDER_CREATED,
        ChangeKind::Created,
        id,
        &[],
    )
    .await
}

/// Inserts an empty managed folder `name` below `parent` and writes its `parent` tuple.
async fn insert_folder(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    parent: Uuid,
    name: &Name,
) -> Result<Uuid, Problem> {
    if crate::mounts::external(tx, parent).await? {
        return Err(crate::mounts::read_only());
    }
    let space: Uuid = sqlx::query_scalar(
        "SELECT space_id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(parent)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, created_by) VALUES (core.current_household(), $1, 'folder', $2, $3, $4, $5, \
         'managed', $6)",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name.as_str())
    .bind(name.key())
    .bind(principal.account_id().map(|a| a.uuid()))
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    ctx.authz()?
        .write(
            tx,
            principal,
            &[stube_sdk::authz::TupleWrite::permanent(
                stube_sdk::authz::TupleKey::new(
                    folder(id),
                    "parent",
                    stube_sdk::authz::SubjectRef::new("files/folder", parent),
                ),
            )],
            &[],
        )
        .await?;
    Ok(id)
}

/// `object#relation@subject`'s object for a folder.
fn folder(id: Uuid) -> stube_sdk::authz::ObjectRef {
    stube_sdk::authz::ObjectRef::new("files/folder", id)
}

/// `409 files:not-a-folder`.
pub(crate) fn not_a_folder() -> Problem {
    Problem::module(
        "files",
        "not-a-folder",
        StatusCode::CONFLICT,
        "This item is a file, not a folder",
    )
}

/// [`Resolved::Replace`] cannot come out of a folder resolution.
#[derive(Debug, thiserror::Error)]
#[error("folder name resolution returned a replace")]
struct UnexpectedReplace;

/// `POST /folders`.
async fn create_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<stube_sdk::IdempotencyCompletion>>,
    replay: Option<Extension<stube_sdk::StoredResponse>>,
    body: axum::body::Bytes,
) -> Result<axum::response::Response, Problem> {
    let request: NewFolder = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([stube_sdk::FieldError::new("", e.to_string())]))?;
    let scope = TxScope::from_principal(&principal)?;
    if let Some(Extension(stored)) = replay {
        if request.private_home_only && stored.status == 201 {
            let saved: serde_json::Value =
                serde_json::from_slice(&stored.body).map_err(|e| Problem::internal(&e))?;
            let id = crate::nodes::node_id(saved["id"].as_str().unwrap_or_default())?;
            let mut tx = ctx.begin(&scope).await?;
            crate::nodes::require_private(&ctx, &mut tx, &principal, id).await?;
            let item = crate::nodes::item_in(&ctx, &mut tx, &principal, id).await?;
            if serde_json::to_value(item).map_err(|e| Problem::internal(&e))? != saved {
                return Err(Problem::core(CoreProblem::Conflict));
            }
            tx.commit().await?;
        }
        return crate::nodes::original(stored);
    }
    let private = request.private_home_only;
    let mut tx = ctx.begin(&scope).await?;
    let (status, item) = create_in(&ctx, &mut tx, &principal, request).await?;
    if private && let Some(Extension(ticket)) = completion {
        crate::nodes::save_creation(&mut tx, &ticket, &item).await?;
    }
    tx.commit().await?;
    Ok((status, Json(item)).into_response())
}
