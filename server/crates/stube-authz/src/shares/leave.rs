//! `POST /shares/{id}/leave`: a member leaves a share with the household (change
//! `photos-album-leave-household`). The share stays for everyone else; the engine
//! reads `core.share_declines` wherever it lets a household share grant.

use axum::Extension;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use stube_sdk::authz::{ObjectRef, SubjectRef};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder, Parameter};
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::principal::Role;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{CoreProblem, FieldError, ModuleCtx, Principal, Problem, TxScope};

use super::{
    audience, enabled_modules, format_optional, is_on, parse_share_id, refuse_link, update,
};
use crate::events;
use crate::http::Api;
use crate::schema::HOUSEHOLD;
use crate::write;

/// The operation of `POST /shares/{id}/leave`.
pub(crate) fn operation(id: Parameter) -> Operation {
    OperationBuilder::new()
        .operation_id(Some("leaveShare"))
        .tag("shares")
        .parameter(id)
        .response("204", Response::new("The share grants the caller nothing"))
        .build()
}

/// `POST /shares/{id}/leave`.
pub(crate) async fn route(
    State(ctx): State<ModuleCtx>,
    Extension(api): Extension<crate::http::ApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    leave(&ctx, api.get()?, &principal, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Makes the household share `id` grant the caller nothing from now on.
///
/// # Errors
///
/// `not-found` unless the share reaches the caller, who is no guest; `validation` for a
/// share that is not with the household, a type that does not allow leaving, or the
/// object's owner; `forbidden` for a share-link principal; and `internal` when the
/// database fails.
pub async fn leave(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    id: &str,
) -> Result<(), Problem> {
    refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let missing = || Problem::core(CoreProblem::NotFound);
    let refused = |detail: &str| Problem::validation([FieldError::new("/id", detail)]);
    let tuple = parse_share_id(id).ok_or_else(missing)?;
    let account = principal.account_id().ok_or_else(missing)?.uuid();
    let scope = TxScope::from_principal(principal)?;
    // Asked first: a miss of its cache takes a connection of its own.
    let modules = enabled_modules(ctx, household).await?;
    let mut tx = ctx.begin(&scope).await?;
    write::lock_household(tx.conn(), household).await?;
    let row = update::stored(&mut tx, api, household, tuple).await?;
    let key = row.key();
    // Only a share that reaches the caller exists for them; a guest leaves none.
    let subjects = crate::engine::expand(&mut tx, principal).await?;
    if principal.membership_role() == Some(Role::Guest)
        || !subjects.contains(&key.subject)
        || row
            .expires_at
            .is_some_and(|at| at <= OffsetDateTime::now_utc())
        || !is_on(&modules, &key.object)
    {
        return Err(missing());
    }
    let leavable = api
        .engine()
        .schema()
        .get(&key.object.type_name)
        .is_some_and(|ty| ty.def().leavable);
    if !leavable || key.subject.type_name != HOUSEHOLD {
        return Err(refused("this share cannot be left"));
    }
    let owner = SubjectRef::new("core/account", account);
    if api
        .engine()
        .has_relation(&mut tx, &key.object, "owner", &owner)
        .await?
    {
        return Err(refused(
            "the owner cannot leave a share of their own object",
        ));
    }
    if write::decline(
        &mut tx,
        api.engine().schema(),
        tuple,
        &key.object,
        &key.relation,
        account,
    )
    .await?
    {
        let share = events::Share {
            object: key.object.to_string(),
            audience: audience(&row),
            subject: ObjectRef::new(key.subject.type_name.clone(), key.subject.id).to_string(),
            role: key.relation.clone(),
            expires_at: format_optional(row.expires_at)?,
            actor: None,
            newly_viewing: None,
        };
        events::publish(api.events(), &mut tx, events::SHARE_LEFT, tuple, &share).await?;
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests;
