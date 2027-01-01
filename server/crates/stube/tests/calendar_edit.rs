//! Creating, changing and deleting events by their fields, through REST and MCP.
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

use household::{MARCH, callers, demote, enable, enabled, occurrences, shared_id};
use parity::{Fixture, Reply};
use serde_json::{Value, json};

const CALENDARS: &str = "/api/calendar/v1/calendars";
const EVENTS: &str = "/api/calendar/v1/events";

/// The ID of the household's calendar, the same through both.
fn shared(f: &Fixture, (rest, agent): &(String, String)) -> String {
    let listed = f.rest(rest, "GET", CALENDARS, None);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let tool = f.mcp_call(agent, "calendar_list_calendars", &json!({}));
    assert_eq!(tool.structured(), &listed.body, "{}", tool.text);
    let items = listed.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["kind"], "shared");
    assert_eq!(items[1]["kind"], "private");
    items[0]["id"].as_str().unwrap().to_owned()
}

fn choir(calendar: &str) -> Value {
    json!({
        "calendar": calendar,
        "title": "Choir; new songs",
        "start": {"date_time": "2027-03-23T19:30:00", "time_zone": "Europe/Berlin"},
        "end": {"date_time": "2027-03-23T21:00:00", "time_zone": "Europe/Berlin"},
        "repeat": {"frequency": "weekly", "interval": 1, "weekdays": ["tu"], "count": 3},
        "location": "Example Street 1, Berlin",
        "notes": "Bring water\nand the folder",
    })
}

fn create(f: &Fixture, token: &str, key: &str, event: &Value) -> Reply {
    f.rest_with_idempotency(token, "POST", EVENTS, Some(event.clone()), key)
}

fn tool(f: &Fixture, token: &str, name: &str, key: &str, input: &Value) -> Reply {
    let mut input = input.clone();
    input["idempotency_key"] = key.into();
    f.mcp_call(token, name, &input)
}

fn ids(f: &Fixture, token: &str) -> usize {
    let listed = f.rest(token, "GET", EVENTS, None);
    listed.body["ids"].as_array().unwrap().len()
}

fn uuid(id: &Value) -> &str {
    id.as_str().unwrap().rsplit(':').next().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_event_parity() {
    let f = enabled().await;
    let who = callers(&f);
    let calendar = shared(&f, &who);
    let event = choir(&calendar);
    let rest = create(&f, &who.0, "rest", &event);
    assert_eq!(rest.status, 201, "{}", rest.text);
    let mcp = tool(&f, &who.1, "calendar_create_event", "mcp", &event);
    let mut files = Vec::new();
    for saved in [&rest.body, mcp.structured()] {
        assert_eq!(saved["event"], event, "{saved}");
        let read = f.rest(
            &who.0,
            "GET",
            &format!("{EVENTS}/{}", uuid(&saved["id"])),
            None,
        );
        assert_eq!(read.body["etag"], saved["etag"]);
        let file = read.body["ical"].as_str().unwrap().to_owned();
        let own = |line: &&str| !line.starts_with("UID:") && !line.starts_with("DTSTAMP:");
        files.push(
            file.lines()
                .filter(own)
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(files[0], files[1]);
    assert_eq!(rest.headers["etag"], rest.body["etag"].as_str().unwrap());
    let place = format!("{EVENTS}/{}", uuid(&rest.body["id"]));
    assert_eq!(rest.headers["location"], place);

    // Three days of each, and each says in which calendar it is.
    let mut query = MARCH.to_vec();
    query[1].1 = "2027-05-01";
    query.push(("calendar", &calendar));
    let days = occurrences(&f, &who, &query);
    let items = days.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 6, "{}", days.text);
    assert!(items.iter().all(|day| day["calendar"] == calendar.as_str()));
    assert_eq!(items[2]["start"], "2027-03-30T19:30:00+02:00");
    let unknown = calendar.replace(uuid(&json!(calendar)), &uuid::Uuid::now_v7().to_string());
    query[3].1 = &unknown;
    assert_eq!(occurrences(&f, &who, &query).status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_needs_a_calendar() {
    let f = enabled().await;
    let who = callers(&f);
    let calendar = shared(&f, &who);
    f.join_other().await;
    enable(&f, f.other).await;
    let scopes = "core:read calendar:read calendar:write";
    let away = f.token("user", scopes, "/api", f.other);
    let foreign = f.rest(&away, "GET", CALENDARS, None).body["items"][0]["id"].clone();
    assert_ne!(foreign, calendar.as_str());

    let mut unnamed = choir(&calendar);
    unnamed.as_object_mut().unwrap().remove("calendar");
    let change = |field: &str, value: Value| {
        let mut event = choir(&calendar);
        event[field] = value;
        event
    };
    let unknown = format!("stube:calendar:calendar:{}", uuid::Uuid::now_v7());
    let floating = json!({"date_time": "2027-03-23T19:30:00"});
    for (n, (event, status, pointer)) in [
        (unnamed, 400, ""),
        (change("calendar", foreign), 404, ""),
        (change("calendar", unknown.into()), 404, ""),
        (change("calendar", "shared".into()), 404, ""),
        (change("title", " ".into()), 400, "/title"),
        (change("reminder", 5.into()), 400, ""),
        (change("start", floating), 400, "/start"),
        (change("end", json!({"date": "2027-03-24"})), 400, "/end"),
        (change("end", json!({"date": "soon"})), 400, "/end"),
        (
            change(
                "repeat",
                json!({"frequency": "daily", "count": 3, "until": "2027-04-01"}),
            ),
            400,
            "/repeat/count",
        ),
        (
            change("repeat", json!({"frequency": "custom"})),
            400,
            "/repeat/frequency",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let rest = create(&f, &who.0, &format!("r{n}"), &event);
        assert_eq!(rest.status, status, "{event} {}", rest.text);
        if status == 400 {
            assert_eq!(rest.problem(), "urn:stube:problem:validation");
            assert_eq!(rest.body["errors"][0]["pointer"], pointer, "{}", rest.text);
        } else {
            assert_eq!(rest.problem(), "urn:stube:problem:not-found");
        }
        let mcp = tool(
            &f,
            &who.1,
            "calendar_create_event",
            &format!("m{n}"),
            &event,
        );
        // The host checks the schema before the module sees the call.
        assert!(
            mcp.text.contains(rest.problem()) || (status == 400 && mcp.text.contains("rror")),
            "{}",
            mcp.text
        );
    }
    assert_eq!(ids(&f, &who.0), 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_cannot_create() {
    let f = enabled().await;
    let who = callers(&f);
    let event = choir(&shared(&f, &who));
    for (scopes, path, status) in [
        ("core:read calendar:read", EVENTS, 403),
        ("core:read calendar:write", CALENDARS, 403),
    ] {
        let token = f.token("user", scopes, "/api", f.home);
        let (method, body) = if path == EVENTS {
            ("POST", Some(event.clone()))
        } else {
            ("GET", None)
        };
        let refused = f.rest_with_idempotency(&token, method, path, body, "scope");
        assert_eq!(refused.status, status, "{}", refused.text);
    }
    demote(&f, f.account).await;
    // An unreadable event gets the same answer: access is decided first.
    for (key, event) in [("one", event), ("two", json!({"title": 1}))] {
        let rest = create(&f, &who.0, key, &event);
        assert_eq!(rest.status, 403, "{}", rest.text);
        assert_eq!(rest.problem(), "urn:stube:problem:forbidden");
    }
    let mcp = tool(&f, &who.1, "calendar_create_event", "guest", &choir("any"));
    assert!(mcp.text.contains("\"status\":403"), "{}", mcp.text);
    let listed = f.rest(&who.0, "GET", CALENDARS, None);
    assert_eq!(listed.problem(), "urn:stube:problem:forbidden");
    let mcp = f.mcp_call(&who.1, "calendar_list_calendars", &json!({}));
    assert!(mcp.text.contains("\"status\":403"), "{}", mcp.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_retry_after_revocation() {
    let f = enabled().await;
    let who = callers(&f);
    let event = choir(&shared(&f, &who));
    let first = create(&f, &who.0, "once", &event);
    let again = create(&f, &who.0, "once", &event);
    assert_eq!(again.status, 201);
    assert!(again.idempotency_replayed());
    assert_eq!(again.body, first.body);
    assert_eq!(again.headers["location"], first.headers["location"]);
    let made = tool(&f, &who.1, "calendar_create_event", "agent", &event);
    let repeated = tool(&f, &who.1, "calendar_create_event", "agent", &event);
    assert_eq!(made.structured(), repeated.structured());
    assert_ne!(made.structured()["id"], first.body["id"], "{}", made.text);
    assert_eq!(ids(&f, &who.0), 2);

    demote(&f, f.account).await;
    let denied = create(&f, &who.0, "once", &event);
    assert_eq!(denied.status, 403);
    assert!(!denied.idempotency_replayed());
    assert!(!denied.text.contains("Choir"));
    let denied = tool(&f, &who.1, "calendar_create_event", "agent", &event);
    assert!(denied.text.contains("\"status\":403"), "{}", denied.text);
    f.stop().await;
}

/// Weekly swimming with two changed days and one left out, as a phone saved it.
const SWIMMING: &str = include_str!("../../../../docs/calendar/samples/weekly-changed.ics");

/// Saves the same event twice, for one change through each surface.
fn twice(f: &Fixture, token: &str) -> [(String, String); 2] {
    [1, 2].map(|n| {
        let id = uuid::Uuid::now_v7().to_string();
        let ical = SWIMMING.replace("weekly-changed@", &format!("weekly-{n}@"));
        let path = format!("{EVENTS}/{id}");
        let saved = f.rest(
            token,
            "PUT",
            &path,
            Some(json!({"calendar": shared_id(f), "ical": ical})),
        );
        assert_eq!(saved.status, 200, "{}", saved.text);
        (id, saved.headers["etag"].clone())
    })
}

fn send(f: &Fixture, token: &str, method: &str, path: &str, tag: &str, body: &Value) -> Reply {
    let headers = [
        ("If-Match", tag.to_owned()),
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{}\"", uuid::Uuid::now_v7())),
    ];
    let body = (method == "PATCH").then(|| body.to_string());
    f.rest_with_headers(token, method, path, &headers, body.as_deref())
}

fn patch(f: &Fixture, token: &str, id: &str, tag: &str, body: &Value) -> Reply {
    send(f, token, "PATCH", &format!("{EVENTS}/{id}"), tag, body)
}

fn agent(f: &Fixture, token: &str, name: &str, id: &str, tag: &str, body: &Value) -> Reply {
    let mut input = body.clone();
    input["id"] = format!("stube:calendar:event:{id}").into();
    input["if_match"] = tag.into();
    tool(f, token, name, &uuid::Uuid::now_v7().to_string(), &input)
}

fn text(f: &Fixture, token: &str, id: &str) -> String {
    let read = f.rest(token, "GET", &format!("{EVENTS}/{id}"), None);
    assert_eq!(read.status, 200, "{}", read.text);
    read.body["ical"].as_str().unwrap().to_owned()
}

const DAY: &str = "2027-03-04T16:00:00Z";
const MOVED_DAY: &str = "2027-03-16T16:00:00Z";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn update_event_parity() {
    let f = enabled().await;
    let who = callers(&f);
    let [(one, tag), (two, other)] = twice(&f, &who.0);
    let read = f.rest(
        &who.0,
        "GET",
        &format!("{EVENTS}/{one}?recurrence_id={DAY}"),
        None,
    );
    let input = json!({"id": format!("stube:calendar:event:{one}"), "recurrence_id": DAY});
    let same = f.mcp_call(&who.1, "calendar_get_event", &input);
    assert_eq!(same.structured(), &read.body, "{}", same.text);
    assert_eq!(
        read.body["event"]["start"]["date_time"],
        "2027-03-04T17:00:00"
    );
    assert_eq!(read.body["has_reminder"], true);

    let move_day = json!({
        "recurrence_id": DAY,
        "title": "Swimming late",
        "start": {"date_time": "2027-03-04T19:00:00", "time_zone": "Europe/Berlin"},
        "end": {"date_time": "2027-03-04T20:00:00", "time_zone": "Europe/Berlin"},
        "notes": "Bring fins",
    });
    let rest = patch(&f, &who.0, &one, &tag, &move_day);
    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(rest.headers["etag"], rest.body["etag"].as_str().unwrap());
    let mcp = agent(&f, &who.1, "calendar_update_event", &two, &other, &move_day);
    assert_eq!(
        mcp.structured()["event"],
        rest.body["event"],
        "{}",
        mcp.text
    );
    assert_eq!(rest.body["event"]["title"], "Swimming late");
    let without_marks = |text: String| {
        let marks = ["UID:weekly", "DTSTAMP"];
        let lines = text.lines().map(str::to_owned);
        lines
            .filter(|line| !marks.iter().any(|mark| line.starts_with(mark)))
            .collect::<Vec<_>>()
    };
    let changed = without_marks(text(&f, &who.0, &one));
    assert_eq!(changed, without_marks(text(&f, &who.0, &two)));
    let before = without_marks(SWIMMING.to_owned());
    assert_eq!(changed[..before.len() - 1], before[..before.len() - 1]);

    // Both also delete one day, one that was moved before.
    let tag = rest.body["etag"].as_str().unwrap();
    let path = format!("{EVENTS}/{one}?recurrence_id={MOVED_DAY}");
    let rest = send(&f, &who.0, "DELETE", &path, tag, &json!({}));
    assert_eq!(rest.status, 204, "{}", rest.text);
    let day = json!({"recurrence_id": MOVED_DAY});
    let other = mcp.structured()["etag"].as_str().unwrap();
    let mcp = agent(&f, &who.1, "calendar_delete_event", &two, other, &day);
    assert_eq!(mcp.structured()["deleted"], true, "{}", mcp.text);
    for (id, left) in [
        (&one, &rest.headers["etag"]),
        (&two, &mcp.structured()["etag"].as_str().unwrap().to_owned()),
    ] {
        let read = f.rest(&who.0, "GET", &format!("{EVENTS}/{id}"), None);
        assert_eq!(read.body["etag"], left.as_str());
    }
    let left = without_marks(text(&f, &who.0, &one));
    assert_eq!(left, without_marks(text(&f, &who.0, &two)));
    let days = occurrences(&f, &who, &MARCH);
    assert!(!days.text.contains("other pool") && !days.text.contains(MOVED_DAY));
    assert_eq!(
        days.text.matches("Swimming late").count(),
        2,
        "{}",
        days.text
    );
    let gone = send(
        &f,
        &who.0,
        "DELETE",
        &path,
        &rest.headers["etag"],
        &json!({}),
    );
    assert_eq!(gone.problem(), "urn:stube:problem:not-found");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changed_days_need_consent() {
    let f = enabled().await;
    let who = callers(&f);
    let [(one, tag), (two, other)] = twice(&f, &who.0);
    let mut daily = json!({"repeat": {"frequency": "daily", "count": 5}});
    let rest = patch(&f, &who.0, &one, &tag, &daily);
    assert_eq!(rest.status, 409, "{}", rest.text);
    assert_eq!(rest.problem(), "urn:stube:problem:calendar:changed-days");
    assert_eq!(rest.body["changed_days"], 3);
    let mcp = agent(&f, &who.1, "calendar_update_event", &two, &other, &daily);
    assert!(
        mcp.text.contains("urn:stube:problem:calendar:changed-days")
            && mcp.text.contains("\"changed_days\":3"),
        "{}",
        mcp.text
    );
    assert!(text(&f, &who.0, &one).contains("other pool"));

    daily["discard_changed_days"] = true.into();
    let rest = patch(&f, &who.0, &one, &tag, &daily);
    let mcp = agent(&f, &who.1, "calendar_update_event", &two, &other, &daily);
    assert_eq!(rest.body["event"]["repeat"]["count"], 5, "{}", rest.text);
    assert_eq!(
        mcp.structured()["event"],
        rest.body["event"],
        "{}",
        mcp.text
    );
    let days = occurrences(&f, &who, &MARCH);
    assert_eq!(days.body["items"].as_array().unwrap().len(), 10);
    f.stop().await;
}

/// March 11 is left out, March 16 and 30 are moved.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_earlier_end_keeps_the_days_before_it() {
    let f = enabled().await;
    let who = callers(&f);
    let events = twice(&f, &who.0);
    let ends = |end: Value| {
        let mut repeat = json!({"frequency": "weekly", "weekdays": ["tu", "th"]});
        repeat[end[0].as_str().unwrap()] = end[1].clone();
        json!({"repeat": repeat})
    };
    let change = |n: usize, tag: &str, body: &Value| {
        let id = &events[n].0;
        if n == 0 {
            patch(&f, &who.0, id, tag, body)
        } else {
            agent(&f, &who.1, "calendar_update_event", id, tag, body)
        }
    };
    for (n, (id, tag)) in events.iter().enumerate() {
        for end in [json!(["until", "2027-03-25"]), json!(["count", 7])] {
            let refused = change(n, tag, &ends(end));
            assert!(
                refused.text.contains("calendar:changed-days"),
                "{}",
                refused.text
            );
            assert!(
                refused.text.contains("\"changed_days\":1"),
                "{}",
                refused.text
            );
        }
        // Nothing is lost, so nobody has to agree.
        let kept = change(n, tag, &ends(json!(["until", "2027-04-01"])));
        let body = if n == 0 {
            &kept.body
        } else {
            kept.structured()
        };
        assert_eq!(
            body["event"]["repeat"]["until"], "2027-04-01",
            "{}",
            kept.text
        );
        let mut shorter = ends(json!(["count", 7]));
        shorter["discard_changed_days"] = true.into();
        let tag = body["etag"].as_str().unwrap();
        let done = change(n, tag, &shorter);
        assert!(!done.text.contains("changed-days"), "{}", done.text);
        let ical = text(&f, &who.0, id);
        assert!(
            ical.contains("other pool") && ical.contains("EXDATE"),
            "{ical}"
        );
        assert!(!ical.contains(":20270330T170000"), "{ical}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stale_change_keeps_newer_event() {
    let f = enabled().await;
    let who = callers(&f);
    let [(one, old), _] = twice(&f, &who.0);
    let title = json!({"title": "Newer"});
    let key = [
        ("If-Match", old.clone()),
        ("Idempotency-Key", "\"once\"".into()),
    ];
    let path = format!("{EVENTS}/{one}");
    let attempt = || f.rest_with_headers(&who.0, "PATCH", &path, &key, Some(&title.to_string()));
    let first = attempt();
    assert_eq!(first.status, 200, "{}", first.text);
    let again = attempt();
    assert!(again.idempotency_replayed());
    assert_eq!(again.body, first.body);
    let newer = text(&f, &who.0, &one);

    // Also a change that asks for consent, and one of a single day.
    for change in [
        json!({"title": "Older"}),
        json!({"title": "Older", "recurrence_id": DAY}),
        json!({"repeat": null}),
    ] {
        let rest = patch(&f, &who.0, &one, &old, &change);
        assert_eq!(rest.status, 412, "{}", rest.text);
        assert_eq!(rest.problem(), "urn:stube:problem:precondition-failed");
        let mcp = agent(&f, &who.1, "calendar_update_event", &one, &old, &change);
        assert!(mcp.text.contains(rest.problem()), "{}", mcp.text);
    }
    let day = format!("{path}?recurrence_id={DAY}");
    assert_eq!(
        send(&f, &who.0, "DELETE", &day, &old, &json!({})).status,
        412
    );
    let missing = f.rest(&who.0, "PATCH", &path, Some(title.clone()));
    assert_eq!(missing.status, 400);
    assert_eq!(text(&f, &who.0, &one), newer);

    demote(&f, f.account).await;
    let denied = attempt();
    assert_eq!(denied.status, 403);
    assert!(!denied.idempotency_replayed() && !denied.text.contains("Newer"));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foreign_household_event_is_not_found() {
    let f = enabled().await;
    let who = callers(&f);
    let [(one, tag), _] = twice(&f, &who.0);
    let before = text(&f, &who.0, &one);
    f.join_other().await;
    enable(&f, f.other).await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    let scopes = "core:read calendar:read calendar:write";
    let away = (
        f.token("user", scopes, "/api", f.other),
        f.token("agent", scopes, "/mcp", f.other),
    );
    let path = format!("{EVENTS}/{one}");
    let day = format!("{path}?recurrence_id={DAY}");
    let title = json!({"title": "Mine", "recurrence_id": DAY});
    let refuse = |who: &(String, String), status: u16, problem: &str| {
        for reply in [
            send(&f, &who.0, "PATCH", &path, &tag, &title),
            send(&f, &who.0, "DELETE", &day, &tag, &json!({})),
        ] {
            assert_eq!(reply.status, status, "{}", reply.text);
            assert_eq!(reply.problem(), problem);
        }
        for (name, input) in [
            ("calendar_update_event", &title),
            ("calendar_delete_event", &json!({"recurrence_id": DAY})),
        ] {
            let reply = agent(&f, &who.1, name, &one, &tag, input);
            // A guest's app has no standing approval, so it stops before the module.
            let unapproved = status == 403 && reply.text.contains("did not run");
            assert!(
                reply.text.contains(problem) || reply.status == status || unapproved,
                "{}",
                reply.text
            );
        }
    };
    refuse(&away, 404, "urn:stube:problem:not-found");
    let read = f.rest(&away.0, "GET", &day, None);
    assert_eq!(read.problem(), "urn:stube:problem:not-found");
    let reader = (
        f.token("user", "core:read calendar:read", "/api", f.home),
        f.token("agent", "core:read calendar:read", "/mcp", f.home),
    );
    refuse(&reader, 403, "urn:stube:problem:forbidden");
    // Changing an event shows it, so writing alone is not enough.
    let writer = f.token("user", "core:read calendar:write", "/api", f.home);
    assert_eq!(patch(&f, &writer, &one, &tag, &title).status, 403);
    // A member asks for a day that the event does not have, or for one that is no day.
    for unknown in ["2027-03-05T16:00:00Z", "soon"] {
        let read = f.rest(
            &who.0,
            "GET",
            &format!("{path}?recurrence_id={unknown}"),
            None,
        );
        assert_eq!(read.status, 404, "{}", read.text);
    }
    assert_eq!(text(&f, &who.0, &one), before);
    demote(&f, f.account).await;
    refuse(&who, 403, "urn:stube:problem:forbidden");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn writer_cannot_tell_a_missing_event_from_a_stale_revision() {
    let f = enabled().await;
    let who = callers(&f);
    let [(one, tag), (two, other)] = twice(&f, &who.0);
    let scopes = "core:read calendar:write";
    let writer = (
        f.token("user", scopes, "/api", f.home),
        f.token("agent", scopes, "/mcp", f.home),
    );
    let missing = uuid::Uuid::now_v7().to_string();
    let stale = format!("\"{}\"", uuid::Uuid::now_v7());
    let day = |id: &str, day: &str| format!("{EVENTS}/{id}?recurrence_id={day}");
    let unknown = "2027-03-05T16:00:00Z";
    let failed = "urn:stube:problem:precondition-failed";
    let mut answers = std::collections::BTreeSet::new();
    for (path, tag) in [
        (format!("{EVENTS}/{missing}"), &stale),
        (format!("{EVENTS}/{one}"), &stale),
        (day(&missing, DAY), &stale),
        (day(&one, DAY), &stale),
        // What the event says stays hidden as well.
        (day(&one, unknown), &tag),
        (day(&one, "soon"), &tag),
    ] {
        let refused = send(&f, &writer.0, "DELETE", &path, tag, &json!({}));
        assert_eq!(refused.status, 412, "{path}: {}", refused.text);
        assert_eq!(refused.problem(), failed);
        answers.insert(refused.text);
    }
    assert_eq!(answers.len(), 1, "{answers:?}");
    answers.clear();
    for (id, tag, input) in [
        (&missing, &stale, json!({})),
        (&one, &stale, json!({})),
        (&missing, &stale, json!({"recurrence_id": DAY})),
        (&one, &stale, json!({"recurrence_id": DAY})),
        (&one, &tag, json!({"recurrence_id": unknown})),
    ] {
        let refused = agent(&f, &writer.1, "calendar_delete_event", id, tag, &input);
        assert!(refused.text.contains(failed), "{id}: {}", refused.text);
        answers.insert(refused.text);
    }
    assert_eq!(answers.len(), 1, "{answers:?}");

    // A change shows the event, also one that was made with more access before.
    let title = json!({"title": "Newer"});
    for id in [&missing, &one] {
        assert_eq!(patch(&f, &writer.0, id, &stale, &title).status, 403);
        let refused = agent(&f, &writer.1, "calendar_update_event", id, &stale, &title);
        assert!(refused.text.contains("\"status\":403"), "{}", refused.text);
    }
    let headers = [
        ("If-Match", tag.clone()),
        ("Idempotency-Key", "\"once\"".into()),
    ];
    let path = format!("{EVENTS}/{one}");
    let change = |token: &str| {
        f.rest_with_headers(token, "PATCH", &path, &headers, Some(&title.to_string()))
    };
    let changed = change(&who.0);
    assert_eq!(changed.status, 200, "{}", changed.text);
    let replayed = change(&writer.0);
    assert_eq!(replayed.status, 403, "{}", replayed.text);

    // Whoever holds the revision can still delete.
    let tag = &changed.headers["etag"];
    let left = send(&f, &writer.0, "DELETE", &day(&one, DAY), tag, &json!({}));
    assert_eq!(left.status, 204, "{}", left.text);
    let tag = &left.headers["etag"];
    let gone = send(&f, &writer.0, "DELETE", &path, tag, &json!({}));
    assert_eq!(gone.status, 204, "{}", gone.text);
    let day = json!({"recurrence_id": DAY});
    let left = agent(&f, &writer.1, "calendar_delete_event", &two, &other, &day);
    let tag = left.structured()["etag"].as_str().unwrap().to_owned();
    let none = json!({});
    let gone = agent(&f, &writer.1, "calendar_delete_event", &two, &tag, &none);
    assert_eq!(gone.structured()["deleted"], true, "{}", gone.text);
    assert_eq!(ids(&f, &who.0), 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one table covers every tool and day with its wording"
)]
async fn approval_names_the_event_and_its_days() {
    let f = enabled().await;
    let who = callers(&f);
    let [(id, tag), _] = twice(&f, &who.0);
    let calendar = shared(&f, &who);
    let mut trip = choir(&calendar);
    trip["title"] = "Trip".into();
    trip["repeat"] = Value::Null;
    trip["start"] = json!({"date": "2027-03-23"});
    trip["end"] = json!({"date": "2027-03-25"});
    let once = create(&f, &who.0, "trip", &trip).body["id"].clone();
    let db = stube_sdk::db::sqlx::PgPool::connect(f.admin_url())
        .await
        .unwrap();
    stube_sdk::db::sqlx::query("UPDATE core.mcp_approvals SET unattended_writes = false")
        .execute(&db)
        .await
        .unwrap();
    let writer = f.token("agent", "core:read calendar:write", "/mcp", f.home);
    let ask = json!({"elicitation": {}});
    let asked = |token: &str, name: &str, id: &str, more: Value| {
        let mut args = more;
        args["id"] = format!("stube:calendar:event:{id}").into();
        args["if_match"] = tag.as_str().into();
        args["idempotency_key"] = "one".into();
        let asked = f.mcp_call_as(token, name, &args, &ask);
        let question = &asked.body["result"]["inputRequests"]["confirm"]["params"];
        question["message"]
            .as_str()
            .unwrap_or(&asked.text)
            .to_owned()
    };
    let day = json!({"recurrence_id": DAY});
    let moved = json!({"recurrence_id": MOVED_DAY});
    let first = "2 March 2027, 17:00 (Europe/Berlin), in Household";
    let on_day = "23 March 2027, in Household: Trip";
    let names = [
        (
            &id[..],
            json!({}),
            format!("The whole series, first on {first}: Swimming"),
        ),
        (
            &id,
            day.clone(),
            "Only 4 March 2027, 17:00 (Europe/Berlin), in Household: Swimming".into(),
        ),
        (
            &id,
            moved,
            "Only 17 March 2027, 17:30 (Europe/Berlin), in Household: Swimming (other pool)".into(),
        ),
        // No such day. The call fails, and until then nothing says that it has a date.
        (
            &id,
            json!({"recurrence_id": "2027-03-05T16:00:00Z"}),
            "Only one day, in Household: Swimming".into(),
        ),
        (uuid(&once), json!({}), on_day.into()),
    ];
    let nobody = uuid::Uuid::now_v7().to_string();
    for (tool, title) in [
        ("calendar_delete_event", "Delete a calendar event"),
        ("calendar_update_event", "Change a calendar event"),
    ] {
        let restorable = tool == "calendar_delete_event";
        for (id, args, name) in &names {
            let name = if restorable && args["recurrence_id"].is_null() {
                let (before, after) = name.rsplit_once(": ").unwrap();
                format!("{before}, restorable for 30 days: {after}")
            } else {
                name.clone()
            };
            assert_eq!(
                asked(&who.1, tool, id, args.clone()),
                format!("{title}: \"{name}\" (stube:calendar:event:{id})")
            );
        }
        // Who may not read learns only what they sent, and so does who names no event.
        let whole = if restorable {
            "The whole event, restorable for 30 days"
        } else {
            "The whole event"
        };
        for (token, id) in [(&writer, &id), (&writer, &nobody), (&who.1, &nobody)] {
            for (args, name) in [(json!({}), whole), (day.clone(), "Only one day")] {
                assert_eq!(
                    asked(token, tool, id, args),
                    format!("{title}: \"{name}\" (stube:calendar:event:{id})")
                );
            }
        }
    }
    let replaced = asked(&who.1, "calendar_put_event", &id, json!({"ical": SWIMMING}));
    let whole =
        format!("Save an iCalendar event: \"The whole series, first on {first}: Swimming\"");
    assert!(replaced.starts_with(&whole), "{replaced}");

    // Neither a title nor an ID in a text stands in for the event.
    let other = "stube:photos:album:0190aa00-0000-7000-8000-000000000003";
    let texts = json!({"title": other, "notes": other, "location": other});
    let question = asked(&who.1, "calendar_update_event", &id, texts);
    let (first, others) = question.split_once('\n').unwrap();
    assert!(first.ends_with(&format!(": Swimming\" (stube:calendar:event:{id})")));
    assert_eq!(others, format!("Also named: album {other}"));
    assert_eq!(ids(&f, &who.0), 3);
    demote(&f, f.account).await;
    for id in [&id, &nobody] {
        let question = asked(&who.1, "calendar_delete_event", id, json!({}));
        // The question names the event by its random ID, which can contain "2027" too.
        let question = question.replace(id.as_str(), "");
        assert!(!question.contains("Swimming"), "{question}");
        assert!(!question.contains("2027"), "{question}");
    }
    f.stop().await;
}
