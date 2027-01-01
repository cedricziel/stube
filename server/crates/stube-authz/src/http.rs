//! The authorization REST routes (authorization group 8): a check for the caller or,
//! for a household manager, an explanation evaluated as another subject, and the
//! household's audit log.
//!
//! Objects of a module disabled for the household are treated as nonexistent, and
//! share-link principals are refused: neither a link nor a household-less token has
//! business reading an authorization answer (design D9, D14).

use std::sync::{Arc, OnceLock};

use axum::Extension;
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::Method;
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use stube_db::ModuleTxSource;
use stube_sdk::authz::ObjectRef;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required};
use stube_sdk::page::query_fingerprint;
use stube_sdk::principal::{Jti, Role, Scopes};
use stube_sdk::scope::TxSource as _;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    AccountId, Contributions, CoreProblem, FieldError, IdempotencyMode, ModuleCtx, ModuleError,
    PageRequest, Principal, PrincipalKind, Problem, RouteMeta, RouteSpec, ScopeLevel, TxScope,
};
use uuid::Uuid;

use crate::engine::{Engine, TraceNode};

/// `POST /authz/check`: whether a principal holds a permission on an object.
const CHECK_PATH: &str = "/authz/check";
/// `GET /authz/audit`: the household's permission changes, newest first.
const AUDIT_PATH: &str = "/authz/audit";

/// The operation the audit cursors are sealed for (R30).
const AUDIT_OP: &str = "authz.audit";

/// The services the routes answer from.
#[derive(Clone)]
pub struct Api {
    engine: Arc<Engine>,
    /// The object resolver service, set once the core started.
    objects: Option<Arc<dyn crate::shares::ShareObjects>>,
    /// The instance's public URL, for the links it hands out.
    public_url: Option<String>,
    /// The database, for the link lookup that runs outside any household.
    db: Option<stube_db::Db>,
    /// The token issuer identity implements; redemption answers `not-ready` without it.
    issuer: Option<Arc<dyn stube_sdk::LinkTokenIssuer>>,
    /// The outbox sharing changes are published to.
    events: Option<Arc<dyn stube_sdk::events::Events>>,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Api")
    }
}

impl Api {
    /// The routes over `engine`, without object resolution.
    #[must_use]
    pub fn new(engine: Arc<Engine>) -> Self {
        Self {
            engine,
            objects: None,
            public_url: None,
            db: None,
            issuer: None,
            events: None,
        }
    }

    /// The routes with the object resolver behind the share endpoints.
    #[must_use]
    pub fn with_objects(mut self, objects: Arc<dyn crate::shares::ShareObjects>) -> Self {
        self.objects = Some(objects);
        self
    }

    /// The routes with the outbox behind `dev.stube.core.share.*`.
    #[must_use]
    pub fn with_events(mut self, events: Arc<dyn stube_sdk::events::Events>) -> Self {
        self.events = Some(events);
        self
    }

    /// The outbox, once the server wired one.
    pub(crate) const fn events(&self) -> Option<&Arc<dyn stube_sdk::events::Events>> {
        self.events.as_ref()
    }

    /// The instance's public URL.
    #[must_use]
    pub fn with_public_url(mut self, url: String) -> Self {
        self.public_url = Some(url);
        self
    }

    /// The public URL, or `internal` before the core filled it.
    ///
    /// # Errors
    ///
    /// `not-ready` while the core has not started.
    pub fn public_url(&self) -> Result<&str, Problem> {
        self.public_url
            .as_deref()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    /// The database, for the link lookup.
    #[must_use]
    pub fn with_db(mut self, db: stube_db::Db) -> Self {
        self.db = Some(db);
        self
    }

    /// The link token issuer identity provides.
    #[must_use]
    pub fn with_link_issuer(mut self, issuer: Arc<dyn stube_sdk::LinkTokenIssuer>) -> Self {
        self.issuer = Some(issuer);
        self
    }

    /// The database, or `not-ready` before the core filled it.
    ///
    /// # Errors
    ///
    /// `not-ready` while the core has not started.
    pub fn db(&self) -> Result<&stube_db::Db, Problem> {
        self.db
            .as_ref()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    /// The link token issuer, or `not-ready` before identity provided it.
    ///
    /// # Errors
    ///
    /// `not-ready` while no issuer is registered.
    pub fn link_issuer(&self) -> Result<&Arc<dyn stube_sdk::LinkTokenIssuer>, Problem> {
        self.issuer
            .as_ref()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    /// The engine.
    #[must_use]
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The object resolver, or `not-ready` before the core filled it.
    ///
    /// # Errors
    ///
    /// `not-ready` while the core has not started.
    pub fn objects(&self) -> Result<&Arc<dyn crate::shares::ShareObjects>, Problem> {
        self.objects
            .as_ref()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// The handle the core fills once the authorization engine exists. Routes are
/// contributed at load time, before that; until the handle is filled they answer
/// `not-ready`.
#[derive(Debug, Clone, Default)]
pub struct ApiHandle(Arc<OnceLock<Api>>);

impl ApiHandle {
    /// Fills the handle; later calls change nothing.
    pub fn set(&self, api: Api) {
        let _ = self.0.set(api);
    }

    pub(crate) fn get(&self) -> Result<&Api, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    /// Lists one file or folder's direct grants for an approved agent.
    ///
    /// # Errors
    ///
    /// As [`crate::shares::list`], or forbidden outside the Files grant.
    pub async fn file_shares(
        &self,
        ctx: &ModuleCtx,
        principal: &Principal,
        object: &str,
        cursor: Option<String>,
    ) -> Result<crate::shares::SharesPage, Problem> {
        let query = crate::shares::ShareQuery {
            object: Some(object.to_owned()),
            page: PageRequest {
                cursor,
                ..Default::default()
            },
            ..Default::default()
        };
        crate::shares::list(ctx, self.get()?, principal, &query).await
    }

    /// Lists only links the caller created, through the same service as REST.
    ///
    /// # Errors
    ///
    /// As [`crate::links::list`], or `not-ready` during startup.
    pub async fn my_links(
        &self,
        ctx: &ModuleCtx,
        principal: &Principal,
        cursor: Option<String>,
        visible: impl Fn(&str) -> bool,
    ) -> Result<crate::links::LinksPage, Problem> {
        let mut query = crate::links::LinkQuery {
            mine: true,
            ..Default::default()
        };
        query.page.cursor = cursor;
        crate::links::list_visible(ctx, self.get()?, principal, &query, visible).await
    }

    /// Creates a new Files account grant after confirmation.
    ///
    /// # Errors
    ///
    /// As [`crate::shares::create`], or conflict for an existing grant.
    pub async fn share(
        &self,
        ctx: &ModuleCtx,
        principal: &Principal,
        request: &crate::shares::ShareRequest,
        replay: &stube_sdk::mcp::ToolReplay,
    ) -> Result<crate::shares::ShareItem, Problem> {
        crate::shares::create_grant(ctx, self.get()?, principal, request, Some(replay)).await
    }

    /// Changes only the confirmed Files grant's role.
    ///
    /// # Errors
    ///
    /// As [`crate::shares::update`], including a stale version.
    pub async fn update_share(
        &self,
        ctx: &ModuleCtx,
        principal: &Principal,
        request: &crate::shares::RoleChange,
        replay: &stube_sdk::mcp::ToolReplay,
    ) -> Result<crate::shares::ShareItem, Problem> {
        crate::shares::update_role(ctx, self.get()?, principal, request, replay).await
    }

    /// Removes the exact direct grant confirmed by the agent's user.
    ///
    /// # Errors
    ///
    /// As [`crate::shares::revoke`], or precondition failed for a changed grant.
    pub async fn unshare(
        &self,
        ctx: &ModuleCtx,
        principal: &Principal,
        grant: &crate::shares::DirectGrant,
        replay: &stube_sdk::mcp::ToolReplay,
    ) -> Result<serde_json::Value, Problem> {
        crate::shares::revoke_grant(
            ctx,
            self.get()?,
            principal,
            &grant.id,
            Some((grant, replay)),
        )
        .await
    }

    /// Revokes a link for an agent within its module grant, including on replay.
    ///
    /// # Errors
    ///
    /// As [`crate::links::revoke`], or `not-ready` during startup.
    pub async fn revoke_share_link(
        &self,
        ctx: &ModuleCtx,
        principal: &Principal,
        id: &str,
        replay: &stube_sdk::mcp::ToolReplay,
    ) -> Result<serde_json::Value, Problem> {
        crate::links::revoke_with_replay(ctx, self.get()?, principal, id, Some(replay)).await
    }

    /// One batch of the module data purge (D17), in one transaction of `scope`'s
    /// household: removes at most 1,000 of `module`'s tuples, revokes at most 1,000
    /// links to its objects and drops at most 1,000 of their retained tuples, all written
    /// at or before `before`; later rows belong to a module that was turned on again.
    /// Returns how many rows it changed; zero means none are left.
    ///
    /// # Errors
    ///
    /// `not-ready` before the core started and `internal` when the database fails.
    pub async fn purge_module_batch(
        &self,
        scope: &TxScope,
        module: &str,
        before: OffsetDateTime,
    ) -> Result<u64, Problem> {
        let api = self.get()?;
        let mut tx = ModuleTxSource::core(api.db()?.clone()).begin(scope).await?;
        let schema = api.engine.schema();
        let removed = crate::write::purge_module(&mut tx, schema, module, before, 1_000).await?;
        tx.commit().await?;
        Ok(removed)
    }
}

/// The core part that contributes the authorization routes.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        for route in routes(&handle) {
            contributions.add(route);
        }
        for route in crate::shares::routes(&handle) {
            contributions.add(route);
        }
        for route in crate::links::routes(&handle) {
            contributions.add(route);
        }
        for type_ in share_event_types() {
            contributions.add(type_);
        }
        Ok(())
    }
}

/// The share events as declared. Their data names accounts, so none is client-visible.
fn share_event_types() -> [stube_sdk::EventType; 4] {
    [
        crate::events::SHARE_CREATED,
        crate::events::SHARE_UPDATED,
        crate::events::SHARE_DELETED,
        crate::events::SHARE_LEFT,
    ]
    .map(stube_sdk::EventType::new)
}

/// The body of `POST /authz/check`.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckRequest {
    /// The permission or relation to evaluate, e.g. `edit`.
    pub permission: String,
    /// The object, as a global ID: `stube:files:folder:<uuid>`.
    pub object: String,
    /// Return the evaluation tree; requires household `manage`.
    #[serde(default)]
    pub explain: bool,
    /// Evaluate as this account instead of the caller; requires household `manage`.
    #[serde(default)]
    pub subject: Option<String>,
}

/// The answer to `POST /authz/check`.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct CheckResponse {
    /// Whether the permission holds.
    pub allowed: bool,
    /// The evaluation tree, only when `explain` was requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub tree: Option<TraceNode>,
}

/// One audit entry.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AuditItem {
    /// The entry's id.
    pub id: String,
    /// When the change happened, RFC 3339 in UTC.
    pub occurred_at: String,
    /// `tuple.added`, `tuple.updated`, `tuple.removed`, `link.created`,
    /// `link.revoked`, `link.redeemed` or `link.redeem_failed`.
    pub action: String,
    /// The object, as a global ID.
    pub object: String,
    /// The relation the change named.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relation: Option<String>,
    /// The subject, as a global ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// The subject's userset relation, when it named one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_relation: Option<String>,
    /// The tuple's expiry, RFC 3339 in UTC.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// `account`, `link` or `system`.
    pub actor_type: String,
    /// The actor's id; absent for `system`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<String>,
    /// The OAuth client the actor used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// The request id that made the change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

/// One page of the audit log.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AuditPage {
    /// The entries, newest first.
    pub items: Vec<AuditItem>,
    /// The cursor of the next page; null on the last page.
    pub next_cursor: Option<String>,
}

/// The query parameters of `GET /authz/audit`.
#[derive(Debug, Default, Deserialize)]
pub struct AuditQuery {
    /// Only entries about this object, as a global ID.
    pub object: Option<String>,
    /// The `next_cursor` of the previous page.
    #[serde(flatten)]
    pub page: PageRequest,
}

/// `POST /authz/check`: whether a permission holds for the caller or `subject`.
///
/// # Errors
///
/// `forbidden` for a share-link principal, or for explain and `subject` without
/// household `manage`; `household-required` for a token bound to no household;
/// `not-found` for an object of a module the household disabled; `validation` for a
/// malformed body or object; and `internal` when the engine fails.
pub async fn check(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    request: &CheckRequest,
) -> Result<CheckResponse, Problem> {
    let api = handle.get()?;
    refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let object = parse_object(&request.object)?;
    if !module_enabled(ctx, household, &object).await? {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let subject = request.subject.as_deref().map(parse_account).transpose()?;
    let managed = request.explain || subject.is_some();
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    if managed {
        let household_object = ObjectRef::new("core/household", household.uuid());
        let allowed = api
            .engine
            .check(&mut tx, principal, "manage", &household_object)
            .await?;
        if !allowed {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
    }
    let evaluated = match subject {
        Some(account) => account_principal(&mut tx, household, account).await?,
        None => principal.clone(),
    };
    let response = if request.explain {
        let explained = api
            .engine
            .explain(&mut tx, &evaluated, &request.permission, &object)
            .await?;
        CheckResponse {
            allowed: explained.allowed,
            tree: Some(explained.tree),
        }
    } else {
        CheckResponse {
            allowed: api
                .engine
                .check(&mut tx, &evaluated, &request.permission, &object)
                .await?,
            tree: None,
        }
    };
    tx.commit().await?;
    Ok(response)
}

/// `GET /authz/audit`: the household's permission changes, newest first.
///
/// # Errors
///
/// `forbidden` for a share-link principal or without household `view_audit`;
/// `household-required` for a token bound to no household; `validation` for a
/// malformed object or cursor; and `internal` when the database fails.
pub async fn audit(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    query: &AuditQuery,
) -> Result<AuditPage, Problem> {
    let api = handle.get()?;
    refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let filter = query.object.as_deref().map(parse_object).transpose()?;
    let fingerprint = query_fingerprint(&query.object)?;
    let scope = TxScope::from_principal(principal)?;
    // Asked first: a miss of its cache takes a connection of its own.
    let modules = ctx.household_modules().enabled_set(household).await?;
    let mut tx = ctx.begin(&scope).await?;
    let household_object = ObjectRef::new("core/household", household.uuid());
    let allowed = api
        .engine
        .check(&mut tx, principal, "view_audit", &household_object)
        .await?;
    if !allowed {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    // A disabled module's entries are omitted, as they are from every listing (D14).
    let mut enabled: Vec<String> = modules.into_iter().collect();
    enabled.push(stube_sdk::CORE_ID.to_owned());
    let after = query
        .page
        .cursor
        .as_deref()
        .map(|cursor| {
            let keyset = ctx
                .cursors()
                .open(principal, AUDIT_OP, fingerprint, cursor)?;
            let keyset: Keyset = serde_json::from_value(keyset).map_err(|_| invalid_cursor())?;
            keyset.to_parts()
        })
        .transpose()?;
    let limit = i64::from(query.page.limit());
    let objects = filter.as_ref().map(|object| (&object.type_name, object.id));
    let mut rows: Vec<AuditRow> = sqlx::query_as(
        "SELECT id, occurred_at, actor_type, actor_id, client_id, request_id, action, \
                object_type, object_id, relation, subject_type, subject_id, subject_relation, \
                expires_at \
           FROM core.authz_audit \
          WHERE household_id = $1 \
            AND split_part(object_type, '/', 1) = ANY($2::text[]) \
            AND ($3::text IS NULL OR object_type = $3) \
            AND ($4::uuid IS NULL OR object_id = $4) \
            AND ($5::timestamptz IS NULL OR (occurred_at, id) < ($5, $6)) \
          ORDER BY occurred_at DESC, id DESC \
          LIMIT $7",
    )
    .bind(household)
    .bind(&enabled)
    .bind(objects.map(|(type_name, _)| type_name))
    .bind(objects.map(|(_, id)| id))
    .bind(after.as_ref().map(|(occurred_at, _)| *occurred_at))
    .bind(after.as_ref().map(|(_, id)| *id))
    .bind(limit + 1)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let more = rows.len() > usize::try_from(limit).unwrap_or(usize::MAX);
    rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    let next_cursor = more
        .then(|| rows.last())
        .flatten()
        .map(|last| {
            let keyset = Keyset {
                occurred_at: format_time(last.occurred_at)?,
                id: last.id.hyphenated().to_string(),
            };
            ctx.cursors().seal(
                principal,
                AUDIT_OP,
                fingerprint,
                &serde_json::to_value(keyset).map_err(|error| Problem::internal(&error))?,
            )
        })
        .transpose()?;
    let items = rows
        .into_iter()
        .map(AuditItem::from_row)
        .collect::<Result<Vec<_>, Problem>>()?;
    tx.commit().await?;
    Ok(AuditPage { items, next_cursor })
}

/// One audit row as stored.
#[derive(Debug, FromRow)]
struct AuditRow {
    id: Uuid,
    occurred_at: OffsetDateTime,
    actor_type: String,
    actor_id: Option<Uuid>,
    client_id: Option<String>,
    request_id: Option<String>,
    action: String,
    object_type: String,
    object_id: Uuid,
    relation: Option<String>,
    subject_type: Option<String>,
    subject_id: Option<Uuid>,
    subject_relation: Option<String>,
    expires_at: Option<OffsetDateTime>,
}

impl AuditItem {
    fn from_row(row: AuditRow) -> Result<Self, Problem> {
        let expires_at = row.expires_at.map(format_time).transpose()?;
        Ok(Self {
            id: row.id.hyphenated().to_string(),
            occurred_at: format_time(row.occurred_at)?,
            action: row.action,
            object: ObjectRef::new(row.object_type, row.object_id).to_string(),
            relation: row.relation,
            subject: row
                .subject_type
                .zip(row.subject_id)
                .map(|(type_name, id)| ObjectRef::new(type_name, id).to_string()),
            subject_relation: row.subject_relation,
            expires_at,
            actor_type: row.actor_type,
            actor_id: row.actor_id.map(|id| id.hyphenated().to_string()),
            client_id: row.client_id,
            request_id: row.request_id,
        })
    }
}

/// The keyset of an audit cursor: the last entry returned.
#[derive(Debug, Serialize, Deserialize)]
struct Keyset {
    occurred_at: String,
    id: String,
}

impl Keyset {
    fn to_parts(&self) -> Result<(OffsetDateTime, Uuid), Problem> {
        let occurred_at =
            OffsetDateTime::parse(&self.occurred_at, &Rfc3339).map_err(|_| invalid_cursor())?;
        let id = Uuid::parse_str(&self.id).map_err(|_| invalid_cursor())?;
        Ok((occurred_at, id))
    }
}

fn invalid_cursor() -> Problem {
    Problem::validation([FieldError::new(
        "/cursor",
        "the cursor is not valid for this listing",
    )])
}

/// An RFC 3339 timestamp in UTC.
fn format_time(at: OffsetDateTime) -> Result<String, Problem> {
    at.format(&Rfc3339)
        .map_err(|error| Problem::internal(&error))
}

/// The object `text` names.
fn parse_object(text: &str) -> Result<ObjectRef, Problem> {
    text.parse::<ObjectRef>().map_err(|_| {
        Problem::validation([FieldError::new(
            "/object",
            "the object must be a global ID such as `stube:files:folder:<uuid>`",
        )])
    })
}

/// The account subject `text` names.
fn parse_account(text: &str) -> Result<AccountId, Problem> {
    let subject = text.parse::<ObjectRef>().map_err(|_| {
        Problem::validation([FieldError::new(
            "/subject",
            "the subject must be a global ID such as `stube:core:account:<uuid>`",
        )])
    })?;
    if subject.type_name != "core/account" {
        return Err(Problem::validation([FieldError::new(
            "/subject",
            "the subject of an explanation must be an account",
        )]));
    }
    AccountId::from_uuid(subject.id).map_err(|_| {
        Problem::validation([FieldError::new(
            "/subject",
            "the subject must be a version 7 account id",
        )])
    })
}

/// The principal an account evaluates as, without a request of its own (an explanation,
/// a bulk check): the account with its membership role in the household (design D5).
pub(crate) async fn account_principal(
    tx: &mut stube_sdk::HouseholdTx,
    household: stube_sdk::HouseholdId,
    account: AccountId,
) -> Result<Principal, Problem> {
    let role: Option<String> = sqlx::query_scalar(
        "SELECT role FROM core.memberships WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household)
    .bind(account.uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut principal =
        Principal::mint(PrincipalKind::User, Jti::new("explain"), Scopes::default())
            .with_account_id(account)
            .with_household_id(household);
    if let Some(role) = role.as_deref().and_then(role_of) {
        principal = principal.with_membership_role(role);
    }
    Ok(principal)
}

fn role_of(role: &str) -> Option<Role> {
    match role {
        "owner" => Some(Role::Owner),
        "admin" => Some(Role::Admin),
        "member" => Some(Role::Member),
        "guest" => Some(Role::Guest),
        _ => None,
    }
}

/// Whether the object's module is on for the household; `core` always is.
async fn module_enabled(
    ctx: &ModuleCtx,
    household: stube_sdk::HouseholdId,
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

/// Refuses a share-link principal: authorization answers are not a link's business
/// (design D9).
fn refuse_link(principal: &Principal) -> Result<(), Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

/// `POST /authz/check`.
async fn check_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<axum::Json<CheckResponse>, Problem> {
    let request: CheckRequest = serde_json::from_slice(&body)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    Ok(axum::Json(
        check(&ctx, &handle, &principal, &request).await?,
    ))
}

/// `GET /authz/audit`.
async fn audit_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    Query(query): Query<AuditQuery>,
) -> Result<axum::Json<AuditPage>, Problem> {
    Ok(axum::Json(audit(&ctx, &handle, &principal, &query).await?))
}

/// The authorization routes of `/api/v1`.
#[must_use]
pub fn routes(handle: &ApiHandle) -> Vec<RouteSpec> {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference("CheckRequest"))).into(),
    );
    let check_op = OperationBuilder::new()
        .operation_id(Some("checkAuthz"))
        .tag("authz")
        .request_body(Some(body))
        .response("200", described("The check's answer", "CheckResponse"))
        .build();
    let audit_op = OperationBuilder::new()
        .operation_id(Some("listAuthzAudit"))
        .tag("authz")
        .parameter(query_parameter(
            "object",
            "Only entries about this object, as a global ID",
            Type::String,
        ))
        .parameter(query_parameter(
            "cursor",
            "The `next_cursor` of the previous page",
            Type::String,
        ))
        .parameter(query_parameter("limit", "The page size", Type::Integer))
        .response("200", described("The household's audit log", "AuditPage"))
        .build();
    let components = components();
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            CHECK_PATH,
            post(check_route).layer(Extension(handle.clone())),
            check_op,
        )
        .with_meta(
            RouteMeta::rest(&Method::POST)
                // A read, whatever the method: the design's check table (D15).
                .with_scope(ScopeLevel::Read)
                .with_idempotency(IdempotencyMode::None),
        )
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::GET,
            AUDIT_PATH,
            get(audit_route).layer(Extension(handle.clone())),
            audit_op,
        )
        .with_meta(RouteMeta::rest(&Method::GET).with_extra_scope("core:admin"))
        .with_components(components),
    ]
}

/// The `{id}` of a path that names a core object of this `kind`.
pub(crate) fn id_parameter(kind: &str) -> Parameter {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some(format!(
        "The {kind}'s full ID, `stube:core:{kind}:<uuid>`; the UUID alone is not found"
    ));
    id.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    id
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
fn described(description: &str, name: &str) -> Response {
    let mut response = Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference(name))).into(),
    );
    response
}

/// The schemas the two operations reference.
fn components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    for (name, schema) in [
        ("CheckRequest", CheckRequest::schema()),
        ("CheckResponse", CheckResponse::schema()),
        ("AuditItem", AuditItem::schema()),
        ("AuditPage", AuditPage::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::principal::{Jti, PrincipalKind, Scopes};
    use stube_sdk::{AccountId, CoreProblem, Principal};
    use uuid::Uuid;

    use super::{Api, ApiHandle, AuditQuery, CheckRequest, audit, check};
    use crate::engine::Engine;
    use crate::test_support::{Fixture, context, link_principal, test_schema};
    use crate::test_support::{ReadingModules, context_over};

    #[test]
    fn share_events_are_not_client_visible() {
        for type_ in super::share_event_types() {
            assert!(!type_.client_visible, "{} names accounts", type_.type_);
        }
    }

    fn folder() -> ObjectRef {
        ObjectRef::new("files/folder", Uuid::now_v7())
    }

    fn handle() -> ApiHandle {
        let handle = ApiHandle::default();
        handle.set(Api::new(Arc::new(Engine::new(Arc::new(test_schema())))));
        handle
    }

    fn request(permission: &str, object: &ObjectRef) -> CheckRequest {
        CheckRequest {
            permission: permission.to_owned(),
            object: object.to_string(),
            explain: false,
            subject: None,
        }
    }

    /// Grants `member` the `relation` on `object` as `actor`.
    async fn grant(
        fx: &Fixture,
        household: stube_sdk::HouseholdId,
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

    #[tokio::test]
    async fn self_check_returns_allowed() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let admin = fx.member(h, "admin").await;
        let alice = fx.member(h, "member").await;
        let f = folder();
        grant(&fx, h, &admin, &alice, &f, "viewer").await;

        let answer = check(&context(&fx, &[]), &handle(), &alice, &request("view", &f))
            .await
            .unwrap();

        assert!(answer.allowed);
        assert!(answer.tree.is_none());
    }

    #[tokio::test]
    async fn unseen_and_nonexistent_objects_both_false() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let alice = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);

        let unseen = check(&ctx, &handle(), &alice, &request("view", &folder()))
            .await
            .unwrap();
        assert!(!unseen.allowed);

        let nonexistent = check(&ctx, &handle(), &alice, &request("view", &folder()))
            .await
            .unwrap();
        assert!(
            !nonexistent.allowed,
            "a folder with no tuples grants nothing"
        );
    }

    #[tokio::test]
    async fn malformed_object_is_400_validation_with_pointer() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let alice = fx.member(h, "member").await;
        let mut request = request("view", &folder());
        request.object = "not-a-global-id".to_owned();

        let problem = check(&context(&fx, &[]), &handle(), &alice, &request)
            .await
            .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Validation.type_uri());
        assert_eq!(problem.extensions()["errors"][0]["pointer"], "/object");
    }

    #[tokio::test]
    async fn link_principal_is_403() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let link = link_principal(h);

        let problem = check(
            &context(&fx, &[]),
            &handle(),
            &link,
            &request("view", &folder()),
        )
        .await
        .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Forbidden.type_uri());
    }

    #[tokio::test]
    async fn household_less_token_is_403_household_required() {
        let fx = Fixture::new().await;
        let principal = Principal::mint(
            PrincipalKind::User,
            Jti::new("instance-admin"),
            Scopes::default(),
        )
        .with_account_id(AccountId::new());

        let problem = check(
            &context(&fx, &[]),
            &handle(),
            &principal,
            &request("view", &folder()),
        )
        .await
        .unwrap_err();

        assert_eq!(
            problem.type_uri(),
            CoreProblem::HouseholdRequired.type_uri()
        );
    }

    #[tokio::test]
    async fn disabled_module_object_is_404() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let alice = fx.member(h, "member").await;
        let album = ObjectRef::new("photos/album", Uuid::now_v7());

        let problem = check(
            &context(&fx, &["photos"]),
            &handle(),
            &alice,
            &request("view", &album),
        )
        .await
        .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::NotFound.type_uri());
    }

    #[tokio::test]
    async fn admin_explains_member_denial_with_household_node_false() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let admin = fx.member(h, "admin").await;
        let member = fx.member(h, "member").await;
        let f = folder();
        let mut request = request("share", &f);
        request.explain = true;
        request.subject =
            Some(ObjectRef::new("core/account", member.account_id().unwrap().uuid()).to_string());

        let answer = check(&context(&fx, &[]), &handle(), &admin, &request)
            .await
            .unwrap();

        assert!(!answer.allowed);
        let tree = answer.tree.expect("explain returns the tree");
        let household = find(
            &tree,
            &ObjectRef::new("core/household", h.uuid()).to_string(),
            "manage",
        )
        .expect("the walk evaluates `household:manage`");
        assert!(!household.allowed);
    }

    #[tokio::test]
    async fn member_explain_is_403_forbidden() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let alice = fx.member(h, "member").await;
        let mut request = request("view", &folder());
        request.explain = true;

        let problem = check(&context(&fx, &[]), &handle(), &alice, &request)
            .await
            .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Forbidden.type_uri());
    }

    /// Appends an audit entry by `actor` about `object` at `occurred_at`.
    async fn insert_audit(
        fx: &Fixture,
        household: stube_sdk::HouseholdId,
        actor: &Principal,
        id: Uuid,
        occurred_at: &str,
        object: &ObjectRef,
    ) {
        let mut tx = fx.tx(household).await;
        sqlx::query(
            "INSERT INTO core.authz_audit \
               (id, household_id, occurred_at, actor_type, actor_id, action, object_type, \
                object_id, relation) \
             VALUES ($1, $2, $3::timestamptz, 'account', $4, 'tuple.added', $5, $6, 'viewer')",
        )
        .bind(id)
        .bind(household)
        .bind(occurred_at)
        .bind(actor.account_id().unwrap().uuid())
        .bind(&object.type_name)
        .bind(object.id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn admin_reads_audit_newest_first() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let admin = fx.member(h, "admin").await;
        let f = folder();
        let older = Uuid::now_v7();
        let newer = Uuid::now_v7();
        insert_audit(&fx, h, &admin, older, "2026-01-01T00:00:00Z", &f).await;
        insert_audit(&fx, h, &admin, newer, "2026-01-02T00:00:00Z", &f).await;

        let page = audit(
            &context(&fx, &[]),
            &handle(),
            &admin,
            &AuditQuery::default(),
        )
        .await
        .unwrap();

        assert_eq!(page.items.len(), 2, "{page:?}");
        assert_eq!(page.items[0].id, newer.hyphenated().to_string());
        assert_eq!(page.items[1].id, older.hyphenated().to_string());
    }

    #[tokio::test]
    async fn disabled_module_entries_are_omitted() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let admin = fx.member(h, "admin").await;
        let visible = folder();
        let album = ObjectRef::new("photos/album", Uuid::now_v7());
        insert_audit(
            &fx,
            h,
            &admin,
            Uuid::now_v7(),
            "2026-01-01T00:00:00Z",
            &visible,
        )
        .await;
        insert_audit(
            &fx,
            h,
            &admin,
            Uuid::now_v7(),
            "2026-01-02T00:00:00Z",
            &album,
        )
        .await;

        let page = audit(
            &context(&fx, &["photos"]),
            &handle(),
            &admin,
            &AuditQuery::default(),
        )
        .await
        .unwrap();

        assert_eq!(page.items.len(), 1, "{page:?}");
        assert_eq!(page.items[0].object, visible.to_string());
    }

    #[tokio::test]
    async fn the_audit_list_takes_one_connection_at_a_time() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let admin = fx.member(h, "admin").await;
        let db = fx.db().clone();
        let ctx = context_over(&fx, Arc::new(ReadingModules(db.clone())));
        // One of the pool's five connections is left.
        let mut busy = Vec::new();
        for _ in 0..4 {
            busy.push(db.instance_tx().await.unwrap());
        }

        audit(&ctx, &handle(), &admin, &AuditQuery::default())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn member_reading_audit_is_403() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let alice = fx.member(h, "member").await;

        let problem = audit(
            &context(&fx, &[]),
            &handle(),
            &alice,
            &AuditQuery::default(),
        )
        .await
        .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Forbidden.type_uri());
    }

    /// The first node evaluating `name` on `object`.
    fn find<'a>(
        node: &'a super::TraceNode,
        object: &str,
        name: &str,
    ) -> Option<&'a super::TraceNode> {
        if node.object == object && node.name == name {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| find(child, object, name))
    }
}
