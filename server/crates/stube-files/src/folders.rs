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
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder, Parameter};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Response as ApiResponse};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    ChangeKind, CoreProblem, HouseholdTx, ModuleCtx, Page, PageRequest, PrincipalKind, Problem,
    RouteSpec, TxScope, query_fingerprint,
};
use uuid::Uuid;

use crate::describe::{answer, body, exchanged, paging, query, required_query, schemas};
use crate::items::{ChildCount, NODE_COLUMNS, NodeItem, NodeRow};
use crate::names::Name;
use crate::scan::problem_response;
use crate::tree::{AuthzView, Chain, Kind, OnConflict, Resolved, ViewCheck, resolve_name};

/// How children are ordered within the folders and the files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[schema(as = FilesSort)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    /// By name without case, numbers by their value (the default).
    #[default]
    Name,
    /// By modification time.
    Modified,
    /// By size.
    Size,
}

/// The direction of [`Sort`]; folders still come before files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[schema(as = FilesOrder)]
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
    /// Only the child with this name, compared as names are when one is taken.
    #[serde(default)]
    pub name: Option<String>,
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
    check_folder(ctx, tx, principal, id).await?;
    let (rows, next_cursor) = page_rows(ctx, tx, principal, id, query).await?;
    let items = visible_items(ctx, tx, principal, rows).await?;
    Ok(Page { items, next_cursor })
}

/// Refuses a folder whose children `principal` may not list.
async fn check_folder(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
) -> Result<(), Problem> {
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

    Ok(())
}

/// The items of `rows` that `principal` may view, as a listing shows them.
async fn visible_items(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    rows: Vec<NodeRow>,
) -> Result<Vec<NodeItem>, Problem> {
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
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
    crate::paperwork::describe(tx, principal, &mut items).await?;
    Ok(items)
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

/// The column a listing is ordered by, and its direction.
const fn order_by(sort: Sort, order: Order) -> (&'static str, &'static str) {
    (
        match sort {
            Sort::Name => "name_key COLLATE m_files.natural_names",
            Sort::Modified => "modified_at",
            Sort::Size => "size",
        },
        match order {
            Order::Asc => "ASC",
            Order::Desc => "DESC",
        },
    )
}

/// One page of child rows after the cursor, and the cursor of the row after it.
async fn page_rows(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    query: &ChildrenQuery,
) -> Result<(Vec<NodeRow>, Option<String>), Problem> {
    // "natural": a cursor from before names were ordered so would skip or repeat rows.
    let query_fp = query_fingerprint(&(id, query.sort, query.order, &query.name, "natural"))?;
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

    let (column, direction) = order_by(query.sort, query.order);
    let comparison = match query.order {
        Order::Asc => ">",
        Order::Desc => "<",
    };
    // Only the fixed strings above reach the SQL; every value stays bound.
    let sql = format!(
        "SELECT {NODE_COLUMNS} FROM m_files.nodes \
         WHERE household_id = core.current_household() AND parent_id = $1 \
           AND trashed_at IS NULL AND ($6::text IS NULL OR name_key = $6) \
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
        .bind(query.name.as_deref().map(crate::names::name_key))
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

/// A folder's page and the space's change state at the time of the listing.
#[derive(Debug, Serialize, ToSchema)]
#[schema(as = FilesChildren)]
struct ChildrenBody {
    /// The live children, folders first.
    items: Vec<NodeItem>,
    /// The cursor of the next page; `null` on the last page.
    #[schema(required)]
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

/// The most IDs one request to place children may name.
const MAX_PLACED: usize = 100;

/// The query of `GET /folders/{id}/children/placed`.
#[derive(Debug, Deserialize)]
struct PlacedQuery {
    /// Bare node IDs, separated by commas.
    #[serde(default)]
    ids: String,
    #[serde(default)]
    sort: Sort,
    #[serde(default)]
    order: Order,
}

/// A child and what stands before it in the asked order.
#[derive(Debug, Serialize)]
#[expect(
    clippy::option_option,
    reason = "null, an ID and nothing at all mean three things"
)]
struct PlacedItem {
    #[serde(flatten)]
    item: NodeItem,
    /// The ID of the child before it, null for the first one. Left out when the caller may not
    /// view that child: its place is then not known, and the client lists again.
    #[serde(skip_serializing_if = "Option::is_none")]
    previous: Option<Option<String>>,
}

/// The answer of `GET /folders/{id}/children/placed`.
#[derive(Debug, Serialize)]
struct PlacedBody {
    items: Vec<PlacedItem>,
}

/// `GET /folders/{id}/children/placed`: where changed children stand in a listing that a
/// client has read in part. An ID that is not a live child of the folder and one that the
/// caller may not view are left out alike.
///
/// A view link is refused, whatever it asks: its page never learns of changes, so it has no
/// use for the route.
///
/// `ParityExemption`: it keeps a window's list current after `/changes`, and an assistant
/// holds no such list; `files_list` reads the same children. `ParityExemption` names a tool
/// without a route, so it cannot be registered for this one.
async fn placed_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    Query(query): Query<PlacedQuery>,
) -> Result<Json<PlacedBody>, Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let invalid = |detail: &str| Problem::validation([stube_sdk::FieldError::new("/ids", detail)]);
    let ids = query
        .ids
        .split(',')
        .map(Uuid::parse_str)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| invalid("expected node IDs separated by commas"))?;
    if ids.len() > MAX_PLACED {
        return Err(invalid("names more than 100 IDs"));
    }
    let scope = TxScope::from_principal(&principal)?;
    let mut tx = ctx.begin(&scope).await?;
    check_folder(&ctx, &mut tx, &principal, id).await?;

    let (column, direction) = order_by(query.sort, query.order);
    // Only fixed strings reach the SQL; every value stays bound.
    let sql = format!(
        "SELECT id, previous FROM (SELECT id, row_number() OVER listed AS place, \
             lag(id) OVER listed AS previous \
           FROM m_files.nodes \
           WHERE household_id = core.current_household() AND parent_id = $1 \
             AND trashed_at IS NULL \
           WINDOW listed AS (ORDER BY kind DESC, {column} {direction}, id {direction})) s \
         WHERE id = ANY($2) ORDER BY place"
    );
    let places: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(&ids)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    let named: Vec<Uuid> = places
        .iter()
        .flat_map(|(id, previous)| [Some(*id), *previous])
        .flatten()
        .collect();
    let rows: Vec<NodeRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {NODE_COLUMNS} FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = ANY($1)"
    )))
    .bind(&named)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let mut items = visible_items(&ctx, &mut tx, &principal, rows).await?;
    tx.commit().await?;
    crate::scan_text::apply_switch(&ctx, &scope, &mut items).await?;

    let seen: HashMap<String, NodeItem> = items
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();
    let find = |id: Uuid| {
        [Kind::File, Kind::Folder]
            .into_iter()
            .find_map(|kind| seen.get(&crate::tree::global_id(kind, id)))
    };
    let items = places
        .into_iter()
        .filter_map(|(id, previous)| {
            Some(PlacedItem {
                item: find(id)?.clone(),
                previous: match previous {
                    Some(previous) => find(previous).map(|item| Some(item.id.clone())),
                    None => Some(None),
                },
            })
        })
        .collect();
    Ok(Json(PlacedBody { items }))
}

/// The `sort` and `order` of a listing.
fn ordering() -> [Parameter; 2] {
    [
        query(
            "sort",
            "The sort of the listing; `name` without it",
            Sort::schema(),
        ),
        query(
            "order",
            "The order of the listing; `asc` without it",
            Order::schema(),
        ),
    ]
}

/// The `placeFolderChildren` operation.
fn placed_operation() -> Operation {
    OperationBuilder::new()
        .operation_id(Some("placeFolderChildren"))
        .description(Some(
            "Where up to 100 children stand in the folder's listing, for a client that has \
             read it in part and learns of changes. Each item carries `previous`, the ID of \
             the child before it, or null for the first; without `previous` its place is not \
             known, and the client lists again. An ID that is not in this folder is left out.",
        ))
        .tag("files")
        .parameter(required_query(
            "ids",
            "Bare node IDs, separated by commas",
            String::schema(),
        ))
        .parameters(Some(ordering()))
        .response(
            "200",
            ApiResponse::builder()
                .description("The children among `ids` that the caller may view, in list order")
                .content(
                    "application/json",
                    Content::new(Some(RefOr::Ref(Ref::from_schema_name(
                        "FilesPlacedChildren",
                    )))),
                )
                .build(),
        )
        .response(
            "400",
            problem_response("`validation`: more than 100 IDs, or one that is none"),
        )
        .build()
}

/// The schemas [`placed_operation`] references.
fn placed_components() -> Components {
    let value = serde_json::json!({
        "schemas": {
            "FilesPlacedChild": {
                "allOf": [
                    { "$ref": "#/components/schemas/FilesNode" },
                    {
                        "type": "object",
                        "properties": {
                            "previous": { "type": ["string", "null"] }
                        }
                    }
                ]
            },
            "FilesPlacedChildren": {
                "type": "object",
                "required": ["items"],
                "properties": {
                    "items": {
                        "type": "array",
                        "items": { "$ref": "#/components/schemas/FilesPlacedChild" }
                    }
                }
            }
        }
    });
    let mut components: Components = serde_json::from_value(value).unwrap_or_default();
    components.schemas.extend(schemas::<NodeItem>().schemas);
    components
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
             `off`. `name` finds only the child with that name, whatever its case.",
        ))
        .tag("files")
        .parameters(Some(paging()))
        .parameters(Some(ordering()))
        .parameter(query(
            "name",
            "Only the child with this name, whatever its case",
            String::schema(),
        ))
        .response(
            "200",
            answer::<ChildrenBody>("One page of the children, folders first"),
        )
        .response(
            "400",
            problem_response("`validation`: the cursor is from another listing"),
        )
        .response(
            "404",
            problem_response("No such folder, or the caller may not view it"),
        )
        .response("409", problem_response("`files:not-a-folder`: it is a file"))
        .build();
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/folders/{id}/children",
            get(children_route),
            op,
        )
        .with_components(schemas::<ChildrenBody>()),
        RouteSpec::new(
            1,
            Method::GET,
            "/folders/{id}/children/placed",
            get(placed_route),
            placed_operation(),
        )
        .with_components(placed_components()),
        RouteSpec::new(
            1,
            Method::POST,
            "/folders",
            post(create_route),
            OperationBuilder::new()
                .operation_id(Some("createFolder"))
                .description(Some("Set private_home_only to true to require a fresh folder under the caller’s private Home. Incompatible with ensure."))
                .tag("files")
                .request_body(Some(body::<NewFolder>()))
                .response(
                    "200",
                    answer::<NodeItem>("With `ensure`, the last folder of the path, new or not"),
                )
                .response("201", answer::<NodeItem>("The new folder"))
                .response("403", problem_response("The caller may not add to the folder"))
                .response("404", problem_response("No such parent folder or space"))
                .response(
                    "409",
                    problem_response("The name is taken, the parent is a file, or the path is too deep"),
                )
                .build(),
        )
        .with_components(exchanged::<NewFolder, NodeItem>())
        .with_meta(stube_sdk::RouteMeta::rest(&Method::POST).with_idempotency(stube_sdk::route::IdempotencyMode::ReplayAuthorized)),
    ]
}

/// The body of `POST /folders`: either `{parent, name}` or `{space, path, ensure}`.
#[derive(Debug, Deserialize, ToSchema)]
#[schema(as = FilesNewFolder)]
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
