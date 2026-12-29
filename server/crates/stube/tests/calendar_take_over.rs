//! Taking over a calendar whose owner is gone, and what an owner finds who comes back.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/calendar_people.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod people;
#[path = "common/phone.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod phone;

use household::{enabled, shared_id};
use parity::{Fixture, Reply};
use people::{Person, join, let_in, publish, reaches, set_role};
use serde_json::{Value, json};

const CONFLICT: &str = "urn:stube:problem:conflict";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const FULL: &str = "urn:stube:problem:insufficient-storage";
const INVALID: &str = "urn:stube:problem:validation";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const NOBODYS: &str =
    "SELECT count(*) FROM m_calendar.calendars WHERE added AND account_id IS NULL";
const LEFT: &str = "SELECT count(*) FROM m_calendar.calendars WHERE added AND left_at IS NOT NULL";

fn account(who: &Person) -> String {
    format!("stube:core:account:{}", who.account.uuid())
}

async fn member(f: &Fixture) -> Person {
    Person::new(f, f.new_member().await).await
}

fn add(f: &Fixture, who: &Person, name: &str) -> String {
    let made = who.rest(f, "POST", "/calendars", "", &json!({"name": name}));
    assert_eq!(made.status, 201, "{}", made.text);
    made.body["id"].as_str().unwrap().to_owned()
}

/// The calendar as REST and MCP both list it.
fn listed(f: &Fixture, who: &Person, calendar: &str) -> Option<Value> {
    let list = who.rest(f, "GET", "/calendars", "", &Value::Null);
    assert_eq!(list.status, 200, "{}", list.text);
    let tool = who.tool(f, "list_calendars", &json!({}));
    assert_eq!(tool.structured(), &list.body, "{}", tool.text);
    let items = list.body["items"].as_array().unwrap();
    items.iter().find(|item| item["id"] == calendar).cloned()
}

fn path(calendar: &str) -> String {
    format!("/calendars/{}", calendar.rsplit(':').next().unwrap())
}

fn take(f: &Fixture, who: &Person, calendar: &str) -> Reply {
    let path = format!("{}/take-over", path(calendar));
    who.rest(f, "POST", &path, "", &Value::Null)
}

fn rename(f: &Fixture, who: &Person, calendar: &str) -> u16 {
    let name = json!({"name": "Chess"});
    who.rest(f, "PATCH", &path(calendar), "", &name).status
}

/// Refused in the same way through REST and MCP.
fn refused(f: &Fixture, who: &Person, calendar: &str, problem: &str) {
    let rest = take(f, who, calendar);
    assert_eq!(rest.problem(), problem, "{}", rest.text);
    assert!(!rest.text.contains("Club"), "{}", rest.text);
    let input = json!({"calendar": calendar});
    let tool = who.confirmed(f, "take_over_calendar", &input);
    assert_eq!(tool.tool_problem()["type"], problem, "{}", tool.text);
}

/// Their account is deleted, and the calendars that others see stay behind.
async fn vanish(f: &Fixture, who: &Person, calendars: i64) {
    f.leave_home(who.account).await;
    publish(f, "account.deleted", who.account).await;
    reaches(f, NOBODYS, calendars).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn returning_owner_owns_it_again() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let_in(&f, &club, "editor", Some(&ben)).await;
    let before = listed(&f, &anna, &club);
    f.leave_home(anna.account).await;
    publish(&f, "membership.removed", anna.account).await;
    reaches(&f, LEFT, 1).await;
    // For 30 days it waits for her. Nobody else can have it meanwhile.
    refused(&f, &ben, &club, CONFLICT);
    let seen = listed(&f, &ben, &club).unwrap();
    assert_eq!(seen["owner"], account(&anna));
    assert!(seen.get("can_take_over").is_none(), "{seen}");
    join(&f, anna.account, "member").await;
    reaches(&f, LEFT, 0).await;
    assert_eq!(listed(&f, &anna, &club), before);
    refused(&f, &ben, &club, CONFLICT);
    assert_eq!(rename(&f, &ben, &club), 403);
    assert_eq!(rename(&f, &anna, &club), 200);
    f.stop().await;
}

/// Its own server for each way, because a calendar is taken over only once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn take_over_parity() {
    let mut answers = Vec::new();
    for tool in [false, true] {
        let f = enabled().await;
        // A standing approval does not cover it.
        f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = true"])
            .await;
        let (anna, ben, other) = (member(&f).await, member(&f).await, member(&f).await);
        let club = add(&f, &anna, "Club");
        let (event, etag) = anna.create(&f, &club, "Chess evening");
        let_in(&f, &club, "editor", Some(&ben)).await;
        let_in(&f, &club, "viewer", Some(&other)).await;
        vanish(&f, &anna, 1).await;
        let found = listed(&f, &ben, &club).unwrap();
        assert_eq!(found["can_take_over"], true, "{found}");
        assert!(found.get("owner").is_none(), "{found}");

        let mut answer = if tool {
            let input = json!({"calendar": club, "idempotency_key": "take over"});
            let asked = ben.asks(&f, "take_over_calendar", &input);
            assert!(
                asked.body["result"]["requestState"].is_string(),
                "{}",
                asked.text
            );
            assert_eq!(listed(&f, &ben, &club).unwrap(), found);
            let done = ben.confirmed(&f, "take_over_calendar", &input);
            let again = ben.confirmed(&f, "take_over_calendar", &input);
            assert_eq!(done.structured(), again.structured(), "{}", again.text);
            done.structured().clone()
        } else {
            let done = take(&f, &ben, &club);
            assert_eq!(done.status, 200, "{}", done.text);
            done.body
        };
        assert_eq!(listed(&f, &ben, &club).unwrap(), answer);
        assert_eq!(answer["owner"], account(&ben));
        assert_eq!(answer["people"], json!([account(&other)]));
        for (field, value) in [("id", &club), ("owner", &account(&ben))] {
            assert_eq!(answer[field], *value);
            answer.as_object_mut().unwrap().remove(field);
        }
        answer.as_object_mut().unwrap().remove("people");
        answers.push(answer);

        // It is his in every way, and nothing in it changed.
        let text = other.text(&f, &event);
        assert_eq!((text.status, &text.body["etag"]), (200, &json!(etag)));
        assert_eq!(
            other
                .rest(&f, "DELETE", &path(&club), "", &Value::Null)
                .status,
            403
        );
        assert_eq!(rename(&f, &ben, &club), 200);
        // His own share ended: an owner in the list of people could be shut out of it.
        let shares = format!("/api/v1/shares?object={club}&limit=200");
        let shares = f.rest(&ben.callers.0, "GET", &shares, None);
        let shares = shares.body["items"].as_array().unwrap().clone();
        assert_eq!(shares.len(), 1);
        assert_eq!(shares[0]["subject"], account(&other));
        assert_eq!(
            ben.rest(&f, "DELETE", &path(&club), "", &Value::Null)
                .status,
            204
        );
        assert_eq!(listed(&f, &other, &club), None);
        f.stop().await;
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0]["name"], "Club");
    assert!(answers[0].get("can_take_over").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn viewer_takes_over_only_when_nobody_can_change() {
    let f = enabled().await;
    let (anna, ben, carl) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let_in(&f, &club, "editor", Some(&ben)).await;
    let_in(&f, &club, "viewer", Some(&carl)).await;
    vanish(&f, &anna, 1).await;
    refused(&f, &carl, &club, FORBIDDEN);
    assert!(
        listed(&f, &carl, &club)
            .unwrap()
            .get("can_take_over")
            .is_none()
    );
    // A guest cannot change it, whatever names him.
    set_role(&f, ben.account, "guest").await;
    refused(&f, &ben, &club, NOT_FOUND);
    assert_eq!(listed(&f, &carl, &club).unwrap()["can_take_over"], true);
    assert_eq!(take(&f, &carl, &club).status, 200);
    // Back as a member, Ben changes events as before and is not its owner.
    set_role(&f, ben.account, "member").await;
    refused(&f, &ben, &club, CONFLICT);
    ben.create(&f, &club, "Chess evening");
    assert_eq!(rename(&f, &ben, &club), 403);
    assert_eq!(rename(&f, &carl, &club), 200);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_takes_over_what_they_cannot_see() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let admin = Person::new(&f, f.account).await;
    people::role(&f, f.account, "owner").await;
    let (club, own) = (add(&f, &anna, "Club"), add(&f, &anna, "Mine"));
    let_in(&f, &club, "viewer", Some(&ben)).await;
    refused(&f, &admin, &club, NOT_FOUND);
    // Its owner has it already.
    refused(&f, &anna, &club, CONFLICT);
    vanish(&f, &anna, 1).await;
    // Managing the household gives no right to it, and one without an owner is no exception.
    for calendar in [&club, &own] {
        refused(&f, &admin, calendar, NOT_FOUND);
        assert_eq!(listed(&f, &admin, calendar), None);
    }
    for calendar in [shared_id(&f), "Private".to_owned()] {
        let list = ben.rest(&f, "GET", "/calendars", "", &Value::Null).body;
        let items = list["items"].as_array().unwrap();
        let found = items
            .iter()
            .find(|one| one["id"] == *calendar || one["name"] == *calendar);
        refused(&f, &ben, found.unwrap()["id"].as_str().unwrap(), INVALID);
    }
    let read = f.token_for(ben.account, "user", "core:read calendar:read", "/api");
    let route = format!("{}{}/take-over", people::API, path(&club));
    let denied = f.rest(&read, "POST", &route, None);
    assert_eq!(denied.problem(), FORBIDDEN, "{}", denied.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn second_take_over_conflicts() {
    let f = enabled().await;
    let (anna, ben, carl) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    for person in [&ben, &carl] {
        let_in(&f, &club, "editor", Some(person)).await;
    }
    vanish(&f, &anna, 1).await;
    assert_eq!(take(&f, &ben, &club).status, 200);
    refused(&f, &carl, &club, CONFLICT);
    refused(&f, &ben, &club, CONFLICT);
    assert_eq!(listed(&f, &carl, &club).unwrap()["owner"], account(&ben));
    // It counts for him like one that he added.
    for n in 1..20 {
        add(&f, &ben, &format!("Calendar {n}"));
    }
    let more = ben.rest(&f, "POST", "/calendars", "", &json!({"name": "More"}));
    assert_eq!((more.status, more.problem()), (507, FULL));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn full_list_cannot_take_over() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let_in(&f, &club, "editor", Some(&ben)).await;
    for n in 0..20 {
        add(&f, &ben, &format!("Calendar {n}"));
    }
    vanish(&f, &anna, 1).await;
    refused(&f, &ben, &club, FULL);
    assert!(listed(&f, &ben, &club).unwrap().get("owner").is_none());
    f.stop().await;
}

/// The name is somebody else's text, so it comes last, as in the other questions about
/// calendars.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn take_over_question_says_what_it_means() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Approved by all, no question needed here");
    let_in(&f, &club, "editor", None).await;
    let input = json!({"calendar": club, "idempotency_key": "take over"});
    let question = || {
        let asked = ben.asks(&f, "take_over_calendar", &input);
        let request = &asked.body["result"]["inputRequests"];
        assert!(request.is_object(), "{}", asked.text);
        request.to_string()
    };
    vanish(&f, &anna, 1).await;
    let asked = question();
    let said = "As owner you can share and delete it: Added calendar, seen by all but guests \
                (Approved by all, no question n…)";
    assert!(asked.contains(said), "{asked}");
    f.stop().await;
}
