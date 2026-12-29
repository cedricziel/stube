//! What each person can do with a calendar that somebody else added and lets them see or
//! change. The people get their access straight in the database here.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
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
mod phone;

use household::{MARCH, demote, enabled, occurrences, shared_id};
use parity::{Fixture, Reply};
use people::{API, Person, event, let_in, role, shape};
use phone::Phone;
use serde_json::{Value, json};
use uuid::Uuid;

const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const NEW: [(&str, &str); 2] = [("If-None-Match", "*"), ("Content-Type", "text/calendar")];
const WRITES: [&str; 4] = ["write-content", "write-properties", "bind", "unbind"];

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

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

/// Ends what [`let_in`] gave to this person.
async fn shut_out(f: &Fixture, calendar: &str, who: &Person) {
    let pool = f.admin_pool().await;
    stube_sdk::db::sqlx::query(
        "DELETE FROM core.authz_tuples WHERE object_id=$1::uuid AND subject_id=$2
           AND relation<>'owner'",
    )
    .bind(calendar.rsplit(':').next())
    .bind(who.account.uuid())
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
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

fn private(f: &Fixture, who: &Person) -> String {
    let list = who.rest(f, "GET", "/calendars", "", &Value::Null);
    let items = list.body["items"].as_array().unwrap();
    let own = items.iter().find(|item| item["kind"] == "private").unwrap();
    own["id"].as_str().unwrap().to_owned()
}

/// Everything that would change something in the calendar, over REST and then MCP.
fn changes(f: &Fixture, who: &Person, calendar: &str, (id, tag): &(String, String)) -> Vec<Reply> {
    let own = who.create(f, &private(f, who), "Mine");
    let path = format!("/events/{id}");
    let mut answers = Vec::new();
    for (method, path, tag, body) in [
        ("POST", "/events".to_owned(), "", event(calendar, "New")),
        (
            "PATCH",
            path.clone(),
            tag.as_str(),
            json!({"title": "Mine"}),
        ),
        ("PUT", path.clone(), tag, json!({"ical": PICKUP})),
        ("DELETE", path.clone(), tag, Value::Null),
        (
            "DELETE",
            format!("{path}?recurrence_id=2027-03-23T10:00:00"),
            tag,
            Value::Null,
        ),
        (
            "POST",
            format!("{path}/move"),
            tag,
            json!({"calendar": private(f, who)}),
        ),
        (
            "PUT",
            format!("/events/{}", Uuid::now_v7()),
            "",
            json!({"ical": PICKUP, "calendar": calendar}),
        ),
        (
            "POST",
            format!("/events/{}/move", own.0),
            &own.1,
            json!({"calendar": calendar}),
        ),
    ] {
        answers.push(who.rest(f, method, &path, tag, &body));
    }
    let file = [("Content-Type", "text/calendar".to_owned())];
    for query in ["", "?dry_run=true"] {
        let path = format!("{API}/calendars/{}/import{query}", last(calendar));
        answers.push(f.rest_with_headers(&who.callers.0, "POST", &path, &file, Some(PICKUP)));
    }
    let global = format!("stube:calendar:event:{id}");
    for (name, input) in [
        ("create_event", event(calendar, "New")),
        (
            "update_event",
            json!({"id": global, "if_match": tag, "title": "Mine"}),
        ),
        ("delete_event", json!({"id": global, "if_match": tag})),
        (
            "move_event",
            json!({"id": global, "if_match": tag, "calendar": private(f, who)}),
        ),
        (
            "import_events",
            json!({"calendar": calendar, "ical": PICKUP, "dry_run": true}),
        ),
    ] {
        answers.push(who.confirmed(f, name, &input));
    }
    answers
}

/// What only the owner does.
fn manages(f: &Fixture, who: &Person, calendar: &str) -> Vec<Reply> {
    let path = format!("/calendars/{}", last(calendar));
    vec![
        who.rest(f, "PATCH", &path, "", &json!({"name": "Mine"})),
        who.rest(f, "PATCH", &path, "", &json!({"colour": "red"})),
        who.rest(f, "DELETE", &path, "", &Value::Null),
        who.tool(
            f,
            "update_calendar",
            &json!({"calendar": calendar, "name": "Mine"}),
        ),
    ]
}

fn all_refused(answers: &[Reply], problem: &str) {
    for (n, answer) in answers.iter().enumerate() {
        assert!(answer.text.contains(problem), "{n}: {}", answer.text);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn viewer_cannot_change_an_event() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let kept = anna.create(&f, &club, "Practice");
    let_in(&f, &club, "viewer", Some(&ben)).await;

    all_refused(&changes(&f, &ben, &club, &kept), FORBIDDEN);
    all_refused(&manages(&f, &ben, &club), FORBIDDEN);
    let read = ben.text(&f, &kept.0);
    assert_eq!(read.body["etag"], kept.1, "{}", read.text);
    let info = listed(&f, &anna, &club).unwrap();
    assert_eq!(
        (&info["name"], &info["events"]),
        (&json!("Club"), &json!(1))
    );
    // Who can take a copy: whoever can read.
    let copy = format!("/calendars/{}/export", last(&club));
    assert_eq!(ben.rest(&f, "GET", &copy, "", &Value::Null).status, 200);
    // A token that may not read learns no more than about an event that never was.
    let blind = f.token_for(ben.account, "user", "calendar:write", "/api");
    let gone = |id: &str| {
        let headers = [
            ("If-Match", kept.1.clone()),
            ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
        ];
        let path = format!("{API}/events/{id}");
        shape(
            &f.rest_with_headers(&blind, "DELETE", &path, &headers, None),
            id,
        )
    };
    assert_eq!(gone(&kept.0), gone(&Uuid::now_v7().to_string()));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn editor_cannot_share_or_rename() {
    let f = enabled().await;
    let (anna, ben, cleo) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let_in(&f, &club, "editor", Some(&ben)).await;
    all_refused(&manages(&f, &ben, &club), FORBIDDEN);
    let share = json!({"object": club, "role": "viewer", "subject": account(&cleo)});
    let shared = f.rest(&ben.callers.0, "POST", "/api/v1/shares", Some(share));
    assert!((400..500).contains(&shared.status), "{}", shared.text);
    assert_eq!(listed(&f, &cleo, &club), None);
    let info = listed(&f, &anna, &club).unwrap();
    assert_eq!(info["name"], "Club");
    assert_eq!(info["people"], json!([account(&ben)]));

    // What they can do ends with the next request, also when it was done before.
    let key = format!("\"{}\"", Uuid::now_v7());
    let practise = || {
        let headers = [
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", key.clone()),
        ];
        let (path, body) = (
            format!("{API}/events"),
            event(&club, "Practice").to_string(),
        );
        f.rest_with_headers(&ben.callers.0, "POST", &path, &headers, Some(&body))
    };
    let made = practise();
    assert_eq!(made.status, 201, "{}", made.text);
    let id = last(made.body["id"].as_str().unwrap()).to_owned();
    let kept = (id, made.headers["etag"].clone());
    shut_out(&f, &club, &ben).await;
    let_in(&f, &club, "viewer", Some(&ben)).await;
    assert_eq!((practise().status, practise().problem()), (403, FORBIDDEN));
    all_refused(&changes(&f, &ben, &club, &kept), FORBIDDEN);
    assert_eq!(ben.text(&f, &kept.0).body["etag"], kept.1);
    shut_out(&f, &club, &ben).await;
    assert_eq!(practise().status, 404);
    all_refused(&changes(&f, &ben, &club, &kept)[..1], NOT_FOUND);
    assert_eq!(ben.text(&f, &kept.0).status, 404);
    assert_eq!(anna.text(&f, &kept.0).body["etag"], kept.1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chosen_member_sees_and_others_do_not() {
    let f = enabled().await;
    let anna = member(&f).await;
    let (ben, cleo, admin) = (member(&f).await, member(&f).await, member(&f).await);
    role(&f, admin.account, "admin").await;
    let club = add(&f, &anna, "Club");
    let (id, tag) = anna.create(&f, &club, "Practice");
    let info = listed(&f, &anna, &club).unwrap();
    assert_eq!(
        (&info["seen_by"], &info["can_change"]),
        (&json!("you"), &json!(true))
    );
    assert_eq!(info["owner"], account(&anna));
    assert_eq!(info["people"], Value::Null);

    let_in(&f, &club, "viewer", Some(&ben)).await;
    for who in [&cleo, &admin] {
        assert_eq!(listed(&f, who, &club), None);
        assert_eq!(who.text(&f, &id).status, 404);
        all_refused(&manages(&f, who, &club), NOT_FOUND);
    }
    let info = listed(&f, &ben, &club).unwrap();
    assert_eq!(info["seen_by"], "people");
    assert_eq!(
        (&info["can_change"], &info["events"]),
        (&json!(false), &json!(1))
    );
    assert_eq!(info["owner"], account(&anna));
    // They publish nothing there, so nobody tells them who else reads it.
    assert_eq!(info["people"], Value::Null);
    assert_eq!(ben.text(&f, &id).body["etag"], tag);
    let mut query = MARCH.to_vec();
    query.push(("calendar", &club));
    let found = occurrences(&f, &ben.callers, &query);
    assert_eq!(
        found.body["items"][0]["title"], "Practice",
        "{}",
        found.text
    );

    let_in(&f, &club, "editor", Some(&cleo)).await;
    let info = listed(&f, &cleo, &club).unwrap();
    assert_eq!(info["can_change"], true);
    let mut people = [account(&anna), account(&ben)];
    people.sort();
    assert_eq!(info["people"], json!(people));
    // A token that may not write cannot change it, whoever holds it.
    let reader = f.token_for(cleo.account, "user", "calendar:read", "/api");
    let list = f.rest(&reader, "GET", &format!("{API}/calendars"), None);
    let items = list.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{}", list.text);
    assert!(items.iter().all(|item| item["can_change"] == false));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whole_household_without_guests() {
    let f = enabled().await;
    let (anna, ben, guest) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Children");
    let (id, _) = anna.create(&f, &club, "Swimming");
    let_in(&f, &club, "editor", None).await;
    // Also by name, which gives a guest nothing.
    let_in(&f, &club, "viewer", Some(&guest)).await;
    demote(&f, guest.account).await;

    assert_eq!(guest.text(&f, &id).status, 403);
    let folder = format!("/dav/calendar/{}/", last(&club));
    let found = guest.phone.send("PROPFIND", &folder, &[("Depth", "0")], "");
    assert_eq!(found.status, 403);
    let later = member(&f).await;
    for who in [&anna, &ben, &later] {
        let info = listed(&f, who, &club).unwrap();
        assert_eq!(info["seen_by"], "household");
        assert_eq!(
            (&info["can_change"], &info["people"]),
            (&json!(true), &Value::Null)
        );
        who.create(&f, &club, "Swimming too");
    }
    f.stop().await;
}

/// The core refuses it already now, whatever comes to the other type later.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_and_household_cannot_be_shared() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    for calendar in [private(&f, &anna), shared_id(&f)] {
        for role in ["viewer", "editor", "owner", "member"] {
            let share = json!({"object": calendar, "role": role, "subject": account(&ben)});
            let refused = f.rest(&anna.callers.0, "POST", "/api/v1/shares", Some(share));
            assert!((400..500).contains(&refused.status), "{}", refused.text);
        }
    }
    for kind in ["private", "shared"] {
        let list = anna.rest(&f, "GET", "/calendars", "", &Value::Null);
        let items = list.body["items"].as_array().unwrap();
        let item = items.iter().find(|item| item["kind"] == kind).unwrap();
        let seen_by = if kind == "private" {
            "you"
        } else {
            "household"
        };
        assert_eq!(
            (&item["seen_by"], &item["can_change"]),
            (&json!(seen_by), &json!(true))
        );
        assert_eq!(
            (&item["owner"], &item["people"]),
            (&Value::Null, &Value::Null)
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_events_stay_out_of_a_calendar_that_others_see() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let file = PICKUP.replace("BEGIN:VEVENT", "BEGIN:VEVENT\r\nCLASS:PRIVATE");
    let import = |more: &str| {
        let path = format!("{API}/calendars/{}/import?dry_run=true{more}", last(&club));
        let kind = [("Content-Type", "text/calendar".to_owned())];
        let report = f.rest_with_headers(&anna.callers.0, "POST", &path, &kind, Some(&file));
        assert_eq!(report.status, 200, "{}", report.text);
        report.body
    };
    assert_eq!(import("")["new"], 1);
    let_in(&f, &club, "viewer", Some(&ben)).await;
    let report = import("");
    assert_eq!(report["new"], 0);
    assert_eq!(report["left_out"][0]["reason"], "private");
    assert_eq!(import("&include_private=true")["new"], 1);

    f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = false"])
        .await;
    let input = json!({"calendar": club, "ical": file, "dry_run": false,
                       "include_private": true, "idempotency_key": Uuid::now_v7()});
    let asked = question(&f, &anna, "import_events", &input);
    let words = "Added calendar, seen by you and 1 other person (Club): \
                 shares private events (1), 1 new";
    assert!(asked.contains(words), "{asked}");
    f.stop().await;
}

fn question(f: &Fixture, who: &Person, tool: &str, input: &Value) -> String {
    let asked = who.asks(f, tool, input);
    let message = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    assert!(message.is_string(), "{}", asked.text);
    message.as_str().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn assistant_says_who_sees_a_shared_calendar() {
    let f = enabled().await;
    let (anna, ben, cleo) = (member(&f).await, member(&f).await, member(&f).await);
    // The name says something false, so it stands after what is true.
    let club = add(&f, &anna, "Seen only by you");
    f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = false"])
        .await;
    let words = |who: &Person| {
        let (id, tag) = who.create(&f, &private(&f, who), "Practice");
        let input = json!({"id": format!("stube:calendar:event:{id}"), "if_match": tag,
                           "calendar": club, "idempotency_key": Uuid::now_v7()});
        question(&f, who, "move_event", &input)
    };
    let_in(&f, &club, "editor", Some(&ben)).await;
    let said = "To Added calendar, seen by you and 1 other person (Seen only by you): ";
    for who in [&anna, &ben] {
        let asked = words(who);
        assert!(asked.contains(said), "{asked}");
    }
    let_in(&f, &club, "viewer", Some(&cleo)).await;
    let asked = words(&ben);
    let said = "To Added calendar, seen by you and 2 other people (Seen only by you): ";
    assert!(asked.contains(said), "{asked}");
    // Who can only see it hears nothing about the calendar before the refusal.
    let asked = words(&cleo);
    assert!(asked.contains("To another calendar: "), "{asked}");
    let_in(&f, &club, "viewer", None).await;
    let asked = words(&ben);
    let said = "To Added calendar, seen by all but guests (Seen only by you): ";
    assert!(asked.contains(said), "{asked}");
    f.stop().await;
}

const SHARES: &str = "SELECT count(*) FROM core.authz_tuples
    WHERE object_type='calendar/added' AND relation<>'owner'";

/// A change through REST, with the same key each time.
fn retried(f: &Fixture, who: &Person, method: &str, path: &str, tag: &str, body: &Value) -> Reply {
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{method}\"")),
        ("If-Match", tag.to_owned()),
    ];
    let (path, body) = (format!("{API}{path}"), body.to_string());
    f.rest_with_headers(&who.callers.0, method, &path, &headers, Some(&body))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ended_share_refuses_a_stored_answer() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let_in(&f, &club, "editor", Some(&ben)).await;
    let (one, first) = anna.create(&f, &club, "Practice");
    let rename = json!({"title": "Match"});
    let path = format!("/events/{one}");
    let renamed = retried(&f, &ben, "PATCH", &path, &first, &rename);
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    let (two, second) = anna.create(&f, &club, "Second");
    let id = json!({"id": format!("stube:calendar:event:{two}"), "if_match": second,
                    "title": "Third", "idempotency_key": "third"});
    let told = ben.asks(&f, "update_event", &id);
    assert!(told.text.contains("Third"), "{}", told.text);
    let (own, tag) = ben.create(&f, &private(&f, &ben), "Mine");
    let to = json!({"calendar": club});
    let path_own = format!("/events/{own}/move");
    let moved = retried(&f, &ben, "POST", &path_own, &tag, &to);
    assert_eq!(moved.status, 200, "{}", moved.text);

    shut_out(&f, &club, &ben).await;
    let again = retried(&f, &ben, "PATCH", &path, &first, &rename);
    assert_eq!((again.status, again.problem()), (404, NOT_FOUND));
    let again = retried(&f, &ben, "POST", &path_own, &tag, &to);
    assert_eq!((again.status, again.problem()), (404, NOT_FOUND));
    let again = ben.asks(&f, "update_event", &id);
    assert!(again.text.contains(NOT_FOUND) && !again.text.contains("Third"));
    f.stop().await;
}

/// One after the other, the answers for a calendar whose share ended and for one that never
/// was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ended_share_answers_like_an_unknown_calendar() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let (id, tag) = anna.create(&f, &club, "Practice");
    let_in(&f, &club, "editor", Some(&ben)).await;
    assert_eq!(ben.text(&f, &id).status, 200);
    shut_out(&f, &club, &ben).await;

    assert_eq!(listed(&f, &ben, &club), None);
    let nowhere = Uuid::now_v7().to_string();
    let ask = |calendar: &str, event: &str| {
        let global = format!("stube:calendar:added:{calendar}");
        let event_id = format!("stube:calendar:event:{event}");
        let input = json!({"id": event_id, "if_match": tag, "title": "Mine"});
        let copy = format!("/calendars/{calendar}/export");
        let mut answers = vec![
            ben.text(&f, event),
            ben.rest(
                &f,
                "PATCH",
                &format!("/events/{event}"),
                &tag,
                &json!({"title": "Mine"}),
            ),
            ben.rest(&f, "POST", "/events", "", &body(&global)),
            ben.rest(&f, "GET", &copy, "", &Value::Null),
            ben.tool(&f, "get_event", &json!({"id": event_id})),
            ben.tool(&f, "update_event", &input),
            ben.tool(&f, "create_event", &body(&global)),
        ];
        let folder = format!("/dav/calendar/{calendar}/");
        for (method, path) in [
            ("PROPFIND", folder.clone()),
            ("REPORT", folder.clone()),
            ("GET", format!("{folder}{event}.ics")),
        ] {
            answers.push(ben.phone.send(method, &path, &[("Depth", "0")], ""));
        }
        let shapes = answers.iter().map(|answer| {
            let (status, text, names) = shape(answer, calendar);
            (status, text.replace(event, "EVENT"), names)
        });
        shapes.collect::<Vec<_>>()
    };
    let ended = ask(last(&club), &id);
    for (n, (ended, never)) in ended.iter().zip(ask(&nowhere, &nowhere)).enumerate() {
        assert_eq!(ended, &never, "{n}");
        assert!(
            ended.0 == 404 || ended.1.contains(NOT_FOUND),
            "{n} {ended:?}"
        );
    }
    f.stop().await;
}

fn body(calendar: &str) -> Value {
    event(calendar, "Mine")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_calendar_loses_its_shares() {
    let f = enabled().await;
    let (anna, ben, guest) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let other = add(&f, &anna, "Other");
    let (id, tag) = anna.create(&f, &club, "Practice");
    for who in [Some(&ben), Some(&guest), None] {
        let_in(&f, &club, "editor", who).await;
        let_in(&f, &club, "viewer", who).await;
    }
    let_in(&f, &other, "viewer", Some(&ben)).await;
    // Someone who is a guest now cannot see it, and is named all the same.
    demote(&f, guest.account).await;

    let path = format!("/calendars/{}", last(&club));
    assert_eq!(ben.rest(&f, "DELETE", &path, "", &Value::Null).status, 403);
    assert_eq!(people::count(&f, SHARES).await, 7);
    let input = json!({"calendar": club, "idempotency_key": Uuid::now_v7()});
    let asked = question(&f, &anna, "delete_calendar", &input);
    let words = "With its 1 event, restorable for 30 days, then only for you: \
                 Added calendar, seen by all but guests (Club)";
    assert!(asked.contains(words), "{asked}");
    assert_eq!(anna.rest(&f, "DELETE", &path, "", &Value::Null).status, 204);
    assert_eq!(people::count(&f, SHARES).await, 1);
    assert_eq!(ben.text(&f, &id).status, 404);
    let restore = format!("{path}/restore");
    assert_eq!(ben.rest(&f, "POST", &restore, "", &Value::Null).status, 404);
    // Somebody was let in while it was deleted.
    let_in(&f, &club, "editor", Some(&ben)).await;
    assert_eq!(ben.text(&f, &id).status, 404);

    let back = anna.rest(&f, "POST", &restore, "", &Value::Null);
    assert_eq!(back.body["seen_by"], "you", "{}", back.text);
    assert_eq!(people::count(&f, SHARES).await, 1);
    assert_eq!(listed(&f, &ben, &club), None);
    assert_eq!(ben.text(&f, &id).status, 404);
    assert_eq!(anna.text(&f, &id).body["etag"], tag);
    f.stop().await;
}

fn may(text: &str, privilege: &str) -> bool {
    text.contains(&format!("<D:privilege><D:{privilege}/></D:privilege>"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn can_see_calendar_is_read_only_on_the_phone() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let folder = format!("/dav/calendar/{}/", last(&club));
    let file = format!("{folder}pickup.ics");
    let made = anna.phone.send("PUT", &file, &NEW, PICKUP);
    assert_eq!(made.status, 201, "{}", made.text);
    let_in(&f, &club, "viewer", Some(&ben)).await;

    let tag = made.headers["etag"].as_str();
    let saved = [("If-Match", tag), ("Content-Type", "text/calendar")];
    let other = format!("{folder}other.ics");
    for (method, path, headers, privilege, on) in [
        ("PUT", &file, &saved, "write-content", &file),
        ("PUT", &other, &NEW, "bind", &folder),
        ("DELETE", &file, &saved, "unbind", &folder),
    ] {
        let refused = ben.phone.send(method, path, headers, PICKUP);
        assert_eq!(refused.status, 403, "{method} {}", refused.text);
        let why = format!(
            "<D:need-privileges><D:resource><D:href>{on}</D:href>\
             <D:privilege><D:{privilege}/></D:privilege></D:resource></D:need-privileges>"
        );
        assert!(refused.text.contains(&why), "{method} {}", refused.text);
    }
    let colour = r#"<D:propertyupdate xmlns:D="DAV:" xmlns:A="http://apple.com/ns/ical/"><D:set><D:prop><A:calendar-color>#E0559BFF</A:calendar-color></D:prop></D:set></D:propertyupdate>"#;
    let painted = ben.phone.send("PROPPATCH", &folder, &[], colour);
    assert_eq!(painted.status, 207, "{}", painted.text);
    assert!(painted.text.contains("HTTP/1.1 403"), "{}", painted.text);
    assert!(!painted.text.contains("HTTP/1.1 200"), "{}", painted.text);

    for (path, depth) in [(folder.as_str(), "0"), ("/dav/calendar/", "1")] {
        let found = ben
            .phone
            .send("PROPFIND", path, &[("Depth", depth)], "")
            .text;
        // In the list, Household and Private come before it.
        let at = found.rfind(&format!("<D:href>{folder}</D:href>")).unwrap();
        assert!(may(&found[at..], "read"), "{found}");
        assert!(
            !WRITES.iter().any(|name| may(&found[at..], name)),
            "{found}"
        );
    }
    let read = ben.phone.send("GET", &file, &[], "");
    assert_eq!((read.status, read.headers["etag"].as_str()), (200, tag));
    let kept = anna
        .phone
        .send("PROPFIND", &folder, &[("Depth", "1")], "")
        .text;
    assert!(kept.contains(tag.trim_matches('"')) && !kept.contains("other.ics"));

    shut_out(&f, &club, &ben).await;
    let list = [("Depth", "1")];
    let left = ben.phone.send("PROPFIND", "/dav/calendar/", &list, "").text;
    assert!(
        !left.contains(last(&club)) && !left.contains("Club"),
        "{left}"
    );
    let nowhere = Uuid::now_v7().to_string();
    let unknown = format!("/dav/calendar/{nowhere}/pickup.ics");
    for method in ["GET", "PUT", "DELETE"] {
        let ended = ben.phone.send(method, &file, &saved, PICKUP);
        let never = ben.phone.send(method, &unknown, &saved, PICKUP);
        assert_eq!(ended.status, 404);
        assert_eq!(shape(&ended, last(&club)), shape(&never, &nowhere));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn can_change_calendar_lists_its_privileges() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let_in(&f, &club, "editor", Some(&ben)).await;
    let folder = format!("/dav/calendar/{}/", last(&club));
    let at = |phone: &Phone| phone.send("PROPFIND", &folder, &[("Depth", "0")], "").text;
    let found = at(&ben.phone);
    assert!(WRITES.iter().all(|name| may(&found, name)), "{found}");
    let reader = Phone::scoped(&f, ben.account, &["calendar:read"]).await;
    let found = at(&reader);
    assert!(may(&found, "read"), "{found}");
    assert!(!WRITES.iter().any(|name| may(&found, name)), "{found}");
    let file = format!("{folder}pickup.ics");
    let made = ben.phone.send("PUT", &file, &NEW, PICKUP);
    assert_eq!(made.status, 201, "{}", made.text);
    let tag = [("If-Match", made.headers["etag"].as_str())];
    assert_eq!(ben.phone.send("DELETE", &file, &tag, "").status, 204);
    f.stop().await;
}
