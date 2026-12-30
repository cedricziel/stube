//! Shopping through the authenticated server and MCP host.
#![cfg(feature = "tasks")]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::Fixture;
use serde_json::{Value, json};
use stube_sdk::db::sqlx;

const SCOPES: &str = "core:read core:write tasks:read tasks:write";
const SHOPPING: &str = "/api/tasks/v1/shopping";

async fn setup() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_tasks::Tasks::default())]).await
}

#[tokio::test(flavor = "multi_thread")]
async fn shopping_list_add_parity() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let milk = f.rest(&user, "POST", SHOPPING, Some(json!({"label":" Milk "})));
    assert_eq!(milk.status, 201, "{}", milk.text);
    assert_eq!(milk.body["label"], "Milk");
    let bread = f.mcp_call(&agent, "tasks_add_item", &json!({"label":"Bread"}));
    assert_eq!(bread.structured()["label"], "Bread", "{}", bread.text);
    let list = f.mcp_call(&agent, "tasks_list_shopping", &json!({}));
    let second = f.other_member_token(SCOPES, "/api").await;
    let page = f.rest(&second, "GET", SHOPPING, None);
    assert_eq!(page.body["items"], json!([milk.body, bread.structured()]));
    assert_eq!(list.structured(), &page.body);
    let blank = json!({"label":" "});
    let error = f.rest(&user, "POST", SHOPPING, Some(blank.clone()));
    assert_eq!(error.status, 400);
    assert_eq!(error.problem(), "urn:stube:problem:validation");
    let error = f.mcp_call(&agent, "tasks_add_item", &blank);
    assert_eq!(error.tool_problem()["status"], 400);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retry_add_once() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let add = || {
        f.rest_with_idempotency(
            &user,
            "POST",
            SHOPPING,
            Some(json!({"label":"Milk"})),
            "rest-milk",
        )
    };
    let first = add();
    assert_eq!(first.status, 201);
    let retry = add();
    assert!(retry.idempotency_replayed());
    assert_eq!(first.body, retry.body);
    let tool = || {
        f.mcp_call(
            &agent,
            "tasks_add_item",
            &json!({"label":"Bread","idempotency_key":"tool-bread"}),
        )
    };
    let bread = tool();
    assert_eq!(bread.structured()["label"], "Bread");
    assert_eq!(tool().structured(), bread.structured());
    assert_eq!(
        f.rest(&user, "GET", SHOPPING, None).body["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn revoked_replay_denied() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let rest = || {
        f.rest_with_idempotency(
            &user,
            "POST",
            SHOPPING,
            Some(json!({"label":"Milk"})),
            "rest-milk",
        )
    };
    let tool = || {
        f.mcp_call(
            &agent,
            "tasks_add_item",
            &json!({"label":"Bread","idempotency_key":"tool-bread"}),
        )
    };
    assert_eq!(rest().status, 201);
    assert_eq!(tool().structured()["label"], "Bread");
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Only the private list is left to a guest, and no other can be made.
    let left = f.rest(&user, "GET", LISTS, None).body;
    assert_eq!(left["items"].as_array().unwrap().len(), 1);
    assert_eq!(left["items"][0]["kind"], "private");
    let listed = f.mcp_call(&agent, "tasks_list_lists", &json!({}));
    assert_eq!(listed.structured(), &left);
    let gone = (404, "urn:stube:problem:not-found");
    let forbidden = (403, "urn:stube:problem:forbidden");
    for (reply, expected) in [
        (rest(), gone),
        (f.rest(&user, "GET", SHOPPING, None), gone),
        (
            f.rest(&user, "POST", LISTS, Some(json!({"name":"Trip"}))),
            forbidden,
        ),
        (
            f.rest(
                &user,
                "PUT",
                &format!("{LISTS}/{}", uuid::Uuid::now_v7()),
                Some(json!({"name":"Trip","revision":0})),
            ),
            gone,
        ),
    ] {
        assert_eq!((reply.status, reply.problem()), expected);
        assert!(!reply.idempotency_replayed());
    }
    for (reply, (status, problem)) in [
        (tool(), gone),
        (
            f.mcp_call(
                &agent,
                "tasks_create_list",
                &json!({"name":"Trip","kind":"shared"}),
            ),
            forbidden,
        ),
        (
            f.mcp_call(
                &agent,
                "tasks_rename_list",
                &json!({"id":uuid::Uuid::now_v7(),"name":"Trip","revision":0}),
            ),
            gone,
        ),
        (f.mcp_call(&agent, "tasks_list_shopping", &json!({})), gone),
    ] {
        assert_eq!(reply.tool_problem()["status"], status, "{}", reply.text);
        assert_eq!(reply.tool_problem()["type"], problem);
    }
    f.stop().await;
}

fn milk(f: &Fixture, user: &str) -> String {
    f.rest(user, "POST", SHOPPING, Some(json!({"label":"Milk"})))
        .body["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn check_and_correct_parity() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let id = milk(&f, &user);
    let second = f.other_member_token(SCOPES, "/api").await;
    let path = format!("{SHOPPING}/{id}/checked");
    let checked = f.rest(
        &second,
        "PUT",
        &path,
        Some(json!({"checked":true,"revision":0})),
    );
    assert_eq!(checked.status, 200, "{}", checked.text);
    assert_eq!(checked.body["revision"], 1);
    assert_eq!(checked.body["checked"], true);
    assert_eq!(
        f.mcp_call(&agent, "tasks_list_shopping", &json!({}))
            .structured()["items"][0],
        checked.body
    );
    let corrected = f.mcp_call(
        &agent,
        "tasks_set_checked",
        &json!({"id":id,"checked":false,"revision":1}),
    );
    assert_eq!(corrected.structured()["revision"], 2, "{}", corrected.text);
    assert_eq!(corrected.structured()["checked"], false);
    assert_eq!(
        f.rest(&second, "GET", SHOPPING, None).body["items"][0],
        *corrected.structured()
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_and_foreign_update_denied() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let id = milk(&f, &user);
    let path = format!("{SHOPPING}/{id}/checked");
    let change = |token: &str| {
        f.rest(
            token,
            "PUT",
            &path,
            Some(json!({"checked":true,"revision":0})),
        )
    };
    f.join_other().await;
    let missing = change(&f.token("user", SCOPES, "/api", f.other));
    assert_eq!(missing.status, 404);
    assert_eq!(missing.problem(), "urn:stube:problem:not-found");
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(change(&user).status, 404);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let denied = f.mcp_call(
        &agent,
        "tasks_set_checked",
        &json!({"id":id,"checked":true,"revision":0}),
    );
    assert_eq!(denied.tool_problem()["status"], 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retry_check_preserves_correction() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let id = milk(&f, &user);
    let path = format!("{SHOPPING}/{id}/checked");
    let check = || {
        f.rest_with_idempotency(
            &user,
            "PUT",
            &path,
            Some(json!({"checked":true,"revision":0})),
            "bought",
        )
    };
    let correct = || {
        f.mcp_call(
            &agent,
            "tasks_set_checked",
            &json!({"id":id,"checked":false,"revision":1,"idempotency_key":"undo"}),
        )
    };
    let first = check();
    assert_eq!(first.status, 200);
    let undo = correct();
    assert_eq!(undo.structured()["revision"], 2);
    let replay = check();
    assert!(replay.idempotency_replayed());
    assert_eq!(replay.body, first.body);
    assert_eq!(correct().structured(), undo.structured());
    assert_eq!(
        f.rest(&user, "GET", SHOPPING, None).body["items"][0],
        *undo.structured()
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stale_check_conflicts() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let id = milk(&f, &user);
    let path = format!("{SHOPPING}/{id}/checked");
    let set = |checked| {
        f.rest(
            &user,
            "PUT",
            &path,
            Some(json!({"checked":checked,"revision":0})),
        )
    };
    assert_eq!(set(false).body["revision"], 0);
    assert_eq!(set(true).body["revision"], 1);
    let stale = set(false);
    assert_eq!(stale.status, 409);
    assert_eq!(stale.problem(), "urn:stube:problem:conflict");
    let stale = f.mcp_call(
        &agent,
        "tasks_set_checked",
        &json!({"id":id,"checked":false,"revision":0}),
    );
    assert_eq!(stale.tool_problem()["status"], 409);
    f.stop().await;
}

const CHORES: &str = "/api/tasks/v1/chores";

fn bins(f: &Fixture) -> Value {
    json!({"title":"Bins","due_on":"2026-12-29","assignee":f.account})
}

#[tokio::test(flavor = "multi_thread")]
async fn add_and_list_chores_parity() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let first = f.rest(&user, "POST", CHORES, Some(bins(&f)));
    assert_eq!(first.status, 201, "{}", first.text);
    assert_eq!(first.body["assignee"], bins(&f)["assignee"]);
    let other = f.other_member_token(SCOPES, "/api").await;
    let list = f.rest(&other, "GET", CHORES, None);
    assert_eq!(list.body["items"], json!([first.body]));
    assert_eq!(
        f.mcp_call(&agent, "tasks_list_chores", &json!({}))
            .structured(),
        &list.body
    );
    for bad in [
        json!({"due_on":"2026-02-29"}),
        json!({"assignee":stube_sdk::AccountId::new()}),
    ] {
        let mut input = bins(&f);
        input
            .as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        assert_eq!(
            f.rest(&user, "POST", CHORES, Some(input.clone())).status,
            400
        );
        assert_eq!(
            f.mcp_call(&agent, "tasks_add_chore", &input).tool_problem()["status"],
            400
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retry_chore_creation_once() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let rest = || f.rest_with_idempotency(&user, "POST", CHORES, Some(bins(&f)), "rest-bins");
    let mut args = bins(&f);
    args["idempotency_key"] = json!("tool-bins");
    let tool = || f.mcp_call(&agent, "tasks_add_chore", &args);
    let first = rest();
    assert_eq!(first.status, 201);
    assert_eq!(first.body, rest().body);
    let second = tool();
    assert_eq!(second.structured()["title"], "Bins");
    assert_eq!(second.structured(), tool().structured());
    assert_eq!(
        f.rest(&user, "GET", CHORES, None).body["items"],
        json!([first.body, second.structured()])
    );
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rest().status, 404);
    assert_eq!(tool().tool_problem()["status"], 404);
    assert_eq!(f.rest(&user, "GET", CHORES, None).status, 404);
    assert_eq!(
        f.mcp_call(&agent, "tasks_list_chores", &json!({}))
            .tool_problem()["status"],
        404
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn completion_parity_and_retry() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let sam = f.new_member().await;
    let second = f.token_for(sam, "user", SCOPES, "/api");
    let mut assignment = bins(&f);
    assignment["assignee"] = json!(sam);
    let first = f.rest(&user, "POST", CHORES, Some(assignment));
    let id = first.body["id"].as_str().unwrap();
    let path = format!("{CHORES}/{id}/complete");
    let body = json!({"due_on":"2026-12-29","take_over":false});
    let done = || f.rest_with_idempotency(&second, "POST", &path, Some(body.clone()), "first-week");
    let jan = done();
    assert_eq!(jan.status, 200, "{}", jan.text);
    assert_eq!(jan.body["due_on"], "2027-01-05");
    assert_eq!(jan.body["assignee"], json!(sam));
    assert_eq!(
        &jan.body,
        &f.mcp_call(&agent, "tasks_list_chores", &json!({}))
            .structured()["items"][0]
    );
    assert_eq!(f.rest(&user, "POST", &path, Some(body.clone())).status, 409);
    let tool = || {
        f.mcp_call(&agent,"tasks_complete_chore",&json!({"id":id,"due_on":"2027-01-05","take_over":false,"idempotency_key":"second-week"}))
    };
    let next = tool();
    assert_eq!(next.structured()["due_on"], "2027-01-12", "{}", next.text);
    assert_eq!(tool().structured(), next.structured());
    assert_eq!(done().body, jan.body);
    assert_eq!(
        &f.rest(&user, "GET", CHORES, None).body["items"][0],
        next.structured()
    );
    f.join_other().await;
    assert_eq!(
        f.rest(
            &f.token("user", SCOPES, "/api", f.other),
            "POST",
            &path,
            Some(body.clone())
        )
        .status,
        404
    );
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id IN ($2,$3)",
    )
    .bind(f.home)
    .bind(f.account)
    .bind(sam)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(done().status, 404);
    assert_eq!(tool().tool_problem()["status"], 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revision_from_before_a_restore_conflicts() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let path = format!("{SHOPPING}/{}/checked", milk(&f, &user));
    let set = |checked, revision: i64| {
        let body = json!({"checked": checked, "revision": revision});
        f.rest(&user, "PUT", &path, Some(body))
    };
    assert_eq!(set(true, 0).body["revision"], 1);

    // The restore: the item is back at the backup, and the floor is raised.
    let admin = sqlx::PgPool::connect(f.admin_url()).await.unwrap();
    let mut admin = admin.acquire().await.unwrap();
    sqlx::query("UPDATE m_tasks.shopping_items SET checked = false, revision = 0")
        .execute(&mut *admin)
        .await
        .unwrap();
    stube_db::versions::record_floor(&mut admin).await.unwrap();
    stube_db::versions::raise_floor(f.db()).await.unwrap();

    assert_eq!(set(true, 0).status, 200);
    assert_eq!(set(false, 1).status, 409);
    f.stop().await;
}

const LISTS: &str = "/api/tasks/v1/lists";

#[tokio::test(flavor = "multi_thread")]
async fn shared_task_lists() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let create = || {
        f.rest_with_idempotency(
            &user,
            "POST",
            LISTS,
            Some(json!({"name":" Trip "})),
            "trip-list",
        )
    };
    let trip = create();
    assert_eq!(trip.body["name"], "Trip", "{}", trip.text);
    assert_eq!(create().body, trip.body);
    let id = trip.body["id"].as_str().unwrap();
    let rename = || {
        f.mcp_call(
            &agent,
            "tasks_rename_list",
            &json!({"id":id,"name":"Camp","revision":0,"idempotency_key":"camp-list"}),
        )
    };
    let camp = rename();
    assert_eq!(camp.structured()["revision"], 1, "{}", camp.text);
    assert_eq!(rename().structured(), camp.structured());
    assert_eq!(
        f.rest(
            &user,
            "PUT",
            &format!("{LISTS}/{id}"),
            Some(json!({"name":"Old","revision":0}))
        )
        .status,
        409
    );
    let second = f.other_member_token(SCOPES, "/api").await;
    let page = f.rest(&second, "GET", LISTS, None);
    // Both see the same lists of the household, and each a private one of their own.
    let shared = |body: &Value| {
        let mut lists = body["items"].as_array().unwrap().clone();
        lists.retain(|list| list["kind"] == "shared");
        lists
    };
    let listed = f.mcp_call(&agent, "tasks_list_lists", &json!({}));
    assert_eq!(shared(listed.structured()), shared(&page.body));
    assert!(
        page.body["items"]
            .as_array()
            .unwrap()
            .contains(camp.structured())
    );
    assert_eq!(
        f.rest(&user, "POST", LISTS, Some(json!({"name":"x".repeat(81)})))
            .status,
        400
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mixed_lists_keep_legacy_defaults() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let second = f.other_member_token(SCOPES, "/api").await;
    let old = milk(&f, &user);
    let defaults = f.rest(&user, "GET", LISTS, None);
    assert_eq!(defaults.status, 200, "{}", defaults.text);
    let shopping = defaults.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["legacy"] == "shopping")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let created = f.mcp_call(
        &agent,
        "tasks_create_list",
        &json!({"name":"Trip","kind":"shared"}),
    );
    let id = created.structured()["id"].as_str().unwrap();
    let rename = || {
        f.rest_with_idempotency(
            &user,
            "PUT",
            &format!("{LISTS}/{shopping}"),
            Some(json!({"name":"Groceries","revision":0})),
            "rename-shopping",
        )
    };
    assert_eq!(rename().body["legacy"], "shopping");
    assert!(rename().idempotency_replayed());
    let mut weekly = bins(&f);
    weekly["list_id"] = json!(id);
    assert_eq!(f.rest(&user, "POST", CHORES, Some(weekly)).status, 201);
    let item = f.mcp_call(
        &agent,
        "tasks_add_item",
        &json!({"label":"Tent","list_id":id}),
    );
    assert_eq!(item.structured()["label"], "Tent");
    for (path, tool) in [
        (SHOPPING, "tasks_list_shopping"),
        (CHORES, "tasks_list_chores"),
    ] {
        let list = f.rest(&second, "GET", &format!("{path}?list_id={id}"), None);
        assert_eq!(list.body["items"].as_array().unwrap().len(), 1);
        assert_eq!(
            f.mcp_call(&agent, tool, &json!({"list_id":id}))
                .structured(),
            &list.body
        );
    }
    assert_eq!(f.rest(&user, "GET", CHORES, None).body["items"], json!([]));
    assert_eq!(
        f.rest(
            &user,
            "GET",
            &format!("{SHOPPING}?list_id={shopping}"),
            None
        )
        .body["items"][0]["id"],
        old
    );
    let foreign = uuid::Uuid::now_v7();
    for reply in [
        f.rest(&user, "GET", &format!("{SHOPPING}?list_id={foreign}"), None),
        f.rest(
            &user,
            "POST",
            SHOPPING,
            Some(json!({"label":"Book","list_id":foreign})),
        ),
    ] {
        assert_eq!(reply.status, 404);
        assert_eq!(reply.problem(), "urn:stube:problem:not-found");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn list_input_parity() {
    let f = setup().await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let name = "ü".repeat(80);
    let padded = json!({"name":format!(" {name} "),"kind":"shared"});
    assert_eq!(
        f.rest(&user, "POST", LISTS, Some(padded.clone())).body["name"],
        name
    );
    assert_eq!(
        f.mcp_call(&agent, "tasks_create_list", &padded)
            .structured()["name"],
        name
    );
    for (path, tool, mut body) in [
        (SHOPPING, "tasks_add_item", json!({"label":"Milk"})),
        (CHORES, "tasks_add_chore", bins(&f)),
    ] {
        body["list_id"] = json!(null);
        let invalid = f.rest(&user, "POST", path, Some(body.clone()));
        assert_eq!(invalid.status, 400, "{}", invalid.text);
        let rejected = f.mcp_call(&agent, tool, &body);
        assert_eq!(rejected.tool_problem()["status"], 400, "{}", rejected.text);
        assert_eq!(f.rest(&user, "GET", path, None).body["items"], json!([]));
    }
    f.stop().await;
}
