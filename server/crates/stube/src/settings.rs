//! Household and account settings over REST (core-foundation tasks 20.1 and 20.2,
//! design D16): read the effective values of a module and change them with a validated
//! JSON Merge Patch.

use std::sync::{Arc, OnceLock};

use axum::Extension;
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::Method;
use axum::routing::{get, patch};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use stube_db::settings::SettingsStore;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::BoxFuture;
use stube_sdk::authz::ObjectRef;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{ToolCallCtx, ToolReplay};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::path::{Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::scope::Actor;
use stube_sdk::{
    CORE_ID, Contributions, CoreProblem, EffectiveSettings, FieldError, HouseholdId, HouseholdTx,
    ModuleCtx, ModuleError, Principal, PrincipalKind, Problem, RouteMeta, RouteSpec, TxScope,
    TxSource,
};

/// The path of the settings document of one module.
const PATH: &str = "/settings/{module}";

/// The services the settings routes answer from, filled once the core started.
#[derive(Debug)]
pub struct Api {
    store: Arc<SettingsStore>,
}

impl Api {
    /// The settings document over `store`.
    #[must_use]
    pub const fn new(store: Arc<SettingsStore>) -> Self {
        Self { store }
    }
}

/// The handle the core fills once the settings store exists. Routes are contributed at
/// load time, before that; until the handle is filled they answer `not-ready`.
#[derive(Debug, Clone, Default)]
pub struct ApiHandle(Arc<OnceLock<Api>>);

impl ApiHandle {
    /// Fills the handle; later calls change nothing.
    pub fn set(&self, api: Api) {
        let _ = self.0.set(api);
    }

    fn get(&self) -> Result<&Api, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// [`stube_sdk::Settings`] bound to one module: [`ModuleCtx::settings`] reads that
/// module's own settings, never another's.
#[derive(Debug, Clone)]
pub struct ModuleSettings {
    module: &'static str,
    source: ModuleTxSource,
    store: Arc<SettingsStore>,
}

impl ModuleSettings {
    /// Settings of `module`, read through a household transaction of `db`.
    #[must_use]
    pub fn new(module: &'static str, db: Db, store: Arc<SettingsStore>) -> Self {
        Self {
            module,
            source: ModuleTxSource::core(db),
            store,
        }
    }
}

impl stube_sdk::Settings for ModuleSettings {
    fn effective<'a>(
        &'a self,
        scope: &'a TxScope,
    ) -> BoxFuture<'a, Result<EffectiveSettings, Problem>> {
        Box::pin(async move {
            let account = match scope.actor() {
                Actor::Principal(principal) => principal.account_id(),
                _ => None,
            };
            let mut tx = self.source.begin(scope).await?;
            let settings = self.store.effective(&mut tx, self.module, account).await?;
            tx.rollback().await?;
            Ok(settings)
        })
    }
}

/// The core part that contributes the settings routes.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        for route in routes(&handle) {
            contributions.add(route);
        }
        Ok(())
    }
}

/// The settings document of one module, as `GET /settings/{module}` returns it.
#[derive(Debug, Clone, Serialize, Deserialize, stube_sdk::openapi::ToSchema)]
pub struct SettingsDocument {
    /// The household settings, defaults filled in.
    #[schema(value_type = Object)]
    pub household: Value,
    /// The caller's account settings, defaults filled in.
    #[schema(value_type = Object)]
    pub account: Value,
}

impl From<EffectiveSettings> for SettingsDocument {
    fn from(settings: EffectiveSettings) -> Self {
        Self {
            household: settings.household,
            account: settings.account,
        }
    }
}

/// `GET /settings/{module}`: the effective settings for the caller's household and
/// account.
///
/// # Errors
///
/// `forbidden` for a share-link principal, `not-found` for a module without a schema or
/// one that is off for the household, `not-ready` before the core started, and
/// `internal` when the database fails.
pub async fn read(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    module: &str,
) -> Result<SettingsDocument, Problem> {
    let api = handle.get()?;
    refuse_link(principal)?;
    let scope = TxScope::from_principal(principal)?;
    ensure_module(ctx, api, scope.household(), module).await?;
    let mut tx = ctx.begin(&scope).await?;
    let effective = api
        .store
        .effective(&mut tx, module, principal.account_id())
        .await?;
    tx.rollback().await?;
    Ok(effective.into())
}

/// `PATCH /settings/{module}/household`: merge-patches the household settings.
///
/// # Errors
///
/// `forbidden` for a share-link principal or without `core/household#manage`,
/// `not-found` for a module without a schema or one that is off for the household,
/// `validation` pointing at each invalid key, `not-ready` before the core started, and
/// `internal` when the database fails.
pub async fn patch_household(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    module: &str,
    patch: &Value,
) -> Result<SettingsDocument, Problem> {
    let write = Write { module, patch };
    household_write(ctx, handle, principal, write, None).await
}

/// The module and the merge patch of one change.
#[derive(Clone, Copy)]
struct Write<'a> {
    module: &'a str,
    patch: &'a Value,
}

/// Changes the household settings. A `call` of an assistant needs more than a request of the
/// person ([`admit`]). Its result is saved in the same transaction, and a repeated call gets
/// it back if the caller may still change them.
async fn household_write(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    Write { module, patch }: Write<'_>,
    call: Option<&dyn ToolCallCtx>,
) -> Result<SettingsDocument, Problem> {
    let api = handle.get()?;
    refuse_link(principal)?;
    let scope = TxScope::from_principal(principal)?;
    ensure_module(ctx, api, scope.household(), module).await?;
    let mut tx = ctx.begin(&scope).await?;
    tx.guard_module_writes(module);
    let allowed = ctx
        .authz()?
        .check(
            &mut tx,
            principal,
            "manage",
            &ObjectRef::new("core/household", scope.household().uuid()),
        )
        .await?;
    if !allowed {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    if let Some(call) = call {
        let undeclared = api.store.undeclared(module, false, patch)?;
        if let Some(document) = admit(&mut tx, call, module, &undeclared).await? {
            return Ok(document);
        }
    }
    let effective = api
        .store
        .patch_household(&mut tx, module, patch, principal.account_id())
        .await?;
    finish(tx, effective.into(), call.and_then(ToolCallCtx::replay)).await
}

/// `PATCH /settings/{module}/account`: merge-patches the caller's own account settings.
///
/// # Errors
///
/// `forbidden` for a share-link principal or a principal without an account,
/// `not-found` for a module without a schema or one that is off for the household,
/// `validation` pointing at each invalid key, `not-ready` before the core started, and
/// `internal` when the database fails.
pub async fn patch_account(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    module: &str,
    patch: &Value,
) -> Result<SettingsDocument, Problem> {
    let write = Write { module, patch };
    account_write(ctx, handle, principal, write, None).await
}

/// Changes the caller's own settings; `call` as in [`household_write`].
async fn account_write(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    Write { module, patch }: Write<'_>,
    call: Option<&dyn ToolCallCtx>,
) -> Result<SettingsDocument, Problem> {
    let api = handle.get()?;
    refuse_link(principal)?;
    let scope = TxScope::from_principal(principal)?;
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    ensure_module(ctx, api, scope.household(), module).await?;
    let mut tx = ctx.begin(&scope).await?;
    tx.guard_module_writes(module);
    if let Some(call) = call {
        let undeclared = api.store.undeclared(module, true, patch)?;
        if let Some(document) = admit(&mut tx, call, module, &undeclared).await? {
            return Ok(document);
        }
    }
    let effective = api
        .store
        .patch_account(&mut tx, module, account, patch, Some(account))
        .await?;
    finish(tx, effective.into(), call.and_then(ToolCallCtx::replay)).await
}

/// Commits a change together with the answer that a repeated call gets.
async fn finish(
    mut tx: HouseholdTx,
    document: SettingsDocument,
    replay: Option<&ToolReplay>,
) -> Result<SettingsDocument, Problem> {
    if let Some(replay) = replay {
        let value = serde_json::to_value(&document).map_err(|error| Problem::internal(&error))?;
        replay.complete(&mut tx, &value).await?;
    }
    tx.commit().await?;
    Ok(document)
}

/// Lets an assistant's `call` change settings of `module`, or answers with what an earlier call
/// with the same key got. `undeclared` are the keys that are no settings: the question would
/// show them as if they were.
async fn admit(
    tx: &mut HouseholdTx,
    call: &dyn ToolCallCtx,
    module: &str,
    undeclared: &[&str],
) -> Result<Option<SettingsDocument>, Problem> {
    ensure_approved(tx, call.principal(), module, "write").await?;
    if !undeclared.is_empty() {
        let unknown = |key: &&str| {
            let key = key.replace('~', "~0").replace('/', "~1");
            FieldError::new(format!("/{key}"), "this app has no such setting")
        };
        return Err(Problem::validation(undeclared.iter().map(unknown)));
    }
    match call.replay() {
        Some(ToolReplay::Stored(value)) => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|error| Problem::internal(&error)),
        _ => Ok(None),
    }
}

/// What `core_get_settings` takes.
#[derive(Debug, Deserialize)]
struct ReadArguments {
    module: String,
}

/// What `core_update_settings` takes.
#[derive(Debug, Deserialize)]
struct UpdateArguments {
    module: String,
    applies_to: AppliesTo,
    changes: serde_json::Map<String, Value>,
}

/// Whose settings a change is for.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum AppliesTo {
    Household,
    Account,
}

fn arguments<T: serde::de::DeserializeOwned>(args: &Value) -> Result<T, Problem> {
    T::deserialize(args)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
}

/// Refuses an assistant without `level` of the module: access to the core alone is no consent
/// to read or change how another app works. The stored approval counts besides the token, which
/// can be older than it.
async fn ensure_approved(
    tx: &mut HouseholdTx,
    principal: &Principal,
    module: &str,
    level: &str,
) -> Result<(), Problem> {
    let needed = format!("{module}:{level}");
    if stube_mcp::catalog::satisfies(principal.scopes(), &needed)
        && stube_mcp::approvals::covers(tx, principal, &needed).await?
    {
        return Ok(());
    }
    Err(Problem::core(CoreProblem::Forbidden))
}

/// `core_get_settings`: what [`read`] answers.
pub(crate) async fn read_tool(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    args: &Value,
) -> Result<SettingsDocument, Problem> {
    let ReadArguments { module } = arguments(args)?;
    let mut tx = ctx.begin(&TxScope::from_principal(principal)?).await?;
    ensure_approved(&mut tx, principal, &module, "read").await?;
    tx.commit().await?;
    read(ctx, handle, principal, &module).await
}

/// `core_update_settings`: what [`patch_household`] or [`patch_account`] does.
pub(crate) async fn update_tool(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    call: &dyn ToolCallCtx,
    args: &Value,
) -> Result<SettingsDocument, Problem> {
    let asked = change_in_words(args).unwrap_or_default();
    let UpdateArguments {
        module,
        applies_to,
        changes,
    } = arguments(args)?;
    // The host cuts a longer question, and the person would agree to what they did not see.
    if asked.chars().count() > stube_mcp::confirm::MAX_TARGET {
        let detail = "too much for one question; change fewer settings at once";
        return Err(Problem::validation([FieldError::new("/changes", detail)]));
    }
    let patch = Value::Object(changes);
    let write = Write {
        module: &module,
        patch: &patch,
    };
    let principal = call.principal();
    match applies_to {
        AppliesTo::Household => household_write(ctx, handle, principal, write, Some(call)).await,
        AppliesTo::Account => account_write(ctx, handle, principal, write, Some(call)).await,
    }
    .map_err(below_changes)
}

/// The problem with its pointers into the input of the tool, where the settings are below
/// `changes`.
fn below_changes(problem: Problem) -> Problem {
    let Some(errors) = problem.extensions().get("errors").and_then(Value::as_array) else {
        return problem;
    };
    let text = |error: &Value, key: &str| error[key].as_str().unwrap_or_default().to_owned();
    let errors: Vec<FieldError> = errors
        .iter()
        .map(|error| {
            let pointer = format!("/changes{}", text(error, "pointer"));
            FieldError::new(pointer, text(error, "detail"))
        })
        .collect();
    Problem::validation(errors)
}

/// What a call of `core_update_settings` changes, for the question before it runs: who it is
/// for, how many settings, and each with its new value. [`update_tool`] refuses a text that the
/// host would shorten.
pub(crate) fn change_in_words(args: &Value) -> Option<String> {
    let UpdateArguments {
        module,
        applies_to,
        changes,
    } = arguments(args).ok()?;
    let who = match applies_to {
        AppliesTo::Household => "for everyone in the household",
        AppliesTo::Account => "only for you",
    };
    let count = match changes.len() {
        1 => "1 setting".to_owned(),
        many => format!("{many} settings"),
    };
    let list: Vec<String> = changes
        .iter()
        .map(|(key, value)| match value {
            Value::Null => format!("{key} back to its default"),
            value => format!("{key} = {value}"),
        })
        .collect();
    Some(format!("{count} of {module}, {who}: {}", list.join(", ")))
}

/// The module has a schema and is on for the household; `core` is always on.
async fn ensure_module(
    ctx: &ModuleCtx,
    api: &Api,
    household: HouseholdId,
    module: &str,
) -> Result<(), Problem> {
    if !api.store.contains(module) {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    if module != CORE_ID
        && !ctx
            .household_modules()
            .is_enabled(household, module)
            .await?
    {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    Ok(())
}

/// Refuses a share-link principal: its token carries object scopes, and settings are
/// never a link's business (design D16).
fn refuse_link(principal: &Principal) -> Result<(), Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

/// Parses a JSON Merge Patch body, pointing at the document when it is not JSON.
fn parse_patch(body: &[u8]) -> Result<Value, Problem> {
    serde_json::from_slice(body)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
}

/// `GET /settings/{module}`.
async fn read_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    Path(module): Path<String>,
) -> Result<Json<SettingsDocument>, Problem> {
    Ok(Json(read(&ctx, &handle, &principal, &module).await?))
}

/// `PATCH /settings/{module}/household`.
async fn patch_household_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    Path(module): Path<String>,
    body: Bytes,
) -> Result<Json<SettingsDocument>, Problem> {
    let patch = parse_patch(&body)?;
    Ok(Json(
        patch_household(&ctx, &handle, &principal, &module, &patch).await?,
    ))
}

/// `PATCH /settings/{module}/account`.
async fn patch_account_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    Path(module): Path<String>,
    body: Bytes,
) -> Result<Json<SettingsDocument>, Problem> {
    let patch = parse_patch(&body)?;
    Ok(Json(
        patch_account(&ctx, &handle, &principal, &module, &patch).await?,
    ))
}

/// The settings routes of `/api/v1`.
#[must_use]
pub fn routes(handle: &ApiHandle) -> Vec<RouteSpec> {
    let module = module_parameter();
    let read_op = OperationBuilder::new()
        .operation_id(Some("getSettings"))
        .tag("settings")
        .parameter(module.clone())
        .response(
            "200",
            described(
                "The effective household and account settings",
                "SettingsDocument",
            ),
        )
        .build();
    let household_op = OperationBuilder::new()
        .operation_id(Some("patchHouseholdSettings"))
        .tag("settings")
        .parameter(module.clone())
        .request_body(Some(patch_body()))
        .response(
            "200",
            described("The effective settings after the patch", "SettingsDocument"),
        )
        .build();
    let account_op = OperationBuilder::new()
        .operation_id(Some("patchAccountSettings"))
        .tag("settings")
        .parameter(module)
        .request_body(Some(patch_body()))
        .response(
            "200",
            described("The effective settings after the patch", "SettingsDocument"),
        )
        .build();
    let components = components();
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            PATH,
            get(read_route).layer(Extension(handle.clone())),
            read_op,
        )
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::PATCH,
            "/settings/{module}/household",
            patch(patch_household_route).layer(Extension(handle.clone())),
            household_op,
        )
        .with_meta(RouteMeta::rest(&Method::PATCH))
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::PATCH,
            "/settings/{module}/account",
            patch(patch_account_route).layer(Extension(handle.clone())),
            account_op,
        )
        .with_meta(RouteMeta::rest(&Method::PATCH))
        .with_components(components),
    ]
}

/// The `{module}` path parameter.
fn module_parameter() -> Parameter {
    let mut parameter = Parameter::new("module");
    parameter.parameter_in = ParameterIn::Path;
    parameter.required = Required::True;
    parameter.description = Some("The module id".to_owned());
    parameter.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    parameter
}

/// The documented merge-patch request body: any JSON object.
fn patch_body() -> RequestBody {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    let schema = Schema::Object(ObjectBuilder::new().schema_type(Type::Object).build());
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::T(schema))).into(),
    );
    body
}

/// A JSON response carrying the schema `name`.
fn described(description: &str, name: &str) -> Response {
    let mut response = Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name(name))).into(),
    );
    response
}

/// The schemas the operations reference.
fn components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    components
        .schemas
        .insert("SettingsDocument".to_owned(), SettingsDocument::schema());
    components
}
