//! Shares over REST (authorization tasks 10.1 and 10.2, design D12): grant a share
//! role on an object, list an object's shares or the shares naming the caller, and
//! revoke one.
//!
//! A share is a tuple whose relation is a share role the object's type declares; its
//! id is the tuple id. Creating one resolves the object through its module's
//! `ObjectResolver`, requires `share` and the permission the role implies, validates
//! the subject against the household, and replaces any other share role for the same
//! subject while keeping the share id.

use crate::declines::not_left;
use std::collections::{BTreeMap, BTreeSet};

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, patch, post};
use serde::{Deserialize, Serialize};
use stube_sdk::authz::{AuthzError, ObjectRef, SubjectRef, TupleKey};
use stube_sdk::http::{HouseholdPrincipal, Json as Body};
use stube_sdk::mcp::ToolReplay;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required};
use stube_sdk::page::query_fingerprint;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    AccountId, BoxFuture, CoreProblem, ETag, FieldError, GlobalId, HouseholdId, IfMatch, ModuleCtx,
    PageRequest, Principal, PrincipalKind, Problem, RouteMeta, RouteSpec, ScopeLevel, TxScope,
};
use uuid::Uuid;

use crate::engine::Engine;
use crate::events;
use crate::http::Api;
use crate::write;

mod leave;
mod update;

pub use leave::leave;
pub(crate) use update::update_role;
pub use update::{Expiry, RoleChange, ShareUpdate, update};

/// The operation share cursors are sealed for (R30).
const SHARES_OP: &str = "authz.shares";

/// The most objects one listing asks for: a page of rows.
const MAX_OBJECTS: usize = 100;

/// Resolves the objects a share names, through the module that owns them. The core
/// fills this with its resolver service; without it the share routes answer
/// `not-ready`.
pub trait ShareObjects: Send + Sync {
    /// The summaries of `ids` that `principal` may view, in any order.
    fn resolve<'a>(
        &'a self,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<stube_sdk::ObjectSummary>, Problem>>;
}

/// The body of `POST /shares`.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ShareRequest {
    /// The object, as a global ID: `stube:files:folder:<uuid>`.
    pub object: String,
    /// The subject: an account, `stube:core:group:<uuid>`, or
    /// `stube:core:household:<uuid>` with `audience`.
    pub subject: String,
    /// For a household subject: `members` or `everyone`.
    #[serde(default)]
    pub audience: Option<Audience>,
    /// The share role the object's type declares, e.g. `viewer` or `editor`.
    pub role: String,
    /// When the share ends; absent makes it permanent.
    #[serde(default)]
    pub expires_at: Option<String>,
}

/// Which roles a household audience covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    /// Owner, admin and member; guests stay out.
    Members,
    /// Every role, guests included.
    Everyone,
}

/// One resolved object, as listings show it.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct ObjectDto {
    /// The object's global ID.
    pub id: String,
    /// Its object type.
    #[serde(rename = "type")]
    pub type_name: String,
    /// The title to show.
    pub title: String,
    /// A secondary line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// An icon name.
    pub icon: String,
    /// The media type, when the object has content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// When the object last changed, RFC 3339.
    pub updated_at: String,
    /// The client route that opens it.
    pub deep_link: String,
    /// The absolute web URL, when one exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web_url: Option<String>,
}

/// One share.
#[derive(Debug, Deserialize, Serialize, utoipa::ToSchema)]
pub struct ShareItem {
    /// The share id, `stube:core:share:<tuple uuid>`.
    pub id: String,
    /// The version of the share, to send as `If-Match` with a change. A server without it
    /// has no `PATCH /shares/{id}`.
    #[schema(required = false)]
    pub etag: String,
    /// The shared object.
    pub object: ObjectDto,
    /// The subject's global ID.
    pub subject: String,
    /// The household audience, for a household subject.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audience: Option<Audience>,
    /// The share role, e.g. `viewer`.
    pub role: String,
    /// When the share ends, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// When the share was created, RFC 3339.
    pub created_at: String,
    /// The account that created it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
}

/// One page of shares.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct SharesPage {
    /// The shares.
    pub items: Vec<ShareItem>,
    /// The cursor of the next page; null on the last page.
    pub next_cursor: Option<String>,
}

/// The query of `GET /shares`.
#[derive(Debug, Default, Deserialize)]
pub struct ShareQuery {
    /// The object whose shares to list; needs `share` on it.
    pub object: Option<String>,
    /// Several objects at once, as comma-separated global IDs, at most 100. One
    /// without `share` is left out, like one that does not exist.
    pub objects: Option<String>,
    /// `me`: the shares naming the caller.
    pub subject: Option<String>,
    /// The `next_cursor` of the previous page.
    #[serde(flatten)]
    pub page: PageRequest,
}

/// A share's subject, validated against the household.
#[derive(Debug, Clone)]
enum ShareSubject {
    Account(AccountId),
    Group(Uuid),
    Household { audience: Audience },
}

impl ShareSubject {
    fn as_ref(&self, household: HouseholdId) -> SubjectRef {
        match self {
            Self::Account(account) => SubjectRef::new("core/account", account.uuid()),
            Self::Group(id) => SubjectRef::new("core/group", *id).with_relation("member"),
            Self::Household { audience } => {
                let relation = match audience {
                    Audience::Members => "edit",
                    Audience::Everyone => "view",
                };
                SubjectRef::new("core/household", household.uuid()).with_relation(relation)
            }
        }
    }

    fn audience(&self) -> Option<Audience> {
        match self {
            Self::Household { audience } => Some(*audience),
            _ => None,
        }
    }
}

/// `POST /shares`: grants a share role on an object.
///
/// # Errors
///
/// `forbidden` for a share-link principal, or without `share` or the permission the
/// role implies; `not-found` for an object the caller cannot see or resolve;
/// `validation` for a malformed object, subject, role or expiry; and `internal` when
/// the database fails.
pub async fn create(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    request: &ShareRequest,
) -> Result<ShareItem, Problem> {
    create_grant(ctx, api, principal, request, None).await
}

pub(crate) async fn create_grant(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    request: &ShareRequest,
    replay: Option<&ToolReplay>,
) -> Result<ShareItem, Problem> {
    refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let object = parse_object(&request.object)?;
    let scope = TxScope::from_principal(principal)?;
    if replay.is_some() {
        let known = ToolType::of(&object).ok_or_else(subject_invalid)?;
        let subject = parse_subject_with_audience(&request.subject, household, request.audience)?;
        if !known.takes(&subject)
            || !matches!(request.role.as_str(), "viewer" | "editor")
            || request.expires_at.is_some()
        {
            return Err(subject_invalid());
        }
        // Check before resolving even a missing object. Release the connection
        // while the module resolver runs, then lock live approval through commit.
        let mut tx = ctx.begin(&scope).await?;
        crate::links::require_share_write(tx.conn(), household, principal, &object, "core_share")
            .await?;
        tx.rollback().await?;
    }
    let summary = resolve_for_share(ctx, api, principal, household, &object).await?;
    let subject = parse_subject_with_audience(&request.subject, household, request.audience)?;
    let expires_at = parse_expiry(request.expires_at.as_deref())?;
    let role = member_role(api.engine(), &object, &request.role)?;
    let mut tx = ctx.begin(&scope).await?;
    if replay.is_some() {
        write::lock_household(tx.conn(), household).await?;
        crate::links::require_share_write(tx.conn(), household, principal, &object, "core_share")
            .await?;
    }
    guard_object_writes(&mut tx, &object);
    require_share(&mut tx, api, principal, &object).await?;
    if !api
        .engine()
        .check(&mut tx, principal, &role.implies, &object)
        .await?
    {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    validate_subject(&mut tx, household, &subject).await?;
    if let Some(ToolReplay::Stored(value)) = replay {
        tx.commit().await?;
        return serde_json::from_value(value.clone()).map_err(|error| Problem::internal(&error));
    }
    // Only this transaction knows who could view before the share.
    let viewers_before = viewers(api.engine(), &mut tx, &object).await?;
    let written = write::replace_share(
        &mut tx,
        api.engine().schema(),
        principal,
        &object,
        &subject.as_ref(household),
        &role.relation,
        expires_at,
    )
    .await?;
    if replay.is_some() && written.replaced {
        // REST permits replacement. Roll back the entire attempted change for MCP.
        tx.rollback().await?;
        return Err(Problem::core(CoreProblem::Conflict));
    }
    let created_by = principal.account_id();
    let version = update::etag(
        written.id,
        &role.relation,
        subject.as_ref(household).relation.as_deref(),
        expires_at,
    );
    let dto = ShareItem {
        id: share_id(written.id),
        etag: quoted(&version),
        object: ObjectDto::from(summary),
        subject: request.subject.clone(),
        audience: subject.audience(),
        role: role.relation.clone(),
        expires_at: format_optional(expires_at)?,
        created_at: format_time(OffsetDateTime::now_utc())?,
        created_by: created_by
            .map(|account| ObjectRef::new("core/account", account.uuid()).to_string()),
    };
    if written.changed {
        let before = (!written.replaced).then_some(&viewers_before);
        announce(api, &mut tx, &object, &dto, written.id, before).await?;
    }
    if let Some(replay) = replay {
        let value = serde_json::to_value(&dto).map_err(|error| Problem::internal(&error))?;
        replay.complete(&mut tx, &value).await?;
    }
    tx.commit().await?;
    Ok(dto)
}

/// Publishes a written share: as created, with its new viewers, given who could view
/// `before` it, and as updated without.
async fn announce(
    api: &Api,
    tx: &mut HouseholdTx,
    object: &ObjectRef,
    dto: &ShareItem,
    id: Uuid,
    before: Option<&BTreeSet<Uuid>>,
) -> Result<(), Problem> {
    let (type_, newly_viewing) = match before {
        None => (events::SHARE_UPDATED, None),
        Some(before) => {
            let after = viewers(api.engine(), tx, object).await?;
            let gained = after
                .difference(before)
                .map(|account| ObjectRef::new("core/account", *account).to_string())
                .collect();
            (events::SHARE_CREATED, Some(gained))
        }
    };
    let share = events::Share {
        object: object.to_string(),
        subject: dto.subject.clone(),
        audience: dto.audience,
        role: dto.role.clone(),
        expires_at: dto.expires_at.clone(),
        actor: before.and(dto.created_by.clone()),
        newly_viewing,
    };
    events::publish(api.events(), tx, type_, id, &share).await
}

/// The accounts that can view `object` now; none for a type without `view`.
async fn viewers(
    engine: &Engine,
    tx: &mut HouseholdTx,
    object: &ObjectRef,
) -> Result<BTreeSet<Uuid>, Problem> {
    let subjects = match engine.list_subjects(tx, object, "view").await {
        Ok(subjects) => subjects,
        Err(AuthzError::Undeclared { .. }) => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    Ok(subjects
        .into_iter()
        .filter(|subject| subject.type_name == "core/account")
        .map(|subject| subject.id)
        .collect())
}

async fn resolve_for_share(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    household: HouseholdId,
    object: &ObjectRef,
) -> Result<stube_sdk::ObjectSummary, Problem> {
    if !module_enabled(ctx, household, object).await? {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let global = GlobalId::try_from(object).map_err(|_| Problem::core(CoreProblem::NotFound))?;
    let summaries = api
        .objects()?
        .resolve(principal, std::slice::from_ref(&global))
        .await?;
    summaries
        .into_iter()
        .find(|summary| summary.id == global)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

/// `GET /shares`: the shares of `object`, of each of `objects` the caller may share, or
/// with `subject=me` the shares naming the caller.
///
/// # Errors
///
/// `forbidden` for a share-link principal or without `share` on the object;
/// `not-found` for an object the caller cannot see; `validation` for a malformed
/// object or cursor, or more than 100 objects; and `internal` when the database fails.
pub async fn list(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    query: &ShareQuery,
) -> Result<SharesPage, Problem> {
    refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let fingerprint = query_fingerprint(&(&query.object, &query.objects, &query.subject))?;
    let after = query
        .page
        .cursor
        .as_deref()
        .map(|cursor| {
            let keyset = ctx
                .cursors()
                .open(principal, SHARES_OP, fingerprint, cursor)?;
            keyset["after"]
                .as_str()
                .and_then(|after| Uuid::parse_str(after).ok())
                .ok_or_else(invalid_cursor)
        })
        .transpose()?;
    let limit = usize::try_from(query.page.limit()).unwrap_or(usize::MAX);
    let scope = TxScope::from_principal(principal)?;
    // Asked first: a miss of its cache takes a connection of its own.
    let modules = enabled_modules(ctx, household).await?;
    let mut tx = ctx.begin(&scope).await?;
    let rows = match (&query.object, &query.objects, query.subject.as_deref()) {
        (Some(object), None, None) => {
            let object = parse_object(object)?;
            if principal.kind() == PrincipalKind::Agent {
                require_tool_read(&mut tx, household, principal, &object).await?;
            }
            if !is_on(&modules, &object) {
                return Err(Problem::core(CoreProblem::NotFound));
            }
            api.engine()
                .access(&mut tx, principal, "share", &object)
                .await?
                .require()?;
            let roles = share_relations(api.engine(), &object);
            shares_of_object(&mut tx, household, &object, &roles, after, limit).await?
        }
        (None, Some(raw), None) => {
            let asked = parse_objects(raw)?;
            let mine = shareable(api, &mut tx, principal, &modules, asked).await?;
            shares_of_objects(&mut tx, api.engine(), household, &mine, after, limit).await?
        }
        (None, None, Some("me")) => {
            let subjects = crate::engine::expand(&mut tx, principal).await?;
            let pairs = share_pairs(api.engine());
            shares_for_me(
                &mut tx, household, &subjects, &pairs, &modules, after, limit,
            )
            .await?
        }
        _ => {
            return Err(Problem::validation([FieldError::new(
                "",
                "name `object`, `objects` or `subject=me`",
            )]));
        }
    };
    tx.commit().await?;
    let (rows, more) = rows;
    // Of many objects, a whole page may resolve to nothing; the cursor comes from the rows.
    let last_row = query
        .objects
        .is_some()
        .then(|| rows.last().map(|row| row.id))
        .flatten();
    let summaries = resolve_objects(api, principal, &rows).await?;
    let mut items = Vec::new();
    for row in rows {
        if let Some(item) = share_item(row, &summaries) {
            items.push(item?);
        }
    }
    let next_cursor = if more {
        match last_row {
            Some(id) => Some(cursor_after(ctx, principal, fingerprint, id)?),
            None => items_cursor(ctx, principal, fingerprint, items.last())?,
        }
    } else {
        None
    };
    Ok(SharesPage { items, next_cursor })
}

/// What the core's tools can share. Everything else is shared only over REST.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolType {
    /// With one account.
    Accounts,
    /// With one account or all members but guests.
    AccountsAndMembers,
}

impl ToolType {
    fn of(object: &ObjectRef) -> Option<Self> {
        match object.type_name.as_str() {
            "files/file" | "files/folder" => Some(Self::Accounts),
            "calendar/added" | "contacts/added" | "tasks/added" => Some(Self::AccountsAndMembers),
            _ => None,
        }
    }

    fn takes(self, subject: &ShareSubject) -> bool {
        match subject {
            ShareSubject::Account(_) => true,
            ShareSubject::Household {
                audience: Audience::Members,
            } => self == Self::AccountsAndMembers,
            ShareSubject::Household { .. } | ShareSubject::Group(_) => false,
        }
    }
}

/// The grant named by an MCP confirmation.
#[derive(Debug, Deserialize)]
pub struct DirectGrant {
    pub(crate) id: String,
    object: GlobalId,
    subject: String,
    #[serde(default)]
    audience: Option<Audience>,
    role: String,
    etag: String,
}

impl DirectGrant {
    /// Who has the grant, if the tools can share the object with them.
    fn subject(&self, household: HouseholdId) -> Result<ShareSubject, Problem> {
        let subject = parse_subject_with_audience(&self.subject, household, self.audience)?;
        ToolType::of(&ObjectRef::from(&self.object))
            .is_some_and(|known| known.takes(&subject))
            .then_some(subject)
            .ok_or_else(subject_invalid)
    }

    fn check(&self, row: &ShareRow, household: HouseholdId) -> Result<(), Problem> {
        let key = row.key();
        if key.object != ObjectRef::from(&self.object)
            || key.subject != self.subject(household)?.as_ref(household)
        {
            return Err(Problem::core(CoreProblem::NotFound));
        }
        if self.role != row.relation || self.etag != quoted(&row.etag()) {
            return Err(Problem::core(CoreProblem::PreconditionFailed));
        }
        Ok(())
    }
}

/// `DELETE /shares/{id}`: revokes a share.
///
/// # Errors
///
/// `not-found` for an id that is not a share of an object the caller may see;
/// `forbidden` without `share` on the object (unless the caller is the direct
/// subject); and `internal` when the database fails.
pub async fn revoke(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    id: &str,
) -> Result<(), Problem> {
    revoke_grant(ctx, api, principal, id, None)
        .await
        .map(|_| ())
}

pub(crate) async fn revoke_grant(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    id: &str,
    confirmed: Option<(&DirectGrant, &ToolReplay)>,
) -> Result<serde_json::Value, Problem> {
    refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let tuple = parse_share_id(id).ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let scope = TxScope::from_principal(principal)?;
    // Asked first: a miss of its cache takes a connection of its own.
    let modules = match confirmed {
        Some(_) => enabled_modules(ctx, household).await?,
        None => Vec::new(),
    };
    let mut tx = ctx.begin(&scope).await?;
    // Read under the lock: the tuple is removed by its role, which must be the one it has.
    write::lock_household(tx.conn(), household).await?;
    let missing = || Problem::core(CoreProblem::NotFound);
    // The confirmed object survives deletion in the replay-bound arguments.
    if let Some((grant, replay)) = confirmed {
        let object = ObjectRef::from(&grant.object);
        crate::links::require_share_write(tx.conn(), household, principal, &object, "core_unshare")
            .await?;
        if ToolType::of(&object).is_none() || !is_on(&modules, &object) {
            return Err(missing());
        }
        guard_object_writes(&mut tx, &object);
        require_share(&mut tx, api, principal, &object).await?;
        if let ToolReplay::Stored(value) = replay {
            tx.commit().await?;
            return Ok(value.clone());
        }
    }
    let row = update::stored(&mut tx, api, household, tuple).await?;
    let object = ObjectRef::new(row.object_type.clone(), row.object_id);
    let account = row.subject_type == "core/account" && row.subject_relation.is_none();
    if let Some((grant, _)) = confirmed {
        grant.check(&row, household)?;
    } else if !account || principal.account_id().map(|a| a.uuid()) != Some(row.subject_id) {
        require_share(&mut tx, api, principal, &object).await?;
    }
    let key = row.key();
    let removed = write::write(
        &mut tx,
        api.engine().schema(),
        principal,
        &[],
        std::slice::from_ref(&key),
    )
    .await?;
    // A revocation that another one beat to the row removed nothing.
    if !removed.relations.is_empty() {
        let share = events::Share {
            object: object.to_string(),
            audience: audience(&row),
            subject: ObjectRef::new(row.subject_type, row.subject_id).to_string(),
            role: row.relation,
            expires_at: format_optional(row.expires_at)?,
            actor: None,
            newly_viewing: None,
        };
        events::publish(api.events(), &mut tx, events::SHARE_DELETED, tuple, &share).await?;
    }
    let mut result = serde_json::Value::Null;
    if let Some((grant, replay)) = confirmed {
        result = serde_json::json!({"revoked": true});
        // What is left differs between the members, so only one account gets an answer.
        if let ShareSubject::Account(account) = grant.subject(household)? {
            let objects = std::slice::from_ref(&object);
            for (permission, field) in [
                ("view", "can_view_at_revocation"),
                ("edit", "can_edit_at_revocation"),
            ] {
                let left = api
                    .engine()
                    .check_batch_as(&mut tx, account, permission, objects)
                    .await?;
                result[field] = left[0].into();
            }
        }
        replay.complete(&mut tx, &result).await?;
    }
    tx.commit().await?;
    Ok(result)
}

async fn require_share(
    tx: &mut HouseholdTx,
    api: &Api,
    principal: &Principal,
    object: &ObjectRef,
) -> Result<(), Problem> {
    api.engine()
        .access(tx, principal, "share", object)
        .await?
        .require()
}

// The core tool snapshot alone cannot authorize reading a module with an old token.
async fn require_tool_read(
    tx: &mut HouseholdTx,
    household: HouseholdId,
    principal: &Principal,
    object: &ObjectRef,
) -> Result<(), Problem> {
    let forbidden = || Problem::core(CoreProblem::Forbidden);
    let (module, _) = object.type_name.split_once('/').ok_or_else(forbidden)?;
    let either = [format!("{module}:read"), format!("{module}:write")];
    if ToolType::of(object).is_none() || !either.iter().any(|scope| principal.scopes().has(scope)) {
        return Err(forbidden());
    }
    sqlx::query(
        "SELECT 1 FROM core.mcp_approvals
        WHERE household_id = $1 AND account_id = $2 AND client_id = $3
        AND revoked_at IS NULL AND 'core_list_shares' = ANY(tool_snapshot)
        AND scopes && ARRAY['core:read','core:write'] AND scopes && $4",
    )
    .bind(household)
    .bind(principal.account_id().ok_or_else(forbidden)?.uuid())
    .bind(principal.client_id().ok_or_else(forbidden)?.as_str())
    .bind(either.as_slice())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(forbidden)?;
    Ok(())
}

/// The rows of one object's shares.
async fn shares_of_object(
    tx: &mut HouseholdTx,
    household: HouseholdId,
    object: &ObjectRef,
    roles: &[String],
    after: Option<Uuid>,
    limit: usize,
) -> Result<(Vec<ShareRow>, bool), Problem> {
    let mut rows: Vec<ShareRow> = sqlx::query_as(
        "SELECT id, object_type, object_id, relation, subject_type, subject_id, \
                subject_relation, expires_at, created_by, created_at \
           FROM core.authz_tuples \
          WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
            AND relation = ANY($4) AND subject_type <> 'core/link' \
            AND ($5::uuid IS NULL OR id > $5) \
          ORDER BY id LIMIT $6",
    )
    .bind(household)
    .bind(&object.type_name)
    .bind(object.id)
    .bind(roles)
    .bind(after)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX) + 1)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    Ok((rows, more))
}

/// The `objects` parameter: comma-separated global IDs.
pub(crate) fn parse_objects(raw: &str) -> Result<Vec<ObjectRef>, Problem> {
    let invalid = |message: String| Problem::validation([FieldError::new("/objects", message)]);
    if raw.split(',').count() > MAX_OBJECTS {
        return Err(invalid(format!("name at most {MAX_OBJECTS} objects")));
    }
    raw.split(',')
        .map(|one| {
            one.parse().map_err(|_| {
                invalid(
                    "each object must be a global ID such as `stube:files:folder:<uuid>`".into(),
                )
            })
        })
        .collect()
}

/// Of `asked`, the objects whose shares the caller may list, as for one object. The rest
/// are dropped without a word, so that nothing tells them from objects that do not exist.
pub(crate) async fn shareable(
    api: &Api,
    tx: &mut HouseholdTx,
    principal: &Principal,
    modules: &[String],
    asked: Vec<ObjectRef>,
) -> Result<Vec<ObjectRef>, Problem> {
    let candidates: Vec<ObjectRef> = asked
        .into_iter()
        .filter(|object| {
            object
                .type_name
                .split_once('/')
                .is_some_and(|(module, _)| modules.iter().any(|one| one == module))
                && !share_relations(api.engine(), object).is_empty()
        })
        .collect();
    let granted = api
        .engine()
        .check_batch(tx, principal, "share", &candidates)
        .await?;
    Ok(candidates
        .into_iter()
        .zip(granted)
        .filter_map(|(object, granted)| granted.then_some(object))
        .collect())
}

/// [`shares_of_object`] for many, in one query.
async fn shares_of_objects(
    tx: &mut HouseholdTx,
    engine: &Engine,
    household: HouseholdId,
    objects: &[ObjectRef],
    after: Option<Uuid>,
    limit: usize,
) -> Result<(Vec<ShareRow>, bool), Problem> {
    let (mut types, mut ids, mut relations) = (Vec::new(), Vec::new(), Vec::new());
    for object in objects {
        for relation in share_relations(engine, object) {
            types.push(object.type_name.clone());
            ids.push(object.id);
            relations.push(relation);
        }
    }
    let mut rows: Vec<ShareRow> = sqlx::query_as(
        "SELECT id, object_type, object_id, relation, subject_type, subject_id, \
                subject_relation, expires_at, created_by, created_at \
           FROM core.authz_tuples \
          WHERE household_id = $1 \
            AND (object_type, object_id, relation) IN \
                (SELECT * FROM unnest($2::text[], $3::uuid[], $4::text[])) \
            AND subject_type <> 'core/link' \
            AND ($5::uuid IS NULL OR id > $5) \
          ORDER BY id LIMIT $6",
    )
    .bind(household)
    .bind(types)
    .bind(ids)
    .bind(relations)
    .bind(after)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX) + 1)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    Ok((rows, more))
}

/// The share-role tuples naming `subjects`.
async fn shares_for_me(
    tx: &mut HouseholdTx,
    household: HouseholdId,
    subjects: &crate::engine::SubjectSet,
    pairs: &(Vec<String>, Vec<String>),
    enabled: &[String],
    after: Option<Uuid>,
    limit: usize,
) -> Result<(Vec<ShareRow>, bool), Problem> {
    let (types, ids, relations) = subjects.columns();
    let mut rows: Vec<ShareRow> = sqlx::query_as(concat!(
        "SELECT id, object_type, object_id, relation, subject_type, subject_id, \
                subject_relation, expires_at, created_by, created_at \
           FROM core.authz_tuples \
          WHERE household_id = $1 \
            AND (object_type, relation) IN (SELECT * FROM unnest($2::text[], $3::text[])) \
            AND split_part(object_type, '/', 1) = ANY($4::text[]) \
            AND subject_type <> 'core/link' \
            AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
                (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[]))",
        not_left!("$6"),
        "AND ($8::uuid IS NULL OR id > $8) \
          ORDER BY id LIMIT $9"
    ))
    .bind(household)
    .bind(&pairs.0)
    .bind(&pairs.1)
    .bind(enabled)
    .bind(types)
    .bind(ids)
    .bind(relations)
    .bind(after)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX) + 1)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    Ok((rows, more))
}

/// One stored share tuple.
#[derive(Debug, sqlx::FromRow)]
struct ShareRow {
    id: Uuid,
    object_type: String,
    object_id: Uuid,
    relation: String,
    subject_type: String,
    subject_id: Uuid,
    subject_relation: Option<String>,
    expires_at: Option<OffsetDateTime>,
    created_by: Option<Uuid>,
    created_at: OffsetDateTime,
}

impl ShareRow {
    fn key(&self) -> TupleKey {
        TupleKey::new(
            ObjectRef::new(self.object_type.clone(), self.object_id),
            self.relation.clone(),
            SubjectRef {
                type_name: self.subject_type.clone(),
                id: self.subject_id,
                relation: self.subject_relation.clone(),
            },
        )
    }
}

/// Turns a row into its share item, if its object still resolves.
fn share_item(
    row: ShareRow,
    summaries: &BTreeMap<GlobalId, stube_sdk::ObjectSummary>,
) -> Option<Result<ShareItem, Problem>> {
    let (module, ty) = row.object_type.split_once('/')?;
    let global = GlobalId::from_parts(module, ty, row.object_id).ok()?;
    let summary = summaries.get(&global)?;
    Some((|| {
        let audience = audience(&row);
        Ok(ShareItem {
            id: share_id(row.id),
            etag: quoted(&row.etag()),
            object: ObjectDto::from(summary.clone()),
            subject: ObjectRef::new(row.subject_type, row.subject_id).to_string(),
            audience,
            role: row.relation,
            expires_at: format_optional(row.expires_at)?,
            created_at: format_time(row.created_at)?,
            created_by: row
                .created_by
                .map(|account| ObjectRef::new("core/account", account).to_string()),
        })
    })())
}

/// The household audience a share row names, if it names one.
fn audience(row: &ShareRow) -> Option<Audience> {
    match (row.subject_type.as_str(), row.subject_relation.as_deref()) {
        ("core/household", Some("edit")) => Some(Audience::Members),
        ("core/household", Some("view")) => Some(Audience::Everyone),
        _ => None,
    }
}

/// The summaries of the rows' objects, by global id.
async fn resolve_objects(
    api: &Api,
    principal: &Principal,
    rows: &[ShareRow],
) -> Result<BTreeMap<GlobalId, stube_sdk::ObjectSummary>, Problem> {
    let ids: Vec<GlobalId> = rows
        .iter()
        .filter_map(|row| {
            let (module, ty) = row.object_type.split_once('/')?;
            GlobalId::from_parts(module, ty, row.object_id).ok()
        })
        .collect();
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let unique: BTreeSet<GlobalId> = ids.iter().cloned().collect();
    let ids: Vec<GlobalId> = unique.into_iter().collect();
    let summaries = api.objects()?.resolve(principal, &ids).await?;
    Ok(summaries
        .into_iter()
        .map(|summary| (summary.id.clone(), summary))
        .collect())
}

/// The cursor after the last item's row.
fn items_cursor(
    ctx: &ModuleCtx,
    principal: &Principal,
    fingerprint: [u8; 32],
    last: Option<&ShareItem>,
) -> Result<Option<String>, Problem> {
    let Some(last) = last else {
        return Ok(None);
    };
    let id = last
        .id
        .rsplit(':')
        .next()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_cursor)?;
    cursor_after(ctx, principal, fingerprint, id).map(Some)
}

/// The sealed cursor that starts after the share row `id`.
fn cursor_after(
    ctx: &ModuleCtx,
    principal: &Principal,
    fingerprint: [u8; 32],
    id: Uuid,
) -> Result<String, Problem> {
    ctx.cursors().seal(
        principal,
        SHARES_OP,
        fingerprint,
        &serde_json::json!({ "after": id.hyphenated().to_string() }),
    )
}

/// The share-role relations of the object's type.
fn share_relations(engine: &Engine, object: &ObjectRef) -> Vec<String> {
    engine.schema().get(&object.type_name).map_or_default(|ty| {
        ty.def()
            .share_roles
            .iter()
            .map(|role| role.relation.clone())
            .collect()
    })
}

/// Every `(object type, share relation)` pair the schema declares.
fn share_pairs(engine: &Engine) -> (Vec<String>, Vec<String>) {
    let mut types = Vec::new();
    let mut relations = Vec::new();
    for ty in engine.schema().types() {
        for role in &ty.def().share_roles {
            types.push(ty.name().to_owned());
            relations.push(role.relation.clone());
        }
    }
    (types, relations)
}

/// Whether `relation` is a share role of the object's type.
fn is_share(engine: &Engine, object: &ObjectRef, relation: &str) -> bool {
    engine.schema().get(&object.type_name).is_some_and(|ty| {
        ty.def()
            .share_roles
            .iter()
            .any(|role| role.relation == relation)
    })
}

fn member_role<'a>(
    engine: &'a Engine,
    object: &ObjectRef,
    name: &str,
) -> Result<&'a stube_sdk::authz::ShareRole, Problem> {
    let role = share_role(engine, object, name)?;
    if role.implies == "submit" || role.link_only {
        return Err(Problem::validation([FieldError::new(
            "/role",
            "this role is for links only",
        )]));
    }
    Ok(role)
}

/// The declared share role `name` of the object's type.
pub(crate) fn share_role<'a>(
    engine: &'a Engine,
    object: &ObjectRef,
    name: &str,
) -> Result<&'a stube_sdk::authz::ShareRole, Problem> {
    engine
        .schema()
        .get(&object.type_name)
        .and_then(|ty| {
            ty.def()
                .share_roles
                .iter()
                .find(|role| role.relation == name)
        })
        .ok_or_else(|| {
            Problem::validation([FieldError::new(
                "/role",
                "the object's type declares no such share role",
            )])
        })
}

/// The subject with its audience, once `audience` is known.
fn parse_subject_with_audience(
    raw: &str,
    household: HouseholdId,
    audience: Option<Audience>,
) -> Result<ShareSubject, Problem> {
    let id = raw.parse::<GlobalId>().map_err(|_| subject_invalid())?;
    match (id.module(), id.type_name()) {
        ("core", "account") if audience.is_none() => AccountId::from_uuid(id.uuid())
            .map(ShareSubject::Account)
            .map_err(|_| subject_invalid()),
        ("core", "group") if audience.is_none() => Ok(ShareSubject::Group(id.uuid())),
        ("core", "household") if id.uuid() == household.uuid() => {
            let audience = audience.ok_or_else(|| {
                Problem::validation([FieldError::new(
                    "/audience",
                    "a household subject needs `audience`: `members` or `everyone`",
                )])
            })?;
            Ok(ShareSubject::Household { audience })
        }
        _ => Err(subject_invalid()),
    }
}

fn subject_invalid() -> Problem {
    Problem::validation([FieldError::new(
        "/subject",
        "the subject must be a member account, a group of the household, or the household",
    )])
}

/// The account or group belongs to the household; the household is the caller's.
async fn validate_subject(
    tx: &mut HouseholdTx,
    household: HouseholdId,
    subject: &ShareSubject,
) -> Result<(), Problem> {
    let exists: Option<i32> = match subject {
        ShareSubject::Account(account) => sqlx::query_scalar(
            "SELECT 1 FROM core.memberships WHERE household_id = $1 AND account_id = $2",
        )
        .bind(household)
        .bind(account.uuid())
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?,
        ShareSubject::Group(id) => {
            sqlx::query_scalar("SELECT 1 FROM core.groups WHERE household_id = $1 AND id = $2")
                .bind(household)
                .bind(id)
                .fetch_optional(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?
        }
        ShareSubject::Household { .. } => Some(1),
    };
    exists.map(|_| ()).ok_or_else(|| {
        Problem::validation([FieldError::new(
            "/subject",
            "the subject is not part of the household",
        )])
    })
}

/// Whether the object's module is on for the household; `core` always is.
pub(crate) async fn module_enabled(
    ctx: &ModuleCtx,
    household: HouseholdId,
    object: &ObjectRef,
) -> Result<bool, Problem> {
    let Some((module, _)) = object.type_name.split_once('/') else {
        return Ok(true);
    };
    if module == stube_sdk::CORE_ID {
        return Ok(true);
    }
    ctx.household_modules().is_enabled(household, module).await
}

/// [`module_enabled`] for a caller that holds a transaction and read
/// [`enabled_modules`] before it.
pub(crate) fn is_on(modules: &[String], object: &ObjectRef) -> bool {
    object
        .type_name
        .split_once('/')
        .is_none_or(|(module, _)| modules.iter().any(|one| one == module))
}

/// Makes the commit of `tx` refuse if the household turned the object's module off, so
/// a write admitted before that does not outlive the module's purge (D14). Removing a
/// share is not guarded: it brings nothing back, and access must stay removable.
pub(crate) fn guard_object_writes(tx: &mut HouseholdTx, object: &ObjectRef) {
    if let Some((module, _)) = object.type_name.split_once('/') {
        tx.guard_module_writes(module);
    }
}

/// Every module on for the household, `core` included.
pub(crate) async fn enabled_modules(
    ctx: &ModuleCtx,
    household: HouseholdId,
) -> Result<Vec<String>, Problem> {
    let mut enabled: Vec<String> = ctx
        .household_modules()
        .enabled_set(household)
        .await?
        .into_iter()
        .collect();
    enabled.push(stube_sdk::CORE_ID.to_owned());
    Ok(enabled)
}

/// The object `raw` names.
pub(crate) fn parse_object(raw: &str) -> Result<ObjectRef, Problem> {
    raw.parse::<ObjectRef>().map_err(|_| {
        Problem::validation([FieldError::new(
            "/object",
            "the object must be a global ID such as `stube:files:folder:<uuid>`",
        )])
    })
}

/// The tuple id a share id names.
fn parse_share_id(raw: &str) -> Option<Uuid> {
    let id = raw.parse::<GlobalId>().ok()?;
    (id.module() == "core" && id.type_name() == "share").then_some(id.uuid())
}

/// An entity tag as the header and the body carry it, with its quotes.
fn quoted(etag: &ETag) -> String {
    format!("\"{}\"", etag.opaque())
}

/// The share id of a tuple.
fn share_id(id: Uuid) -> String {
    ObjectRef::new("core/share", id).to_string()
}

/// The expiry of a request, when present and in the future.
fn parse_expiry(raw: Option<&str>) -> Result<Option<OffsetDateTime>, Problem> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let at = OffsetDateTime::parse(raw, &Rfc3339).map_err(|_| expiry_invalid())?;
    if at <= OffsetDateTime::now_utc() {
        return Err(expiry_invalid());
    }
    Ok(Some(at))
}

fn expiry_invalid() -> Problem {
    Problem::validation([FieldError::new(
        "/expires_at",
        "the expiry must be an RFC 3339 instant in the future",
    )])
}

pub(crate) fn invalid_cursor() -> Problem {
    Problem::validation([FieldError::new(
        "/cursor",
        "the cursor is not valid for this listing",
    )])
}

pub(crate) fn format_optional(at: Option<OffsetDateTime>) -> Result<Option<String>, Problem> {
    at.map(format_time).transpose()
}

pub(crate) fn format_time(at: OffsetDateTime) -> Result<String, Problem> {
    at.format(&Rfc3339)
        .map_err(|error| Problem::internal(&error))
}

/// Refuses a share-link principal: links never share further (D9).
pub(crate) fn refuse_link(principal: &Principal) -> Result<(), Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

/// `POST /shares`.
async fn create_route(
    State(ctx): State<ModuleCtx>,
    Extension(api): Extension<crate::http::ApiHandle>,
    principal: HouseholdPrincipal,
    Body(request): Body<ShareRequest>,
) -> Result<impl IntoResponse, Problem> {
    let item = create(&ctx, api.get()?, &principal, &request).await?;
    Ok((StatusCode::CREATED, Json(item)))
}

/// `GET /shares`.
async fn list_route(
    State(ctx): State<ModuleCtx>,
    Extension(api): Extension<crate::http::ApiHandle>,
    principal: HouseholdPrincipal,
    Query(query): Query<ShareQuery>,
) -> Result<Json<SharesPage>, Problem> {
    Ok(Json(list(&ctx, api.get()?, &principal, &query).await?))
}

/// `DELETE /shares/{id}`.
async fn revoke_route(
    State(ctx): State<ModuleCtx>,
    Extension(api): Extension<crate::http::ApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    revoke(&ctx, api.get()?, &principal, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PATCH /shares/{id}`.
async fn update_route(
    State(ctx): State<ModuleCtx>,
    Extension(api): Extension<crate::http::ApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
    if_match: IfMatch,
    headers: HeaderMap,
    Body(request): Body<ShareUpdate>,
) -> Result<impl IntoResponse, Problem> {
    update::require_if_match(&headers)?;
    let item = update(&ctx, api.get()?, &principal, &id, &if_match, &request).await?;
    let version = ETag::new(item.etag.trim_matches('"'));
    Ok((version, Json(item)))
}

/// The share routes of `/api/v1`.
#[must_use]
pub fn routes(handle: &crate::http::ApiHandle) -> Vec<RouteSpec> {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference("ShareRequest"))).into(),
    );
    let create_op = OperationBuilder::new()
        .operation_id(Some("createShare"))
        .tag("shares")
        .request_body(Some(body))
        .response("201", described("The share", "ShareItem"))
        .build();
    let list_op = OperationBuilder::new()
        .operation_id(Some("listShares"))
        .tag("shares")
        .parameter(query_parameter(
            "object",
            "Only shares of this object",
            Type::String,
        ))
        .parameter(query_parameter(
            "objects",
            "Shares of each of these comma-separated objects, at most 100. One the caller may \
             not share is left out, like one that does not exist",
            Type::String,
        ))
        .parameter(query_parameter(
            "subject",
            "`me`: shares naming the caller",
            Type::String,
        ))
        .parameter(query_parameter(
            "cursor",
            "The previous page's cursor",
            Type::String,
        ))
        .parameter(query_parameter("limit", "The page size", Type::Integer))
        .response("200", described("The shares", "SharesPage"))
        .build();
    let update_op = update::operation(crate::http::id_parameter("share"));
    let revoke_op = OperationBuilder::new()
        .operation_id(Some("revokeShare"))
        .tag("shares")
        .parameter(crate::http::id_parameter("share"))
        .response(
            "204",
            stube_sdk::openapi::openapi::response::Response::new("The share is gone"),
        )
        .build();
    let leave_op = leave::operation(crate::http::id_parameter("share"));
    let components = components();
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/shares/{id}/leave",
            post(leave::route).layer(Extension(handle.clone())),
            leave_op,
        )
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::POST,
            "/shares",
            post(create_route).layer(Extension(handle.clone())),
            create_op,
        )
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::GET,
            "/shares",
            get(list_route).layer(Extension(handle.clone())),
            list_op,
        )
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read))
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::PATCH,
            "/shares/{id}",
            patch(update_route).layer(Extension(handle.clone())),
            update_op,
        )
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/shares/{id}",
            delete(revoke_route).layer(Extension(handle.clone())),
            revoke_op,
        )
        .with_components(components),
    ]
}

/// An optional query parameter.
fn query_parameter(name: &str, description: &str, ty: Type) -> Parameter {
    let mut parameter = Parameter::new(name);
    parameter.parameter_in = ParameterIn::Query;
    parameter.required = Required::False;
    parameter.description = Some(description.to_owned());
    parameter.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(ty).build()).into());
    parameter
}

/// A `$ref` to the schema `name` in [`components`].
fn reference(name: &str) -> Ref {
    Ref::from_schema_name(name)
}

/// A JSON response carrying the schema `name`.
fn described(description: &str, name: &str) -> stube_sdk::openapi::openapi::response::Response {
    let mut response = stube_sdk::openapi::openapi::response::Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference(name))).into(),
    );
    response
}

/// The schemas the operations reference.
fn components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    for (name, schema) in [
        ("ShareRequest", ShareRequest::schema()),
        ("ShareUpdate", ShareUpdate::schema()),
        ("ShareItem", ShareItem::schema()),
        ("SharesPage", SharesPage::schema()),
        ("ObjectDto", ObjectDto::schema()),
        ("Audience", Audience::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

impl From<stube_sdk::ObjectSummary> for ObjectDto {
    fn from(summary: stube_sdk::ObjectSummary) -> Self {
        Self {
            id: summary.id.to_string(),
            type_name: summary.r#type,
            title: summary.title,
            subtitle: summary.subtitle,
            icon: summary.icon,
            mime: summary.mime,
            updated_at: summary
                .updated_at
                .format(&Rfc3339)
                .unwrap_or_else(|_| summary.updated_at.unix_timestamp().to_string()),
            deep_link: summary.deep_link,
            web_url: summary.web_url,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::{
        BoxFuture, CoreProblem, GlobalId, HouseholdId, ObjectSummary, Principal, Problem,
    };
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::{
        Audience, ShareObjects, ShareQuery, ShareRequest, ShareSubject, ToolType, create, list,
        revoke,
    };
    use crate::engine::Engine;
    use crate::http::{Api, ApiHandle};
    use crate::test_support::{Fixture, context, test_schema};

    pub(crate) fn folder() -> ObjectRef {
        ObjectRef::new("files/folder", Uuid::now_v7())
    }

    fn global(object: &ObjectRef) -> GlobalId {
        GlobalId::try_from(object).unwrap()
    }

    pub(crate) fn engine() -> Arc<Engine> {
        Arc::new(Engine::new(Arc::new(test_schema())))
    }

    /// A resolver that knows the ids in `known`; everything else is missing or
    /// invisible, which the routes both answer 404.
    pub(crate) struct Catalog {
        known: BTreeSet<GlobalId>,
    }

    impl Catalog {
        pub(crate) fn knowing(objects: &[&ObjectRef]) -> Self {
            Self {
                known: objects.iter().map(|object| global(object)).collect(),
            }
        }
    }

    impl ShareObjects for Catalog {
        fn resolve<'a>(
            &'a self,
            _: &'a Principal,
            ids: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
            Box::pin(async move {
                Ok(ids
                    .iter()
                    .filter(|id| self.known.contains(*id))
                    .map(|id| {
                        ObjectSummary::new(
                            id.clone(),
                            format!("{}/{}", id.module(), id.type_name()),
                            "A folder",
                            "folder",
                            OffsetDateTime::now_utc(),
                            format!("/files/folder/{}", id.uuid()),
                        )
                    })
                    .collect())
            })
        }
    }

    pub(crate) fn handle(engine: Arc<Engine>, catalog: Catalog) -> ApiHandle {
        let handle = ApiHandle::default();
        handle.set(Api::new(engine).with_objects(Arc::new(catalog)));
        handle
    }

    pub(crate) fn request(object: &ObjectRef, subject: &str, role: &str) -> ShareRequest {
        ShareRequest {
            object: object.to_string(),
            subject: subject.to_owned(),
            audience: None,
            role: role.to_owned(),
            expires_at: None,
        }
    }

    /// The `If-Match` header with `etag`.
    pub(crate) async fn if_match(etag: &str) -> stube_sdk::IfMatch {
        use axum::extract::FromRequestParts as _;

        let (mut parts, ()) = axum::http::Request::builder()
            .header("if-match", etag)
            .body(())
            .unwrap()
            .into_parts();
        stube_sdk::IfMatch::from_request_parts(&mut parts, &())
            .await
            .unwrap()
    }

    pub(crate) fn account(principal: &Principal) -> String {
        ObjectRef::new("core/account", principal.account_id().unwrap().uuid()).to_string()
    }

    /// Grants `member` the `relation` on `object` as `actor`.
    pub(crate) async fn grant(
        fx: &Fixture,
        household: HouseholdId,
        actor: &Principal,
        member: &Principal,
        object: &ObjectRef,
        relation: &str,
    ) {
        let mut tx = fx.tx(household).await;
        crate::write::write(
            &mut tx,
            &test_schema(),
            actor,
            &[TupleWrite::permanent(TupleKey::new(
                object.clone(),
                relation,
                SubjectRef::new("core/account", member.account_id().unwrap().uuid()),
            ))],
            &[],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// A group of the household, with `members` added.
    async fn group(
        fx: &Fixture,
        household: HouseholdId,
        actor: &Principal,
        members: &[&Principal],
    ) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = fx.test_db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.groups (id, household_id, name, created_by, created_at) \
             VALUES ($1, $2, $3, $4, now())",
        )
        .bind(id)
        .bind(household)
        .bind(format!("g{}", id.simple()))
        .bind(actor.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let group = ObjectRef::new("core/group", id);
        for member in members {
            let mut tx = fx.tx(household).await;
            crate::write::write(
                &mut tx,
                &test_schema(),
                actor,
                &[TupleWrite::permanent(TupleKey::new(
                    group.clone(),
                    "member",
                    SubjectRef::new("core/account", member.account_id().unwrap().uuid()),
                ))],
                &[],
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
        id
    }

    /// The owner the create route needs `share` and `edit` from.
    pub(crate) async fn owner(
        fx: &Fixture,
        household: HouseholdId,
        object: &ObjectRef,
    ) -> Principal {
        let owner = fx.member(household, "owner").await;
        grant(fx, household, &owner, &owner, object, "owner").await;
        owner
    }

    #[test]
    fn tools_share_files_with_accounts_and_added_collections_with_members_too() {
        let account = ShareSubject::Account(stube_sdk::AccountId::new());
        let household = |audience| ShareSubject::Household { audience };
        let members = household(Audience::Members);
        let never = [
            household(Audience::Everyone),
            ShareSubject::Group(Uuid::now_v7()),
        ];
        for (object, to_account, to_members) in [
            ("files/file", true, false),
            ("files/folder", true, false),
            ("calendar/added", true, true),
            ("calendar/calendar", false, false),
            ("contacts/added", true, true),
            ("contacts/book", false, false),
            ("tasks/added", true, true),
            ("tasks/list", false, false),
            ("photos/album", false, false),
        ] {
            let known = ToolType::of(&ObjectRef::new(object, Uuid::now_v7()));
            let takes = |subject| known.is_some_and(|known| known.takes(subject));
            assert_eq!((takes(&account), takes(&members)), (to_account, to_members));
            assert!(!never.iter().any(takes), "{object}");
        }
    }

    #[tokio::test]
    async fn share_with_account_grants_edit() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));

        let item = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &account(&bob), "editor"),
        )
        .await
        .unwrap();

        assert_eq!(item.role, "editor");
        let mut tx = fx.tx(h).await;
        assert!(engine().check(&mut tx, &bob, "edit", &f).await.unwrap());
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn a_module_turned_off_takes_no_new_share_but_gives_one_up() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));
        let api = api.get().unwrap();
        let share = request(&f, &account(&bob), "viewer");
        let made = create(&ctx, api, &owner, &share).await.unwrap();
        fx.turn_off(h, "files").await;

        let refused = create(&ctx, api, &owner, &request(&f, &account(&bob), "editor"))
            .await
            .unwrap_err();

        assert_eq!(refused.type_uri(), CoreProblem::NotFound.type_uri());
        revoke(&ctx, api, &owner, &made.id).await.unwrap();
    }

    #[tokio::test]
    async fn household_members_audience_excludes_guests() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let member = fx.member(h, "member").await;
        let guest = fx.member(h, "guest").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));
        let mut request = request(
            &f,
            &ObjectRef::new("core/household", h.uuid()).to_string(),
            "viewer",
        );
        request.audience = Some(Audience::Members);

        create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap();

        let mut tx = fx.tx(h).await;
        assert!(engine().check(&mut tx, &member, "view", &f).await.unwrap());
        assert!(!engine().check(&mut tx, &guest, "view", &f).await.unwrap());
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn nonexistent_object_404_for_admin() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let admin = fx.member(h, "admin").await;
        let bob = fx.member(h, "member").await;
        let f = folder();
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[]));

        let problem = create(
            &ctx,
            api.get().unwrap(),
            &admin,
            &request(&f, &account(&bob), "viewer"),
        )
        .await
        .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::NotFound.type_uri());
    }

    #[tokio::test]
    async fn invisible_object_404() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let owner = owner(&fx, h, &folder()).await;
        let f = folder();
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        // The catalog knows nothing about `f`: invisible and missing are both 404.
        let api = handle(engine(), Catalog::knowing(&[]));

        let problem = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &account(&bob), "viewer"),
        )
        .await
        .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::NotFound.type_uri());
    }

    #[tokio::test]
    async fn non_member_subject_400() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let stranger = Principal::mint(
            stube_sdk::PrincipalKind::User,
            stube_sdk::principal::Jti::new("stranger"),
            stube_sdk::principal::Scopes::default(),
        )
        .with_account_id(stube_sdk::AccountId::new());
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));

        let problem = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &account(&stranger), "viewer"),
        )
        .await
        .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Validation.type_uri());
        assert_eq!(problem.extensions()["errors"][0]["pointer"], "/subject");
    }

    #[tokio::test]
    async fn submission_role_rejects_members() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));

        let problem = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &account(&bob), "uploader"),
        )
        .await
        .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Validation.type_uri());
        assert_eq!(problem.extensions()["errors"][0]["pointer"], "/role");
    }

    #[tokio::test]
    async fn unknown_role_400() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));

        let problem = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &account(&bob), "superuser"),
        )
        .await
        .unwrap_err();

        assert_eq!(problem.extensions()["errors"][0]["pointer"], "/role");
    }

    #[tokio::test]
    async fn viewer_granting_editor_403() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        // A household admin holds `share` through `household:manage` and sees the
        // folder through a viewer tuple, but holds no `edit`: granting `editor`
        // escalates.
        let admin = fx.member(h, "admin").await;
        let bob = fx.member(h, "member").await;
        grant(&fx, h, &admin, &admin, &f, "viewer").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));

        let problem = create(
            &ctx,
            api.get().unwrap(),
            &admin,
            &request(&f, &account(&bob), "editor"),
        )
        .await
        .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Forbidden.type_uri());
    }

    #[tokio::test]
    async fn no_share_permission_403() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let admin = fx.member(h, "admin").await;
        let bob = fx.member(h, "member").await;
        let carol = fx.member(h, "member").await;
        grant(&fx, h, &admin, &bob, &f, "viewer").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));

        let problem = create(
            &ctx,
            api.get().unwrap(),
            &bob,
            &request(&f, &account(&carol), "viewer"),
        )
        .await
        .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Forbidden.type_uri());
    }

    #[tokio::test]
    async fn promote_viewer_to_editor_keeps_id_and_audits_both() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));

        let viewer = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &account(&bob), "viewer"),
        )
        .await
        .unwrap();
        let editor = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &account(&bob), "editor"),
        )
        .await
        .unwrap();

        assert_eq!(viewer.id, editor.id, "the share id is kept");
        let mut tx = fx.tx(h).await;
        let actions: Vec<String> = sqlx::query_scalar(
            "SELECT action FROM core.authz_audit \
              WHERE object_type = 'files/folder' AND object_id = $1 \
                AND relation IN ('viewer', 'editor') \
              ORDER BY occurred_at, id",
        )
        .bind(f.id)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        assert_eq!(
            actions,
            ["tuple.added", "tuple.removed", "tuple.added"],
            "promotion removes one role and adds the other"
        );
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn past_expiry_400() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));
        let mut request = request(&f, &account(&bob), "viewer");
        request.expires_at = Some("2020-01-01T00:00:00Z".to_owned());

        let problem = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap_err();

        assert_eq!(problem.extensions()["errors"][0]["pointer"], "/expires_at");
    }

    #[tokio::test]
    async fn owner_lists_two_shares() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let group = group(&fx, h, &owner, &[]).await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));
        let group_subject = ObjectRef::new("core/group", group).to_string();
        for subject in [account(&bob), group_subject] {
            create(
                &ctx,
                api.get().unwrap(),
                &owner,
                &request(&f, &subject, "viewer"),
            )
            .await
            .unwrap();
        }

        let page = list(
            &ctx,
            api.get().unwrap(),
            &owner,
            &ShareQuery {
                object: Some(f.to_string()),
                subject: None,
                ..ShareQuery::default()
            },
        )
        .await
        .unwrap();

        assert_eq!(page.items.len(), 2, "{page:?}");
    }

    fn many(objects: &[&ObjectRef]) -> ShareQuery {
        ShareQuery {
            objects: Some(
                objects
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            ..ShareQuery::default()
        }
    }

    /// The objects the listing names, one entry per share, in any order.
    fn named(page: &super::SharesPage) -> Vec<String> {
        let mut ids: Vec<String> = page
            .items
            .iter()
            .map(|item| item.object.id.clone())
            .collect();
        ids.sort();
        ids
    }

    #[tokio::test]
    async fn many_objects_leave_out_what_may_not_be_shared_like_what_does_not_exist() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (mine, seen, nowhere) = (folder(), folder(), folder());
        let admin = fx.member(h, "admin").await;
        let bob = fx.member(h, "member").await;
        let carol = fx.member(h, "member").await;
        grant(&fx, h, &admin, &bob, &mine, "owner").await;
        grant(&fx, h, &admin, &bob, &seen, "viewer").await;
        grant(&fx, h, &admin, &carol, &mine, "viewer").await;
        grant(&fx, h, &admin, &carol, &seen, "viewer").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&mine, &seen]));
        let ask =
            async |query: ShareQuery| list(&ctx, api.get().unwrap(), &bob, &query).await.unwrap();

        let with_seen = ask(many(&[&mine, &seen])).await;
        let with_nowhere = ask(many(&[&mine, &nowhere])).await;
        let only_seen = ask(many(&[&seen])).await;
        let only_nowhere = ask(many(&[&nowhere])).await;

        assert_eq!(named(&with_seen), [global(&mine).to_string()]);
        assert_eq!(named(&with_seen), named(&with_nowhere));
        assert_eq!(named(&only_seen), named(&only_nowhere));
        assert!(only_seen.items.is_empty(), "{only_seen:?}");
        assert!(only_seen.next_cursor.is_none() && only_nowhere.next_cursor.is_none());
    }

    #[tokio::test]
    async fn many_objects_page_past_one_that_resolves_to_nothing() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (hidden, shown) = (folder(), folder());
        let admin = fx.member(h, "admin").await;
        let bob = fx.member(h, "member").await;
        // Oldest first, so the unresolvable object's share is the whole first page.
        grant(&fx, h, &admin, &bob, &hidden, "viewer").await;
        grant(&fx, h, &admin, &bob, &shown, "viewer").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&shown]));

        let mut query = many(&[&hidden, &shown]);
        query.page.limit = Some(1);
        let mut found = Vec::new();
        loop {
            let page = list(&ctx, api.get().unwrap(), &admin, &query)
                .await
                .unwrap();
            found.extend(named(&page));
            let Some(cursor) = page.next_cursor else {
                break;
            };
            query.page.cursor = Some(cursor);
        }

        assert_eq!(found, [global(&shown).to_string()]);
    }

    #[tokio::test]
    async fn many_objects_are_capped_and_not_mixed_with_one() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let admin = fx.member(h, "admin").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[]));
        let folders: Vec<ObjectRef> = (0..101).map(|_| folder()).collect();
        let all: Vec<&ObjectRef> = folders.iter().collect();
        let ask = async |query: ShareQuery| list(&ctx, api.get().unwrap(), &admin, &query).await;

        assert!(ask(many(&all[..100])).await.is_ok());
        for refused in [
            many(&all),
            ShareQuery {
                object: Some(folders[0].to_string()),
                ..many(&all[..1])
            },
            ShareQuery {
                subject: Some("me".to_owned()),
                ..many(&all[..1])
            },
            ShareQuery {
                objects: Some("not-an-id".to_owned()),
                ..ShareQuery::default()
            },
            ShareQuery {
                objects: Some(String::new()),
                ..ShareQuery::default()
            },
        ] {
            let problem = ask(refused).await.unwrap_err();
            assert_eq!(problem.type_uri(), CoreProblem::Validation.type_uri());
        }
    }

    #[tokio::test]
    async fn viewer_listing_shares_403() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let admin = fx.member(h, "admin").await;
        let bob = fx.member(h, "member").await;
        grant(&fx, h, &admin, &bob, &f, "viewer").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));

        let problem = list(
            &ctx,
            api.get().unwrap(),
            &bob,
            &ShareQuery {
                object: Some(f.to_string()),
                subject: None,
                ..ShareQuery::default()
            },
        )
        .await
        .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Forbidden.type_uri());
    }

    #[tokio::test]
    async fn shared_via_group_appears_for_me() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let group = group(&fx, h, &owner, &[&bob]).await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));
        let group_subject = ObjectRef::new("core/group", group).to_string();
        create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &group_subject, "viewer"),
        )
        .await
        .unwrap();

        let page = list(
            &ctx,
            api.get().unwrap(),
            &bob,
            &ShareQuery {
                object: None,
                subject: Some("me".to_owned()),
                ..ShareQuery::default()
            },
        )
        .await
        .unwrap();

        assert_eq!(page.items.len(), 1, "{page:?}");
        assert_eq!(page.items[0].object.id, f.to_string());
    }

    #[tokio::test]
    async fn others_direct_shares_hidden() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let carol = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));
        create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &account(&bob), "viewer"),
        )
        .await
        .unwrap();

        let page = list(
            &ctx,
            api.get().unwrap(),
            &carol,
            &ShareQuery {
                object: None,
                subject: Some("me".to_owned()),
                ..ShareQuery::default()
            },
        )
        .await
        .unwrap();

        assert!(page.items.is_empty(), "{page:?}");
    }

    #[tokio::test]
    async fn recipient_leaves_share_204() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));
        let share = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &account(&bob), "viewer"),
        )
        .await
        .unwrap();

        revoke(&ctx, api.get().unwrap(), &bob, &share.id)
            .await
            .unwrap();

        let mut tx = fx.tx(h).await;
        assert!(!engine().check(&mut tx, &bob, "view", &f).await.unwrap());
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn unrelated_revoke_404() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let carol = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));
        let share = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&f, &account(&bob), "viewer"),
        )
        .await
        .unwrap();

        let problem = revoke(&ctx, api.get().unwrap(), &carol, &share.id)
            .await
            .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::NotFound.type_uri());
    }

    #[tokio::test]
    async fn structural_tuple_delete_404() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&f]));
        let mut tx = fx.tx(h).await;
        let tuple: Uuid = sqlx::query_scalar(
            "SELECT id FROM core.authz_tuples \
              WHERE object_type = 'files/folder' AND object_id = $1 AND relation = 'owner'",
        )
        .bind(f.id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();

        let problem = revoke(&ctx, api.get().unwrap(), &owner, &super::share_id(tuple))
            .await
            .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::NotFound.type_uri());
        let mut tx = fx.tx(h).await;
        let left: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.authz_tuples \
              WHERE object_type = 'files/folder' AND object_id = $1 AND relation = 'owner'",
        )
        .bind(f.id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(left, 1);
        tx.rollback().await.unwrap();
    }
}
