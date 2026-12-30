use super::{Member, enable, setup};
use serde_json::{Value, json};
use stube_sdk::scope::TxSource as _;
use uuid::Uuid;

const APPS: &str = "/api/tables/v1/apps";

fn publication(table: &Value) -> Value {
    json!({"table_id":table["id"],"name":"Home Inventory","icon":"files"})
}

fn local_id(entry: &Value) -> &str {
    entry["id"]
        .as_str()
        .unwrap()
        .strip_prefix("stube:tables:app:")
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn app_tools_mark_unpublish_destructive() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let list = f.mcp_list(&owner.agent);
    assert_eq!(list.status, 200, "{}", list.text);
    let tools = list.body["result"]["tools"].as_array().unwrap();
    for (name, destructive) in [
        ("tables_list_apps", false),
        ("tables_get_app", false),
        ("tables_publish_app", false),
        ("tables_unpublish_app", true),
    ] {
        let tool = tools
            .iter()
            .find(|tool| tool["name"] == name)
            .unwrap_or_else(|| panic!("{name} missing from tools/list"));
        let hint = tool["annotations"]["destructiveHint"]
            .as_bool()
            .unwrap_or_else(|| panic!("{name} lacks destructiveHint: {}", tool["annotations"]));
        assert_eq!(
            hint, destructive,
            "{name} annotations: {}",
            tool["annotations"]
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn publish_list_get_remove_parity() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let table = owner.write("tables_create", json!({"title":"Tools"}), false);
    let input = publication(&table);
    let created = f.rest(&owner.user, "POST", APPS, Some(input.clone()));
    assert_eq!(created.status, 200, "{}", created.text);
    let id = local_id(&created.body);
    let link = format!("{APPS}/{id}");
    let detail = owner.read(&link, "tables_get_app", &json!({"id":id}));
    assert_eq!(detail, created.body);
    assert_eq!(detail["table_id"], table["id"]);
    let list = || owner.read(APPS, "tables_list_apps", &json!({}));
    assert_eq!(
        list()["items"],
        json!([{"id":detail["id"],"name":"Home Inventory","icon":"files"}])
    );
    let removed = f.mcp_call(
        &owner.agent,
        "tables_unpublish_app",
        &json!({"id":id,"idempotency_key":Uuid::now_v7()}),
    );
    assert_eq!(removed.structured(), &detail);
    assert_eq!(list()["items"], json!([]));
    let new = f.mcp_call(&owner.agent, "tables_publish_app", &input);
    let replacement = local_id(new.structured());
    assert_ne!(replacement, id);
    assert_eq!(f.rest(&owner.user, "GET", &link, None).status, 404);
    assert_eq!(
        f.rest(
            &owner.user,
            "DELETE",
            &format!("{APPS}/{replacement}"),
            None
        )
        .body,
        *new.structured()
    );
    assert_eq!(owner.get(table["id"].as_str().unwrap()), table);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn publication_retry_reauthorizes_and_preserves_replacement() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let input = publication(&owner.write("tables_create", json!({"title":"Tools"}), true));
    let create =
        || f.rest_with_idempotency(&owner.user, "POST", APPS, Some(input.clone()), "create-app");
    let first = create();
    assert_eq!(first.status, 200, "{}", first.text);
    let app = first.body;
    let retry = create();
    assert!(retry.idempotency_replayed(), "{}", retry.text);
    assert_eq!(retry.body, app);
    let args = json!({"id":local_id(&app),"idempotency_key":"remove-app"});
    let remove = || f.mcp_call(&owner.agent, "tables_unpublish_app", &args);
    assert_eq!(remove().structured(), &app);
    let created = f.rest(&owner.user, "POST", APPS, Some(input.clone()));
    assert_eq!(created.status, 200, "{}", created.text);
    let replacement = created.body;
    assert_ne!(replacement["id"], app["id"]);
    assert_eq!(create().body, app);
    assert_eq!(remove().structured(), &app);
    assert_eq!(
        owner.read(APPS, "tables_list_apps", &json!({}))["items"][0]["id"],
        replacement["id"]
    );
    let link = format!("{APPS}/{}", local_id(&replacement));
    let delete = || f.rest_with_idempotency(&owner.user, "DELETE", &link, None, "delete-app");
    assert_eq!(delete().body, replacement);
    assert!(delete().idempotency_replayed());
    let mut args = input;
    args["idempotency_key"] = json!("publish-app");
    let publish = || f.mcp_call(&owner.agent, "tables_publish_app", &args);
    let last = publish();
    assert_eq!(publish().structured(), last.structured());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn missing_app_scope_forbids_route_and_hides_tool() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let input = publication(&owner.write("tables_create", json!({"title":"Tools"}), false));
    let user = f.token("user", "core:read tables:read", "/api", f.home);
    let agent = f.token("agent", "core:read tables:read", "/mcp", f.home);
    let rest = f.rest(&user, "POST", APPS, Some(input.clone()));
    assert_eq!(rest.status, 403);
    assert_eq!(rest.problem(), "urn:stube:problem:forbidden");
    let list = f.mcp_list(&agent);
    let tools = list.body["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "tables_list_apps"));
    assert!(!tools.iter().any(|t| t["name"] == "tables_publish_app"));
    let call = f.mcp_call(&agent, "tables_publish_app", &input);
    assert_eq!(call.status, 403);
    assert_eq!(call.problem(), rest.problem());
    assert!(call.headers["www-authenticate"].contains("tables:write"));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn publication_conflict_and_validation_parity() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let input = publication(&owner.write("tables_create", json!({"title":"Tools"}), false));
    let mut invalid = input.clone();
    invalid["icon"] = json!("https://example.invalid/icon");
    for (args, status, problem) in [
        (invalid, 400, "validation"),
        (input.clone(), 409, "conflict"),
    ] {
        if status == 409 {
            assert_eq!(
                f.rest(&owner.user, "POST", APPS, Some(input.clone()))
                    .status,
                200
            );
        }
        let rest = f.rest(&owner.user, "POST", APPS, Some(args.clone()));
        let call = f.mcp_call(&owner.agent, "tables_publish_app", &args);
        assert_eq!(rest.status, status);
        assert_eq!(rest.problem(), format!("urn:stube:problem:{problem}"));
        assert_eq!(call.tool_problem()["status"], status);
        assert_eq!(call.tool_problem()["type"], rest.problem());
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn disabled_or_unreadable_app_is_missing() {
    // The MCP host caches a household's enablement for up to 30 seconds, so the
    // disabled and enabled observations need separate servers.
    let disabled = setup().await;
    let owner = Member::new(&disabled, disabled.account);
    let unknown = Uuid::now_v7().to_string();
    assert_eq!(
        disabled
            .rest(&owner.user, "GET", &format!("{APPS}/{unknown}"), None)
            .status,
        404
    );
    assert_eq!(
        disabled
            .mcp_call(&owner.agent, "tables_list_apps", &json!({}))
            .body["error"]["code"],
        -32602
    );
    disabled.stop().await;

    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let unknown = Uuid::now_v7().to_string();
    let input = publication(&owner.write("tables_create", json!({"title":"Tools"}), false));
    let created = f.rest(&owner.user, "POST", APPS, Some(input.clone()));
    assert_eq!(created.status, 200, "{}", created.text);
    let id = local_id(&created.body);
    let other = f.new_member().await;
    f.approve_account(other).await;
    let member = Member::new(&f, other);
    let hidden = |candidate: &str| {
        let path = format!("{APPS}/{candidate}");
        let mut problems = Vec::new();
        for (verb, action) in [
            ("GET", "tables_get_app"),
            ("DELETE", "tables_unpublish_app"),
        ] {
            let rest = f.rest(&member.user, verb, &path, None);
            let mut args = json!({"id":candidate});
            if action == "tables_unpublish_app" {
                args["idempotency_key"] = json!(Uuid::now_v7());
            }
            let call = f.mcp_call(&member.agent, action, &args);
            assert_eq!(rest.status, 404);
            assert_eq!(rest.problem(), "urn:stube:problem:not-found");
            assert_eq!(call.tool_problem()["status"], 404);
            assert_eq!(call.tool_problem()["type"], rest.problem());
            problems.push((rest.body, call.tool_problem().clone()));
        }
        problems
    };
    assert_eq!(
        member.read(APPS, "tables_list_apps", &json!({}))["items"],
        json!([])
    );
    assert_eq!(hidden(id), hidden(&unknown));
    assert_eq!(
        f.rest(&member.user, "POST", APPS, Some(input.clone()))
            .status,
        404
    );
    assert_eq!(
        f.mcp_call(&member.agent, "tables_publish_app", &input)
            .tool_problem()["status"],
        404
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn same_owner_cannot_open_another_households_publication() {
    let f = setup().await;
    enable(&f).await;
    let owner = Member::new(&f, f.account);
    let input = publication(&owner.write("tables_create", json!({"title":"Tools"}), false));
    let created = f.rest(&owner.user, "POST", APPS, Some(input.clone()));
    assert_eq!(created.status, 200, "{}", created.text);
    let id = local_id(&created.body);
    f.join_other().await;
    f.approve_client_in(f.account, super::parity::CLIENT, f.other)
        .await;
    let mut tx = stube_db::ModuleTxSource::core(f.db().clone())
        .begin(&stube_sdk::TxScope::for_job(f.other, "apps.test"))
        .await
        .unwrap();
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.household_modules (household_id, module_id, enabled) VALUES ($1,'tables',true)"
    ).bind(f.other).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    let other = Member {
        f: &f,
        user: f.token("user", super::SCOPES, "/api", f.other),
        agent: f.token("agent", super::SCOPES, "/mcp", f.other),
    };
    assert_eq!(
        other.read(APPS, "tables_list_apps", &json!({}))["items"],
        json!([])
    );
    let path = format!("{APPS}/{id}");
    for (method, tool) in [
        ("GET", "tables_get_app"),
        ("DELETE", "tables_unpublish_app"),
    ] {
        assert_eq!(f.rest(&other.user, method, &path, None).status, 404);
        let mut args = json!({"id":id});
        if tool == "tables_unpublish_app" {
            args["idempotency_key"] = json!(Uuid::now_v7());
        }
        assert_eq!(
            f.mcp_call(&other.agent, tool, &args).tool_problem()["status"],
            404
        );
    }
    assert_eq!(
        f.rest(&other.user, "POST", APPS, Some(input.clone()))
            .status,
        404
    );
    assert_eq!(
        f.mcp_call(&other.agent, "tables_publish_app", &input)
            .tool_problem()["status"],
        404
    );
    assert_eq!(
        owner.read(&path, "tables_get_app", &json!({"id":id})),
        created.body
    );
    f.stop().await;
}
