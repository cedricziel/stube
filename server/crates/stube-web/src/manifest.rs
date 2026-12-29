//! `GET /api/v1/ui/manifest` (design D6): what the shell needs to boot for
//! the signed-in household. The build id, contract and import map; the
//! household; the modules enabled for it, with their surfaces, bundles and
//! background activity providers; the system apps the role may open; and the
//! features the server offers.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use axum::Extension;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{CACHE_CONTROL, CONTENT_TYPE, WWW_AUTHENTICATE};
use http::{HeaderValue, Method};
use serde::Serialize;
use serde_json::value::RawValue;
use sha2::{Digest as _, Sha256};
use stube_db::households::Households;
use stube_db::{Db, ModuleTxSource};
use stube_identity::accounts::Accounts;
use stube_sdk::background_activity::{Audience, BackgroundActivityProvider};
use stube_sdk::contributions::AllContributions;
use stube_sdk::openapi::openapi::header::Header;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::response::Response as ApiResponse;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::surface::{AppEntry, ClientSurface, MimeRoute, NavEntry};
use stube_sdk::web::{Runtime, WebBundle};
use stube_sdk::web_contract::WEB_CONTRACT_VERSION;
use stube_sdk::{
    CORE_ID, Contributions, CoreProblem, ETag, HouseholdId, IfNoneMatch, ModuleCtx, ModuleError,
    Principal, PrincipalKind, Problem, Role, RouteMeta, RouteSpec, ScopeLevel,
};

use crate::Shell;
use crate::validator::SHELL_SVELTE;

/// The manifest's path under `/api/v1`.
const PATH: &str = "/ui/manifest";

/// The services of a started core, set once it started. The manifest and
/// desktop routes are contributed when the server loads; until then they
/// answer `not-ready`.
#[derive(Debug, Clone, Default)]
pub struct ManifestHandle(Arc<OnceLock<ManifestServices>>);

impl ManifestHandle {
    /// Serves `build` from `db` once the core started; later calls change
    /// nothing.
    pub fn start(&self, db: Db, build: ManifestBuild) {
        // Fails only for an invalid module id, which `core` is not; the
        // manifest is served either way.
        let desktops = ModuleTxSource::new(db.clone(), CORE_ID)
            .inspect_err(|error| tracing::error!(%error, "desktops are unavailable"))
            .ok();
        let _ = self.0.set(ManifestServices {
            households: Households::new(db.clone()),
            accounts: Accounts::new(db),
            desktops,
            build,
        });
    }

    pub(crate) fn get(&self) -> Result<&ManifestServices, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// The features the server offers, from discovery (design D6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = UiFeatures)]
#[non_exhaustive]
pub struct Features {
    /// A `notify` provider is present.
    pub notifications: bool,
    /// The `notify` provider advertises a VAPID key.
    pub web_push: bool,
    /// `search.semantic_spaces` is not empty.
    pub semantic_search: bool,
}

/// One module the instance runs, as the manifest lists it once a household
/// has it on.
#[derive(Debug, Clone)]
pub struct ManifestModule {
    id: &'static str,
    version: &'static str,
    surface: ClientSurface,
    bundle: Option<WebBundle>,
    activity: Option<BackgroundActivityProvider>,
    /// The module an app belongs to; `None` for a module itself.
    app_of: Option<&'static str>,
    /// `<id>:read`, which a token needs to open the module.
    read_scope: String,
}

impl ManifestModule {
    /// Module `id` at `version` with its `surface` and web `bundle`, if it
    /// contributes one.
    #[must_use]
    pub fn new(
        id: &'static str,
        version: &'static str,
        surface: ClientSurface,
        bundle: Option<WebBundle>,
    ) -> Self {
        Self {
            id,
            version,
            surface,
            bundle,
            activity: None,
            app_of: None,
            read_scope: format!("{id}:read"),
        }
    }

    /// The module's further apps, each listed like a module: with the module's version,
    /// bundle and read scope, but none of what the module does without a window.
    fn apps(&self) -> Vec<Self> {
        self.surface
            .apps
            .iter()
            .map(|app| {
                let mut surface = ClientSurface::new().nav(app.nav.name, app.nav.icon);
                surface.routes.clone_from(&app.routes);
                let bundle = self.bundle.map(|mut bundle| {
                    bundle.meta = bundle.meta.backgrounds(&[]).accepts(&[]);
                    bundle
                });
                Self {
                    app_of: Some(self.id),
                    read_scope: self.read_scope.clone(),
                    ..Self::new(app.id, self.version, surface, bundle)
                }
            })
            .collect()
    }

    /// The module whose switch and bundle this entry uses.
    fn owner(&self) -> &'static str {
        self.app_of.unwrap_or(self.id)
    }

    /// Each module of `versions` (id → version, the instance's modules)
    /// with its surface, bundle and background activity provider among the
    /// validated `all`.
    #[must_use]
    pub fn from_contributions(
        all: &AllContributions,
        versions: &BTreeMap<&'static str, &'static str>,
    ) -> Vec<Self> {
        let surfaces: BTreeMap<_, _> = all.get::<ClientSurface>().collect();
        let bundles: BTreeMap<_, _> = all
            .get::<WebBundle>()
            .map(|(owner, bundle)| (owner, *bundle))
            .collect();
        let providers: BTreeMap<_, _> = all.get::<BackgroundActivityProvider>().collect();
        versions
            .iter()
            .map(|(&id, &version)| {
                let surface = surfaces.get(id).map(|s| (*s).clone()).unwrap_or_default();
                let mut module = Self::new(id, version, surface, bundles.get(id).copied());
                module.activity = providers.get(id).map(|&provider| provider.clone());
                module
            })
            .collect()
    }

    /// The module's entry in the manifest: the bundle's paths absolute
    /// under `/ui/modules/<id>/`, or `bundle: null` with the reason. The
    /// background activity provider is listed only to a caller who is in its
    /// audience: an `authorized` one, and for household work a `manager`.
    fn entry(&self, authorized: bool, manager: bool) -> Entry {
        let (bundle, reason) = match &self.bundle {
            Some(bundle) if bundle.meta.built => (Some(bundle_info(self.owner(), bundle)), None),
            Some(_) => (None, Some("not-built")),
            None => (None, None),
        };
        Entry {
            id: self.id,
            version: self.version,
            authorized,
            surface: self.surface.clone(),
            bundle,
            reason,
            content_reads: &[],
            app_of: self.app_of,
            background_activity: self.activity.clone().filter(|provider| {
                authorized && (provider.audience == Audience::ModuleReader || manager)
            }),
        }
    }

    /// The dock's sort key: modules with a nav entry first, by its name
    /// regardless of case, then the id.
    fn dock_key(&self) -> (bool, String, &'static str) {
        let name = self.surface.nav.as_ref().map(|nav| nav.name.to_lowercase());
        (name.is_none(), name.unwrap_or_default(), self.id)
    }
}

/// One enabled module.
#[derive(Serialize, ToSchema)]
#[schema(as = UiModule)]
struct Entry {
    id: &'static str,
    version: &'static str,
    /// Whether the session may read the module.
    authorized: bool,
    surface: ClientSurface,
    /// `null` when the module has no web UI, or none was built.
    bundle: Option<BundleInfo>,
    /// Why a module that has a web UI lists no bundle.
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    #[schema(value_type = Vec<String>)]
    content_reads: &'static [&'static str],
    /// The module this app belongs to, when it is not one itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    app_of: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    background_activity: Option<BackgroundActivityProvider>,
}

/// What the shell loads a module's web UI from.
#[derive(Serialize, ToSchema)]
#[schema(as = UiBundle)]
pub(crate) struct BundleInfo {
    /// The absolute path of the entry module.
    entry: String,
    /// The absolute paths of the stylesheets.
    css: Vec<String>,
    /// The web contract range the bundle supports, such as `^1`.
    #[schema(value_type = String)]
    contract: &'static str,
    /// `shared` or `bundled`.
    #[schema(value_type = String)]
    runtime: &'static str,
    windows: BundleWindows,
    backgrounds: Vec<BundleBackground>,
    /// The object types a window may accept.
    #[schema(value_type = Vec<String>)]
    accepts: &'static [&'static str],
}

/// How a module's windows open; sizes are width and height in CSS pixels.
#[derive(Serialize, ToSchema)]
#[schema(as = UiBundleWindows)]
struct BundleWindows {
    multi: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    default_size: Option<[u32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_size: Option<[u32; 2]>,
}

/// A surface that runs without a window, such as a mini-player.
#[derive(Serialize, ToSchema)]
#[schema(as = UiBundleBackground)]
struct BundleBackground {
    id: &'static str,
    slot: &'static str,
    title: &'static str,
    autostart: bool,
}

/// `bundle` of module `id`, with its paths absolute.
pub(crate) fn bundle_info(id: &str, bundle: &WebBundle) -> BundleInfo {
    let meta = &bundle.meta;
    let at = |path: &str| format!("/ui/modules/{id}/{path}");
    BundleInfo {
        entry: at(meta.entry),
        css: meta.css.iter().map(|css| at(css)).collect(),
        contract: meta.contract,
        runtime: match meta.runtime {
            Runtime::Shared { .. } => "shared",
            _ => "bundled",
        },
        windows: BundleWindows {
            multi: meta.windows.multi,
            default_size: meta.windows.default_size.map(<[u32; 2]>::from),
            min_size: meta.windows.min_size.map(<[u32; 2]>::from),
        },
        backgrounds: meta
            .backgrounds
            .iter()
            .map(|b| BundleBackground {
                id: b.id,
                slot: b.slot,
                title: b.title,
                autostart: b.autostart,
            })
            .collect(),
        accepts: meta.accepts,
    }
}

/// What the manifest and the desktop are served from once the core has
/// started.
#[derive(Debug)]
pub(crate) struct ManifestServices {
    households: Households,
    accounts: Accounts,
    /// Household transactions on `core.web_desktops`.
    pub(crate) desktops: Option<ModuleTxSource>,
    pub(crate) build: ManifestBuild,
}

/// The part of the manifest every household shares, known when the server
/// loads.
#[derive(Debug)]
pub struct ManifestBuild {
    build: String,
    import_map: Option<Box<RawValue>>,
    modules: Vec<ManifestModule>,
    features: Features,
}

impl ManifestBuild {
    /// The build id the shell compares to learn that the server changed.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.build
    }

    /// The ids of the modules of `enabled` with a nav entry, in dock order:
    /// the apps a desktop pins until its owner changes them.
    pub(crate) fn pinned<'a>(&'a self, enabled: &BTreeSet<String>) -> Vec<&'a str> {
        self.modules
            .iter()
            .filter(|m| m.surface.nav.is_some() && enabled.contains(m.owner()))
            .map(|m| m.id)
            .collect()
    }

    /// The manifest part of `shell` and the instance's `modules`.
    #[must_use]
    pub fn new(shell: &Shell, mut modules: Vec<ManifestModule>, features: Features) -> Self {
        // `Shell` admits only a JSON import map. Unbuilt, the shell has none
        // (`null`); its placeholder page never asks for the manifest.
        let import_map = shell
            .import_map()
            .and_then(|map| RawValue::from_string(map.to_owned()).ok());
        let apps: Vec<_> = modules.iter().flat_map(ManifestModule::apps).collect();
        modules.extend(apps);
        modules.sort_by_key(ManifestModule::dock_key);
        let mut hash = Sha256::new();
        hash.update(shell.index());
        for module in &modules {
            let entry = serde_json::json!(module.entry(true, true));
            hash.update(entry.to_string().as_bytes());
        }
        let build = format!("sha256:{}", &hex(&hash.finalize())[..32]);
        Self {
            build,
            import_map,
            modules,
            features,
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// The manifest route, served by the services `handle` holds.
#[must_use]
pub fn routes(handle: &ManifestHandle) -> Vec<RouteSpec> {
    let op = OperationBuilder::new()
        .operation_id(Some("getUiManifest"))
        .tag("web")
        .description(Some(
            "What the web shell boots from. Honours `If-None-Match`.",
        ))
        .response(
            "200",
            versioned(
                ApiResponse::builder()
                    .description("The manifest of the caller's household")
                    .content(
                        "application/json",
                        Content::new(Some(Ref::from_schema_name("ShellManifest"))),
                    )
                    .build(),
            ),
        )
        .response("304", ApiResponse::new("The manifest is unchanged"))
        .build();
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            PATH,
            get(manifest).layer(Extension(handle.clone())),
            op,
        )
        // An `instance:admin` token carries no `core:read`; the handler
        // checks the scope so it learns it needs a household.
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::ExtraOnly))
        .with_components(components()),
    ]
}

/// The `OpenAPI` components of the manifest.
fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("ShellManifest", Document::schema()),
        ("UiRuntime", RuntimeInfo::schema()),
        ("UiImportMap", ImportMap::schema()),
        ("UiHousehold", HouseholdInfo::schema()),
        ("UiModule", Entry::schema()),
        ("UiBundle", BundleInfo::schema()),
        ("UiBundleWindows", BundleWindows::schema()),
        ("UiBundleBackground", BundleBackground::schema()),
        ("UiFeatures", Features::schema()),
        ("ClientSurface", ClientSurface::schema()),
        ("AppEntry", AppEntry::schema()),
        ("NavEntry", NavEntry::schema()),
        ("MimeRoute", MimeRoute::schema()),
        (
            "BackgroundActivityProvider",
            BackgroundActivityProvider::schema(),
        ),
        ("BackgroundActivityAudience", Audience::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

/// `response` with the `ETag` of what it carries or stored.
pub(crate) fn versioned(mut response: ApiResponse) -> ApiResponse {
    let mut tag = Header::new(ObjectBuilder::new().schema_type(Type::String));
    tag.description = Some("The version of the document".to_owned());
    response.headers.insert("ETag".to_owned(), tag.into());
    response
}

/// The core part that contributes the manifest route.
pub fn contribute(
    handle: &ManifestHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        for route in routes(&handle)
            .into_iter()
            .chain(crate::desktop::routes(&handle))
        {
            contributions.add(route);
        }
        Ok(())
    }
}

/// What the web shell boots from.
#[derive(Serialize, ToSchema)]
#[schema(as = ShellManifest)]
struct Document {
    /// Changes with the shell's build and every bundle's metadata.
    build: String,
    /// The version of the web contract the shell offers.
    contract: &'static str,
    runtime: RuntimeInfo,
    /// `null` when the server was built without the shell.
    #[schema(value_type = Option<ImportMap>)]
    import_map: Option<Box<RawValue>>,
    household: HouseholdInfo,
    /// The enabled modules in dock order.
    modules: Vec<Entry>,
    /// The system apps the caller may open: `search`, `settings` and `admin`.
    system_apps: Vec<&'static str>,
    features: Features,
}

/// The import map of the shell's build.
#[derive(ToSchema)]
#[schema(as = UiImportMap)]
#[expect(dead_code, reason = "the map is served as the build wrote it")]
struct ImportMap {
    imports: BTreeMap<String, String>,
}

/// The framework the shell shares with bundles.
#[derive(Serialize, ToSchema)]
#[schema(as = UiRuntime)]
struct RuntimeInfo {
    /// The Svelte version.
    svelte: &'static str,
}

/// The caller's household.
#[derive(Serialize, ToSchema)]
#[schema(as = UiHousehold)]
struct HouseholdInfo {
    #[schema(value_type = String)]
    id: HouseholdId,
    name: String,
}

async fn manifest(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ManifestHandle>,
    principal: Principal,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    let services = handle.get()?;
    let shared = &services.build;
    let household = household_user(&principal, "core:read")?;
    let name = services
        .households
        .get(household)
        .await
        .map_err(|e| Problem::internal(&e))?
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?
        .name;
    let enabled = ctx.household_modules().enabled_set(household).await?;
    // The roles that hold `core/household#manage`.
    let manager = matches!(principal.membership_role(), Some(Role::Owner | Role::Admin));
    let modules = shared
        .modules
        .iter()
        .filter(|module| enabled.contains(module.owner()))
        .map(|module| module.entry(principal.scopes().has(&module.read_scope), manager))
        .collect();
    // A household token never carries `instance:admin`: the account says
    // whether its holder administers the instance.
    let admin = manager || instance_admin(&services.accounts, &principal).await?;
    let mut system_apps = vec!["search", "settings"];
    if admin {
        system_apps.push("admin");
    }
    let document = Document {
        build: shared.build.clone(),
        contract: WEB_CONTRACT_VERSION,
        runtime: RuntimeInfo {
            svelte: SHELL_SVELTE,
        },
        import_map: shared.import_map.clone(),
        household: HouseholdInfo {
            id: household,
            name,
        },
        modules,
        system_apps,
        features: shared.features,
    };
    let body = serde_json::to_vec(&document).map_err(|e| Problem::internal(&e))?;
    let etag = ETag::new(format!(
        "{}-{}",
        shared.build,
        &hex(&Sha256::digest(&body))[..16]
    ))
    .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    let cache = [(CACHE_CONTROL, HeaderValue::from_static("private, no-cache"))];
    if let Err(unchanged) = if_none_match.check(&etag) {
        return Ok((cache, unchanged).into_response());
    }
    let json = [(CONTENT_TYPE, HeaderValue::from_static("application/json"))];
    Ok((cache, json, etag, body).into_response())
}

/// The household of `principal`, a person signed in to one with `scope`.
/// The desktop belongs to a person in a household: share links, agents and
/// service accounts have no shell, and an `instance:admin` token learns it
/// needs a household. Such routes leave the scope check to this
/// ([`ScopeLevel::ExtraOnly`]) so that the token learns that first.
pub(crate) fn household_user(
    principal: &Principal,
    scope: &'static str,
) -> Result<HouseholdId, Problem> {
    if principal.kind() != PrincipalKind::User {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let Some(household) = principal.household_id() else {
        return Err(Problem::core(CoreProblem::HouseholdRequired));
    };
    if !principal.scopes().has(scope) {
        let challenge = format!("Bearer error=\"insufficient_scope\", scope=\"{scope}\"");
        let problem = Problem::core(CoreProblem::Forbidden);
        return Err(match HeaderValue::from_str(&challenge) {
            Ok(challenge) => problem.with_header(WWW_AUTHENTICATE, challenge),
            Err(_) => problem,
        });
    }
    Ok(household)
}

/// Whether `principal`'s account administers the instance.
async fn instance_admin(accounts: &Accounts, principal: &Principal) -> Result<bool, Problem> {
    let Some(account) = principal.account_id() else {
        return Ok(false);
    };
    let account = accounts
        .get(account)
        .await
        .map_err(|e| Problem::internal(&e))?;
    Ok(account.is_some_and(|account| account.instance_admin))
}
