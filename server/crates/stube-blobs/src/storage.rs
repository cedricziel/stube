//! Storage usage and quota administration (design decisions 4 and 5, tasks 14.1 and
//! 14.2): the caller's own usage, the household's figures for its managers, the account
//! quotas managers set for members, and the household quota instance admins set.
//!
//! Quota rows live in `core.storage_quotas` and usage in `core.storage_usage`; both are
//! tenant-isolated, so every read and write runs in a `HouseholdTx` of the household it
//! concerns. Instance scope may not insert, which is why the instance-admin route writes
//! through the target household's transaction.

use axum::extract::{Path, State};
use axum::routing::{get, put};
use axum::{Extension, Json};
use http::{HeaderValue, Method, StatusCode};
use serde::{Deserialize, Serialize};
use stube_sdk::authz::ObjectRef;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::request_body::{RequestBody, RequestBodyBuilder};
use stube_sdk::openapi::openapi::response::Response as ApiResponse;
use stube_sdk::openapi::openapi::schema::{ArrayBuilder, ObjectBuilder, Schema, SchemaType, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{
    AccountId, CoreProblem, HouseholdId, ModuleCtx, Page, Principal, Problem, RouteMeta, RouteSpec,
    ScopeLevel, TxScope,
};
use time::Duration;

use crate::api::BlobsApiHandle;
use crate::config::Quota;
use crate::declare::path_parameter;
use crate::usage::DefaultQuotas;

/// How recent `auth_time` must be for an instance-admin quota change (RFC 9470).
pub const STEP_UP_MAX_AGE: Duration = Duration::minutes(10);

/// The core permission that lets a principal see and set its household's quotas.
const MANAGE: &str = "manage";

/// One usage level: bytes held and bytes reserved for open uploads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = StorageLevel)]
pub struct Level {
    /// The logical bytes the account holds, or the household's physical bytes.
    pub used_bytes: i64,
    /// Bytes reserved by open uploads at that level.
    pub reserved_bytes: i64,
    /// The quota in bytes; `null` when unlimited.
    pub limit_bytes: Option<i64>,
}

/// The body of `GET /storage/usage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = StorageUsage)]
pub struct Usage {
    /// The caller's own usage.
    pub account: Level,
    /// The household's physical usage; `null` without `core/household#manage`.
    pub household: Option<Level>,
}

/// One item of `GET /storage/quotas`: a member's quota and usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct AccountQuota {
    /// The member.
    #[schema(value_type = String)]
    pub account_id: AccountId,
    /// The quota in bytes; `null` when unlimited.
    pub limit_bytes: Option<i64>,
    /// The logical bytes the member holds.
    pub used_bytes: i64,
    /// Bytes reserved by the member's open uploads.
    pub reserved_bytes: i64,
}

/// The body of the household-quota responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct HouseholdQuota {
    /// The household.
    #[schema(value_type = String)]
    pub household_id: HouseholdId,
    /// The quota in bytes.
    pub limit_bytes: i64,
}

/// The body of a quota `PUT`.
#[derive(Debug, Deserialize, ToSchema)]
#[schema(as = QuotaLimit)]
#[serde(deny_unknown_fields)]
struct Limit {
    /// The quota in bytes, zero or more.
    #[schema(minimum = 0)]
    limit_bytes: i64,
}

/// The page of quotas, as [`Page`] writes it.
fn account_quotas_schema() -> Schema {
    ObjectBuilder::new()
        .property(
            "items",
            ArrayBuilder::new().items(Ref::from_schema_name("AccountQuota")),
        )
        .required("items")
        .property(
            "next_cursor",
            ObjectBuilder::new()
                .schema_type(SchemaType::from_iter([Type::String, Type::Null]))
                .description(Some("Always `null`: one page lists every member")),
        )
        .required("next_cursor")
        .build()
        .into()
}

/// The `OpenAPI` components of the storage routes.
fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("StorageLevel", Level::schema()),
        ("StorageUsage", Usage::schema()),
        ("AccountQuota", AccountQuota::schema()),
        ("AccountQuotas", account_quotas_schema().into()),
        ("HouseholdQuota", HouseholdQuota::schema()),
        ("QuotaLimit", Limit::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

/// JSON content of the component `name`.
fn content(name: &str) -> Content {
    Content::new(Some(Ref::from_schema_name(name)))
}

/// The JSON answer `name`.
fn answer(description: &str, name: &str) -> ApiResponse {
    ApiResponse::builder()
        .description(description)
        .content("application/json", content(name))
        .build()
}

/// The body of a quota `PUT`.
fn limit_body() -> RequestBody {
    RequestBodyBuilder::new()
        .content("application/json", content("QuotaLimit"))
        .required(Some(Required::True))
        .build()
}

/// The routes, served by the store `handle` holds for its configured default quotas.
#[must_use]
pub fn routes(handle: &BlobsApiHandle) -> Vec<RouteSpec> {
    let account = || {
        path_parameter(
            "account_id",
            "The member's full ID, `stube:core:account:<uuid>`; the UUID alone is not found",
        )
    };
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/storage/usage",
            get(usage_route).layer(Extension(handle.clone())),
            op("getStorageUsage")
                .response(
                    "200",
                    answer(
                        "What the caller holds; the household's usage for its managers",
                        "StorageUsage",
                    ),
                )
                .build(),
        )
        .with_meta(RouteMeta::rest(&Method::GET)),
        RouteSpec::new(
            1,
            Method::GET,
            "/storage/quotas",
            get(quotas_route).layer(Extension(handle.clone())),
            op("listStorageQuotas")
                .response(
                    "200",
                    answer("Every member's quota and usage", "AccountQuotas"),
                )
                .build(),
        )
        .with_meta(RouteMeta::rest(&Method::GET).with_extra_scope("core:admin")),
        RouteSpec::new(
            1,
            Method::PUT,
            "/storage/quotas/accounts/{account_id}",
            put(set_account_quota_route).layer(Extension(handle.clone())),
            op("setAccountQuota")
                .parameter(account())
                .request_body(Some(limit_body()))
                .response(
                    "200",
                    answer("The member's new quota and usage", "AccountQuota"),
                )
                .build(),
        )
        .with_meta(RouteMeta::rest(&Method::PUT).with_extra_scope("core:admin")),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/storage/quotas/accounts/{account_id}",
            axum::routing::delete(delete_account_quota_route).layer(Extension(handle.clone())),
            op("deleteAccountQuota")
                .parameter(account())
                .response("204", ApiResponse::new("The member has the default quota"))
                .build(),
        )
        .with_meta(RouteMeta::rest(&Method::DELETE).with_extra_scope("core:admin")),
    ]
    .into_iter()
    .chain(household_routes(handle))
    .map(|route| route.with_components(components()))
    .collect()
}

/// The instance admin's routes of a household's quota.
fn household_routes(handle: &BlobsApiHandle) -> Vec<RouteSpec> {
    let household = || {
        path_parameter(
            "household_id",
            "The household's full ID, `stube:core:household:<uuid>`; the UUID alone is not found",
        )
    };
    vec![
        RouteSpec::new(
            1,
            Method::PUT,
            "/admin/households/{household_id}/quota",
            put(set_household_quota_route).layer(Extension(handle.clone())),
            op("setHouseholdQuota")
                .parameter(household())
                .request_body(Some(limit_body()))
                .response("200", answer("The household's new quota", "HouseholdQuota"))
                .build(),
        )
        .with_meta(
            RouteMeta::rest(&Method::PUT)
                .with_scope(ScopeLevel::ExtraOnly)
                .with_extra_scope("instance:admin"),
        ),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/admin/households/{household_id}/quota",
            axum::routing::delete(delete_household_quota_route).layer(Extension(handle.clone())),
            op("deleteHouseholdQuota")
                .parameter(household())
                .response(
                    "204",
                    ApiResponse::new("The household has the default quota"),
                )
                .build(),
        )
        .with_meta(
            RouteMeta::rest(&Method::DELETE)
                .with_scope(ScopeLevel::ExtraOnly)
                .with_extra_scope("instance:admin"),
        ),
    ]
}

/// A storage operation.
fn op(id: &str) -> OperationBuilder {
    OperationBuilder::new()
        .operation_id(Some(id))
        .tag("storage")
}

/// The default limit of `scope`, when the configuration sets one.
fn default_limit(defaults: DefaultQuotas, scope: stube_sdk::QuotaScope) -> Option<i64> {
    let quota = match scope {
        stube_sdk::QuotaScope::Account => defaults.account,
        _ => defaults.household,
    };
    match quota {
        Quota::Unlimited => None,
        Quota::Bytes(bytes) => Some(i64::try_from(bytes).unwrap_or(i64::MAX)),
    }
}

/// The usage of one level (`account` `None` for the household) in `household`.
async fn level(
    tx: &mut HouseholdTx,
    household: HouseholdId,
    account: Option<AccountId>,
    default: Option<i64>,
) -> Result<Level, Problem> {
    let usage: Option<(i64, i64)> = sqlx::query_as(
        "SELECT used_bytes, reserved_bytes FROM core.storage_usage \
         WHERE household_id = $1 AND account_id IS NOT DISTINCT FROM $2",
    )
    .bind(household.uuid())
    .bind(account.map(|a| a.uuid()))
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let quota: Option<i64> = sqlx::query_scalar(
        "SELECT limit_bytes FROM core.storage_quotas \
         WHERE household_id = $1 AND account_id IS NOT DISTINCT FROM $2",
    )
    .bind(household.uuid())
    .bind(account.map(|a| a.uuid()))
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let (used_bytes, reserved_bytes) = usage.unwrap_or((0, 0));
    Ok(Level {
        used_bytes,
        reserved_bytes,
        limit_bytes: quota.or(default),
    })
}

/// Whether `principal` holds `manage` on `household`.
async fn can_manage(
    ctx: &ModuleCtx,
    principal: &Principal,
    household: HouseholdId,
) -> Result<bool, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let allowed = ctx
        .authz()?
        .check(
            &mut tx,
            principal,
            MANAGE,
            &ObjectRef::new("core/household", household.uuid()),
        )
        .await?;
    tx.rollback().await?;
    Ok(allowed)
}

/// [`can_manage`] or `forbidden`.
async fn require_manage(
    ctx: &ModuleCtx,
    principal: &Principal,
    household: HouseholdId,
) -> Result<(), Problem> {
    if can_manage(ctx, principal, household).await? {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::Forbidden))
    }
}

/// The caller's usage; the household's figures only with `manage`.
///
/// # Errors
///
/// `household-required` for a token bound to no household, `internal` on a database
/// failure.
pub async fn usage(
    ctx: &ModuleCtx,
    handle: &BlobsApiHandle,
    principal: &Principal,
) -> Result<Usage, Problem> {
    let defaults = handle.get()?.settings().quotas;
    let scope = TxScope::from_principal(principal)?;
    let household = scope.household();
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let manage = can_manage(ctx, principal, household).await?;
    let mut tx = ctx.begin(&scope).await?;
    let own = level(
        &mut tx,
        household,
        Some(account),
        default_limit(defaults, stube_sdk::QuotaScope::Account),
    )
    .await?;
    let household_level = if manage {
        Some(
            level(
                &mut tx,
                household,
                None,
                default_limit(defaults, stube_sdk::QuotaScope::Household),
            )
            .await?,
        )
    } else {
        None
    };
    tx.rollback().await?;
    Ok(Usage {
        account: own,
        household: household_level,
    })
}

/// Every member's quota and usage; managers only.
///
/// # Errors
///
/// `household-required`, `forbidden` without `manage`, or `internal`.
pub async fn quotas(
    ctx: &ModuleCtx,
    handle: &BlobsApiHandle,
    principal: &Principal,
) -> Result<Page<AccountQuota>, Problem> {
    let defaults = handle.get()?.settings().quotas;
    let scope = TxScope::from_principal(principal)?;
    let household = scope.household();
    require_manage(ctx, principal, household).await?;
    let mut tx = ctx.begin(&scope).await?;
    let rows: Vec<(AccountId, i64, i64, Option<i64>)> = sqlx::query_as(
        "SELECT m.account_id, COALESCE(u.used_bytes, 0), COALESCE(u.reserved_bytes, 0), \
                q.limit_bytes \
           FROM core.memberships m \
           LEFT JOIN core.storage_usage u \
             ON u.household_id = m.household_id AND u.account_id = m.account_id \
           LEFT JOIN core.storage_quotas q \
             ON q.household_id = m.household_id AND q.account_id = m.account_id \
          WHERE m.household_id = $1 ORDER BY m.created_at, m.account_id",
    )
    .bind(household.uuid())
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.rollback().await?;
    let default = default_limit(defaults, stube_sdk::QuotaScope::Account);
    let items = rows
        .into_iter()
        .map(
            |(account_id, used_bytes, reserved_bytes, quota)| AccountQuota {
                account_id,
                limit_bytes: quota.or(default),
                used_bytes,
                reserved_bytes,
            },
        )
        .collect();
    Ok(Page {
        items,
        next_cursor: None,
    })
}

/// The validation problem of a negative quota.
fn valid_limit(limit: i64) -> Result<i64, Problem> {
    if limit < 0 {
        return Err(Problem::validation([stube_sdk::FieldError::new(
            "/limit_bytes",
            "must be zero or more",
        )]));
    }
    Ok(limit)
}

/// Whether `account` is a member of `household`, in `tx`.
async fn is_member(
    tx: &mut HouseholdTx,
    household: HouseholdId,
    account: AccountId,
) -> Result<bool, Problem> {
    let member: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM core.memberships WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household.uuid())
    .bind(account.uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(member.is_some())
}

/// Sets `account`'s quota in the principal's household; managers only.
///
/// # Errors
///
/// `validation` for a negative limit, `household-required`, `forbidden` without
/// `manage`, `not-found` for an account outside the household, or `internal`.
pub async fn set_account_quota(
    ctx: &ModuleCtx,
    handle: &BlobsApiHandle,
    principal: &Principal,
    account: AccountId,
    limit: i64,
) -> Result<AccountQuota, Problem> {
    let limit = valid_limit(limit)?;
    let defaults = handle.get()?.settings().quotas;
    let scope = TxScope::from_principal(principal)?;
    let household = scope.household();
    require_manage(ctx, principal, household).await?;
    let mut tx = ctx.begin(&scope).await?;
    if !is_member(&mut tx, household, account).await? {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let updated_by = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    sqlx::query(
        "INSERT INTO core.storage_quotas \
           (household_id, account_id, limit_bytes, updated_at, updated_by) \
         VALUES ($1, $2, $3, now(), $4) \
         ON CONFLICT (household_id, account_id) DO UPDATE SET \
           limit_bytes = EXCLUDED.limit_bytes, \
           updated_at = CASE WHEN storage_quotas.limit_bytes IS DISTINCT FROM \
                                    EXCLUDED.limit_bytes THEN now() \
                             ELSE storage_quotas.updated_at END, \
           updated_by = CASE WHEN storage_quotas.limit_bytes IS DISTINCT FROM \
                                  EXCLUDED.limit_bytes THEN EXCLUDED.updated_by \
                             ELSE storage_quotas.updated_by END",
    )
    .bind(household.uuid())
    .bind(account.uuid())
    .bind(limit)
    .bind(updated_by.uuid())
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let item = level(
        &mut tx,
        household,
        Some(account),
        default_limit(defaults, stube_sdk::QuotaScope::Account),
    )
    .await?;
    tx.commit().await?;
    Ok(AccountQuota {
        account_id: account,
        limit_bytes: item.limit_bytes,
        used_bytes: item.used_bytes,
        reserved_bytes: item.reserved_bytes,
    })
}

/// Clears `account`'s quota; managers only.
///
/// # Errors
///
/// `household-required`, `forbidden` without `manage`, `not-found` for an account outside
/// the household, or `internal`.
pub async fn delete_account_quota(
    ctx: &ModuleCtx,
    principal: &Principal,
    account: AccountId,
) -> Result<(), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let household = scope.household();
    require_manage(ctx, principal, household).await?;
    let mut tx = ctx.begin(&scope).await?;
    if !is_member(&mut tx, household, account).await? {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    sqlx::query("DELETE FROM core.storage_quotas WHERE household_id = $1 AND account_id = $2")
        .bind(household.uuid())
        .bind(account.uuid())
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    Ok(())
}

/// `step-up-required` unless the principal authenticated recently enough.
fn stepped_up(principal: &Principal) -> Result<(), Problem> {
    let fresh = principal
        .auth_time()
        .is_some_and(|at| time::OffsetDateTime::now_utc() - at <= STEP_UP_MAX_AGE);
    if fresh {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::StepUpRequired).with_header(
            http::header::WWW_AUTHENTICATE,
            HeaderValue::from_static(
                "Bearer error=\"insufficient_user_authentication\", max_age=600",
            ),
        ))
    }
}

/// The instance-admin check of a household-quota change: the flag and step-up.
fn require_instance_admin(principal: &Principal) -> Result<(), Problem> {
    if !principal.is_instance_admin() {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    stepped_up(principal)
}

/// The target household of an instance-admin quota change, in its own transaction.
async fn household_scope(ctx: &ModuleCtx, household: HouseholdId) -> Result<HouseholdTx, Problem> {
    let scope = TxScope::for_job(household, "core.storage-quota");
    let mut tx = ctx.begin(&scope).await?;
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM core.households WHERE id = $1 AND deleted_at IS NULL")
            .bind(household.uuid())
            .fetch_optional(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
    if exists.is_none() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    Ok(tx)
}

/// Sets the household's quota; instance admins only, with step-up.
///
/// # Errors
///
/// `validation` for a negative limit, `forbidden` without `instance:admin`,
/// `step-up-required` for a stale authentication, `not-found` for an unknown household,
/// or `internal`.
pub async fn set_household_quota(
    ctx: &ModuleCtx,
    principal: &Principal,
    household: HouseholdId,
    limit: i64,
) -> Result<HouseholdQuota, Problem> {
    let limit = valid_limit(limit)?;
    require_instance_admin(principal)?;
    let updated_by = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let mut tx = household_scope(ctx, household).await?;
    sqlx::query(
        "INSERT INTO core.storage_quotas \
           (household_id, account_id, limit_bytes, updated_at, updated_by) \
         VALUES ($1, NULL, $2, now(), $3) \
         ON CONFLICT (household_id, account_id) DO UPDATE SET \
           limit_bytes = EXCLUDED.limit_bytes, \
           updated_at = CASE WHEN storage_quotas.limit_bytes IS DISTINCT FROM \
                                    EXCLUDED.limit_bytes THEN now() \
                             ELSE storage_quotas.updated_at END, \
           updated_by = CASE WHEN storage_quotas.limit_bytes IS DISTINCT FROM \
                                  EXCLUDED.limit_bytes THEN EXCLUDED.updated_by \
                             ELSE storage_quotas.updated_by END",
    )
    .bind(household.uuid())
    .bind(limit)
    .bind(updated_by.uuid())
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    Ok(HouseholdQuota {
        household_id: household,
        limit_bytes: limit,
    })
}

/// Clears the household's quota; instance admins only, with step-up.
///
/// # Errors
///
/// As [`set_household_quota`], and `internal`.
pub async fn delete_household_quota(
    ctx: &ModuleCtx,
    principal: &Principal,
    household: HouseholdId,
) -> Result<(), Problem> {
    require_instance_admin(principal)?;
    let mut tx = household_scope(ctx, household).await?;
    sqlx::query("DELETE FROM core.storage_quotas WHERE household_id = $1 AND account_id IS NULL")
        .bind(household.uuid())
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    Ok(())
}

/// `GET /storage/usage`.
async fn usage_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<BlobsApiHandle>,
    principal: HouseholdPrincipal,
) -> Result<Json<Usage>, Problem> {
    Ok(Json(usage(&ctx, &handle, &principal).await?))
}

/// `GET /storage/quotas`.
async fn quotas_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<BlobsApiHandle>,
    principal: HouseholdPrincipal,
) -> Result<Json<Page<AccountQuota>>, Problem> {
    Ok(Json(quotas(&ctx, &handle, &principal).await?))
}

/// The account a quota path names; an id that is no account id names nothing.
fn account_path(id: &str) -> Result<AccountId, Problem> {
    id.parse().map_err(|_| Problem::core(CoreProblem::NotFound))
}

/// The household a quota path names.
fn household_path(id: &str) -> Result<HouseholdId, Problem> {
    id.parse().map_err(|_| Problem::core(CoreProblem::NotFound))
}

/// The parsed body of a quota `PUT`.
fn limit(body: &axum::body::Bytes) -> Result<i64, Problem> {
    let request: Limit = serde_json::from_slice(body)
        .map_err(|e| Problem::validation([stube_sdk::FieldError::new("", e.to_string())]))?;
    Ok(request.limit_bytes)
}

/// `PUT /storage/quotas/accounts/{account_id}`.
async fn set_account_quota_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<BlobsApiHandle>,
    principal: HouseholdPrincipal,
    Path(account): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<AccountQuota>, Problem> {
    let account = account_path(&account)?;
    let limit = limit(&body)?;
    Ok(Json(
        set_account_quota(&ctx, &handle, &principal, account, limit).await?,
    ))
}

/// `DELETE /storage/quotas/accounts/{account_id}`.
async fn delete_account_quota_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(account): Path<String>,
) -> Result<StatusCode, Problem> {
    delete_account_quota(&ctx, &principal, account_path(&account)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /admin/households/{household_id}/quota`.
async fn set_household_quota_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(household): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<HouseholdQuota>, Problem> {
    let household = household_path(&household)?;
    let limit = limit(&body)?;
    Ok(Json(
        set_household_quota(&ctx, &principal, household, limit).await?,
    ))
}

/// `DELETE /admin/households/{household_id}/quota`.
async fn delete_household_quota_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(household): Path<String>,
) -> Result<StatusCode, Problem> {
    delete_household_quota(&ctx, &principal, household_path(&household)?).await?;
    Ok(StatusCode::NO_CONTENT)
}
