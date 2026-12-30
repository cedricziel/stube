//! Task lists that a person adds for themselves, through the server and the MCP host.
#![cfg(feature = "tasks")]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/task_people.rs"]
mod people;

use parity::{Fixture, Reply};
use people::{API, Person, setup, text};
use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use uuid::Uuid;

const NONE: [Value; 0] = [];
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const INVALID: &str = "urn:stube:problem:validation";

async fn member(f: &Fixture) -> Person {
    Person::new(f, f.new_member().await).await
}

fn key() -> Value {
    json!(Uuid::now_v7())
}

fn add(f: &Fixture, who: &Person, name: &str) -> Value {
    who.send(f, "POST", "/lists", json!({"name": name, "kind": "added"}))
}

/// The lists as REST and MCP both show them.
fn lists(f: &Fixture, who: &Person, deleted: bool) -> Vec<Value> {
    let path = format!("/lists?deleted={deleted}");
    let listed = who.send(f, "GET", &path, Value::Null);
    let tool = who.tool(f, "list_lists", &json!({"deleted": deleted}));
    assert_eq!(tool.structured(), &listed, "{}", tool.text);
    listed["items"].as_array().unwrap().clone()
}

fn added(f: &Fixture, who: &Person) -> Vec<Value> {
    let mut lists = lists(f, who, false);
    lists.retain(|list| list["kind"] == "added");
    lists
}

async fn role(f: &Fixture, who: &Person, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role=$1 WHERE account_id=$2")
        .bind(role)
        .bind(who.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// What an answer says, without what differs between two requests.
fn shape(answer: &Reply, by_tool: bool) -> Value {
    let mut problem = if by_tool {
        answer.tool_problem().clone()
    } else {
        answer.body.clone()
    };
    for key in ["instance", "trace_id", "request_id"] {
        problem.as_object_mut().unwrap().remove(key);
    }
    problem
}

#[tokio::test(flavor = "multi_thread")]
async fn create_list_parity() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let before = lists(&f, &ben, false);
    let house = add(&f, &anna, " Move house ");
    let args = json!({"name": "Garden", "kind": "added", "idempotency_key": key()});
    let garden = anna.tool(&f, "create_list", &args);
    assert_eq!(
        anna.tool(&f, "create_list", &args).structured(),
        garden.structured()
    );
    let garden = garden.structured().clone();
    for (list, name) in [(&house, "Move house"), (&garden, "Garden")] {
        assert_eq!(
            *list,
            json!({"id": list["id"], "name": name, "revision": 0, "legacy": null,
                   "deletable": true, "kind": "added", "tasks": 0})
        );
    }
    let kinds: Vec<_> = lists(&f, &anna, false)
        .iter()
        .map(|list| text(&list["kind"]).to_owned())
        .collect();
    assert_eq!(kinds, ["shared", "shared", "private", "added", "added"]);
    assert_eq!(lists(&f, &ben, false), before);

    // It works as any other list, and a weekly task in it is mine.
    let boxes = anna.item(&f, "Boxes", &house["id"]);
    let van = anna.chore(&f, "Van", anna.account, &house["id"]);
    assert_eq!(anna.found(&f, &house["id"]), [boxes, van]);
    let other = json!({"title": "Van", "due_on": "2027-01-05", "assignee": ben.account,
                       "list_id": house["id"]});
    let refused = anna.rest(&f, "POST", "/chores", other);
    assert_eq!((refused.status, refused.problem()), (400, INVALID));
    let path = format!("/lists/{}", text(&house["id"]));
    let named = anna.send(&f, "PUT", &path, json!({"name": "Flat", "revision": 0}));
    let args = json!({"id": garden["id"], "name": "Balcony", "revision": 0,
                      "idempotency_key": key()});
    anna.tool(&f, "rename_list", &args);
    let mine = added(&f, &anna);
    assert_eq!(mine[0], named);
    assert_eq!(
        (&mine[0]["tasks"], &mine[1]["name"]),
        (&json!(2), &json!("Balcony"))
    );
    let stale = anna.rest(&f, "PUT", &path, json!({"name": "Old", "revision": 0}));
    assert_eq!(stale.status, 409);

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
    assert_eq!(paged, lists(&f, &anna, false));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn list_without_a_kind_stays_shared() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let trip = anna.send(&f, "POST", "/lists", json!({"name": "Trip"}));
    let args = json!({"name": "Party", "kind": "shared", "idempotency_key": key()});
    let party = anna.tool(&f, "create_list", &args).structured().clone();
    for list in [&trip, &party] {
        assert_eq!(list["kind"], "shared");
        assert!(lists(&f, &ben, false).contains(list));
    }
    // An assistant has to say who will see it.
    let args = json!({"name": "More", "idempotency_key": key()});
    let refused = anna.tool(&f, "create_list", &args);
    assert!(refused.text.contains("kind"), "{}", refused.text);
    for (kind, status) in [("private", 400), ("everyone", 400)] {
        let body = json!({"name": "More", "kind": kind});
        let refused = anna.rest(&f, "POST", "/lists", body);
        assert_eq!((refused.status, refused.problem()), (status, INVALID));
        assert_eq!(refused.body["errors"][0]["pointer"], "/kind");
    }
    assert_eq!(lists(&f, &anna, false).len(), 5);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn misleading_list_names_are_refused() {
    let f = setup().await;
    let anna = member(&f).await;
    let own = add(&f, &anna, &"é".repeat(80));
    let path = format!("/lists/{}", text(&own["id"]));
    let long = "é".repeat(81);
    for name in [
        "",
        " ",
        &long,
        "Private",
        " household ",
        "Trip\u{202e}",
        "Pri\u{200d}vate",
    ] {
        for (method, path, body) in [
            ("POST", "/lists", json!({"name": name})),
            ("POST", "/lists", json!({"name": name, "kind": "added"})),
            ("PUT", &path, json!({"name": name, "revision": 0})),
        ] {
            let refused = anna.rest(&f, method, path, body);
            assert_eq!(
                (refused.status, refused.problem()),
                (400, INVALID),
                "{name:?}"
            );
            assert_eq!(refused.body["errors"][0]["pointer"], "/name");
        }
    }
    let args = json!({"name": "Private", "kind": "added", "idempotency_key": key()});
    let refused = anna.tool(&f, "create_list", &args);
    assert_eq!(refused.tool_problem()["type"], INVALID, "{}", refused.text);
    assert_eq!(added(&f, &anna), [own]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn twenty_first_list_is_refused() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let first = add(&f, &anna, "1");
    for n in 2..=20 {
        add(&f, &anna, &n.to_string());
    }
    // A deleted one counts.
    let path = format!("/lists/{}?revision=0", text(&first["id"]));
    anna.send(&f, "DELETE", &path, Value::Null);
    let more = json!({"name": "More", "kind": "added"});
    let full = anna.rest(&f, "POST", "/lists", more.clone());
    let problem = "urn:stube:problem:insufficient-storage";
    assert_eq!((full.status, full.problem()), (507, problem));
    let mut args = more;
    args["idempotency_key"] = key();
    let tool = anna.tool(&f, "create_list", &args);
    assert_eq!(tool.tool_problem()["type"], problem, "{}", tool.text);
    // Neither one of the household nor somebody else's counts.
    anna.send(&f, "POST", "/lists", json!({"name": "Trip"}));
    add(&f, &ben, "Garden");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn added_list_is_unknown_to_others() {
    // Each half with a server of its own, because of the limit for tool calls.
    for role in ["owner", "admin", "member"] {
        for half in 0..2 {
            finds_nothing(role, half).await;
        }
    }
}

/// Every way that takes the ID of a list or of something in it.
#[expect(clippy::too_many_lines, reason = "a table with one entry for each way")]
fn ways(who: &Person, own: &Value) -> [(&'static str, &'static str, &'static str, Value); 17] {
    let weekly = json!({"title": "Mine", "due_on": "2027-01-05", "assignee": who.account});
    let with = |more: Value| {
        let mut weekly = weekly.clone();
        let more = more.as_object().unwrap().clone();
        weekly.as_object_mut().unwrap().extend(more);
        weekly
    };
    [
        (
            "list",
            "list_shopping",
            "GET /shopping?list_id=ID",
            json!({"list_id": 0}),
        ),
        (
            "list",
            "list_chores",
            "GET /chores?list_id=ID",
            json!({"list_id": 0}),
        ),
        (
            "list",
            "add_item",
            "POST /shopping",
            json!({"label": "Mine", "list_id": 0}),
        ),
        (
            "list",
            "add_items",
            "POST /shopping/batch",
            json!({"labels": ["Mine"], "list_id": 0}),
        ),
        (
            "list",
            "add_chore",
            "POST /chores",
            with(json!({"list_id": 0})),
        ),
        (
            "list",
            "clear_completed",
            "POST /shopping/clear-completed",
            json!({"list_id": 0}),
        ),
        (
            "list",
            "rename_list",
            "PUT /lists/ID",
            json!({"id": 0, "name": "Mine", "revision": 0}),
        ),
        (
            "list",
            "delete_list",
            "DELETE /lists/ID?revision=0",
            json!({"id": 0, "revision": 0}),
        ),
        (
            "list",
            "restore_list",
            "POST /lists/ID/restore",
            json!({"id": 0}),
        ),
        (
            "own",
            "move_item",
            "POST /shopping/OWN/move",
            json!({"id": own["id"], "list_id": 0, "revision": own["revision"]}),
        ),
        (
            "item",
            "set_checked",
            "PUT /shopping/ID/checked",
            json!({"id": 0, "checked": true, "revision": 0}),
        ),
        (
            "item",
            "rename_item",
            "PUT /shopping/ID",
            json!({"id": 0, "label": "Mine", "revision": 0}),
        ),
        (
            "item",
            "delete_item",
            "DELETE /shopping/ID?revision=0",
            json!({"id": 0, "revision": 0}),
        ),
        (
            "chore",
            "edit_chore",
            "PUT /chores/ID",
            with(json!({"id": 0, "revision": 0})),
        ),
        (
            "chore",
            "complete_chore",
            "POST /chores/ID/complete",
            json!({"id": 0, "due_on": "2027-01-05", "take_over": true}),
        ),
        (
            "chore",
            "delete_chore",
            "DELETE /chores/ID?revision=0",
            json!({"id": 0, "revision": 0}),
        ),
        (
            "deletion",
            "undo_delete",
            "POST /deletions/ID/restore",
            json!({"id": 0}),
        ),
    ]
}

async fn finds_nothing(is: &str, half: usize) {
    let f = setup().await;
    let anna = member(&f).await;
    let who = Person::new(&f, f.account).await;
    role(&f, &who, is).await;
    let before = lists(&f, &who, false);
    let list = add(&f, &anna, "Surprise");
    let item = anna.item(&f, "Present", &list["id"]);
    let chore = anna.chore(&f, "Practice", anna.account, &list["id"]);
    let gone = anna.item(&f, "Cake", &list["id"]);
    let path = format!("/shopping/{}?revision=0", text(&gone["id"]));
    let deletion = anna.send(&f, "DELETE", &path, Value::Null);
    let all = anna.found(&f, &list["id"]);
    assert_eq!(lists(&f, &who, false), before);
    assert!(who.lists.iter().all(|list| who.found(&f, list).is_empty()));

    let own = who.item(&f, "Mine", &who.lists[0]);
    for (of, tool, route, args) in ways(&who, &own).into_iter().skip(half).step_by(2) {
        let id = match of {
            "item" => &item["id"],
            "chore" => &chore["id"],
            "deletion" => &deletion["deletion_id"],
            _ => &list["id"],
        };
        let ask = |id: &Value| {
            let (method, path) = route.split_once(' ').unwrap();
            let path = path
                .replace("OWN", text(&own["id"]))
                .replace("ID", text(id));
            let mut args: Value =
                serde_json::from_str(&args.to_string().replace("id\":0", &format!("id\":{id}")))
                    .unwrap();
            let mut body = args.clone();
            body.as_object_mut().unwrap().remove("id");
            if !tool.starts_with("list") {
                args["idempotency_key"] = key();
            }
            let rest = who.rest(&f, method, &path, body);
            assert_eq!((rest.status, rest.problem()), (404, NOT_FOUND), "{route}");
            let called = who.tool(&f, tool, &args);
            assert_eq!(called.tool_problem()["type"], NOT_FOUND, "{}", called.text);
            [shape(&rest, false), shape(&called, true)]
        };
        assert_eq!(ask(id), ask(&key()), "{route}");
    }
    // Nor through the core. Nobody can share it yet, its owner neither.
    let ids = [
        ("added", &list["id"]),
        ("list", &list["id"]),
        ("item", &item["id"]),
        ("chore", &chore["id"]),
    ]
    .map(|(kind, id)| format!("stube:tasks:{kind}:{}", text(id)));
    let resolve = "/api/v1/objects/resolve";
    let found = f.rest(&who.user, "POST", resolve, Some(json!({"ids": ids})));
    for secret in ["Surprise", "Present", "Practice"] {
        assert!(!found.text.contains(secret), "{}", found.text);
        assert_eq!(who.hits(&f, secret), NONE);
        assert_eq!(anna.hits(&f, secret), NONE);
    }
    let share = json!({"object": ids[0], "role": "viewer",
                       "subject": format!("stube:core:account:{}", who.account.uuid())});
    for person in [&who, &anna] {
        let shared = f.rest(&person.user, "POST", "/api/v1/shares", Some(share.clone()));
        assert!((400..500).contains(&shared.status), "{}", shared.text);
    }
    assert_eq!(lists(&f, &who, false)[0]["tasks"], 1);
    assert_eq!(anna.found(&f, &list["id"]), all);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restored_list_keeps_its_tasks() {
    let f = setup().await;
    let anna = member(&f).await;
    for by_tool in [false, true] {
        let list = add(&f, &anna, "Move house");
        let id = text(&list["id"]);
        let boxes = anna.item(&f, "Boxes", &list["id"]);
        let path = format!("/shopping/{}/checked", text(&boxes["id"]));
        anna.send(&f, "PUT", &path, json!({"checked": true, "revision": 0}));
        anna.chore(&f, "Van", anna.account, &list["id"]);
        let tasks = anna.found(&f, &list["id"]);
        // A repeated request changes nothing else and gets the same answer.
        let twice = |method: &str, path: String, tool: &str, args: Value| {
            let once = key();
            let ask = || {
                if by_tool {
                    let mut args = args.clone();
                    args["idempotency_key"] = once.clone();
                    anna.tool(&f, tool, &args).structured().clone()
                } else {
                    let path = format!("{API}{path}");
                    let answer =
                        f.rest_with_idempotency(&anna.user, method, &path, None, text(&once));
                    assert_eq!(answer.status, 200, "{}", answer.text);
                    answer.body
                }
            };
            let first = ask();
            assert_eq!(ask(), first);
            first
        };
        let stale = anna.rest(
            &f,
            "DELETE",
            &format!("/lists/{id}?revision=7"),
            Value::Null,
        );
        assert_eq!(stale.status, 409);
        assert_eq!(anna.found(&f, &list["id"]), tasks);
        let gone = twice(
            "DELETE",
            format!("/lists/{id}?revision=0"),
            "delete_list",
            json!({"id": id, "revision": 0}),
        );
        assert_eq!(gone, json!({"id": id}));

        assert_eq!(added(&f, &anna), NONE);
        let deleted = lists(&f, &anna, true);
        assert_eq!(deleted.len(), 1);
        assert_eq!(
            (&deleted[0]["id"], &deleted[0]["tasks"]),
            (&list["id"], &json!(2))
        );
        assert!(deleted[0]["restorable_until"].is_string());
        for (method, path) in [
            ("GET", format!("/shopping?list_id={id}")),
            (
                "DELETE",
                format!("/shopping/{}?revision=1", text(&boxes["id"])),
            ),
            ("DELETE", format!("/lists/{id}?revision=1")),
        ] {
            let answer = anna.rest(&f, method, &path, Value::Null);
            assert_eq!(
                (answer.status, answer.problem()),
                (404, NOT_FOUND),
                "{path}"
            );
        }

        let back = twice(
            "POST",
            format!("/lists/{id}/restore"),
            "restore_list",
            json!({"id": id}),
        );
        assert_eq!(
            (&back["name"], &back["tasks"]),
            (&json!("Move house"), &json!(2))
        );
        assert_eq!(added(&f, &anna), std::slice::from_ref(&back));
        assert_eq!(lists(&f, &anna, true), NONE);
        assert_eq!(anna.found(&f, &list["id"]), tasks);
        let path = format!("/lists/{id}?revision={}", back["revision"]);
        anna.send(&f, "DELETE", &path, Value::Null);
        // The second round starts with none.
        let pool = f.admin_pool().await;
        sqlx::query("DELETE FROM m_tasks.lists WHERE added")
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_owner_deletes_or_restores() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let list = add(&f, &anna, "Surprise");
    anna.item(&f, "Present", &list["id"]);
    let id = text(&list["id"]);
    let args = json!({"id": id, "revision": 0, "idempotency_key": key()});
    let asked = |who: &Person| {
        who.asked(&f, "delete_list", &args).body["result"]["inputRequests"]["confirm"]["params"]
            ["message"]
            .to_string()
    };
    let question = asked(&anna);
    let says = "With its 1 task, restorable for 30 days: Added list, seen only by you (Surprise)";
    assert!(question.contains(says), "{question}");
    let question = asked(&ben);
    assert!(question.contains("Unknown list"), "{question}");
    let delete = format!("/lists/{id}?revision=0");
    let denied = ben.rest(&f, "DELETE", &delete, Value::Null);
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    let denied = ben.tool(&f, "delete_list", &args);
    assert_eq!(denied.tool_problem()["type"], NOT_FOUND, "{}", denied.text);
    assert_eq!(added(&f, &anna)[0]["revision"], 0);

    anna.send(&f, "DELETE", &delete, Value::Null);
    assert_eq!(lists(&f, &ben, true), NONE);
    let restore = format!("/lists/{id}/restore");
    let denied = ben.rest(&f, "POST", &restore, Value::Null);
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    let args = json!({"id": id, "idempotency_key": key()});
    let denied = ben.tool(&f, "restore_list", &args);
    assert_eq!(denied.tool_problem()["type"], NOT_FOUND, "{}", denied.text);
    assert_eq!(lists(&f, &anna, true).len(), 1);
    // One of the household still has to be empty, and does not come back this way.
    let trip = anna.send(&f, "POST", "/lists", json!({"name": "Trip"}));
    let tent = anna.item(&f, "Tent", &trip["id"]);
    let path = format!("/lists/{}", text(&trip["id"]));
    let full = anna.rest(&f, "DELETE", &format!("{path}?revision=0"), Value::Null);
    assert_eq!(full.problem(), "urn:stube:problem:tasks:list-not-empty");
    let gone = format!("/shopping/{}?revision=0", text(&tent["id"]));
    anna.send(&f, "DELETE", &gone, Value::Null);
    anna.send(&f, "DELETE", &format!("{path}?revision=0"), Value::Null);
    let denied = anna.rest(&f, "POST", &format!("{path}/restore"), Value::Null);
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_loses_added_lists_and_their_answers() {
    let f = setup().await;
    let anna = member(&f).await;
    let body = json!({"name": "Move house", "kind": "added"});
    let path = format!("{API}/lists");
    let make = |once| f.rest_with_idempotency(&anna.user, "POST", &path, Some(body.clone()), once);
    let first = make("one");
    assert_eq!(first.status, 201, "{}", first.text);
    let second = make("two").body;
    // The answer about one that is gone does not come again.
    let gone = format!("/lists/{}?revision=0", text(&second["id"]));
    anna.send(&f, "DELETE", &gone, Value::Null);
    assert_eq!(make("two").status, 404);
    assert_eq!(make("one").body, first.body);

    role(&f, &anna, "guest").await;
    assert_eq!(lists(&f, &anna, false).len(), 1);
    assert_eq!(lists(&f, &anna, true), NONE);
    let own = format!("/shopping?list_id={}", text(&first.body["id"]));
    assert_eq!(anna.rest(&f, "GET", &own, Value::Null).status, 404);
    for once in ["one", "three"] {
        let denied = make(once);
        assert_eq!((denied.status, denied.problem()), (403, FORBIDDEN));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_moved_into_an_added_list_is_only_mine() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let list = add(&f, &anna, "Surprise");
    let bins = anna.chore(&f, "Bins", ben.account, &anna.lists[1]);
    let args = json!({"id": bins["id"], "list_id": list["id"], "revision": 0,
                      "idempotency_key": key()});
    let asked = anna.asked(&f, "move_chore", &args).body.to_string();
    let says = "To a list of yours, seen only by you, and it becomes yours: Bins, list Surprise";
    assert!(asked.contains(says), "{asked}");
    let moved = anna.tool(&f, "move_chore", &args).structured().clone();
    assert_eq!(moved["assignee"], json!(anna.account));
    assert_eq!(anna.found(&f, &list["id"]), [moved]);
    assert!(ben.lists.iter().all(|list| ben.found(&f, list).is_empty()));
    f.stop().await;
}
