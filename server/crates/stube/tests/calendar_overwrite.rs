//! `CalDAV` writes without a condition replace or delete an event and keep the version before.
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

use household::{demote, enable, enabled, shared_id};
use parity::{Fixture, Reply};
use people::{API, Person, let_in};
use phone::Phone;
use serde_json::{Value, json};
use std::sync::Arc;
use stube_sdk::{
    BoxFuture, EgressError, HttpOutbound, OutboundRequest, OutboundResponse, db::sqlx,
};
use tokio::time::{Duration, Instant, sleep};
use uuid::Uuid;

const COLLECTION: &str = "/dav/calendar/household/";
const SCOPES: &str = "core:read core:write calendar:read calendar:write";
const VCAL: (&str, &str) = ("Content-Type", "text/calendar");
const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");
const SWIMMING: &str = include_str!("../../../../docs/calendar/samples/weekly-changed.ics");
const BEFORE_THUNDERBIRD: &str = include_str!("data/calendar/vet-before.ics");
const SENT_BY_THUNDERBIRD: &str = include_str!("data/calendar/vet-tb-sent.ics");

#[derive(Debug)]
struct EventRow {
    id: Uuid,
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
            uid: row.try_get("uid")?,
            etag: row.try_get("etag")?,
            payload: row.try_get("payload")?,
            revision: row.try_get("revision")?,
        })
    }
}

#[derive(Debug)]
struct KeptRow {
    event_id: Option<Uuid>,
    href: String,
    uid: String,
    payload: String,
    summary_name: Option<String>,
    revision: i64,
    reason: String,
}

impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for KeptRow {
    fn from_row(row: &'r sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row as _;
        Ok(Self {
            event_id: row.try_get("event_id")?,
            href: row.try_get("href")?,
            uid: row.try_get("uid")?,
            payload: row.try_get("payload")?,
            summary_name: row.try_get("summary_name")?,
            revision: row.try_get("revision")?,
            reason: row.try_get("reason")?,
        })
    }
}

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

async fn event_row(f: &Fixture, href: &str, calendar: Option<Uuid>) -> Option<EventRow> {
    let pool = f.admin_pool().await;
    let row = sqlx::query_as(
        "SELECT id,uid,etag,payload,revision FROM m_calendar.events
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

async fn kept_rows(f: &Fixture) -> Vec<KeptRow> {
    let pool = f.admin_pool().await;
    let rows = sqlx::query_as(
        "SELECT event_id,href,uid,payload,summary->>'name' AS summary_name,revision,reason
         FROM m_calendar.kept_events ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    rows
}

async fn kept_for(f: &Fixture, href: &str) -> Vec<KeptRow> {
    kept_rows(f)
        .await
        .into_iter()
        .filter(|row| row.href == href)
        .collect()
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

fn quoted(uuid: Uuid) -> String {
    format!("\"{uuid}\"")
}

fn event_ical(uid: &str, summary: &str, lines: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Stube//Test//EN\r\nBEGIN:VEVENT\r\n\
         UID:{uid}\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270323T100000Z\r\n\
         DTEND:20270323T110000Z\r\nSUMMARY:{summary}\r\n{lines}END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

fn create_dav(phone: &Phone, path: &str, ical: &str) -> String {
    let saved = phone.send("PUT", path, &[("If-None-Match", "*"), VCAL], ical);
    assert_eq!(saved.status, 201, "{}", saved.text);
    saved.headers["etag"].trim_matches('"').to_owned()
}

fn put_without_condition(phone: &Phone, path: &str, ical: &str) -> Reply {
    phone.send("PUT", path, &[VCAL], ical)
}

fn delete_without_condition(phone: &Phone, path: &str) -> Reply {
    phone.send("DELETE", path, &[], "")
}

fn assert_same_answer(one: &Reply, two: &Reply) {
    assert_eq!(one.status, two.status, "{} / {}", one.text, two.text);
    assert_eq!(one.text, two.text);
    let names = |reply: &Reply| reply.headers.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(one), names(two), "status {}", one.status);
    let volatile = ["date", "x-request-id", "ratelimit", "ratelimit-policy"];
    for (name, value) in &one.headers {
        if !volatile.contains(&name.as_str()) {
            assert_eq!(two.headers.get(name), Some(value), "{name}");
        }
    }
}

async fn wait_for_search_id(f: &Fixture, token: &str, query: &str, global: &str) -> Reply {
    let path = format!("/api/v1/search?mode=lexical&query={query}");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let found = f.rest(token, "GET", &path, None);
        assert_eq!(found.status, 200, "{}", found.text);
        let items = found.body["items"].as_array().unwrap();
        if items.iter().any(|item| item["id"] == global) {
            return found;
        }
        assert!(Instant::now() < deadline, "{}", found.text);
        sleep(Duration::from_millis(50)).await;
    }
}

async fn assert_event_on_surfaces(
    f: &Fixture,
    who: &Person,
    folder: &str,
    href: &str,
    row: &EventRow,
    query: &str,
) -> Value {
    let path = format!("{folder}{href}");
    let read = who.phone.send("GET", &path, &[], "");
    assert_eq!(read.status, 200, "{}", read.text);
    assert_eq!(read.text, row.payload);
    let etag = quoted(row.etag);
    assert_eq!(read.headers.get("etag"), Some(&etag), "{:?}", read.headers);

    let rest = who.rest(f, "GET", &format!("/events/{}", row.id), "", &Value::Null);
    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(rest.body["ical"], row.payload);
    let tool = who.tool(
        f,
        "get_event",
        &json!({"id": format!("stube:calendar:event:{}", row.id)}),
    );
    assert_eq!(tool.structured(), &rest.body, "{}", tool.text);

    let listing = who.phone.send("PROPFIND", folder, &[("Depth", "1")], "");
    assert_eq!(listing.status, 207, "{}", listing.text);
    let position = listing
        .text
        .find(&format!("<D:href>{path}</D:href>"))
        .unwrap();
    let block = &listing.text[position..];
    let end = block.find("</D:response>").unwrap_or(block.len());
    let xml_etag = etag.replace('"', "&quot;");
    assert!(
        block[..end].contains(&format!("<D:getetag>{xml_etag}</D:getetag>")),
        "{}",
        listing.text
    );

    let global = format!("stube:calendar:event:{}", row.id);
    let found = wait_for_search_id(f, &who.callers.0, query, &global).await;
    assert!(found.text.to_lowercase().contains(query), "{}", found.text);
    rest.body
}

fn restore_rest(f: &Fixture, who: &Person, calendar: &str, deletion: &str) -> Reply {
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
    ];
    let path = format!(
        "{API}/calendars/{}/deletions/{deletion}/restore",
        last(calendar)
    );
    f.rest_with_headers(&who.callers.0, "POST", &path, &headers, None)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn submit_my_changes_anyway() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let bob = Person::new(&f, f.new_member().await).await;
    let shared = shared_id(&f);
    let href = "vet.ics";
    let path = format!("{COLLECTION}{href}");
    create_dav(&anna.phone, &path, BEFORE_THUNDERBIRD);
    let original = event_row(&f, href, None).await.unwrap();

    // Another person changed the event on the web first.
    let edited = bob.rest(
        &f,
        "PATCH",
        &format!("/events/{}", original.id),
        &quoted(original.etag),
        &json!({"title": "Vet visit (rescheduled)", "notes": "Changed on the web"}),
    );
    assert_eq!(edited.status, 200, "{}", edited.text);
    let newer = event_row(&f, href, None).await.unwrap();
    assert!(newer.revision > original.revision);
    assert!(
        newer.payload.contains("Changed on the web"),
        "{}",
        newer.payload
    );

    // Thunderbird chooses "Submit my changes anyway" and sends no condition.
    let reply = put_without_condition(&anna.phone, &path, SENT_BY_THUNDERBIRD);
    assert_eq!(reply.status, 204, "{}", reply.text);
    let stored = event_row(&f, href, None).await.unwrap();
    assert_eq!(stored.id, original.id);
    assert_eq!(stored.uid, "ada-vet-visit@example.test");
    assert_eq!(stored.payload, SENT_BY_THUNDERBIRD);
    assert!(stored.revision > newer.revision);
    assert_eq!(
        reply.headers.get("etag"),
        Some(&quoted(stored.etag)),
        "{:?}",
        reply.headers
    );

    let kept = kept_for(&f, href).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "replaced");
    assert_eq!(kept[0].payload, newer.payload);
    assert_eq!(kept[0].revision, newer.revision);
    assert_eq!(kept[0].event_id, Some(newer.id));
    assert_eq!(
        kept[0].summary_name.as_deref(),
        Some("Vet visit (rescheduled)")
    );

    let body = assert_event_on_surfaces(&f, &anna, COLLECTION, href, &stored, "vaccination").await;
    assert_eq!(body["event"]["title"], "Vet visit");
    assert_eq!(body["event"]["location"], "Animal clinic");
    assert!(
        body["event"]["notes"]
            .as_str()
            .is_some_and(|notes| notes.contains("vaccination")),
        "{}",
        body
    );

    let deletions = anna.rest(
        &f,
        "GET",
        &format!("/calendars/{}/deletions", last(&shared)),
        "",
        &Value::Null,
    );
    assert_eq!(deletions.status, 200, "{}", deletions.text);
    let items = deletions.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", deletions.text);
    assert_eq!(items[0]["reason"], "replaced");
    assert_eq!(items[0]["name"], "Vet visit (rescheduled)");
    assert!(items[0]["starts_at"].is_string(), "{}", deletions.text);
    let deletion = items[0]["id"].as_str().unwrap();

    let restored = restore_rest(&f, &anna, &shared, deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(restored.body["ical"], newer.payload);
    let after = event_row(&f, href, None).await.unwrap();
    assert_eq!(after.payload, newer.payload);
    assert!(after.revision > stored.revision);
    let kept = kept_rows(&f).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].payload, SENT_BY_THUNDERBIRD);
    assert_eq!(kept[0].revision, stored.revision);
    assert_eq!(kept[0].reason, "replaced");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_event_twice_keeps_one() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let href = "twice.ics";
    let path = format!("{COLLECTION}{href}");
    let original = event_ical("twice-event", "Original", "");
    create_dav(&anna.phone, &path, &original);
    let before = event_row(&f, href, None).await.unwrap();
    let edit = event_ical("twice-event", "Edited", "LOCATION:Hall\r\n");

    let first = put_without_condition(&anna.phone, &path, &edit);
    assert_eq!(first.status, 204, "{}", first.text);
    let after = event_row(&f, href, None).await.unwrap();
    assert_eq!(after.payload, edit);
    assert_eq!(first.headers.get("etag"), Some(&quoted(after.etag)));
    assert_eq!(kept_count(&f).await, 1);
    let kept = kept_for(&f, href).await;
    assert_eq!(kept[0].payload, original);
    assert_eq!(kept[0].revision, before.revision);

    let again = put_without_condition(&anna.phone, &path, &edit);
    assert_eq!(again.status, 204, "{}", again.text);
    assert_eq!(again.headers.get("etag"), Some(&quoted(after.etag)));
    let same = event_row(&f, href, None).await.unwrap();
    assert_eq!(same.etag, after.etag);
    assert_eq!(same.revision, after.revision);
    assert_eq!(same.payload, after.payload);
    assert_eq!(kept_count(&f).await, 1);

    // The same event in another program's words: nothing is written and no ETag is sent.
    let folded = edit.replace("PRODID:-//Stube//Test//EN", "PRODID:-//Other//Program//EN");
    assert_ne!(folded, edit);
    let unchanged = put_without_condition(&anna.phone, &path, &folded);
    assert_eq!(unchanged.status, 204, "{}", unchanged.text);
    assert!(
        !unchanged.headers.contains_key("etag"),
        "stored text differs from the sent bytes: {:?}",
        unchanged.headers
    );
    let row = event_row(&f, href, None).await.unwrap();
    assert_eq!(row.etag, after.etag);
    assert_eq!(row.revision, after.revision);
    assert_eq!(row.payload, after.payload);
    assert_eq!(kept_count(&f).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn event_delete_without_a_condition() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let href = "gone.ics";
    let path = format!("{COLLECTION}{href}");
    let ical = event_ical("gone-event", "Gone event", "LOCATION:Town hall\r\n");
    create_dav(&anna.phone, &path, &ical);
    let before = event_row(&f, href, None).await.unwrap();

    let missing = delete_without_condition(&anna.phone, &format!("{COLLECTION}missing.ics"));
    assert_eq!(missing.status, 404, "{}", missing.text);
    assert_eq!(kept_count(&f).await, 0);

    let deleted = delete_without_condition(&anna.phone, &path);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    assert_eq!(anna.phone.send("GET", &path, &[], "").status, 404);
    assert!(event_row(&f, href, None).await.is_none());
    let kept = kept_for(&f, href).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "deleted");
    assert_eq!(kept[0].payload, before.payload);
    assert_eq!(kept[0].event_id, Some(before.id));
    assert_eq!(kept[0].href, href);
    assert_eq!(kept[0].uid, "gone-event");
    assert!(kept[0].revision > before.revision);
    assert_eq!(kept[0].summary_name.as_deref(), Some("Gone event"));

    let twice = delete_without_condition(&anna.phone, &path);
    assert_eq!(twice.status, 404, "{}", twice.text);
    assert_eq!(kept_count(&f).await, 1);
    let listed = anna.rest(&f, "GET", "/events", "", &Value::Null);
    assert_eq!(listed.body["ids"], json!([]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changed_after_it_was_deleted() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = shared_id(&f);
    let path = format!("{COLLECTION}back.ics");
    let newest = event_ical("back-event", "Newest Name", "LOCATION:Hall\r\n");
    create_dav(&anna.phone, &path, &newest);
    assert_eq!(delete_without_condition(&anna.phone, &path).status, 204);

    // The older copy arrives after the deletion. What was deleted stays in reach.
    let older = event_ical("back-event", "Older Name", "");
    let reply = put_without_condition(&anna.phone, &path, &older);
    assert_eq!(reply.status, 201, "{}", reply.text);
    let rows = listed(&f, &anna, &shared);
    let items = rows.as_array().unwrap();
    assert_eq!(items.len(), 1, "{rows}");
    assert_eq!(items[0]["name"], "Newest Name");
    assert_eq!(items[0]["reason"], "replaced");

    let deletion = items[0]["id"].as_str().unwrap();
    let restored = restore_rest(&f, &anna, &shared, deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(anna.phone.send("GET", &path, &[], "").text, newest);
    let kept = kept_for(&f, "back.ics").await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].payload, older);
    f.stop().await;
}

/// What can come back, which REST and the assistant both say.
fn listed(f: &Fixture, who: &Person, calendar: &str) -> Value {
    let rest = who.rest(
        f,
        "GET",
        &format!("/calendars/{}/deletions", last(calendar)),
        "",
        &Value::Null,
    );
    assert_eq!(rest.status, 200, "{}", rest.text);
    let tool = who.tool(f, "list_deletions", &json!({"calendar": calendar}));
    assert_eq!(
        tool.structured()["items"],
        rest.body["items"],
        "{}",
        tool.text
    );
    rest.body["items"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_again_after_it_was_deleted() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = shared_id(&f);
    let path = format!("{COLLECTION}same.ics");
    let text = event_ical("same-event", "Same", "");
    create_dav(&anna.phone, &path, &text);
    assert_eq!(delete_without_condition(&anna.phone, &path).status, 204);
    let reply = put_without_condition(&anna.phone, &path, &text);
    assert_eq!(reply.status, 201, "{}", reply.text);
    // Both say the same, so there is nothing to bring back.
    assert_eq!(listed(&f, &anna, &shared), json!([]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_versions_count_towards_the_limit() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = shared_id(&f);
    let path = format!("{COLLECTION}often.ics");
    for round in 0..22 {
        let text = event_ical("often-event", &format!("Round {round}"), "");
        let reply = put_without_condition(&anna.phone, &path, &text);
        assert_eq!(reply.status, 201, "{}", reply.text);
        assert_eq!(delete_without_condition(&anna.phone, &path).status, 204);
    }
    let reply = put_without_condition(&anna.phone, &path, &event_ical("often-event", "Last", ""));
    assert_eq!(reply.status, 201, "{}", reply.text);
    let rows = listed(&f, &anna, &shared);
    let names: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["name"])
        .collect();
    assert_eq!(names.len(), 20, "{names:?}");
    assert_eq!(names[0], "Round 21");
    assert_eq!(names[19], "Round 2");
    f.stop().await;
}

struct WaitingOutbound(stube_egress::Egress);

impl HttpOutbound for WaitingOutbound {
    fn check(&self, url: &str) -> Result<(), EgressError> {
        self.0.check(url)
    }

    fn send(&self, _: OutboundRequest) -> BoxFuture<'_, Result<OutboundResponse, EgressError>> {
        Box::pin(std::future::pending())
    }
}

async fn subscribed_fixture() -> Fixture {
    let f = Fixture::with_modules_env_and_egress(
        vec![Box::new(stube_calendar::Calendar::default())],
        &[("STUBE_JOBS__SHUTDOWN_GRACE", "0s")],
        Some(Arc::new(WaitingOutbound(
            stube_egress::Egress::new(Vec::new()).unwrap(),
        ))),
    )
    .await;
    enable(&f, f.home).await;
    f
}

async fn seed_event(f: &Fixture, calendar: Uuid) -> (Uuid, Uuid) {
    let id = Uuid::now_v7();
    let tag = Uuid::now_v7();
    let ical = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:seeded@example\r\n\
                DTSTAMP:20270101T000000Z\r\nDTSTART:20270323T100000Z\r\n\
                DTEND:20270323T110000Z\r\nSUMMARY:Seeded\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO m_calendar.events
         (household_id,id,href,uid,etag,payload,indexed,calendar_id)
         VALUES ($1,$2,'seeded.ics','seeded@example',$3,$4,true,$5)",
    )
    .bind(f.home)
    .bind(id)
    .bind(tag)
    .bind(ical)
    .bind(calendar)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    (id, tag)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscribed_event_stays_read_only() {
    let f = subscribed_fixture().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = f.client_token("stube-web", anna.account, "user", SCOPES, "/api");
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
    ];
    let made = f.rest_with_headers(
        &token,
        "POST",
        "/api/calendar/v1/subscriptions",
        &headers,
        Some(&json!({"address": "https://school.example/feed.ics", "name": "School"}).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let sub = Uuid::parse_str(last(made.body["id"].as_str().unwrap())).unwrap();
    let (event_id, tag) = seed_event(&f, sub).await;
    let folder = format!("/dav/calendar/{sub}/");
    let existing = format!("{folder}seeded.ics");
    let fresh = format!("{folder}new.ics");
    let tag_header = quoted(tag);

    let plain_put = put_without_condition(&anna.phone, &existing, PICKUP);
    let conditional_put =
        anna.phone
            .send("PUT", &existing, &[("If-Match", &tag_header), VCAL], PICKUP);
    assert_same_answer(&plain_put, &conditional_put);
    assert_eq!(plain_put.status, 403, "{}", plain_put.text);
    assert!(
        plain_put.text.contains("<D:need-privileges>"),
        "{}",
        plain_put.text
    );

    let plain_new = put_without_condition(&anna.phone, &fresh, PICKUP);
    let conditional_new = anna
        .phone
        .send("PUT", &fresh, &[("If-None-Match", "*"), VCAL], PICKUP);
    assert_same_answer(&plain_new, &conditional_new);
    assert_eq!(plain_new.status, 403, "{}", plain_new.text);

    let plain_delete = delete_without_condition(&anna.phone, &existing);
    let conditional_delete = anna
        .phone
        .send("DELETE", &existing, &[("If-Match", &tag_header)], "");
    assert_same_answer(&plain_delete, &conditional_delete);
    assert_eq!(plain_delete.status, 403, "{}", plain_delete.text);
    assert!(
        plain_delete.text.contains("<D:need-privileges>"),
        "{}",
        plain_delete.text
    );

    let kept = event_row(&f, "seeded.ics", Some(sub)).await.unwrap();
    assert_eq!(kept.id, event_id);
    assert_eq!(kept.etag, tag);
    assert!(kept.payload.contains("SUMMARY:Seeded"), "{}", kept.payload);
    assert_eq!(events_in(&f, Some(sub)).await, 1);
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whole_series_with_changed_and_left_out_days_replaces_as_one() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let href = "series.ics";
    let path = format!("{COLLECTION}{href}");
    let before = SWIMMING.replace("Swimming", "Swimming before");
    let after = SWIMMING.replace("Swimming", "Swimming after");
    create_dav(&anna.phone, &path, &before);
    let old = event_row(&f, href, None).await.unwrap();

    let reply = put_without_condition(&anna.phone, &path, &after);
    assert_eq!(reply.status, 204, "{}", reply.text);
    let new = event_row(&f, href, None).await.unwrap();
    assert_eq!(new.id, old.id);
    assert_eq!(new.uid, old.uid);
    assert_eq!(new.payload, after);
    assert!(new.revision > old.revision);
    assert_eq!(reply.headers.get("etag"), Some(&quoted(new.etag)));
    let kept = kept_for(&f, href).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "replaced");
    assert_eq!(kept[0].payload, before);
    assert_eq!(kept[0].revision, old.revision);
    for text in [&before, &after] {
        assert!(text.contains("RRULE:FREQ=WEEKLY"), "{text}");
        assert!(text.contains("EXDATE"), "{text}");
        assert!(text.contains("RECURRENCE-ID"), "{text}");
    }
    let read = anna.rest(&f, "GET", &format!("/events/{}", new.id), "", &Value::Null);
    assert_eq!(read.status, 200, "{}", read.text);
    assert_eq!(read.body["ical"], after);
    assert_eq!(read.body["event"]["title"], "Swimming after");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_creations_at_once() {
    use std::sync::Barrier;

    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let href = "race.ics";
    let path = format!("{COLLECTION}{href}");
    let first = event_ical("race-one", "First", "");
    let second = event_ical("race-two", "Second", "");
    let barrier = Barrier::new(2);
    let (one, two) = std::thread::scope(|scope| {
        let phone = &anna.phone;
        let barrier = &barrier;
        let path = &path;
        let first = &first;
        let second = &second;
        let one = scope.spawn(move || {
            barrier.wait();
            put_without_condition(phone, path, first)
        });
        let two = scope.spawn(move || {
            barrier.wait();
            put_without_condition(phone, path, second)
        });
        (one.join().unwrap(), two.join().unwrap())
    });
    let mut statuses = [one.status, two.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 403], "{} / {}", one.text, two.text);
    let refused = if one.status == 403 { &one } else { &two };
    assert!(refused.text.contains("no-uid-conflict"), "{}", refused.text);
    let stored = event_row(&f, href, None).await.unwrap();
    let winner = if one.status == 201 { &first } else { &second };
    assert_eq!(&stored.payload, winner);
    assert_eq!(events_in(&f, None).await, 1);
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_at_the_same_time() {
    use std::sync::Barrier;

    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let barrier = Barrier::new(2);
    for round in 1..=4 {
        let href = format!("race-edit-{round}.ics");
        let path = format!("{COLLECTION}{href}");
        let uid = format!("race-edit-{round}");
        let base = event_ical(&uid, "Race Start", "LOCATION:Hall\r\n");
        create_dav(&anna.phone, &path, &base);
        let before = event_row(&f, &href, None).await.unwrap();
        let conditional_body = event_ical(&uid, "Conditional", "LOCATION:Hall\r\n");
        let plain_body = event_ical(&uid, "Offline", "LOCATION:Hall\r\n");
        let revision = quoted(before.etag);
        let (conditional, plain) = std::thread::scope(|scope| {
            let phone = &anna.phone;
            let barrier = &barrier;
            let path = &path;
            let revision = &revision;
            let conditional_body = &conditional_body;
            let plain_body = &plain_body;
            let conditional = scope.spawn(move || {
                barrier.wait();
                let headers = [("If-Match", revision.as_str()), VCAL];
                phone.send("PUT", path, &headers, conditional_body)
            });
            let plain = scope.spawn(move || {
                barrier.wait();
                phone.send("PUT", path, &[VCAL], plain_body)
            });
            (conditional.join().unwrap(), plain.join().unwrap())
        });
        assert_eq!(plain.status, 204, "{}", plain.text);
        assert!(
            matches!(conditional.status, 204 | 412),
            "{} {}",
            conditional.status,
            conditional.text
        );
        let stored = event_row(&f, &href, None).await.unwrap();
        assert_eq!(stored.payload, plain_body);
        let kept = kept_for(&f, &href).await;
        assert_eq!(kept.len(), 1, "round {round}: {kept:?}");
        assert_eq!(kept[0].reason, "replaced");
        if conditional.status == 204 {
            assert_eq!(kept[0].payload, conditional_body);
            assert!(kept[0].revision > before.revision);
        } else {
            assert_eq!(kept[0].payload, base);
            assert_eq!(kept[0].revision, before.revision);
        }
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changed_uid_is_refused() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let one = format!("{COLLECTION}one.ics");
    let two = format!("{COLLECTION}two.ics");
    let first = event_ical("uid-one", "First", "");
    let second = event_ical("uid-two", "Second", "");
    create_dav(&anna.phone, &one, &first);
    create_dav(&anna.phone, &two, &second);
    let before_one = event_row(&f, "one.ics", None).await.unwrap();
    let before_two = event_row(&f, "two.ics", None).await.unwrap();

    let elsewhere = put_without_condition(&anna.phone, &one, &event_ical("uid-two", "Taken", ""));
    assert_eq!(elsewhere.status, 403, "{}", elsewhere.text);
    assert!(
        elsewhere.text.contains("no-uid-conflict"),
        "{}",
        elsewhere.text
    );
    assert!(
        elsewhere.text.contains(&format!("<D:href>{two}</D:href>")),
        "{}",
        elsewhere.text
    );
    let new_uid = put_without_condition(&anna.phone, &one, &event_ical("uid-new", "New UID", ""));
    assert_eq!(new_uid.status, 403, "{}", new_uid.text);
    assert!(new_uid.text.contains("no-uid-conflict"), "{}", new_uid.text);

    assert_eq!(
        event_row(&f, "one.ics", None).await.unwrap().etag,
        before_one.etag
    );
    assert_eq!(
        event_row(&f, "two.ics", None).await.unwrap().etag,
        before_two.etag
    );
    assert_eq!(kept_count(&f).await, 0);
    assert_eq!(events_in(&f, None).await, 2);
    f.stop().await;
}

fn bearer_dav(
    f: &Fixture,
    token: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Reply {
    let mut all = vec![
        ("Authorization".to_owned(), format!("Bearer {token}")),
        ("Content-Length".to_owned(), body.len().to_string()),
    ];
    all.extend(
        headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    );
    parity::request(&f.addr, method, path, &all, Some(body))
}

type DenialCase<'a> = (&'a str, &'a Phone, &'a str, &'a str, &'a str, Option<u16>);

fn assert_denied_cases(cases: &[DenialCase<'_>]) {
    for (name, phone, path, revision, body, status) in cases {
        let plain_put = put_without_condition(phone, path, body);
        let ordinary_put = phone.send("PUT", path, &[("If-Match", revision), VCAL], body);
        assert_same_answer(&plain_put, &ordinary_put);
        let plain_delete = delete_without_condition(phone, path);
        let ordinary_delete = phone.send("DELETE", path, &[("If-Match", revision)], "");
        assert_same_answer(&plain_delete, &ordinary_delete);
        if let Some(status) = status {
            assert_eq!(plain_put.status, *status, "{name} PUT: {}", plain_put.text);
            assert_eq!(
                plain_delete.status, *status,
                "{name} DELETE: {}",
                plain_delete.text
            );
        } else {
            assert!(
                matches!(plain_put.status, 401 | 403),
                "{name} PUT: {}",
                plain_put.text
            );
            assert!(
                matches!(plain_delete.status, 401 | 403),
                "{name} DELETE: {}",
                plain_delete.text
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "every denied caller is checked together against the unchanged events"
)]
async fn denied_changes() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared_path = format!("{COLLECTION}guarded.ics");
    create_dav(&anna.phone, &shared_path, PICKUP);
    let shared_before = event_row(&f, "guarded.ics", None).await.unwrap();

    let made = anna.rest(&f, "POST", "/calendars", "", &json!({"name": "Club"}));
    assert_eq!(made.status, 201, "{}", made.text);
    let club = made.body["id"].as_str().unwrap().to_owned();
    let club_uuid = Uuid::parse_str(last(&club)).unwrap();
    let club_folder = format!("/dav/calendar/{club_uuid}/");
    let club_path = format!("{club_folder}club.ics");
    let club_ical = PICKUP.replace("pickup@example", "club@example");
    create_dav(&anna.phone, &club_path, &club_ical);
    let club_before = event_row(&f, "club.ics", Some(club_uuid)).await.unwrap();

    let viewer = Person::new(&f, f.new_member().await).await;
    let_in(&f, &club, "viewer", Some(&viewer)).await;
    let outsider = Person::new(&f, f.new_member().await).await;
    let guest = Person::new(&f, f.new_member().await).await;
    demote(&f, guest.account).await;
    let former = Person::new(&f, f.new_member().await).await;
    f.leave_home(former.account).await;

    let shared_revision = quoted(shared_before.etag);
    let club_revision = quoted(club_before.etag);
    let shared_changed = PICKUP.replace("Practice pickup", "Changed");
    let club_changed = club_ical.replace("Practice pickup", "Changed");
    let cases: [DenialCase<'_>; 4] = [
        (
            "viewer",
            &viewer.phone,
            &club_path,
            &club_revision,
            &club_changed,
            Some(403),
        ),
        (
            "no access",
            &outsider.phone,
            &club_path,
            &club_revision,
            &club_changed,
            Some(404),
        ),
        (
            "guest",
            &guest.phone,
            &shared_path,
            &shared_revision,
            &shared_changed,
            Some(403),
        ),
        (
            "former member",
            &former.phone,
            &shared_path,
            &shared_revision,
            &shared_changed,
            None,
        ),
    ];
    assert_denied_cases(&cases);

    // A caller who may change but not see learns nothing, whether the event is there or not.
    let writer = Phone::scoped(&f, f.account, &["calendar:write"]).await;
    let missing_path = format!("{COLLECTION}nobody.ics");
    let put_taken = put_without_condition(&writer, &shared_path, &shared_changed);
    let put_missing = put_without_condition(&writer, &missing_path, &shared_changed);
    assert_same_answer(&put_taken, &put_missing);
    assert_eq!(
        (put_taken.status, put_taken.text.as_str()),
        (403, ""),
        "{}",
        put_taken.text
    );
    let delete_taken = delete_without_condition(&writer, &shared_path);
    let delete_missing = delete_without_condition(&writer, &missing_path);
    assert_same_answer(&delete_taken, &delete_missing);
    assert_eq!(
        (delete_taken.status, delete_taken.text.as_str()),
        (403, ""),
        "{}",
        delete_taken.text
    );

    // Another household sees its own otherwise unused address, as for a conditional write.
    f.join_other().await;
    let away = f.token("user", SCOPES, "/api", f.other);
    let away_club = format!("{club_folder}club.ics");
    let plain_away = bearer_dav(&f, &away, "PUT", &away_club, &[VCAL], &club_changed);
    let ordinary_away = bearer_dav(
        &f,
        &away,
        "PUT",
        &away_club,
        &[("If-Match", club_revision.as_str()), VCAL],
        &club_changed,
    );
    assert_eq!(plain_away.status, 404, "{}", plain_away.text);
    assert_same_answer(&plain_away, &ordinary_away);
    let plain_away_delete = bearer_dav(&f, &away, "DELETE", &away_club, &[], "");
    let ordinary_away_delete = bearer_dav(
        &f,
        &away,
        "DELETE",
        &away_club,
        &[("If-Match", club_revision.as_str())],
        "",
    );
    assert_eq!(plain_away_delete.status, 404, "{}", plain_away_delete.text);
    assert_same_answer(&plain_away_delete, &ordinary_away_delete);

    let shared_after = event_row(&f, "guarded.ics", None).await.unwrap();
    assert_eq!(shared_after.payload, shared_before.payload);
    assert_eq!(shared_after.etag, shared_before.etag);
    assert_eq!(shared_after.revision, shared_before.revision);
    let club_after = event_row(&f, "club.ics", Some(club_uuid)).await.unwrap();
    assert_eq!(club_after.payload, club_before.payload);
    assert_eq!(club_after.etag, club_before.etag);
    assert_eq!(club_after.revision, club_before.revision);
    assert_eq!(kept_count(&f).await, 0);
    assert_eq!(events_in(&f, None).await, 1);
    assert_eq!(events_in(&f, Some(club_uuid)).await, 1);
    f.stop().await;
}

const STALE_TAG: &str = "\"019f0000-0000-7000-8000-000000000001\"";

fn seed_conditional(
    phone: &Phone,
    sequence: &mut usize,
    prefix: &str,
) -> (String, String, String, String) {
    *sequence += 1;
    let uid = format!("{prefix}-{sequence}");
    let path = format!("{COLLECTION}{prefix}-{sequence}.ics");
    let base = event_ical(&uid, "Base", "");
    let made = phone.send("PUT", &path, &[("If-None-Match", "*"), VCAL], &base);
    assert_eq!(made.status, 201, "{}", made.text);
    let tag = made.headers["etag"].clone();
    (uid, path, tag, base)
}

async fn conditional_deletions_stay_as_before(f: &Fixture, phone: &Phone) {
    let mut sequence = 0;
    let (uid, path, tag, base) = seed_conditional(phone, &mut sequence, "deletion");
    let href = path.strip_prefix(COLLECTION).unwrap();
    let deleted = phone.send("DELETE", &path, &[("If-Match", tag.as_str())], "");
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    assert_eq!(phone.send("GET", &path, &[], "").status, 404);
    let kept = kept_for(f, href).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].payload, base);
    assert_eq!(kept[0].uid, uid);
    assert_eq!(kept[0].reason, "deleted");

    for (header, value, expected) in [
        ("If-Match", STALE_TAG, 412),
        ("If-Match", "*", 428),
        ("If-None-Match", "*", 428),
        ("If-Match", "not an etag", 428),
    ] {
        let (_uid, path, _tag, base) = seed_conditional(phone, &mut sequence, "deletion");
        let href = path.strip_prefix(COLLECTION).unwrap();
        let reply = phone.send("DELETE", &path, &[(header, value)], "");
        assert_eq!(reply.status, expected, "{header}: {value}: {}", reply.text);
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
        assert!(kept_for(f, href).await.is_empty());
    }
    let (_uid, path, tag, base) = seed_conditional(phone, &mut sequence, "deletion");
    let reply = phone.send(
        "DELETE",
        &path,
        &[("If-Match", tag.as_str()), ("If-Match", tag.as_str())],
        "",
    );
    assert_eq!(reply.status, 428, "{}", reply.text);
    assert_eq!(phone.send("GET", &path, &[], "").text, base);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn conditional_event_writes_answer_as_before() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let mut sequence = 0;
    let mut seeded = || seed_conditional(&phone, &mut sequence, "conditional");

    let (uid, path, tag, _base) = seeded();
    let body = event_ical(&uid, "Edited", "");
    let reply = phone.send("PUT", &path, &[("If-Match", tag.as_str()), VCAL], &body);
    assert_eq!(reply.status, 204, "{}", reply.text);
    assert!(reply.headers.contains_key("etag"));
    assert_eq!(phone.send("GET", &path, &[], "").text, body);

    let (uid, path, _tag, base) = seeded();
    let reply = phone.send(
        "PUT",
        &path,
        &[("If-Match", STALE_TAG), VCAL],
        &event_ical(&uid, "Edited", ""),
    );
    assert_eq!(reply.status, 412, "{}", reply.text);
    assert_eq!(phone.send("GET", &path, &[], "").text, base);

    let (uid, path, _tag, base) = seeded();
    let reply = phone.send(
        "PUT",
        &path,
        &[("If-Match", "*"), VCAL],
        &event_ical(&uid, "Edited", ""),
    );
    assert_eq!(reply.status, 428, "{}", reply.text);
    assert_eq!(reply.text, "");
    assert_eq!(phone.send("GET", &path, &[], "").text, base);

    let (uid, path, _tag, base) = seeded();
    let reply = phone.send(
        "PUT",
        &path,
        &[("If-None-Match", "*"), VCAL],
        &event_ical(&uid, "Edited", ""),
    );
    assert_eq!(reply.status, 412, "{}", reply.text);
    assert_eq!(phone.send("GET", &path, &[], "").text, base);

    let (uid, path, tag, base) = seeded();
    let headers = [("If-Match", tag.as_str()), ("If-Match", tag.as_str()), VCAL];
    let reply = phone.send("PUT", &path, &headers, &event_ical(&uid, "Edited", ""));
    assert_eq!(reply.status, 428, "{}", reply.text);
    assert_eq!(phone.send("GET", &path, &[], "").text, base);

    let (uid, path, _tag, base) = seeded();
    let reply = phone.send(
        "PUT",
        &path,
        &[("If-Match", "not an etag"), VCAL],
        &event_ical(&uid, "Edited", ""),
    );
    assert_eq!(reply.status, 428, "{}", reply.text);
    assert_eq!(phone.send("GET", &path, &[], "").text, base);

    let free = format!("{COLLECTION}free.ics");
    let made = phone.send(
        "PUT",
        &free,
        &[("If-None-Match", "*"), VCAL],
        &event_ical("free-event", "Free", ""),
    );
    assert_eq!(made.status, 201, "{}", made.text);

    conditional_deletions_stay_as_before(&f, &phone).await;
    f.stop().await;
}
