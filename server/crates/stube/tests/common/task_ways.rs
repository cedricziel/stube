//! Lists that people add, and every way to one or to something in it, on REST and through an
//! assistant.
use super::{
    parity::{Fixture, Reply},
    people::{Person, text},
};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) async fn member(f: &Fixture) -> Person {
    Person::new(f, f.new_member().await).await
}

pub(crate) fn key() -> Value {
    json!(Uuid::now_v7())
}

pub(crate) fn add(f: &Fixture, who: &Person, name: &str) -> Value {
    who.send(f, "POST", "/lists", json!({"name": name, "kind": "added"}))
}

/// The lists as REST and MCP both show them.
pub(crate) fn lists(f: &Fixture, who: &Person, deleted: bool) -> Vec<Value> {
    let path = format!("/lists?deleted={deleted}");
    let listed = who.send(f, "GET", &path, Value::Null);
    let tool = who.tool(f, "list_lists", &json!({"deleted": deleted}));
    assert_eq!(tool.structured(), &listed, "{}", tool.text);
    listed["items"].as_array().unwrap().clone()
}

/// What an answer says, without what differs between two requests.
pub(crate) fn shape(answer: &Reply, by_tool: bool) -> Value {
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

/// Every way that takes the ID of a list or of something in it.
#[expect(clippy::too_many_lines, reason = "a table with one entry for each way")]
pub(crate) fn ways(
    who: &Person,
    own: &Value,
) -> [(&'static str, &'static str, &'static str, Value); 17] {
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

/// The answers of one way to the thing with this ID.
pub(crate) fn asked(
    f: &Fixture,
    who: &Person,
    own: &Value,
    (tool, route, args): (&str, &str, &Value),
    id: &Value,
) -> [Reply; 2] {
    let (method, path) = route.split_once(' ').unwrap();
    let path = path
        .replace("OWN", text(&own["id"]))
        .replace("ID", text(id));
    let args = args.to_string().replace("id\":0", &format!("id\":{id}"));
    let mut args: Value = serde_json::from_str(&args).unwrap();
    let mut body = args.clone();
    body.as_object_mut().unwrap().remove("id");
    if !tool.starts_with("list") {
        args["idempotency_key"] = key();
    }
    let rest = who.rest(f, method, &path, body);
    [rest, who.tool(f, tool, &args)]
}
