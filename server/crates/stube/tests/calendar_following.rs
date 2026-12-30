//! One day of a series and all following ones, through REST, MCP and a phone.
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
mod phone;

use household::{demote, enable, enabled};
use parity::{Fixture, Reply};
use people::{API, Person, count, let_in, reaches, shape};
use serde_json::{Value, json};
use uuid::Uuid;

/// The third of the five days, and the fourth, which has a time and an alarm of its own.
const DAY: &str = "2027-03-16T09:00:00Z";
const FIRST: &str = "2027-03-02T09:00:00Z";
/// The most that one event can have.
const MAX_BYTES: usize = 1 << 20;
const CONFLICT: &str = "urn:stube:problem:precondition-failed";
const EVENTS: &str = "SELECT count(*) FROM m_calendar.events";
/// Everything that a saved event can leave behind outside the calendar.
const TRACES: &str = "SELECT (SELECT count(*) FROM core.events)
    + (SELECT count(*) FROM core.activities) + (SELECT count(*) FROM core.notifications)
    + (SELECT count(*) FROM core.search_documents) + (SELECT count(*) FROM core.change_log)";

async fn member(f: &Fixture) -> Person {
    Person::new(f, f.new_member().await).await
}

fn calendar(f: &Fixture, who: &Person, kind: &str) -> String {
    let list = who.rest(f, "GET", "/calendars", "", &Value::Null);
    let items = list.body["items"].as_array().unwrap();
    let found = items.iter().find(|item| item["kind"] == kind).unwrap();
    found["id"].as_str().unwrap().to_owned()
}

fn add(f: &Fixture, who: &Person, name: &str) -> String {
    let made = who.rest(f, "POST", "/calendars", "", &json!({"name": name}));
    assert_eq!(made.status, 201, "{}", made.text);
    made.body["id"].as_str().unwrap().to_owned()
}

fn last(id: &Value) -> String {
    id.as_str().unwrap().rsplit(':').next().unwrap().to_owned()
}

fn alarm(trigger: &str) -> String {
    format!(
        "BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:{trigger}\r\nDESCRIPTION:Choir\r\nEND:VALARM\r\n"
    )
}

/// Five Tuesdays in March. The fourth is an hour later. `alarms` are of the series and of
/// that day.
fn choir([series, day]: [&str; 2], more: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//Phone//EN\r\n\
         BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20270101T000000Z\r\nSUMMARY:Choir\r\n\
         DTSTART:20270302T090000Z\r\nDTEND:20270302T100000Z\r\nRRULE:FREQ=WEEKLY;COUNT=5\r\n\
         {more}{series}END:VEVENT\r\n\
         BEGIN:VEVENT\r\nUID:{uid}\r\nRECURRENCE-ID:20270323T090000Z\r\n\
         DTSTAMP:20270101T000000Z\r\nSUMMARY:Choir in the hall\r\n\
         DTSTART:20270323T100000Z\r\nDTEND:20270323T110000Z\r\n{day}END:VEVENT\r\n\
         END:VCALENDAR\r\n",
        uid = Uuid::now_v7(),
    )
}

/// A stored series: the last part of its ID, and its revision.
fn save(f: &Fixture, who: &Person, calendar: &str, ical: &str) -> (String, String) {
    let id = Uuid::now_v7().to_string();
    let body = json!({"calendar": calendar, "ical": ical});
    let saved = who.rest(f, "PUT", &format!("/events/{id}"), "", &body);
    assert_eq!(saved.status, 200, "{}", saved.text);
    (id, saved.headers["etag"].clone())
}

fn series(f: &Fixture, who: &Person, calendar: &str) -> (String, String) {
    save(f, who, calendar, &choir(["", ""], ""))
}

fn from_day(mut change: Value) -> Value {
    change["recurrence_id"] = DAY.into();
    change["and_following"] = true.into();
    change
}

fn on((id, tag): &(String, String), more: Value) -> Value {
    let mut args = more;
    args["id"] = format!("stube:calendar:event:{id}").into();
    args["if_match"] = tag.as_str().into();
    args
}

fn change(f: &Fixture, who: &Person, (id, tag): &(String, String), body: Value) -> Reply {
    who.rest(f, "PATCH", &format!("/events/{id}"), tag, &from_day(body))
}

fn query(id: &str) -> String {
    format!("/events/{id}?recurrence_id={DAY}&and_following=true")
}

/// The starts and titles in March that this person sees, in order.
fn days(f: &Fixture, who: &Person) -> Vec<(String, String)> {
    let path = "/occurrences?from=2027-03-01&to=2027-04-01&time_zone=UTC";
    let listed = who.rest(f, "GET", path, "", &Value::Null);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let day = |item: &Value| (text(&item["start"]), text(&item["title"]));
    items.iter().map(day).collect()
}

fn titles(f: &Fixture, who: &Person) -> Vec<String> {
    days(f, who).into_iter().map(|(_, title)| title).collect()
}

/// What the assistant asks, without the title of the tool. `None` when the call ran.
fn asked(f: &Fixture, who: &Person, tool: &str, args: &Value) -> Option<String> {
    let mut args = args.clone();
    args["idempotency_key"] = Uuid::now_v7().to_string().into();
    let reply = who.asks(f, tool, &args);
    let message = &reply.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    let Some(message) = message.as_str() else {
        assert_eq!(reply.body["result"]["isError"], false, "{}", reply.text);
        return None;
    };
    let (_, text) = message.split_once(": \"").unwrap();
    Some(text.split_once('"').unwrap().0.to_owned())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_else_splits_a_private_series() {
    let f = enabled().await;
    let (anna, ben, guest) = (member(&f).await, member(&f).await, member(&f).await);
    demote(&f, guest.account).await;
    let private = calendar(&f, &anna, "private");
    let club = add(&f, &anna, "Club");
    let_in(&f, &club, "viewer", Some(&ben)).await;
    let own = series(&f, &anna, &private);
    let seen = series(&f, &anna, &club);
    let nobody = (Uuid::now_v7().to_string(), own.1.clone());
    let new = json!({"title": "Clinic"});
    let answers = |who: &Person, event: &(String, String)| {
        let (id, tag) = event;
        let rest = [
            change(&f, who, event, new.clone()),
            who.rest(&f, "DELETE", &query(id), tag, &Value::Null),
            who.rest(&f, "GET", &query(id), "", &Value::Null),
        ];
        let read = json!({"id": format!("stube:calendar:event:{id}")});
        let tools = [
            who.confirmed(&f, "update_event", &on(event, from_day(new.clone()))),
            who.confirmed(&f, "delete_event", &on(event, from_day(json!({})))),
            who.tool(&f, "get_event", &from_day(read)),
        ];
        (rest, tools)
    };

    // To another member it is an event that does not exist.
    let (hidden, tools) = answers(&ben, &own);
    let (unknown, no_tools) = answers(&ben, &nobody);
    for (hidden, unknown) in hidden.iter().zip(&unknown) {
        assert_eq!(hidden.status, 404, "{}", hidden.text);
        assert_eq!(shape(hidden, &own.0), shape(unknown, &nobody.0));
    }
    for (hidden, unknown) in tools.iter().zip(&no_tools) {
        assert!(hidden.text.contains(":not-found"), "{}", hidden.text);
        assert!(unknown.text.contains(":not-found"), "{}", unknown.text);
    }
    // Who may only see a calendar changes nothing in it.
    let ([changed, deleted, read], tools) = answers(&ben, &seen);
    assert_eq!(
        [changed.status, deleted.status, read.status],
        [403, 403, 200]
    );
    for refused in &tools[..2] {
        assert!(refused.text.contains(":forbidden"), "{}", refused.text);
    }
    let (refused, tools) = answers(&guest, &own);
    for reply in &refused {
        assert_eq!(reply.status, 403, "{}", reply.text);
    }
    for reply in &tools {
        assert_ne!(reply.body["result"]["isError"], false, "{}", reply.text);
        assert!(!reply.text.contains("Choir"), "{}", reply.text);
    }
    // Nor does the same person in another household.
    enable(&f, f.other).await;
    f.join_other().await;
    let shared = f.token("user", "calendar:read calendar:write", "/api", f.other);
    let away = f.rest(&shared, "GET", &format!("{API}{}", query(&own.0)), None);
    assert_eq!(away.status, 404, "{}", away.text);

    for (id, tag) in [&own, &seen] {
        assert_eq!(anna.text(&f, id).body["etag"], *tag);
    }
    assert_eq!(count(&f, EVENTS).await, 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_private_series_goes_on_in_private() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let private = calendar(&f, &anna, "private");
    let before = count(&f, TRACES).await;
    let own = series(&f, &anna, &private);
    reaches(&f, TRACES, before + 1).await;
    let split = change(&f, &anna, &own, json!({"title": "Clinic"}));
    assert_eq!(split.status, 200, "{}", split.text);
    // Nothing but the search document of the second event.
    reaches(&f, TRACES, before + 2).await;
    assert_eq!(split.body["event"]["calendar"], private);
    let new = last(&split.body["id"]);
    assert_ne!(new, own.0);
    assert_eq!(
        titles(&f, &anna),
        ["Choir", "Choir", "Clinic", "Choir in the hall", "Clinic"]
    );

    let nobody = Uuid::now_v7().to_string();
    let unknown = ben.text(&f, &nobody);
    for id in [&own.0, &new] {
        let hidden = ben.text(&f, id);
        assert_eq!(hidden.status, 404, "{}", hidden.text);
        assert_eq!(shape(&hidden, id), shape(&unknown, &nobody));
    }
    assert_eq!(titles(&f, &ben), [""; 0]);
    let pool = f.admin_pool().await;
    let audiences: Vec<(String, String)> = stube_sdk::db::sqlx::query_as(
        "SELECT DISTINCT audience_kind, audience_id::text FROM core.search_documents
         WHERE kind='calendar/event'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    assert_eq!(audiences.len(), 1, "{audiences:?}");
    for word in ["Clinic", "Choir"] {
        let path = format!("/api/v1/search?mode=lexical&query={word}");
        let found = f.rest(&ben.callers.0, "GET", &path, None);
        assert_eq!(found.body["items"], json!([]), "{}", found.text);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_caller_who_may_not_read_learns_nothing() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let one = series(&f, &anna, &calendar(&f, &anna, "shared"));
    let scopes = "core:read calendar:write";
    let writer = f.token("user", scopes, "/api", f.home);
    let send = |method: &str, path: &str, tag: &str, body: Option<&str>| {
        let headers = [
            ("If-Match", tag.to_owned()),
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
        ];
        f.rest_with_headers(&writer, method, &format!("{API}{path}"), &headers, body)
    };
    let (missing, stale) = (
        Uuid::now_v7().to_string(),
        format!("\"{}\"", Uuid::now_v7()),
    );
    let no_day = format!(
        "/events/{}?recurrence_id=2027-03-17T09:00:00Z&and_following=true",
        one.0
    );
    let refused = [
        send("DELETE", &query(&missing), &stale, None),
        send("DELETE", &query(&one.0), &stale, None),
        send("DELETE", &no_day, &one.1, None),
    ];
    for reply in &refused {
        assert_eq!(reply.status, 412, "{}", reply.text);
        assert_eq!(reply.text, refused[0].text);
    }
    // A change shows the event.
    let body = from_day(json!({"title": "Clinic"})).to_string();
    for id in [&one.0, &missing] {
        let reply = send("PATCH", &format!("/events/{id}"), &one.1, Some(&body));
        assert_eq!(reply.status, 403, "{}", reply.text);
        assert!(!reply.text.contains("Choir"), "{}", reply.text);
    }
    // Whoever holds the revision can still delete.
    let left = send("DELETE", &query(&one.0), &one.1, None);
    assert_eq!((left.status, left.text.as_str()), (204, ""));
    assert_eq!(anna.text(&f, &one.0).body["etag"], left.headers["etag"]);
    assert_eq!(titles(&f, &anna), ["Choir", "Choir"]);

    // Nor that a series with two rules cannot be split, which a reader is told. It is shown on
    // its first day only.
    let shared = calendar(&f, &anna, "shared");
    let rules = choir(["", ""], "RRULE:FREQ=MONTHLY;COUNT=2\r\n");
    let whole = save(&f, &anna, &shared, &rules);
    let path = format!(
        "/events/{}?recurrence_id={FIRST}&and_following=true",
        whole.0
    );
    let told = anna.rest(&f, "DELETE", &path, &whole.1, &Value::Null);
    assert_eq!(told.status, 400, "{}", told.text);
    let hidden = send("DELETE", &path, &whole.1, None);
    assert_eq!(hidden.status, 412, "{}", hidden.text);
    assert_eq!(hidden.text, refused[0].text);
    assert_eq!(anna.text(&f, &whole.0).body["etag"], whole.1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_series_goes_on_the_same_through_rest_and_mcp() {
    let f = enabled().await;
    let anna = member(&f).await;
    let private = calendar(&f, &anna, "private");
    let [one, two] = [1, 2].map(|_| series(&f, &anna, &private));
    let read = anna.rest(&f, "GET", &query(&one.0), "", &Value::Null);
    assert_eq!(read.status, 200, "{}", read.text);
    // The series from that day on, with the days that are left.
    assert_eq!(
        read.body["event"]["start"]["date_time"],
        "2027-03-16T09:00:00"
    );
    assert_eq!(read.body["event"]["repeat"]["count"], 3);
    let id = format!("stube:calendar:event:{}", one.0);
    let same = anna.tool(&f, "get_event", &from_day(json!({"id": id})));
    assert_eq!(same.structured(), &read.body, "{}", same.text);

    let new = json!({"title": "Band"});
    let rest = change(&f, &anna, &one, new.clone());
    assert_eq!(rest.status, 200, "{}", rest.text);
    let tool = anna.confirmed(&f, "update_event", &on(&two, from_day(new)));
    for (old, saved) in [(&one, &rest.body), (&two, tool.structured())] {
        assert_eq!(saved["event"]["title"], "Band");
        assert_eq!(saved["event"]["repeat"]["count"], 3);
        assert_eq!(last(&saved["ended"]["id"]), old.0);
        let ended = anna.text(&f, &old.0);
        assert_eq!(ended.body["etag"], saved["ended"]["etag"]);
        let goes_on = anna.text(&f, &last(&saved["id"]));
        assert_eq!(goes_on.body["etag"], saved["etag"]);
        assert!(
            goes_on.body["ical"]
                .as_str()
                .unwrap()
                .contains("in the hall")
        );
    }
    // The header is about the event in the path.
    assert_eq!(rest.headers["etag"], rest.body["ended"]["etag"]);

    // Deleting from that day on leaves the days before it, or nothing.
    let old = (
        last(&rest.body["ended"]["id"]),
        rest.headers["etag"].clone(),
    );
    let day = "2027-03-09T09:00:00Z";
    let path = format!("/events/{}?recurrence_id={day}&and_following=true", old.0);
    let left = anna.rest(&f, "DELETE", &path, &old.1, &Value::Null);
    assert_eq!(left.status, 204, "{}", left.text);
    let all = format!("/events/{}?recurrence_id={FIRST}&and_following=true", old.0);
    let none = anna.rest(&f, "DELETE", &all, &left.headers["etag"], &Value::Null);
    assert_eq!(none.status, 204, "{}", none.text);
    assert!(!none.headers.contains_key("etag"));
    assert_eq!(anna.text(&f, &old.0).status, 404);

    let args = on(
        &(
            two.0.clone(),
            tool.structured()["ended"]["etag"].as_str().unwrap().into(),
        ),
        json!({"recurrence_id": day, "and_following": true}),
    );
    let left = anna.confirmed(&f, "delete_event", &args);
    assert_eq!(
        left.structured()["etag"],
        anna.text(&f, &two.0).body["etag"]
    );

    // On the first day it is the whole event, and it stays one.
    let first = json!({"title": "Band", "recurrence_id": FIRST, "and_following": true});
    let three = series(&f, &anna, &private);
    let whole = anna.rest(
        &f,
        "PATCH",
        &format!("/events/{}", three.0),
        &three.1,
        &first,
    );
    assert_eq!(whole.status, 200, "{}", whole.text);
    assert_eq!(last(&whole.body["id"]), three.0);
    assert!(whole.body.get("ended").is_none(), "{}", whole.text);
    assert_eq!(whole.headers["etag"], whole.body["etag"]);

    // It needs the day.
    let tag = &whole.headers["etag"];
    let no_day = json!({"title": "No", "and_following": true});
    let path = format!("/events/{}", three.0);
    let bare = format!("{path}?and_following=true");
    for reply in [
        anna.rest(&f, "PATCH", &path, tag, &no_day),
        anna.rest(&f, "DELETE", &bare, tag, &Value::Null),
        anna.rest(&f, "GET", &bare, "", &Value::Null),
    ] {
        assert_eq!(reply.status, 400, "{}", reply.text);
        assert!(reply.text.contains("and_following"), "{}", reply.text);
    }
    let three = (three.0, tag.clone());
    for (tool, args) in [
        ("update_event", no_day),
        ("delete_event", json!({"and_following": true})),
    ] {
        let reply = anna.confirmed(&f, tool, &on(&three, args));
        assert!(reply.text.contains(":validation"), "{}", reply.text);
    }
    assert_eq!(anna.text(&f, &three.0).body["etag"], three.1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_people_split_one_series_once() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let shared = calendar(&f, &anna, "shared");
    let before = count(&f, TRACES).await;
    // Several rounds, because the two do not always meet.
    for round in 1..=5 {
        let one = series(&f, &anna, &shared);
        let answers = std::thread::scope(|scope| {
            let calls = [(&anna, "Band"), (&ben, "Clinic")].map(|(who, title)| {
                let (f, one) = (&f, &one);
                scope.spawn(move || change(f, who, one, json!({"title": title})))
            });
            calls.map(|call| call.join().unwrap())
        });
        let mut codes = answers.each_ref().map(|reply| reply.status);
        codes.sort_unstable();
        assert_eq!(codes, [200, 412]);
        let failed = answers.iter().find(|reply| reply.status == 412).unwrap();
        assert_eq!(failed.problem(), CONFLICT);
        // Two events and their two documents, and nothing of the one that failed.
        assert_eq!(count(&f, EVENTS).await, 2 * round);
        reaches(&f, TRACES, before + 2 * round).await;
        assert_eq!(i64::try_from(titles(&f, &anna).len()).unwrap(), 5 * round);
    }
    // Later, from the same old revision, too.
    let one = series(&f, &anna, &shared);
    assert_eq!(
        change(&f, &anna, &one, json!({"title": "Band"})).status,
        200
    );
    let late = ben.confirmed(
        &f,
        "update_event",
        &on(&one, from_day(json!({"title": "No"}))),
    );
    assert!(late.text.contains(CONFLICT), "{}", late.text);
    assert_eq!(count(&f, EVENTS).await, 12);
    reaches(&f, TRACES, before + 12).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_limit_keeps_the_series_whole() {
    let f = enabled().await;
    let anna = member(&f).await;
    let private = calendar(&f, &anna, "private");
    let none = count(&f, TRACES).await;
    // As large as an event can be: the end of the series no longer fits.
    let line = format!("X-NOTE:{}\r\n", "a".repeat(60));
    let base = choir(["", ""], "").len();
    let room = MAX_BYTES - base;
    let full = line.repeat(room / line.len() - 1);
    let rest = room - full.len();
    let more = format!("{full}X-NOTE:{}\r\n", "a".repeat(rest - 9));
    let large = save(&f, &anna, &private, &choir(["", ""], &more));
    let one = series(&f, &anna, &private);
    let before = anna.text(&f, &one.0).body;
    let traces = none + 2;
    reaches(&f, TRACES, traces).await;
    let refused = change(
        &f,
        &anna,
        &large,
        json!({"title": "A longer title than before"}),
    );
    assert_eq!(refused.status, 413, "{}", refused.text);
    assert_eq!(anna.text(&f, &large.0).body["etag"], large.1);

    let pool = f.admin_pool().await;
    stube_sdk::db::sqlx::query(
        "INSERT INTO m_calendar.events(household_id,id,href,uid,etag,payload,calendar_id)
         SELECT $1,gen_random_uuid(),'full-' || n,'full-' || n,gen_random_uuid(),'x',$2
         FROM generate_series(1,19998) AS n",
    )
    .bind(f.home)
    .bind(Uuid::parse_str(&last(&json!(private))).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    let full = change(&f, &anna, &one, json!({"title": "Band"}));
    assert_eq!(full.status, 507, "{}", full.text);
    let tool = anna.confirmed(
        &f,
        "update_event",
        &on(&one, from_day(json!({"title": "Band"}))),
    );
    assert!(tool.text.contains(":insufficient-storage"), "{}", tool.text);
    assert_eq!(anna.text(&f, &one.0).body, before);
    assert_eq!(count(&f, EVENTS).await, 20_000);
    assert_eq!(count(&f, TRACES).await, traces);
    // Without a new event there is no limit.
    let left = anna.rest(&f, "DELETE", &query(&one.0), &one.1, &Value::Null);
    assert_eq!(left.status, 204, "{}", left.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_makes_one_new_event_and_shows_it_only_with_access() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let_in(&f, &club, "editor", Some(&ben)).await;
    let [one, two] = [1, 2].map(|_| series(&f, &anna, &club));
    let headers = [
        ("If-Match", one.1.clone()),
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", "\"once\"".to_owned()),
    ];
    let body = from_day(json!({"title": "Band"})).to_string();
    let path = format!("{API}/events/{}", one.0);
    let rest = || f.rest_with_headers(&ben.callers.0, "PATCH", &path, &headers, Some(&body));
    let mut args = on(&two, from_day(json!({"title": "Band"})));
    args["idempotency_key"] = "once-by-tool".into();
    let tool = || ben.confirmed(&f, "update_event", &args);

    let (first, called) = (rest(), tool());
    assert_eq!(first.status, 200, "{}", first.text);
    assert_eq!(
        called.structured()["event"]["title"],
        "Band",
        "{}",
        called.text
    );
    let new = last(&first.body["id"]);
    let again = rest();
    assert!(again.idempotency_replayed());
    assert_eq!(again.body, first.body);
    assert_eq!(again.headers["etag"], first.headers["etag"]);
    assert_eq!(tool().structured(), called.structured());
    assert_eq!(count(&f, EVENTS).await, 4);

    let pool = f.admin_pool().await;
    stube_sdk::db::sqlx::query(
        "DELETE FROM core.authz_tuples WHERE object_type='calendar/added' AND subject_id=$1",
    )
    .bind(ben.account.uuid())
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    let denied = rest();
    assert_eq!(denied.status, 404, "{}", denied.text);
    for reply in [denied, tool()] {
        for hidden in ["Band", "Choir", &new] {
            assert!(!reply.text.contains(hidden), "{}", reply.text);
        }
    }
    assert_eq!(count(&f, EVENTS).await, 4);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_with_an_old_tag_gets_both_parts() {
    const COLLECTION: &str = "/dav/calendar/private/";
    let f = enabled().await;
    let anna = member(&f).await;
    let private = calendar(&f, &anna, "private");
    let one = series(&f, &anna, &private);
    let list = || {
        let depth = [("Depth", "1")];
        anna.phone.send("PROPFIND", COLLECTION, &depth, "").text
    };
    // What a phone keeps to see that it has to list the calendar again.
    let tag = || {
        let ask = r#"<D:propfind xmlns:D="DAV:"><D:prop><S:getctag xmlns:S="http://calendarserver.org/ns/"/></D:prop></D:propfind>"#;
        let depth = [("Depth", "0")];
        let found = anna.phone.send("PROPFIND", COLLECTION, &depth, ask).text;
        let (_, rest) = found.split_once("getctag").unwrap();
        rest.split('<').next().unwrap().to_owned()
    };
    let (old, before) = (tag(), list());
    let split = change(&f, &anna, &one, json!({"title": "Band"}));
    assert_eq!(split.status, 200, "{}", split.text);
    let after = list();
    assert_ne!(tag(), old);
    // Both are new to a phone that compares its list.
    let mut found = Vec::new();
    for (id, etag) in [
        (&split.body["ended"]["id"], &split.body["ended"]["etag"]),
        (&split.body["id"], &split.body["etag"]),
    ] {
        let etag = etag.as_str().unwrap();
        assert!(after.contains(etag.trim_matches('"')), "{after}");
        assert!(!before.contains(etag.trim_matches('"')), "{before}");
        let file = format!("{COLLECTION}{}.ics", last(id));
        let text = anna.phone.send("GET", &file, &[], "");
        assert_eq!((text.status, text.headers["etag"].as_str()), (200, etag));
        found.push(text.text);
    }
    let [ended, goes_on] = &found[..] else {
        unreachable!()
    };
    assert!(ended.contains("SUMMARY:Choir\r\n") && !ended.contains("in the hall"));
    assert!(goes_on.contains("SUMMARY:Band\r\n") && goes_on.contains("in the hall"));
    let uid = |text: &str| text.split("UID:").nth(1).unwrap()[..36].to_owned();
    assert_ne!(uid(ended), uid(goes_on));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_question_names_the_day() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let one = series(&f, &anna, &calendar(&f, &anna, "shared"));
    let ben = member(&f).await;
    let hidden = series(&f, &ben, &calendar(&f, &ben, "private"));
    f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = false"])
        .await;
    let writer = Person {
        callers: (
            String::new(),
            f.token("agent", "core:read calendar:write", "/mcp", f.home),
        ),
        ..Person::new(&f, f.account).await
    };
    let nobody = (Uuid::now_v7().to_string(), one.1.clone());
    for (tool, change) in [
        ("update_event", json!({"title": "Band"})),
        ("delete_event", json!({})),
    ] {
        let args = from_day(change);
        assert_eq!(
            asked(&f, &anna, tool, &on(&one, args.clone())).unwrap(),
            "All days from 16 March 2027, 09:00 (UTC) on, in Household: Choir"
        );
        assert_eq!(
            asked(&f, &ben, tool, &on(&hidden, args.clone())).unwrap(),
            "All days from 16 March 2027, 09:00 (UTC) on, in Private: Choir"
        );
        for (who, event) in [
            (&writer, &one),
            (&writer, &nobody),
            (&writer, &hidden),
            (&anna, &nobody),
            (&anna, &hidden),
        ] {
            assert_eq!(
                asked(&f, who, tool, &on(event, args.clone())).unwrap(),
                "One day and all following ones"
            );
        }
        let mut none = args;
        none["recurrence_id"] = "2027-03-17T09:00:00Z".into();
        assert_eq!(
            asked(&f, &anna, tool, &on(&one, none)).unwrap(),
            "One day and all following ones, in Household: Choir"
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_series_that_rings_for_others_always_asks() {
    let f = enabled().await;
    let anna = member(&f).await;
    let [shared, private] = ["shared", "private"].map(|kind| calendar(&f, &anna, kind));
    let (ten, five) = (alarm("-PT10M"), alarm("-PT5M"));
    let new = || from_day(json!({"title": "Band"}));
    let day = "All days from 16 March 2027, 09:00 (UTC) on: Choir";
    let rings = |words: &str| {
        Some(format!(
            "Household, seen by all but guests: Reminder {words}, for them too: {day}"
        ))
    };
    // Anna lets the assistant change things without asking. Also a reminder that only one of
    // the changed days has rings in the new event.
    for (alarms, words) in [
        ([&ten[..], ""], "10 minutes before"),
        (["", &five], "5 minutes before"),
        ([&ten, &five], "10 minutes before and 1 more"),
    ] {
        let one = save(&f, &anna, &shared, &choir(alarms, ""));
        assert_eq!(
            asked(&f, &anna, "update_event", &on(&one, new())),
            rings(words)
        );
        let bare = anna.tool(&f, "update_event", &on(&one, new()));
        assert!(bare.text.contains("confirmation-required"), "{}", bare.text);
        // Taking them off the series does not take them off its changed day.
        let mut quiet = new();
        quiet["reminders"] = json!([]);
        let words = (!alarms[1].is_empty()).then_some("5 minutes before");
        assert_eq!(
            asked(&f, &anna, "update_event", &on(&one, quiet)),
            words.and_then(rings)
        );
        if words.is_some() {
            assert_eq!(anna.text(&f, &one.0).body["etag"], one.1);
        }
    }
    // A changed day before the split does not go along.
    let early = choir(["", &five], "").replace("20270323T", "20270309T");
    let one = save(&f, &anna, &shared, &early);
    assert_eq!(asked(&f, &anna, "update_event", &on(&one, new())), None);
    // What nobody else has does not ask, and neither does a deletion.
    let own = save(&f, &anna, &private, &choir([&ten, &five], ""));
    assert_eq!(asked(&f, &anna, "update_event", &on(&own, new())), None);
    let one = save(&f, &anna, &shared, &choir([&ten, &five], ""));
    let deleted = on(&one, from_day(json!({})));
    let said = asked(&f, &anna, "delete_event", &deleted);
    assert!(said.is_none_or(|said| !said.contains("Reminder")));
    f.stop().await;
}
