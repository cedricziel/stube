//! Private trial copies are visible through both Files surfaces, only to the importer.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "failed fixture setup fails the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "private_import/sync_pairings.rs"]
mod sync_pairings;
#[path = "private_import/trash.rs"]
mod trash;

use parity::Fixture;
use serde_json::{Value, json};
use std::sync::Arc;
use stube_authz::engine::Engine;
use stube_db::ModuleTxSource;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{CORE_ID, Jti, Principal, PrincipalKind};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write files:read files:write";

async fn setup() -> (Arc<Fixture>, String, String, String) {
    let f = Fixture::with_modules_and_env(
        vec![Box::new(stube_files::Files::default())],
        &[("STUBE_MODULES__FILES__ENABLED", "true")],
    )
    .await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let spaces = f.rest(&user, "GET", "/api/files/v1/spaces", None);
    let root = spaces.body["items"][0]["root"].as_str().unwrap().to_owned();
    (Arc::new(f), user, agent, root)
}

#[tokio::test(flavor = "multi_thread")]
async fn private_create_rest_mcp_replay() {
    let (f, user, agent, root) = setup().await;
    let folder = json!({"parent":root,"name":"Holiday","private_home_only":true});
    let create = || {
        f.rest_with_idempotency(
            &user,
            "POST",
            "/api/files/v1/folders",
            Some(folder.clone()),
            "first",
        )
    };
    let first = create();
    assert_eq!(first.status, 201, "{}", first.text);
    assert_eq!(create().body, first.body);
    let parent = &first.body["id"];
    for (tool, args) in [
        (
            "files_create_folder",
            json!({"parent":parent,"name":"Empty","private_home_only":true,"idempotency_key":"second"}),
        ),
        (
            "files_write",
            json!({"parent":parent,"name":"One.txt","content":"first","private_home_only":true,"idempotency_key":"third"}),
        ),
    ] {
        let item = f.mcp_call(&agent, tool, &args);
        assert!(item.structured()["id"].is_string(), "{}", item.text);
        assert_eq!(
            f.mcp_call(&agent, tool, &args).structured(),
            item.structured()
        );
    }
    private_copy_listing_matches_rest_and_mcp(&f, &user, &agent, parent).await;
    Arc::into_inner(f).unwrap().stop().await;
}

async fn private_copy_listing_matches_rest_and_mcp(
    f: &Fixture,
    user: &str,
    agent: &str,
    parent: &Value,
) {
    let id = parent.as_str().unwrap().rsplit(':').next().unwrap();
    let path = format!("/api/files/v1/folders/{id}/children");
    let rest = f.rest(user, "GET", &path, None);
    let list = |token| f.mcp_call(token, "files_list", &json!({"folder":parent}));
    let items = &rest.body["items"];
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert_eq!(items[1]["size"], 5);
    assert_eq!(items[1]["blake3"].as_str().unwrap().len(), 64);
    assert_eq!(list(agent).structured()["items"], *items);
    let other = f.new_member().await;
    f.approve_account(other).await;
    let outsider = f.token_for(other, "user", SCOPES, "/api");
    let uninvited = f.token_for(other, "agent", SCOPES, "/mcp");
    assert_eq!(f.rest(&outsider, "GET", &path, None).status, 404);
    assert_eq!(list(&uninvited).tool_problem()["status"], 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn group_membership_race_blocks_private_create_rest_and_mcp() {
    let (f, user, agent, root) = setup().await;
    let folder = json!({"parent":root,"name":"Earlier","private_home_only":true});
    let file = json!({"parent":root,"name":"Earlier.txt","content":"before","private_home_only":true,"idempotency_key":"earlier-file"});
    let retry_folder = || {
        f.rest_with_idempotency(
            &user,
            "POST",
            "/api/files/v1/folders",
            Some(folder.clone()),
            "earlier-folder",
        )
    };
    let retry_file = || f.mcp_call(&agent, "files_write", &file);
    assert_eq!(retry_folder().status, 201);
    assert!(retry_file().structured()["id"].is_string());
    let reader = f.new_member().await;
    let source = ModuleTxSource::core(f.db().clone());
    let scope = TxScope::for_job(f.home, "trial.test");
    let core = stube_authz::builtins::builtins();
    let files = stube_files::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|d| (CORE_ID, d))
            .chain(files.iter().map(|d| ("files", d))),
    )
    .unwrap();
    let engine = Engine::new(Arc::new(schema));
    let owner = Principal::mint(
        PrincipalKind::User,
        Jti::new("test"),
        stube_sdk::principal::Scopes::from_iter(["files:write"]),
    )
    .with_household_id(f.home)
    .with_account_id(f.account);
    let group = Uuid::now_v7();
    let mut tx = source.begin(&scope).await.unwrap();
    let root_id = Uuid::parse_str(root.rsplit(':').next().unwrap()).unwrap();
    engine
        .write(
            &mut tx,
            &owner,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/folder", root_id),
                "viewer",
                SubjectRef::new("core/group", group).with_relation("member"),
            ))],
            &[],
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = source.begin(&scope).await.unwrap();
    engine
        .write(
            &mut tx,
            &owner,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("core/group", group),
                "member",
                SubjectRef::new("core/account", reader.uuid()),
            ))],
            &[],
        )
        .await
        .unwrap();
    let rest = {
        let f = f.clone();
        let root = root.clone();
        let user = user.clone();
        tokio::task::spawn_blocking(move || {
            f.rest(
                &user,
                "POST",
                "/api/files/v1/folders",
                Some(json!({"parent":root,"name":"Folder","private_home_only":true})),
            )
        })
    };
    let mcp = {
        let agent = agent.clone();
        let f = f.clone();
        tokio::task::spawn_blocking(move || {
            f.mcp_call(&agent,"files_write",&json!({"parent":root,"name":"One.txt","content":"private","private_home_only":true}))
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    assert!(!rest.is_finished() && !mcp.is_finished());
    tx.commit().await.unwrap();
    assert_eq!(rest.await.unwrap().status, 403);
    assert_eq!(mcp.await.unwrap().tool_problem()["status"], 403);
    let list = f.rest(
        &user,
        "GET",
        &format!("/api/files/v1/folders/{root_id}/children"),
        None,
    );
    assert_eq!(list.body["items"].as_array().unwrap().len(), 2);
    assert_eq!(retry_folder().status, 403, "private_retry_after_share");
    assert_eq!(retry_file().tool_problem()["status"], 403);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recover_budget_across_files_surfaces() {
    let (f, user, agent, root) = setup().await;
    let made = f.mcp_call(
        &agent,
        "files_write",
        &json!({
            "parent":root,"name":"Budget.txt","content":"budget","private_home_only":true,
            "idempotency_key":"create-budget"
        }),
    );
    let global = made.structured()["id"].as_str().unwrap();
    let id = global.rsplit(':').next().unwrap();
    let path = format!("/api/files/v1/files/{id}");
    let upload = f.rest_with_headers(
        &user,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", "1".to_owned()),
            ("Content-Type", "text/plain".to_owned()),
        ],
        Some("B"),
    );
    assert_eq!(upload.status, 201, "{}", upload.text);
    let save = f.rest(
        &user,
        "PUT",
        &format!("{path}/content"),
        Some(json!({"blob":upload.body["blake3"]})),
    );
    assert_eq!(save.status, 200, "{}", save.text);
    let list = |token| f.mcp_call(token, "files_versions", &json!({"id":global}));
    let history = f.rest(&user, "GET", &format!("{path}/versions"), None);
    assert_eq!(history.status, 200, "{}", history.text);
    assert_eq!(list(&agent).structured(), &history.body);
    let args = json!({"id":global, "version":history.body["previous"]["version"],
        "if_match":history.body["content_etag"],"idempotency_key":"restore-budget"});
    let restore = |token| f.mcp_call(token, "files_restore_version", &args);
    let other = f.new_member().await;
    f.approve_account(other).await;
    let outsider = f.token_for(other, "agent", SCOPES, "/mcp");
    assert_eq!(list(&outsider).tool_problem()["status"], 404);
    assert_eq!(restore(&outsider).tool_problem()["status"], 404);
    let first = restore(&agent);
    assert_eq!(
        first.structured()["previous"]["version"],
        2,
        "{}",
        first.text
    );
    assert_eq!(restore(&agent).structured(), first.structured());
    let content = || f.rest(&user, "GET", &format!("{path}/content"), None).text;
    assert_eq!(content(), "budget");
    let undo = f.rest_with_headers(
        &user,
        "POST",
        &format!("{path}/versions/2/restore"),
        &[(
            "If-Match",
            first.structured()["content_etag"]
                .as_str()
                .unwrap()
                .to_owned(),
        )],
        None,
    );
    assert_eq!(undo.status, 200, "{}", undo.text);
    assert_eq!(content(), "B");
    let trashed = f.rest(&user, "DELETE", &format!("/api/files/v1/nodes/{id}"), None);
    assert_eq!(trashed.status, 204, "{}", trashed.text);
    assert_eq!(restore(&agent).tool_problem()["status"], 404);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires uv and the Python trial dependencies"]
async fn resume_against_running_files() {
    let (f, user, agent, root) = setup().await;
    let status = std::process::Command::new("uv")
        .current_dir(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../tools/nextcloud"
        ))
        .args([
            "run",
            "--with",
            "blake3==1.0.12",
            "--with",
            "defusedxml==0.7.1",
            "python",
            "rehearse.py",
        ])
        .env("TRIAL_ADDR", &f.addr)
        .env("TRIAL_TOKEN", user)
        .status()
        .unwrap();
    assert!(status.success());
    let home = f.mcp_call(&agent, "files_list", &json!({"folder":root}));
    let items = home.structured()["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let list = f.mcp_call(&agent, "files_list", &json!({"folder":items[0]["id"]}));
    let entries = list.structured()["items"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["name"], "Empty");
    assert_eq!(entries[1]["name"], "One");
    assert_eq!(entries[2]["name"], "Two");
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_report_parity() {
    let (f, user, agent, root) = setup().await;
    let created = f.rest_with_idempotency(
        &user,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent":root,"name":"Travel"})),
        "create-travel",
    );
    assert_eq!(created.status, 201, "{}", created.text);
    let root = created.body["id"].as_str().unwrap();
    let id = root.rsplit(':').next().unwrap();
    let path = format!("/api/files/v1/folders/{id}/sync-report");
    let read = |token: &str| f.rest(token, "GET", &path, None);
    let inspect = |token: &str| f.mcp_call(token, "files_sync_report", &json!({"id":root}));
    let report = |token: &str, state: &str, key: &str| {
        f.rest_with_idempotency(token, "POST", &path, Some(json!({"state":state})), key)
    };
    assert_eq!(read(&user).status, 200);
    assert_eq!(
        read(&user).body,
        json!({"state":"unknown","received_at":null,"stale":true})
    );
    assert_eq!(inspect(&agent).structured(), &read(&user).body);
    let first = report(&user, "checked", "first");
    assert_eq!(first.status, 204, "{}", first.text);
    let next = report(&user, "conflict", "second");
    assert_eq!(next.status, 204, "{}", next.text);
    assert_eq!(report(&user, "checked", "first").status, 204);
    assert_eq!(report(&user, "/home/secret", "bad").status, 400);
    assert_eq!(read(&user).headers["cache-control"], "no-store");
    let fresh = read(&user).body;
    assert_eq!(fresh["state"], "conflict");
    assert_eq!(fresh["stale"], false);
    assert!(fresh["received_at"].is_string());
    assert_eq!(inspect(&agent).structured(), &fresh);
    let other = f.new_member().await;
    f.approve_account(other).await;
    let outsider = f.token_for(other, "user", SCOPES, "/api");
    assert_eq!(read(&outsider).status, 404);
    assert_eq!(report(&outsider, "checked", "other").status, 404);
    assert_eq!(
        inspect(&f.token_for(other, "agent", SCOPES, "/mcp")).tool_problem()["status"],
        404
    );
    assert_eq!(
        report(&f.token("agent", SCOPES, "/api", f.home), "checked", "fake").status,
        404
    );
    let source = ModuleTxSource::core(f.db().clone());
    let mut tx = source
        .begin(&TxScope::for_job(f.home, "report.test"))
        .await
        .unwrap();
    stube_sdk::db::sqlx::query(
        "UPDATE m_files.sync_reports SET received_at=now()-interval '3 minutes'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(read(&user).body["stale"], true);
    assert_eq!(inspect(&agent).structured(), &read(&user).body);
    let trashed = f.rest(&user, "DELETE", &format!("/api/files/v1/nodes/{id}"), None);
    assert_eq!(trashed.status, 204, "{}", trashed.text);
    assert_eq!(report(&user, "checked", "first").status, 404);
    assert_eq!(read(&user).status, 404);
    assert_eq!(inspect(&agent).tool_problem()["status"], 404);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_report_rejects_former_member() {
    let (f, _, _, _) = setup().await;
    let member = f.new_member().await;
    f.approve_account(member).await;
    let user = f.token_for(member, "user", SCOPES, "/api");
    let agent = f.token_for(member, "agent", SCOPES, "/mcp");
    let spaces = f.rest(&user, "GET", "/api/files/v1/spaces", None);
    let home = spaces.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|space| space["kind"] == "home")
        .unwrap();
    let root = home["root"].as_str().unwrap();
    let id = root.rsplit(':').next().unwrap();
    let path = format!("/api/files/v1/folders/{id}/sync-report");
    let post =
        |key| f.rest_with_idempotency(&user, "POST", &path, Some(json!({"state":"pending"})), key);
    assert_eq!(post("before").status, 204);
    let mut tx = f.db().instance_tx().await.unwrap();
    stube_sdk::db::sqlx::query(
        "DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2",
    )
    .bind(f.home)
    .bind(member)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for reply in [
        f.rest(&user, "GET", &path, None),
        post("before"),
        post("after"),
    ] {
        assert_eq!(reply.status, 401, "{}", reply.text);
        assert_eq!(reply.body["type"], "urn:stube:problem:unauthenticated");
    }
    assert_eq!(
        f.mcp_call(&agent, "files_sync_report", &json!({"id":root}))
            .status,
        401
    );
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn write_renames_on_request() {
    let (f, user, agent, root) = setup().await;
    let original = json!({"parent":root,"name":"Route.md","content":"online"});
    let write = |token: &str, args: &Value| f.mcp_call(token, "files_write", args);
    let first = write(&agent, &original);
    assert_eq!(first.structured()["name"], "Route.md", "{}", first.text);
    let problem = |value: &Value, status: u16, kind: &str| {
        assert_eq!(value["status"], status);
        assert_eq!(value["type"], format!("urn:stube:problem:{kind}"));
    };
    let mut fail = original.clone();
    fail["on_conflict"] = json!("fail");
    for input in [&original, &fail] {
        problem(
            write(&agent, input).tool_problem(),
            409,
            "files:name-conflict",
        );
    }

    let mut overwrite = original.clone();
    overwrite["on_conflict"] = json!("replace");
    overwrite["content"] = json!("must not overwrite");
    problem(write(&agent, &overwrite).tool_problem(), 400, "validation");

    let mut args = json!({"parent":root,"name":"Route.md","content":"offline","on_conflict":"rename","idempotency_key":"copy-mcp"});
    let sibling = write(&agent, &args);
    assert_eq!(
        sibling.structured()["name"],
        "Route (1).md",
        "{}",
        sibling.text
    );
    assert_eq!(write(&agent, &args).structured(), sibling.structured());

    let upload = f.rest_with_headers(
        &user,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", "4".to_owned()),
            ("Content-Type", "text/plain".to_owned()),
        ],
        Some("rest"),
    );
    assert_eq!(upload.status, 201, "{}", upload.text);
    let request = json!({"parent":root,"name":"Route.md","blob":upload.body["blake3"],"on_conflict":"rename"});
    let create = |token: &str, key: &str| {
        f.rest_with_idempotency(
            token,
            "POST",
            "/api/files/v1/files",
            Some(request.clone()),
            key,
        )
    };
    let third = create(&user, "copy-rest");
    assert_eq!(third.status, 201, "{}", third.text);
    assert_eq!(third.body["name"], "Route (2).md");
    assert_eq!(create(&user, "copy-rest").body, third.body);

    let other = f.new_member().await;
    f.approve_account(other).await;
    let outsider = f.token_for(other, "agent", SCOPES, "/mcp");
    args["idempotency_key"] = json!("denied");
    problem(write(&outsider, &args).tool_problem(), 404, "not-found");
    let denied = create(&f.token_for(other, "user", SCOPES, "/api"), "denied-rest");
    assert_eq!(denied.status, 404);
    problem(&denied.body, 404, "not-found");
    args["private_home_only"] = json!(true);
    args["idempotency_key"] = json!("private");
    problem(write(&agent, &args).tool_problem(), 403, "forbidden");

    for (item, expected) in [
        (first.structured(), "online"),
        (sibling.structured(), "offline"),
        (&third.body, "rest"),
    ] {
        let uuid = item["id"].as_str().unwrap().rsplit(':').next().unwrap();
        let reply = f.rest(
            &user,
            "GET",
            &format!("/api/files/v1/files/{uuid}/content"),
            None,
        );
        assert_eq!(reply.text, expected);
    }
    let listing = f.mcp_call(&agent, "files_list", &json!({"folder":root}));
    assert_eq!(listing.structured()["items"].as_array().unwrap().len(), 3);
    Arc::into_inner(f).unwrap().stop().await;
}

/// Uploads `bytes` as `token` and answers the blob's hash.
fn uploaded(f: &Fixture, token: &str, bytes: &str) -> Value {
    let headers = [
        ("Upload-Complete", "?1".to_owned()),
        ("Upload-Length", bytes.len().to_string()),
        ("Content-Type", "text/markdown".to_owned()),
    ];
    let reply = f.rest_with_headers(token, "POST", "/api/v1/uploads", &headers, Some(bytes));
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body["blake3"].clone()
}

/// Makes a new member who may view `file` and nothing else.
async fn viewer_of(f: &Fixture, file: &str) -> stube_sdk::AccountId {
    let reader = f.new_member().await;
    f.approve_account(reader).await;
    let core = stube_authz::builtins::builtins();
    let files = stube_files::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|d| (CORE_ID, d))
            .chain(files.iter().map(|d| ("files", d))),
    )
    .unwrap();
    let owner = Principal::mint(
        PrincipalKind::User,
        Jti::new("test"),
        stube_sdk::principal::Scopes::from_iter(["files:write"]),
    )
    .with_household_id(f.home)
    .with_account_id(f.account);
    let source = ModuleTxSource::core(f.db().clone());
    let mut tx = source
        .begin(&TxScope::for_job(f.home, "trial.test"))
        .await
        .unwrap();
    let id = Uuid::parse_str(file.rsplit(':').next().unwrap()).unwrap();
    Engine::new(Arc::new(schema))
        .write(
            &mut tx,
            &owner,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", id),
                "viewer",
                SubjectRef::new("core/account", reader.uuid()),
            ))],
            &[],
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    reader
}

#[tokio::test(flavor = "multi_thread")]
async fn replace_reports_its_version() {
    let (f, user, agent, root) = setup().await;
    let file = stored_file(&f, &agent, &root, "Trip.md", b"one");
    let path = download_path(&file["id"]);
    let get = || f.rest(&user, "GET", &path, None);
    let tag = |reply: &parity::Reply| reply.headers["etag"].clone();
    let first = tag(&get());
    let put = |token: &str, blob: &Value, if_match: &str, key: &str| {
        let body = json!({"blob":blob}).to_string();
        let headers = [
            ("Content-Type", "application/json".to_owned()),
            ("If-Match", if_match.to_owned()),
            ("Idempotency-Key", format!("\"{key}\"")),
        ];
        f.rest_with_headers(token, "PUT", &path, &headers, Some(&body))
    };
    let two = uploaded(&f, &user, "two");
    let saved = put(&user, &two, &first, "save");
    assert_eq!(saved.status, 200, "{}", saved.text);
    let second = tag(&saved);
    assert_ne!(second, first);
    assert_eq!(tag(&get()), second);
    let replayed = put(&user, &two, &first, "save");
    assert_eq!((replayed.status, tag(&replayed)), (200, second.clone()));

    let same = put(&user, &uploaded(&f, &user, "two"), &second, "same");
    assert_eq!(same.status, 200, "{}", same.text);
    assert_eq!(tag(&same), second);
    assert_eq!(same.body["content_version"], saved.body["content_version"]);

    let stale = put(&user, &uploaded(&f, &user, "three"), &first, "stale");
    assert_eq!(stale.status, 412, "{}", stale.text);

    let reader = viewer_of(&f, file["id"].as_str().unwrap()).await;
    let reader = f.token_for(reader, "user", SCOPES, "/api");
    let refused = put(&reader, &uploaded(&f, &reader, "mine"), &second, "view");
    assert_eq!(refused.status, 403, "{}", refused.text);
    let other = f.new_member().await;
    f.approve_account(other).await;
    let outsider = f.token_for(other, "user", SCOPES, "/api");
    let hidden = put(&outsider, &uploaded(&f, &outsider, "mine"), &second, "out");
    assert_eq!(hidden.status, 404, "{}", hidden.text);
    assert_eq!((get().text, tag(&get())), ("two".to_owned(), second));
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn replace_rest_mcp_parity() {
    let (f, user, agent, root) = setup().await;
    let file = stored_file(&f, &agent, &root, "Trip.md", b"one");
    let id = &file["id"];
    let path = download_path(id);
    let get = || f.rest(&user, "GET", &path, None);
    let tag = || {
        f.mcp_call(&agent, "files_read", &json!({"id":id}))
            .structured()["content_etag"]
            .clone()
    };
    let first = tag();
    assert_eq!(first, get().headers["etag"].as_str());
    let replace = |token: &str, args: &Value| f.mcp_call(token, "files_replace", args);
    let args = json!({"id":id,"content":"two","if_match":first,"idempotency_key":"replace"});
    let done = replace(&agent, &args);
    assert_eq!(done.structured()["content_etag"], tag(), "{}", done.text);
    assert_eq!(done.structured()["media_type"], "text/markdown");
    assert_eq!(replace(&agent, &args).structured(), done.structured());
    assert_eq!(get().text, "two");
    let second = tag();
    assert_ne!(second, first);

    let call = |content: &str, if_match: &Value, key: &str| json!({"id":id,"content":content,"if_match":if_match,"idempotency_key":key});
    let same = replace(&agent, &call("two", &second, "same"));
    assert_eq!(same.structured()["content_etag"], second, "{}", same.text);
    for (key, stale) in [("stale", &first), ("any", &json!("*"))] {
        let refused = replace(&agent, &call("lost", stale, key));
        assert_eq!(refused.tool_problem()["status"], 412, "{}", refused.text);
    }
    let unversioned = json!({"id":id,"content":"lost","idempotency_key":"unversioned"});
    let refused = replace(&agent, &unversioned);
    assert!(refused.structured().is_null(), "{}", refused.text);
    assert_eq!(get().text, "two");

    let reader = viewer_of(&f, id.as_str().unwrap()).await;
    let other = f.new_member().await;
    f.approve_account(other).await;
    for (account, status) in [(reader, 403), (other, 404)] {
        let agent = f.token_for(account, "agent", SCOPES, "/mcp");
        let mcp = replace(&agent, &call("mine", &second, "denied"));
        assert_eq!(mcp.tool_problem()["status"], status, "{}", mcp.text);
        let user = f.token_for(account, "user", SCOPES, "/api");
        let body = json!({"blob":uploaded(&f, &user, "mine")}).to_string();
        let headers = [
            ("Content-Type", "application/json".to_owned()),
            ("If-Match", second.as_str().unwrap().to_owned()),
        ];
        let rest = f.rest_with_headers(&user, "PUT", &path, &headers, Some(&body));
        assert_eq!(rest.status, status, "{}", rest.text);
    }
    assert_eq!(get().text, "two");
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn note_versions_rest_mcp_parity() {
    let (f, user, agent, root) = setup().await;
    let file = stored_file(&f, &agent, &root, "Trip.md", b"one");
    let id = &file["id"];
    let content = download_path(id);
    let path = content.replace("/content", "/versions");
    let tag = || f.rest(&user, "GET", &content, None).headers["etag"].clone();
    for text in ["two", "three"] {
        let args = json!({"id":id,"content":text,"if_match":tag(),"idempotency_key":text});
        let done = f.mcp_call(&agent, "files_replace", &args);
        assert!(done.structured()["id"].is_string(), "{}", done.text);
    }
    let both = |query: &str, args: Value| {
        let rest = f.rest(&user, "GET", &format!("{path}{query}"), None);
        assert_eq!(rest.status, 200, "{}", rest.text);
        let mcp = f.mcp_call(&agent, "files_versions", &args);
        // A cursor is sealed anew on every read.
        let without_cursor = |mut page: Value| {
            let more = page["next_cursor"].take().is_string();
            (page, more)
        };
        assert_eq!(
            without_cursor(mcp.structured().clone()),
            without_cursor(rest.body.clone()),
            "{}",
            mcp.text
        );
        rest.body
    };
    let first = both("?limit=1", json!({"id":id,"limit":1}));
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    let cursor = first["next_cursor"].as_str().unwrap();
    let second = both(
        &format!("?limit=1&cursor={cursor}"),
        json!({"id":id,"limit":1,"cursor":cursor}),
    );
    assert_eq!(second["next_cursor"], Value::Null);

    let oldest = &second["items"][0]["version"];
    let restore = json!({"id":id,"version":oldest,"if_match":tag(),"idempotency_key":"back"});
    let done = f.mcp_call(&agent, "files_restore_version", &restore);
    assert_eq!(
        done.structured()["items"].as_array().unwrap().len(),
        3,
        "{}",
        done.text
    );
    assert_eq!(f.rest(&user, "GET", &content, None).text, "one");

    let reader = viewer_of(&f, id.as_str().unwrap()).await;
    let other = f.new_member().await;
    f.approve_account(other).await;
    for account in [reader, other] {
        let agent = f.token_for(account, "agent", SCOPES, "/mcp");
        let listed = f.mcp_call(&agent, "files_versions", &json!({"id":id}));
        assert_eq!(listed.tool_problem()["status"], 404, "{}", listed.text);
        let args = json!({"id":id,"version":oldest,"if_match":tag(),"idempotency_key":"denied"});
        let restored = f.mcp_call(&agent, "files_restore_version", &args);
        assert_eq!(restored.tool_problem()["status"], 404, "{}", restored.text);
        let user = f.token_for(account, "user", SCOPES, "/api");
        assert_eq!(f.rest(&user, "GET", &path, None).status, 404);
    }
    assert_eq!(f.rest(&user, "GET", &content, None).text, "one");
    Arc::into_inner(f).unwrap().stop().await;
}

fn stored_file(f: &Fixture, agent: &str, parent: &str, name: &str, bytes: &[u8]) -> Value {
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    let made = f.mcp_call(
        agent,
        "files_write",
        &json!({
            "parent":parent,"name":name,"content_base64":encoded,"idempotency_key":name
        }),
    );
    assert!(made.structured()["id"].is_string(), "{}", made.text);
    made.structured().clone()
}

fn download_path(id: &Value) -> String {
    let file: stube_sdk::GlobalId = id.as_str().unwrap().parse().unwrap();
    format!("/api/files/v1/files/{}/content", file.uuid())
}

#[tokio::test(flavor = "multi_thread")]
async fn files_read_text_matches_rest_download() {
    use base64::Engine as _;
    let (f, owner, agent, root) = setup().await;
    let text = stored_file(&f, &agent, &root, "note.txt", "Résumé\n".as_bytes());
    let read = |token: &str, id: &Value| f.mcp_call(token, "files_read", &json!({"id":id}));
    let reply = read(&agent, &text["id"]);
    let rest = f.rest(&owner, "GET", &download_path(&text["id"]), None);
    assert_eq!(rest.status, 200);
    assert_eq!(reply.structured()["content"], rest.text, "{}", reply.text);
    assert_eq!(
        reply.body["result"]["_meta"]["dev.stube/provenance"],
        json!({"trust":"untrusted","sources":[text["id"]]})
    );
    let limited = f.token("agent", "core:read", "/mcp", f.home);
    assert_eq!(read(&limited, &text["id"]).status, 403);

    let opaque = vec![0xfe; 1024 * 1024];
    let file = stored_file(&f, &agent, &root, "scan.enc", &opaque);
    let id = &file["id"];
    let path = download_path(id);
    let member = f.new_member().await;
    f.approve_account(member).await;
    let user = f.token_for(member, "user", "files:read", "/api");
    let reader = f.token_for(member, "agent", "files:read", "/mcp");
    let share = f.rest_with_idempotency(
        &owner,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object":id,"subject":format!("stube:core:account:{}",member.uuid()),"role":"viewer"
        })),
        "invite",
    );
    assert_eq!(share.status, 201, "{}", share.text);
    let rest = f.rest(&user, "GET", &path, None);
    assert_eq!(rest.status, 200);
    let result = read(&reader, id);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(result.structured()["content_base64"].as_str().unwrap())
        .unwrap();
    assert!(bytes == rest.bytes && bytes == opaque);
    let response = resource(&f, &reader, id);
    let blob = &response.body["result"]["contents"][0]["blob"];
    assert_eq!(blob, &result.structured()["content_base64"]);
    assert_eq!(
        blake3::hash(&bytes).to_hex().as_str(),
        file["blake3"].as_str().unwrap()
    );
    let revoke = format!("/api/v1/shares/{}", share.body["id"].as_str().unwrap());
    assert_eq!(
        f.rest_with_idempotency(&owner, "DELETE", &revoke, None, "remove")
            .status,
        204
    );
    assert_eq!(f.rest(&user, "GET", &path, None).status, 404);
    assert_eq!(
        resource(&f, &reader, id).body["error"]["data"]["type"],
        "urn:stube:problem:not-found"
    );
    assert_eq!(
        read(&reader, id).tool_problem()["type"],
        "urn:stube:problem:not-found"
    );
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_read_over_limit_is_payload_too_large() {
    let (f, _, agent, root) = setup().await;
    let file = stored_file(&f, &agent, &root, "large", &vec![0; 1024 * 1024 + 1]);
    let read = f.mcp_call(&agent, "files_read", &json!({"id":file["id"]}));
    assert_eq!(read.tool_problem()["status"], 413, "{}", read.text);
    assert_eq!(
        read.tool_problem()["type"],
        "urn:stube:problem:payload-too-large"
    );
    assert!(
        read.tool_problem()["detail"]
            .as_str()
            .unwrap()
            .contains(&download_path(&file["id"]))
    );
    Arc::into_inner(f).unwrap().stop().await;
}

fn resource(f: &Fixture, token: &str, id: &Value) -> parity::Reply {
    let uri = id.as_str().unwrap();
    let body = json!({"jsonrpc":"2.0","id":1,"method":"resources/read",
      "params":{"uri":uri,"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28",
      "io.modelcontextprotocol/clientCapabilities":{}}}})
    .to_string();
    parity::request(
        &f.addr,
        "POST",
        "/mcp",
        &[
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Content-Type".to_owned(), "application/json".to_owned()),
            (
                "Accept".to_owned(),
                "application/json, text/event-stream".to_owned(),
            ),
            ("MCP-Protocol-Version".to_owned(), "2026-07-28".to_owned()),
            ("Mcp-Method".to_owned(), "resources/read".to_owned()),
            ("Mcp-Name".to_owned(), uri.to_owned()),
            ("Content-Length".to_owned(), body.len().to_string()),
        ],
        Some(&body),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn resource_read_matches_rest_download() {
    let (f, owner, agent, root) = setup().await;
    let file = stored_file(&f, &agent, &root, "note", b"start");
    let id = &file["id"];
    let path = download_path(id);
    for size in [4 * 1024 * 1024, 4 * 1024 * 1024 + 1] {
        let text = "x".repeat(size);
        let upload = f.rest_with_headers(
            &owner,
            "POST",
            "/api/v1/uploads",
            &[
                ("Upload-Complete", "?1".to_owned()),
                ("Upload-Length", size.to_string()),
                ("Content-Type", "text/plain".to_owned()),
            ],
            Some(&text),
        );
        assert_eq!(upload.status, 201, "{}", upload.text);
        let save = f.rest(
            &owner,
            "PUT",
            &path,
            Some(json!({"blob":upload.body["blake3"]})),
        );
        assert_eq!(save.status, 200, "{}", save.text);
        let reply = resource(&f, &agent, id);
        if size == 4 * 1024 * 1024 {
            let rest = f.rest(&owner, "GET", &path, None);
            assert_eq!(rest.status, 200);
            let block = &reply.body["result"]["contents"][0];
            assert_eq!(block["uri"], *id);
            assert!(block["text"] == rest.text && rest.text == text);
        } else {
            assert_eq!(reply.body["error"]["code"], -32602);
            assert_eq!(
                reply.body["error"]["data"]["type"],
                "urn:stube:problem:payload-too-large"
            );
            assert!(
                reply.body["error"]["data"]["detail"]
                    .as_str()
                    .unwrap()
                    .contains(&path)
            );
        }
    }
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn resource_read_without_view_is_invalid_params_not_found() {
    let (f, _, agent, root) = setup().await;
    let file = stored_file(&f, &agent, &root, "hidden", b"private");
    let id = &file["id"];
    let other = f.new_member().await;
    f.approve_account(other).await;
    f.join_other().await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    for (user, reader) in [
        (
            f.token_for(other, "user", SCOPES, "/api"),
            f.token_for(other, "agent", SCOPES, "/mcp"),
        ),
        (
            f.token("user", SCOPES, "/api", f.other),
            f.token("agent", SCOPES, "/mcp", f.other),
        ),
    ] {
        assert_eq!(f.rest(&user, "GET", &download_path(id), None).status, 404);
        let reply = resource(&f, &reader, id);
        assert_eq!(reply.body["error"]["code"], -32602, "{}", reply.text);
        assert_eq!(
            reply.body["error"]["data"]["type"],
            "urn:stube:problem:not-found"
        );
        assert_eq!(
            f.mcp_call(&reader, "files_read", &json!({"id":id}))
                .tool_problem()["status"],
            404
        );
    }
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mac_conflict_visible_to_owner_only() {
    let (f, owner, agent, root) = setup().await;
    let folder = f.rest_with_idempotency(
        &owner,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent":root,"name":"Trip"})),
        "trip",
    );
    assert_eq!(folder.status, 201);
    let gid = folder.body["id"].as_str().unwrap();
    let id = gid.rsplit(':').next().unwrap();
    let report = format!("/api/files/v1/folders/{id}/sync-report");
    let list = format!("/api/files/v1/folders/{id}/children");
    let item = stored_file(&f, &agent, gid, "notes.txt", b"Train");
    let file = &item["id"];
    let download = download_path(file);
    let other = f.new_member().await;
    f.approve_account(other).await;
    let viewer = f.token_for(other, "user", SCOPES, "/api");
    let reader = f.token_for(other, "agent", SCOPES, "/mcp");
    let share = f.rest_with_idempotency(
        &owner, "POST", "/api/v1/shares",
        Some(json!({"object":gid,"subject":format!("stube:core:account:{}",other.uuid()),"role":"viewer"})), "share",
    );
    assert_eq!(share.status, 201);
    for (state, text, version) in [("conflict", "Plane", 2), ("checked", "Draft", 3)] {
        let upload = f.rest_with_headers(
            &owner,
            "POST",
            "/api/v1/uploads",
            &[
                ("Upload-Complete", "?1".into()),
                ("Upload-Length", text.len().to_string()),
                ("Content-Type", "text/plain".into()),
            ],
            Some(text),
        );
        assert_eq!(upload.status, 201);
        let hash = &upload.body["blake3"];
        // The second writer resolves the conflict against the exact reviewed version.
        let save = if version == 2 {
            f.rest(&owner, "PUT", &download, Some(json!({"blob":hash})))
        } else {
            f.rest_with_headers(
                &owner,
                "PUT",
                &download,
                &[
                    ("If-Match", "\"2\"".into()),
                    ("Idempotency-Key", "\"resolve\"".into()),
                    ("Content-Type", "application/json".into()),
                ],
                Some(&json!({"guarded":{"parent":id,"name":"notes.txt","blob":hash}}).to_string()),
            )
        };
        assert_eq!(save.status, 200, "{}", save.text);
        let observe = |token: &str| {
            f.rest_with_idempotency(token, "POST", &report, Some(json!({"state":state})), state)
        };
        assert_eq!(observe(&owner).status, 204);
        let refused = observe(&viewer);
        assert_eq!(refused.status, 404);
        assert_eq!(refused.body["type"], "urn:stube:problem:not-found");
        let observed = f.rest(&owner, "GET", &report, None);
        assert_eq!(observed.body["state"], state);
        assert_eq!(observed.body["stale"], false);
        assert!(observed.body["received_at"].is_string());
        assert_eq!(observed.body.as_object().unwrap().len(), 3);
        let inspect = |token: &str| f.mcp_call(token, "files_sync_report", &json!({"id":gid}));
        assert_eq!(inspect(&agent).structured(), &observed.body);
        let denied = f.rest(&viewer, "GET", &report, None);
        let hidden = inspect(&reader);
        assert_eq!(denied.status, 404);
        assert_eq!(denied.body["type"], "urn:stube:problem:not-found");
        assert_eq!(hidden.tool_problem()["status"], 404);
        assert_eq!(hidden.tool_problem()["type"], denied.body["type"]);
        for (user, mcp) in [(&owner, &agent), (&viewer, &reader)] {
            let listing = f.rest(user, "GET", &list, None);
            let items = &listing.body["items"];
            assert_eq!(items.as_array().unwrap().len(), 1);
            assert_eq!(items[0]["id"], *file);
            assert_eq!(items[0]["content_version"], version);
            assert_eq!(items[0]["blake3"], *hash);
            let listed = f.mcp_call(mcp, "files_list", &json!({"folder":gid}));
            assert_eq!(listed.structured()["items"], *items);
            assert_eq!(f.rest(user, "GET", &download, None).text, text);
            let read = f.mcp_call(mcp, "files_read", &json!({"id":file}));
            assert_eq!(read.structured()["content"], text);
        }
    }
    Arc::into_inner(f).unwrap().stop().await;
}
