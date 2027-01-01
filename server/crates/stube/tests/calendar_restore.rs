//! Listing and restoring deleted events, over REST and through an assistant.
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

use household::{MARCH, demote, enable, enabled, occurrences, shared_id};
use parity::{Fixture, Reply};
use people::{API, Person, shape};
use phone::Phone;
use serde_json::{Value, json};
use stube_sdk::{AccountId, db::sqlx, time::OffsetDateTime};
use tokio::time::{Duration, Instant, sleep};
use uuid::Uuid;

const SHARES: &str = "/api/v1/shares";
const SCOPES: &str = "core:read core:write calendar:read calendar:write";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const UNREADABLE: &str = "urn:stube:problem:calendar:unreadable";
const FULL: &str = "urn:stube:problem:insufficient-storage";
const REQUIRED: &str = "urn:stube:problem:mcp:confirmation-required";
const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");
const SWIMMING: &str = include_str!("../../../../docs/calendar/samples/weekly-changed.ics");
const DAV_HOUSEHOLD: &str = "/dav/calendar/household/";
const DAV_PRIVATE: &str = "/dav/calendar/private/";

#[derive(Debug)]
struct KeptRow {
    id: Uuid,
    calendar_id: Option<Uuid>,
    event_id: Option<Uuid>,
    href: String,
    uid: String,
    payload: String,
    summary_name: Option<String>,
    starts_at: Option<String>,
    reason: String,
    kept_at: OffsetDateTime,
}

impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for KeptRow {
    fn from_row(row: &'r sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row as _;
        Ok(Self {
            id: row.try_get("id")?,
            calendar_id: row.try_get("calendar_id")?,
            event_id: row.try_get("event_id")?,
            href: row.try_get("href")?,
            uid: row.try_get("uid")?,
            payload: row.try_get("payload")?,
            summary_name: row.try_get("summary_name")?,
            starts_at: row.try_get("starts_at")?,
            reason: row.try_get("reason")?,
            kept_at: row.try_get("kept_at")?,
        })
    }
}

#[derive(Debug)]
struct EventRow {
    id: Uuid,
    href: String,
    uid: String,
    etag: Uuid,
    payload: String,
    revision: i64,
}

impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for EventRow {
    fn from_row(row: &'r sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row as _;
        Ok(Self {
            id: row.try_get("id")?,
            href: row.try_get("href")?,
            uid: row.try_get("uid")?,
            etag: row.try_get("etag")?,
            payload: row.try_get("payload")?,
            revision: row.try_get("revision")?,
        })
    }
}

fn key() -> String {
    Uuid::now_v7().to_string()
}

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

fn deletions_path(calendar: &str) -> String {
    format!("/calendars/{}/deletions", last(calendar))
}

fn restore_path(calendar: &str, deletion: &str) -> String {
    format!("/calendars/{}/deletions/{deletion}/restore", last(calendar))
}

fn account_subject(account: AccountId) -> String {
    format!("stube:core:account:{}", account.uuid())
}

fn list_rest(f: &Fixture, who: &Person, calendar: &str, query: &str) -> Reply {
    let path = format!("{}{query}", deletions_path(calendar));
    who.rest(f, "GET", &path, "", &Value::Null)
}

fn list_tool(
    f: &Fixture,
    who: &Person,
    calendar: &str,
    limit: Option<u32>,
    cursor: Option<&str>,
) -> Reply {
    let mut args = json!({"calendar": calendar});
    if let Some(limit) = limit {
        args["limit"] = json!(limit);
    }
    if let Some(cursor) = cursor {
        args["cursor"] = json!(cursor);
    }
    who.tool(f, "list_deletions", &args)
}

fn restore_rest(f: &Fixture, who: &Person, calendar: &str, deletion: &str) -> Reply {
    restore_rest_key(f, who, calendar, deletion, &key())
}

fn restore_rest_key(
    f: &Fixture,
    who: &Person,
    calendar: &str,
    deletion: &str,
    once: &str,
) -> Reply {
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{once}\"")),
    ];
    let path = format!("{API}{}", restore_path(calendar, deletion));
    f.rest_with_headers(&who.callers.0, "POST", &path, &headers, None)
}

fn restore_args(calendar: &str, deletion: &str) -> Value {
    json!({"calendar": calendar, "deletion": deletion, "idempotency_key": key()})
}

fn restore_tool(f: &Fixture, who: &Person, calendar: &str, deletion: &str) -> Reply {
    f.mcp_agreed(
        &who.callers.1,
        "calendar_restore_event",
        &restore_args(calendar, deletion),
    )
}

fn restore_tool_key(
    f: &Fixture,
    who: &Person,
    calendar: &str,
    deletion: &str,
    once: &str,
) -> Reply {
    let args = json!({"calendar": calendar, "deletion": deletion, "idempotency_key": once});
    f.mcp_agreed(&who.callers.1, "calendar_restore_event", &args)
}

fn delete_event(f: &Fixture, who: &Person, id: &str, tag: &str) -> Reply {
    who.rest(f, "DELETE", &format!("/events/{id}"), tag, &Value::Null)
}

fn add_calendar(f: &Fixture, who: &Person, name: &str) -> String {
    let made = who.rest(f, "POST", "/calendars", "", &json!({"name": name}));
    assert_eq!(made.status, 201, "{}", made.text);
    made.body["id"].as_str().unwrap().to_owned()
}

fn calendar_of(f: &Fixture, who: &Person, kind: &str) -> String {
    let listed = who.rest(f, "GET", "/calendars", "", &Value::Null);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    let found = items.iter().find(|item| item["kind"] == kind).unwrap();
    found["id"].as_str().unwrap().to_owned()
}

fn timed_event(calendar: &str, title: &str) -> Value {
    let at = |time: &str| {
        json!({
            "date_time": format!("2027-03-23T{time}:00"),
            "time_zone": "Europe/Berlin"
        })
    };
    json!({
        "calendar": calendar,
        "title": title,
        "start": at("10:00"),
        "end": at("11:00"),
        "repeat": null,
        "location": null,
        "notes": null
    })
}

fn all_day_event(calendar: &str, title: &str) -> Value {
    json!({
        "calendar": calendar,
        "title": title,
        "start": {"date": "2027-03-22"},
        "end": {"date": "2027-03-23"},
        "repeat": null,
        "location": null,
        "notes": null
    })
}

fn event_ical(uid: &str, title: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Stube//Test//EN\r\nBEGIN:VEVENT\r\n\
         UID:{uid}\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270323T090000Z\r\n\
         DTEND:20270323T100000Z\r\nSUMMARY:{title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

fn save_dav(phone: &Phone, folder: &str, name: &str, ical: &str) -> String {
    let headers = [("If-None-Match", "*"), ("Content-Type", "text/calendar")];
    let saved = phone.send("PUT", &format!("{folder}{name}"), &headers, ical);
    assert_eq!(saved.status, 201, "{}", saved.text);
    saved.headers["etag"].trim_matches('"').to_owned()
}

fn delete_dav(phone: &Phone, folder: &str, name: &str, tag: &str) -> Reply {
    let quoted = format!("\"{tag}\"");
    phone.send(
        "DELETE",
        &format!("{folder}{name}"),
        &[("If-Match", &quoted)],
        "",
    )
}

fn save_ical(f: &Fixture, who: &Person, calendar: &str, ical: &str) -> (String, String) {
    let id = Uuid::now_v7().to_string();
    let saved = who.rest(
        f,
        "PUT",
        &format!("/events/{id}"),
        "",
        &json!({"calendar": calendar, "ical": ical}),
    );
    assert_eq!(saved.status, 200, "{}", saved.text);
    (id, saved.headers["etag"].clone())
}

async fn kept_rows(f: &Fixture) -> Vec<KeptRow> {
    let pool = f.admin_pool().await;
    let rows = sqlx::query_as(
        "SELECT id,calendar_id,event_id,href,uid,payload,summary->>'name' AS summary_name,
                summary->>'starts_at' AS starts_at,reason,kept_at
         FROM m_calendar.kept_events ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    rows
}

async fn kept_count(f: &Fixture) -> i64 {
    let pool = f.admin_pool().await;
    let count = sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    pool.close().await;
    count
}

async fn event_row(f: &Fixture, id: Uuid) -> Option<EventRow> {
    let pool = f.admin_pool().await;
    let row = sqlx::query_as(
        "SELECT id,href,uid,etag,payload,revision FROM m_calendar.events WHERE id=$1",
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .unwrap();
    pool.close().await;
    row
}

async fn event_row_by_href(f: &Fixture, href: &str, calendar: Option<Uuid>) -> Option<EventRow> {
    let pool = f.admin_pool().await;
    let row = sqlx::query_as(
        "SELECT id,href,uid,etag,payload,revision FROM m_calendar.events
         WHERE href=$1 AND calendar_id IS NOT DISTINCT FROM $2",
    )
    .bind(href)
    .bind(calendar)
    .fetch_optional(&pool)
    .await
    .unwrap();
    pool.close().await;
    row
}

async fn event_row_by_uid(f: &Fixture, uid: &str, calendar: Option<Uuid>) -> Option<EventRow> {
    let pool = f.admin_pool().await;
    let row = sqlx::query_as(
        "SELECT id,href,uid,etag,payload,revision FROM m_calendar.events
         WHERE uid=$1 AND calendar_id IS NOT DISTINCT FROM $2",
    )
    .bind(uid)
    .bind(calendar)
    .fetch_optional(&pool)
    .await
    .unwrap();
    pool.close().await;
    row
}

async fn events_in(f: &Fixture, calendar: Option<Uuid>) -> i64 {
    let pool = f.admin_pool().await;
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM m_calendar.events WHERE calendar_id IS NOT DISTINCT FROM $1",
    )
    .bind(calendar)
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    count
}

async fn wait_for_search(f: &Fixture, token: &str, query: &str, present: bool) -> Reply {
    let path = format!("/api/v1/search?mode=lexical&query={query}");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let found = f.rest(token, "GET", &path, None);
        if found.text.to_lowercase().contains(query) == present {
            return found;
        }
        assert!(Instant::now() < deadline, "{}", found.text);
        sleep(Duration::from_millis(50)).await;
    }
}

async fn wait_for_search_ids(f: &Fixture, token: &str, query: &str, wanted: &[String]) {
    let path = format!("/api/v1/search?mode=lexical&query={query}");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let found = f.rest(token, "GET", &path, None);
        assert_eq!(found.status, 200, "{}", found.text);
        let items = found.body["items"].as_array().unwrap();
        let found_ids: Vec<&str> = items
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        if wanted.iter().all(|id| found_ids.contains(&id.as_str())) {
            return;
        }
        assert!(Instant::now() < deadline, "{}", found.text);
        sleep(Duration::from_millis(50)).await;
    }
}

fn deletion_of(f: &Fixture, who: &Person, calendar: &str, name: &str) -> String {
    let listed = list_rest(f, who, calendar, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    let rows = listed.body["items"].as_array().unwrap();
    let row = rows.iter().find(|row| row["name"] == name);
    assert!(row.is_some(), "{}", listed.text);
    row.unwrap()["id"].as_str().unwrap().to_owned()
}

fn newest_deletion(f: &Fixture, who: &Person, calendar: &str) -> String {
    let listed = list_rest(f, who, calendar, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    listed.body["items"][0]["id"].as_str().unwrap().to_owned()
}

/// Creates one event through REST, deletes it and returns its ID, deletion ID and `ETag`.
fn deleted_event(
    f: &Fixture,
    who: &Person,
    calendar: &str,
    title: &str,
) -> (String, String, String) {
    let made = who.rest(f, "POST", "/events", "", &timed_event(calendar, title));
    assert_eq!(made.status, 201, "{}", made.text);
    let id = last(made.body["id"].as_str().unwrap()).to_owned();
    let tag = made.headers["etag"].clone();
    let deleted = delete_event(f, who, &id, &tag);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let deletion = deletion_of(f, who, calendar, title);
    (id, deletion, tag)
}

fn share_with(f: &Fixture, owner: &Person, calendar: &str, subject: &str, role: &str) -> String {
    let made = f.rest_with_idempotency(
        &owner.callers.0,
        "POST",
        SHARES,
        Some(json!({"object": calendar, "subject": subject, "role": role})),
        &key(),
    );
    assert!(made.status < 300, "{}", made.text);
    format!("{SHARES}/{}", made.body["id"].as_str().unwrap())
}

fn end_share(f: &Fixture, owner: &Person, share: &str) {
    let ended = f.rest(&owner.callers.0, "DELETE", share, None);
    assert_eq!(ended.status, 204, "{}", ended.text);
}

async fn scoped_person(f: &Fixture, anna: &Person, scopes: &str) -> Person {
    Person {
        account: anna.account,
        callers: (
            f.token_for(anna.account, "user", scopes, "/api"),
            f.token_for(anna.account, "agent", scopes, "/mcp"),
        ),
        phone: Phone::new(f, anna.account).await,
    }
}

async fn two(f: &Fixture) -> [Person; 2] {
    let anna = Person::new(f, f.new_member().await).await;
    [anna, Person::new(f, f.new_member().await).await]
}

fn viewer_cannot_list_or_restore(f: &Fixture, who: &Person, calendar: &str, deletion: &str) {
    let listed = list_rest(f, who, calendar, "");
    assert_eq!((listed.status, listed.problem()), (403, FORBIDDEN));
    let listed = list_tool(f, who, calendar, None, None);
    assert_eq!(listed.tool_problem()["type"], FORBIDDEN, "{}", listed.text);
    let restored = restore_rest(f, who, calendar, deletion);
    assert_eq!((restored.status, restored.problem()), (403, FORBIDDEN));
    let restored = restore_tool(f, who, calendar, deletion);
    assert_eq!(
        restored.tool_problem()["type"],
        FORBIDDEN,
        "{}",
        restored.text
    );
}

fn unknown_calendar_answers_alike(
    f: &Fixture,
    who: &Person,
    (calendar, deletion): (&str, &str),
    (unknown_calendar, unknown_deletion): (&str, &str),
) {
    let listed = list_rest(f, who, calendar, "");
    assert_eq!((listed.status, listed.problem()), (404, NOT_FOUND));
    let listed_tool = list_tool(f, who, calendar, None, None);
    assert_eq!(listed_tool.tool_problem()["type"], NOT_FOUND);
    let restored = restore_rest(f, who, calendar, deletion);
    assert_eq!((restored.status, restored.problem()), (404, NOT_FOUND));
    let restored_tool = restore_tool(f, who, calendar, deletion);
    assert_eq!(restored_tool.tool_problem()["type"], NOT_FOUND);
    assert_eq!(
        shape(&listed_tool, deletion),
        shape(
            &list_tool(f, who, unknown_calendar, None, None),
            unknown_deletion
        )
    );
    assert_eq!(
        shape(&restored_tool, deletion),
        shape(
            &restore_tool(f, who, unknown_calendar, unknown_deletion),
            unknown_deletion
        )
    );
}

async fn other_household_finds_nothing(f: &Fixture, club: &str, deletion: &str) {
    f.join_other().await;
    enable(f, f.other).await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    let away = Person {
        account: f.account,
        callers: (
            f.token("user", SCOPES, "/api", f.other),
            f.token("agent", SCOPES, "/mcp", f.other),
        ),
        phone: Phone::new(f, f.account).await,
    };
    let listed = list_rest(f, &away, club, "");
    assert_eq!((listed.status, listed.problem()), (404, NOT_FOUND));
    let listed = list_tool(f, &away, club, None, None);
    assert_eq!(listed.tool_problem()["type"], NOT_FOUND);
    let restored = restore_rest(f, &away, club, deletion);
    assert_eq!((restored.status, restored.problem()), (404, NOT_FOUND));
    let restored_tool = restore_tool(f, &away, club, deletion);
    assert_eq!(restored_tool.tool_problem()["type"], NOT_FOUND);
}

async fn guest_and_scoped_tokens_are_denied(
    f: &Fixture,
    anna: &Person,
    calendar: &str,
    deletion: &str,
) {
    let guest_account = f.new_member().await;
    let guest = Person::new(f, guest_account).await;
    demote(f, guest_account).await;
    assert_eq!(list_rest(f, &guest, calendar, "").status, 403);
    assert_eq!(restore_rest(f, &guest, calendar, deletion).status, 403);

    let none = scoped_person(f, anna, "core:read").await;
    assert_eq!(list_rest(f, &none, calendar, "").status, 403);
    assert_eq!(list_tool(f, &none, calendar, None, None).status, 403);
    assert_eq!(restore_rest(f, &none, calendar, deletion).status, 403);
    assert_eq!(restore_tool(f, &none, calendar, deletion).status, 403);

    let writer = scoped_person(f, anna, "core:read calendar:write").await;
    assert_eq!(list_rest(f, &writer, calendar, "").status, 403);
    assert_eq!(restore_rest(f, &writer, calendar, deletion).status, 403);
    let restored = restore_tool(f, &writer, calendar, deletion);
    assert_eq!(
        restored.tool_problem()["type"],
        FORBIDDEN,
        "{}",
        restored.text
    );

    let reader = scoped_person(f, anna, "core:read calendar:read").await;
    let listed = list_rest(f, &reader, calendar, "");
    assert_eq!((listed.status, listed.problem()), (403, FORBIDDEN));
    assert_eq!(restore_rest(f, &reader, calendar, deletion).status, 403);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deletions_parity() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let shared = calendar_of(&f, &anna, "shared");
    let first = anna.rest(
        &f,
        "POST",
        "/events",
        "",
        &all_day_event(&shared, "Parity One"),
    );
    assert_eq!(first.status, 201, "{}", first.text);
    let first_id = last(first.body["id"].as_str().unwrap());
    assert_eq!(
        delete_event(&f, &anna, first_id, &first.headers["etag"]).status,
        204
    );
    deleted_event(&f, &anna, &shared, "Parity Two");
    // A row whose summary was never stored takes its name from the payload.
    let pool = f.admin_pool().await;
    sqlx::query("UPDATE m_calendar.kept_events SET summary=NULL WHERE href=$1")
        .bind(format!("{first_id}.ics"))
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let rest_page = list_rest(&f, &anna, &shared, "?limit=1");
    assert_eq!(rest_page.status, 200, "{}", rest_page.text);
    let tool_page = list_tool(&f, &anna, &shared, Some(1), None);
    assert_eq!(tool_page.status, 200, "{}", tool_page.text);
    assert_eq!(tool_page.structured()["items"], rest_page.body["items"]);
    assert_eq!(rest_page.body["items"][0]["name"], "Parity Two");
    assert_eq!(rest_page.body["items"][0]["reason"], "deleted");
    assert_eq!(
        rest_page.body["items"][0]["starts_at"],
        "2027-03-23T09:00:00Z"
    );
    assert!(rest_page.body["items"][0]["kept_at"].is_string());
    assert!(rest_page.body["items"][0]["restorable_until"].is_string());

    let rest_cursor = rest_page.body["next_cursor"].as_str().unwrap().to_owned();
    let tool_cursor = tool_page.structured()["next_cursor"]
        .as_str()
        .unwrap()
        .to_owned();
    let rest_second = list_rest(
        &f,
        &anna,
        &shared,
        &format!("?limit=1&cursor={rest_cursor}"),
    );
    let tool_second = list_tool(&f, &anna, &shared, Some(1), Some(&tool_cursor));
    assert_eq!(tool_second.structured()["items"], rest_second.body["items"]);
    assert_eq!(rest_second.body["items"][0]["name"], "Parity One");
    assert_eq!(rest_second.body["items"][0]["starts_at"], "2027-03-22");
    assert_eq!(rest_second.body["next_cursor"], Value::Null);
    assert_eq!(tool_second.structured()["next_cursor"], Value::Null);
    let both = list_rest(&f, &anna, &shared, "");
    let both_tool = list_tool(&f, &anna, &shared, None, None);
    assert_eq!(both_tool.structured(), &both.body);
    let names: Vec<_> = both.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Parity Two", "Parity One"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deletions_are_denied() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = add_calendar(&f, &anna, "Club");
    let made = anna.rest(
        &f,
        "POST",
        "/events",
        "",
        &timed_event(&club, "Clinic Event"),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = last(made.body["id"].as_str().unwrap());
    assert_eq!(
        delete_event(&f, &anna, id, &made.headers["etag"]).status,
        204
    );
    let deletion = newest_deletion(&f, &anna, &club);
    let unknown_calendar = format!("stube:calendar:added:{}", Uuid::now_v7());
    let unknown_deletion = Uuid::now_v7().to_string();

    let viewer_account = f.new_member().await;
    let viewer = Person::new(&f, viewer_account).await;
    let share = share_with(&f, &anna, &club, &account_subject(viewer_account), "viewer");
    viewer_cannot_list_or_restore(&f, &viewer, &club, &deletion);
    end_share(&f, &anna, &share);

    let outsider = Person::new(&f, f.new_member().await).await;
    unknown_calendar_answers_alike(
        &f,
        &outsider,
        (&club, &deletion),
        (&unknown_calendar, &unknown_deletion),
    );

    let anna_private = calendar_of(&f, &anna, "private");
    let made = anna.rest(
        &f,
        "POST",
        "/events",
        "",
        &timed_event(&anna_private, "Secret"),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let mine = last(made.body["id"].as_str().unwrap());
    assert_eq!(
        delete_event(&f, &anna, mine, &made.headers["etag"]).status,
        204
    );
    let private_deletion = newest_deletion(&f, &anna, &anna_private);
    unknown_calendar_answers_alike(
        &f,
        &ben,
        (&anna_private, &private_deletion),
        (&unknown_calendar, &unknown_deletion),
    );

    other_household_finds_nothing(&f, &club, &deletion).await;
    guest_and_scoped_tokens_are_denied(&f, &anna, &club, &deletion).await;
    assert_eq!(kept_count(&f).await, 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_in_the_list_means_nobody() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = add_calendar(&f, &anna, "Club");
    let (_, deletion, _) = deleted_event(&f, &anna, &club, "Solo");
    let pool = f.admin_pool().await;
    sqlx::query("UPDATE m_calendar.kept_events SET seen_by='{}'::uuid[] WHERE id=$1")
        .bind(Uuid::parse_str(&deletion).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let listed = list_rest(&f, &anna, &club, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    assert_eq!(listed.body["items"], json!([]));
    let tool = list_tool(&f, &anna, &club, None, None);
    assert_eq!(tool.structured()["items"], json!([]));
    let restored = restore_rest(&f, &anna, &club, &deletion);
    assert_eq!((restored.status, restored.problem()), (404, NOT_FOUND));
    let tool = restore_tool(&f, &anna, &club, &deletion);
    assert_eq!(tool.tool_problem()["type"], NOT_FOUND);
    assert_eq!(
        events_in(&f, Some(Uuid::parse_str(last(&club)).unwrap())).await,
        0
    );
    assert_eq!(kept_count(&f).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_before_the_share_stays_unknown() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = add_calendar(&f, &anna, "Club");
    let (_, early, _) = deleted_event(&f, &anna, &club, "Before Sharing");
    let share = share_with(&f, &anna, &club, &account_subject(ben.account), "editor");

    assert_eq!(list_rest(&f, &ben, &club, "").body["items"], json!([]));
    assert_eq!(
        list_tool(&f, &ben, &club, None, None).structured()["items"],
        json!([])
    );
    let refused = restore_rest(&f, &ben, &club, &early);
    assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
    assert_eq!(
        restore_tool(&f, &ben, &club, &early).tool_problem()["type"],
        NOT_FOUND
    );

    // What is deleted from now on is seen by both; Anna still sees what she deleted before.
    let (_, later, _) = deleted_event(&f, &ben, &club, "After Sharing");
    let ben_listed = list_rest(&f, &ben, &club, "");
    assert_eq!(
        ben_listed.body["items"].as_array().unwrap().len(),
        1,
        "{}",
        ben_listed.text
    );
    assert_eq!(ben_listed.body["items"][0]["id"], later);
    let anna_listed = list_rest(&f, &anna, &club, "");
    let anna_ids: Vec<_> = anna_listed.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect();
    assert_eq!(anna_ids.len(), 2);
    assert!(anna_ids.contains(&early.as_str()));
    assert!(anna_ids.contains(&later.as_str()));
    end_share(&f, &anna, &share);
    assert_eq!(list_rest(&f, &ben, &club, "").status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_that_moves_did_not_delete() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let ical = event_ical("moving-uid", "Moving event");
    let tag = save_dav(&phone, DAV_HOUSEHOLD, "moving.ics", &ical);
    let deleted = delete_dav(&phone, DAV_HOUSEHOLD, "moving.ics", &tag);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let moved = event_ical("moving-uid", "Moved event");
    save_dav(&phone, DAV_PRIVATE, "moved.ics", &moved);

    let shared = calendar_of(&f, &anna, "shared");
    // Anna sees it in her private calendar, so it is not shown as deleted.
    assert_eq!(list_rest(&f, &anna, &shared, "").body["items"], json!([]));
    assert_eq!(
        list_tool(&f, &anna, &shared, None, None).structured()["items"],
        json!([])
    );
    // Ben cannot see Anna's private calendar, so for him the event is still deleted.
    let seen = list_rest(&f, &ben, &shared, "");
    assert_eq!(seen.status, 200, "{}", seen.text);
    assert_eq!(seen.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(seen.body["items"][0]["name"], "Moving event");
    assert_eq!(seen.body["items"][0]["starts_at"], "2027-03-23T09:00:00Z");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restored_event_is_on_every_surface() {
    let f = enabled().await;
    let full = "core:read core:write calendar:read calendar:write";
    let who = Person {
        account: f.account,
        callers: (
            f.token("user", full, "/api", f.home),
            f.token("agent", full, "/mcp", f.home),
        ),
        phone: Phone::new(&f, f.account).await,
    };
    let phone = Phone::new(&f, f.account).await;
    let shared = shared_id(&f);

    let tag = save_dav(&phone, DAV_HOUSEHOLD, "ada.ics", PICKUP);
    let before = event_row_by_href(&f, "ada.ics", None).await.unwrap();
    let global = format!("stube:calendar:event:{}", before.id);
    wait_for_search(&f, &who.callers.0, "pickup", true).await;
    let days_before = occurrences(&f, &who.callers, &MARCH);
    assert!(
        days_before.text.contains("Practice pickup"),
        "{}",
        days_before.text
    );

    let deleted = delete_event(&f, &who, &before.id.to_string(), &format!("\"{tag}\""));
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let deletion = newest_deletion(&f, &who, &shared);
    let restored = restore_rest(&f, &who, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(restored.body["id"], global);
    assert_eq!(restored.body["calendar"], shared);
    assert_eq!(restored.body["ical"], PICKUP);
    let revision = restored.body["etag"].as_str().unwrap();
    assert_eq!(restored.headers["etag"], revision);
    assert_eq!(restored.body["event"]["title"], "Practice pickup");
    assert_eq!(restored.body["has_reminder"], false);
    assert_eq!(list_rest(&f, &who, &shared, "").body["items"], json!([]));

    let after = event_row_by_href(&f, "ada.ics", None).await.unwrap();
    assert_eq!(after.payload, before.payload);
    assert_eq!(after.id, before.id);
    assert_eq!(after.uid, before.uid);
    assert_ne!(after.etag, before.etag);
    assert!(after.revision > before.revision);
    assert_eq!(
        phone
            .send("GET", &format!("{DAV_HOUSEHOLD}ada.ics"), &[], "")
            .text,
        PICKUP
    );
    let listing = phone.send("PROPFIND", DAV_HOUSEHOLD, &[("Depth", "1")], "");
    assert_eq!(listing.status, 207, "{}", listing.text);
    assert!(listing.text.contains("ada.ics"), "{}", listing.text);
    let read = who.text(&f, &before.id.to_string());
    assert_eq!(read.body["ical"], PICKUP);
    let mcp = f.mcp_call(&who.callers.1, "calendar_get_event", &json!({"id": global}));
    assert_eq!(mcp.structured(), &read.body, "{}", mcp.text);
    let found = wait_for_search(&f, &who.callers.0, "pickup", true).await;
    assert!(found.text.contains("Practice pickup"), "{}", found.text);
    let days_after = occurrences(&f, &who.callers, &MARCH);
    assert!(
        days_after.text.contains("Practice pickup"),
        "{}",
        days_after.text
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_keeps_the_current_version() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let shared = calendar_of(&f, &anna, "shared");
    let uid = "two-versions";
    let first = event_ical(uid, "Old Version");
    let tag = save_dav(&phone, DAV_HOUSEHOLD, "old.ics", &first);
    delete_dav(&phone, DAV_HOUSEHOLD, "old.ics", &tag);
    let deletion = newest_deletion(&f, &anna, &shared);
    let second = event_ical(uid, "New Version");
    save_dav(&phone, DAV_HOUSEHOLD, "new.ics", &second);
    let current = event_row_by_href(&f, "new.ics", None).await.unwrap();

    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(restored.body["event"]["title"], "Old Version");
    assert_eq!(
        restored.body["id"],
        format!("stube:calendar:event:{}", current.id)
    );
    let live = event_row_by_href(&f, "new.ics", None).await.unwrap();
    assert_eq!(live.payload, first);
    assert_eq!(live.id, current.id);
    assert!(live.revision > current.revision);
    let kept = kept_rows(&f).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "replaced");
    assert_eq!(kept[0].payload, second);
    assert_eq!(kept[0].event_id, Some(current.id));
    assert_eq!(kept[0].href, "new.ics");
    assert_eq!(kept[0].uid, uid);
    assert_eq!(kept[0].calendar_id, None);
    assert_eq!(kept[0].summary_name.as_deref(), Some("New Version"));
    assert!(kept[0].starts_at.is_some());
    let listed = list_rest(&f, &anna, &shared, "");
    assert_eq!(listed.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed.body["items"][0]["reason"], "replaced");
    assert_eq!(listed.body["items"][0]["name"], "New Version");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_the_same_writes_nothing() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let shared = calendar_of(&f, &anna, "shared");
    let uid = "same-again";
    let first = event_ical(uid, "Same Person");
    let tag = save_dav(&phone, DAV_HOUSEHOLD, "first.ics", &first);
    delete_dav(&phone, DAV_HOUSEHOLD, "first.ics", &tag);
    let deletion = newest_deletion(&f, &anna, &shared);
    // The same event comes back, folded and with another DTSTAMP.
    let again = first
        .replace("SUMMARY:Same Person", "SUMMARY:Same\r\n  Person")
        .replace("DTSTAMP:20270101T000000Z", "DTSTAMP:20270102T000000Z");
    save_dav(&phone, DAV_HOUSEHOLD, "again.ics", &again);
    let current = event_row_by_href(&f, "again.ics", None).await.unwrap();
    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(restored.body["etag"], format!("\"{}\"", current.etag));
    let after = event_row_by_href(&f, "again.ics", None).await.unwrap();
    assert_eq!(after.etag, current.etag);
    assert_eq!(after.revision, current.revision);
    assert_eq!(after.payload, current.payload);
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_into_a_full_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let shared = calendar_of(&f, &anna, "shared");
    let (_, deletion, _) = deleted_event(&f, &anna, &shared, "Will Return");
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO m_calendar.events
           (household_id,id,href,uid,etag,payload,indexed,first_start,last_end,
            calendar_id,revision,unsearched)
         SELECT $1,gen_random_uuid(),n||'.ics','fill-'||n,gen_random_uuid(),
                'BEGIN:VCALENDAR',true,NULL,NULL,NULL,core.next_version(0),false
         FROM generate_series(1,20000) AS n",
    )
    .bind(f.home)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    assert_eq!(events_in(&f, None).await, 20_000);
    let refused = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(
        (refused.status, refused.problem()),
        (507, FULL),
        "{}",
        refused.text
    );
    let refused = restore_tool(&f, &anna, &shared, &deletion);
    assert_eq!(refused.tool_problem()["type"], FULL, "{}", refused.text);
    assert_eq!(events_in(&f, None).await, 20_000);
    assert_eq!(kept_count(&f).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_when_the_address_is_taken() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let shared = calendar_of(&f, &anna, "shared");
    let uid = "address-taken";
    let event = event_ical(uid, "Old Address");
    let tag = save_dav(&phone, DAV_HOUSEHOLD, "taken.ics", &event);
    let old = event_row_by_href(&f, "taken.ics", None).await.unwrap();
    delete_dav(&phone, DAV_HOUSEHOLD, "taken.ics", &tag);
    let deletion = newest_deletion(&f, &anna, &shared);
    // Another event takes the old address and the old event ID.
    let other = event_ical("other-uid", "Other Event");
    save_dav(&phone, DAV_HOUSEHOLD, "taken.ics", &other);
    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_calendar.events SET id=$1 WHERE href='taken.ics' AND calendar_id IS NULL",
    )
    .bind(old.id)
    .execute(&pool)
    .await
    .unwrap();
    // The restored row has no event ID either.
    sqlx::query("UPDATE m_calendar.kept_events SET event_id=NULL WHERE id=$1")
        .bind(Uuid::parse_str(&deletion).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    let moved = event_row_by_uid(&f, uid, None).await.unwrap();
    assert_ne!(moved.href, "taken.ics");
    assert!(
        std::path::Path::new(&moved.href)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ics"))
    );
    assert!(Uuid::parse_str(moved.href.trim_end_matches(".ics")).is_ok());
    assert_eq!(moved.payload, event);
    assert_ne!(moved.id, old.id);
    let other_still = event_row_by_href(&f, "taken.ics", None).await.unwrap();
    assert_eq!(other_still.payload, other);
    assert_eq!(other_still.id, old.id);
    assert_eq!(
        phone
            .send("GET", &format!("{DAV_HOUSEHOLD}taken.ics"), &[], "")
            .text,
        other
    );
    assert_eq!(
        phone
            .send("GET", &format!("{DAV_HOUSEHOLD}{}", moved.href), &[], "")
            .text,
        event
    );
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_when_another_event_kept_the_old_id() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let shared = calendar_of(&f, &anna, "shared");
    let uid = "old-id-taken";
    let event = event_ical(uid, "Taken Person");
    let tag = save_dav(&phone, DAV_HOUSEHOLD, "taken.ics", &event);
    let old = event_row_by_href(&f, "taken.ics", None).await.unwrap();
    delete_dav(&phone, DAV_HOUSEHOLD, "taken.ics", &tag);
    let deletion = newest_deletion(&f, &anna, &shared);
    wait_for_search(&f, &anna.callers.0, "taken", false).await;
    // Another event takes the old address and the old event ID.
    let other = event_ical("other-uid", "Other Person");
    save_dav(&phone, DAV_HOUSEHOLD, "taken.ics", &other);
    wait_for_search(&f, &anna.callers.0, "other", true).await;
    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_calendar.events SET id=$1 WHERE href='taken.ics' AND calendar_id IS NULL",
    )
    .bind(old.id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE core.search_documents SET object_id=$1
         WHERE kind='calendar/event' AND title='Other Person'",
    )
    .bind(old.id)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    let moved = event_row_by_uid(&f, uid, None).await.unwrap();
    assert_ne!(moved.href, "taken.ics");
    assert_eq!(moved.payload, event);
    assert_ne!(moved.id, old.id);
    let other_still = event_row_by_href(&f, "taken.ics", None).await.unwrap();
    assert_eq!(other_still.payload, other);
    assert_eq!(other_still.id, old.id);
    let wanted = [
        format!("stube:calendar:event:{}", moved.id),
        format!("stube:calendar:event:{}", other_still.id),
    ];
    wait_for_search_ids(&f, &anna.callers.0, "person", &wanted).await;
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreadable_event_is_refused_and_stays() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let shared = calendar_of(&f, &anna, "shared");
    let (_, deletion, _) = deleted_event(&f, &anna, &shared, "Broken Event");
    let before = kept_rows(&f).await.pop().unwrap();
    let pool = f.admin_pool().await;
    sqlx::query("UPDATE m_calendar.kept_events SET payload=$1 WHERE id=$2")
        .bind("not an event")
        .bind(Uuid::parse_str(&deletion).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let assert_refused = |reply: &Reply, tool: bool| {
        if tool {
            let problem = reply.tool_problem();
            assert_eq!(problem["type"], UNREADABLE, "{}", reply.text);
            assert_eq!(problem["status"], 409, "{}", reply.text);
            let detail = problem["detail"].as_str().unwrap_or_default();
            assert!(
                detail.contains("cannot be read") && detail.contains("cannot be restored"),
                "{}",
                reply.text
            );
        } else {
            assert_eq!(
                (reply.status, reply.problem()),
                (409, UNREADABLE),
                "{}",
                reply.text
            );
            let detail = reply.body["detail"].as_str().unwrap_or_default();
            assert!(
                detail.contains("cannot be read") && detail.contains("cannot be restored"),
                "{}",
                reply.text
            );
        }
    };
    // The stored name and day are still shown without reading the payload.
    let listed = list_rest(&f, &anna, &shared, "");
    assert_eq!(listed.body["items"][0]["name"], "Broken Event");
    assert!(listed.body["items"][0]["starts_at"].is_string());
    assert_refused(&restore_rest(&f, &anna, &shared, &deletion), false);
    assert_refused(&restore_tool(&f, &anna, &shared, &deletion), true);
    let rows = kept_rows(&f).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, before.id);
    assert_eq!(rows[0].payload, "not an event");
    assert_eq!(events_in(&f, None).await, 0);

    // Now an event with the same UID is in the calendar.
    let current = event_ical(&before.uid, "Current Event");
    save_dav(&phone, DAV_HOUSEHOLD, "current.ics", &current);
    let live = event_row_by_href(&f, "current.ics", None).await.unwrap();
    assert_refused(&restore_rest(&f, &anna, &shared, &deletion), false);
    assert_refused(&restore_tool(&f, &anna, &shared, &deletion), true);
    let rows = kept_rows(&f).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, before.id);
    assert_eq!(rows[0].payload, "not an event");
    let after = event_row_by_href(&f, "current.ics", None).await.unwrap();
    assert_eq!(after.id, live.id);
    assert_eq!(after.etag, live.etag);
    assert_eq!(after.revision, live.revision);
    assert_eq!(after.payload, current);
    assert_eq!(events_in(&f, None).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeated_restore() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = add_calendar(&f, &anna, "Club");
    let (_, deletion, _) = deleted_event(&f, &anna, &club, "Twice");
    let once = key();
    let first = restore_rest_key(&f, &anna, &club, &deletion, &once);
    assert_eq!(first.status, 200, "{}", first.text);
    let again = restore_rest_key(&f, &anna, &club, &deletion, &once);
    assert_eq!(again.status, 200);
    assert!(again.idempotency_replayed());
    assert_eq!(again.body, first.body);
    assert_eq!(
        events_in(&f, Some(Uuid::parse_str(last(&club)).unwrap())).await,
        1
    );

    // Through the assistant as well.
    let (_, deletion, _) = deleted_event(&f, &anna, &club, "Twice Tool");
    let once = key();
    let first = restore_tool_key(&f, &anna, &club, &deletion, &once);
    assert_eq!(
        first.tool_problem()["status"],
        Value::Null,
        "{}",
        first.text
    );
    let again = restore_tool_key(&f, &anna, &club, &deletion, &once);
    assert_eq!(again.structured(), first.structured(), "{}", again.text);
    assert_eq!(
        events_in(&f, Some(Uuid::parse_str(last(&club)).unwrap())).await,
        2
    );

    // Without a key the row is gone.
    let gone = restore_rest(&f, &anna, &club, &deletion);
    assert_eq!((gone.status, gone.problem()), (404, NOT_FOUND));

    // Who lost the calendar gets 404 instead of the earlier answer.
    let share = share_with(&f, &anna, &club, &account_subject(ben.account), "editor");
    let (_, deletion, _) = deleted_event(&f, &anna, &club, "Shared Once");
    let once = key();
    let first = restore_rest_key(&f, &ben, &club, &deletion, &once);
    assert_eq!(first.status, 200, "{}", first.text);
    end_share(&f, &anna, &share);
    let again = restore_rest_key(&f, &ben, &club, &deletion, &once);
    assert_eq!((again.status, again.problem()), (404, NOT_FOUND));

    let share = share_with(&f, &anna, &club, &account_subject(ben.account), "editor");
    let (_, deletion, _) = deleted_event(&f, &anna, &club, "Tool Lost");
    let once = key();
    let first = restore_tool_key(&f, &ben, &club, &deletion, &once);
    assert_eq!(
        first.tool_problem()["status"],
        Value::Null,
        "{}",
        first.text
    );
    end_share(&f, &anna, &share);
    let again = restore_tool_key(&f, &ben, &club, &deletion, &once);
    assert_eq!(again.tool_problem()["type"], NOT_FOUND, "{}", again.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_restores_at_once_restore_once() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let shared = calendar_of(&f, &anna, "shared");
    let (_, deletion, _) = deleted_event(&f, &anna, &shared, "Once");
    let [first, second] = std::thread::scope(|scope| {
        let restore = || restore_rest(&f, &anna, &shared, &deletion);
        [scope.spawn(restore), scope.spawn(restore)].map(|run| run.join().unwrap())
    });
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 404], "{} / {}", first.text, second.text);
    assert_eq!(events_in(&f, None).await, 1);
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn too_late_to_restore() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let shared = calendar_of(&f, &anna, "shared");
    let (_, deletion, _) = deleted_event(&f, &anna, &shared, "Ancient");
    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_calendar.kept_events
         SET kept_at=now()-interval '30 days'-interval '1 minute' WHERE id=$1",
    )
    .bind(Uuid::parse_str(&deletion).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    // Before the daily job has run.
    assert_eq!(list_rest(&f, &anna, &shared, "").body["items"], json!([]));
    assert_eq!(
        list_tool(&f, &anna, &shared, None, None).structured()["items"],
        json!([])
    );
    let refused = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
    let refused = restore_tool(&f, &anna, &shared, &deletion);
    assert_eq!(refused.tool_problem()["type"], NOT_FOUND);
    assert_eq!(events_in(&f, None).await, 0);
    assert_eq!(kept_count(&f).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn earlier_versions_of_one_event_are_limited() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let shared = calendar_of(&f, &anna, "shared");
    let uid = "many-versions";
    let early = event_ical(uid, "Early Version");
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO m_calendar.kept_events
           (household_id,id,calendar_id,event_id,href,uid,payload,summary,revision,reason,kept_at)
         SELECT $1,('00000000-0000-7000-8000-'||lpad(n::text,12,'0'))::uuid,
                NULL,NULL,'old-'||n||'.ics',$2,$3,NULL,1,'replaced',
                now() - make_interval(secs => 100000 - n)
         FROM generate_series(1,20) AS n",
    )
    .bind(f.home)
    .bind(uid)
    .bind(&early)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_calendar.kept_events
           (household_id,id,calendar_id,event_id,href,uid,payload,summary,revision,reason,kept_at)
         VALUES ($1,'00000000-0000-7000-8000-000000000101',NULL,NULL,'other.ics',
                 'other-uid','BEGIN:VCALENDAR',NULL,1,'replaced',now()-interval '10 seconds'),
                ($1,'00000000-0000-7000-8000-000000000102',NULL,NULL,'else.ics',
                 'else-uid','BEGIN:VCALENDAR',NULL,1,'replaced',now()-interval '10 seconds')",
    )
    .bind(f.home)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let phone = Phone::new(&f, anna.account).await;
    let tag = save_dav(
        &phone,
        DAV_HOUSEHOLD,
        "current.ics",
        &event_ical(uid, "Current"),
    );
    delete_dav(&phone, DAV_HOUSEHOLD, "current.ics", &tag);
    let deletion = deletion_of(&f, &anna, &shared, "Current");
    let version = event_ical(uid, "Kept Version");
    save_dav(&phone, DAV_HOUSEHOLD, "kept.ics", &version);
    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);

    let rows = kept_rows(&f).await;
    let for_uid: Vec<_> = rows.iter().filter(|row| row.uid == uid).collect();
    assert_eq!(for_uid.len(), 20);
    let oldest_gone = rows
        .iter()
        .all(|row| row.id.to_string() != "00000000-0000-7000-8000-000000000001");
    assert!(oldest_gone);
    // The newest replaced row is the version that was current.
    assert!(for_uid.iter().any(|row| row.payload == version));
    let others: Vec<_> = rows
        .iter()
        .filter(|row| row.uid == "other-uid" || row.uid == "else-uid")
        .collect();
    assert_eq!(others.len(), 2);

    // The restored row makes room for the version that it replaces, so no other one goes.
    let middle = "00000000-0000-7000-8000-000000000010";
    let restored = restore_rest(&f, &anna, &shared, middle);
    assert_eq!(restored.status, 200, "{}", restored.text);
    let left = kept_rows(&f).await;
    let left: Vec<_> = left.iter().filter(|row| row.uid == uid).collect();
    assert_eq!(left.len(), 20);
    assert!(left.iter().any(|row| row.id == for_uid[0].id));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_always_asks() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let writer = Person {
        account: anna.account,
        callers: (
            f.token_for(anna.account, "user", "core:read calendar:write", "/api"),
            f.token_for(anna.account, "agent", "core:read calendar:write", "/mcp"),
        ),
        phone: Phone::new(&f, anna.account).await,
    };
    let shared = calendar_of(&f, &anna, "shared");
    let (_, deletion, _) = deleted_event(&f, &anna, &shared, "Quiet Club");
    let args = restore_args(&shared, &deletion);
    // The standing approval allows unattended writes, yet this tool still asks.
    let refused = f.mcp_call(&anna.callers.1, "calendar_restore_event", &args);
    assert!(refused.text.contains(REQUIRED), "{}", refused.text);
    assert_eq!(events_in(&f, None).await, 0);

    let ask = json!({"elicitation": {}});
    let asked = f.mcp_call_as(&anna.callers.1, "calendar_restore_event", &args, &ask);
    let message = asked.body["result"]["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap_or(&asked.text)
        .to_owned();
    assert!(
        message.contains("\"Household, seen by all but guests: Quiet Club\""),
        "{message}"
    );

    // No answer changes nothing.
    let declined = f.mcp_answered(
        &anna.callers.1,
        "calendar_restore_event",
        &args,
        &json!({"action": "decline"}),
    );
    assert!(
        declined.text.contains("confirmation-declined"),
        "{}",
        declined.text
    );
    assert_eq!(events_in(&f, None).await, 0);
    assert_eq!(kept_count(&f).await, 1);

    // A writer without calendar:read sees no name in the question.
    let writer_asked = f.mcp_call_as(&writer.callers.1, "calendar_restore_event", &args, &ask);
    let writer_message =
        writer_asked.body["result"]["inputRequests"]["confirm"]["params"]["message"]
            .as_str()
            .unwrap_or(&writer_asked.text);
    assert!(!writer_message.contains("Quiet Club"), "{writer_message}");

    // Restoring an earlier version over a current one says that it is replaced and kept.
    let phone = Phone::new(&f, anna.account).await;
    let uid = "replaced-question";
    let first = event_ical(uid, "Earlier Event");
    let tag = save_dav(&phone, DAV_HOUSEHOLD, "earlier.ics", &first);
    delete_dav(&phone, DAV_HOUSEHOLD, "earlier.ics", &tag);
    let earlier = deletion_of(&f, &anna, &shared, "Earlier Event");
    let second = event_ical(uid, "Current Event");
    save_dav(&phone, DAV_HOUSEHOLD, "current.ics", &second);
    let args = restore_args(&shared, &earlier);
    let asked = f.mcp_call_as(&anna.callers.1, "calendar_restore_event", &args, &ask);
    let message = asked.body["result"]["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap_or(&asked.text)
        .to_owned();
    // The name comes last, so that it cannot stand in for the rest.
    let expected = "Household, seen by all but guests, replaces the current version, which is kept: Earlier Event\"";
    assert!(message.contains(expected), "{message}");
    let absent = f.mcp_call(&anna.callers.1, "calendar_restore_event", &args);
    assert!(absent.text.contains(REQUIRED), "{}", absent.text);
    assert_eq!(events_in(&f, None).await, 1);
    assert_eq!(kept_count(&f).await, 2);
    let yes = f.mcp_agreed(&anna.callers.1, "calendar_restore_event", &args);
    assert_eq!(yes.tool_problem()["status"], Value::Null, "{}", yes.text);
    assert_eq!(
        event_row_by_href(&f, "current.ics", None)
            .await
            .unwrap()
            .payload,
        first
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_version_stays_apart_from_a_moved_event() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let phone = Phone::new(&f, anna.account).await;
    let shared = calendar_of(&f, &anna, "shared");
    let private = calendar_of(&f, &anna, "private");
    let uid = "apart-uid";
    // Make a replaced row for the event: restore an older deleted version over a newer one.
    let older = event_ical(uid, "Older Version");
    let older_tag = save_dav(&phone, DAV_HOUSEHOLD, "older.ics", &older);
    delete_dav(&phone, DAV_HOUSEHOLD, "older.ics", &older_tag);
    let deleted = newest_deletion(&f, &anna, &shared);
    let newer = event_ical(uid, "Newer Version");
    save_dav(&phone, DAV_HOUSEHOLD, "newer.ics", &newer);
    let restored = restore_rest(&f, &anna, &shared, &deleted);
    assert_eq!(restored.status, 200, "{}", restored.text);
    let replaced = kept_rows(&f)
        .await
        .into_iter()
        .find(|row| row.reason == "replaced")
        .unwrap();
    assert_eq!(replaced.payload, newer);
    let live_href = "newer.ics";
    let live = event_row_by_href(&f, live_href, None).await.unwrap();

    // Move the live event to Anna's Private and change it there afterwards.
    let moved = anna.rest(
        &f,
        "POST",
        &format!("/events/{}/move", live.id),
        &format!("\"{}\"", live.etag),
        &json!({"calendar": private}),
    );
    assert_eq!(moved.status, 200, "{}", moved.text);
    let new_id = last(moved.body["id"].as_str().unwrap());
    let changed = anna.rest(
        &f,
        "PATCH",
        &format!("/events/{new_id}"),
        moved.body["etag"].as_str().unwrap(),
        &json!({"title": "Later Private", "notes": "PrivateSecret"}),
    );
    assert_eq!(changed.status, 200, "{}", changed.text);

    // Ben sees only the replaced row from Household, nothing of the private event.
    let listed = list_rest(&f, &ben, &shared, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", listed.text);
    assert_eq!(items[0]["reason"], "replaced");
    assert_eq!(items[0]["name"], "Newer Version");
    let tool = list_tool(&f, &ben, &shared, None, None);
    assert_eq!(tool.structured(), &listed.body);
    for secret in ["Later Private", "PrivateSecret", "Older Version"] {
        assert!(!listed.text.contains(secret), "{}", listed.text);
    }

    // Restoring in Household makes an event there and leaves the private one as it was.
    let before_private = event_row(&f, Uuid::parse_str(new_id).unwrap())
        .await
        .unwrap();
    let deletion = items[0]["id"].as_str().unwrap();
    let restored_old = restore_rest(&f, &ben, &shared, deletion);
    assert_eq!(restored_old.status, 200, "{}", restored_old.text);
    assert_eq!(restored_old.body["event"]["title"], "Newer Version");
    let public = event_row_by_uid(&f, uid, None).await.unwrap();
    assert_eq!(public.payload, newer);
    let after_private = event_row(&f, Uuid::parse_str(new_id).unwrap())
        .await
        .unwrap();
    assert_eq!(after_private.payload, before_private.payload);
    assert_eq!(after_private.etag, before_private.etag);
    assert_eq!(after_private.revision, before_private.revision);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deleted_calendar_hides_its_kept_events() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = add_calendar(&f, &anna, "Club");
    let (_, _, _) = deleted_event(&f, &anna, &club, "Kept Event");
    let listed = list_rest(&f, &anna, &club, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    let original = listed.body["items"][0].clone();
    let deletion = original["id"].as_str().unwrap().to_owned();
    let kept_before = kept_rows(&f).await;

    let gone = anna.rest(
        &f,
        "DELETE",
        &format!("/calendars/{}", last(&club)),
        "",
        &Value::Null,
    );
    assert_eq!(gone.status, 204, "{}", gone.text);

    for (rest, tool) in [
        (
            list_rest(&f, &anna, &club, ""),
            list_tool(&f, &anna, &club, None, None),
        ),
        (
            restore_rest(&f, &anna, &club, &deletion),
            restore_tool(&f, &anna, &club, &deletion),
        ),
    ] {
        assert_eq!((rest.status, rest.problem()), (404, NOT_FOUND));
        assert_eq!(tool.tool_problem()["type"], NOT_FOUND);
    }
    assert_eq!(
        events_in(&f, Some(Uuid::parse_str(last(&club)).unwrap())).await,
        0
    );
    let kept_after = kept_rows(&f).await;
    assert_eq!(kept_after.len(), 1);
    assert_eq!(kept_after[0].id, kept_before[0].id);
    assert_eq!(kept_after[0].payload, kept_before[0].payload);
    assert_eq!(kept_after[0].kept_at, kept_before[0].kept_at);

    let back = anna.rest(
        &f,
        "POST",
        &format!("/calendars/{}/restore", last(&club)),
        "",
        &Value::Null,
    );
    assert_eq!(back.status, 200, "{}", back.text);
    let listed = list_rest(&f, &anna, &club, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    assert_eq!(listed.body["items"].as_array().unwrap().len(), 1);
    let row = &listed.body["items"][0];
    assert_eq!(row["id"], original["id"]);
    assert_eq!(row["reason"], original["reason"]);
    assert_eq!(row["restorable_until"], original["restorable_until"]);
    assert_eq!(row["name"], "Kept Event");
    let tool = list_tool(&f, &anna, &club, None, None);
    assert_eq!(tool.structured(), &listed.body);
    let restored = restore_rest(&f, &anna, &club, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(
        events_in(&f, Some(Uuid::parse_str(last(&club)).unwrap())).await,
        1
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_version_can_be_found_and_the_last_one_stays() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let shared = calendar_of(&f, &anna, "shared");
    let uid = "three-versions";
    let tag = save_dav(
        &phone,
        DAV_HOUSEHOLD,
        "a.ics",
        &event_ical(uid, "Firstling"),
    );
    delete_dav(&phone, DAV_HOUSEHOLD, "a.ics", &tag);
    // The list leaves the deletion out once the event is there again.
    let firstling = deletion_of(&f, &anna, &shared, "Firstling");
    save_dav(
        &phone,
        DAV_HOUSEHOLD,
        "b.ics",
        &event_ical(uid, "Secondary"),
    );
    let back = restore_rest(&f, &anna, &shared, &firstling);
    assert_eq!(back.status, 200, "{}", back.text);

    // The event changes several times before it goes, so search remembers a later revision.
    let id = last(back.body["id"].as_str().unwrap()).to_owned();
    let mut revision = back.headers["etag"].clone();
    for title in ["Thirdly", "Fourthly", "Lastling"] {
        let changed = anna.rest(
            &f,
            "PATCH",
            &format!("/events/{id}"),
            &revision,
            &json!({"title": title}),
        );
        assert_eq!(changed.status, 200, "{}", changed.text);
        revision.clone_from(&changed.headers["etag"]);
    }
    let gone = delete_event(&f, &anna, &id, &revision);
    assert_eq!(gone.status, 204, "{}", gone.text);
    wait_for_search(&f, &anna.callers.0, "lastling", false).await;

    let secondary = deletion_of(&f, &anna, &shared, "Secondary");
    let back = restore_rest(&f, &anna, &shared, &secondary);
    assert_eq!(back.status, 200, "{}", back.text);
    wait_for_search(&f, &anna.callers.0, "secondary", true).await;
    // What was deleted last is an earlier version of the event now.
    let listed = list_rest(&f, &anna, &shared, "");
    assert_eq!(listed.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed.body["items"][0]["name"], "Lastling");
    assert_eq!(listed.body["items"][0]["reason"], "replaced");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_event_without_a_title_or_an_end_has_a_name_and_a_day() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let shared = calendar_of(&f, &anna, "shared");
    let weekly = event_ical("weekly@test", "").replace("SUMMARY:\r\n", "RRULE:FREQ=WEEKLY\r\n");
    let (id, tag) = save_ical(&f, &anna, &shared, &weekly);
    let deleted = delete_event(&f, &anna, &id, &tag);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let path = format!("{API}{}", deletions_path(&shared));
    let german = [("Accept-Language", "de".to_owned())];
    let listed = f.rest_with_headers(&anna.callers.0, "GET", &path, &german, None);
    assert_eq!(listed.body["items"][0]["name"], "Ohne Titel");
    assert_eq!(listed.body["items"][0]["starts_at"], "2027-03-23T09:00:00Z");
    let listed = list_tool(&f, &anna, &shared, None, None);
    assert_eq!(listed.structured()["items"][0]["name"], "Untitled");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreadable_event_has_a_name_in_the_list() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let shared = calendar_of(&f, &anna, "shared");
    deleted_event(&f, &anna, &shared, "Broken");
    let pool = f.admin_pool().await;
    sqlx::query("UPDATE m_calendar.kept_events SET summary=NULL,payload='not an event'")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let path = format!("{API}{}", deletions_path(&shared));
    let german = [("Accept-Language", "de".to_owned())];
    let listed = f.rest_with_headers(&anna.callers.0, "GET", &path, &german, None);
    assert_eq!(listed.status, 200, "{}", listed.text);
    assert_eq!(listed.body["items"][0]["name"], "Nicht lesbarer Termin");
    assert_eq!(listed.body["items"][0]["starts_at"], Value::Null);
    let formal = [("Accept-Language", "de-x-formal".to_owned())];
    let listed = f.rest_with_headers(&anna.callers.0, "GET", &path, &formal, None);
    assert_eq!(listed.body["items"][0]["name"], "Nicht lesbarer Termin");
    let listed = list_tool(&f, &anna, &shared, None, None);
    assert_eq!(listed.structured()["items"][0]["name"], "Unreadable event");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_subscription_offers_no_deletions() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = add_calendar(&f, &anna, "Club");
    let (_, deletion, _) = deleted_event(&f, &anna, &club, "Moved to a feed");
    let pool = f.admin_pool().await;
    sqlx::query("INSERT INTO m_calendar.subscriptions (household_id,calendar_id) VALUES ($1,$2)")
        .bind(f.home)
        .bind(Uuid::parse_str(last(&club)).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let listed = list_rest(&f, &anna, &club, "");
    assert_eq!((listed.status, listed.problem()), (403, FORBIDDEN));
    let tool = list_tool(&f, &anna, &club, None, None);
    assert_eq!(tool.tool_problem()["type"], FORBIDDEN, "{}", tool.text);
    let restored = restore_rest(&f, &anna, &club, &deletion);
    assert_eq!((restored.status, restored.problem()), (403, FORBIDDEN));
    let tool = restore_tool(&f, &anna, &club, &deletion);
    assert_eq!(tool.tool_problem()["type"], FORBIDDEN, "{}", tool.text);
    let written = anna.rest(
        &f,
        "POST",
        "/events",
        "",
        &timed_event(&club, "Not allowed"),
    );
    assert_eq!((written.status, written.problem()), (403, FORBIDDEN));
    assert_eq!(kept_count(&f).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_series_comes_back_with_its_changed_days() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let shared = calendar_of(&f, &anna, "shared");
    let (id, tag) = save_ical(&f, &anna, &shared, SWIMMING);
    let deleted = delete_event(&f, &anna, &id, &tag);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let kept = kept_rows(&f).await;
    assert_eq!(kept.len(), 1);
    assert!(kept[0].payload.contains("RECURRENCE-ID"));
    assert!(kept[0].payload.contains("EXDATE"));

    let deletion = newest_deletion(&f, &anna, &shared);
    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(restored.body["ical"], SWIMMING);
    let read = anna.text(&f, &id);
    assert_eq!(read.status, 200, "{}", read.text);
    let ical = read.body["ical"].as_str().unwrap();
    assert_eq!(ical, SWIMMING);
    assert!(ical.contains("RECURRENCE-ID"));
    assert!(ical.contains("EXDATE"));

    let days = occurrences(&f, &anna.callers, &MARCH);
    assert_eq!(days.status, 200, "{}", days.text);
    let items = days.body["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|day| day["title"] == "Swimming (other pool)"),
        "{}",
        days.text
    );
    assert!(
        items
            .iter()
            .all(|day| !day["start"].as_str().unwrap().starts_with("2027-03-11")),
        "{}",
        days.text
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restored_event_rings_once() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let shared = calendar_of(&f, &anna, "shared");
    let (id, tag) = save_ical(&f, &anna, &shared, SWIMMING);
    let deleted = delete_event(&f, &anna, &id, &tag);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let deletion = newest_deletion(&f, &anna, &shared);
    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);

    let read = anna.text(&f, &id);
    assert_eq!(read.status, 200, "{}", read.text);
    assert_eq!(read.body["has_reminder"], true);
    assert_eq!(
        read.body["event"]["reminders"],
        json!([{"id": 0, "minutes_before_start": 15}])
    );
    let ical = read.body["ical"].as_str().unwrap();
    assert_eq!(
        ical.matches("BEGIN:VALARM").count(),
        SWIMMING.matches("BEGIN:VALARM").count(),
        "each reminder stays once"
    );
    // The days to come are there once each, and the left-out day has none.
    let days = occurrences(&f, &anna.callers, &MARCH);
    assert_eq!(days.status, 200, "{}", days.text);
    let items = days.body["items"].as_array().unwrap();
    let mut starts: Vec<_> = items
        .iter()
        .map(|day| {
            (
                day["id"].as_str().unwrap().to_owned(),
                day["start"].as_str().unwrap().to_owned(),
                day["recurrence_id"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let all = starts.len();
    starts.sort_unstable();
    starts.dedup();
    assert_eq!(starts.len(), all, "each day appears once");
    assert!(
        items
            .iter()
            .any(|day| day["title"] == "Swimming (other pool)"
                && day["start"] == "2027-03-17T17:30:00+01:00"),
        "{}",
        days.text
    );
    assert!(
        items
            .iter()
            .all(|day| !day["start"].as_str().unwrap().starts_with("2027-03-11")),
        "{}",
        days.text
    );
    f.stop().await;
}
