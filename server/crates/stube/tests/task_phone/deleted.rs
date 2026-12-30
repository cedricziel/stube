//! What was deleted from a list lately, who finds it, and what a phone has after a restore.
use super::writing::{created, todo};
use super::*;

const NOT_FOUND: &str = "urn:stube:problem:not-found";

fn path(list: &Value) -> String {
    format!("/lists/{}/deletions", text(list))
}

/// The deletions of a list, the same through REST and MCP.
fn deleted(f: &Fixture, who: &Person, list: &Value) -> Vec<Value> {
    let page = who.send(f, "GET", &path(list), Value::Null);
    let tool = who.tool(f, "list_deletions", &json!({"id": list}));
    assert_eq!(tool.structured(), &page, "{}", tool.text);
    page["items"].as_array().unwrap().clone()
}

fn names(rows: &[Value]) -> Vec<&Value> {
    rows.iter().map(|row| &row["names"]).collect()
}

fn delete(f: &Fixture, who: &Person, task: &Value) {
    let kind = if task["due_on"].is_null() {
        "shopping"
    } else {
        "chores"
    };
    let (id, revision) = (text(&task["id"]), &task["revision"]);
    let path = format!("/{kind}/{id}?revision={revision}");
    who.send(f, "DELETE", &path, Value::Null);
}

fn restore(f: &Fixture, who: &Person, row: &Value) -> Reply {
    let path = format!("/deletions/{}/restore", text(&row["id"]));
    who.rest(f, "POST", &path, json!({}))
}

fn gone(phone: &Phone, path: &str) {
    let tag = read(phone, path).headers["etag"].clone();
    let reply = phone.send("DELETE", path, &[("If-Match", &tag)], "");
    assert_eq!(reply.status, 204, "{}", reply.text);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_on_the_phone_comes_back_with_its_notes() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let private = &anna.lists[2];
    assert_eq!(deleted(&f, &anna, private), Vec::<Value>::new());
    let gift = format!("{PRIVATE}gift.ics");
    let body = todo("gift", "SUMMARY:Present\r\n");
    let tag = created(&phone, &gift, &body);
    gone(&phone, &gift);

    let rows = deleted(&f, &anna, private);
    assert_eq!(names(&rows), [&json!(["Present"])]);
    assert_eq!(rows[0]["count"], 1);
    assert!(rows[0]["restorable_until"].is_string(), "{rows:?}");
    assert_eq!(restore(&f, &anna, &rows[0]).body["restored"], 1);
    assert_eq!(deleted(&f, &anna, private), Vec::<Value>::new());
    assert!(listed(&phone, PRIVATE).contains(&gift));
    let back = read(&phone, &gift);
    assert_eq!(back.text, body);
    // Otherwise a phone that knew it before would not ask for it again.
    assert_ne!(back.headers["etag"], tag);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cleared_tasks_are_one_row() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let list = add(&f, &anna, "Club", "added");
    for label in ["Milk", "Bread", "Eggs", "Salt"] {
        let item = anna.item(&f, label, &list);
        let path = format!("/shopping/{}/checked", text(&item["id"]));
        let body = json!({"checked": true, "revision": item["revision"]});
        anna.send(&f, "PUT", &path, body);
    }
    anna.send(
        &f,
        "POST",
        "/shopping/clear-completed",
        json!({"list_id": list}),
    );
    delete(&f, &anna, &anna.chore(&f, "Bins", anna.account, &list));

    let rows = deleted(&f, &anna, &list);
    let three = json!(["Milk", "Bread", "Eggs"]);
    assert_eq!(names(&rows), [&json!(["Bins"]), &three]);
    assert_eq!(rows[1]["count"], 4);
    let first = anna.send(&f, "GET", &format!("{}?limit=1", path(&list)), Value::Null);
    assert_eq!(first["items"], json!([rows[0]]));
    let next = json!({"id": list, "limit": 1, "cursor": first["next_cursor"]});
    let next = anna.tool(&f, "list_deletions", &next);
    assert_eq!(next.structured()["items"], json!([rows[1]]));
    assert_eq!(next.structured()["next_cursor"], Value::Null);

    let args = json!({"id": rows[1]["id"], "idempotency_key": Uuid::now_v7()});
    let back = anna.tool(&f, "undo_delete", &args);
    assert_eq!(back.structured()["restored"], 4, "{}", back.text);
    assert_eq!(names(&deleted(&f, &anna, &list)), [&json!(["Bins"])]);
    assert_eq!(anna.found(&f, &list).len(), 4);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_tasks_of_a_private_list_stay_unknown() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let [shopping, _, private] = &anna.lists;
    let club = add(&f, &anna, "Club", "added");
    let unknown = json!(Uuid::now_v7());
    for list in [private, &club] {
        delete(&f, &anna, &anna.item(&f, "Present", list));
        let row = deleted(&f, &anna, list).remove(0);
        for list in [list, &unknown] {
            let denied = ben.rest(&f, "GET", &path(list), Value::Null);
            assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
            assert!(!denied.text.contains("Present"), "{}", denied.text);
            let denied = ben.tool(&f, "list_deletions", &json!({"id": list}));
            assert_eq!(denied.tool_problem()["type"], NOT_FOUND, "{}", denied.text);
        }
        assert_eq!(restore(&f, &ben, &row).status, 404);
        assert_eq!(deleted(&f, &ben, shopping), Vec::<Value>::new());
    }
    let row = deleted(&f, &anna, private).remove(0);
    assert_eq!(restore(&f, &anna, &row).status, 200);

    // A task that moves is not deleted, and takes nothing of its old list along.
    let task = anna.found(&f, private).remove(0);
    let to = json!({"list_id": shopping, "revision": task["revision"]});
    let moved = format!("/shopping/{}/move", text(&task["id"]));
    let moved = anna.send(&f, "POST", &moved, to);
    for list in [private, shopping] {
        assert_eq!(deleted(&f, &anna, list), Vec::<Value>::new());
    }
    delete(&f, &anna, &moved);
    assert_eq!(names(&deleted(&f, &ben, shopping)), [&json!(["Present"])]);
    assert_eq!(deleted(&f, &anna, private), Vec::<Value>::new());

    // A deleted list is among the deleted lists, and its tasks come back with it.
    let revision = anna.send(&f, "GET", "/lists", Value::Null);
    let lists = revision["items"].as_array().unwrap();
    let revision = &lists.iter().find(|list| list["id"] == club).unwrap()["revision"];
    let remove = format!("/lists/{}?revision={revision}", text(&club));
    anna.send(&f, "DELETE", &remove, Value::Null);
    assert_eq!(anna.rest(&f, "GET", &path(&club), Value::Null).status, 404);
    sql(
        &f,
        "UPDATE core.memberships SET role='guest' WHERE role='member'",
    )
    .await;
    assert_eq!(
        ben.rest(&f, "GET", &path(shopping), Value::Null).status,
        404
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_that_a_phone_moves_is_not_deleted() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (ben, _) = member(&f).await;
    let [shopping, _, private] = &anna.lists;
    let there = at(shopping);
    // To the household's list: the phone deletes and adds, in either order.
    let gift = format!("{PRIVATE}gift.ics");
    let body = todo("gift", "SUMMARY:Present\r\n");
    created(&phone, &gift, &body);
    gone(&phone, &gift);
    created(&phone, &format!("{there}gift.ics"), &body);
    assert_eq!(deleted(&f, &anna, private), Vec::<Value>::new());

    // Out of it: gone for everybody else, who can bring back what they had.
    let bread = anna.item(&f, "Bread", shopping);
    let old = file(&there, &bread);
    let own = format!("{PRIVATE}bread.ics");
    created(&phone, &own, &read(&phone, &old).text);
    gone(&phone, &old);
    assert_eq!(deleted(&f, &anna, shopping), Vec::<Value>::new());
    assert_eq!(names(&deleted(&f, &ben, shopping)), [&json!(["Bread"])]);

    // Deleted there too, it lives nowhere, and each list has its own.
    gone(&phone, &own);
    for list in [shopping, private] {
        assert_eq!(names(&deleted(&f, &anna, list)), [&json!(["Bread"])]);
    }

    // Added again to the same list, the version before stays to be brought back.
    created(&phone, &own, &todo(text(&bread["id"]), "SUMMARY:Rye\r\n"));
    assert_eq!(names(&deleted(&f, &anna, private)), [&json!(["Bread"])]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deletion_ends_after_30_days() {
    let f = setup().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let private = &anna.lists[2];
    delete(&f, &anna, &anna.item(&f, "Milk", private));
    let row = deleted(&f, &anna, private).remove(0);
    let age = "UPDATE m_tasks.shopping_items SET deleted_at=now()-interval '30 days'";
    sql(&f, age).await;
    assert_eq!(deleted(&f, &anna, private), Vec::<Value>::new());
    let late = restore(&f, &anna, &row);
    assert_eq!((late.status, late.problem()), (404, NOT_FOUND));
    f.stop().await;
}
