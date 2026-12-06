//! `/households` and `/household`: creating households, and the current
//! household and its members (the `accounts` spec). Every household route
//! asks `Authz` for its `core/household` permission (design.md §11).

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Extension, Json};
use http::{HeaderMap, Method, StatusCode, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    AccountId, CoreProblem, ETag, HouseholdId, IfMatch, ModuleCtx, Principal, Problem, Role,
};
use time::OffsetDateTime;

use super::{ApiHandle, Route, account_of, account_problem, authorize, json, own_scope, permitted};
use crate::config::HouseholdCreation;
use crate::household::{HouseholdInfo, Member};

pub(super) fn routes() -> Vec<Route> {
    vec![
        (Method::POST, "/households", "createHousehold", post(create)),
        (Method::GET, "/household", "getHousehold", get(read)),
        (
            Method::PATCH,
            "/household",
            "updateHousehold",
            patch(rename),
        ),
        (
            Method::DELETE,
            "/household",
            "deleteHousehold",
            delete(remove),
        ),
        (
            Method::GET,
            "/household/members",
            "listHouseholdMembers",
            get(members),
        ),
        (
            Method::PATCH,
            "/household/members/{id}",
            "updateHouseholdMember",
            patch(change_role),
        ),
        (
            Method::DELETE,
            "/household/members/{id}",
            "removeHouseholdMember",
            delete(remove_member),
        ),
    ]
}

#[derive(Serialize)]
struct HouseholdBody<'a> {
    id: HouseholdId,
    name: &'a str,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

fn etag(household: &HouseholdInfo) -> ETag {
    ETag::strong(household.version.unsigned_abs())
}

fn with_etag(status: StatusCode, household: &HouseholdInfo) -> Response {
    (
        status,
        [(header::ETAG, etag(household).header_value())],
        Json(HouseholdBody {
            id: household.id,
            name: &household.name,
            created_at: household.created_at,
        }),
    )
        .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Name {
    name: String,
}

/// `POST /households`: instance admins, or everyone when
/// `identity.household_creation` is `anyone`.
async fn create(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<Response, Problem> {
    let services = handle.get()?;
    let account = account_of(&principal)?;
    own_scope(&principal, "core:write")?;
    let Name { name } = json(&body)?;
    // Under `admins`, the token must carry `instance:admin` (a household
    // token of an admin's account, such as a third-party tool's, does not
    // do), and the account must still be an instance admin.
    let may_create = services.household_creation == HouseholdCreation::Anyone
        || (principal.is_instance_admin()
            && services
                .accounts
                .get(account)
                .await
                .map_err(account_problem)?
                .is_some_and(|a| a.instance_admin));
    if !may_create {
        return Err(Problem::core(CoreProblem::Forbidden)
            .with_detail("only instance administrators may create households"));
    }
    let created = services
        .accounts
        .create_household(account, &name)
        .await
        .map_err(account_problem)?;
    Ok(with_etag(
        StatusCode::CREATED,
        &current(&handle, created.id).await?,
    ))
}

async fn current(handle: &ApiHandle, household: HouseholdId) -> Result<HouseholdInfo, Problem> {
    handle
        .get()?
        .households
        .get(household)
        .await
        .map_err(account_problem)?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

async fn read(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Response, Problem> {
    let household = authorize(&ctx, &principal, "view").await?;
    Ok(with_etag(
        StatusCode::OK,
        &current(&handle, household).await?,
    ))
}

async fn rename(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    if_match: IfMatch,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Problem> {
    let household = authorize(&ctx, &principal, "manage").await?;
    // A rename without a precondition, or with `*`, would undo another
    // admin's edit.
    let blind = headers
        .get(header::IF_MATCH)
        .is_none_or(|value| value.as_bytes().trim_ascii() == b"*");
    if blind {
        return Err(Problem::core(CoreProblem::PreconditionFailed)
            .with_detail("PATCH /household needs If-Match with the household's ETag"));
    }
    let Name { name } = json(&body)?;
    let info = current(&handle, household).await?;
    if_match.check(&etag(&info))?;
    let renamed = handle
        .get()?
        .households
        .rename(household, info.version, &name)
        .await
        .map_err(account_problem)?;
    Ok(with_etag(StatusCode::OK, &renamed))
}

async fn remove(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<StatusCode, Problem> {
    let household = authorize(&ctx, &principal, "delete").await?;
    let services = handle.get()?;
    services.stepped_up(&principal).await?;
    services
        .households
        .delete(household)
        .await
        .map_err(account_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct MemberBody {
    id: AccountId,
    username: String,
    display_name: String,
    /// Shown to owners and admins only.
    email: Option<String>,
    role: Role,
}

impl MemberBody {
    fn new(member: Member, show_email: bool) -> Self {
        Self {
            id: member.id,
            username: member.username,
            display_name: member.display_name,
            email: member.email.filter(|_| show_email),
            role: member.role,
        }
    }
}

async fn members(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let household = authorize(&ctx, &principal, "view_members").await?;
    let (_, show_email) = permitted(&ctx, &principal, "manage_members").await?;
    let items: Vec<MemberBody> = handle
        .get()?
        .households
        .members(household)
        .await
        .map_err(account_problem)?
        .into_iter()
        .map(|m| MemberBody::new(m, show_email))
        .collect();
    Ok(Json(json!({ "items": items, "next_cursor": null })))
}

/// The member a path names; an id that is no account id names no member.
fn target(id: &str) -> Result<AccountId, Problem> {
    id.parse().map_err(|_| Problem::core(CoreProblem::NotFound))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleChange {
    role: Role,
}

async fn change_role(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<MemberBody>, Problem> {
    let household = authorize(&ctx, &principal, "manage_members").await?;
    let RoleChange { role } = json(&body)?;
    if matches!(role, Role::Owner | Role::Admin) {
        authorize(&ctx, &principal, "manage_owners").await?;
    }
    let target = target(&id)?;
    let actor = account_of(&principal)?;
    let services = handle.get()?;
    // Read before the change: a removal right after it must not turn the
    // applied change into a 404.
    let mut member = services
        .households
        .member(household, target)
        .await
        .map_err(account_problem)?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    // `Accounts` repeats the role rules under lock: the target's current
    // role decides too, and the last owner stays.
    services
        .accounts
        .change_role(household, actor, target, role)
        .await
        .map_err(account_problem)?;
    member.role = role;
    // An owner who demoted themselves no longer sees emails.
    let show_email = target != actor || matches!(role, Role::Owner | Role::Admin);
    Ok(Json(MemberBody::new(member, show_email)))
}

async fn remove_member(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    let actor = account_of(&principal)?;
    // Leaving needs only membership; removing someone else needs
    // `manage_members` (and `Accounts` checks the target's role).
    let household = authorize(&ctx, &principal, "view").await?;
    let target = target(&id)?;
    if target != actor {
        authorize(&ctx, &principal, "manage_members").await?;
    }
    handle
        .get()?
        .accounts
        .remove_member(household, actor, target)
        .await
        .map_err(account_problem)?;
    Ok(StatusCode::NO_CONTENT)
}
