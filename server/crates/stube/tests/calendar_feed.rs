//! Following a published feed from end to end through the real outbound client, a local
//! HTTPS server and a test resolver.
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

use household::{enable, occurrences};
use parity::{Fixture, Reply};
use people::{Person, count};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use stube_egress::testing::{self, Reply as FeedReply, TestLookup, TestServer, loopback_ip};
use stube_sdk::{AccountId, HttpOutbound, db::sqlx};
use uuid::Uuid;

const API: &str = "/api/calendar/v1";
const ADDRESS: &str = "https://school.example/feed.ics";
const UID: &str = "school-1@example";
const QUERY: &str = r#"<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:getetag/><C:calendar-data/></D:prop><C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"/></C:comp-filter></C:filter></C:calendar-query>"#;

struct Expected<'a> {
    title: &'a str,
    start: &'a str,
    ics_start: &'a str,
    cancelled: bool,
}

#[derive(Clone, Copy)]
struct Subscription<'a> {
    state: &'a str,
    problem: Option<&'a str>,
    events: i64,
    private: i64,
    skipped: i64,
    server: &'a str,
    answered_by: Option<&'a str>,
    refreshed_at: Option<&'a str>,
}

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

fn web(f: &Fixture, account: AccountId) -> String {
    f.client_token(
        "stube-web",
        account,
        "user",
        "core:read calendar:read calendar:write",
        "/api",
    )
}

fn subscribe(f: &Fixture, token: &str, address: &str, name: &str) -> Reply {
    let key = Uuid::now_v7();
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{key}\"")),
    ];
    let body = json!({"address": address, "name": name}).to_string();
    f.rest_with_headers(
        token,
        "POST",
        &format!("{API}/subscriptions"),
        &headers,
        Some(&body),
    )
}

async fn fixture(egress: Arc<dyn HttpOutbound>) -> Fixture {
    let f = Fixture::with_modules_env_and_egress(
        vec![Box::new(stube_calendar::Calendar::default())],
        &[
            ("STUBE_MCP__RATE_LIMIT__TOOL_CALL_BURST", "1000"),
            ("STUBE_MCP__RATE_LIMIT__TOOL_CALLS_PER_MINUTE", "1000"),
            ("STUBE_JOBS__QUEUES__DEFAULT__CONCURRENCY", "1"),
            ("STUBE_JOBS__SHUTDOWN_GRACE", "0s"),
        ],
        Some(egress),
    )
    .await;
    enable(&f, f.home).await;
    // A scheduler run at the top of an hour must not consume an answer meant for the test.
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.job_schedules SET enabled=false WHERE kind IN ('calendar.feeds','calendar.feed')",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    f
}

async fn feed_jobs(f: &Fixture) -> (i64, i64) {
    let pool = f.admin_pool().await;
    let succeeded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs WHERE kind='calendar.feed' AND state='succeeded'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let dead: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs WHERE kind='calendar.feed' AND state='dead'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    (succeeded, dead)
}

async fn wait_feed_jobs(f: &Fixture, wanted: i64) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let (succeeded, dead) = feed_jobs(f).await;
        assert_eq!(dead, 0, "a feed job died");
        if succeeded >= wanted {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "waited for {wanted} feed jobs, got {succeeded}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn read_again(f: &Fixture, calendar: Uuid) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id,household_id,queue,kind,module,payload,state)
         VALUES ($1,$2,'calendar-feeds','calendar.feed','calendar',$3::jsonb,'pending')",
    )
    .bind(Uuid::now_v7())
    .bind(f.home)
    .bind(json!({"calendar": calendar}).to_string())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs','calendar-feeds')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn calendar_file(parts: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//School//Feed//EN\r\n{parts}END:VCALENDAR\r\n"
    )
}

fn event(uid: Option<&str>, summary: &str, start: &str, end: &str, extra: &str) -> String {
    let uid = uid.map_or_else(String::new, |uid| format!("UID:{uid}\r\n"));
    format!(
        "BEGIN:VEVENT\r\n{uid}DTSTAMP:20270101T000000Z\r\nDTSTART:{start}\r\nDTEND:{end}\r\n\
         SUMMARY:{summary}\r\n{extra}END:VEVENT\r\n"
    )
}

fn school(start: &str, end: &str, extra: &str) -> String {
    calendar_file(&event(Some(UID), "Sports day", start, end, extra))
}

/// REST and MCP list the same calendars, and the subscription has the expected state.
fn check_subscription(f: &Fixture, who: &Person, id: &str, expected: &Subscription<'_>) -> Value {
    let listed = who.rest(f, "GET", "/calendars", "", &Value::Null);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let tool = who.tool(f, "list_calendars", &json!({}));
    assert_eq!(tool.status, 200, "{}", tool.text);
    assert_eq!(tool.structured(), &listed.body, "{}", tool.text);
    let item = listed.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap();
    let subscription = &item["subscription"];
    assert_eq!(item["events"], expected.events, "{item}");
    assert_eq!(subscription["state"], expected.state, "{subscription}");
    assert_eq!(
        subscription.get("problem").and_then(Value::as_str),
        expected.problem,
        "{subscription}"
    );
    assert_eq!(subscription["private"], expected.private, "{subscription}");
    assert_eq!(subscription["skipped"], expected.skipped, "{subscription}");
    assert_eq!(subscription["server"], expected.server, "{subscription}");
    assert_eq!(
        subscription.get("answered_by").and_then(Value::as_str),
        expected.answered_by,
        "{subscription}"
    );
    if let Some(refreshed) = expected.refreshed_at {
        assert_eq!(subscription["refreshed_at"], refreshed, "{subscription}");
    }
    subscription.clone()
}

/// REST, MCP and `CalDAV` show the same events and the same calendar state.
fn check_agrees(
    f: &Fixture,
    who: &Person,
    id: &str,
    calendar: Uuid,
    expected: Option<&Expected<'_>>,
    subscription: &Subscription<'_>,
) -> Vec<Value> {
    let query = [
        ("from", "2027-03-01"),
        ("to", "2027-04-01"),
        ("time_zone", "UTC"),
        ("calendar", id),
    ];
    let listed = occurrences(f, &who.callers, &query);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), usize::from(expected.is_some()), "{items:?}");

    let folder = format!("/dav/calendar/{calendar}/");
    let home = who
        .phone
        .send("PROPFIND", "/dav/calendar/", &[("Depth", "1")], "");
    assert_eq!(home.status, 207, "{}", home.text);
    assert!(
        home.text.contains(&format!("<D:href>{folder}</D:href>")),
        "{}",
        home.text
    );
    let report = who.phone.send("REPORT", &folder, &[("Depth", "1")], QUERY);
    assert_eq!(report.status, 207, "{}", report.text);
    assert_eq!(
        report.text.matches("<D:response>").count(),
        items.len(),
        "{}",
        report.text
    );

    if let Some(expected) = expected {
        let item = &items[0];
        assert_eq!(item["title"], expected.title, "{item}");
        assert_eq!(
            item["cancelled"].as_bool().unwrap_or(false),
            expected.cancelled,
            "{item}"
        );
        assert!(
            item["start"].as_str().unwrap().starts_with(expected.start),
            "{item}"
        );
        let event = last(item["id"].as_str().unwrap());
        let path = format!("{folder}{event}.ics");
        assert!(
            report.text.contains(&format!("<D:href>{path}</D:href>")),
            "{}",
            report.text
        );
        let tag = item["etag"].as_str().unwrap();
        let escaped = tag.replace('"', "&quot;");
        assert!(
            report
                .text
                .contains(&format!("<D:getetag>{escaped}</D:getetag>")),
            "{}",
            report.text
        );
        let dav = who.phone.send("GET", &path, &[], "");
        assert_eq!(dav.status, 200, "{}", dav.text);
        assert_eq!(dav.headers["etag"], tag);
        assert!(
            dav.text.contains(&format!("SUMMARY:{}", expected.title)),
            "{}",
            dav.text
        );
        assert!(
            dav.text
                .contains(&format!("DTSTART:{}", expected.ics_start)),
            "{}",
            dav.text
        );
        assert_eq!(
            dav.text.contains("STATUS:CANCELLED"),
            expected.cancelled,
            "{}",
            dav.text
        );
    }

    check_subscription(f, who, id, subscription);
    items
}

#[expect(
    clippy::too_many_lines,
    reason = "the whole feed journey from subscribing to private events runs in one test"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn synthetic_feed_from_end_to_end() {
    let state = Arc::new(Mutex::new((
        200_u16,
        school("20270323T090000Z", "20270323T100000Z", ""),
    )));
    let second = {
        let state = Arc::clone(&state);
        TestServer::start(loopback_ip(32), move |_| {
            let feed = state.lock().unwrap_or_else(PoisonError::into_inner).clone();
            FeedReply::status(feed.0, feed.1)
        })
    };
    let first = TestServer::start(loopback_ip(31), |_| {
        FeedReply::redirect("https://redirect.example/feed.ics")
    });
    let lookup = TestLookup::new()
        .answer("school.example", [first.addr().to_string()])
        .answer("redirect.example", [second.addr().to_string()]);
    let engine =
        testing::egress(Arc::clone(&lookup), testing::loopback_policy(Vec::new())).unwrap();
    let f = fixture(Arc::new(engine)).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);

    let made = subscribe(&f, &token, ADDRESS, "School");
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let calendar = Uuid::parse_str(last(&id)).unwrap();
    wait_feed_jobs(&f, 1).await;
    assert_eq!(lookup.calls("school.example"), 1);
    assert_eq!(lookup.calls("redirect.example"), 1);
    assert_eq!(first.requests().len(), 1);
    assert_eq!(second.requests().len(), 1);
    assert_eq!(first.requests()[0].target, "/feed.ics");
    assert_eq!(second.requests()[0].target, "/feed.ics");

    let current = Subscription {
        state: "current",
        problem: None,
        events: 1,
        private: 0,
        skipped: 0,
        server: "school.example",
        answered_by: Some("redirect.example"),
        refreshed_at: None,
    };
    let first_events = check_agrees(
        &f,
        &anna,
        &id,
        calendar,
        Some(&Expected {
            title: "Sports day",
            start: "2027-03-23T09:00",
            ics_start: "20270323T090000Z",
            cancelled: false,
        }),
        &current,
    );
    let event_id = first_events[0]["id"].as_str().unwrap().to_owned();
    let tag1 = first_events[0]["etag"].as_str().unwrap().to_owned();

    // The feed moves the school event.
    *state.lock().unwrap() = (200, school("20270323T110000Z", "20270323T120000Z", ""));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let moved = check_agrees(
        &f,
        &anna,
        &id,
        calendar,
        Some(&Expected {
            title: "Sports day",
            start: "2027-03-23T11:00",
            ics_start: "20270323T110000Z",
            cancelled: false,
        }),
        &current,
    );
    assert_eq!(moved[0]["id"], event_id);
    let tag2 = moved[0]["etag"].as_str().unwrap().to_owned();
    assert_ne!(tag2, tag1);

    // The feed cancels it.
    *state.lock().unwrap() = (
        200,
        school(
            "20270323T110000Z",
            "20270323T120000Z",
            "STATUS:CANCELLED\r\n",
        ),
    );
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 3).await;
    let cancelled = check_agrees(
        &f,
        &anna,
        &id,
        calendar,
        Some(&Expected {
            title: "Sports day",
            start: "2027-03-23T11:00",
            ics_start: "20270323T110000Z",
            cancelled: true,
        }),
        &current,
    );
    assert_eq!(cancelled[0]["id"], event_id);
    let tag3 = cancelled[0]["etag"].as_str().unwrap().to_owned();
    assert_ne!(tag3, tag2);
    let last_success = check_subscription(&f, &anna, &id, &current)["refreshed_at"]
        .as_str()
        .unwrap()
        .to_owned();

    // The source fails; the last good event stays.
    *state.lock().unwrap() = (500, "not today".to_owned());
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 4).await;
    let failing = Subscription {
        state: "failing",
        problem: Some("answer"),
        events: 1,
        private: 0,
        skipped: 0,
        server: "school.example",
        answered_by: Some("redirect.example"),
        refreshed_at: Some(&last_success),
    };
    let stayed = check_agrees(
        &f,
        &anna,
        &id,
        calendar,
        Some(&Expected {
            title: "Sports day",
            start: "2027-03-23T11:00",
            ics_start: "20270323T110000Z",
            cancelled: true,
        }),
        &failing,
    );
    assert_eq!(stayed[0]["etag"], tag3);

    // A complete calendar without events is not a reason to forget them.
    *state.lock().unwrap() = (200, calendar_file(""));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 5).await;
    let empty = Subscription {
        state: "failing",
        problem: Some("empty"),
        ..failing
    };
    let empty_checked = check_agrees(
        &f,
        &anna,
        &id,
        calendar,
        Some(&Expected {
            title: "Sports day",
            start: "2027-03-23T11:00",
            ics_start: "20270323T110000Z",
            cancelled: true,
        }),
        &empty,
    );
    assert_eq!(empty_checked[0]["etag"], tag3);

    // One event without a UID fails the whole refresh, even with a moved and a new event.
    let without_uid = calendar_file(&format!(
        "{}{}{}",
        event(
            Some(UID),
            "Sports day",
            "20270323T100000Z",
            "20270323T110000Z",
            ""
        ),
        event(
            Some("new-event@example"),
            "New event",
            "20270324T090000Z",
            "20270324T100000Z",
            ""
        ),
        event(None, "Mystery", "20270325T090000Z", "20270325T100000Z", ""),
    ));
    *state.lock().unwrap() = (200, without_uid);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 6).await;
    let no_uid = Subscription {
        state: "failing",
        problem: Some("no_uid"),
        ..empty
    };
    let unchanged = check_agrees(
        &f,
        &anna,
        &id,
        calendar,
        Some(&Expected {
            title: "Sports day",
            start: "2027-03-23T11:00",
            ics_start: "20270323T110000Z",
            cancelled: true,
        }),
        &no_uid,
    );
    assert_eq!(unchanged[0]["etag"], tag3);

    // The school event becomes private: it leaves every surface and is only counted.
    *state.lock().unwrap() = (
        200,
        school("20270323T110000Z", "20270323T120000Z", "CLASS:PRIVATE\r\n"),
    );
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 7).await;
    let private = Subscription {
        state: "current",
        problem: None,
        events: 0,
        private: 1,
        skipped: 0,
        server: "school.example",
        answered_by: Some("redirect.example"),
        refreshed_at: None,
    };
    check_agrees(&f, &anna, &id, calendar, None, &private);
    let sub = check_subscription(&f, &anna, &id, &private);
    assert_ne!(sub["refreshed_at"], last_success.as_str(), "{sub}");
    let event_uuid = last(&event_id);
    let gone = anna.phone.send(
        "GET",
        &format!("/dav/calendar/{calendar}/{event_uuid}.ics"),
        &[],
        "",
    );
    assert_eq!(gone.status, 404, "{}", gone.text);
    assert_eq!(first.requests().len(), 7);
    assert_eq!(second.requests().len(), 7);
    assert_eq!(lookup.calls("school.example"), 7);
    assert_eq!(lookup.calls("redirect.example"), 7);
    assert!(!made.text.contains("feed.ics"));

    // Without the test resolver the real client refuses local targets.
    let production = stube_egress::Egress::new(Vec::new()).unwrap();
    let g = fixture(Arc::new(production)).await;
    let ben = Person::new(&g, g.new_member().await).await;
    let token = web(&g, ben.account);
    let local = TestServer::start(loopback_ip(1), |_| FeedReply::ok(""));
    let connections = local.connections();
    let denied = subscribe(&g, &token, "https://localhost/feed.ics", "Local");
    assert_eq!(denied.status, 201, "{}", denied.text);
    let local_id = denied.body["id"].as_str().unwrap().to_owned();
    wait_feed_jobs(&g, 1).await;
    let refused = Subscription {
        state: "failing",
        problem: Some("address"),
        events: 0,
        private: 0,
        skipped: 0,
        server: "localhost",
        answered_by: None,
        refreshed_at: None,
    };
    check_subscription(&g, &ben, &local_id, &refused);
    assert_eq!(local.connections(), connections);
    let literal = subscribe(&g, &token, "https://127.0.0.1/feed.ics", "Literal");
    assert_eq!(
        (literal.status, literal.problem()),
        (400, "urn:stube:problem:validation"),
        "{}",
        literal.text
    );
    assert_eq!(
        count(
            &g,
            "SELECT count(*) FROM m_calendar.calendars WHERE name='Literal'"
        )
        .await,
        0
    );
    g.stop().await;
    f.stop().await;
}
