//! `GET` and `PATCH /api/v1/notifications/preferences`: the caller's own switches in the
//! token's household, resolved against the categories that have a sender there.

use std::collections::BTreeMap;

use axum::Extension;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::routing::{get, patch};
use serde::Serialize;
use serde_json::Value;
use stube_sdk::http::{HouseholdPrincipal, Json};
use stube_sdk::language::{VARY_BY_LANGUAGE, VaryByLanguage};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::{
    FieldError, IdempotencyCompletion, ModuleCtx, Principal, Problem, RouteMeta, RouteSpec,
    ScopeLevel, StoredResponse, TxScope,
};

use crate::Catalog;
use crate::http::{ApiHandle, Caller};
use crate::prefs::Overrides;

const PATH: &str = "/notifications/preferences";

/// The caller's preferences as they apply.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Preferences {
    /// By id.
    pub categories: Vec<CategoryPreference>,
}

/// One category a person can switch.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct CategoryPreference {
    /// The category's id.
    pub id: String,
    /// Its name for people.
    pub title: String,
    /// Where its notices arrive.
    pub channels: PreferenceChannels,
    /// `default`, or `user` once the person chose.
    pub source: &'static str,
}

/// The channels this server delivers on.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PreferenceChannels {
    /// The inbox.
    pub in_app: bool,
}

/// What a patch changes.
enum Change {
    /// `categories: null`.
    Clear,
    /// The inbox switch of each named category; `None` restores the default.
    Set(Vec<(String, Option<bool>)>),
}

fn refused(pointer: String, why: &str) -> Problem {
    Problem::validation([FieldError::new(pointer, why.to_owned())])
}

/// `key` as one token of a JSON pointer.
fn token(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// Reads an RFC 7396 merge patch of `{categories: {<id>: {in_app}}}` over the categories
/// `offered`, refusing all of it for one thing it does not know.
fn read_patch(patch: &Value, offered: &Offered<'_>) -> Result<Change, Problem> {
    let Value::Object(patch) = patch else {
        return Err(refused(String::new(), "must be an object"));
    };
    if let Some(key) = patch.keys().find(|key| *key != "categories") {
        return Err(refused(format!("/{}", token(key)), "is not a preference"));
    }
    let categories = match patch.get("categories") {
        None => return Ok(Change::Set(Vec::new())),
        Some(Value::Null) => return Ok(Change::Clear),
        Some(Value::Object(categories)) => categories,
        Some(_) => return Err(refused("/categories".to_owned(), "must be an object")),
    };
    let mut changes = Vec::new();
    for (id, chosen) in categories {
        let at = format!("/categories/{}", token(id));
        if !offered.contains_key(id.as_str()) {
            return Err(refused(at, "is not a category"));
        }
        let channels = match chosen {
            Value::Null => {
                changes.push((id.clone(), None));
                continue;
            }
            Value::Object(channels) => channels,
            _ => return Err(refused(at, "must be an object")),
        };
        for (channel, on) in channels {
            let at = format!("{at}/{}", token(channel));
            if channel != "in_app" {
                return Err(refused(at, "is not a channel"));
            }
            let on = match on {
                Value::Null => None,
                Value::Bool(on) => Some(*on),
                _ => return Err(refused(at, "must be true, false or null")),
            };
            changes.push((id.clone(), on));
        }
    }
    Ok(Change::Set(changes))
}

/// The offered categories by id, each with one of its kinds.
type Offered<'a> = BTreeMap<&'a str, &'a stube_sdk::notify::NotificationKind>;

fn resolved(offered: &Offered<'_>, overrides: &Overrides, language: &str) -> Preferences {
    let categories = offered
        .iter()
        .map(|(id, kind)| {
            let chosen = overrides
                .categories
                .get(*id)
                .is_some_and(|chosen| chosen.in_app.is_some());
            CategoryPreference {
                id: (*id).to_owned(),
                title: kind.category_title_in(language).to_owned(),
                channels: PreferenceChannels {
                    in_app: overrides.effective(kind).in_app,
                },
                source: if chosen { "user" } else { "default" },
            }
        })
        .collect();
    Preferences { categories }
}

/// The caller's preferences: every category that has a sender in the household.
///
/// # Errors
///
/// `forbidden` for a share link or a caller without an account, `household-required` for
/// a token bound to no household, and `internal` when the database fails.
pub async fn read(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    asked: &HeaderMap,
) -> Result<Preferences, Problem> {
    let api = handle.get()?;
    let caller = Caller::of(ctx, principal).await?;
    let mut tx = ctx.begin(&TxScope::from_principal(principal)?).await?;
    let overrides: Option<sqlx::types::Json<Overrides>> = sqlx::query_scalar(
        "SELECT prefs FROM core.notification_preferences \
         WHERE household_id = $1 AND account_id = $2",
    )
    .bind(caller.household.uuid())
    .bind(caller.account.uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    let overrides = overrides.unwrap_or_default().0;
    let language = ctx.reader_language(principal, asked).await;
    Ok(resolved(
        &offered(&api.catalog, &caller),
        &overrides,
        language.tag(),
    ))
}

fn offered<'a>(catalog: &'a Catalog, caller: &Caller) -> Offered<'a> {
    catalog.categories(|module| caller.modules.iter().any(|on| on == module))
}

/// Applies the merge patch `patch` to the caller's own switches. With `completion`, the
/// replay record of the answer commits together with the change.
///
/// # Errors
///
/// As [`read`], and `validation` for an unknown category, channel or key, or a value that
/// is not a switch; nothing changes then.
pub async fn update(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    patch: &Value,
    completion: Option<&IdempotencyCompletion>,
    asked: &HeaderMap,
) -> Result<Preferences, Problem> {
    let api = handle.get()?;
    let caller = Caller::of(ctx, principal).await?;
    let offered = offered(&api.catalog, &caller);
    let change = read_patch(patch, &offered)?;
    let language = ctx.reader_language(principal, asked).await;
    let internal = |error: sqlx::Error| Problem::internal(&error);
    let mut tx = ctx.begin(&TxScope::from_principal(principal)?).await?;
    // The row exists before it is locked, so two first patches do not overwrite each other.
    sqlx::query(
        "INSERT INTO core.notification_preferences (household_id, account_id, prefs) \
         VALUES ($1, $2, '{}') ON CONFLICT DO NOTHING",
    )
    .bind(caller.household.uuid())
    .bind(caller.account.uuid())
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    let sqlx::types::Json(mut overrides): sqlx::types::Json<Overrides> = sqlx::query_scalar(
        "SELECT prefs FROM core.notification_preferences \
         WHERE household_id = $1 AND account_id = $2 FOR UPDATE",
    )
    .bind(caller.household.uuid())
    .bind(caller.account.uuid())
    .fetch_one(tx.conn())
    .await
    .map_err(internal)?;
    match change {
        Change::Clear => overrides.categories.clear(),
        Change::Set(changes) => {
            for (id, on) in changes {
                match on {
                    Some(on) => overrides.categories.entry(id).or_default().in_app = Some(on),
                    None => {
                        overrides.categories.remove(&id);
                    }
                }
            }
        }
    }
    sqlx::query(
        "UPDATE core.notification_preferences SET prefs = $3, updated_at = now() \
         WHERE household_id = $1 AND account_id = $2",
    )
    .bind(caller.household.uuid())
    .bind(caller.account.uuid())
    .bind(sqlx::types::Json(&overrides))
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    let preferences = resolved(&offered, &overrides, language.tag());
    if let Some(completion) = completion {
        let body = serde_json::to_vec(&preferences).map_err(|error| Problem::internal(&error))?;
        let answer = StoredResponse {
            status: StatusCode::OK.as_u16(),
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body: body.into(),
        };
        completion.complete(tx.conn(), &answer).await?;
    }
    tx.commit().await?;
    Ok(preferences)
}

async fn read_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    asked: HeaderMap,
) -> Result<(VaryByLanguage, axum::Json<Preferences>), Problem> {
    let preferences = read(&ctx, &handle, &principal, &asked).await?;
    Ok((VARY_BY_LANGUAGE, axum::Json(preferences)))
}

async fn update_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    asked: HeaderMap,
    Json(body): Json<Value>,
) -> Result<(VaryByLanguage, axum::Json<Preferences>), Problem> {
    let completion = completion.as_ref().map(|Extension(completion)| completion);
    let preferences = update(&ctx, &handle, &principal, &body, completion, &asked).await?;
    Ok((VARY_BY_LANGUAGE, axum::Json(preferences)))
}

fn meta(method: &Method, scope: ScopeLevel, core: &'static str) -> RouteMeta {
    RouteMeta::rest(method)
        .with_scope(scope)
        .with_extra_scope(core)
}

/// The preference routes. Neither has an MCP tool yet: design D13 leaves preferences to
/// a later slice.
pub(crate) fn routes(handle: &ApiHandle) -> [RouteSpec; 2] {
    let json = |schema: RefOr<Schema>| Content::new(Some(schema));
    let answer = || {
        let mut response = Response::new("The caller's preferences");
        response.content.insert(
            "application/json".to_owned(),
            json(RefOr::Ref(Ref::from_schema_name("Preferences"))).into(),
        );
        response
    };
    let patch_schema = ObjectBuilder::new()
        .schema_type(Type::Object)
        .description(Some(
            "An RFC 7396 merge patch of `{categories: {<id>: {in_app}}}`; `null` restores \
             the default",
        ))
        .build();
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        json(Schema::Object(patch_schema).into()).into(),
    );
    let read_operation = OperationBuilder::new()
        .operation_id(Some("getNotificationPreferences"))
        .tag("notifications")
        .response("200", answer())
        .build();
    let update_operation = OperationBuilder::new()
        .operation_id(Some("updateNotificationPreferences"))
        .tag("notifications")
        .request_body(Some(body))
        .response("200", answer())
        .response(
            "400",
            crate::http::problem_response("The patch is not valid"),
        )
        .build();
    let mut components = Components::new();
    for (name, schema) in [
        (
            "Preferences",
            <Preferences as utoipa::PartialSchema>::schema(),
        ),
        (
            "CategoryPreference",
            <CategoryPreference as utoipa::PartialSchema>::schema(),
        ),
        (
            "PreferenceChannels",
            <PreferenceChannels as utoipa::PartialSchema>::schema(),
        ),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    [
        RouteSpec::new(
            1,
            Method::GET,
            PATH,
            get(read_route).layer(Extension(handle.clone())),
            read_operation,
        )
        .with_meta(meta(&Method::GET, ScopeLevel::Read, "core:read"))
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::PATCH,
            PATH,
            patch(update_route).layer(Extension(handle.clone())),
            update_operation,
        )
        .with_meta(meta(&Method::PATCH, ScopeLevel::Write, "core:write"))
        .with_components(components),
    ]
}
