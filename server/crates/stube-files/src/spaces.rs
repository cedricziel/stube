//! Spaces (files design D3): the caller's home space, created on first use, the shared
//! spaces it may view, and handed-over homes of former members.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::openapi::ToSchema;
use stube_sdk::openapi::openapi::Response as ApiResponse;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{CoreProblem, ModuleCtx, Principal, PrincipalKind, Problem, RouteSpec};
use uuid::Uuid;

use crate::describe::{answer, body, exchanged, schemas};
use crate::names::{Name, name_key};
use crate::scan::problem_response;
use crate::tree::lock_nodes;

/// The root folder of a home space carries this name; clients render "Home".
pub(crate) const HOME_ROOT: &str = "Home";

/// The name shown for a home nobody owns any more, when the hand-over did not set one.
const ORPHANED_HOME: &str = "Former member's home";

/// One space of the listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = FilesSpace)]
pub struct Space {
    /// The space id.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// Home, shared or a handed-over home.
    pub kind: SpaceKind,
    /// The display name; `null` for the caller's own home, which clients render "Home".
    #[schema(required)]
    pub name: Option<String>,
    /// The root folder's global ID, `stube:files:folder:<uuid>`.
    pub root: String,
    /// The space's change collection state, to pass to `GET /spaces/{id}/changes`.
    pub state: String,
    /// Who a shared space is for; left out for a home.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub audience: Option<Audience>,
    /// Whether the caller may change what the space holds. A folder inside it can still be
    /// shared with them for editing when this is `false`. Older servers leave it out.
    #[schema(required = false)]
    pub can_edit: bool,
}

/// What a space is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = FilesSpaceKind)]
#[serde(rename_all = "snake_case")]
pub enum SpaceKind {
    /// The caller's own home.
    Home,
    /// A household-wide shared space.
    Shared,
    /// The home of a member who left, handed to the household owners (D20).
    Orphaned,
}

/// Who a shared space gives access to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[schema(as = FilesSpaceAudience)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    /// Owners, admins and members; guests are excluded.
    Members,
    /// Everyone in the household, guests included.
    Everyone,
}

/// What a new shared space grants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[schema(as = FilesSpaceRole)]
#[serde(rename_all = "snake_case")]
pub enum SpaceRole {
    /// Read and write.
    Editor,
    /// Read only.
    Viewer,
}

impl SpaceRole {
    /// The relation the role becomes on the root.
    const fn relation(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::Viewer => "viewer",
        }
    }
}

impl Audience {
    /// The household userset relation the audience expands to.
    const fn userset(self) -> &'static str {
        match self {
            Self::Members => "edit",
            Self::Everyone => "view",
        }
    }
}

/// The body of `POST /spaces`.
#[derive(Debug, Deserialize, ToSchema)]
#[schema(as = FilesNewSpace)]
#[serde(deny_unknown_fields)]
pub struct NewSpace {
    /// The display name, unique per household by case-insensitive comparison.
    pub name: String,
    /// Who gets access.
    pub audience: Audience,
    /// What they may do.
    pub role: SpaceRole,
}

/// The body of `PATCH /spaces/{id}`.
#[derive(Debug, Deserialize, ToSchema)]
#[schema(as = FilesRenameSpace)]
#[serde(deny_unknown_fields)]
pub struct RenameSpace {
    /// The new display name.
    pub name: String,
}

/// The listing's body.
#[derive(Debug, Serialize, ToSchema)]
#[schema(as = FilesSpaces)]
pub struct SpacesBody {
    /// The caller's spaces.
    pub items: Vec<Space>,
}

/// The caller's spaces, creating their home space when it is missing (D3).
///
/// # Errors
///
/// `household-required` for a token bound to no household, `internal` on a database or
/// authorization failure.
pub async fn list(ctx: &ModuleCtx, principal: &Principal) -> Result<Vec<Space>, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let spaces = list_in(ctx, &mut tx, principal).await?;
    tx.commit().await?;
    Ok(spaces)
}

/// [`list`] in `tx`.
///
/// # Errors
///
/// As [`list`], but without opening its own transaction.
pub async fn list_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
) -> Result<Vec<Space>, Problem> {
    if principal.kind() == PrincipalKind::Link {
        // D12: `/spaces` refuses link principals; they are rooted at the linked node.
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    ensure_home(ctx, tx, principal).await?;
    let rows: Vec<SpaceRow> = sqlx::query_as(
        "SELECT id, kind, account_id, orphaned_from, name, root_id FROM m_files.spaces \
         WHERE household_id = core.current_household() \
           AND (kind = 'shared' OR orphaned_from IS NOT NULL OR account_id = $1) \
         ORDER BY created_at, id",
    )
    .bind(home_owner(principal))
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let visible = allowed_roots(ctx, tx, principal, "view", &rows).await?;
    let editable = allowed_roots(ctx, tx, principal, "edit", &rows).await?;
    let mut spaces = Vec::new();
    for ((id, kind, _account, orphaned, name, root), (shown, can_edit)) in
        rows.into_iter().zip(visible.into_iter().zip(editable))
    {
        if !shown {
            continue;
        }
        let (kind, name) = match (kind.as_str(), orphaned, name) {
            ("home", Some(_), name) => (SpaceKind::Orphaned, Some(orphaned_name(&name))),
            ("home", None, _) => (SpaceKind::Home, None),
            ("shared", _, name) => (SpaceKind::Shared, Some(name)),
            (other, _, _) => {
                return Err(Problem::internal(&UnknownKind(other.to_owned())));
            }
        };
        let audience = match kind {
            SpaceKind::Shared => audience_of(ctx, tx, root).await?,
            SpaceKind::Home | SpaceKind::Orphaned => None,
        };
        spaces.push(Space {
            id,
            kind,
            name,
            root: folder_id(root),
            state: state_of(ctx, tx, principal, root).await?,
            audience,
            can_edit,
        });
    }
    Ok(spaces)
}

/// `(id, kind, account_id, orphaned_from, name, root_id)`.
type SpaceRow = (Uuid, String, Option<Uuid>, Option<Uuid>, String, Uuid);

/// One flag per space row: whether `principal` holds `permission` on its root.
async fn allowed_roots(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    permission: &str,
    rows: &[SpaceRow],
) -> Result<Vec<bool>, Problem> {
    let objects: Vec<ObjectRef> = rows
        .iter()
        .map(|(_, _, _, _, _, root)| folder(*root))
        .collect();
    let authz = ctx.authz()?;
    let mut allowed = Vec::with_capacity(objects.len());
    for page in objects.chunks(stube_sdk::authz::MAX_BATCH) {
        allowed.extend(authz.check_batch(tx, principal, permission, page).await?);
    }
    Ok(allowed)
}

/// Whether `principal` may change what the space at `root` holds.
async fn can_edit(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    root: Uuid,
) -> Result<bool, Problem> {
    Ok(ctx
        .authz()?
        .check(tx, principal, "edit", &folder(root))
        .await?)
}

/// Who the shared space at `root` was made for, read from the grant on its root; the wider
/// one where both stand.
async fn audience_of(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    root: Uuid,
) -> Result<Option<Audience>, Problem> {
    let authz = ctx.authz()?;
    let household = tx.household().uuid();
    for audience in [Audience::Everyone, Audience::Members] {
        let subject =
            SubjectRef::new("core/household", household).with_relation(audience.userset());
        if authz.has_subject(tx, &folder(root), &subject).await? {
            return Ok(Some(audience));
        }
    }
    Ok(None)
}

/// The space's change collection state for `principal` (D11).
async fn state_of(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    root: Uuid,
) -> Result<String, Problem> {
    let state = crate::changes::service(ctx)?
        .state(tx, principal, &crate::changes::collection(root))
        .await?;
    Ok(state.as_str().to_owned())
}

/// Creates the caller's home space when it does not exist yet; one concurrent creator
/// wins the unique index and the others keep its row.
async fn ensure_home(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
) -> Result<(), Problem> {
    let Some(account) = home_owner(principal) else {
        return Ok(());
    };
    let (id, root) = (Uuid::now_v7(), Uuid::now_v7());
    let inserted: Option<(Uuid,)> = sqlx::query_as(
        "INSERT INTO m_files.spaces (household_id, id, kind, account_id, name, name_key, root_id, \
         created_by) VALUES (core.current_household(), $1, 'home', $2, '', '', $3, $2) \
         ON CONFLICT (household_id, account_id) WHERE kind = 'home' AND account_id IS NOT NULL \
         DO NOTHING RETURNING id",
    )
    .bind(id)
    .bind(account)
    .bind(root)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if inserted.is_none() {
        return Ok(());
    }
    insert_root(tx, root, id, HOME_ROOT, Some(account)).await?;
    ctx.authz()?
        .write(
            tx,
            principal,
            &[TupleWrite::permanent(TupleKey::new(
                folder(root),
                "owner",
                SubjectRef::new("core/account", account),
            ))],
            &[],
        )
        .await?;
    Ok(())
}

/// `POST /spaces`: creates a shared space (D3), for a holder of `household#manage`.
///
/// # Errors
///
/// `forbidden` without `core/household#manage`, `409 files:name-conflict` for a name
/// another shared space of the household holds, `validation` for a bad name.
pub async fn create(
    ctx: &ModuleCtx,
    principal: &Principal,
    request: NewSpace,
) -> Result<Space, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let space = create_in(ctx, &mut tx, principal, request).await?;
    tx.commit().await?;
    Ok(space)
}

/// [`create`] in `tx`.
///
/// # Errors
///
/// As [`create`].
pub async fn create_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    request: NewSpace,
) -> Result<Space, Problem> {
    manage(ctx, tx, principal).await?;
    let name = Name::parse(&request.name, "/name")?;
    let (id, root) = (Uuid::now_v7(), Uuid::now_v7());
    let account = principal.account_id().map(|a| a.uuid());
    sqlx::query(
        "INSERT INTO m_files.spaces (household_id, id, kind, name, name_key, root_id, created_by) \
         VALUES (core.current_household(), $1, 'shared', $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(name.as_str())
    .bind(name.key())
    .bind(root)
    .bind(account)
    .execute(tx.conn())
    .await
    .map_err(|e| unique_name(&e))?;
    insert_root(tx, root, id, name.as_str(), account).await?;
    let subject = SubjectRef::new("core/household", tx.household().uuid())
        .with_relation(request.audience.userset());
    ctx.authz()?
        .write(
            tx,
            principal,
            &[TupleWrite::permanent(TupleKey::new(
                folder(root),
                request.role.relation(),
                subject,
            ))],
            &[],
        )
        .await?;
    let state = state_of(ctx, tx, principal, root).await?;
    Ok(Space {
        id,
        kind: SpaceKind::Shared,
        name: Some(name.as_str().to_owned()),
        root: folder_id(root),
        state,
        audience: Some(request.audience),
        can_edit: can_edit(ctx, tx, principal, root).await?,
    })
}

/// `PATCH /spaces/{id}`: renames a shared space.
///
/// # Errors
///
/// `not-found` for a space the household does not have or that is not shared,
/// `forbidden` without `core/household#manage`, `409 files:name-conflict` for a taken
/// name, `validation` for a bad name.
pub async fn rename(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    request: RenameSpace,
) -> Result<Space, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    manage(ctx, &mut tx, principal).await?;
    let name = Name::parse(&request.name, "/name")?;
    lock_root(&mut tx, id).await?;
    // The update locks the row: a concurrent delete waits, and a space that is gone
    // answers 404 here instead of a 200 for a row nothing holds.
    let row: Option<(Uuid,)> = sqlx::query_as(
        "UPDATE m_files.spaces SET name = $2, name_key = $3 \
         WHERE household_id = core.current_household() AND id = $1 AND kind = 'shared' \
         RETURNING root_id",
    )
    .bind(id)
    .bind(name.as_str())
    .bind(name.key())
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| unique_name(&e))?;
    let Some((root,)) = row else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    // The root folder carries the space's name (WebDAV `displayname`, stat).
    sqlx::query(
        "UPDATE m_files.nodes SET name = $2, name_key = $3 \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(root)
    .bind(name.as_str())
    .bind(name.key())
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let state = state_of(ctx, &mut tx, principal, root).await?;
    let audience = audience_of(ctx, &mut tx, root).await?;
    let can_edit = can_edit(ctx, &mut tx, principal, root).await?;
    tx.commit().await?;
    Ok(Space {
        id,
        kind: SpaceKind::Shared,
        name: Some(name.as_str().to_owned()),
        root: folder_id(root),
        state,
        audience,
        can_edit,
    })
}

/// `DELETE /spaces/{id}`: deletes a shared space that holds nothing, live or trashed.
///
/// # Errors
///
/// `not-found` for an unknown or home space, `forbidden` without `manage`,
/// `409 files:space-not-empty` while any node is still in it.
pub async fn delete_space(ctx: &ModuleCtx, principal: &Principal, id: Uuid) -> Result<(), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    manage(ctx, &mut tx, principal).await?;
    lock_root(&mut tx, id).await?;
    let (_, root) = shared(&mut tx, id).await?;
    let occupied: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_files.nodes WHERE space_id = $1 AND id <> $2)",
    )
    .bind(id)
    .bind(root)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if occupied {
        return Err(Problem::module(
            "files",
            "space-not-empty",
            StatusCode::CONFLICT,
            "The space still holds folders or files",
        ));
    }
    ctx.authz()?
        .remove_object(&mut tx, principal, &folder(root))
        .await?;
    sqlx::query(
        "DELETE FROM m_files.nodes WHERE household_id = core.current_household() AND space_id = $1",
    )
    .bind(id)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    sqlx::query(
        "DELETE FROM m_files.spaces WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    Ok(())
}

/// Locks the root folder of shared space `id`, if there is one, before the space itself: who
/// creates a file in the folder holds the folder and then refers to the space.
async fn lock_root(tx: &mut HouseholdTx, id: Uuid) -> Result<(), Problem> {
    let root: Option<Uuid> = sqlx::query_scalar(
        "SELECT root_id FROM m_files.spaces \
         WHERE household_id = core.current_household() AND id = $1 AND kind = 'shared'",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    lock_nodes(tx, root.as_slice()).await.map(drop)
}

/// The name and root of shared space `id` in the transaction's household.
async fn shared(tx: &mut HouseholdTx, id: Uuid) -> Result<(String, Uuid), Problem> {
    let row: Option<(String, Uuid)> = sqlx::query_as(
        "SELECT name, root_id FROM m_files.spaces \
         WHERE household_id = core.current_household() AND id = $1 AND kind = 'shared' \
         FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    row.ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

/// Inserts the root folder of space `id`.
async fn insert_root(
    tx: &mut HouseholdTx,
    root: Uuid,
    id: Uuid,
    name: &str,
    account: Option<Uuid>,
) -> Result<(), Problem> {
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, name, name_key, origin, \
         created_by) VALUES (core.current_household(), $1, 'folder', $2, $3, $4, 'managed', $5)",
    )
    .bind(root)
    .bind(id)
    .bind(name)
    .bind(name_key(name))
    .bind(account)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// Requires `core/household#manage` in the transaction's household.
async fn manage(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
) -> Result<(), Problem> {
    let object = ObjectRef::new("core/household", tx.household().uuid());
    let allowed = ctx.authz()?.check(tx, principal, "manage", &object).await?;
    if allowed {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::Forbidden))
    }
}

/// The account that owns the caller's home, or `None` for principals that get no home
/// (D3: links and services).
pub(crate) fn home_owner(principal: &Principal) -> Option<Uuid> {
    match principal.kind() {
        PrincipalKind::User | PrincipalKind::Agent => principal.account_id().map(|a| a.uuid()),
        PrincipalKind::Link | PrincipalKind::Service => None,
    }
}

fn folder(id: Uuid) -> ObjectRef {
    ObjectRef::new("files/folder", id)
}

/// The root folder's global ID, as every node reference uses it.
fn folder_id(id: Uuid) -> String {
    crate::tree::global_id(crate::tree::Kind::Folder, id)
}

fn orphaned_name(name: &str) -> String {
    if name.is_empty() {
        ORPHANED_HOME.to_owned()
    } else {
        name.to_owned()
    }
}

/// Maps the shared-name unique index to `409 files:name-conflict`.
fn unique_name(error: &sqlx::Error) -> Problem {
    stube_sdk::database::note(error);
    let taken = error
        .as_database_error()
        .and_then(|e| e.constraint())
        .is_some_and(|c| c == "spaces_shared_name");
    if taken {
        Problem::module(
            "files",
            "name-conflict",
            StatusCode::CONFLICT,
            "A space with this name already exists",
        )
    } else {
        Problem::internal(error)
    }
}

/// A `kind` column value this code does not know.
#[derive(Debug, thiserror::Error)]
#[error("unknown space kind `{0}`")]
struct UnknownKind(String);

/// `GET /spaces`.
async fn list_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
) -> Result<Json<SpacesBody>, Problem> {
    let items = list(&ctx, &principal).await?;
    Ok(Json(SpacesBody { items }))
}

/// `POST /spaces`.
async fn create_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    body: Bytes,
) -> Result<Response, Problem> {
    let request: NewSpace = serde_json::from_slice(&body).map_err(|e| {
        Problem::validation([stube_sdk::problem::FieldError::new("", e.to_string())])
    })?;
    let space = create(&ctx, &principal, request).await?;
    Ok((StatusCode::CREATED, Json(space)).into_response())
}

/// `PATCH /spaces/{id}`.
async fn rename_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<Space>, Problem> {
    let request: RenameSpace = serde_json::from_slice(&body).map_err(|e| {
        Problem::validation([stube_sdk::problem::FieldError::new("", e.to_string())])
    })?;
    Ok(Json(rename(&ctx, &principal, id, request).await?))
}

/// `DELETE /spaces/{id}`.
async fn delete_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    delete_space(&ctx, &principal, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The space operations of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let op = |id: &str, description: &str| {
        OperationBuilder::new()
            .operation_id(Some(id))
            .tag("files")
            .description(Some(description))
    };
    let list = op(
        "listSpaces",
        "The caller's Home, made on first use, the shared spaces the caller may view, and the \
         homes of former members that were handed over.",
    )
    .response("200", answer::<SpacesBody>("The spaces"))
    .build();
    let create = op(
        "createSpace",
        "Makes a shared space, for a manager of the household.",
    )
    .request_body(Some(body::<NewSpace>()))
    .response("201", answer::<Space>("The new space"))
    .response("403", problem_response(NO_MANAGER))
    .response("409", problem_response(NAME_TAKEN))
    .build();
    let rename = op(
        "renameSpace",
        "Renames a shared space, for a manager of the household.",
    )
    .request_body(Some(body::<RenameSpace>()))
    .response("200", answer::<Space>("The renamed space"))
    .response("403", problem_response(NO_MANAGER))
    .response("404", problem_response(NO_SPACE))
    .response("409", problem_response(NAME_TAKEN))
    .build();
    let remove = op(
        "deleteSpace",
        "Removes an empty shared space, for a manager of the household.",
    )
    .response("204", ApiResponse::new("The space is gone"))
    .response("403", problem_response(NO_MANAGER))
    .response("404", problem_response(NO_SPACE))
    .response(
        "409",
        problem_response("`files:space-not-empty`: something is still in it, or in its trash"),
    )
    .build();
    vec![
        RouteSpec::new(1, Method::GET, "/spaces", get(list_route), list)
            .with_components(schemas::<SpacesBody>()),
        RouteSpec::new(1, Method::POST, "/spaces", post(create_route), create)
            .with_components(exchanged::<NewSpace, Space>()),
        RouteSpec::new(
            1,
            Method::PATCH,
            "/spaces/{id}",
            patch(rename_route),
            rename,
        )
        .with_components(exchanged::<RenameSpace, Space>()),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/spaces/{id}",
            delete(delete_route),
            remove,
        ),
    ]
}

const NO_MANAGER: &str = "The caller does not manage the household";
const NO_SPACE: &str = "No such space";
const NAME_TAKEN: &str = "`files:name-conflict`: another shared space has the name";

/// The caller's home root, created on first use; `None` for principals that get no home.
pub(crate) async fn home_root(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
) -> Result<Option<Uuid>, Problem> {
    ensure_home(ctx, tx, principal).await?;
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT root_id FROM m_files.spaces \
         WHERE household_id = core.current_household() AND kind = 'home' AND account_id = $1",
    )
    .bind(home_owner(principal))
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(row.map(|(root,)| root))
}

/// The caller's own Home space, created on first use; `None` for principals that get no home.
pub(crate) async fn home_space(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
) -> Result<Option<Uuid>, Problem> {
    let Some(root) = home_root(ctx, tx, principal).await? else {
        return Ok(None);
    };
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM m_files.spaces \
         WHERE household_id = core.current_household() AND kind = 'home' AND root_id = $1",
    )
    .bind(root)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(row.map(|(id,)| id))
}

/// The root of space `id` in the transaction's household.
pub(crate) async fn root_of(tx: &mut HouseholdTx, id: Uuid) -> Result<Uuid, Problem> {
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT root_id FROM m_files.spaces \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    row.map(|(root,)| root)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_and_audiences_map_to_relations() {
        assert_eq!(SpaceRole::Editor.relation(), "editor");
        assert_eq!(SpaceRole::Viewer.relation(), "viewer");
        assert_eq!(Audience::Members.userset(), "edit");
        assert_eq!(Audience::Everyone.userset(), "view");
    }

    #[test]
    fn an_orphaned_home_without_a_name_still_has_one() {
        assert_eq!(orphaned_name(""), ORPHANED_HOME);
        assert_eq!(orphaned_name("Home of Ada"), "Home of Ada");
    }
}
