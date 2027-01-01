//! Deleted events are kept for 30 days, and only where they should be.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/log.rs"]
mod log;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/calendar_people.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod people;
#[path = "common/phone.rs"]
mod phone;

use household::enable;
use log::Log;
use parity::{Fixture, Reply};
use people::{API, Person, event, publish, reaches};
use phone::Phone;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    io::Read as _,
    sync::{Arc, Mutex},
    time::Duration,
};
use stube_db::ModuleTxSource;
use stube_sdk::{
    AccountId, BoxFuture, EgressError, HttpOutbound, OutboundRequest, OutboundResponse,
    db::sqlx,
    scope::{TxScope, TxSource as _},
    time::OffsetDateTime,
};
use tokio::time::{Instant, sleep};
use uuid::Uuid;

const EVENTS: &str = "/api/calendar/v1/events";
const CALENDARS: &str = "/api/calendar/v1/calendars";
const SHARES: &str = "/api/v1/shares";
const SCOPES: &str = "core:read core:write calendar:read calendar:write";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");
const SWIMMING: &str = include_str!("../../../../docs/calendar/samples/weekly-changed.ics");
const DAV_HOUSEHOLD: &str = "/dav/calendar/household/";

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
    revision: i64,
    reason: String,
    seen_by: Option<Vec<Uuid>>,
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
            revision: row.try_get("revision")?,
            reason: row.try_get("reason")?,
            seen_by: row.try_get("seen_by")?,
            kept_at: row.try_get("kept_at")?,
        })
    }
}

#[derive(Debug)]
struct StoredEvent {
    id: Uuid,
    href: String,
    uid: String,
    revision: i64,
    payload: String,
}

impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for StoredEvent {
    fn from_row(row: &'r sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row as _;
        Ok(Self {
            id: row.try_get("id")?,
            href: row.try_get("href")?,
            uid: row.try_get("uid")?,
            revision: row.try_get("revision")?,
            payload: row.try_get("payload")?,
        })
    }
}

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

fn tokens(f: &Fixture, account: AccountId) -> (String, String) {
    let make = |kind, path| f.token_for(account, kind, SCOPES, path);
    (make("user", "/api"), make("agent", "/mcp"))
}

fn calendars(f: &Fixture, token: &str) -> (String, String) {
    let listed = f.rest(token, "GET", CALENDARS, None);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    let of = |kind: &str| {
        let found = items.iter().find(|item| item["kind"] == kind).unwrap();
        found["id"].as_str().unwrap().to_owned()
    };
    (of("shared"), of("private"))
}

fn post(f: &Fixture, token: &str, path: &str, body: &Value) -> Reply {
    f.rest_with_idempotency(
        token,
        "POST",
        path,
        Some(body.clone()),
        &Uuid::now_v7().to_string(),
    )
}

fn add_calendar(f: &Fixture, token: &str, name: &str) -> String {
    let made = post(f, token, CALENDARS, &json!({"name": name}));
    assert_eq!(made.status, 201, "{}", made.text);
    made.body["id"].as_str().unwrap().to_owned()
}

fn create_rest(f: &Fixture, token: &str, calendar: &str, title: &str) -> Value {
    let made = post(f, token, EVENTS, &event(calendar, title));
    assert_eq!(made.status, 201, "{}", made.text);
    made.body
}

fn delete_rest(f: &Fixture, token: &str, id: &str, etag: &str) -> Reply {
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
        ("If-Match", etag.to_owned()),
    ];
    let path = format!("{API}/events/{id}");
    f.rest_with_headers(token, "DELETE", &path, &headers, None)
}

fn delete_mcp(f: &Fixture, token: &str, id: &str, etag: &str) -> Reply {
    f.mcp_call(
        token,
        "calendar_delete_event",
        &json!({
            "id": format!("stube:calendar:event:{id}"),
            "if_match": etag,
            "idempotency_key": Uuid::now_v7().to_string(),
        }),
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

async fn stored_event(f: &Fixture, href: &str, calendar: Option<Uuid>) -> StoredEvent {
    let pool = f.admin_pool().await;
    let row = sqlx::query_as(
        "SELECT id,href,uid,revision,payload FROM m_calendar.events
         WHERE href=$1 AND calendar_id IS NOT DISTINCT FROM $2",
    )
    .bind(href)
    .bind(calendar)
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    row
}

async fn stored_event_by_id(f: &Fixture, id: Uuid) -> StoredEvent {
    let pool = f.admin_pool().await;
    let row =
        sqlx::query_as("SELECT id,href,uid,revision,payload FROM m_calendar.events WHERE id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    pool.close().await;
    row
}

async fn kept_rows(f: &Fixture) -> Vec<KeptRow> {
    let pool = f.admin_pool().await;
    let rows = sqlx::query_as(
        "SELECT id,calendar_id,event_id,href,uid,payload,summary->>'name' AS summary_name,
                summary->>'starts_at' AS starts_at,revision,reason,seen_by,kept_at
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

async fn kept_for(f: &Fixture, href: &str) -> KeptRow {
    let rows = kept_rows(f).await;
    rows.into_iter().rev().find(|row| row.href == href).unwrap()
}

async fn kept_hrefs(f: &Fixture, household: stube_sdk::HouseholdId) -> Vec<String> {
    let mut tx = ModuleTxSource::new(f.db().clone(), "calendar")
        .unwrap()
        .begin(&TxScope::for_job(household, "calendar.test"))
        .await
        .unwrap();
    let rows: Vec<String> = sqlx::query_scalar("SELECT href FROM kept_events ORDER BY href")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    rows
}

async fn trigger(f: &Fixture, name: &str) -> u64 {
    let mut tx = f.db().instance_tx().await.unwrap();
    let due = sqlx::query("UPDATE core.job_schedules SET next_run_at=now() WHERE name=$1")
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    due.rows_affected()
}

async fn export_files(f: &Fixture, token: &str, scope: &str) -> BTreeMap<String, String> {
    let started = f.rest(
        token,
        "POST",
        "/api/v1/exports",
        Some(json!({"scope": scope})),
    );
    assert_eq!(started.status, 202, "{}", started.text);
    let export = started.body["id"].as_str().unwrap().to_owned();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let status = f.rest(token, "GET", &format!("/api/v1/exports/{export}"), None);
        assert_ne!(status.body["status"], "failed", "{}", status.text);
        if let Some(download) = status.body["download"].as_str() {
            let bytes = f.rest(token, "GET", download, None).bytes;
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            let mut files = BTreeMap::new();
            for index in 0..archive.len() {
                let mut file = archive.by_index(index).unwrap();
                let name = file.name().unwrap().to_string();
                let mut text = Vec::new();
                file.read_to_end(&mut text).unwrap();
                files.insert(name, String::from_utf8_lossy(&text).into_owned());
            }
            return files;
        }
        assert!(
            Instant::now() < deadline,
            "the export never completed: {}",
            status.text
        );
        sleep(Duration::from_millis(50)).await;
    }
}

async fn wait_for_search(f: &Fixture, token: &str, query: &str, present: bool) -> Reply {
    let path = format!("/api/v1/search?mode=lexical&query={query}");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let found = f.rest(token, "GET", &path, None);
        let found_present = found.text.to_lowercase().contains(query);
        if found_present == present {
            return found;
        }
        assert!(Instant::now() < deadline, "{}", found.text);
        sleep(Duration::from_millis(50)).await;
    }
}

async fn seen_by_equals(f: &Fixture, href: &str, wanted: Option<Vec<Uuid>>) {
    let pool = f.admin_pool().await;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let seen: Option<Vec<Uuid>> =
            sqlx::query_scalar("SELECT seen_by FROM m_calendar.kept_events WHERE href=$1")
                .bind(href)
                .fetch_one(&pool)
                .await
                .unwrap();
        if seen == wanted {
            pool.close().await;
            return;
        }
        assert!(Instant::now() < deadline, "{seen:?}");
        sleep(Duration::from_millis(50)).await;
    }
}

fn assert_kept_row(row: &KeptRow, stored: &StoredEvent, calendar: Option<Uuid>, name: &str) {
    assert_ne!(row.id, Uuid::nil());
    assert_eq!(row.calendar_id, calendar);
    assert_eq!(row.event_id, Some(stored.id));
    assert_eq!(row.href, stored.href);
    assert_eq!(row.uid, stored.uid);
    assert_eq!(row.payload, stored.payload);
    assert_eq!(row.summary_name.as_deref(), Some(name));
    assert!(row.starts_at.is_some());
    assert!(row.revision > stored.revision);
    assert_eq!(row.reason, "deleted");
    assert_eq!(row.seen_by, None);
    assert!(
        (OffsetDateTime::now_utc() - row.kept_at)
            .whole_seconds()
            .abs()
            < 60
    );
}

async fn refuse_deletions(f: &Fixture, who: &(String, String), phone: &Phone) {
    let (_, private) = calendars(f, &who.0);
    let stale_href = format!("{}.ics", Uuid::now_v7());
    let stale_ical = PICKUP.replace("pickup@", "stale-event@");
    let tag = save_dav(phone, DAV_HOUSEHOLD, &stale_href, &stale_ical);
    let stale_id = stored_event(f, &stale_href, None).await.id.to_string();
    let wrong = Uuid::now_v7().to_string();
    let refused = delete_rest(f, &who.0, &stale_id, &format!("\"{wrong}\""));
    assert_eq!(refused.status, 412, "{}", refused.text);
    let tool = delete_mcp(f, &who.1, &stale_id, &format!("\"{wrong}\""));
    assert_eq!(tool.tool_problem()["status"], 412, "{}", tool.text);
    let refused = delete_dav(phone, DAV_HOUSEHOLD, &stale_href, &wrong);
    assert_eq!(refused.status, 412, "{}", refused.text);
    assert_eq!(kept_count(f).await, 4);

    let made = create_rest(f, &who.0, &private, "Hidden");
    let id = last(made["id"].as_str().unwrap());
    let etag = made["etag"].as_str().unwrap();
    let other_account = f.new_member().await;
    f.approve_account(other_account).await;
    let other = tokens(f, other_account);
    let refused = delete_rest(f, &other.0, id, etag);
    assert_eq!(
        (refused.status, refused.problem()),
        (404, NOT_FOUND),
        "{}",
        refused.text
    );
    let refused = delete_mcp(f, &other.1, id, etag);
    assert_eq!(
        refused.tool_problem()["type"],
        NOT_FOUND,
        "{}",
        refused.text
    );
    assert_eq!(kept_count(f).await, 4);

    household::demote(f, f.account).await;
    let refused = delete_rest(f, &who.0, &stale_id, &format!("\"{tag}\""));
    assert_eq!(refused.status, 403, "{}", refused.text);
    let refused = delete_dav(phone, DAV_HOUSEHOLD, &stale_href, &tag);
    assert_eq!(refused.status, 403, "{}", refused.text);
    assert_eq!(kept_count(f).await, 4);
}

fn delete_in_calendar(f: &Fixture, token: &str, calendar: &str, title: &str) -> String {
    let made = create_rest(f, token, calendar, title);
    let id = last(made["id"].as_str().unwrap()).to_owned();
    let etag = made["etag"].as_str().unwrap();
    let deleted = delete_rest(f, token, &id, etag);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    format!("{id}.ics")
}

async fn assert_no_table_traces(f: &Fixture, patterns: &[&str]) {
    let pool = f.admin_pool().await;
    for table in [
        "core.events",
        "core.activities",
        "core.jobs",
        "core.change_log",
        "core.notifications",
        "core.search_documents",
        "core.search_pending",
    ] {
        let query = format!("SELECT count(*) FROM {table} AS t WHERE t::text ILIKE ANY($1)");
        let found: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .bind(patterns)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(found, 0, "{table} repeats the kept event");
    }
    pool.close().await;
}

async fn assert_exports_hide(f: &Fixture, token: &str, secrets: &[&str]) {
    let mut files = export_files(f, token, "account").await;
    files.extend(export_files(f, token, "household").await);
    assert!(files.keys().any(|path| path.starts_with("calendar/")));
    for text in files.values() {
        for secret in secrets {
            assert!(!text.contains(secret), "{secret} in export");
        }
    }
}

async fn calendar_is_removed_for_good(f: &Fixture, who: &Person, pool: &sqlx::PgPool) {
    let club = add_calendar(f, &who.callers.0, "Club");
    let club_id = Uuid::parse_str(last(&club)).unwrap();
    delete_in_calendar(f, &who.callers.0, &club, "Calendar gone");
    let gone = who.rest(
        f,
        "DELETE",
        &format!("/calendars/{}", last(&club)),
        "",
        &Value::Null,
    );
    assert_eq!(gone.status, 204, "{}", gone.text);
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE calendar_id=$1")
            .bind(club_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(kept, 1);
    sqlx::query("UPDATE m_calendar.calendars SET deleted_at=now()-interval '31 days' WHERE id=$1")
        .bind(club_id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(trigger(f, "calendar.added").await, 1);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let calendars: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_calendar.calendars WHERE id=$1")
                .bind(club_id)
                .fetch_one(pool)
                .await
                .unwrap();
        let kept: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE calendar_id=$1")
                .bind(club_id)
                .fetch_one(pool)
                .await
                .unwrap();
        if calendars == 0 && kept == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "calendar {calendars}, kept {kept}"
        );
        sleep(Duration::from_millis(50)).await;
    }
}

async fn account_deletion_removes_private(
    f: &Fixture,
    anna: &Person,
    anna_account: AccountId,
    private: &str,
    pool: &sqlx::PgPool,
) {
    delete_in_calendar(f, &anna.callers.0, private, "Private gone");
    let private_id = Uuid::parse_str(last(private)).unwrap();
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE calendar_id=$1")
            .bind(private_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(kept, 1);
    f.leave_home(anna_account).await;
    publish(f, "account.deleted", anna_account).await;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let kept: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE calendar_id=$1")
                .bind(private_id)
                .fetch_one(pool)
                .await
                .unwrap();
        let calendars: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_calendar.calendars WHERE id=$1")
                .bind(private_id)
                .fetch_one(pool)
                .await
                .unwrap();
        if kept == 0 && calendars == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "private kept {kept}, calendars {calendars}"
        );
        sleep(Duration::from_millis(50)).await;
    }
}

async fn household_purge_removes_kept(f: &Fixture, shared: &str, pool: &sqlx::PgPool) {
    let (rest, _) = tokens(f, f.account);
    delete_in_calendar(f, &rest, shared, "Household gone");
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE calendar_id IS NULL")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(kept, 1);
    let mut tx = ModuleTxSource::new(f.db().clone(), "calendar")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "calendar.test"))
        .await
        .unwrap();
    stube::module_purge::purge_data(&mut tx, "calendar", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(kept, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_way_to_delete_is_kept() {
    let f = household::enabled().await;
    let who = tokens(&f, f.account);
    let phone = Phone::new(&f, f.account).await;
    let (rest_token, agent_token) = (&who.0, &who.1);

    // On web and in Hub, which use REST.
    let rest = create_rest(&f, rest_token, &calendars(&f, rest_token).0, "Rest gone");
    let rest_id = last(rest["id"].as_str().unwrap());
    let rest_stored = stored_event_by_id(&f, Uuid::parse_str(rest_id).unwrap()).await;
    assert_eq!(
        delete_rest(&f, rest_token, rest_id, rest["etag"].as_str().unwrap()).status,
        204
    );
    assert_eq!(kept_count(&f).await, 1);
    assert_kept_row(
        &kept_for(&f, &rest_stored.href).await,
        &rest_stored,
        None,
        "Rest gone",
    );

    // With an assistant.
    let mcp = create_rest(&f, rest_token, &calendars(&f, rest_token).0, "Tool gone");
    let mcp_id = last(mcp["id"].as_str().unwrap());
    let mcp_stored = stored_event_by_id(&f, Uuid::parse_str(mcp_id).unwrap()).await;
    let tool = delete_mcp(&f, agent_token, mcp_id, mcp["etag"].as_str().unwrap());
    assert_eq!(
        tool.structured(),
        &json!({"deleted": true}),
        "{}",
        tool.text
    );
    assert_eq!(kept_count(&f).await, 2);
    assert_kept_row(
        &kept_for(&f, &mcp_stored.href).await,
        &mcp_stored,
        None,
        "Tool gone",
    );

    // Over DAV.
    let dav_name = format!("{}.ics", Uuid::now_v7());
    let dav_ical = PICKUP.replace("pickup@", "dav-event@");
    let dav_tag = save_dav(&phone, DAV_HOUSEHOLD, &dav_name, &dav_ical);
    let dav_stored = stored_event(&f, &dav_name, None).await;
    let deleted = delete_dav(&phone, DAV_HOUSEHOLD, &dav_name, &dav_tag);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    assert_eq!(kept_count(&f).await, 3);
    assert_kept_row(
        &kept_for(&f, &dav_name).await,
        &dav_stored,
        None,
        "Practice pickup",
    );

    // An event with a reminder keeps its alarm.
    let mut with_alarm = event(&calendars(&f, rest_token).0, "Rings once");
    with_alarm["reminders"] = json!([{"minutes_before_start": 10}]);
    let made = post(&f, rest_token, EVENTS, &with_alarm);
    assert_eq!(made.status, 201, "{}", made.text);
    let alarm_id = last(made.body["id"].as_str().unwrap());
    let alarm_stored = stored_event_by_id(&f, Uuid::parse_str(alarm_id).unwrap()).await;
    assert_eq!(
        delete_rest(
            &f,
            rest_token,
            alarm_id,
            made.body["etag"].as_str().unwrap()
        )
        .status,
        204
    );
    assert_eq!(kept_count(&f).await, 4);
    let row = kept_for(&f, &alarm_stored.href).await;
    assert_kept_row(&row, &alarm_stored, None, "Rings once");
    assert!(row.payload.contains("BEGIN:VALARM"));
    assert!(row.starts_at.is_some());

    refuse_deletions(&f, &who, &phone).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_is_not_a_deletion() {
    let f = household::enabled().await;
    let who = Person::new(&f, f.account).await;
    let (shared, private) = calendars(&f, &who.callers.0);

    let made = create_rest(&f, &who.callers.0, &shared, "Mover");
    let id = last(made["id"].as_str().unwrap());
    let moved = who.rest(
        &f,
        "POST",
        &format!("/events/{id}/move"),
        made["etag"].as_str().unwrap(),
        &json!({"calendar": private}),
    );
    assert_eq!(moved.status, 200, "{}", moved.text);
    assert_eq!(kept_count(&f).await, 0);

    let made = create_rest(&f, &who.callers.0, &private, "Assistant mover");
    let id = last(made["id"].as_str().unwrap());
    let tool = who.confirmed(
        &f,
        "move_event",
        &json!({
            "id": format!("stube:calendar:event:{id}"),
            "if_match": made["etag"].as_str().unwrap(),
            "calendar": shared,
        }),
    );
    assert_eq!(tool.tool_problem()["status"], Value::Null, "{}", tool.text);
    assert_eq!(tool.structured()["calendar"], shared, "{}", tool.text);
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

/// A feed client whose answers are queued, so a subscription read changes events as a feed does.
#[derive(Clone, Default)]
struct Outbound(Arc<Mutex<VecDeque<String>>>);

impl HttpOutbound for Outbound {
    fn check(&self, _: &str) -> Result<(), EgressError> {
        Ok(())
    }

    fn send(&self, _: OutboundRequest) -> BoxFuture<'_, Result<OutboundResponse, EgressError>> {
        Box::pin(async move {
            let next = self.0.lock().unwrap().pop_front();
            next.map_or(Err(EgressError::UpstreamFailed), |body| {
                Ok(OutboundResponse::new(200, body, "school.example"))
            })
        })
    }
}

const FEED_JOB: &str = "calendar.feed";
const FEED_QUEUE: &str = "calendar-feeds";
const FEED_URL: &str = "https://school.example/feed.ics";

fn feed(events: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//School//Feed//EN\r\n{events}END:VCALENDAR\r\n"
    )
}

fn school(uid: &str, summary: &str) -> String {
    format!(
        "BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20270101T000000Z\r\n\
         DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\nSUMMARY:{summary}\r\nEND:VEVENT\r\n"
    )
}

async fn fed_fixture(outbound: &Outbound) -> Fixture {
    let f = Fixture::with_modules_env_and_egress(
        vec![Box::new(stube_calendar::Calendar::default())],
        &[
            ("STUBE_MCP__RATE_LIMIT__TOOL_CALL_BURST", "1000"),
            ("STUBE_MCP__RATE_LIMIT__TOOL_CALLS_PER_MINUTE", "1000"),
            ("STUBE_JOBS__QUEUES__DEFAULT__CONCURRENCY", "1"),
            ("STUBE_JOBS__SHUTDOWN_GRACE", "0s"),
        ],
        Some(Arc::new(outbound.clone())),
    )
    .await;
    enable(&f, f.home).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.job_schedules SET enabled=false
         WHERE kind IN ('calendar.feeds','calendar.feed')",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    f
}

async fn wait_feed_jobs(f: &Fixture, wanted: i64) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let pool = f.admin_pool().await;
        let (succeeded, dead): (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE state='succeeded'),
                    count(*) FILTER (WHERE state='dead')
             FROM core.jobs WHERE kind='calendar.feed'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        pool.close().await;
        assert_eq!(dead, 0, "a feed job died");
        if succeeded >= wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "waited for {wanted} feed jobs, got {succeeded}"
        );
        sleep(Duration::from_millis(20)).await;
    }
}

async fn read_again(f: &Fixture, calendar: Uuid) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id,household_id,queue,kind,module,payload,state)
         VALUES ($1,$2,$3,$4,'calendar',$5::jsonb,'pending')",
    )
    .bind(Uuid::now_v7())
    .bind(f.home)
    .bind(FEED_QUEUE)
    .bind(FEED_JOB)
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_subscription_keeps_nothing() {
    let outbound = Outbound::default();
    let f = fed_fixture(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = f.client_token("stube-web", anna.account, "user", SCOPES, "/api");
    outbound.0.lock().unwrap().push_back(feed(&format!(
        "{}{}",
        school("first@example", "First sport"),
        school("second@example", "Second sport"),
    )));
    let made = post(
        &f,
        &token,
        "/api/calendar/v1/subscriptions",
        &json!({"address": FEED_URL, "name": "School"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let calendar = Uuid::parse_str(last(&id)).unwrap();
    wait_feed_jobs(&f, 1).await;
    let pool = f.admin_pool().await;
    let live: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_calendar.events WHERE calendar_id=$1")
            .bind(calendar)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(live, 2);
    assert_eq!(kept_count(&f).await, 0);

    // The feed changes one event and leaves the other out.
    outbound
        .0
        .lock()
        .unwrap()
        .push_back(feed(&school("first@example", "First changed")));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let live: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_calendar.events WHERE calendar_id=$1")
            .bind(calendar)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(live, 1);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 0, "a subscription keeps nothing");
    pool.close().await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn some_days_of_a_series_are_an_edit() {
    let f = household::enabled().await;
    let who = Person::new(&f, f.account).await;
    let (shared, _) = calendars(&f, &who.callers.0);
    let id = Uuid::now_v7().to_string();
    let saved = who.rest(
        &f,
        "PUT",
        &format!("/events/{id}"),
        "",
        &json!({"calendar": shared, "ical": SWIMMING}),
    );
    assert_eq!(saved.status, 200, "{}", saved.text);
    let mut tag = saved.body["etag"].as_str().unwrap().to_owned();

    let one = who.rest(
        &f,
        "DELETE",
        &format!("/events/{id}?recurrence_id={}", "2027-03-04T16:00:00Z"),
        &tag,
        &Value::Null,
    );
    assert_eq!(one.status, 204, "{}", one.text);
    assert_eq!(kept_count(&f).await, 0, "one day is an edit");
    tag = one.headers["etag"].clone();

    let from = who.rest(
        &f,
        "DELETE",
        &format!(
            "/events/{id}?recurrence_id={}&and_following=true",
            "2027-03-23T16:00:00Z"
        ),
        &tag,
        &Value::Null,
    );
    assert_eq!(from.status, 204, "{}", from.text);
    assert_eq!(kept_count(&f).await, 0, "the following days are an edit");
    tag = from.headers["etag"].clone();

    let whole = who.rest(&f, "DELETE", &format!("/events/{id}"), &tag, &Value::Null);
    assert_eq!(whole.status, 204, "{}", whole.text);
    assert_eq!(kept_count(&f).await, 1);
    let row = kept_for(&f, &format!("{id}.ics")).await;
    assert!(row.payload.contains("RRULE:FREQ=WEEKLY"));
    assert!(row.payload.contains("EXDATE"));
    assert!(row.payload.contains("RECURRENCE-ID"));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn who_saw_it_is_stored() {
    let f = household::enabled().await;
    let owner_account = f.new_member().await;
    let owner = Person::new(&f, owner_account).await;
    let viewer_account = f.new_member().await;
    let viewer = Person::new(&f, viewer_account).await;
    let (shared, private) = calendars(&f, &owner.callers.0);

    delete_in_calendar(&f, &owner.callers.0, &shared, "Shared gone");
    let rows = kept_rows(&f).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].calendar_id, None);
    assert_eq!(rows[0].seen_by, None);

    delete_in_calendar(&f, &owner.callers.0, &private, "Private gone");
    let rows = kept_rows(&f).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[1].calendar_id,
        Some(Uuid::parse_str(last(&private)).unwrap())
    );
    assert_eq!(rows[1].seen_by, None);

    let solo = add_calendar(&f, &owner.callers.0, "Solo");
    delete_in_calendar(&f, &owner.callers.0, &solo, "Only me");
    let rows = kept_rows(&f).await;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2].seen_by, Some(vec![owner_account.uuid()]));

    let club = add_calendar(&f, &owner.callers.0, "Club");
    let subject = format!("stube:core:account:{}", viewer_account.uuid());
    let shared_out = post(
        &f,
        &owner.callers.0,
        SHARES,
        &json!({"object": club, "subject": subject, "role": "editor"}),
    );
    assert!(shared_out.status < 300, "{}", shared_out.text);
    let share_id = shared_out.body["id"].as_str().unwrap().to_owned();

    let href = delete_in_calendar(&f, &owner.callers.0, &club, "Seen together");
    let mut seen = kept_for(&f, &href).await.seen_by.unwrap();
    seen.sort_unstable();
    let mut wanted = vec![owner_account.uuid(), viewer_account.uuid()];
    wanted.sort_unstable();
    assert_eq!(seen, wanted);

    let ended = f.rest(
        &owner.callers.0,
        "DELETE",
        &format!("{SHARES}/{share_id}"),
        None,
    );
    assert_eq!(ended.status, 204, "{}", ended.text);
    seen_by_equals(&f, &href, Some(vec![owner_account.uuid()])).await;
    let _ = viewer;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn limits_drop_the_oldest() {
    let f = household::enabled().await;
    let who = Person::new(&f, f.account).await;
    let (shared, private) = calendars(&f, &who.callers.0);
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO m_calendar.kept_events
           (household_id,id,calendar_id,href,uid,payload,revision,reason,kept_at)
         SELECT $1,('00000000-0000-7000-8000-'||lpad(n::text,12,'0'))::uuid,
                NULL,'old-'||n||'.ics','old-'||n,'BEGIN:VCALENDAR',1,'deleted',
                now() - make_interval(secs => 100000 - n)
         FROM generate_series(10,20009) AS n",
    )
    .bind(f.home)
    .execute(&pool)
    .await
    .unwrap();
    let private_id = Uuid::parse_str(last(&private)).unwrap();
    sqlx::query(
        "INSERT INTO m_calendar.kept_events
           (household_id,id,calendar_id,href,uid,payload,revision,reason,kept_at)
         VALUES ($1,'00000000-0000-7000-8000-000000000001',$2,'other.ics','other',
                 'BEGIN:VCALENDAR',1,'deleted',now() - interval '100000 seconds')",
    )
    .bind(f.home)
    .bind(private_id)
    .execute(&pool)
    .await
    .unwrap();

    let made = create_rest(&f, &who.callers.0, &shared, "Newest");
    // Somebody's access changes at this moment: a row that stays is locked, and still counts.
    let holding = f.admin_pool().await;
    let mut held = holding.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM m_calendar.kept_events WHERE href='old-10000.ics' FOR UPDATE")
        .execute(&mut *held)
        .await
        .unwrap();
    let deleted = delete_rest(
        &f,
        &who.callers.0,
        last(made["id"].as_str().unwrap()),
        made["etag"].as_str().unwrap(),
    );
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    held.rollback().await.unwrap();
    holding.close().await;

    let shared_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_calendar.kept_events
         WHERE household_id=$1 AND calendar_id IS NULL",
    )
    .bind(f.home)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(shared_count, 20_000);
    let oldest: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_calendar.kept_events
         WHERE id='00000000-0000-7000-8000-000000000010'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(oldest, 0);
    let newest: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_calendar.kept_events WHERE href='old-20009.ics'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(newest, 1);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE href=$1")
        .bind(format!("{}.ics", last(made["id"].as_str().unwrap())))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 1);
    let other: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE calendar_id=$1")
            .bind(private_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(other, 1);
    pool.close().await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kept_events_are_nowhere_else() {
    const NAME: &str = "Zebralight";
    const NOTE: &str = "Quillfeather";
    const PLACE: &str = "Zebralight hall";
    let log = Log::start();
    let f = Fixture::with_modules(vec![Box::new(stube_calendar::Calendar::default())]).await;
    enable(&f, f.home).await;
    let who = (
        f.token("user", SCOPES, "/api", f.home),
        f.token("agent", SCOPES, "/mcp", f.home),
    );
    let (shared, _) = calendars(&f, &who.0);
    f.own_home().await;
    let phone = Phone::new(&f, f.account).await;

    let mut input = event(&shared, NAME);
    input["notes"] = json!(NOTE);
    input["location"] = json!(PLACE);
    input["reminders"] = json!([{"minutes_before_start": 10}]);
    let made = post(&f, &who.0, EVENTS, &input);
    assert_eq!(made.status, 201, "{}", made.text);
    let id = last(made.body["id"].as_str().unwrap()).to_owned();
    let href = format!("{id}.ics");
    let global = made.body["id"].as_str().unwrap().to_owned();
    let pool = f.admin_pool().await;
    let event_uuid: Uuid = sqlx::query_scalar("SELECT id FROM m_calendar.events WHERE id=$1")
        .bind(Uuid::parse_str(&id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();

    wait_for_search(&f, &who.0, "zebralight", true).await;
    let before = household::occurrences(&f, &who, &household::MARCH);
    assert!(before.text.contains(NAME), "{}", before.text);

    let deleted = delete_rest(&f, &who.0, &id, made.body["etag"].as_str().unwrap());
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let secrets = [NAME, NOTE, PLACE];
    for reply in [
        wait_for_search(&f, &who.0, "zebralight", false).await,
        household::occurrences(&f, &who, &household::MARCH),
        f.rest(&who.0, "GET", &format!("{EVENTS}/{id}"), None),
        f.rest(&who.0, "GET", EVENTS, None),
    ] {
        for secret in secrets {
            assert!(!reply.text.contains(secret), "{}", reply.text);
        }
    }
    assert_eq!(
        f.rest(
            &who.0,
            "GET",
            "/api/v1/search?mode=lexical&query=zebralight",
            None,
        )
        .body["items"],
        json!([])
    );

    let listing = phone.send("PROPFIND", DAV_HOUSEHOLD, &[("Depth", "1")], "");
    assert_eq!(listing.status, 207, "{}", listing.text);
    assert!(!listing.text.contains(&href), "{}", listing.text);
    let event_dav = phone.send("GET", &format!("{DAV_HOUSEHOLD}{href}"), &[], "");
    assert_eq!(event_dav.status, 404);
    for text in [&listing.text, &event_dav.text] {
        for secret in secrets {
            assert!(!text.contains(secret), "{}", text);
        }
    }

    let resolved = f.rest(
        &who.0,
        "POST",
        "/api/v1/objects/resolve",
        Some(json!({"ids": [global]})),
    );
    assert_eq!(resolved.status, 200, "{}", resolved.text);
    assert_eq!(resolved.body["items"], json!([]));
    assert_eq!(resolved.body["not_found"], json!([global]));
    for secret in secrets {
        assert!(!resolved.text.contains(secret), "{}", resolved.text);
    }

    pool.close().await;
    let export_secrets = [
        NAME,
        NOTE,
        PLACE,
        href.as_str(),
        &id,
        &event_uuid.to_string(),
    ];
    assert_exports_hide(&f, &who.0, &export_secrets).await;
    assert_no_table_traces(&f, &["%zebralight%", "%quillfeather%"]).await;
    f.stop().await;
    log.holds_none_of(&["zebralight", "quillfeather"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kept_events_end_after_30_days() {
    let f = household::enabled().await;
    let who = Person::new(&f, f.account).await;
    let (shared, _) = calendars(&f, &who.callers.0);
    let mut hrefs = Vec::new();
    for title in ["Old", "Young"] {
        hrefs.push(delete_in_calendar(&f, &who.callers.0, &shared, title));
    }
    assert_eq!(kept_count(&f).await, 2);
    let pool = f.admin_pool().await;
    let (old, young) = (&hrefs[0], &hrefs[1]);
    sqlx::query(
        "UPDATE m_calendar.kept_events
         SET kept_at=now()-interval '30 days'-interval '1 minute' WHERE href=$1",
    )
    .bind(old)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE m_calendar.kept_events
         SET kept_at=now()-interval '30 days'+interval '1 minute' WHERE href=$1",
    )
    .bind(young)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(trigger(&f, "calendar.purge-deleted").await, 1);
    reaches(&f, "SELECT count(*) FROM m_calendar.kept_events", 1).await;
    let left: String = sqlx::query_scalar("SELECT href FROM m_calendar.kept_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(&left, young);
    pool.close().await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn purge_passes_over_locked_rows() {
    let f = household::enabled().await;
    let who = Person::new(&f, f.account).await;
    let (shared, _) = calendars(&f, &who.callers.0);
    let mut hrefs = Vec::new();
    for title in ["Locked", "Free"] {
        hrefs.push(delete_in_calendar(&f, &who.callers.0, &shared, title));
    }
    assert_eq!(kept_count(&f).await, 2);
    let pool = f.admin_pool().await;
    let locked_href = hrefs[0].clone();
    let free_href = hrefs[1].clone();
    sqlx::query("UPDATE m_calendar.kept_events SET kept_at=now()-interval '31 days'")
        .execute(&pool)
        .await
        .unwrap();
    let mut holder = pool.begin().await.unwrap();
    let held: String =
        sqlx::query_scalar("SELECT href FROM m_calendar.kept_events WHERE href=$1 FOR UPDATE")
            .bind(&locked_href)
            .fetch_one(&mut *holder)
            .await
            .unwrap();
    assert_eq!(held, locked_href);
    assert_eq!(trigger(&f, "calendar.purge-deleted").await, 1);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let free: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE href=$1")
                .bind(&free_href)
                .fetch_one(&pool)
                .await
                .unwrap();
        let done: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.jobs
             WHERE household_id=$1 AND kind='calendar.purge-deleted' AND state='succeeded'",
        )
        .bind(f.home)
        .fetch_one(&pool)
        .await
        .unwrap();
        if free == 0 && done == 1 {
            break;
        }
        assert!(Instant::now() < deadline, "free rows {free}, jobs {done}");
        sleep(Duration::from_millis(50)).await;
    }
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE href=$1")
        .bind(&locked_href)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 1, "the locked row stays");
    holder.rollback().await.unwrap();
    sleep(Duration::from_millis(1100)).await;
    assert_eq!(trigger(&f, "calendar.purge-deleted").await, 1);
    reaches(&f, "SELECT count(*) FROM m_calendar.kept_events", 0).await;
    pool.close().await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kept_events_go_with_calendar_account_and_household() {
    let f = household::enabled().await;
    let anna_account = f.new_member().await;
    let anna = Person::new(&f, anna_account).await;
    let (shared, private) = calendars(&f, &anna.callers.0);
    let pool = f.admin_pool().await;

    calendar_is_removed_for_good(&f, &anna, &pool).await;
    account_deletion_removes_private(&f, &anna, anna_account, &private, &pool).await;
    household_purge_removes_kept(&f, &shared, &pool).await;
    pool.close().await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_households_kept_rows_are_invisible_and_untouched() {
    let f = household::enabled().await;
    f.join_other().await;
    enable(&f, f.other).await;
    let home = tokens(&f, f.account);
    let other = f.token("user", SCOPES, "/api", f.other);
    for (token, title) in [(&home.0, "Home gone"), (&other, "Other gone")] {
        let shared = calendars(&f, token).0;
        delete_in_calendar(&f, token, &shared, title);
    }
    assert_eq!(kept_count(&f).await, 2);
    assert_eq!(kept_hrefs(&f, f.home).await.len(), 1);
    assert_eq!(kept_hrefs(&f, f.other).await.len(), 1);
    assert_ne!(kept_hrefs(&f, f.home).await, kept_hrefs(&f, f.other).await);

    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_calendar.kept_events SET kept_at=now()-interval '31 days'
         WHERE household_id=$1",
    )
    .bind(f.home)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(trigger(&f, "calendar.purge-deleted").await, 1);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let home: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE household_id=$1")
                .bind(f.home)
                .fetch_one(&pool)
                .await
                .unwrap();
        if home == 0 {
            break;
        }
        assert!(Instant::now() < deadline, "home kept {home}");
        sleep(Duration::from_millis(50)).await;
    }
    let other: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_calendar.kept_events WHERE household_id=$1")
            .bind(f.other)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(other, 1);
    pool.close().await;
    f.stop().await;
}
