//! Moving a task to another list, through the authenticated server and MCP host.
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
use stube_sdk::{AccountId, db::sqlx};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write tasks:read tasks:write";
const API: &str = "/api/tasks/v1";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const CONFLICT: &str = "urn:stube:problem:conflict";

async fn setup() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_tasks::Tasks::default())]).await
}

struct Person {
    account: AccountId,
    user: String,
    agent: String,
    /// Shopping, Chores and Private.
    lists: [Value; 3],
}

impl Person {
    async fn new(f: &Fixture, account: AccountId) -> Self {
        if account != f.account {
            f.approve_account(account).await;
        }
        let token = |kind, path| f.token_for(account, kind, SCOPES, path);
        let (user, agent) = (token("user", "/api"), token("agent", "/mcp"));
        let found = f.rest(&user, "GET", &format!("{API}/lists"), None);
        let lists = ["Shopping", "Chores", "Private"].map(|name| {
            let mut lists = found.body["items"].as_array().unwrap().iter();
            lists.find(|list| list["name"] == name).unwrap()["id"].clone()
        });
        Self {
            account,
            user,
            agent,
            lists,
        }
    }

    fn rest(&self, f: &Fixture, method: &str, path: &str, body: Value) -> Reply {
        let body = (method != "GET" && method != "DELETE").then_some(body);
        f.rest(&self.user, method, &format!("{API}{path}"), body)
    }

    fn send(&self, f: &Fixture, method: &str, path: &str, body: Value) -> Value {
        let reply = self.rest(f, method, path, body);
        assert!(reply.status < 300, "{method} {path}: {}", reply.text);
        reply.body
    }

    fn item(&self, f: &Fixture, label: &str, list: &Value) -> Value {
        self.send(
            f,
            "POST",
            "/shopping",
            json!({"label": label, "list_id": list}),
        )
    }

    fn chore(&self, f: &Fixture, title: &str, who: AccountId, list: &Value) -> Value {
        let chore =
            json!({"title": title, "due_on": "2027-01-05", "assignee": who, "list_id": list});
        self.send(f, "POST", "/chores", chore)
    }

    /// What this person finds in a list, one-time tasks first.
    fn found(&self, f: &Fixture, list: &Value) -> Vec<Value> {
        ["shopping", "chores"]
            .iter()
            .flat_map(|kind| {
                let path = format!("/{kind}?list_id={}", text(list));
                let page = self.send(f, "GET", &path, Value::Null);
                page["items"].as_array().unwrap().clone()
            })
            .collect()
    }

    fn asked(&self, f: &Fixture, name: &str, args: &Value) -> Reply {
        let name = format!("tasks_{name}");
        f.mcp_call_as(&self.agent, &name, args, &json!({"elicitation": {}}))
    }

    /// Calls a tool and answers its question.
    fn answered(&self, f: &Fixture, name: &str, args: &Value, answer: &Value) -> Reply {
        let asked = self.asked(f, name, args);
        let state = &asked.body["result"]["requestState"];
        if state.is_null() {
            return asked;
        }
        let params = json!({"arguments": args, "requestState": state,
                            "inputResponses": {"confirm": answer}});
        let name = format!("tasks_{name}");
        f.mcp_call_params(&self.agent, &name, params, &json!({"elicitation": {}}))
    }

    fn tool(&self, f: &Fixture, name: &str, args: &Value) -> Reply {
        self.answered(f, name, args, &yes())
    }

    fn hits(&self, f: &Fixture, query: &str) -> Vec<Value> {
        let path = format!("/api/v1/search?mode=lexical&query={query}");
        let found = f.rest(&self.user, "GET", &path, None);
        assert_eq!(found.status, 200, "{}", found.text);
        found.body["items"].as_array().unwrap().clone()
    }
}

fn yes() -> Value {
    json!({"action": "accept", "content": {"confirm": true}})
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// The arguments of a move, with a key of its own.
fn args(task: &Value, list: &Value) -> Value {
    json!({"id": task["id"], "list_id": list, "revision": task["revision"],
        "idempotency_key": Uuid::now_v7()})
}

fn body(task: &Value, list: &Value) -> Value {
    json!({"list_id": list, "revision": task["revision"]})
}

/// Waits until search has indexed what was written.
async fn finds(f: &Fixture, who: &Person, query: &str, many: usize) {
    for _ in 0..400 {
        if who.hits(f, query).len() == many {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(who.hits(f, query).len(), many, "{query}");
}

#[tokio::test(flavor = "multi_thread")]
async fn move_task_parity() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shopping, chores, own] = &anna.lists;
    let same = |moved: &Value, before: &Value| {
        assert_ne!(moved["id"], before["id"]);
        for (key, value) in before.as_object().unwrap() {
            if !["id", "revision"].contains(&key.as_str()) {
                assert_eq!(moved[key], *value, "{key}");
            }
        }
    };
    for by_tool in [false, true] {
        let go = |kind: &str, task: &Value, list: &Value| {
            if by_tool {
                let name = if kind == "shopping" {
                    "move_item"
                } else {
                    "move_chore"
                };
                anna.tool(&f, name, &args(task, list)).structured().clone()
            } else {
                let path = format!("/{kind}/{}/move", text(&task["id"]));
                anna.send(&f, "POST", &path, body(task, list))
            }
        };
        // A completed task stays completed.
        let item = anna.item(&f, "Present", shopping);
        let done = format!("/shopping/{}/checked", text(&item["id"]));
        let item = anna.send(&f, "PUT", &done, json!({"checked": true, "revision": 0}));
        let hidden = go("shopping", &item, own);
        same(&hidden, &item);
        assert_eq!(hidden["checked"], true);
        assert_eq!(anna.found(&f, own), std::slice::from_ref(&hidden));
        assert_eq!(anna.found(&f, shopping), [Value::Null; 0]);
        // Also to a list that was made for the other kind of task, and back.
        let shown = go("shopping", &hidden, chores);
        same(&shown, &hidden);
        assert_eq!(anna.found(&f, chores), std::slice::from_ref(&shown));
        let back = go("shopping", &shown, shopping);
        assert_eq!(anna.found(&f, shopping), std::slice::from_ref(&back));

        let chore = anna.chore(&f, "Practice", anna.account, chores);
        let hidden = go("chores", &chore, own);
        same(&hidden, &chore);
        assert_eq!(anna.found(&f, own), std::slice::from_ref(&hidden));
        assert_eq!(anna.found(&f, chores), [Value::Null; 0]);
        // It can be used at once, with the revision of the answer.
        for (kind, task) in [("shopping", &back), ("chores", &hidden)] {
            let path = format!(
                "/{kind}/{}?revision={}",
                text(&task["id"]),
                task["revision"]
            );
            anna.send(&f, "DELETE", &path, Value::Null);
        }
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moved_task_has_no_old_id() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    let [shopping, chores, own] = &anna.lists;
    let item = anna.item(&f, "Present", shopping);
    // Someone else deleted it and brought it back, so they hold the ID of that deletion.
    let path = format!("/shopping/{}?revision=0", text(&item["id"]));
    let gone = owner.send(&f, "DELETE", &path, Value::Null);
    let undo = format!("/deletions/{}/restore", text(&gone["deletion_id"]));
    owner.send(&f, "POST", &undo, Value::Null);
    let item = anna.found(&f, shopping).remove(0);
    let chore = anna.chore(&f, "Practice", anna.account, chores);
    for (kind, task) in [("shopping", &item), ("chores", &chore)] {
        let path = format!("/{kind}/{}/move", text(&task["id"]));
        let moved = anna.send(&f, "POST", &path, body(task, own));
        for (who, id) in [
            (&anna, &task["id"]),
            (&owner, &task["id"]),
            (&owner, &moved["id"]),
        ] {
            let path = format!("/{kind}/{}", text(id));
            for (method, path) in [
                ("DELETE", format!("{path}?revision={}", moved["revision"])),
                ("POST", format!("{path}/move")),
            ] {
                let answer = who.rest(&f, method, &path, body(&moved, shopping));
                assert_eq!((answer.status, answer.problem()), (404, NOT_FOUND));
            }
        }
        let global = |id: &Value| {
            let name = if kind == "shopping" { "item" } else { "chore" };
            format!("stube:tasks:{name}:{}", text(id))
        };
        let ids = json!({"ids": [global(&task["id"]), global(&moved["id"])]});
        for who in [&owner, &anna] {
            let found = f.rest(
                &who.user,
                "POST",
                "/api/v1/objects/resolve",
                Some(ids.clone()),
            );
            for secret in ["Present", "Practice"] {
                assert!(!found.text.contains(secret), "{}", found.text);
            }
        }
    }
    let answer = owner.rest(&f, "POST", &undo, Value::Null);
    assert_eq!((answer.status, answer.problem()), (404, NOT_FOUND));
    assert_eq!(anna.found(&f, own).len(), 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn move_into_a_foreign_list_is_not_found() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    let [shopping, chores, own] = &owner.lists;
    let item = owner.item(&f, "Milk", shopping);
    let chore = owner.chore(&f, "Bins", f.account, chores);
    let secret = owner.item(&f, "Present", own);
    let [foreign, unknown] = [&anna.lists[2], &json!(Uuid::now_v7())];
    let nothing = json!({"id": Uuid::now_v7(), "revision": 0});
    let refused = |who: &Person, kind: &str, task: &Value, list: &Value| {
        let name = if kind == "shopping" {
            "move_item"
        } else {
            "move_chore"
        };
        let path = format!("/{kind}/{}/move", text(&task["id"]));
        let rest = who.rest(&f, "POST", &path, body(task, list));
        assert_eq!((rest.status, rest.problem()), (404, NOT_FOUND), "{path}");
        let asked = who.asked(&f, name, &args(task, list));
        let asked = asked.body["result"]["inputRequests"]["confirm"]["params"]["message"].clone();
        let tool = who.tool(&f, name, &args(task, list));
        assert_eq!(tool.tool_problem()["type"], NOT_FOUND, "{}", tool.text);
        [rest.body, tool.tool_problem().clone(), asked].map(|mut answer| {
            if let Some(problem) = answer.as_object_mut() {
                for key in ["instance", "trace_id", "request_id"] {
                    problem.remove(key);
                }
            }
            answer
        })
    };
    // Someone else's list or task gives the answer, and the question, of one that nothing has.
    for (kind, task) in [("shopping", &item), ("chores", &chore)] {
        let answer = refused(&owner, kind, task, foreign);
        assert_eq!(answer, refused(&owner, kind, task, unknown));
    }
    let answer = refused(&anna, "shopping", &secret, shopping);
    assert_eq!(answer, refused(&anna, "shopping", &nothing, shopping));
    // The wrong kind of task is as unknown.
    refused(&owner, "chores", &item, own);
    assert_eq!(owner.found(&f, shopping), std::slice::from_ref(&item));
    assert_eq!(owner.found(&f, chores), [chore]);
    assert_eq!(anna.found(&f, foreign), [Value::Null; 0]);

    // Nor does anything move with an old revision, or into the list where it is.
    let path = format!("/shopping/{}/move", text(&item["id"]));
    let old = owner.rest(&f, "POST", &path, json!({"list_id": own, "revision": 7}));
    assert_eq!((old.status, old.problem()), (409, CONFLICT));
    let same = owner.rest(&f, "POST", &path, body(&item, shopping));
    assert_eq!(same.status, 400, "{}", same.text);
    assert_eq!(same.body["errors"][0]["pointer"], "/list_id");

    // A guest reaches only their own list.
    let mine = anna.item(&f, "Ring", foreign);
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE account_id=$1")
        .bind(anna.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for (task, list) in [(&mine, shopping), (&item, foreign)] {
        let path = format!("/shopping/{}/move", text(&task["id"]));
        let denied = anna.rest(&f, "POST", &path, body(task, list));
        assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retried_move_makes_one_task() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shopping, _, own] = &anna.lists;
    let item = anna.item(&f, "Present", own);
    let path = format!("{API}/shopping/{}/move", text(&item["id"]));
    let go = || {
        let body = Some(body(&item, shopping));
        f.rest_with_idempotency(&anna.user, "POST", &path, body, "move")
    };
    let first = go();
    assert_eq!(first.status, 200, "{}", first.text);
    assert_eq!(go().body, first.body);
    let back = args(&first.body, own);
    let moved = anna.tool(&f, "move_item", &back);
    let again = anna.tool(&f, "move_item", &back);
    assert_eq!(moved.structured(), again.structured());
    assert_eq!(anna.found(&f, own), [moved.structured().clone()]);
    assert_eq!(anna.found(&f, shopping), [Value::Null; 0]);

    // The answer of the first move is about a list that a guest has no more.
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE account_id=$1")
        .bind(anna.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let lost = go();
    assert_eq!((lost.status, lost.problem()), (404, NOT_FOUND));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn weekly_task_goes_to_who_moves_it() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [_, chores, own] = &anna.lists;
    let bins = anna.chore(&f, "Bins", f.account, chores);
    let asked = anna.asked(&f, "move_chore", &args(&bins, own));
    let question = "To Private, seen only by you, and it becomes yours: Bins";
    assert!(asked.text.contains(question), "{}", asked.text);
    let path = |task: &Value| format!("/chores/{}/move", text(&task["id"]));
    let moved = anna.send(&f, "POST", &path(&bins), body(&bins, own));
    assert_eq!(moved["assignee"], json!(anna.account));
    assert_eq!(moved["due_on"], bins["due_on"]);
    // Between lists of the household everyone keeps their tasks.
    let trip = anna.send(&f, "POST", "/lists", json!({"name": "Trip"}));
    let bins = anna.chore(&f, "Plants", f.account, chores);
    let moved = anna.send(&f, "POST", &path(&bins), body(&bins, &trip["id"]));
    assert_eq!(moved["assignee"], json!(f.account));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moved_task_leaves_search() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    let [shopping, chores, own] = &anna.lists;
    let item = anna.item(&f, "Bracelet", shopping);
    let chore = anna.chore(&f, "Saxophone", anna.account, chores);
    finds(&f, &owner, "Bracelet", 1).await;
    finds(&f, &owner, "Saxophone", 1).await;
    let mut hidden = Vec::new();
    for (kind, task, word) in [
        ("shopping", &item, "Bracelet"),
        ("chores", &chore, "Saxophone"),
    ] {
        let path = format!("/{kind}/{}/move", text(&task["id"]));
        hidden.push(anna.send(&f, "POST", &path, body(task, own)));
        // At once, not only when the indexing job has run.
        for who in [&owner, &anna] {
            assert_eq!(who.hits(&f, word), [Value::Null; 0], "{word}");
        }
    }
    // Then the text itself is gone, and nothing is left that names the task in Private.
    let pool = f.admin_pool().await;
    let left = "SELECT (SELECT count(*) FROM core.search_documents
          WHERE title IN ('Bracelet','Saxophone'))
        + (SELECT count(*) FROM core.search_pending
          WHERE doc::text LIKE '%Bracelet%' OR doc::text LIKE '%Saxophone%')";
    for _ in 0..400 {
        if sqlx::query_scalar::<_, i64>(left)
            .fetch_one(&pool)
            .await
            .unwrap()
            == 0
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>(left)
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    pool.close().await;
    // Back in a list of the household, others find it again.
    let path = format!("/shopping/{}/move", text(&hidden[0]["id"]));
    anna.send(&f, "POST", &path, body(&hidden[0], shopping));
    finds(&f, &owner, "Bracelet", 1).await;
    f.stop().await;
}

/// Also with the approval to change things unattended, which the fixture gives.
#[tokio::test(flavor = "multi_thread")]
async fn assistant_asks_before_every_move() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shopping, _, own] = &anna.lists;
    let item = anna.item(&f, "Present", own);
    let refused = f.mcp_call(&anna.agent, "tasks_move_item", &args(&item, shopping));
    let required = "urn:stube:problem:mcp:confirmation-required";
    assert!(refused.text.contains(required), "{}", refused.text);
    let asked = anna.asked(&f, "move_item", &args(&item, shopping));
    assert_eq!(
        asked.body["result"]["inputRequests"]["confirm"]["params"]["message"],
        "Move a task to another list: \"To the household, seen by all but guests: Present, \
         list Shopping\""
    );
    let no = json!({"action": "decline"});
    let declined = anna.answered(&f, "move_item", &args(&item, shopping), &no);
    assert!(
        declined
            .text
            .contains("urn:stube:problem:mcp:confirmation-declined"),
        "{}",
        declined.text
    );
    assert_eq!(anna.found(&f, own), [item]);
    f.stop().await;
}
