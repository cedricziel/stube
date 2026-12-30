//! Household Tables via the authenticated gateway and MCP host.
#![cfg(feature = "tables")]
#![expect(clippy::unwrap_used, reason = "bad test responses fail the test")]

#[path = "tables/apps.rs"]
mod apps;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::{CLIENT, Fixture, Reply};
use serde_json::{Value, json};
use uuid::Uuid;

const ROOT: &str = "/api/tables/v1/tables";
const SCOPES: &str = "core:read tables:read tables:write";

async fn setup() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_tables::Tables::default())]).await
}

async fn toggle(f: &Fixture, household: stube_sdk::HouseholdId, enabled: bool) {
    f.own(household).await;
    let admin = f.token("user", "core:read core:write core:admin", "/api", household);
    let response = f.rest(
        &admin,
        "PUT",
        "/api/v1/household/modules/tables",
        Some(json!({"enabled":enabled})),
    );
    assert_eq!(response.status, 200, "{}", response.text);
}

async fn enable(f: &Fixture) {
    toggle(f, f.home, true).await;
}

fn listed(f: &Fixture, agent: &str) -> bool {
    let tools = f.mcp_list(agent);
    tools.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["name"] == "tables_list")
}

struct Member<'a> {
    f: &'a Fixture,
    user: String,
    agent: String,
}

impl<'a> Member<'a> {
    fn new(f: &'a Fixture, account: stube_sdk::AccountId) -> Self {
        Self {
            f,
            user: f.token_for(account, "user", SCOPES, "/api"),
            agent: f.token_for(account, "agent", SCOPES, "/mcp"),
        }
    }

    fn read(&self, path: &str, tool: &str, args: &Value) -> Value {
        let rest = self.f.rest(&self.user, "GET", path, None);
        let mcp = self.f.mcp_call(&self.agent, tool, args);
        assert_eq!(rest.status, 200, "{}", rest.text);
        assert_eq!(mcp.structured(), &rest.body, "{}", mcp.text);
        rest.body
    }

    fn get(&self, id: &str) -> Value {
        self.read(&format!("{ROOT}/{id}"), "tables_get", &json!({"id":id}))
    }

    fn write(&self, tool: &str, mut input: Value, via_tool: bool) -> Value {
        let key = Uuid::now_v7();
        if via_tool {
            input["idempotency_key"] = json!(key);
            let send = || self.f.mcp_call(&self.agent, tool, &input);
            let reply = send();
            assert!(reply.structured().is_object(), "{}", reply.text);
            assert_eq!(send().structured(), reply.structured());
            return reply.structured().clone();
        }
        let params = input.as_object_mut().unwrap();
        let mut path = ROOT.to_owned();
        let mut headers = vec![
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", format!("\"{key}\"")),
        ];
        if let Some(id) = params.remove("id") {
            path.push('/');
            path.push_str(id.as_str().unwrap());
            if let Some(revision) = params.remove("revision") {
                // A browser may receive a compressed representation of the schema.
                let coding = if tool == "tables_rename" { "-gzip" } else { "" };
                headers.push(("If-Match", format!("\"{revision}{coding}\"")));
            }
        }
        let method = match tool {
            "tables_add_row" => {
                path.push_str("/rows");
                "POST"
            }
            "tables_edit_row" | "tables_delete_row" => {
                path.push_str("/rows/");
                path.push_str(params.remove("row").unwrap().as_str().unwrap());
                if tool == "tables_edit_row" {
                    "PATCH"
                } else {
                    "DELETE"
                }
            }
            "tables_create" => "POST",
            "tables_add_field" => {
                path.push_str("/fields");
                "POST"
            }
            "tables_rename_field" => {
                path.push_str("/fields/");
                path.push_str(params.remove("field").unwrap().as_str().unwrap());
                "PATCH"
            }
            "tables_share" | "tables_revoke" => {
                // Account is a core object: paths and MCP arguments use its global ID.
                let account: stube_sdk::AccountId =
                    serde_json::from_value(params.remove("account").unwrap()).unwrap();
                path.push_str("/members/");
                path.push_str(&account.to_string());
                if tool == "tables_share" {
                    "PUT"
                } else {
                    "DELETE"
                }
            }
            rename => {
                assert_eq!(rename, "tables_rename");
                "PATCH"
            }
        };
        let send = || {
            self.f.rest_with_headers(
                &self.user,
                method,
                &path,
                &headers,
                (method != "DELETE").then(|| input.to_string()).as_deref(),
            )
        };
        let reply = send();
        assert_eq!(reply.status, 200, "{}", reply.text);
        let retry = send();
        assert!(retry.idempotency_replayed(), "{}", retry.text);
        assert_eq!(retry.body, reply.body);
        let tag = format!("\"{}\"", reply.body["revision"]);
        assert_eq!(reply.headers["etag"], tag);
        assert_eq!(retry.headers["etag"], tag);
        reply.body
    }

    fn read_pair(&self, path: &str, tool: &str, id: &str) -> (Reply, Reply) {
        (
            self.f.rest(&self.user, "GET", path, None),
            self.f.mcp_call(&self.agent, tool, &json!({"id": id})),
        )
    }
    fn grant(&self, share: bool, target: Target<'_>, role: Option<&str>) -> (Reply, Reply) {
        let (id, account, revision) = target;
        let tool = if share {
            "tables_share"
        } else {
            "tables_revoke"
        };
        let method = if share { "PUT" } else { "DELETE" };
        let body = role.map(|role| json!({"role": role}).to_string());
        let rest_key = Uuid::now_v7();
        let tool_key = Uuid::now_v7();
        let rest = self.f.rest_with_headers(
            &self.user,
            method,
            &format!("{ROOT}/{id}/members/{account}"),
            &[
                ("Content-Type", "application/json".into()),
                ("Idempotency-Key", format!("\"{rest_key}\"")),
                ("If-Match", format!("\"{revision}\"")),
            ],
            body.as_deref(),
        );
        let mut args =
            json!({"id":id,"account":account,"revision":revision,"idempotency_key":tool_key});
        if let Some(role) = role {
            args["role"] = json!(role);
        }
        (rest, self.f.mcp_call(&self.agent, tool, &args))
    }
    fn add_row(&self, id: &str, cells: &Value, keys: (Uuid, Uuid)) -> (Reply, Reply) {
        let (rest_key, tool_key) = keys;
        let rest = self.f.rest_with_idempotency(
            &self.user,
            "POST",
            &format!("{ROOT}/{id}/rows"),
            Some(json!({"cells": cells})),
            &rest_key.to_string(),
        );
        let tool = self.f.mcp_call(
            &self.agent,
            "tables_add_row",
            &json!({"id": id, "cells": cells, "idempotency_key": tool_key}),
        );
        (rest, tool)
    }
    fn change(&self, share: bool, via_tool: bool, target: Target<'_>, role: Option<&str>) -> Value {
        let (id, account, revision) = target;
        let mut input = json!({"id":id,"account":account,"revision":revision});
        if let Some(role) = role {
            input["role"] = json!(role);
        }
        let tool = if share {
            "tables_share"
        } else {
            "tables_revoke"
        };
        self.write(tool, input, via_tool)
    }
    fn hidden_requests(&self, target: Target<'_>, cells: &Value) -> Value {
        let (id, account, revision) = target;
        json!({
            "get": hidden_problem(&self.read_pair(&format!("{ROOT}/{id}"), "tables_get", id)),
            "members": hidden_problem(&self.read_pair(&format!("{ROOT}/{id}/members"), "tables_list_members", id)),
            "rows": hidden_problem(&self.read_pair(&format!("{ROOT}/{id}/rows"), "tables_list_rows", id)),
            "add": hidden_problem(&self.add_row(id, cells, (Uuid::now_v7(), Uuid::now_v7()))),
            "share": hidden_problem(&self.grant(true, (id, account, revision), Some("reader"))),
            "revoke": hidden_problem(&self.grant(false, (id, account, revision), None)),
        })
    }
}

type Target<'a> = (&'a str, stube_sdk::AccountId, i64);
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const PRECONDITION_FAILED: &str = "urn:stube:problem:precondition-failed";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
fn problem((rest, mcp): &(Reply, Reply), status: u16, kind: &str) -> Value {
    assert_eq!(rest.status, status, "{}", rest.text);
    assert_eq!(rest.problem(), kind);
    assert_eq!(mcp.tool_problem()["status"], status, "{}", mcp.text);
    assert_eq!(mcp.tool_problem()["type"], rest.problem());
    json!({"rest": rest.body, "mcp": mcp.tool_problem()})
}
fn forbidden(pair: &(Reply, Reply)) {
    problem(pair, 403, FORBIDDEN);
}
fn stale(pair: &(Reply, Reply)) {
    problem(pair, 412, PRECONDITION_FAILED);
}
fn hidden_problem(pair: &(Reply, Reply)) -> Value {
    problem(pair, 404, NOT_FOUND)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn disabled_tables_is_unreachable() {
    let f = setup().await;
    let member = Member::new(&f, f.account);
    assert!(!listed(&f, &member.agent));
    assert_eq!(f.rest(&member.user, "GET", ROOT, None).status, 404);
    assert_eq!(
        f.mcp_call(&member.agent, "tables_list", &json!({})).body["error"]["code"],
        -32602
    );
    enable(&f).await;
    let listed_rest = f.rest(&member.user, "GET", ROOT, None);
    let listed_mcp = f.mcp_call(&member.agent, "tables_list", &json!({}));
    assert!(
        listed(&f, &member.agent),
        "tables_list not listed after enabling: {}",
        listed_mcp.text
    );
    assert_eq!(listed_rest.status, 200, "{}", listed_rest.text);
    assert_eq!(
        listed_mcp.structured()["items"],
        json!([]),
        "tables_list failed after enabling: {}",
        listed_mcp.text
    );
    toggle(&f, f.home, false).await;
    let disabled = f.mcp_call(&member.agent, "tables_list", &json!({}));
    assert_eq!(
        disabled.body["error"]["code"], -32602,
        "disabled tables_list executed: {}",
        disabled.text
    );
    assert!(!listed(&f, &member.agent));
    assert_eq!(f.rest(&member.user, "GET", ROOT, None).status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn warm_disable_stops_protected_table_read() {
    let f = setup().await;
    f.join_other().await;
    enable(&f).await;
    toggle(&f, f.other, true).await;
    f.approve_client_in(f.account, CLIENT, f.other).await;

    let home = Member::new(&f, f.account);
    let other = Member {
        f: &f,
        user: f.token("user", SCOPES, "/api", f.other),
        agent: f.token("agent", SCOPES, "/mcp", f.other),
    };
    let private = home.write("tables_create", json!({"title":"Private Inventory"}), false);
    let other_table = other.write("tables_create", json!({"title":"Other Inventory"}), false);
    let warm = f.mcp_call(&home.agent, "tables_list", &json!({}));
    assert_eq!(
        warm.structured()["items"][0]["id"],
        private["id"],
        "{}",
        warm.text
    );
    let other_warm = other.read(ROOT, "tables_list", &json!({}));
    assert_eq!(
        other_warm["items"],
        json!([other_table.clone()]),
        "{other_warm}"
    );

    toggle(&f, f.home, false).await;
    let stale = f.mcp_call(&home.agent, "tables_list", &json!({}));
    assert!(
        !stale.text.contains("Private Inventory"),
        "post-disable read returned protected table: {}",
        stale.text
    );
    assert_eq!(
        stale.body["error"]["code"], -32602,
        "post-disable read was not unknown: {}",
        stale.text
    );
    assert!(!listed(&f, &home.agent));
    assert!(listed(&f, &other.agent));
    let other_after = other.read(ROOT, "tables_list", &json!({}));
    assert_eq!(
        other_after["items"],
        json!([other_table]),
        "unaffected household list changed: {other_after}"
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inventory_create_list_get_rename_parity() {
    for tool in [false, true] {
        let f = setup().await;
        enable(&f).await;
        let owner = Member::new(&f, f.account);
        let table = owner.write("tables_create", json!({"title":"Inventory"}), tool);
        let id = table["id"].as_str().unwrap();
        assert_eq!(table["role"], "owner");
        assert_eq!(table["title"], "Inventory");
        assert_eq!(owner.get(id), table);
        let renamed = owner.write(
            "tables_rename",
            json!({"id":id,"revision":table["revision"],"title":"Tools"}),
            tool,
        );
        assert_eq!(renamed["title"], "Tools");
        assert_eq!(renamed["revision"], table["revision"].as_i64().unwrap() + 1);
        let stale = json!({"title":"Lost update"});
        let rest = f.rest_with_headers(
            &owner.user,
            "PATCH",
            &format!("{ROOT}/{id}"),
            &[
                ("Content-Type", "application/json".into()),
                ("If-Match", format!("\"{}\"", table["revision"])),
            ],
            Some(&stale.to_string()),
        );
        let agent = f.mcp_call(
            &owner.agent,
            "tables_rename",
            &json!({"id":id,"revision":table["revision"],"title":"Lost update"}),
        );
        assert_eq!(rest.status, 412);
        assert_eq!(rest.problem(), "urn:stube:problem:precondition-failed");
        assert_eq!(agent.tool_problem()["status"], 412);
        assert_eq!(agent.tool_problem()["type"], rest.problem());
        assert_eq!(owner.get(id), renamed);
        assert_eq!(
            owner.read(ROOT, "tables_list", &json!({}))["items"],
            json!([renamed])
        );
        f.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hidden_and_missing_table_problem_parity() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let table = owner.write("tables_create", json!({"title":"Private"}), true);
    let other = f.new_member().await;
    f.approve_account(other).await;
    let member = Member::new(&f, other);
    assert_eq!(
        member.read(ROOT, "tables_list", &json!({}))["items"],
        json!([])
    );
    let denied = |id: &str| {
        let rest = f.rest(&member.user, "GET", &format!("{ROOT}/{id}"), None);
        let agent = f.mcp_call(&member.agent, "tables_get", &json!({"id":id}));
        assert_eq!(rest.status, 404);
        assert_eq!(rest.problem(), "urn:stube:problem:not-found");
        assert_eq!(agent.tool_problem()["status"], 404);
        assert_eq!(agent.tool_problem()["type"], rest.problem());
        (rest.body, agent.tool_problem().clone())
    };
    assert_eq!(
        denied(table["id"].as_str().unwrap()),
        denied(&Uuid::now_v7().to_string())
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn field_add_rename_parity_denial_and_retry() {
    for tool in [false, true] {
        let f = setup().await;
        enable(&f).await;
        let owner = Member::new(&f, f.account);
        let table = owner.write("tables_create", json!({"title":"Inventory"}), false);
        let id = table["id"].as_str().unwrap();
        let mut added = table.clone();
        let mut fields = Vec::new();
        for (name, kind) in [
            ("Name", "text"),
            ("Price", "decimal"),
            ("Purchased", "date"),
            ("Insured", "boolean"),
        ] {
            let revision = added["revision"].as_i64().unwrap();
            added = owner.write(
                "tables_add_field",
                json!({"id":id,"revision":revision,"name":name,"kind":kind}),
                tool,
            );
            assert_eq!(added["revision"], revision + 1);
            let field = &added["fields"][fields.len()];
            let field_id = Uuid::parse_str(field["id"].as_str().unwrap()).unwrap();
            assert!(!fields.iter().any(|f: &Value| f["id"] == field["id"]));
            fields.push(json!({"id":field_id,"name":name,"kind":kind}));
            assert_eq!(added["fields"], json!(fields));
        }
        assert_eq!(owner.get(id), added);
        let price_id = fields[1]["id"].clone();
        let renamed = owner.write(
            "tables_rename_field",
            json!({"id":id,"revision":added["revision"],"field":price_id,"name":"Cost"}),
            tool,
        );
        fields[1]["name"] = json!("Cost");
        assert_eq!(renamed["fields"], json!(fields));
        assert_eq!(renamed["revision"], added["revision"].as_i64().unwrap() + 1);
        let outsider = f.new_member().await;
        f.approve_account(outsider).await;
        let other = Member::new(&f, outsider);
        let denied = f.rest_with_headers(
            &other.user,
            "POST",
            &format!("{ROOT}/{id}/fields"),
            &[
                ("Content-Type", "application/json".into()),
                ("If-Match", format!("\"{}\"", renamed["revision"])),
            ],
            Some(r#"{"name":"Secret","kind":"text"}"#),
        );
        assert_eq!(denied.status, 404);
        assert_eq!(denied.problem(), "urn:stube:problem:not-found");
        let denied_tool = f.mcp_call(
            &other.agent,
            "tables_rename_field",
            &json!({"id":id,"field":price_id,"revision":renamed["revision"],"name":"Secret"}),
        );
        assert_eq!(denied_tool.tool_problem()["status"], 404);
        assert_eq!(denied_tool.tool_problem()["type"], denied.problem());
        assert_eq!(owner.get(id), renamed);
        f.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn missing_scope_hides_tool_and_forbids_route() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let table = owner.write("tables_create", json!({"title":"Inventory"}), false);
    let id = table["id"].as_str().unwrap();
    let user = f.token("user", "core:read tables:read", "/api", f.home);
    let agent = f.token("agent", "core:read tables:read", "/mcp", f.home);
    let denied = f.rest_with_headers(
        &user,
        "PATCH",
        &format!("{ROOT}/{id}"),
        &[
            ("Content-Type", "application/json".into()),
            ("If-Match", format!("\"{}\"", table["revision"])),
        ],
        Some(r#"{"title":"Changed"}"#),
    );
    assert_eq!(denied.status, 403);
    assert_eq!(denied.problem(), "urn:stube:problem:forbidden");
    let list = f.mcp_list(&agent);
    let tools = list.body["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "tables_get"));
    assert!(!tools.iter().any(|t| t["name"] == "tables_rename"));
    let call = f.mcp_call(
        &agent,
        "tables_rename",
        &json!({"id":id,"revision":table["revision"],"title":"Changed"}),
    );
    assert_eq!(call.status, 403, "{}", call.text);
    assert_eq!(call.problem(), denied.problem());
    let challenge = &call.headers["www-authenticate"];
    assert!(challenge.contains(r#"error="insufficient_scope""#));
    assert!(challenge.contains(r#"scope="tables:write""#));
    assert_eq!(owner.get(id), table);
    f.stop().await;
}

fn inventory(member: &Member<'_>) -> (String, String, String) {
    let table = member.write("tables_create", json!({"title":"Inventory"}), false);
    let id = table["id"].as_str().unwrap();
    let first = member.write(
        "tables_add_field",
        json!({"id":id,"revision":table["revision"],"name":"Location","kind":"text"}),
        false,
    );
    let second = member.write(
        "tables_add_field",
        json!({"id":id,"revision":first["revision"],"name":"Price","kind":"decimal"}),
        false,
    );
    (
        id.into(),
        second["fields"][0]["id"].as_str().unwrap().into(),
        second["fields"][1]["id"].as_str().unwrap().into(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn row_crud_parity_denial_retry_and_conflict() {
    for tool in [false, true] {
        let f = setup().await;
        enable(&f).await;
        let owner = Member::new(&f, f.account);
        let (id, location, price) = inventory(&owner);
        let cells = json!({(location.as_str()):{"kind":"text","value":"Garage"},(price.as_str()):{"kind":"decimal","value":"12.30"}});
        let created = owner.write("tables_add_row", json!({"id":id,"cells":cells}), tool);
        let row = created["id"].as_str().unwrap();
        let path = format!("{ROOT}/{id}/rows/{row}");
        let args = json!({"id":id,"row":row});
        assert_eq!(created["cells"], cells);
        assert_eq!(owner.read(&path, "tables_get_row", &args), created);
        let other = f.new_member().await;
        f.approve_account(other).await;
        let outsider = Member::new(&f, other);
        assert_eq!(f.rest(&outsider.user, "GET", &path, None).status, 404);
        assert_eq!(
            f.mcp_call(&outsider.agent, "tables_get_row", &args)
                .tool_problem()["status"],
            404
        );
        let clear = json!({(location.as_str()):null});
        let change = json!({"id":id,"row":row,"revision":created["revision"],"cells":clear});
        let edited = owner.write("tables_edit_row", change.clone(), tool);
        assert_eq!(edited["cells"], json!({(price.as_str()):cells[&price]}));
        let stale = f.rest_with_headers(
            &owner.user,
            "PATCH",
            &path,
            &[
                ("Content-Type", "application/json".into()),
                ("If-Match", format!("\"{}\"", created["revision"])),
            ],
            Some(&json!({"cells":clear}).to_string()),
        );
        assert_eq!(stale.status, 412);
        assert_eq!(stale.problem(), "urn:stube:problem:precondition-failed");
        let denied = f.mcp_call(&owner.agent, "tables_edit_row", &change);
        assert_eq!(denied.tool_problem()["status"], 412);
        assert_eq!(denied.tool_problem()["type"], stale.problem());
        assert_eq!(owner.read(&path, "tables_get_row", &args), edited);
        let deleted = owner.write(
            "tables_delete_row",
            json!({"id":id,"row":row,"revision":edited["revision"]}),
            tool,
        );
        assert_eq!(deleted["id"], row);
        assert_eq!(
            deleted["revision"],
            edited["revision"].as_i64().unwrap() + 1
        );
        assert_eq!(f.rest(&owner.user, "GET", &path, None).status, 404);
        assert_eq!(
            f.mcp_call(&owner.agent, "tables_get_row", &args)
                .tool_problem()["status"],
            404
        );
        f.stop().await;
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn filtered_pages_match_across_transports() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let (id, location, price) = inventory(&owner);
    let add = |place: &str, amount: &str| {
        owner.write(
            "tables_add_row",
            json!({"id":id,"cells":{
                (location.as_str()):{"kind":"text","value":place},
                (price.as_str()):{"kind":"decimal","value":amount}
            }}),
            false,
        )
    };
    let expensive = add("Garage", "10");
    add("Loft", "1");
    let cheap = add("Garage", "2");
    let path = format!(
        "{ROOT}/{id}/rows?filter_field={location}&filter_kind=text&filter_value=Garage&sort_field={price}&limit=1"
    );
    let mut args = json!({"id":id,"filter_field":location,"filter_kind":"text","filter_value":"Garage","sort_field":price,"limit":1});
    let rest = f.rest(&owner.user, "GET", &path, None);
    let mcp = f.mcp_call(&owner.agent, "tables_list_rows", &args);
    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(rest.body["items"], json!([cheap]));
    assert_eq!(mcp.structured()["items"], rest.body["items"]);
    // Exchange continuations so each transport must accept the other's cursor.
    args["cursor"] = rest.body["next_cursor"].clone();
    let cursor = mcp.structured()["next_cursor"].as_str().unwrap();
    let last = owner.read(
        &format!("{path}&cursor={cursor}"),
        "tables_list_rows",
        &args,
    );
    assert_eq!(last["items"], json!([expensive]));
    assert!(last["next_cursor"].is_null());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn foreign_table_is_hidden() {
    let mut f = setup().await;
    enable(&f).await;
    let (id, ..) = inventory(&Member::new(&f, f.account));
    f.join_other().await;
    std::mem::swap(&mut f.home, &mut f.other);
    enable(&f).await;
    f.approve_account(f.account).await;
    let other = Member::new(&f, f.account);
    assert_eq!(
        other.read(ROOT, "tables_list", &json!({}))["items"],
        json!([])
    );
    for target in [id, Uuid::now_v7().to_string()] {
        let path = format!("{ROOT}/{target}/rows");
        let rest = f.rest(&other.user, "GET", &path, None);
        let mcp = f.mcp_call(&other.agent, "tables_list_rows", &json!({"id":target}));
        assert_eq!(rest.status, 404);
        assert_eq!(mcp.tool_problem()["status"], 404);
        assert_eq!(mcp.tool_problem()["type"], rest.problem());
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn member_grants_parity_owner_only_and_retry() {
    for tool in [true, false] {
        let f = setup().await;
        enable(&f).await;
        let owner = Member::new(&f, f.account);
        let (id, location, _) = inventory(&owner);
        let account = f.new_member().await;
        f.approve_account(account).await;
        let member = Member::new(&f, account);
        let members = format!("{ROOT}/{id}/members");
        let args = json!({"id":id});
        let initial = owner.get(&id)["revision"].as_i64().unwrap();
        let reader = owner.change(true, tool, (&id, account, initial), Some("reader"));
        assert_eq!(reader["revision"].as_i64().unwrap(), initial + 1);
        let expected = json!([{"account_id":account,"role":"reader"}]);
        let listed = owner.read(&members, "tables_list_members", &args);
        assert_eq!(listed["items"], expected);

        let cells = json!({(location.as_str()):{"kind":"text","value":"Garage"}});
        forbidden(&member.add_row(&id, &cells, (Uuid::now_v7(), Uuid::now_v7())));
        stale(&owner.grant(true, (&id, account, initial), Some("editor")));
        assert_eq!(member.get(&id)["role"], "reader");

        let revision = initial + 1;
        let editor = owner.change(true, tool, (&id, account, revision), Some("editor"));
        assert_eq!(editor["revision"].as_i64().unwrap(), revision + 1);
        let revision = revision + 1;
        let expected = json!([{"account_id":account,"role":"editor"}]);
        let listed = owner.read(&members, "tables_list_members", &args);
        assert_eq!(listed["items"], expected);
        forbidden(&member.read_pair(&members, "tables_list_members", &id));
        forbidden(&member.grant(true, (&id, account, revision), Some("reader")));
        forbidden(&member.grant(false, (&id, account, revision), None));
        assert_eq!(member.get(&id)["role"], "editor");

        let row = member.write("tables_add_row", json!({"id":id,"cells":cells}), tool);
        assert_eq!(row["cells"], cells);
        let downgraded = owner.change(true, tool, (&id, account, revision), Some("reader"));
        assert_eq!(downgraded["revision"].as_i64().unwrap(), revision + 1);
        assert_eq!(member.get(&id)["role"], "reader");
        let rows = member.read(&format!("{ROOT}/{id}/rows"), "tables_list_rows", &args);
        assert_eq!(rows["items"].as_array().unwrap().len(), 1);
        forbidden(&member.add_row(&id, &cells, (Uuid::now_v7(), Uuid::now_v7())));

        owner.change(false, tool, (&id, account, revision + 1), None);
        let listed = owner.read(&members, "tables_list_members", &args);
        assert_eq!(listed["items"], json!([]));
        let listed = member.read(ROOT, "tables_list", &json!({}));
        assert_eq!(listed["items"], json!([]));
        f.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revocation_blocks_replay() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let (id, location, _) = inventory(&owner);
    let account = f.new_member().await;
    f.approve_account(account).await;
    let member = Member::new(&f, account);
    let cells = json!({(location.as_str()):{"kind":"text","value":"Garage"}});
    let args = json!({"id":id});
    let missing_id = Uuid::now_v7().to_string();
    let initial = owner.get(&id)["revision"].as_i64().unwrap();
    let missing = member.hidden_requests((&missing_id, account, initial), &cells);
    let never = member.hidden_requests((&id, account, initial), &cells);
    assert_eq!(never, missing);

    let shared = owner.change(true, false, (&id, account, initial), Some("editor"));
    assert_eq!(shared["revision"].as_i64().unwrap(), initial + 1);
    let (rest_key, tool_key) = (Uuid::now_v7(), Uuid::now_v7());
    let (rest, tool) = member.add_row(&id, &cells, (rest_key, tool_key));
    assert_eq!(rest.status, 200, "{}", rest.text);
    assert!(rest.body["id"].is_string(), "{}", rest.text);
    assert!(tool.structured()["id"].is_string(), "{}", tool.text);

    let revision = initial + 1;
    let downgraded = owner.change(true, false, (&id, account, revision), Some("reader"));
    assert_eq!(downgraded["revision"].as_i64().unwrap(), revision + 1);
    assert_eq!(member.get(&id)["role"], "reader");
    forbidden(&member.add_row(&id, &cells, (rest_key, tool_key)));
    forbidden(&member.add_row(&id, &cells, (Uuid::now_v7(), Uuid::now_v7())));

    let revoked = owner.change(false, false, (&id, account, revision + 1), None);
    let hidden_revision = revoked["revision"].as_i64().unwrap();
    let hidden_after = member.hidden_requests((&id, account, hidden_revision), &cells);
    assert_eq!(hidden_after, missing);
    let replayed = hidden_problem(&member.add_row(&id, &cells, (rest_key, tool_key)));
    assert_eq!(replayed, missing["add"]);
    let rows = owner.read(&format!("{ROOT}/{id}/rows"), "tables_list_rows", &args);
    assert_eq!(rows["items"].as_array().unwrap().len(), 2);
    let listed = member.read(ROOT, "tables_list", &json!({}));
    assert_eq!(listed["items"], json!([]));
    f.stop().await;
}
