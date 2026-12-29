//! `GET /api/v1/ui/manifest` (design D6), served by its route spec with a
//! principal the gateway would have verified.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::routing::MethodRouter;
use http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_identity::accounts::{Accounts, NewAccount};
use stube_sdk::background_activity::{Audience, BackgroundActivityProvider};
use stube_sdk::contributions::{
    AllContributions, ContributionError, ContributionValidator, Validators, collect,
};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::mcp::{ToolAnnotations, ToolSpec};
use stube_sdk::openapi::openapi::path::Operation;
use stube_sdk::surface::{AppEntry, ClientSurface};
use stube_sdk::web::{BackgroundDecl, Runtime, WebBundle, WebBundleMeta, WebFile, WindowDefaults};
use stube_sdk::{
    AccountId, BoxFuture, Contributions, GlobalId, HouseholdId, Id, Jti, Manifest, Module,
    ModuleError, ModulesConfig, Principal, PrincipalKind, Problem, Registry, Role, RouteSpec,
    WEB_CONTRACT_VERSION,
};
use stube_testkit::documented::{Documented, Exchange};
use stube_web::Shell;
use stube_web::manifest::{Features, ManifestBuild, ManifestHandle, ManifestModule};
use tower::ServiceExt as _;

const IMPORT_MAP: &str =
    r#"{"imports":{"svelte":"/assets/rt/svelte-9c1d.js","@stube/sdk":"/assets/rt/sdk-41aa.js"}}"#;
const INDEX: &str = concat!(
    "<!doctype html><html><head><script type=\"importmap\">",
    r#"{"imports":{"svelte":"/assets/rt/svelte-9c1d.js","@stube/sdk":"/assets/rt/sdk-41aa.js"}}"#,
    "</script></head><body></body></html>"
);
static SHELL_FILES: [(&str, &[u8]); 2] = [
    ("index.html", INDEX.as_bytes()),
    ("share.html", INDEX.as_bytes()),
];

static FILES_ENTRY: [WebFile; 1] = [WebFile::new("index-3f9a.js", b"export {}")];

/// Files (built, nav "Files"), Calendar (unbuilt) and Notes (no UI); the
/// household has Files and Calendar on.
fn modules() -> Vec<ManifestModule> {
    let files = WebBundle::new(
        "files",
        WebBundleMeta::new("^1", Runtime::Shared { svelte: "5.0.0" }, "index-3f9a.js")
            .css(&["index-77c1.css"])
            .windows(WindowDefaults::new(true).default_size(880, 600))
            .accepts(&["files/file"]),
        &FILES_ENTRY,
    );
    let calendar = WebBundle::new("calendar", WebBundleMeta::unbuilt(), &[]);
    vec![
        ManifestModule::new(
            "notes",
            "0.3.0",
            ClientSurface::new().nav("Notes", "notes"),
            None,
        ),
        ManifestModule::new(
            "files",
            "0.1.0",
            ClientSurface::new()
                .nav("Files", "files")
                .route("/files/folder/{id}"),
            Some(files),
        ),
        ManifestModule::new(
            "calendar",
            "0.2.0",
            ClientSurface::new().nav("Calendar", "calendar"),
            Some(calendar),
        ),
    ]
}

/// A module with a status read, its tool and a background activity provider.
struct Busy(&'static str, Audience);

impl Busy {
    fn provider(&self) -> BackgroundActivityProvider {
        let Self(id, audience) = *self;
        BackgroundActivityProvider::new(
            format!("{id}.scan"),
            "Scans",
            "folder",
            audience,
            format!("/api/{id}/v1/status"),
            format!("{id}_status"),
        )
    }
}

impl Module for Busy {
    fn manifest(&self) -> Manifest {
        Manifest::new(self.0, "0.1.0").contract("^1")
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(RouteSpec::new(
            1,
            Method::GET,
            "/status",
            MethodRouter::new(),
            Operation::new(),
        ));
        contributions.add(
            ToolSpec::builder("status", "Status", "Reads the status")
                .input_schema(serde_json::json!({"type": "object"}))
                .output_schema(serde_json::json!({"type": "object"}))
                .annotations(ToolAnnotations::new(true, false, true, false))
                .rest_counterpart("GET", "/status")
                .build()
                .map_err(|e| ModuleError(e.to_string()))?,
        );
        contributions.add(self.provider());
        Ok(())
    }
}

/// Routes and tools are validated by other crates; here they only need to be known.
struct Known;

impl ContributionValidator for Known {
    fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
        Ok(())
    }
}

const CALENDAR: Busy = Busy("calendar", Audience::ModuleReader);
const FILES: Busy = Busy("files", Audience::HouseholdManager);

/// Calendar, Files and Notes as the server builds them: from their contributions.
fn busy_modules() -> Vec<ManifestModule> {
    let mut registry = Registry::default();
    for module in [CALENDAR, FILES, Busy("notes", Audience::ModuleReader)] {
        registry.register(Box::new(module)).unwrap();
    }
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    validators.register::<RouteSpec>(Box::new(Known)).unwrap();
    validators.register::<ToolSpec>(Box::new(Known)).unwrap();
    let collected = collect(&order, &validators).unwrap();
    assert_eq!(collected.refused, []);
    let versions = ["calendar", "files", "notes"]
        .map(|id| (id, "0.1.0"))
        .into();
    ManifestModule::from_contributions(&collected.contributions, &versions)
}

/// Files and Calendar on, Notes off.
struct On;

impl HouseholdModules for On {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        module: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        let on = module != "notes";
        Box::pin(async move { Ok(on) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(["files".to_owned(), "calendar".to_owned()].into()) })
    }
}

struct Fixture {
    _db: TestDb,
    db: stube_db::Db,
    household: HouseholdId,
    router: Router,
}

/// The manifest route over a database with household "Ziel"; requests carry
/// the principal a test puts in [`principal`]'s extension.
async fn fixture() -> Fixture {
    fixture_with(modules()).await
}

async fn fixture_with(modules: Vec<ManifestModule>) -> Fixture {
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db().clone();
    migrate(
        &db,
        &[stube_db::core_migrations(), stube_identity::migrations()],
    )
    .await
    .unwrap();
    let household = Households::new(db.clone()).create("Ziel").await.unwrap().id;
    let shell = Shell::from_files(&SHELL_FILES).unwrap();
    let handle = ManifestHandle::default();
    handle.start(
        db.clone(),
        ManifestBuild::new(&shell, modules, Features::default()),
    );
    let (keys, _) = KeyRing::generate(1).unwrap();
    let manifest = Manifest::new("core", "0.1.0").contract("^1");
    let ctx = ModuleCtxBuilder::new(
        &manifest,
        serde_json::Value::Null,
        ModuleMetrics::new("core", Arc::new(SharedMetrics::default())),
    )
    .sealer(Arc::new(PgSealer::new(keys)))
    .household_modules(Arc::new(On))
    .cursors(Arc::new(stube_gateway::SealedCursors::new(Arc::new(
        PgSealer::new(KeyRing::generate(1).unwrap().0),
    ))))
    .build()
    .unwrap();
    let spec = stube_web::manifest::routes(&handle).remove(0);
    assert_eq!(spec.meta.scope, stube_sdk::ScopeLevel::ExtraOnly);
    let router = Router::new().route("/api/v1/ui/manifest", spec.handler.with_state(ctx));
    Fixture {
        _db: test_db,
        db,
        household,
        router,
    }
}

/// A household token with `core:read` and `scopes`.
fn user(household: HouseholdId, role: Role, scopes: &[&str]) -> Principal {
    user_of(Id::new(), household, role, scopes)
}

fn user_of(account: AccountId, household: HouseholdId, role: Role, scopes: &[&str]) -> Principal {
    Principal::mint(
        PrincipalKind::User,
        Jti::new("tok"),
        scopes.iter().copied().chain(["core:read"]).collect(),
    )
    .with_account_id(account)
    .with_household_id(household)
    .with_membership_role(role)
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

impl Answer {
    fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap()
    }
}

async fn get(fx: &Fixture, principal: Option<Principal>, headers: &[(&str, &str)]) -> Answer {
    let mut request = Request::get("/api/v1/ui/manifest");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    if let Some(principal) = principal {
        request.extensions_mut().insert(principal);
    }
    let response = fx.router.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    Documented::new(&stube_web::manifest::routes(&ManifestHandle::default())).check(Exchange {
        method: &Method::GET,
        path: "/ui/manifest",
        request: &serde_json::Value::Null,
        status: parts.status,
        headers: &parts.headers,
        answer: &serde_json::from_slice(&body).unwrap_or_default(),
    });
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

#[tokio::test]
async fn member_sees_enabled_modules_with_bundles() {
    let fx = fixture().await;
    let all = ["files:read", "calendar:read"];
    let answer = get(&fx, Some(user(fx.household, Role::Member, &all)), &[]).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.headers["content-type"], "application/json");
    let manifest = answer.json();
    assert_eq!(manifest["contract"], WEB_CONTRACT_VERSION);
    assert!(manifest["build"].as_str().unwrap().starts_with("sha256:"));
    assert_eq!(manifest["household"]["name"], "Ziel");
    // In dock order (by nav name); Notes is off for the household.
    let ids: Vec<_> = manifest["modules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["calendar", "files"]);
    let files = &manifest["modules"][1];
    assert_eq!(files["version"], "0.1.0");
    assert_eq!(files["authorized"], true);
    assert_eq!(files["surface"]["nav"]["name"], "Files");
    assert_eq!(files["surface"]["routes"][0], "/files/folder/{id}");
    let bundle = &files["bundle"];
    assert_eq!(bundle["entry"], "/ui/modules/files/index-3f9a.js");
    assert_eq!(bundle["css"][0], "/ui/modules/files/index-77c1.css");
    assert_eq!(bundle["runtime"], "shared");
    assert_eq!(
        bundle["windows"]["default_size"],
        serde_json::json!([880, 600])
    );
    assert_eq!(bundle["accepts"][0], "files/file");
    assert_eq!(files["content_reads"], serde_json::json!([]));
    assert_eq!(files.get("background_activity"), None);
    assert_eq!(
        manifest["features"],
        serde_json::json!({"notifications": false, "web_push": false, "semantic_search": false})
    );
}

#[tokio::test]
async fn import_map_equals_shell_document() {
    let fx = fixture().await;
    let answer = get(&fx, Some(user(fx.household, Role::Member, &[])), &[]).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    // Byte for byte, as `index.html` carries it.
    assert!(
        answer
            .body
            .contains(&format!("\"import_map\":{IMPORT_MAP},")),
        "{}",
        answer.body
    );
}

#[tokio::test]
async fn owner_gets_admin_system_app() {
    let fx = fixture().await;
    for (role, apps) in [
        (Role::Owner, vec!["search", "settings", "admin"]),
        (Role::Admin, vec!["search", "settings", "admin"]),
        (Role::Member, vec!["search", "settings"]),
        (Role::Guest, vec!["search", "settings"]),
    ] {
        let answer = get(&fx, Some(user(fx.household, role, &[])), &[]).await;
        assert_eq!(
            answer.json()["system_apps"],
            serde_json::json!(apps),
            "{role:?}"
        );
    }
}

#[tokio::test]
async fn instance_admin_member_gets_admin_system_app() {
    let fx = fixture().await;
    let mut new = NewAccount::person("root", "Root");
    new.instance_admin = true;
    let account = Accounts::new(fx.db.clone()).create(new).await.unwrap().id;
    let answer = get(
        &fx,
        Some(user_of(account, fx.household, Role::Member, &[])),
        &[],
    )
    .await;
    assert_eq!(
        answer.json()["system_apps"],
        serde_json::json!(["search", "settings", "admin"])
    );
}

#[tokio::test]
async fn token_without_core_read_is_insufficient_scope() {
    let fx = fixture().await;
    let token = Principal::mint(
        PrincipalKind::User,
        Jti::new("tok"),
        ["files:read"].into_iter().collect(),
    )
    .with_account_id(Id::new())
    .with_household_id(fx.household)
    .with_membership_role(Role::Member);
    let answer = get(&fx, Some(token), &[]).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(
        answer.headers["www-authenticate"],
        "Bearer error=\"insufficient_scope\", scope=\"core:read\""
    );
}

#[tokio::test]
async fn missing_module_scope_marks_unauthorized() {
    let fx = fixture().await;
    let answer = get(
        &fx,
        Some(user(fx.household, Role::Member, &["calendar:read"])),
        &[],
    )
    .await;
    let modules = answer.json()["modules"].clone();
    assert_eq!(modules[0]["authorized"], true);
    // Still listed, so the shell can offer "Allow access".
    assert_eq!(modules[1]["id"], "files");
    assert_eq!(modules[1]["authorized"], false);
}

/// Files offering the app Notebook, with a background surface of its own.
fn files_with_app() -> Vec<ManifestModule> {
    const COPY: &[BackgroundDecl] = &[BackgroundDecl::new("copy", "mini-player", "Copying")];
    let mut meta = WebBundleMeta::new("^1", Runtime::Shared { svelte: "5.0.0" }, "index-3f9a.js")
        .css(&["index-77c1.css"])
        .accepts(&["files/file"]);
    meta.backgrounds = COPY;
    vec![ManifestModule::new(
        "files",
        "0.1.0",
        ClientSurface::new()
            .nav("Files", "files")
            .dynamic_apps()
            .app(
                AppEntry::new("notebook", "Notebook", "file-text")
                    .named("de", "Notizbuch")
                    .route("/notebook")
                    .route("/notebook/note/{id}"),
            ),
        Some(WebBundle::new("files", meta, &FILES_ENTRY)),
    )]
}

#[tokio::test]
async fn dynamic_apps_are_opt_in_and_never_inherited() {
    let fx = fixture_with(files_with_app()).await;
    let answer = get(
        &fx,
        Some(user(fx.household, Role::Member, &["files:read"])),
        &[],
    )
    .await;
    let modules = &answer.json()["modules"];
    assert_eq!(modules[0]["surface"]["dynamic_apps"], true);
    assert_eq!(modules[1]["surface"].get("dynamic_apps"), None);
}

#[tokio::test]
async fn an_app_is_listed_with_its_owners_bundle() {
    let fx = fixture_with(files_with_app()).await;
    let answer = get(
        &fx,
        Some(user(fx.household, Role::Member, &["files:read"])),
        &[],
    )
    .await;
    let modules = answer.json()["modules"].clone();
    assert_eq!(modules[0]["id"], "files");
    assert_eq!(modules[0].get("app_of"), None);
    let app = &modules[1];
    assert_eq!(app["id"], "notebook");
    assert_eq!(app["app_of"], "files");
    assert_eq!(app["version"], "0.1.0");
    assert_eq!(app["authorized"], true);
    assert_eq!(
        app["surface"],
        serde_json::json!({
            "nav": {"name": "Notebook", "icon": "file-text", "names": {"de": "Notizbuch"}},
            "routes": ["/notebook", "/notebook/note/{id}"],
            "open_with": [],
            "share_targets": [],
        })
    );
    assert_eq!(app["bundle"]["entry"], "/ui/modules/files/index-3f9a.js");
    assert_eq!(app["bundle"]["css"][0], "/ui/modules/files/index-77c1.css");
    // The module's own work runs once, for the module.
    assert_eq!(app["bundle"]["backgrounds"], serde_json::json!([]));
    assert_eq!(app["bundle"]["accepts"], serde_json::json!([]));
}

#[tokio::test]
async fn an_app_needs_its_owners_scope() {
    let fx = fixture_with(files_with_app()).await;
    // Not even a scope of the app's own name helps.
    let answer = get(
        &fx,
        Some(user(fx.household, Role::Member, &["notebook:read"])),
        &[],
    )
    .await;
    for module in answer.json()["modules"].as_array().unwrap() {
        assert_eq!(module["authorized"], false, "{module}");
    }
}

#[tokio::test]
async fn an_app_leaves_with_its_owner() {
    let mut modules = files_with_app();
    // The household has `notes` off.
    modules.push(ManifestModule::new(
        "notes",
        "0.1.0",
        ClientSurface::new()
            .nav("Notes", "notes")
            .app(AppEntry::new("recipes", "Recipes", "file-text")),
        None,
    ));
    let fx = fixture_with(modules).await;
    let answer = get(&fx, Some(user(fx.household, Role::Owner, &[])), &[]).await;
    let ids: Vec<_> = answer.json()["modules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|module| module["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, ["files", "notebook"]);
}

#[tokio::test]
async fn unbuilt_bundle_listed_with_reason() {
    let fx = fixture().await;
    let answer = get(&fx, Some(user(fx.household, Role::Member, &[])), &[]).await;
    let calendar = answer.json()["modules"][0].clone();
    assert_eq!(calendar["id"], "calendar");
    assert_eq!(calendar["bundle"], serde_json::Value::Null);
    assert_eq!(calendar["reason"], "not-built");
}

#[tokio::test]
async fn manifest_omits_disabled_and_unauthorized_providers() {
    let fx = fixture_with(busy_modules()).await;
    let both = ["calendar:read", "files:read", "notes:read"];
    // Whether each listed module carries a provider; Notes is off for the household.
    for (role, scopes, expected) in [
        (Role::Owner, &both[..], [true, true]),
        (Role::Admin, &both[..], [true, true]),
        (Role::Member, &both[..], [true, false]),
        (Role::Guest, &both[..], [true, false]),
        (Role::Owner, &both[..1], [true, false]),
    ] {
        let answer = get(&fx, Some(user(fx.household, role, scopes)), &[]).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        let listed: Vec<bool> = answer.json()["modules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|module| module.get("background_activity").is_some())
            .collect();
        assert_eq!(listed, expected, "{role:?} {scopes:?}");
        assert!(!answer.body.contains("notes"), "{}", answer.body);
    }
    let owner = get(&fx, Some(user(fx.household, Role::Owner, &both)), &[]).await;
    assert_eq!(
        owner.json()["modules"][1]["background_activity"],
        serde_json::to_value(FILES.provider()).unwrap()
    );
}

#[tokio::test]
async fn link_principal_is_forbidden() {
    let fx = fixture().await;
    let link: GlobalId = "stube:core:link:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"
        .parse()
        .unwrap();
    let principal = Principal::mint_link(
        link,
        fx.household,
        Jti::new("link"),
        ["files:read"].into_iter().collect(),
    );
    let answer = get(&fx, Some(principal), &[]).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert!(
        answer.body.contains("urn:stube:problem:forbidden"),
        "{}",
        answer.body
    );
}

#[tokio::test]
async fn instance_admin_token_is_household_required() {
    let fx = fixture().await;
    let admin = Principal::mint(
        PrincipalKind::User,
        Jti::new("adm"),
        ["instance:admin"].into_iter().collect(),
    )
    .with_account_id(Id::new());
    let answer = get(&fx, Some(admin), &[]).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert!(
        answer.body.contains("urn:stube:problem:household-required"),
        "{}",
        answer.body
    );
}

#[tokio::test]
async fn unauthenticated_is_401() {
    let fx = fixture().await;
    let answer = get(&fx, None, &[]).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{}", answer.body);
}

#[tokio::test]
async fn matching_if_none_match_is_304() {
    let fx = fixture().await;
    let member = user(fx.household, Role::Member, &[]);
    let first = get(&fx, Some(member.clone()), &[]).await;
    assert_eq!(first.headers["cache-control"], "private, no-cache");
    let etag = first.headers["etag"].to_str().unwrap().to_owned();
    let build = first.json()["build"].as_str().unwrap().to_owned();
    assert!(etag.starts_with(&format!("\"{build}-")), "{etag}");

    let again = get(&fx, Some(member.clone()), &[("if-none-match", &etag)]).await;
    assert_eq!(again.status, StatusCode::NOT_MODIFIED);
    assert_eq!(again.headers["etag"], etag.as_str());
    assert_eq!(again.body, "");
    assert_eq!(again.headers["cache-control"], "private, no-cache");

    // The tag of the compressed copy names the same manifest.
    let gzip = format!("{}-gzip\"", etag.trim_end_matches('"'));
    let compressed = get(&fx, Some(member.clone()), &[("if-none-match", &gzip)]).await;
    assert_eq!(compressed.status, StatusCode::NOT_MODIFIED);

    // Another body, another tag: the owner sees the admin app.
    let owner = get(
        &fx,
        Some(user(fx.household, Role::Owner, &[])),
        &[("if-none-match", &etag)],
    )
    .await;
    assert_eq!(owner.status, StatusCode::OK);
    assert_ne!(owner.headers["etag"], etag.as_str());
}
