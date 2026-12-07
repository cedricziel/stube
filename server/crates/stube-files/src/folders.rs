//! Folder listing (files task 7.1, design D5 and D27): live children the caller may view,
//! sorted, with sealed cursors.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    CoreProblem, HouseholdTx, ModuleCtx, Page, PageRequest, Problem, RouteSpec, TxScope,
    query_fingerprint,
};
use uuid::Uuid;

use crate::items::{NODE_COLUMNS, NodeItem, NodeRow};
use crate::tree::{AuthzView, Chain, Kind, ViewCheck};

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
    let page = children_in(ctx, &mut tx, principal, id, &query).await?;
    tx.commit().await?;
    Ok(page)
}

/// [`children`] in `tx`.
///
/// # Errors
///
/// As [`children`].
pub async fn children_in(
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
    let items = rows
        .into_iter()
        .zip(visible)
        .filter(|(_, shown)| *shown)
        .map(|(row, _)| NodeItem::from_row(row))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Page { items, next_cursor })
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

/// `GET /folders/{id}/children`.
async fn children_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    Query(query): Query<ChildrenQuery>,
) -> Result<Json<Page<NodeItem>>, Problem> {
    Ok(Json(children(&ctx, &principal, id, query).await?))
}

/// The folder routes of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let op = OperationBuilder::new()
        .operation_id(Some("listFolderChildren"))
        .tag("files")
        .build();
    vec![RouteSpec::new(
        1,
        Method::GET,
        "/folders/{id}/children",
        get(children_route),
        op,
    )]
}
