//! Starting with the versions of modules that an instance administrator approved.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::process::Command;
use std::time::Duration;

use parity::Fixture;
use serde_json::{Value, json};
use stube::server;
use stube::wasm_modules::{Found, find};
use stube::worker::{self, Worker};
use stube_db::module_packages::{self, Approval, Checked};
use stube_sdk::Module;
use stube_sdk::db::sqlx;
use uuid::Uuid;

const COMPONENT: &[u8] = include_bytes!("../../stube-wasm/tests/components/contract-1.63.wasm");
const SCOPES: &str = "core:read shelf:read shelf:write";

fn built_in() -> Vec<Box<dyn Module>> {
    vec![Box::new(stube_tables::Tables::default())]
}

fn manifest(version: &str) -> String {
    format!("id = \"shelf\"\nname = \"Shelf\"\nversion = \"{version}\"\ncontract = \"^1.63\"\n")
}

async fn started() -> Fixture {
    let f = Fixture::with_modules(built_in()).await;
    f.admin_sql(&["UPDATE core.accounts SET instance_admin = true WHERE username = 'parity'"])
        .await;
    f.own_home().await;
    f
}

/// A `version` of the module `shelf` that waits for an approval, and the SHA-256 that is shown.
async fn waiting(f: &Fixture, version: &str) -> (Uuid, String) {
    let (id, db) = (Uuid::now_v7(), f.db());
    let about = manifest(version);
    let sha256 = module_packages::digest(about.as_bytes(), COMPONENT);
    let mut tx = db.instance_tx().await.unwrap();
    module_packages::request(&mut tx, id, "ada/shelf", version, Uuid::now_v7(), f.account)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(module_packages::checking(db, id).await.unwrap());
    let checked = Checked {
        repository_id: 7,
        module_id: "shelf",
        module_name: "Shelf",
        manifest: about.as_bytes(),
        component: COMPONENT,
        sha256,
        actions: json!([]),
    };
    assert!(module_packages::ready(db, id, &checked).await.unwrap());
    let shown = sha256
        .iter()
        .fold(String::new(), |hex, byte| format!("{hex}{byte:02x}"));
    (id, shown)
}

/// Approves `version` of the module `shelf`, as after a fetch.
async fn approved(f: &Fixture, version: &str) -> Uuid {
    let (id, shown) = waiting(f, version).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    let approval = module_packages::approve(&mut tx, id, &shown, f.account).await;
    assert_eq!(approval.unwrap(), Approval::Done);
    tx.commit().await.unwrap();
    id
}

/// Starts the server again as `main` does, with `more` configuration.
async fn restart(f: &mut Fixture, more: &[(&'static str, String)]) {
    let sources = f.sources(more);
    let found = find(&sources, built_in).await.unwrap();
    let loaded = server::load_with(&sources, &found, built_in()).unwrap();
    f.restart(found.equip(loaded, built_in)).await;
}

/// What the administrator sees of a version: whether it runs, and why not.
fn seen(f: &Fixture, id: Uuid) -> (bool, Value) {
    let admin = f.instance_admin_token(Duration::ZERO);
    let list = f.rest(&admin, "GET", "/api/v1/admin/module-packages", None);
    assert_eq!(list.status, 200, "{}", list.text);
    let mut items = list.body["items"].as_array().unwrap().iter();
    let item = items.find(|item| item["id"] == json!(id)).unwrap();
    (
        item["running"].as_bool().unwrap(),
        item["not_running"].clone(),
    )
}

/// The home's entry of the module `shelf`, as its manager sees it.
fn entry(f: &Fixture) -> Option<Value> {
    let admin = f.token("user", "core:read core:write core:admin", "/api", f.home);
    let list = f.rest(&admin, "GET", "/api/v1/household/modules", None);
    let items = list.body["items"].as_array().unwrap().iter();
    items.clone().find(|item| item["id"] == "shelf").cloned()
}

fn turn_on(f: &Fixture) {
    let admin = f.token("user", "core:read core:write core:admin", "/api", f.home);
    let path = "/api/v1/household/modules/shelf";
    let answer = f.rest(&admin, "PUT", path, Some(json!({"enabled": true})));
    assert_eq!(answer.status, 200, "{}", answer.text);
}

fn call(f: &Fixture, action: &str, input: Value) -> parity::Reply {
    let token = f.token_for(f.account, "user", SCOPES, "/api");
    let path = format!("/api/shelf/v1/actions/{action}");
    f.rest(&token, "POST", &path, Some(input))
}

#[tokio::test(flavor = "multi_thread")]
async fn approved_version_runs_after_a_restart_without_github() {
    let mut f = started().await;
    let first = approved(&f, "1.0.0").await;
    assert_eq!(seen(&f, first), (false, json!("installing-off")));
    assert_eq!(entry(&f), None);

    // Nothing here reaches GitHub.
    restart(&mut f, &[]).await;
    assert_eq!(seen(&f, first), (true, Value::Null));
    assert_eq!(entry(&f).unwrap()["enabled"], false);
    turn_on(&f);
    let made = call(&f, "new_list", json!({"title": "Pantry"}));
    assert_eq!(made.status, 200, "{}", made.text);

    // The running version does not stand in the way of its update.
    let (second, sha256) = waiting(&f, "1.1.0").await;
    let admin = f.instance_admin_token(Duration::ZERO);
    let path = format!("/api/v1/admin/module-packages/{second}/approval");
    let answer = f.rest(&admin, "POST", &path, Some(json!({"sha256": sha256})));
    assert_eq!(answer.status, 200, "{}", answer.text);
    assert_eq!(seen(&f, first), (true, Value::Null));
    assert_eq!(seen(&f, second), (false, json!("restart-needed")));
    restart(&mut f, &[]).await;
    assert_eq!(seen(&f, first), (false, Value::Null));
    assert_eq!(seen(&f, second), (true, Value::Null));
    let home = entry(&f).unwrap();
    assert_eq!(
        (&home["version"], &home["enabled"]),
        (&json!("1.1.0"), &json!(true))
    );
    let items = call(&f, "list_items", json!({"id": made.body["id"]}));
    assert_eq!(items.status, 200, "{}", items.text);
    f.stop().await;
}

fn change(f: &Fixture, method: &str, id: Uuid, body: Option<Value>) -> parity::Reply {
    let admin = f.instance_admin_token(Duration::ZERO);
    let path = format!("/api/v1/admin/module-packages/{id}/approval");
    f.rest(&admin, method, &path, body)
}

#[tokio::test(flavor = "multi_thread")]
async fn previous_version_runs_again() {
    let mut f = started().await;
    let (first, sha256) = waiting(&f, "1.0.0").await;
    let shown = || Some(json!({"sha256": sha256}));
    restart(&mut f, &[]).await;
    assert_eq!(change(&f, "POST", first, shown()).status, 200);
    restart(&mut f, &[]).await;
    turn_on(&f);
    let made = call(&f, "new_list", json!({"title": "Pantry"}));
    assert_eq!(made.status, 200, "{}", made.text);
    let second = approved(&f, "1.1.0").await;
    restart(&mut f, &[]).await;
    assert_eq!(seen(&f, second), (true, Value::Null));

    let back = change(&f, "POST", first, shown());
    assert_eq!(back.status, 200, "{}", back.text);
    restart(&mut f, &[]).await;
    assert_eq!(seen(&f, first), (true, Value::Null));
    assert_eq!(seen(&f, second), (false, Value::Null));
    assert_eq!(entry(&f).unwrap()["version"], "1.0.0");
    let items = call(&f, "list_items", json!({"id": made.body["id"]}));
    assert_eq!(items.status, 200, "{}", items.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stopped_module_keeps_its_records() {
    let mut f = started().await;
    let (id, sha256) = waiting(&f, "1.0.0").await;
    restart(&mut f, &[]).await;
    let shown = || Some(json!({"sha256": sha256}));
    assert_eq!(change(&f, "POST", id, shown()).status, 200);
    restart(&mut f, &[]).await;
    turn_on(&f);
    let made = call(&f, "new_list", json!({"title": "Pantry"}));
    assert_eq!(made.status, 200, "{}", made.text);

    // The operator can still stop it after switching installing off.
    let off = ("STUBE_WASM_MODULES__INSTALL", "false".to_owned());
    restart(&mut f, &[off]).await;
    let old = f.instance_admin_token(Duration::from_mins(11));
    let path = format!("/api/v1/admin/module-packages/{id}/approval");
    assert_eq!(f.rest(&old, "DELETE", &path, None).status, 401);
    let owner = f.token("user", "core:read core:write core:admin", "/api", f.home);
    assert_eq!(f.rest(&owner, "DELETE", &path, None).status, 403);
    let stopped = change(&f, "DELETE", id, None);
    assert_eq!(stopped.status, 204, "{}", stopped.text);
    assert_eq!(change(&f, "DELETE", id, None).status, 409);
    assert_eq!(change(&f, "DELETE", Uuid::now_v7(), None).status, 404);
    let admin = f.instance_admin_token(Duration::ZERO);
    let log = f.rest(&admin, "GET", "/api/v1/admin/audit", None);
    let entries = log.body["items"].as_array().unwrap();
    let noted = entries.iter().filter(|e| e["action"] == "module.stopped");
    assert_eq!(noted.count(), 1, "{}", log.text);
    restart(&mut f, &[]).await;
    assert_eq!(seen(&f, id), (false, Value::Null));
    assert_eq!(entry(&f), None);

    assert_eq!(change(&f, "POST", id, shown()).status, 200);
    restart(&mut f, &[]).await;
    assert_eq!(entry(&f).unwrap()["enabled"], true);
    let items = call(&f, "list_items", json!({"id": made.body["id"]}));
    assert_eq!(items.status, 200, "{}", items.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn damaged_package_is_left_out() {
    let mut f = started().await;
    let id = approved(&f, "1.0.0").await;
    f.admin_sql(&["UPDATE core.module_packages SET component = component || '\\x00'"])
        .await;
    restart(&mut f, &[]).await;
    assert_eq!(seen(&f, id), (false, json!("damaged")));
    assert_eq!(entry(&f), None);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn version_that_no_longer_fits_is_left_out() {
    let mut f = started().await;
    let id = approved(&f, "1.0.0").await;
    let about = manifest("1.0.0").replace("^1.63", "^99");
    let sha256 = module_packages::digest(about.as_bytes(), COMPONENT);
    let admin = f.admin_pool().await;
    sqlx::query("UPDATE core.module_packages SET manifest = $1, sha256 = $2")
        .bind(about.as_bytes())
        .bind(sha256.as_slice())
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    restart(&mut f, &[]).await;
    assert_eq!(seen(&f, id), (false, json!("cannot-run")));
    assert_eq!(entry(&f), None);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn disabled_module_is_not_shown_as_running() {
    let mut f = started().await;
    let id = approved(&f, "1.0.0").await;
    let off = ("STUBE_MODULES__SHELF__ENABLED", "false".to_owned());
    restart(&mut f, &[off]).await;
    assert_eq!(seen(&f, id), (false, json!("disabled")));
    assert_eq!(entry(&f), None);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_wins_over_an_approved_version() {
    let mut f = started().await;
    let id = approved(&f, "1.0.0").await;
    let folder = tempfile::TempDir::new().unwrap();
    let package = folder.path().join("shelf");
    std::fs::create_dir(&package).unwrap();
    std::fs::write(package.join("module.toml"), manifest("2.0.0")).unwrap();
    std::fs::write(package.join("module.wasm"), COMPONENT).unwrap();
    let setting = folder.path().display().to_string();
    let more = [("STUBE_WASM_MODULES__FOLDER", setting)];
    restart(&mut f, &more).await;
    assert_eq!(seen(&f, id), (false, json!("replaced-by-folder")));
    assert_eq!(entry(&f).unwrap()["version"], "2.0.0");

    // Without the folder, nobody knows whether it has one.
    let gone = folder.path().join("not-mounted").display().to_string();
    restart(&mut f, &[("STUBE_WASM_MODULES__FOLDER", gone)]).await;
    assert_eq!(seen(&f, id), (false, json!("folder-unreadable")));
    assert_eq!(entry(&f), None);

    // A broken one in the folder keeps its ID too.
    std::fs::write(package.join("module.wasm"), b"broken").unwrap();
    restart(&mut f, &more).await;
    assert_eq!(seen(&f, id), (false, json!("replaced-by-folder")));
    assert_eq!(entry(&f), None);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn install_off_loads_none() {
    let mut f = started().await;
    let id = approved(&f, "1.0.0").await;
    let off = ("STUBE_WASM_MODULES__INSTALL", "false".to_owned());
    restart(&mut f, &[off]).await;
    assert_eq!(seen(&f, id), (false, json!("installing-off")));
    assert_eq!(entry(&f), None);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restored_database_decides_what_runs() {
    let mut f = started().await;
    let old = approved(&f, "1.0.0").await;
    let admin = f.admin_pool().await;
    let backup: Value = sqlx::query_scalar("SELECT jsonb_agg(p) FROM core.module_packages p")
        .fetch_one(&admin)
        .await
        .unwrap();
    let new = approved(&f, "1.1.0").await;
    restart(&mut f, &[]).await;
    assert!(seen(&f, new).0);

    // The data folder stays the newer one.
    f.admin_sql(&["DELETE FROM core.module_packages"]).await;
    sqlx::query(
        "INSERT INTO core.module_packages \
         SELECT * FROM jsonb_populate_recordset(NULL::core.module_packages, $1)",
    )
    .bind(backup)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    restart(&mut f, &[]).await;
    assert_eq!(seen(&f, old), (true, Value::Null));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn late_database_restarts_the_server() {
    let f = started().await;
    let closed = format!("postgres://stube@127.0.0.1:{}/stube", net::closed_port());
    let late = ("STUBE_DATABASE__URL", closed);
    let installing = find(&f.sources(std::slice::from_ref(&late)), built_in).await;
    let installing = installing.unwrap();
    // Stops the server once it is ready.
    let ends = async |found: &Found| {
        let addr = format!("127.0.0.1:{}", net::closed_port());
        let sources = f.sources(&[("STUBE_SERVER__LISTEN", addr.clone())]);
        let loaded = server::load_with(&sources, found, built_in()).unwrap();
        let stop = async move {
            loop {
                let addr = addr.clone();
                let asked = tokio::task::spawn_blocking(move || net::get(&addr, "/readyz"));
                if asked.await.unwrap().is_some_and(|r| r.contains(" 200 ")) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        let serving = server::serve(loaded, axum::Router::new(), stop);
        let ended = tokio::time::timeout(Duration::from_secs(60), serving).await;
        ended.expect("the server ends or is ready")
    };
    // Nothing is installed, so nothing is missing.
    ends(&installing).await.unwrap();
    approved(&f, "1.0.0").await;
    let error = ends(&installing).await.unwrap_err().to_string();
    assert!(error.contains("the next start loads them"), "{error}");

    let sources = f.sources(&[]);
    let loaded = server::load_with(&sources, &installing, built_in()).unwrap();
    let worker = Worker {
        queues: vec!["default".to_owned()],
        concurrency: None,
    };
    let stop = tokio::time::sleep(Duration::from_secs(60));
    let error = worker::serve(loaded, &worker, stop).await.unwrap_err();
    assert!(error.to_string().contains("the next start loads them"));

    // With installing off, no start would load it.
    let off = ("STUBE_WASM_MODULES__INSTALL", "false".to_owned());
    let off = find(&f.sources(&[late.clone(), off]), built_in).await;
    ends(&off.unwrap()).await.unwrap();

    // A section of the installed module is not taken for a typing mistake.
    let section = ("STUBE_MODULES__SHELF__ENABLED", "true".to_owned());
    let sources = f.sources(&[section]);
    let error = server::load_with(&sources, &installing, built_in());
    let error = error.err().unwrap().to_string();
    assert!(error.contains("an installed module"), "{error}");

    // Another mistake is not blamed on the modules.
    let mut sources = f.sources(&[]);
    sources.env.remove("STUBE_DATABASE__URL");
    let unset = find(&sources, built_in).await.unwrap();
    let error = server::load_with(&sources, &unset, built_in());
    let error = error.err().unwrap().to_string();
    assert!(error.contains("database.url"), "{error}");
    assert!(!error.contains("installed module"), "{error}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn known_section_is_accepted_and_a_typo_refused() {
    let f = started().await;
    approved(&f, "1.0.0").await;
    let off = ("STUBE_WASM_MODULES__INSTALL", "false".to_owned());
    for (section, accepted) in [
        ("STUBE_MODULES__SHELF__ENABLED", true),
        ("STUBE_MODULES__SHELV__ENABLED", false),
    ] {
        let sources = f.sources(&[off.clone(), (section, "true".to_owned())]);
        let found = find(&sources, built_in).await.unwrap();
        let loaded = server::load_with(&sources, &found, built_in());
        assert_eq!(loaded.is_ok(), accepted, "{section}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recovery_link_works_while_an_approval_waits() {
    let f = started().await;
    approved(&f, "1.0.0").await;
    let sources = f.sources(&[("STUBE_MODULES__SHELF__ENABLED", "true".to_owned())]);
    let made = Command::new(env!("CARGO_BIN_EXE_stube"))
        .args(["admin", "recovery-link", "parity"])
        .current_dir(&sources.cwd)
        .envs(&sources.env)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&made.stderr);
    assert!(made.status.success(), "{said}");
    assert!(String::from_utf8_lossy(&made.stdout).contains("/recover/"));
    f.stop().await;
}
