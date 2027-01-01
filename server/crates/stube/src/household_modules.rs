//! Household modules over REST (core-foundation tasks 17.1 and 17.2, design D14): the
//! authenticated module list the apps read, and the switch an owner or admin flips.
//!
//! The list is per household: members see the modules that are on, with their client
//! surfaces; principals that may manage the household also see the ones switched off,
//! without a surface. The switch records the household's choice and publishes
//! `dev.stube.core.module.enabled` or `.disabled` in the same transaction, only when the
//! effective value actually changed.

use crate::household_jobs::problem_response;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use axum::Extension;
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::Method;
use axum::routing::{get, put};
use serde::{Deserialize, Serialize};
use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_sdk::Capability;
use stube_sdk::authz::ObjectRef;
use stube_sdk::events::{EventError, Events, NewEvent};
use stube_sdk::household_modules::HouseholdModules as _;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::path::{Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::surface::ClientSurface;
use stube_sdk::{
    Contributions, CoreProblem, EventType, GlobalId, HouseholdId, Manifest, ModuleCtx, ModuleError,
    Page, Principal, PrincipalKind, Problem, RouteMeta, RouteSpec, TxScope,
};

/// Published when the household turns a module on (design D14).
pub const MODULE_ENABLED: &str = "dev.stube.core.module.enabled";
/// Published when the household turns a module off (design D14).
pub const MODULE_DISABLED: &str = "dev.stube.core.module.disabled";

/// The path of the module list.
const PATH: &str = "/household/modules";

/// The modules a household decides about, from the compiled-in `manifests`: every one but
/// the core, which can be neither turned off nor purged.
pub fn availability(
    manifests: Vec<Manifest>,
    instance_enabled: impl Fn(&str) -> bool,
) -> impl Iterator<Item = ModuleAvailability> {
    manifests
        .into_iter()
        .filter(|manifest| manifest.id != stube_sdk::CORE_ID)
        .map(move |manifest| ModuleAvailability {
            id: manifest.id.to_owned(),
            default_enabled: manifest.default_enabled,
            instance_enabled: instance_enabled(manifest.id),
        })
}

/// One compiled-in, instance-enabled module as the household list shows it.
#[derive(Debug, Clone)]
pub struct ModuleEntry {
    /// The module id.
    pub id: &'static str,
    /// Its name for people when no navigation entry has one ([`Manifest::name`]).
    pub name: Option<&'static str>,
    /// The module version, reported verbatim.
    pub version: &'static str,
    /// The client protocols it serves ([`Manifest::protocols`]).
    pub protocols: &'static [&'static str],
    /// The object types whose content it may read ([`Manifest::content_reads`]).
    pub content_reads: &'static [&'static str],
    /// Its client surface, when it contributes one.
    pub surface: Option<ClientSurface>,
    /// Whether the instance configuration has it on; off here means off for every
    /// household, which may still record its own choice.
    pub instance_enabled: bool,
    /// Whether it keeps its data in Records.
    pub records: bool,
}

impl ModuleEntry {
    /// The entry of `manifest`, with the `surface` its contributions declare and whether
    /// the instance enables it.
    #[must_use]
    pub fn new(
        manifest: &Manifest,
        surface: Option<ClientSurface>,
        instance_enabled: bool,
    ) -> Self {
        Self {
            id: manifest.id,
            name: manifest.name,
            version: manifest.version,
            protocols: manifest.protocols,
            content_reads: manifest.content_reads,
            surface,
            instance_enabled,
            records: (manifest.capabilities.iter())
                .any(|capability| capability.name() == Capability::Records.name()),
        }
    }

    /// The list item, with the surface only while the module is on.
    fn item(&self, enabled: bool) -> ModuleItem {
        let nav = self
            .surface
            .as_ref()
            .and_then(|surface| surface.nav.as_ref());
        ModuleItem {
            id: self.id,
            name: nav.map(|nav| nav.name).or(self.name),
            names: nav.map_or_default(|nav| nav.names.clone()),
            version: self.version,
            enabled,
            protocols: self.protocols,
            content_reads: self.content_reads,
            surface: enabled.then(|| self.surface.clone()).flatten(),
        }
    }
}

/// One item of `GET /household/modules` (design D14).
#[derive(Debug, Clone, Serialize, stube_sdk::openapi::ToSchema)]
pub struct ModuleItem {
    /// The module id.
    pub id: &'static str,
    /// The module's name for people, usually its navigation entry's label. Present while the
    /// module is off too; absent for a module that has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<&'static str>,
    /// The name in other languages, by BCP 47 tag such as `de`; absent when it has none.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[schema(value_type = BTreeMap<String, String>, required = false)]
    pub names: BTreeMap<&'static str, &'static str>,
    /// The module version.
    pub version: &'static str,
    /// Whether the module is on for the caller's household.
    pub enabled: bool,
    /// The client protocols it serves.
    #[schema(value_type = Vec<String>)]
    pub protocols: &'static [&'static str],
    /// The object types whose content it may read from other modules, such as `files/file`;
    /// absent when it reads none.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    #[schema(value_type = Vec<String>, required = false)]
    pub content_reads: &'static [&'static str],
    /// The client surface; absent while the module is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub surface: Option<ClientSurface>,
}

/// The body of `GET /household/modules`, described for the published document.
///
/// It carries the `items` of the SDK's `Page<ModuleItem>`; the list is not paginated, so
/// `next_cursor` is always null and stays out of the documented schema (a documented
/// cursor would make the generated clients offer paging over a collection that has none).
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
#[schema(as = ModulesPage)]
pub struct ModulesPage {
    /// The modules the caller may see, in id order.
    pub items: Vec<ModuleItem>,
}

/// The services the module routes answer from, filled once the core started.
pub struct Api {
    store: Arc<HouseholdModulesStore>,
    modules: Vec<ModuleEntry>,
    events: Arc<dyn Events>,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api")
            .field("modules", &self.modules.len())
            .finish_non_exhaustive()
    }
}

impl Api {
    /// The services over `store`, listing `modules` and publishing through `events`.
    #[must_use]
    pub const fn new(
        store: Arc<HouseholdModulesStore>,
        modules: Vec<ModuleEntry>,
        events: Arc<dyn Events>,
    ) -> Self {
        Self {
            store,
            modules,
            events,
        }
    }
}

/// The handle the core fills once the household-module store exists. Routes are
/// contributed at load time, before that; until the handle is filled they answer
/// `not-ready`.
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

/// The core part that contributes the household-module routes and their event types.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        contributions.add(EventType::new(MODULE_ENABLED));
        contributions.add(EventType::new(MODULE_DISABLED));
        for route in routes(&handle) {
            contributions.add(route);
        }
        Ok(())
    }
}

/// The body of `PUT /household/modules/{id}`.
#[derive(Debug, Deserialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Toggle {
    /// Whether the household wants the module on.
    pub enabled: bool,
}

/// `GET /household/modules`: the modules of the caller's household.
///
/// # Errors
///
/// `forbidden` for a share-link principal, `not-ready` before the core started, and
/// `internal` when the store or the database fails.
pub async fn list(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
) -> Result<Page<ModuleItem>, Problem> {
    let api = handle.get()?;
    refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let manage = may_manage(ctx, principal).await?;
    let enabled = api.store.enabled_set(household).await?;
    let items = api
        .modules
        .iter()
        // Members see only what is on; a manager sees the off ones too, without a
        // surface (design D14).
        .filter(|module| module.instance_enabled && (manage || enabled.contains(module.id)))
        .map(|module| module.item(enabled.contains(module.id)))
        .collect();
    Ok(Page {
        items,
        next_cursor: None,
    })
}

/// `PUT /household/modules/{id}`: records the household's choice for one module.
///
/// # Errors
///
/// `forbidden` without `core/household#manage`, `not-found` for a module the instance does
/// not have, `conflict` when turning on a module whose data is being purged, `not-ready` before the core started, `validation` for a malformed body, and
/// `internal` when the store, the database or the event outbox fails.
pub async fn toggle(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    id: &str,
    request: &Toggle,
) -> Result<ModuleItem, Problem> {
    let api = handle.get()?;
    refuse_link(principal)?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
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
    let module = api
        .modules
        .iter()
        .find(|module| module.id == id)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if request.enabled {
        // Asked before the lock too: a running purge holds it until it is done.
        refuse_enable_during_purge(api, &mut tx, id).await?;
        api.store.lock(&mut tx, id).await?;
        refuse_enable_during_purge(api, &mut tx, id).await?;
    } else if crate::module_purge::pending_purge(&mut tx, id)
        .await?
        .is_some()
        && api.store.choice(&mut tx, id).await? == Some(false)
    {
        // Already stored as off, and the purge holds the lock: nothing to write or wait for.
        tx.commit().await?;
        let effective = api.store.is_enabled(scope.household(), id).await?;
        return Ok(module.item(effective));
    }
    // `set` locks the (household, module) pair, writes the choice and reports whether the
    // effective value moved; only then does the change deserve an event.
    let changed = api
        .store
        .set(&mut tx, id, request.enabled, principal.account_id())
        .await?;
    if changed {
        let type_ = if request.enabled {
            MODULE_ENABLED
        } else {
            MODULE_DISABLED
        };
        let subject = household_subject(scope.household())?;
        let data = serde_json::json!({ "module": id }).to_string();
        api.events
            .publish(&mut tx, NewEvent::new(type_, subject, data))
            .await
            .map_err(|error| event_problem(&error))?;
    }
    // Commits and drops this process's cached set, so the change is visible at once.
    api.store.commit(tx).await?;
    let effective = api.store.is_enabled(scope.household(), id).await?;
    Ok(module.item(effective))
}

/// Refuses to turn `module` on while a purge of its data is queued or running, so the
/// purge cannot delete what is written afterwards (design D14).
async fn refuse_enable_during_purge(
    api: &Api,
    tx: &mut HouseholdTx,
    module: &str,
) -> Result<(), Problem> {
    if crate::module_purge::pending_purge(tx, module)
        .await?
        .is_none()
    {
        return Ok(());
    }
    if household_choice(api, tx, module).await? {
        // Already on as far as the household goes: this turns nothing on.
        return Ok(());
    }
    Err(Problem::core(CoreProblem::Conflict)
        .with_detail("the module's data is being purged; turn it on once that finished"))
}

/// The household's own value of `module`, whatever the instance says.
async fn household_choice(api: &Api, tx: &mut HouseholdTx, module: &str) -> Result<bool, Problem> {
    let availability = api.store.availability(module)?;
    let choice = api.store.choice(tx, module).await?;
    Ok(availability.household_choice(choice))
}

/// `core/household:<uuid>`, the subject of the module events.
fn household_subject(household: HouseholdId) -> Result<GlobalId, Problem> {
    GlobalId::from_parts("core", "household", household.uuid()).map_err(|e| Problem::internal(&e))
}

/// Whether the caller may manage the household.
async fn may_manage(ctx: &ModuleCtx, principal: &Principal) -> Result<bool, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let allowed = ctx
        .authz()?
        .check(
            &mut tx,
            principal,
            "manage",
            &ObjectRef::new("core/household", scope.household().uuid()),
        )
        .await?;
    tx.rollback().await?;
    Ok(allowed)
}

/// Refuses a share-link principal: its token carries object scopes, and module
/// administration is never a link's business (design D14).
fn refuse_link(principal: &Principal) -> Result<(), Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

/// An event the outbox refused is a wiring mistake in this handler.
fn event_problem(error: &EventError) -> Problem {
    Problem::internal(error)
}

/// `GET /household/modules`.
async fn list_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
) -> Result<Json<Page<ModuleItem>>, Problem> {
    Ok(Json(list(&ctx, &handle, &principal).await?))
}

/// `PUT /household/modules/{id}`.
async fn toggle_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<ModuleItem>, Problem> {
    let request: Toggle = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([stube_sdk::FieldError::new("", e.to_string())]))?;
    Ok(Json(
        toggle(&ctx, &handle, &principal, &id, &request).await?,
    ))
}

/// The household-module routes of `/api/v1`.
#[must_use]
pub fn routes(handle: &ApiHandle) -> Vec<RouteSpec> {
    let list_op = OperationBuilder::new()
        .operation_id(Some("listHouseholdModules"))
        .tag("household")
        .response(
            "200",
            described("The modules of the caller's household", "ModulesPage"),
        )
        .build();
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.description = Some("The module id".to_owned());
    id.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference("Toggle"))).into(),
    );
    let toggle_op = OperationBuilder::new()
        .operation_id(Some("setHouseholdModule"))
        .tag("household")
        .parameter(id)
        .request_body(Some(body))
        .response(
            "200",
            described("The module as the household now sees it", "ModuleItem"),
        )
        .response("404", problem_response("No such module"))
        .response(
            "409",
            problem_response("The module's data is being purged, so it cannot be turned on"),
        )
        .build();
    let components = components();
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            PATH,
            get(list_route).layer(Extension(handle.clone())),
            list_op,
        )
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::PUT,
            "/household/modules/{id}",
            put(toggle_route).layer(Extension(handle.clone())),
            toggle_op,
        )
        .with_meta(RouteMeta::rest(&Method::PUT))
        .with_components(components),
    ]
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
        ("ModuleItem", ModuleItem::schema()),
        ("ModulesPage", ModulesPage::schema()),
        ("Toggle", Toggle::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}
