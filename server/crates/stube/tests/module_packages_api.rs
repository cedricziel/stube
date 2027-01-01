//! Asking for a module's version, the list and discarding, through a whole server.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/github.rs"]
mod github;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::sync::Arc;
use std::time::Duration;

use github::{COMPONENT, GitHub, manifest};
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube::module_packages::Beside;
use stube::server;
use stube_db::module_packages::{self, Checked};
use stube_sdk::Module;
use stube_sdk::db::sqlx;
use stube_sdk::mcp::ToolSpec;
use uuid::Uuid;

const PATH: &str = "/api/v1/admin/module-packages";

fn built_in() -> Vec<Box<dyn Module>> {
    vec![Box::new(stube_tables::Tables::default())]
}

/// A GitHub that keeps every version fetching.
fn silent() -> Arc<GitHub> {
    Arc::new(GitHub {
        silent: true,
        ..GitHub::default()
    })
}

/// A server whose account is an instance administrator.
async fn started(github: &Arc<GitHub>) -> Fixture {
    let outbound = Arc::clone(github);
    let beside = Beside {
        modules: Box::new(built_in),
        claimed: Vec::new(),
    };
    let f = Fixture::with_loaded(built_in(), &[], |loaded| {
        loaded
            .installing(Arc::new(beside))
            .with_module_egress(outbound)
    })
    .await;
    administers(&f).await;
    f
}

async fn administers(f: &Fixture) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin = true WHERE id = $1")
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn admin(f: &Fixture) -> String {
    f.instance_admin_token(Duration::ZERO)
}

fn ask(f: &Fixture, token: &str, repository: &str, version: &str) -> Reply {
    let body = json!({"repository": repository, "version": version});
    f.rest(token, "POST", PATH, Some(body))
}

fn asked(f: &Fixture) -> Value {
    let answer = ask(f, &admin(f), "ada/shelf", "1.0.0");
    assert_eq!(answer.status, 202, "{}", answer.text);
    answer.body
}

fn items(f: &Fixture) -> Vec<Value> {
    let answer = f.rest(&admin(f), "GET", PATH, None);
    assert_eq!(answer.status, 200, "{}", answer.text);
    answer.body["items"].as_array().unwrap().clone()
}

fn discard(f: &Fixture, id: &Value) -> Reply {
    let path = format!("{PATH}/{}", id.as_str().unwrap());
    f.rest(&admin(f), "DELETE", &path, None)
}

#[tokio::test(flavor = "multi_thread")]
async fn requested_version_is_fetched_and_shown() {
    let github = Arc::new(GitHub::default());
    github.publishes("v1.0.0", &manifest("shelf", "1.0.0"), COMPONENT);
    let f = started(&github).await;

    let answer = ask(&f, &admin(&f), "https://github.com/ada/shelf/", "1.0.0");
    assert_eq!(answer.status, 202, "{}", answer.text);
    assert_eq!(answer.body["state"], "fetching");
    assert_eq!(answer.body["repository"], "ada/shelf");

    let ready = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let item = items(&f).remove(0);
            if item["state"] != "fetching" && item["state"] != "checking" {
                return item;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(ready["state"], "ready", "{ready}");
    assert_eq!(ready["id"], answer.body["id"]);
    assert_eq!(ready["module_id"], "shelf");
    assert_eq!(ready["module_name"], "Shelf");
    assert_eq!(ready["sha256"].as_str().unwrap().len(), 64);
    let mut actions = ready["actions"].as_array().unwrap().iter();
    let add = actions
        .find(|action| action["action"] == "add_item")
        .unwrap();
    assert_eq!(add["effect"], "write");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn household_admin_cannot_manage_packages() {
    let github = silent();
    let f = started(&github).await;
    f.own_home().await;
    let id = asked(&f)["id"].clone();
    let owner = f.token("user", "core:read core:write core:admin", "/api", f.home);

    let path = format!("{PATH}/{}", id.as_str().unwrap());
    for answer in [
        f.rest(&owner, "GET", PATH, None),
        ask(&f, &owner, "ada/shelf", "1.0.0"),
        f.rest(&owner, "DELETE", &path, None),
    ] {
        assert_eq!(answer.status, 403, "{}", answer.text);
        assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    }
    assert_eq!(items(&f).len(), 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn old_sign_in_is_asked_again() {
    let f = started(&silent()).await;
    let old = f.instance_admin_token(Duration::from_mins(11));
    let answer = ask(&f, &old, "ada/shelf", "1.0.0");
    assert_eq!(answer.status, 401, "{}", answer.text);
    assert_eq!(answer.problem(), "urn:stube:problem:step-up-required");
    let list = f.rest(&old, "GET", PATH, None);
    assert_eq!(list.status, 200, "{}", list.text);
    assert_eq!(list.body["items"], json!([]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repeated_request_fetches_once() {
    let f = started(&silent()).await;
    let body = json!({"repository": "ada/shelf", "version": "1.0.0"});
    let key = Uuid::now_v7().to_string();
    let send = || f.rest_with_idempotency(&admin(&f), "POST", PATH, Some(body.clone()), &key);
    let (first, again) = (send(), send());
    assert_eq!((first.status, again.status), (202, 202), "{}", again.text);
    assert_eq!(first.body, again.body);
    assert!(again.idempotency_replayed());
    assert_eq!(items(&f).len(), 1);

    let mut tx = f.db().instance_tx().await.unwrap();
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM core.jobs WHERE kind = $1")
        .bind(stube::module_packages::FETCH_JOB)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(jobs, 1);
    drop(tx);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn range_or_other_host_is_refused() {
    let github = silent();
    let f = started(&github).await;
    for (repository, version, field) in [
        ("https://example.org/ada/shelf", "1.0.0", "/repository"),
        (
            "https://github.com.example.org/ada/shelf",
            "1.0.0",
            "/repository",
        ),
        ("http://github.com/ada/shelf", "1.0.0", "/repository"),
        ("ada", "1.0.0", "/repository"),
        ("ada/..", "1.0.0", "/repository"),
        ("ada/shelf/releases", "1.0.0", "/repository"),
        ("ada/shelf?x=1", "1.0.0", "/repository"),
        ("ada/shelf", "latest", "/version"),
        ("ada/shelf", "^1.0", "/version"),
        ("ada/shelf", "1", "/version"),
        ("ada/shelf", "v1.0.0", "/version"),
        ("ada/shelf", "1.0.0/../..", "/version"),
    ] {
        let answer = ask(&f, &admin(&f), repository, version);
        assert_eq!(
            answer.status, 400,
            "{repository} {version}: {}",
            answer.text
        );
        assert_eq!(answer.problem(), "urn:stube:problem:validation");
        assert!(answer.text.contains(field), "{}", answer.text);
    }
    assert_eq!(items(&f), [Value::Null; 0]);
    assert_eq!(github.asked(), [""; 0]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sixth_waiting_version_is_refused() {
    let f = started(&silent()).await;
    let first = asked(&f);
    for _ in 1..5 {
        asked(&f);
    }
    let sixth = || {
        let body = json!({"repository": "ada/shelf", "version": "1.0.0"});
        f.rest_with_idempotency(&admin(&f), "POST", PATH, Some(body), "sixth")
    };
    let refused = sixth();
    assert_eq!(refused.status, 409, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:conflict");
    assert_eq!(discard(&f, &first["id"]).status, 204);
    // The page repeats the refused request with its key.
    let repeated = sixth();
    assert_eq!(repeated.status, 202, "{}", repeated.text);
    assert_eq!(items(&f).len(), 5);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn waiting_version_can_be_discarded_in_any_state() {
    let github = silent();
    let f = started(&github).await;
    let db = f.db();
    // One version is fetched at a time, so this one keeps the job away from the others.
    asked(&f);
    tokio::time::timeout(Duration::from_secs(30), async {
        while github.asked().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    for state in ["fetching", "checking", "ready", "failed"] {
        let id = asked(&f)["id"].clone();
        let uuid = Uuid::parse_str(id.as_str().unwrap()).unwrap();
        if state != "fetching" {
            assert!(module_packages::checking(db, uuid).await.unwrap());
        }
        match state {
            "ready" => {
                let checked = Checked {
                    repository_id: 7,
                    module_id: "shelf",
                    module_name: "Shelf",
                    manifest: b"",
                    component: b"",
                    sha256: [0; 32],
                    actions: json!([]),
                };
                assert!(module_packages::ready(db, uuid, &checked).await.unwrap());
            }
            "failed" => assert!(module_packages::fail(db, uuid, "x", None).await.unwrap()),
            _ => {}
        }
        assert_eq!(items(&f)[0]["state"], state);
        assert_eq!(discard(&f, &id).status, 204, "{state}");
        assert_eq!(items(&f).len(), 1);
        assert_eq!(discard(&f, &id).status, 404, "{state}");
    }

    let id = asked(&f)["id"].clone();
    f.admin_sql(&[
        "UPDATE core.module_packages SET state = 'approved', repository_id = 7, \
           module_id = 'shelf', module_name = 'Shelf', manifest = '', component = '', \
           sha256 = '', actions = '[]', approved_by = requested_by, approved_at = now() \
         WHERE id = (SELECT id FROM core.module_packages ORDER BY id DESC LIMIT 1)",
    ])
    .await;
    let approved = discard(&f, &id);
    assert_eq!(approved.status, 409, "{}", approved.text);
    assert_eq!(items(&f).len(), 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn version_whose_job_ended_counts_as_failed() {
    let f = started(&silent()).await;
    asked(&f);
    f.admin_sql(&["DELETE FROM core.jobs WHERE kind = 'core.modules.fetch'"])
        .await;
    let item = items(&f).remove(0);
    assert_eq!(item["state"], "failed");
    assert_eq!(item["failure"], "check-interrupted");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn switched_off_server_takes_no_requests() {
    let f = Fixture::with_modules(built_in()).await;
    administers(&f).await;
    let answer = ask(&f, &admin(&f), "ada/shelf", "1.0.0");
    assert_eq!(answer.status, 409, "{}", answer.text);
    assert_eq!(items(&f), [Value::Null; 0]);
    let (id, shown) = ready(&f, "shelf", 1).await;
    let answer = approve(&f, &admin(&f), &id, &shown);
    assert_eq!(answer.status, 409, "{}", answer.text);
    assert_eq!(items(&f)[0]["state"], "ready");
    f.stop().await;
}

/// A version of `module` that waits for an approval, and the SHA-256 that is shown.
async fn ready(f: &Fixture, module: &str, files: u8) -> (Value, String) {
    let (id, db) = (Uuid::now_v7(), f.db());
    let mut tx = db.instance_tx().await.unwrap();
    module_packages::request(&mut tx, id, "ada/shelf", "1.0.0", Uuid::now_v7(), f.account)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(module_packages::checking(db, id).await.unwrap());
    let checked = Checked {
        repository_id: 7,
        module_id: module,
        module_name: "Shelf",
        manifest: b"",
        component: b"",
        sha256: [files; 32],
        actions: json!([]),
    };
    assert!(module_packages::ready(db, id, &checked).await.unwrap());
    (json!(id), format!("{files:02x}").repeat(32))
}

fn approval(id: &Value) -> String {
    format!("{PATH}/{}/approval", id.as_str().unwrap())
}

fn approve(f: &Fixture, token: &str, id: &Value, sha256: &str) -> Reply {
    let body = json!({"sha256": sha256});
    f.rest(token, "POST", &approval(id), Some(body))
}

fn audited(f: &Fixture) -> Vec<Value> {
    let log = f.rest(&admin(f), "GET", "/api/v1/admin/audit", None);
    assert_eq!(log.status, 200, "{}", log.text);
    let entries = log.body["items"].as_array().unwrap().clone();
    entries
        .into_iter()
        .filter(|entry| entry["action"] == "module.approved")
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn approval_of_another_digest_is_refused() {
    let f = started(&silent()).await;
    let (id, shown) = ready(&f, "shelf", 1).await;
    let refused = |id: &Value, sha256: &str, status: u16| {
        let answer = approve(&f, &admin(&f), id, sha256);
        assert_eq!(answer.status, status, "{}", answer.text);
        answer
    };
    let other = refused(&id, &"02".repeat(32), 409);
    assert_eq!(other.problem(), "urn:stube:problem:conflict");
    refused(&json!(Uuid::now_v7()), &shown, 404);
    refused(&asked(&f)["id"], &shown, 409);
    // The operator added a module with this ID after the check.
    let (taken, shown_too) = ready(&f, "tables", 3).await;
    refused(&taken, &shown_too, 409);

    f.own_home().await;
    let owner = f.token("user", "core:read core:write core:admin", "/api", f.home);
    assert_eq!(approve(&f, &owner, &id, &shown).status, 403);
    let old = f.instance_admin_token(Duration::from_mins(11));
    assert_eq!(approve(&f, &old, &id, &shown).status, 401);
    assert!(items(&f).iter().all(|item| item["state"] != "approved"));
    assert_eq!(audited(&f), [Value::Null; 0]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repeated_approval_is_recorded_once() {
    let f = started(&silent()).await;
    let (id, sha256) = ready(&f, "shelf", 1).await;
    let (body, key) = (json!({"sha256": sha256}), Uuid::now_v7().to_string());
    let send = || {
        let body = Some(body.clone());
        f.rest_with_idempotency(&admin(&f), "POST", &approval(&id), body, &key)
    };
    let (first, again) = (send(), send());
    assert_eq!((first.status, again.status), (200, 200), "{}", again.text);
    assert_eq!(first.body["state"], "approved");
    assert_eq!(first.body, again.body);
    assert!(again.idempotency_replayed());

    let log = audited(&f);
    assert_eq!(log.len(), 1, "{log:?}");
    let details = &log[0]["details"];
    assert_eq!(details["module"], "shelf");
    assert_eq!(details["repository"], "ada/shelf");
    assert_eq!(details["version"], "1.0.0");
    assert_eq!(details["sha256"], sha256);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn id_that_a_household_used_before_is_said_until_the_first_approval() {
    let f = started(&silent()).await;
    let used_before = || {
        let items = items(&f);
        let named = |item: &Value| (item["module_id"].clone(), item["used_before"].clone());
        items.iter().map(named).collect::<Vec<_>>()
    };
    let (shelf, attic) = (json!("shelf"), json!("attic"));
    ready(&f, "attic", 2).await;
    let (id, sha256) = ready(&f, "shelf", 1).await;
    assert_eq!(
        used_before(),
        [(shelf.clone(), json!(false)), (attic.clone(), json!(false))]
    );
    // A module from the folder was off in one household.
    f.admin_sql(&[
        "INSERT INTO core.household_modules (household_id, module_id, enabled) \
                   SELECT id, 'shelf', false FROM core.households LIMIT 1",
    ])
    .await;
    assert_eq!(
        used_before(),
        [(shelf.clone(), json!(true)), (attic.clone(), json!(false))]
    );
    assert_eq!(approve(&f, &admin(&f), &id, &sha256).status, 200);
    ready(&f, "shelf", 3).await;
    assert_eq!(
        used_before(),
        [
            (shelf.clone(), json!(false)),
            (shelf, json!(false)),
            (attic, json!(false))
        ]
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn version_approved_last_is_named_also_after_it_was_stopped() {
    let f = started(&silent()).await;
    let last = || {
        let named = |item: &Value| item["last_approved"] == true;
        let found: Vec<_> = items(&f).into_iter().filter(named).collect();
        found
            .iter()
            .map(|item| item["id"].clone())
            .collect::<Vec<_>>()
    };
    let (first, files) = ready(&f, "shelf", 1).await;
    let (second, other_files) = ready(&f, "shelf", 2).await;
    let (attic, attic_files) = ready(&f, "attic", 3).await;
    assert_eq!(last(), [""; 0]);
    assert_eq!(approve(&f, &admin(&f), &attic, &attic_files).status, 200);
    for (id, sha256) in [(&first, &files), (&second, &other_files), (&first, &files)] {
        assert_eq!(approve(&f, &admin(&f), id, sha256).status, 200);
        assert_eq!(last(), [attic.clone(), id.clone()]);
    }
    let stopped = f.rest(&admin(&f), "DELETE", &approval(&first), None);
    assert_eq!(stopped.status, 204, "{}", stopped.text);
    assert_eq!(last(), [attic, first]);
    f.stop().await;
}

#[test]
fn no_tool_manages_packages() {
    let contributions = server::contributions_for(built_in()).unwrap();
    let tools = contributions.get::<ToolSpec>();
    let named: Vec<_> = tools
        .map(|(_, tool)| format!("{} {:?}", tool.action, tool.rest_counterpart))
        .filter(|tool| tool.contains("package") || tool.contains("/admin/"))
        .collect();
    assert_eq!(named, [""; 0]);
}
