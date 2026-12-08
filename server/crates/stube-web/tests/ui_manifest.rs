//! `GET /api/v1/ui/manifest` (design D6), served by its route spec with a
//! principal the gateway would have verified.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt as _;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_identity::accounts::{Accounts, NewAccount};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::surface::ClientSurface;
use stube_sdk::web::{Runtime, WebBundle, WebBundleMeta, WebFile, WindowDefaults};
use stube_sdk::{
    AccountId, BoxFuture, GlobalId, HouseholdId, Id, Jti, Manifest, Principal, PrincipalKind,
    Problem, Role, WEB_CONTRACT_VERSION,
};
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
static SHELL_FILES: [(&str, &[u8]); 1] = [("index.html", INDEX.as_bytes())];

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
        ManifestBuild::new(&shell, modules(), Features::default()),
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
