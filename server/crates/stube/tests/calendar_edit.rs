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

use household::{MARCH, callers, demote, enable, enabled, occurrences};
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
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["kind"], "shared");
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
    enable(&f, f.other).await;
    f.join_other().await;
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
