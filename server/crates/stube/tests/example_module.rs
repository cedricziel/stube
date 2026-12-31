//! The example module in `examples/modules/inventory`, built without any crate of this
//! repository. `make example-module` builds it and runs this test.
#![expect(clippy::unwrap_used, reason = "bad test responses fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use inprocess::sources;
use parity::Fixture;
use serde_json::json;
use stube::wasm_modules::find;
use tempfile::TempDir;

const SCOPES: &str = "core:read inventory:read inventory:write";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs the built example: make example-module"]
async fn item_added_over_rest_is_found_over_mcp() {
    let packages = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../examples/modules/inventory/package"
    );
    let dir = TempDir::new().unwrap();
    let env = [("STUBE_WASM_MODULES__FOLDER", packages.to_owned())];
    let found = find(&sources(&env, &dir), Vec::new).await.unwrap();
    assert_eq!(found.left_out(), []);
    let f = Fixture::with_modules(found.beside(Vec::new())).await;
    let member = f.new_member().await;
    f.approve_account(member).await;
    let tools = [
        "create_inventory",
        "list_inventories",
        "add_item",
        "find_items",
        "remove_item",
    ];
    f.approve_module("inventory", &tools).await;
    f.own(f.home).await;
    let admin = f.token("user", "core:read core:write core:admin", "/api", f.home);
    let on = Some(json!({"enabled": true}));
    let turned_on = f.rest(&admin, "PUT", "/api/v1/household/modules/inventory", on);
    assert_eq!(turned_on.status, 200, "{}", turned_on.text);

    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let post = |action: &str, input| {
        let path = format!("/api/inventory/v1/actions/{action}");
        let answer = f.rest(&user, "POST", &path, Some(input));
        assert_eq!(answer.status, 200, "{action}: {}", answer.text);
        answer.body
    };
    let made = post("create_inventory", json!({"title": "Garage"}));
    let drill = json!({"inventory": made["id"], "name": "Drill", "place": "Top shelf"});
    let drill = post("add_item", drill);
    post(
        "add_item",
        json!({"inventory": made["id"], "name": "Saw", "place": "Wall"}),
    );

    let listed = f.mcp_call(&agent, "inventory_list_inventories", &json!({}));
    assert_eq!(listed.structured()["inventories"], json!([made]));
    let search = json!({"inventory": made["id"], "name": "Drill"});
    let search = f.mcp_call(&agent, "inventory_find_items", &search);
    assert_eq!(search.structured()["items"], json!([drill]));
    assert_eq!(drill["place"], "Top shelf");

    // An assistant has to ask before it deletes.
    let old = json!({
        "inventory": made["id"], "id": drill["id"], "revision": drill["revision"],
        "idempotency_key": "remove-the-drill",
    });
    let removed = f.mcp_agreed(&agent, "inventory_remove_item", &old);
    assert_eq!(removed.structured()["id"], drill["id"], "{}", removed.text);
    let left = post("find_items", json!({"inventory": made["id"]}));
    assert_eq!(left["items"][0]["name"], "Saw");
    assert_eq!(left["items"].as_array().unwrap().len(), 1);

    let other = f.token_for(member, "agent", SCOPES, "/mcp");
    let all = json!({"inventory": made["id"]});
    let hidden = f.mcp_call(&other, "inventory_find_items", &all);
    assert_eq!(
        hidden.tool_problem()["type"],
        "urn:stube:problem:not-found",
        "{}",
        hidden.text
    );
    f.stop().await;
}
