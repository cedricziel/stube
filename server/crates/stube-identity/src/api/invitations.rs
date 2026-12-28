//! `/household/invitations` and `/invitations/accept` (the `accounts` spec,
//! "Invitations"). Owners and admins hold `manage_members`; inviting an
//! owner or admin also needs `manage_owners` (design.md §11) and step-up: such
//! a link outlives the sign-in that made it.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::routing::{delete, get, post};
use axum::{Extension, Json};
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::problem::FieldError;
use stube_sdk::{CoreProblem, HouseholdId, ModuleCtx, Principal, Problem, Role};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{ApiHandle, Route, account_of, account_problem, authorize, json, own_scope};
use crate::invitations::{DEFAULT_VALIDITY_DAYS, Invitation, MAX_USES, MAX_VALIDITY_DAYS};

pub(super) fn routes() -> Vec<Route> {
    vec![
        (
            Method::POST,
            "/household/invitations",
            "createInvitation",
            post(create),
        ),
        (
            Method::GET,
            "/household/invitations",
            "listInvitations",
            get(list),
        ),
        (
            Method::DELETE,
            "/household/invitations/{id}",
            "revokeInvitation",
            delete(revoke),
        ),
        (
            Method::POST,
            "/invitations/accept",
            "acceptInvitation",
            post(accept),
        ),
    ]
}

#[derive(Serialize)]
struct InvitationBody {
    id: Uuid,
    role: Role,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
    max_uses: i32,
    uses: i32,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

impl From<Invitation> for InvitationBody {
    fn from(i: Invitation) -> Self {
        Self {
            id: i.id,
            role: i.role,
            expires_at: i.expires_at,
            max_uses: i.max_uses,
            uses: i.uses,
            created_at: i.created_at,
        }
    }
}

#[derive(Serialize)]
struct CreatedBody {
    #[serde(flatten)]
    invitation: InvitationBody,
    url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewInvitation {
    role: Role,
    expires_in_days: Option<i64>,
    max_uses: Option<i32>,
}

/// `POST /household/invitations`: `ReplaySealed`, since the answer holds
/// the only copy of the link.
async fn create(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<(StatusCode, Json<CreatedBody>), Problem> {
    let household = authorize(&ctx, &principal, "manage_members").await?;
    let new: NewInvitation = json(&body)?;
    if matches!(new.role, Role::Owner | Role::Admin) {
        authorize(&ctx, &principal, "manage_owners").await?;
        handle.get()?.stepped_up(&principal).await?;
    }
    let days = new.expires_in_days.unwrap_or(DEFAULT_VALIDITY_DAYS);
    let max_uses = new.max_uses.unwrap_or(1);
    let mut errors = Vec::new();
    if !(1..=MAX_VALIDITY_DAYS).contains(&days) {
        errors.push(FieldError::new(
            "/expires_in_days",
            format!("from 1 to {MAX_VALIDITY_DAYS} days"),
        ));
    }
    if !(1..=MAX_USES).contains(&max_uses) {
        errors.push(FieldError::new(
            "/max_uses",
            format!("from 1 to {MAX_USES} uses"),
        ));
    }
    if !errors.is_empty() {
        return Err(Problem::validation(errors));
    }
    let created = handle
        .get()?
        .invitations
        .create(household, account_of(&principal)?, new.role, days, max_uses)
        .await
        .map_err(account_problem)?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedBody {
            invitation: created.invitation.into(),
            url: created.url,
        }),
    ))
}

/// `GET /household/invitations`: the pending ones, without tokens.
async fn list(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let household = authorize(&ctx, &principal, "manage_members").await?;
    let items: Vec<InvitationBody> = handle
        .get()?
        .invitations
        .pending(household)
        .await
        .map_err(account_problem)?
        .into_iter()
        .map(Into::into)
        .collect();
    Ok(Json(json!({ "items": items, "next_cursor": null })))
}

async fn revoke(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    let household = authorize(&ctx, &principal, "manage_members").await?;
    let id: Uuid = id
        .parse()
        .map_err(|_| Problem::core(CoreProblem::NotFound))?;
    handle
        .get()?
        .invitations
        .revoke(household, id)
        .await
        .map_err(account_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Acceptance {
    token: String,
}

#[derive(Serialize)]
struct AcceptedBody {
    household_id: HouseholdId,
    role: Role,
}

/// `POST /invitations/accept`: the caller's account joins the household
/// the token names. Every invalid token answers the same `not-found`.
async fn accept(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<Json<AcceptedBody>, Problem> {
    own_scope(&principal, "core:write")?;
    let account = account_of(&principal)?;
    let Acceptance { token } = json(&body)?;
    let accepted = handle
        .get()?
        .invitations
        .accept(&token, account)
        .await
        .map_err(account_problem)?;
    Ok(Json(AcceptedBody {
        household_id: accepted.household,
        role: accepted.role,
    }))
}
