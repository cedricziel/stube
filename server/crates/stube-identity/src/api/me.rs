//! `/me`: the caller's own account, its households and its session (the
//! `accounts` spec).

use axum::body::Bytes;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch};
use axum::{Extension, Json};
use http::{HeaderMap, Method, StatusCode, header};
use serde::Serialize;
use serde_json::{Map, Value, json};
use stube_sdk::problem::FieldError;
use stube_sdk::{AccountId, ETag, HouseholdId, IfMatch, Principal, Problem};
use time::OffsetDateTime;

use super::{
    ApiHandle, ApiServices, Route, account_of, account_problem, internal, json, self_read,
};
use crate::accounts::{Account, Accounts, Language, ProfileChanges};

pub(super) fn routes() -> Vec<Route> {
    vec![
        (Method::GET, "/me", "getMe", get(read)),
        (Method::PATCH, "/me", "updateMe", patch(update)),
        (Method::DELETE, "/me", "deleteMe", delete(remove)),
        (Method::GET, "/me/export", "exportMe", get(export)),
        (Method::GET, "/me/session", "getMySession", get(session)),
        (
            Method::GET,
            "/me/households",
            "listMyHouseholds",
            get(households),
        ),
    ]
}

/// The account as its owner reads it.
#[derive(Serialize)]
struct Me<'a> {
    id: AccountId,
    username: &'a str,
    display_name: &'a str,
    email: Option<&'a str>,
    email_verified: bool,
    instance_admin: bool,
    language: Option<&'static str>,
    /// Whether a password signs in, so Settings can say "set up" or "change".
    password_sign_in: bool,
}

impl<'a> Me<'a> {
    fn new(account: &'a Account, password_sign_in: bool) -> Self {
        Self {
            password_sign_in,
            id: account.id,
            username: &account.username,
            display_name: &account.display_name,
            email: account.email.as_deref(),
            email_verified: account.email_verified,
            instance_admin: account.instance_admin,
            language: account.language.tag(),
        }
    }
}

fn etag(account: &Account) -> ETag {
    ETag::strong(account.version.unsigned_abs())
}

async fn answer(handle: &ApiHandle, account: &Account) -> Result<Response, Problem> {
    let password_sign_in = handle
        .get()?
        .passwords
        .has_password(account.id)
        .await
        .map_err(internal)?;
    Ok((
        [(header::ETAG, etag(account).header_value())],
        Json(Me::new(account, password_sign_in)),
    )
        .into_response())
}

async fn current(handle: &ApiHandle, principal: &Principal) -> Result<Account, Problem> {
    handle
        .get()?
        .accounts
        .get(account_of(principal)?)
        .await
        .map_err(account_problem)?
        .ok_or_else(|| Problem::core(stube_sdk::CoreProblem::NotFound))
}

async fn read(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Response, Problem> {
    self_read(&principal)?;
    answer(&handle, &current(&handle, &principal).await?).await
}

/// The fields `PATCH /me` may change; every other field is refused.
const MUTABLE: [&str; 3] = ["display_name", "username", "language"];

async fn update(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    if_match: IfMatch,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Problem> {
    // A rename without a precondition would undo another device's edit.
    if !headers.contains_key(header::IF_MATCH) {
        return Err(Problem::core(stube_sdk::CoreProblem::PreconditionFailed)
            .with_detail("PATCH /me needs If-Match with the account's ETag"));
    }
    let changes: Map<String, Value> = json(&body)?;
    let mut errors = Vec::new();
    let mut text = |field: &str| match changes.get(field) {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => {
            errors.push(FieldError::new(format!("/{field}"), "must be a string"));
            None
        }
    };
    let (display_name, username) = (text("display_name"), text("username"));
    let language = match changes.get("language").map(language_choice).transpose() {
        Ok(language) => language,
        Err(error) => {
            errors.push(error);
            None
        }
    };
    errors.extend(
        changes
            .keys()
            .filter(|key| !MUTABLE.contains(&key.as_str()))
            .map(|key| FieldError::new(format!("/{key}"), "cannot be changed here")),
    );
    if !errors.is_empty() {
        return Err(Problem::validation(errors));
    }
    let account = current(&handle, &principal).await?;
    if_match.check(&etag(&account))?;
    if display_name.is_none() && username.is_none() && language.is_none() {
        return answer(&handle, &account).await;
    }
    let updated = handle
        .get()?
        .accounts
        .update_profile(
            account.id,
            account.version,
            ProfileChanges {
                display_name: display_name.as_deref(),
                username: username.as_deref(),
                language,
            },
        )
        .await
        .map_err(account_problem)?;
    answer(&handle, &updated).await
}

/// The language that `value` names, `null` for each device's own.
fn language_choice(value: &Value) -> Result<Language, FieldError> {
    match value {
        Value::Null => Some(Language::Device),
        Value::String(tag) => Language::from_tag(Some(tag)),
        _ => None,
    }
    .ok_or_else(|| {
        let known: Vec<_> = Language::ALL
            .into_iter()
            .filter_map(Language::tag)
            .collect();
        FieldError::new(
            "/language",
            format!("must be null or one of {}", known.join(", ")),
        )
    })
}

/// Changes the caller's language to `args.language`, for the `core_set_language` tool. The
/// tool sees no version, so it changes the account as it is now.
pub(crate) async fn set_language(
    handle: &ApiHandle,
    principal: &Principal,
    args: &Value,
) -> Result<Value, Problem> {
    let language = args
        .get("language")
        .ok_or_else(|| FieldError::new("/language", "is required"))
        .and_then(language_choice)
        .map_err(|error| Problem::validation([error]))?;
    let account = current(handle, principal).await?;
    let updated = handle
        .get()?
        .accounts
        .update_profile(
            account.id,
            account.version,
            ProfileChanges {
                language: Some(language),
                ..ProfileChanges::default()
            },
        )
        .await
        .map_err(account_problem)?;
    Ok(json!({ "language": updated.language.tag() }))
}

async fn remove(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<StatusCode, Problem> {
    let services = handle.get()?;
    let account = services.stepped_up(&principal).await?;
    services
        .accounts
        .delete(account)
        .await
        .map_err(account_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn session(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    handle.session(&principal).await.map(Json)
}

/// The `GET /me/session` object, shared with the `core_whoami` tool.
pub(crate) async fn session_value(
    services: &ApiServices,
    principal: &Principal,
) -> Result<Value, Problem> {
    let account = match principal.account_id() {
        Some(id) => services.accounts.get(id).await.map_err(account_problem)?,
        None => None,
    };
    Ok(json!({
        "account_id": principal.account_id(),
        "household_id": principal.household_id(),
        "role": principal.membership_role(),
        "client_id": principal.client_id(),
        "scopes": principal.scopes().iter().collect::<Vec<_>>(),
        "kind": principal.kind(),
        "language": account.and_then(|account| account.language.tag()),
    }))
}

#[derive(Serialize)]
struct MyHousehold {
    id: HouseholdId,
    name: String,
    role: String,
    current: bool,
    /// The restores the instance went through; `null` when it never was restored.
    restores: Option<Value>,
}

async fn households(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    self_read(&principal)?;
    Ok(Json(households_value(handle.get()?, &principal).await?))
}

/// The `GET /me/households` object, shared with the `core_list_households` tool.
pub(crate) async fn households_value(
    services: &ApiServices,
    principal: &Principal,
) -> Result<Value, Problem> {
    let account = account_of(principal)?;
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    let rows: Vec<(HouseholdId, String, String)> = sqlx::query_as(
        "SELECT h.id, h.name, m.role FROM core.memberships m \
         JOIN core.households h ON h.id = m.household_id \
         WHERE m.account_id = $1 AND h.deleted_at IS NULL ORDER BY h.name, h.id",
    )
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?;
    let restores = stube_db::restores::list(tx.conn())
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    let items: Vec<MyHousehold> = rows
        .into_iter()
        .map(|(id, name, role)| MyHousehold {
            current: principal.household_id() == Some(id),
            id,
            name,
            role,
            restores: restores.clone(),
        })
        .collect();
    Ok(json!({ "items": items, "next_cursor": null }))
}

/// Rows of the export, as JSON objects built in SQL: every column is listed
/// by name, so no credential column can slip in.
async fn rows(
    tx: &mut stube_db::InstanceTx,
    sql: &'static str,
    account: AccountId,
) -> Result<Vec<Value>, Problem> {
    sqlx::query_scalar(sql)
        .bind(account)
        .fetch_all(tx.conn())
        .await
        .map_err(internal)
}

async fn export(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let services = handle.get()?;
    // One transaction: the document is a consistent snapshot.
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    let account = Accounts::get_in(&mut tx, account_of(&principal)?)
        .await
        .map_err(account_problem)?
        .ok_or_else(|| Problem::core(stube_sdk::CoreProblem::NotFound))?;
    let memberships = rows(
        &mut tx,
        "SELECT json_build_object('household_id', 'stube:core:household:' || h.id, \
           'household_name', h.name, 'role', m.role, 'created_at', m.created_at) \
         FROM core.memberships m JOIN core.households h ON h.id = m.household_id \
         WHERE m.account_id = $1 ORDER BY m.created_at, h.id",
        account.id,
    )
    .await?;
    let consent_grants = rows(
        &mut tx,
        "SELECT json_build_object('client_id', client_id, \
           'household_id', 'stube:core:household:' || household_id, \
           'resource', resource, 'scopes', scopes, 'updated_at', updated_at) \
         FROM core.consent_grants WHERE account_id = $1 ORDER BY updated_at, client_id",
        account.id,
    )
    .await?;
    let sessions = rows(
        &mut tx,
        "SELECT json_build_object('id', id, 'created_at', created_at, \
           'last_seen_at', last_seen_at, 'ip', host(ip), 'user_agent', user_agent) \
         FROM core.sessions WHERE account_id = $1 ORDER BY created_at, id",
        account.id,
    )
    .await?;
    let token_grants = rows(
        &mut tx,
        "SELECT json_build_object('id', id, 'client_id', client_id, \
           'household_id', 'stube:core:household:' || household_id, 'resource', resource, \
           'scopes', scopes, 'created_at', created_at, 'expires_at', absolute_expires_at, \
           'revoked_at', revoked_at) \
         FROM core.refresh_families WHERE account_id = $1 ORDER BY created_at, id",
        account.id,
    )
    .await?;
    let personal_access_tokens = rows(
        &mut tx,
        "SELECT json_build_object('id', id, 'name', name, \
           'household_id', 'stube:core:household:' || household_id, 'resource', resource, \
           'scopes', scopes, 'created_at', created_at, 'expires_at', expires_at, \
           'last_used_at', last_used_at) \
         FROM core.personal_access_tokens WHERE account_id = $1 ORDER BY created_at, id",
        account.id,
    )
    .await?;
    let passkeys = rows(
        &mut tx,
        "SELECT json_build_object('id', id, 'name', name, 'created_at', created_at, \
           'last_used_at', last_used_at) \
         FROM core.passkeys WHERE account_id = $1 ORDER BY created_at, id",
        account.id,
    )
    .await?;
    let federated_identities = rows(
        &mut tx,
        "SELECT json_build_object('id', id, 'iss', iss, 'sub', sub, 'email', email, \
           'linked_at', linked_at) \
         FROM core.federated_identities WHERE account_id = $1 ORDER BY linked_at, id",
        account.id,
    )
    .await?;
    let has_password: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.password_credentials WHERE account_id = $1)",
    )
    .bind(account.id)
    .fetch_one(tx.conn())
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(json!({
        "exported_at": rfc3339(services.clock.now())?,
        "account": {
            "id": account.id,
            "kind": account.kind.as_str(),
            "username": account.username,
            "display_name": account.display_name,
            "email": account.email,
            "email_verified": account.email_verified,
            "instance_admin": account.instance_admin,
            "language": account.language.tag(),
            "created_at": rfc3339(account.created_at)?,
            "password_sign_in": has_password,
        },
        "memberships": memberships,
        "consent_grants": consent_grants,
        "sessions": sessions,
        "token_grants": token_grants,
        "personal_access_tokens": personal_access_tokens,
        "passkeys": passkeys,
        "federated_identities": federated_identities,
    })))
}

fn rfc3339(at: OffsetDateTime) -> Result<String, Problem> {
    at.format(&time::format_description::well_known::Rfc3339)
        .map_err(internal)
}
