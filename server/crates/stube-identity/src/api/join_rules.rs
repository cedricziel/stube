//! `/household/join-rules` (the `federation` spec, "Household join rules"): owners and
//! admins propose, list and delete rules; every new rule is `pending` until an instance
//! admin approves it.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::routing::{delete, get, post};
use axum::{Extension, Json};
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::problem::FieldError;
use stube_sdk::{CoreProblem, ModuleCtx, Principal, Problem, Role};
use uuid::Uuid;

use super::{ApiHandle, Route, authorize, json};
use crate::join_rules::{JoinRule, JoinRuleError, MatchKind, NewRule, Provider, RuleStatus};

pub(super) fn routes() -> Vec<Route> {
    vec![
        (
            Method::GET,
            "/household/join-rules",
            "listJoinRules",
            get(list),
        ),
        (
            Method::POST,
            "/household/join-rules",
            "createJoinRule",
            post(create),
        ),
        (
            Method::DELETE,
            "/household/join-rules/{id}",
            "deleteJoinRule",
            delete(remove),
        ),
    ]
}

#[derive(Serialize)]
struct RuleBody {
    id: Uuid,
    provider_id: Uuid,
    match_kind: &'static str,
    claim: Option<String>,
    value: String,
    role: Role,
    status: &'static str,
}

impl From<JoinRule> for RuleBody {
    fn from(rule: JoinRule) -> Self {
        Self {
            id: rule.id,
            provider_id: rule.provider_id,
            match_kind: rule.match_kind.as_str(),
            claim: rule.claim,
            value: rule.value,
            role: rule.role,
            status: match rule.status {
                RuleStatus::Pending => "pending",
                RuleStatus::Active => "active",
            },
        }
    }
}

#[derive(Serialize)]
struct ProviderBody {
    id: Uuid,
    display_name: String,
}

impl From<Provider> for ProviderBody {
    fn from(provider: Provider) -> Self {
        Self {
            id: provider.id,
            display_name: provider.display_name,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewRuleBody {
    provider_id: Uuid,
    match_kind: String,
    claim: Option<String>,
    value: String,
    role: String,
}

/// `GET /household/join-rules`: this household's rules and the providers they may name.
async fn list(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let household = authorize(&ctx, &principal, "manage_join_rules").await?;
    let (rules, providers) = handle
        .get()?
        .join_rules
        .list(household)
        .await
        .map_err(rule_problem)?;
    let items: Vec<RuleBody> = rules.into_iter().map(Into::into).collect();
    let providers: Vec<ProviderBody> = providers.into_iter().map(Into::into).collect();
    Ok(Json(json!({"items": items, "providers": providers})))
}

/// `POST /household/join-rules`: a new rule, always `pending`.
async fn create(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<(StatusCode, Json<RuleBody>), Problem> {
    let household = authorize(&ctx, &principal, "manage_join_rules").await?;
    let new: NewRuleBody = json(&body)?;
    let match_kind = MatchKind::parse(&new.match_kind).map_err(rule_problem)?;
    let role = match new.role.as_str() {
        "member" => Role::Member,
        "guest" => Role::Guest,
        _ => {
            return Err(Problem::validation([FieldError::new(
                "/role",
                "a rule grants `member` or `guest`",
            )]));
        }
    };
    let created = handle
        .get()?
        .join_rules
        .create(
            household,
            NewRule {
                provider_id: new.provider_id,
                match_kind,
                claim: new.claim,
                value: new.value,
                role,
            },
        )
        .await
        .map_err(rule_problem)?;
    Ok((StatusCode::CREATED, Json(created.into())))
}

/// `DELETE /household/join-rules/{id}`.
async fn remove(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    let household = authorize(&ctx, &principal, "manage_join_rules").await?;
    handle
        .get()?
        .join_rules
        .delete(household, id)
        .await
        .map_err(rule_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The problem for a refused join rule operation.
fn rule_problem(error: JoinRuleError) -> Problem {
    match error {
        JoinRuleError::Provider => {
            Problem::validation([FieldError::new("/provider_id", error.to_string())])
        }
        JoinRuleError::Validation { pointer, message } => {
            Problem::validation([FieldError::new(pointer, message)])
        }
        JoinRuleError::NotFound => Problem::core(CoreProblem::NotFound),
        JoinRuleError::Db(_) => Problem::internal(&error),
    }
}
