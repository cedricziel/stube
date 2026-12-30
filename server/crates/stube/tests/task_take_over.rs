//! Taking over a task list whose owner is gone, and what an owner finds who comes back.
#![cfg(feature = "tasks")]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/leaving.rs"]
mod leaving;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/task_people.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod people;
#[path = "common/task_ways.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod ways;

use leaving::{join, leave, set_role, vanish};
use parity::{Fixture, Reply};
use people::{API, Person, setup, text};
use serde_json::{Value, json};
use ways::{add, key, lists, member};

const CONFLICT: &str = "urn:stube:problem:conflict";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const FULL: &str = "urn:stube:problem:insufficient-storage";
const INVALID: &str = "urn:stube:problem:validation";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const SHARES: &str = "/api/v1/shares";
const TABLE: &str = "m_tasks.lists";

fn account(who: &Person) -> String {
    format!("stube:core:account:{}", who.account.uuid())
}

fn let_in(f: &Fixture, owner: &Person, list: &Value, who: &Person, role: &str) {
    let object = format!("stube:tasks:added:{}", text(list));
    let share = json!({"object": object, "subject": account(who), "role": role});
    let made = f.rest(&owner.user, "POST", SHARES, Some(share));
    assert!(made.status < 300, "{}", made.text);
}

/// The list as REST and MCP both show it.
fn listed(f: &Fixture, who: &Person, list: &Value) -> Option<Value> {
    let mut lists = lists(f, who, false).into_iter();
    lists.find(|item| item["id"] == *list)
}

fn take(f: &Fixture, who: &Person, list: &Value) -> Reply {
    let path = format!("/lists/{}/take-over", text(list));
    who.rest(f, "POST", &path, Value::Null)
}

fn rename(f: &Fixture, who: &Person, list: &Value) -> u16 {
    let revision = &listed(f, who, list).unwrap()["revision"];
    let name = json!({"name": "Chess", "revision": revision});
    let path = format!("/lists/{}", text(list));
    who.rest(f, "PATCH", &path, name).status
}

/// Refused in the same way through REST and MCP.
fn refused(f: &Fixture, who: &Person, list: &Value, problem: &str) {
    let rest = take(f, who, list);
    assert_eq!(rest.problem(), problem, "{}", rest.text);
    assert!(!rest.text.contains("Club"), "{}", rest.text);
    let args = json!({"id": list, "idempotency_key": key()});
    let tool = who.tool(f, "take_over_list", &args);
    assert_eq!(tool.tool_problem()["type"], problem, "{}", tool.text);
}

/// Its own server for each way, because a list is taken over only once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn take_over_parity() {
    let mut answers = Vec::new();
    for tool in [false, true] {
        let f = setup().await;
        // A standing approval does not cover it.
        f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = true"])
            .await;
        let (anna, ben, other) = (member(&f).await, member(&f).await, member(&f).await);
        let club = add(&f, &anna, "Club")["id"].clone();
        anna.item(&f, "Tent", &club);
        let_in(&f, &anna, &club, &ben, "editor");
        let_in(&f, &anna, &club, &other, "viewer");
        vanish(&f, anna.account, TABLE, 1).await;
        let found = listed(&f, &ben, &club).unwrap();
        assert_eq!(found["can_take_over"], true, "{found}");
        assert!(found.get("owner").is_none(), "{found}");
        let tasks = other.found(&f, &club);

        let mut answer = if tool {
            let args = json!({"id": club, "idempotency_key": "take over"});
            let asked = ben.asked(&f, "take_over_list", &args);
            let question = "As owner you can share and delete it: Added list, seen by you and 1 other person (Club)";
            assert!(asked.text.contains(question), "{}", asked.text);
            assert_eq!(listed(&f, &ben, &club).unwrap(), found);
            let done = ben.tool(&f, "take_over_list", &args);
            let again = ben.tool(&f, "take_over_list", &args);
            assert_eq!(done.structured(), again.structured(), "{}", again.text);
            done.structured().clone()
        } else {
            let done = take(&f, &ben, &club);
            assert_eq!(done.status, 200, "{}", done.text);
            done.body
        };
        assert_eq!(listed(&f, &ben, &club).unwrap(), answer);
        assert_eq!(answer["id"], club);
        assert_eq!(answer["owner"], account(&ben));
        assert_eq!(answer["people"], json!([account(&other)]));
        for field in ["id", "owner", "people"] {
            answer.as_object_mut().unwrap().remove(field);
        }
        answers.push(answer);

        // It is his in every way, and nothing in it changed.
        assert_eq!(other.found(&f, &club), tasks);
        assert_eq!(rename(&f, &other, &club), 403);
        assert_eq!(rename(&f, &ben, &club), 200);
        // His own share ended: an owner in the list of people could be shut out of it.
        let shares = format!("{SHARES}?object=stube:tasks:added:{}", text(&club));
        let shares = f.rest(&ben.user, "GET", &shares, None);
        let shares = shares.body["items"].as_array().unwrap().clone();
        assert_eq!(shares.len(), 1);
        assert_eq!(shares[0]["subject"], account(&other));
        let revision = &listed(&f, &ben, &club).unwrap()["revision"];
        let path = format!("/lists/{}?revision={revision}", text(&club));
        ben.send(&f, "DELETE", &path, Value::Null);
        assert_eq!(listed(&f, &other, &club), None);
        f.stop().await;
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0]["name"], "Club");
    assert!(answers[0].get("can_take_over").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_one_outlives_its_owner() {
    let f = setup().await;
    let (anna, ben, carl) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let mine = add(&f, &anna, "Mine")["id"].clone();
    anna.item(&f, "Tent", &club);
    let_in(&f, &anna, &club, &ben, "editor");
    let_in(&f, &anna, &club, &carl, "viewer");
    // For 30 days it waits for her. Nobody else can have it meanwhile.
    leave(&f, anna.account, TABLE, 2).await;
    refused(&f, &ben, &club, CONFLICT);
    let seen = listed(&f, &ben, &club).unwrap();
    assert_eq!(seen["owner"], account(&anna));
    assert!(seen.get("can_take_over").is_none(), "{seen}");
    join(&f, anna.account, TABLE).await;
    assert_eq!(rename(&f, &anna, &club), 200);
    refused(&f, &ben, &club, CONFLICT);

    vanish(&f, anna.account, TABLE, 1).await;
    assert_eq!(ben.found(&f, &club).len(), 1);
    refused(&f, &carl, &club, FORBIDDEN);
    assert_eq!(listed(&f, &carl, &club).unwrap().get("can_take_over"), None);
    // What only she saw is gone, and one of the household's managers learns of neither.
    let admin = Person::new(&f, f.account).await;
    for list in [&club, &mine] {
        refused(&f, &admin, list, NOT_FOUND);
        assert_eq!(listed(&f, &admin, list), None);
    }
    // A guest cannot change it, whatever names him, so a person who only looks can have it.
    set_role(&f, ben.account, "guest").await;
    refused(&f, &ben, &club, NOT_FOUND);
    assert_eq!(listed(&f, &carl, &club).unwrap()["can_take_over"], true);
    assert_eq!(take(&f, &carl, &club).status, 200);
    set_role(&f, ben.account, "member").await;
    refused(&f, &ben, &club, CONFLICT);
    ben.item(&f, "Rope", &club);
    assert_eq!(rename(&f, &ben, &club), 403);
    f.stop().await;
}

/// What the owner deleted before he could see the list stays unknown to the new owner.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_owner_sees_no_older_deletion() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let delete = |who: &Person, label: &str| {
        let item = who.item(&f, label, &club);
        let path = format!("/shopping/{}?revision=0", text(&item["id"]));
        who.send(&f, "DELETE", &path, Value::Null)["deletion_id"].clone()
    };
    let before = delete(&anna, "Gift");
    let_in(&f, &anna, &club, &ben, "editor");
    let seen = delete(&anna, "Rope");
    vanish(&f, anna.account, TABLE, 1).await;
    let without = delete(&ben, "Tent");
    assert_eq!(take(&f, &ben, &club).status, 200);
    let after = delete(&ben, "Cup");
    let path = format!("/lists/{}/deletions", text(&club));
    let page = ben.send(&f, "GET", &path, Value::Null);
    let tool = ben.tool(&f, "list_deletions", &json!({"id": club}));
    assert_eq!(tool.structured(), &page, "{}", tool.text);
    let rows = page["items"].as_array().unwrap().iter();
    let rows: Vec<_> = rows.map(|row| row["id"].clone()).collect();
    assert_eq!(rows, [after, without, seen.clone()]);
    let restore = |id: &Value| {
        let path = format!("/deletions/{}/restore", text(id));
        ben.rest(&f, "POST", &path, Value::Null)
    };
    assert_eq!(restore(&before).problem(), NOT_FOUND);
    let args = json!({"id": before, "idempotency_key": key()});
    let tool = ben.tool(&f, "undo_delete", &args);
    assert_eq!(tool.tool_problem()["type"], NOT_FOUND, "{}", tool.text);
    assert_eq!(restore(&seen).status, 200);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn second_take_over_conflicts() {
    let f = setup().await;
    let (anna, ben, carl) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let more = add(&f, &anna, "More")["id"].clone();
    for who in [&ben, &carl] {
        let_in(&f, &anna, &club, who, "editor");
    }
    let_in(&f, &anna, &more, &ben, "editor");
    vanish(&f, anna.account, TABLE, 2).await;
    assert_eq!(take(&f, &ben, &club).status, 200);
    refused(&f, &carl, &club, CONFLICT);
    refused(&f, &ben, &club, CONFLICT);
    for list in &ben.lists {
        refused(&f, &ben, list, INVALID);
    }
    let read = f.token_for(ben.account, "user", "core:read tasks:read", "/api");
    let route = format!("{API}/lists/{}/take-over", text(&more));
    assert_eq!(f.rest(&read, "POST", &route, None).problem(), FORBIDDEN);
    // It counts for him like one that he added.
    for n in 1..20 {
        add(&f, &ben, &format!("List {n}"));
    }
    refused(&f, &ben, &more, FULL);
    assert!(listed(&f, &ben, &more).unwrap().get("owner").is_none());
    f.stop().await;
}
