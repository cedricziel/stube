//! What nobody but its owner learns about a private task list.
#![cfg(feature = "tasks")]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_sdk::{AccountId, GlobalId, db::sqlx, events::NewEvent};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write tasks:read tasks:write";
const API: &str = "/api/tasks/v1";
const NOT_FOUND: &str = "urn:stube:problem:not-found";

async fn setup() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_tasks::Tasks::default())]).await
}

/// One person with a session and an assistant.
struct Person {
    account: AccountId,
    user: String,
    agent: String,
}

impl Person {
    async fn new(f: &Fixture, account: AccountId) -> Self {
        if account != f.account {
            f.approve_account(account).await;
        }
        let token = |kind, path| f.token_for(account, kind, SCOPES, path);
        Self {
            account,
            user: token("user", "/api"),
            agent: token("agent", "/mcp"),
        }
    }

    fn rest(&self, f: &Fixture, method: &str, path: &str, body: Option<Value>) -> Reply {
        f.rest(&self.user, method, &format!("{API}{path}"), body)
    }

    fn send(&self, f: &Fixture, method: &str, path: &str, body: Value) -> Value {
        let body = (method != "GET" && method != "DELETE").then_some(body);
        let reply = self.rest(f, method, path, body);
        assert!(reply.status < 300, "{method} {path}: {}", reply.text);
        reply.body
    }

    fn tool(&self, f: &Fixture, name: &str, args: &Value) -> Reply {
        let mut args = args.clone();
        if !name.starts_with("list") && args["idempotency_key"].is_null() {
            args["idempotency_key"] = json!(Uuid::now_v7());
        }
        f.mcp_agreed(&self.agent, &format!("tasks_{name}"), &args)
    }

    /// The lists, the same through REST and MCP.
    fn lists(&self, f: &Fixture) -> Vec<Value> {
        let listed = self.send(f, "GET", "/lists", Value::Null);
        let tool = self.tool(f, "list_lists", &json!({}));
        assert_eq!(tool.structured(), &listed, "{}", tool.text);
        listed["items"].as_array().unwrap().clone()
    }

    fn private(&self, f: &Fixture) -> Value {
        let mut own = self.lists(f);
        own.retain(|list| list["kind"] == "private");
        assert_eq!(own.len(), 1);
        own.remove(0)
    }

    /// An item and a weekly task in the private list.
    fn fill(&self, f: &Fixture) -> (Value, Value, Value) {
        let list = self.private(f)["id"].clone();
        let item = json!({"label": "Present", "list_id": list});
        let item = self.send(f, "POST", "/shopping", item);
        let made = self.tool(f, "add_chore", &weekly(self.account, &list));
        assert!(made.structured()["id"].is_string(), "{}", made.text);
        (list, item, made.structured().clone())
    }
}

fn weekly(who: AccountId, list: &Value) -> Value {
    json!({"title": "Practice", "due_on": "2026-12-29", "assignee": who, "list_id": list})
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

async fn set_role(f: &Fixture, account: AccountId, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role=$1 WHERE account_id=$2")
        .bind(role)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// One number from the whole database.
async fn count(f: &Fixture, query: &'static str) -> i64 {
    let pool = f.admin_pool().await;
    let found = sqlx::query_scalar(query).fetch_one(&pool).await.unwrap();
    pool.close().await;
    found
}

#[tokio::test(flavor = "multi_thread")]
async fn private_list_parity() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let before = anna.lists(&f);
    let shape = |list: &Value| {
        ["name", "kind", "legacy", "deletable", "tasks"].map(|key| list[key].clone())
    };
    // An app that knows no private list opens the first one.
    assert_eq!(
        before.iter().map(shape).collect::<Vec<_>>(),
        [
            [
                "Shopping".into(),
                "shared".into(),
                "shopping".into(),
                false.into(),
                0.into()
            ],
            [
                "Chores".into(),
                "shared".into(),
                "chores".into(),
                false.into(),
                0.into()
            ],
            [
                "Private".into(),
                "private".into(),
                Value::Null,
                false.into(),
                0.into()
            ],
        ]
    );
    let (list, item, chore) = anna.fill(&f);
    assert_eq!(anna.private(&f)["tasks"], 2);
    for (path, tool, made) in [
        ("shopping", "list_shopping", &item),
        ("chores", "list_chores", &chore),
    ] {
        let found = anna.send(
            &f,
            "GET",
            &format!("/{path}?list_id={}", text(&list)),
            Value::Null,
        );
        assert_eq!(found["items"], json!([made]));
        let same = anna.tool(&f, tool, &json!({"list_id": list}));
        assert_eq!(same.structured(), &found, "{}", same.text);
    }
    // One page at a time brings the same lists in the same order.
    let (mut paged, mut cursor) = (Vec::new(), String::new());
    loop {
        let page = anna.send(&f, "GET", &format!("/lists?limit=1{cursor}"), Value::Null);
        paged.extend(page["items"].as_array().unwrap().clone());
        let Some(next) = page["next_cursor"].as_str() else {
            break;
        };
        cursor = format!("&cursor={next}");
    }
    assert_eq!(paged, anna.lists(&f));
    // It stays as it is.
    let id = text(&list);
    let name = json!({"name": "Mine", "revision": 0});
    let renamed = anna.rest(&f, "PUT", &format!("/lists/{id}"), Some(name));
    let deleted = anna.rest(&f, "DELETE", &format!("/lists/{id}?revision=0"), None);
    for refused in [renamed, deleted] {
        let problem = "urn:stube:problem:tasks:default-list";
        assert_eq!((refused.status, refused.problem()), (409, problem));
    }
    // Its owner corrects, completes, deletes and brings back tasks as in any list.
    let path = format!("/shopping/{}", text(&item["id"]));
    let seen = |revision: i64| json!({"label": "Ring", "revision": revision});
    assert_eq!(anna.send(&f, "PUT", &path, seen(0))["label"], "Ring");
    let done = json!({"checked": true, "revision": 1});
    anna.send(&f, "PUT", &format!("{path}/checked"), done);
    let cleared = anna.tool(&f, "clear_completed", &json!({"list_id": list}));
    assert_eq!(cleared.structured()["count"], 1, "{}", cleared.text);
    let back = anna.tool(
        &f,
        "undo_delete",
        &json!({"id": cleared.structured()["deletion_id"]}),
    );
    assert_eq!(back.structured()["restored"], 1, "{}", back.text);
    let next = json!({"due_on": "2026-12-29", "take_over": false});
    let path = format!("/chores/{}/complete", text(&chore["id"]));
    assert_eq!(anna.send(&f, "POST", &path, next)["due_on"], "2027-01-05");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn owner_and_admin_find_no_private_task() {
    // Each with a server of its own, because of the limit for tool calls.
    for role in ["owner", "admin", "member"] {
        finds_nothing(role).await;
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one entry for each way that takes an ID"
)]
async fn finds_nothing(role: &str) {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let who = Person::new(&f, f.account).await;
    set_role(&f, who.account, role).await;
    let before = who.lists(&f);
    let (list, item, chore) = anna.fill(&f);
    let gone = anna.send(
        &f,
        "POST",
        "/shopping",
        json!({"label": "Present", "list_id": list}),
    );
    let path = format!("/shopping/{}?revision=0", text(&gone["id"]));
    let deletion = anna.send(&f, "DELETE", &path, Value::Null)["deletion_id"].clone();

    assert_eq!(who.lists(&f), before);
    let own = who.private(&f)["id"].clone();
    assert_ne!(own, list);
    for list in [&own, &before[0]["id"], &before[1]["id"]] {
        for kind in ["shopping", "chores"] {
            let path = format!("/{kind}?list_id={}", text(list));
            assert_eq!(who.send(&f, "GET", &path, Value::Null)["items"], json!([]));
        }
    }
    let edit = json!({"title": "Mine", "due_on": "2026-12-30", "assignee": who.account});
    let with = |more: Value| {
        let mut edit = edit.clone();
        edit.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        edit
    };
    // Every way that takes the ID of something, with this one and with one that nothing has.
    let ways: [(&str, &str, &Value, Value); 11] = [
        (
            "list_shopping",
            "GET /shopping?list_id=ID",
            &list,
            json!({"list_id": 0}),
        ),
        (
            "list_chores",
            "GET /chores?list_id=ID",
            &list,
            json!({"list_id": 0}),
        ),
        (
            "add_item",
            "POST /shopping",
            &list,
            json!({"label": "Mine", "list_id": 0}),
        ),
        (
            "add_chore",
            "POST /chores",
            &list,
            with(json!({"list_id": 0})),
        ),
        (
            "clear_completed",
            "POST /shopping/clear-completed",
            &list,
            json!({"list_id": 0}),
        ),
        (
            "rename_list",
            "PUT /lists/ID",
            &list,
            json!({"id": 0, "name": "Mine", "revision": 0}),
        ),
        (
            "delete_list",
            "DELETE /lists/ID?revision=0",
            &list,
            json!({"id": 0, "revision": 0}),
        ),
        (
            "set_checked",
            "PUT /shopping/ID/checked",
            &item["id"],
            json!({"id": 0, "checked": true, "revision": 0}),
        ),
        (
            "edit_chore",
            "PUT /chores/ID",
            &chore["id"],
            with(json!({"id": 0, "revision": 0})),
        ),
        (
            "delete_chore",
            "DELETE /chores/ID?revision=0",
            &chore["id"],
            json!({"id": 0, "revision": 0}),
        ),
        (
            "undo_delete",
            "POST /deletions/ID/restore",
            &deletion,
            json!({"id": 0}),
        ),
    ];
    for (tool, route, id, args) in ways {
        let ask = |id: &Value| {
            let (method, path) = route.split_once(' ').unwrap();
            let args: Value = serde_json::from_str(
                &args
                    .to_string()
                    .replace("\"id\":0", &format!("\"id\":{id}"))
                    .replace("\"list_id\":0", &format!("\"list_id\":{id}")),
            )
            .unwrap();
            let mut body = args.clone();
            body.as_object_mut().unwrap().remove("id");
            let body = matches!(method, "POST" | "PUT").then_some(body);
            let rest = who.rest(&f, method, &path.replace("ID", text(id)), body);
            assert_eq!((rest.status, rest.problem()), (404, NOT_FOUND), "{route}");
            let called = who.tool(&f, tool, &args);
            assert_eq!(called.tool_problem()["type"], NOT_FOUND, "{}", called.text);
            [rest.body, called.tool_problem().clone()].map(|mut problem| {
                for key in ["instance", "trace_id", "request_id"] {
                    problem.as_object_mut().unwrap().remove(key);
                }
                problem
            })
        };
        assert_eq!(ask(id), ask(&json!(Uuid::now_v7())), "{route}");
    }
    let ids = [
        ("private", &list),
        ("list", &list),
        ("item", &item["id"]),
        ("chore", &chore["id"]),
    ]
    .map(|(kind, id)| format!("stube:tasks:{kind}:{}", text(id)));
    let resolve = "/api/v1/objects/resolve";
    let found = f.rest(&who.user, "POST", resolve, Some(json!({"ids": ids})));
    for secret in ["Present", "Practice"] {
        assert!(!found.text.contains(secret), "{}", found.text);
    }
    assert_eq!(anna.private(&f)["tasks"], 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_keeps_their_private_list_only() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (list, item, _) = anna.fill(&f);
    let milk = anna.send(&f, "POST", "/shopping", json!({"label": "Milk"}));
    let shared = json!({"name": "Trip", "kind": "shared", "idempotency_key": "trip"});
    let trip = anna.tool(&f, "create_list", &shared).structured().clone();
    let add = |body: Value, key: &str| {
        let path = format!("{API}/shopping");
        f.rest_with_idempotency(&anna.user, "POST", &path, Some(body), key)
    };
    let bread = json!({"label": "Bread", "list_id": trip["id"]});
    let cake = json!({"label": "Cake", "list_id": list});
    assert_eq!(add(bread.clone(), "bread").status, 201);
    let first = add(cake.clone(), "cake");
    assert_eq!(first.status, 201);

    set_role(&f, anna.account, "guest").await;
    let lists = anna.lists(&f);
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0]["id"], list);
    let own = format!("/shopping?list_id={}", text(&list));
    let found = anna.send(&f, "GET", &own, Value::Null);
    assert_eq!(found["items"].as_array().unwrap().len(), 2);
    let path = format!("/shopping/{}", text(&item["id"]));
    anna.send(&f, "PUT", &path, json!({"label": "Ring", "revision": 0}));
    let made = anna.tool(&f, "add_chore", &weekly(anna.account, &list));
    let id = made.structured()["id"].clone();
    assert!(id.is_string(), "{}", made.text);
    anna.send(
        &f,
        "DELETE",
        &format!("/chores/{}?revision=0", text(&id)),
        Value::Null,
    );

    let milk = format!("/shopping/{}?revision=0", text(&milk["id"]));
    let trip = format!("/shopping?list_id={}", text(&trip["id"]));
    for (method, path) in [
        ("GET", "/shopping"),
        ("GET", "/chores"),
        ("GET", &trip),
        ("DELETE", &milk),
    ] {
        let denied = anna.rest(&f, method, path, None);
        assert_eq!(
            (denied.status, denied.problem()),
            (404, NOT_FOUND),
            "{path}"
        );
    }
    let denied = anna.rest(&f, "POST", "/lists", Some(json!({"name": "More"})));
    assert_eq!(denied.status, 403, "{}", denied.text);
    // An earlier answer comes again only for a list that they still have.
    let again = add(bread, "bread");
    assert_eq!((again.status, again.problem()), (404, NOT_FOUND));
    assert_eq!(add(cake, "cake").body, first.body);
    let again = anna.tool(&f, "create_list", &shared);
    assert_eq!(again.tool_problem()["status"], 403, "{}", again.text);

    // A guest who never had one gets no list at all.
    let never = Person::new(&f, f.new_member().await).await;
    let pool = f.admin_pool().await;
    sqlx::query("DELETE FROM m_tasks.lists WHERE account_id=$1")
        .bind(never.account)
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    set_role(&f, never.account, "guest").await;
    for path in ["/lists", "/shopping", &own] {
        assert_eq!(never.rest(&f, "GET", path, None).status, 403, "{path}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn weekly_task_in_private_is_mine() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (list, _, chore) = anna.fill(&f);
    let refused = [
        anna.rest(&f, "POST", "/chores", Some(weekly(f.account, &list))),
        anna.rest(
            &f,
            "PUT",
            &format!("/chores/{}", text(&chore["id"])),
            Some(json!({"title": "Practice", "due_on": "2026-12-29",
                "assignee": f.account, "revision": 0})),
        ),
    ];
    for refused in refused {
        let problem = "urn:stube:problem:validation";
        assert_eq!((refused.status, refused.problem()), (400, problem));
        assert_eq!(refused.body["errors"][0]["pointer"], "/assignee");
    }
    let tool = anna.tool(&f, "add_chore", &weekly(f.account, &list));
    assert_eq!(tool.tool_problem()["status"], 400, "{}", tool.text);
    // Taking over is for a task whose person left. Here that is only ever its owner.
    let over = json!({"due_on": "2026-12-29", "take_over": true});
    let path = format!("/chores/{}/complete", text(&chore["id"]));
    assert_eq!(anna.rest(&f, "POST", &path, Some(over.clone())).status, 409);
    let other = Person::new(&f, f.account).await;
    let denied = other.rest(&f, "POST", &path, Some(over));
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    assert_eq!(anna.private(&f)["tasks"], 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retried_task_in_private_is_added_once() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let list = anna.private(&f)["id"].clone();
    let body = json!({"label": "Present", "list_id": list});
    let path = format!("{API}/shopping");
    let add = || f.rest_with_idempotency(&anna.user, "POST", &path, Some(body.clone()), "once");
    let first = add();
    assert_eq!(first.status, 201, "{}", first.text);
    assert_eq!(add().body, first.body);
    let mut args = weekly(anna.account, &list);
    args["idempotency_key"] = json!("weekly");
    let first = anna.tool(&f, "add_chore", &args);
    let again = anna.tool(&f, "add_chore", &args);
    assert_eq!(first.structured(), again.structured());
    assert_eq!(anna.private(&f)["tasks"], 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn private_task_leaves_no_search_document_or_log() {
    const TRACES: &str = "SELECT (SELECT count(*) FROM core.events)
        + (SELECT count(*) FROM core.activities) + (SELECT count(*) FROM core.notifications)
        + (SELECT count(*) FROM core.search_documents) + (SELECT count(*) FROM core.change_log)";
    // A write queues its document in its own transaction, so nothing can be missed here.
    const SEARCH_WORK: &str = "SELECT (SELECT count(*) FROM core.search_pending)
        + (SELECT count(*) FROM core.jobs WHERE kind = 'core.search-index'
           AND state IN ('scheduled', 'pending', 'running'))";
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    // The first read makes Shopping and Chores. A job puts them in the search later.
    anna.lists(&f);
    becomes(&f, "SELECT count(*) FROM core.search_documents", 2).await;
    becomes(&f, SEARCH_WORK, 0).await;
    let before = count(&f, TRACES).await;
    let jobs = "SELECT count(*) FROM core.jobs WHERE payload::text LIKE '%Present%'
                   OR payload::text LIKE '%Practice%'";
    let (_, item, chore) = anna.fill(&f);
    let path = format!("/shopping/{}", text(&item["id"]));
    anna.send(
        &f,
        "PUT",
        &path,
        json!({"label": "Present 2", "revision": 0}),
    );
    let path = format!("/chores/{}?revision=0", text(&chore["id"]));
    let gone = anna.send(&f, "DELETE", &path, Value::Null);
    let path = format!("/deletions/{}/restore", text(&gone["deletion_id"]));
    anna.send(&f, "POST", &path, Value::Null);
    // A private task that reached the search would only be in its queue by now.
    becomes(&f, SEARCH_WORK, 0).await;
    assert_eq!(count(&f, TRACES).await, before);
    assert_eq!(count(&f, jobs).await, 0);
    f.stop().await;
}

async fn publish(f: &Fixture, type_: &str, account: AccountId) {
    let subject = GlobalId::from_parts("core", "account", account.uuid()).unwrap();
    let data = json!({"account": subject.to_string()}).to_string();
    let mut tx = f.db().instance_tx().await.unwrap();
    let event = NewEvent::new(format!("dev.stube.core.{type_}"), subject, data);
    stube_jobs::events::publish_instance(&mut tx, f.home, event)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Waits until the query answers with the number.
async fn becomes(f: &Fixture, query: &'static str, wanted: i64) {
    for _ in 0..200 {
        if count(f, query).await == wanted {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(count(f, query).await, wanted, "{query}");
}

const LEFT: &str = "SELECT count(*) FROM m_tasks.lists WHERE left_at IS NOT NULL";
const TASKS: &str = "SELECT (SELECT count(*) FROM m_tasks.shopping_items)
    + (SELECT count(*) FROM m_tasks.chores)";

#[tokio::test(flavor = "multi_thread")]
async fn returning_member_finds_their_tasks() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    let (list, item, chore) = anna.fill(&f);
    f.leave_home(anna.account).await;
    publish(&f, "membership.removed", anna.account).await;
    becomes(&f, LEFT, 1).await;
    let own = format!("/shopping?list_id={}", text(&list));
    let denied = anna.rest(&f, "GET", &own, None);
    assert!(matches!(denied.status, 401 | 403), "{}", denied.text);
    assert_eq!(owner.rest(&f, "GET", &own, None).status, 404);

    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id,account_id,role,created_at)
         VALUES ($1,$2,'member',now())",
    )
    .bind(f.home)
    .bind(anna.account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    publish(&f, "membership.created", anna.account).await;
    becomes(&f, LEFT, 0).await;
    assert_eq!(anna.private(&f)["id"], list);
    let items = anna.send(&f, "GET", &own, Value::Null);
    assert_eq!(items["items"], json!([item]));
    let weekly = anna.send(&f, "GET", &own.replace("shopping", "chores"), Value::Null);
    assert_eq!(weekly["items"], json!([chore]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deleted_account_leaves_no_private_task() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    anna.fill(&f);
    anna.send(&f, "POST", "/shopping", json!({"label": "Milk"}));
    f.leave_home(anna.account).await;
    publish(&f, "account.deleted", anna.account).await;
    becomes(&f, TASKS, 1).await;
    f.stop().await;
}
