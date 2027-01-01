//! A module from the operator's folder, through the gateway and the MCP host.
#![expect(clippy::unwrap_used, reason = "bad test responses fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::path::Path;
use std::process::Command;

use inprocess::sources;
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube::wasm_modules::{Found, find};
use stube::{config::Sources, server};
use stube_sdk::{AccountId, HouseholdId, Module};
use tempfile::TempDir;
use uuid::Uuid;

const COMPONENT: &[u8] = include_bytes!("../../stube-wasm/tests/components/contract-1.63.wasm");
const TOOLS: &[&str] = &[
    "new_list",
    "add_item",
    "list_items",
    "share_list",
    "unshare_list",
];
const SCOPES: &str = "core:read shelf:read shelf:write";

fn built_in() -> Vec<Box<dyn Module>> {
    vec![Box::new(stube_tables::Tables::default())]
}

fn package(folder: &Path, id: &str, contract: &str, component: &[u8]) {
    let folder = folder.join(id);
    std::fs::create_dir_all(&folder).unwrap();
    let about = format!(
        "id = \"{id}\"\nname = \"My {id}\"\nversion = \"1.2.3\"\ncontract = \"{contract}\"\n"
    );
    std::fs::write(folder.join("module.toml"), about).unwrap();
    std::fs::write(folder.join("module.wasm"), component).unwrap();
}

fn naming(folder: &Path, dir: &TempDir, more: &[(&str, String)]) -> Sources {
    let mut env = vec![
        ("STUBE_WASM_MODULES__FOLDER", folder.display().to_string()),
        ("STUBE_DATABASE__URL", "postgres://unused".to_owned()),
    ];
    env.extend(more.iter().cloned());
    sources(&env, dir)
}

fn ids(modules: &[Box<dyn Module>]) -> Vec<&'static str> {
    modules.iter().map(|module| module.manifest().id).collect()
}

struct Shelf {
    f: Fixture,
    found: Found,
}

impl Shelf {
    async fn new() -> Self {
        let dir = TempDir::new().unwrap();
        package(dir.path(), "shelf", "^1.63", COMPONENT);
        let found = find(&naming(dir.path(), &dir, &[]), built_in)
            .await
            .unwrap();
        assert_eq!(found.left_out(), []);
        let f = Fixture::with_modules(found.beside(built_in())).await;
        f.approve_module("shelf", TOOLS).await;
        Self { f, found }
    }

    /// Another member of the home, whose assistant may use the module.
    async fn member(&self) -> AccountId {
        let member = self.f.new_member().await;
        self.f.approve_account(member).await;
        self.f.approve_module("shelf", TOOLS).await;
        member
    }

    async fn on() -> Self {
        let shelf = Self::new().await;
        shelf.turn(shelf.f.home, true).await;
        shelf
    }

    async fn turn(&self, household: HouseholdId, on: bool) {
        self.f.own(household).await;
        let admin = self
            .f
            .token("user", "core:read core:write core:admin", "/api", household);
        let answer = self.f.rest(
            &admin,
            "PUT",
            "/api/v1/household/modules/shelf",
            Some(json!({"enabled": on})),
        );
        assert_eq!(answer.status, 200, "{}", answer.text);
        // The apps screen lists the switch under this name, on or off.
        let listed = self
            .f
            .rest(&admin, "GET", "/api/v1/household/modules", None);
        let mut listed = listed.body["items"].as_array().unwrap().iter();
        let entry = listed.find(|module| module["id"] == "shelf").unwrap();
        assert_eq!(entry["name"], "My shelf");
        assert_eq!(entry["enabled"], on);
    }

    fn rest(&self, who: AccountId, action: &str, input: &Value) -> Reply {
        let token = self.f.token_for(who, "user", SCOPES, "/api");
        self.f
            .rest(&token, "POST", &route(action), Some(input.clone()))
    }

    fn mcp(&self, who: AccountId, action: &str, input: &Value) -> Reply {
        let token = self.f.token_for(who, "agent", SCOPES, "/mcp");
        self.f.mcp_call(&token, &format!("shelf_{action}"), input)
    }

    fn done(&self, action: &str, input: &Value) -> Value {
        let answer = self.rest(self.f.account, action, input);
        assert_eq!(answer.status, 200, "{}", answer.text);
        answer.body
    }

    /// Repeats one change with its key, over both transports.
    fn add(&self, who: AccountId, list: &str, keys: &[String; 2]) -> [Reply; 2] {
        let token = self.f.token_for(who, "user", SCOPES, "/api");
        let input = json!({"id": list, "name": "Rice"});
        let rest = self.f.rest_with_idempotency(
            &token,
            "POST",
            &route("add_item"),
            Some(input.clone()),
            &keys[0],
        );
        let mut input = input;
        input["idempotency_key"] = json!(keys[1]);
        [rest, self.mcp(who, "add_item", &input)]
    }

    fn count(&self, list: &str) -> usize {
        let items = self.done("list_items", &json!({"id": list}));
        items["items"].as_array().unwrap().len()
    }

    fn list(&self) -> String {
        let made = self.done("new_list", &json!({"title": "Pantry"}));
        made["id"].as_str().unwrap().to_owned()
    }

    fn offered(&self, token: &str) -> Vec<String> {
        let tools = self.f.mcp_list(token);
        tools.body["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .filter(|name| name.starts_with("shelf_"))
            .map(str::to_owned)
            .collect()
    }
}

fn route(action: &str) -> String {
    format!("/api/shelf/v1/actions/{action}")
}

fn keys() -> [String; 2] {
    [Uuid::now_v7().to_string(), Uuid::now_v7().to_string()]
}

fn missing(answers: &[Reply; 2]) {
    let [rest, mcp] = answers;
    assert_eq!(rest.status, 404, "{}", rest.text);
    assert_eq!(rest.problem(), "urn:stube:problem:not-found");
    assert_eq!(
        mcp.tool_problem()["type"],
        "urn:stube:problem:not-found",
        "{}",
        mcp.text
    );
    for answer in answers {
        assert!(!answer.text.contains("Rice"), "{}", answer.text);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn action_parity_over_rest_and_mcp() {
    let shelf = Shelf::on().await;
    let list = shelf.list();
    let added = shelf.done("add_item", &json!({"id": list, "name": "Rice"}));

    let input = json!({"id": list});
    let rest = shelf.done("list_items", &input);
    let mcp = shelf.mcp(shelf.f.account, "list_items", &input);
    assert_eq!(rest["items"], json!([added]));
    assert_eq!(mcp.structured(), &rest, "{}", mcp.text);

    let other = shelf.member().await;
    let grant = json!({"id": list, "account": other, "role": "reader"});
    let shared = shelf.mcp(shelf.f.account, "share_list", &grant);
    assert_eq!(shared.structured(), &json!({}), "{}", shared.text);
    assert_eq!(shelf.rest(other, "list_items", &input).body, rest);
    shelf.done("unshare_list", &json!({"id": list, "account": other}));
    missing(&[
        shelf.rest(other, "list_items", &input),
        shelf.mcp(other, "list_items", &input),
    ]);
    shelf.f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn removal_waits_for_the_members_yes() {
    let shelf = Shelf::on().await;
    let me = shelf.f.account;
    let other = shelf.member().await;
    shelf
        .f
        .admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = false"])
        .await;
    let made = shelf.mcp(me, "new_list", &json!({"title": "Pantry"}));
    let list = json!({"id": made.structured()["id"]});
    shelf.done(
        "share_list",
        &json!({"id": list["id"], "account": other, "role": "reader"}),
    );

    let token = shelf.f.token_for(me, "agent", SCOPES, "/mcp");
    let remove = |answer: Value| {
        let input = json!({"id": list["id"], "account": other, "idempotency_key": Uuid::now_v7()});
        shelf
            .f
            .mcp_answered(&token, "shelf_unshare_list", &input, &answer)
    };
    let declined = remove(json!({"action": "decline"}));
    assert_eq!(
        declined.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-declined",
        "{}",
        declined.text
    );
    assert_eq!(shelf.rest(other, "list_items", &list).status, 200);

    let agreed = remove(json!({"action": "accept", "content": {"confirm": true}}));
    assert_eq!(agreed.structured(), &json!({}), "{}", agreed.text);
    assert_eq!(shelf.rest(other, "list_items", &list).status, 404);
    shelf.f.stop().await;
}

/// The fixture lets the assistant change things without asking.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deletion_asks_although_changes_are_allowed() {
    let shelf = Shelf::on().await;
    let me = shelf.f.account;
    let other = shelf.member().await;
    let made = shelf.mcp(me, "new_list", &json!({"title": "Pantry"}));
    let list = json!({"id": made.structured()["id"]});
    let grant = json!({"id": list["id"], "account": other, "role": "reader"});
    let shared = shelf.mcp(me, "share_list", &grant);
    assert_eq!(shared.structured(), &json!({}), "{}", shared.text);

    let input = json!({"id": list["id"], "account": other, "idempotency_key": Uuid::now_v7()});
    let unasked = shelf.mcp(me, "unshare_list", &input);
    assert_eq!(
        unasked.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-required",
        "{}",
        unasked.text
    );
    let token = shelf.f.token_for(me, "agent", SCOPES, "/mcp");
    let no = json!({"action": "decline"});
    let declined = shelf
        .f
        .mcp_answered(&token, "shelf_unshare_list", &input, &no);
    assert_eq!(
        declined.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-declined",
        "{}",
        declined.text
    );
    assert_eq!(shelf.rest(other, "list_items", &list).status, 200);
    shelf.f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn missing_scope_hides_the_tool_and_forbids_the_route() {
    let shelf = Shelf::on().await;
    let list = shelf.list();
    let user = shelf
        .f
        .token("user", "core:read shelf:read", "/api", shelf.f.home);
    let agent = shelf
        .f
        .token("agent", "core:read shelf:read", "/mcp", shelf.f.home);
    let input = json!({"id": list, "name": "Rice"});
    let denied = shelf.f.rest(&user, "POST", &route("add_item"), Some(input));
    assert_eq!(denied.status, 403, "{}", denied.text);
    assert_eq!(denied.problem(), "urn:stube:problem:forbidden");
    assert_eq!(shelf.offered(&agent), ["shelf_list_items"]);
    let read = shelf.f.rest(
        &user,
        "POST",
        &route("list_items"),
        Some(json!({"id": list})),
    );
    assert_eq!(read.status, 200, "{}", read.text);
    assert_eq!(read.body["items"], json!([]));
    shelf.f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn module_that_is_off_is_unreachable() {
    let shelf = Shelf::new().await;
    let input = json!({"title": "Pantry"});
    let agent = shelf.f.token("agent", SCOPES, "/mcp", shelf.f.home);
    for turned_on_before in [false, true] {
        if turned_on_before {
            shelf.turn(shelf.f.home, true).await;
            assert_eq!(shelf.offered(&agent).len(), 5);
            shelf.turn(shelf.f.home, false).await;
        }
        let answer = shelf.rest(shelf.f.account, "new_list", &input);
        assert_eq!(answer.status, 404, "{}", answer.text);
        assert_eq!(shelf.offered(&agent), Vec::<String>::new());
    }
    shelf.f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_input_never_reaches_the_component() {
    let shelf = Shelf::on().await;
    // The component would trap on a missing name, which is a 500.
    let list = shelf.list();
    for input in [
        json!({}),
        json!({"id": list}),
        json!({"id": list, "name": 3}),
        json!({"id": list, "name": "Rice", "price": 3}),
    ] {
        let rest = shelf.rest(shelf.f.account, "add_item", &input);
        assert_eq!(rest.status, 400, "{}", rest.text);
        assert_eq!(rest.problem(), "urn:stube:problem:validation");
        assert_eq!(rest.body["errors"].as_array().unwrap().len(), 1);
        let mcp = shelf.mcp(shelf.f.account, "add_item", &input);
        let problem = mcp.tool_problem();
        assert_eq!(problem["type"], "urn:stube:problem:validation");
        assert_eq!(problem["errors"].as_array().unwrap().len(), 1, "{problem}");
    }
    assert_eq!(shelf.count(&list), 0);
    shelf.f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn retried_change_runs_once() {
    let shelf = Shelf::on().await;
    let list = shelf.list();
    let keys = keys();
    let first = shelf.add(shelf.f.account, &list, &keys);
    let second = shelf.add(shelf.f.account, &list, &keys);
    assert_eq!(first[0].status, 200, "{}", first[0].text);
    assert!(first[0].body["id"].is_string(), "{}", first[0].text);
    assert_eq!(second[0].body, first[0].body);
    assert!(second[0].idempotency_replayed());
    assert!(first[1].structured()["id"].is_string(), "{}", first[1].text);
    assert_eq!(second[1].structured(), first[1].structured());
    assert_eq!(shelf.count(&list), 2);
    shelf.f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn refused_change_is_not_kept_for_a_repeat() {
    let shelf = Shelf::on().await;
    let list = shelf.list();
    let bo = shelf.member().await;
    let keys = keys();
    missing(&shelf.add(bo, &list, &keys));
    shelf.done(
        "share_list",
        &json!({"id": list, "account": bo, "role": "editor"}),
    );
    let [rest, mcp] = shelf.add(bo, &list, &keys);
    assert_eq!(rest.status, 200, "{}", rest.text);
    assert!(mcp.structured()["id"].is_string(), "{}", mcp.text);
    shelf.f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replay_after_revocation_reveals_nothing() {
    let shelf = Shelf::on().await;
    let list = shelf.list();
    let bo = shelf.member().await;
    let share = |role: &str| {
        shelf.done(
            "share_list",
            &json!({"id": list, "account": bo, "role": role}),
        )
    };
    share("editor");
    let keys = keys();
    let [rest, mcp] = shelf.add(bo, &list, &keys);
    assert_eq!(rest.status, 200, "{}", rest.text);
    assert!(mcp.structured()["id"].is_string(), "{}", mcp.text);

    share("reader");
    missing(&shelf.add(bo, &list, &keys));
    shelf.done("unshare_list", &json!({"id": list, "account": bo}));
    missing(&shelf.add(bo, &list, &keys));
    assert_eq!(shelf.count(&list), 2);

    // With the access back, the first answer is back as well.
    share("editor");
    let [again, _] = shelf.add(bo, &list, &keys);
    assert_eq!(again.body, rest.body);
    assert_eq!(shelf.count(&list), 2);
    shelf.f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn removed_package_keeps_its_records() {
    let mut shelf = Shelf::on().await;
    let list = shelf.list();
    shelf.done("add_item", &json!({"id": list, "name": "Rice"}));

    shelf.f.restart_with(built_in()).await;
    let gone = shelf.rest(shelf.f.account, "list_items", &json!({"id": list}));
    assert_eq!(gone.status, 404, "{}", gone.text);
    let agent = shelf.f.token("agent", SCOPES, "/mcp", shelf.f.home);
    assert_eq!(shelf.offered(&agent), Vec::<String>::new());

    shelf.f.restart_with(shelf.found.beside(built_in())).await;
    assert_eq!(shelf.count(&list), 1);
    shelf.f.stop().await;
}

#[tokio::test]
async fn folder_unset_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let found = find(&sources(&[], &dir), built_in).await.unwrap();
    assert_eq!(found.left_out(), []);
    assert_eq!(ids(&found.beside(built_in())), ["tables"]);
}

#[tokio::test]
async fn faulty_package_is_left_out_and_the_rest_starts() {
    let dir = TempDir::new().unwrap();
    let folder = dir.path().join("modules");
    package(&folder, "shelf", "^1.63", COMPONENT);
    package(&folder, "broken", "^1.63", b"not a component");
    package(&folder, "future", "^2", COMPONENT);
    package(&folder, "tables", "^1.63", COMPONENT);
    package(&folder, "core", "^1.63", COMPONENT);
    std::fs::create_dir(folder.join("empty")).unwrap();
    std::os::unix::fs::symlink("nowhere", folder.join("dangling")).unwrap();
    std::fs::write(folder.join("README.txt"), "not a package").unwrap();
    package(&folder, "renamed", "^1.63", COMPONENT);
    std::fs::rename(folder.join("renamed"), folder.join("other")).unwrap();

    // Reading either of these would never end.
    package(&folder, "endless", "^1.63", COMPONENT);
    std::fs::remove_file(folder.join("endless/module.wasm")).unwrap();
    std::os::unix::fs::symlink("/dev/zero", folder.join("endless/module.wasm")).unwrap();
    std::fs::create_dir(folder.join("silent")).unwrap();
    let pipe = folder.join("silent/module.toml");
    let made = Command::new("mkfifo").arg(pipe).status().unwrap();
    assert!(made.success());

    // A left-out module can still have a section, also after its folder got another name.
    let sections = ["BROKEN", "RENAMED"]
        .map(|id| (format!("STUBE_MODULES__{id}__ENABLED"), "true".to_owned()));
    let sections = sections
        .each_ref()
        .map(|(key, on)| (key.as_str(), on.clone()));
    let sources = naming(&folder, &dir, &sections);
    let found: Found = find(&sources, built_in).await.unwrap();
    assert_eq!(ids(&found.beside(built_in())), ["tables", "shelf"]);
    let left_out: Vec<_> = found
        .left_out()
        .iter()
        .map(|(folder, reason)| {
            assert_ne!(reason, "");
            folder.file_name().unwrap().to_str().unwrap()
        })
        .collect();
    assert_eq!(
        left_out,
        [
            "broken", "core", "dangling", "empty", "endless", "future", "other", "silent", "tables"
        ]
    );
    // The second one's manifest cannot be read, so only its folder names it.
    for id in ["renamed", "silent"] {
        assert!(found.claimed().contains(&id.to_owned()), "{id}");
    }
    server::load(&sources, found.beside(built_in())).unwrap();
}

#[tokio::test]
async fn unreadable_folder_does_not_stop_the_server() {
    let dir = TempDir::new().unwrap();
    let section = ("STUBE_MODULES__SHELF__ENABLED", "true".to_owned());
    let sources = naming(&dir.path().join("not-mounted"), &dir, &[section]);
    let found = find(&sources, built_in).await.unwrap();
    assert_eq!(found.left_out().len(), 1);
    server::load(&sources, found.beside(built_in())).unwrap();
}
