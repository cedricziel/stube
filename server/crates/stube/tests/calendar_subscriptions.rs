//! Calendar subscriptions: storing one, who enters its address and who sees it.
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
use people::{Person, count, publish, reaches, role, set_role};
use phone::Phone;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use stube_sdk::{
    AccountId, BoxFuture, EgressError, HttpOutbound, OutboundRequest, OutboundResponse, Reason,
    time::OffsetDateTime,
};
use tokio::sync::Semaphore;
use uuid::Uuid;

const SUBSCRIPTIONS: &str = "SELECT count(*) FROM m_calendar.subscriptions";
const ADDED: &str = "SELECT count(*) FROM m_calendar.calendars WHERE added";
const INVALID: &str = "urn:stube:problem:validation";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const FULL: &str = "urn:stube:problem:insufficient-storage";

/// The real address rules, and a request that does not answer while a test runs. The
/// group 4 tests expect a new subscription to wait until something answers it.
struct WaitingOutbound(stube_egress::Egress);

impl HttpOutbound for WaitingOutbound {
    fn check(&self, url: &str) -> Result<(), EgressError> {
        self.0.check(url)
    }

    fn send(&self, _: OutboundRequest) -> BoxFuture<'_, Result<OutboundResponse, EgressError>> {
        Box::pin(std::future::pending())
    }
}

/// Keeps the schedule from reading when a test runs across a full hour. That would change the
/// state of a subscription between two answers, or consume an answer meant for the test.
async fn stop_hourly_reads(f: &Fixture) {
    let mut tx = f.db().instance_tx().await.unwrap();
    let stopped = stube_sdk::db::sqlx::query(
        "UPDATE core.job_schedules SET enabled=false WHERE kind='calendar.feeds'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    assert_eq!(stopped.rows_affected(), 1, "the schedule exists");
    tx.commit().await.unwrap();
}

/// Subscribing reads the address at once. Without the stand-in that read would go out to the
/// real network, and its failure could fall between two answers that a test compares.
async fn waiting(settings: &[(&str, &str)]) -> Fixture {
    let mut env = vec![("STUBE_JOBS__SHUTDOWN_GRACE", "0s")];
    env.extend_from_slice(settings);
    let f = Fixture::with_modules_env_and_egress(
        vec![Box::new(stube_calendar::Calendar::default())],
        &env,
        Some(Arc::new(WaitingOutbound(
            stube_egress::Egress::new(Vec::new()).unwrap(),
        ))),
    )
    .await;
    enable(&f, f.home).await;
    stop_hourly_reads(&f).await;
    f
}

async fn enabled() -> Fixture {
    waiting(&[]).await
}

/// A fixture with room for the many assistant calls that every write path needs.
async fn enabled_for_writes() -> Fixture {
    waiting(&[
        ("STUBE_MCP__RATE_LIMIT__TOOL_CALL_BURST", "1000"),
        ("STUBE_MCP__RATE_LIMIT__TOOL_CALLS_PER_MINUTE", "1000"),
    ])
    .await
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

fn keyed() -> (String, String) {
    let key = Uuid::now_v7().to_string();
    (format!("\"{key}\""), format!("\"{key}\""))
}

fn subscribe_with(f: &Fixture, token: &str, body: &Value, key: &str) -> Reply {
    subscribe_text(f, token, &body.to_string(), key)
}

fn subscribe_text(f: &Fixture, token: &str, body: &str, key: &str) -> Reply {
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", key.to_owned()),
    ];
    f.rest_with_headers(
        token,
        "POST",
        "/api/calendar/v1/subscriptions",
        &headers,
        Some(body),
    )
}

fn rest_with_key(
    f: &Fixture,
    token: &str,
    method: &str,
    path: &str,
    body: &Value,
    key: &str,
) -> Reply {
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", key.to_owned()),
    ];
    f.rest_with_headers(token, method, path, &headers, Some(&body.to_string()))
}

async fn assert_absent(f: &Fixture, needles: &[&str]) {
    use stube_sdk::db::sqlx::{self, AssertSqlSafe};
    let pool = f.admin_pool().await;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema='m_calendar' AND table_type='BASE TABLE' ORDER BY table_name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for needle in needles {
        let stored: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.idempotency_keys
             WHERE position(convert_to($1,'UTF8') in coalesce(body,''::bytea)) > 0
                OR position(convert_to($1,'UTF8') in convert_to(coalesce(headers::text,''),'UTF8')) > 0",
        )
        .bind(needle)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(stored, 0, "core.idempotency_keys repeats {needle}");
        for table in &tables {
            let query = format!(
                "SELECT count(*) FROM m_calendar.\"{table}\" AS t
                 WHERE position(convert_to($1,'UTF8') in
                       convert_to(row_to_json(t)::text,'UTF8')) > 0"
            );
            let found: i64 = sqlx::query_scalar(AssertSqlSafe(query))
                .bind(needle)
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(found, 0, "m_calendar.{table} repeats {needle}");
        }
    }
    pool.close().await;
}

async fn set_answered_by(f: &Fixture, calendar: Uuid, server: &str) {
    use stube_sdk::db::sqlx;
    use stube_sdk::sealer::Sealer as _;
    let ring = stube_db::master_key::open_key_ring(f.db(), &f.data_dir().join("master.key"))
        .await
        .unwrap();
    let vault = stube_db::sealer::PgSealer::new(ring);
    let mut context = [0_u8; 32];
    context[..16].copy_from_slice(f.home.uuid().as_bytes());
    context[16..].copy_from_slice(calendar.as_bytes());
    let sealed = vault
        .seal("stube/calendar/feed-server/v1", &context, server.as_bytes())
        .unwrap();
    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_calendar.subscriptions SET answered_by=$3
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(f.home)
    .bind(calendar)
    .bind(sealed)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
}

impl Person {
    /// The calendars that REST and MCP both list.
    fn listed(&self, f: &Fixture) -> Vec<Value> {
        let listed = self.rest(f, "GET", "/calendars", "", &Value::Null);
        assert_eq!(listed.status, 200, "{}", listed.text);
        let tool = self.tool(f, "list_calendars", &json!({}));
        assert_eq!(tool.structured(), &listed.body, "{}", tool.text);
        listed.body["items"].as_array().unwrap().clone()
    }

    /// Deletes or restores through REST.
    fn step(&self, f: &Fixture, method: &str, id: &str) -> Reply {
        let restore = if method == "POST" { "/restore" } else { "" };
        let path = format!("/calendars/{}{restore}", last(id));
        self.rest(f, method, &path, "", &Value::Null)
    }
}

fn subscribe(f: &Fixture, who: &Person, body: &Value) -> Reply {
    let (key, _) = keyed();
    subscribe_with(f, &web(f, who.account), body, &key)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscription_is_the_same_in_both_lists() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let made = subscribe(
        &f,
        &anna,
        &json!({
            "address": "https://school.example/feed.ics?term=1",
            "name": "School",
            "colour": "red",
        }),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap();
    assert!(id.starts_with("stube:calendar:added:"), "{id}");
    assert_eq!(made.body["kind"], "added");
    assert_eq!(made.body["name"], "School");
    assert_eq!(made.body["colour"], "red");
    assert_eq!(made.body["events"], 0);
    let subscription = &made.body["subscription"];
    assert_eq!(subscription["state"], "waiting", "{}", made.text);
    assert_eq!(subscription["refreshed_at"], Value::Null);
    assert_eq!(subscription["skipped"], 0);
    assert_eq!(subscription["private"], 0);
    // A change answer names no server; the lists do.
    assert!(subscription.get("server").is_none(), "{}", made.text);
    assert!(subscription.get("answered_by").is_none(), "{}", made.text);
    assert!(!made.text.contains("feed.ics") && !made.text.contains("term=1"));
    assert!(!made.text.contains("school.example"));

    let listed = anna.listed(&f);
    let item = listed.iter().find(|item| item["id"] == id).unwrap();
    assert_eq!(item["subscription"]["server"], "school.example");
    assert_eq!(item["subscription"]["state"], "waiting");
    assert_eq!(item["subscription"]["skipped"], 0);
    assert_eq!(item["subscription"]["private"], 0);
    assert_eq!(item["name"], "School");
    let tool = anna.tool(&f, "list_calendars", &json!({}));
    let found = tool.structured()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap();
    assert_eq!(found, item);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_subscription_makes_one_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);
    let (key, _) = keyed();
    let body = json!({"address": "https://school.example/feed.ics", "name": "School"});
    let made = subscribe_with(&f, &token, &body, &key);
    let again = subscribe_with(&f, &token, &body, &key);
    assert_eq!((made.status, again.status), (201, 201));
    assert_eq!(again.body, made.body);
    assert_eq!(count(&f, ADDED).await, 1);
    assert_eq!(count(&f, SUBSCRIPTIONS).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retry_after_losing_the_calendar_is_not_found() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);
    let (key, _) = keyed();
    let body = json!({"address": "https://school.example/feed.ics", "name": "School"});
    let made = subscribe_with(&f, &token, &body, &key);
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap();
    assert_eq!(anna.step(&f, "DELETE", id).status, 204);
    let again = subscribe_with(&f, &token, &body, &key);
    assert_eq!(
        (again.status, again.problem()),
        (404, NOT_FOUND),
        "{}",
        again.text
    );
    assert_eq!(count(&f, ADDED).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_and_missing_scope_subscribe_to_nothing() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let body = json!({"address": "https://school.example/feed.ics", "name": "School"});
    for scopes in [
        "core:read calendar:read",
        "core:read calendar:write",
        "core:read",
    ] {
        let token = f.client_token("stube-web", anna.account, "user", scopes, "/api");
        let answer = subscribe_with(&f, &token, &body, &keyed().0);
        assert_eq!(answer.status, 403, "{scopes}: {}", answer.text);
        assert_eq!(answer.problem(), FORBIDDEN);
    }
    let guest_token = web(&f, anna.account);
    set_role(&f, anna.account, "guest").await;
    let answer = subscribe_with(&f, &guest_token, &body, &keyed().0);
    assert_eq!(
        (answer.status, answer.problem()),
        (403, FORBIDDEN),
        "{}",
        answer.text
    );
    assert_eq!(count(&f, SUBSCRIPTIONS).await, 0);
    assert_eq!(count(&f, ADDED).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn twenty_first_calendar_is_refused() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    for n in 1..20 {
        let made = anna.rest(
            &f,
            "POST",
            "/calendars",
            "",
            &json!({"name": format!("Calendar {n}")}),
        );
        assert_eq!(made.status, 201, "{}", made.text);
    }
    let token = web(&f, anna.account);
    let body = json!({"address": "https://school.example/feed.ics", "name": "School"});
    let made = subscribe_with(&f, &token, &body, &keyed().0);
    assert_eq!(made.status, 201, "{}", made.text);
    let refused = subscribe_with(&f, &token, &body, &keyed().0);
    assert_eq!(
        (refused.status, refused.problem()),
        (507, FULL),
        "{}",
        refused.text
    );
    assert_eq!(count(&f, ADDED).await, 20);
    assert_eq!(count(&f, SUBSCRIPTIONS).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "a table of refused addresses and their kept answers"
)]
async fn wrong_address_is_refused_without_repeating_it() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let secret = "secret-path-token";
    let long = format!("https://school.example/{}", "a".repeat(2050));
    let wrong = [
        "http://school.example/feed.ics?token=secret-path-token",
        "https://user:secret-path-token@school.example/feed.ics",
        "https://school.example:8443/feed.ics?token=secret-path-token",
        "https://127.0.0.1/feed.ics?token=secret-path-token",
        "https://[::1]/feed.ics?token=secret-path-token",
        long.as_str(),
        "not a url secret-path-token",
    ];
    for address in wrong {
        let made = subscribe(&f, &anna, &json!({"address": address, "name": "School"}));
        assert_eq!(
            (made.status, made.problem()),
            (400, INVALID),
            "{address}: {}",
            made.text
        );
        assert_eq!(
            made.body["errors"][0]["pointer"], "/address",
            "{}",
            made.text
        );
        assert!(
            !made.text.contains(secret) && !made.text.contains("school.example"),
            "{}",
            made.text
        );
    }
    assert_eq!(count(&f, ADDED).await, 0);
    assert_eq!(count(&f, SUBSCRIPTIONS).await, 0);
    let raw: i64 = {
        let pool = f.admin_pool().await;
        let found = stube_sdk::db::sqlx::query_scalar(
            "SELECT count(*) FROM m_calendar.subscriptions
             WHERE position(convert_to('secret-path-token','UTF8') in address) > 0",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        pool.close().await;
        found
    };
    assert_eq!(raw, 0);

    let token = web(&f, anna.account);
    for (text, wrong_secret) in [
        ("\"https://school.example/strsecret\"", "strsecret"),
        (
            r#"{"name":"x","https://school.example/keysecret":1}"#,
            "keysecret",
        ),
    ] {
        let (key, _) = keyed();
        let made = subscribe_text(&f, &token, text, &key);
        assert_eq!(
            (made.status, made.problem()),
            (400, INVALID),
            "{}",
            made.text
        );
        assert_eq!(
            made.body["errors"][0]["detail"],
            "Send a JSON object with an address, a name and an optional colour.",
            "{}",
            made.text
        );
        assert!(
            !made.text.contains(wrong_secret)
                && !made.text.contains("school.example")
                && !made.text.contains("https://"),
            "{}",
            made.text
        );
    }
    assert_absent(
        &f,
        &[
            "secret-path-token",
            "strsecret",
            "keysecret",
            "school.example",
        ],
    )
    .await;

    let made = subscribe(
        &f,
        &anna,
        &json!({"address": "webcal://school.example/feed.ics", "name": "School"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    assert!(made.body["subscription"].get("server").is_none());
    let listed = anna.listed(&f);
    let item = listed
        .iter()
        .find(|item| item["id"] == made.body["id"])
        .unwrap();
    assert_eq!(item["subscription"]["server"], "school.example");
    assert!(!made.text.contains("feed.ics"));
    assert_absent(&f, &["feed.ics", "term=1"]).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_refused_subscription_keeps_its_answer() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);
    let (key, _) = keyed();
    let body = json!({"address": "http://school.example/feed.ics", "name": "School"});
    let first = subscribe_with(&f, &token, &body, &key);
    let again = subscribe_with(&f, &token, &body, &key);
    assert_eq!(
        (first.status, first.problem()),
        (400, INVALID),
        "{}",
        first.text
    );
    assert_eq!(
        (again.status, again.problem(), &again.body),
        (400, INVALID, &first.body),
        "{}",
        again.text
    );
    assert_eq!(again.body["errors"][0]["pointer"], "/address");
    assert_eq!(count(&f, ADDED).await, 0);
    assert_eq!(count(&f, SUBSCRIPTIONS).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_refused_calendar_keeps_its_answer() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);
    let (key, _) = keyed();
    let body = json!({"name": "Private"});
    let path = "/api/calendar/v1/calendars";
    let first = rest_with_key(&f, &token, "POST", path, &body, &key);
    let again = rest_with_key(&f, &token, "POST", path, &body, &key);
    assert_eq!(
        (first.status, first.problem()),
        (400, INVALID),
        "{}",
        first.text
    );
    assert_eq!(
        (again.status, again.problem(), &again.body),
        (400, INVALID, &first.body),
        "{}",
        again.text
    );
    assert_eq!(again.body["errors"][0]["pointer"], "/name");
    assert_eq!(count(&f, ADDED).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_refused_restore_keeps_its_answer() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let made = anna.rest(&f, "POST", "/calendars", "", &json!({"name": "Club"}));
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap();
    let path = format!("/api/calendar/v1/calendars/{}/restore", last(id));
    let (key, _) = keyed();
    let first = rest_with_key(&f, &anna.callers.0, "POST", &path, &Value::Null, &key);
    let again = rest_with_key(&f, &anna.callers.0, "POST", &path, &Value::Null, &key);
    assert_eq!(
        (first.status, first.problem()),
        (404, NOT_FOUND),
        "{}",
        first.text
    );
    assert_eq!(
        (again.status, &again.body, again.idempotency_replayed()),
        (404, &first.body, true),
        "{}",
        again.text
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_refused_take_over_keeps_its_answer() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let made = anna.rest(&f, "POST", "/calendars", "", &json!({"name": "Club"}));
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap();
    let path = format!("/api/calendar/v1/calendars/{}/take-over", last(id));
    let (key, _) = keyed();
    let first = rest_with_key(&f, &anna.callers.0, "POST", &path, &Value::Null, &key);
    let again = rest_with_key(&f, &anna.callers.0, "POST", &path, &Value::Null, &key);
    assert_eq!(
        (first.status, first.problem()),
        (409, "urn:stube:problem:conflict"),
        "{}",
        first.text
    );
    assert_eq!(
        (again.status, &again.body, again.idempotency_replayed()),
        (409, &first.body, true),
        "{}",
        again.text
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[expect(
    clippy::too_many_lines,
    reason = "each kind of change answer and the table search"
)]
async fn change_answers_leave_out_the_server_and_answered_by() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);
    let (key, _) = keyed();
    let body = json!({"address": "https://school.example/feed.ics", "name": "School"});
    let made = subscribe_with(&f, &token, &body, &key);
    assert_eq!(made.status, 201, "{}", made.text);
    assert!(made.body["subscription"].get("server").is_none());
    assert!(made.body["subscription"].get("answered_by").is_none());
    let sub_id = made.body["id"].as_str().unwrap().to_owned();
    let sub_uuid = Uuid::parse_str(last(&sub_id)).unwrap();
    set_answered_by(&f, sub_uuid, "files.example.net").await;

    let owner = anna
        .listed(&f)
        .into_iter()
        .find(|item| item["id"] == sub_id)
        .unwrap();
    assert_eq!(owner["subscription"]["server"], "school.example");
    assert_eq!(owner["subscription"]["answered_by"], "files.example.net");

    let (key, _) = keyed();
    let path = format!("/api/calendar/v1/calendars/{}", last(&sub_id));
    let renamed = rest_with_key(
        &f,
        &token,
        "PATCH",
        &path,
        &json!({"name": "Renamed"}),
        &key,
    );
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    assert!(renamed.body["subscription"].get("server").is_none());
    assert!(renamed.body["subscription"].get("answered_by").is_none());
    let updated = anna.tool(
        &f,
        "update_calendar",
        &json!({"calendar": sub_id, "name": "Again"}),
    );
    assert!(updated.structured()["subscription"].get("server").is_none());
    assert!(
        updated.structured()["subscription"]
            .get("answered_by")
            .is_none()
    );
    let (key, _) = keyed();
    let display_path = format!("/api/calendar/v1/calendars/{}/display", last(&sub_id));
    let shown = rest_with_key(
        &f,
        &token,
        "PATCH",
        &display_path,
        &json!({"hidden": true}),
        &key,
    );
    assert_eq!(shown.status, 200, "{}", shown.text);
    assert_eq!(shown.body["hidden"], true);
    assert!(shown.body["subscription"].get("server").is_none());
    assert!(shown.body["subscription"].get("answered_by").is_none());
    let shown = anna.tool(
        &f,
        "set_display",
        &json!({"calendar": sub_id, "colour": "purple"}),
    );
    assert_eq!(shown.structured()["hidden"], true, "{}", shown.text);
    assert!(shown.structured()["subscription"].get("server").is_none());
    assert!(
        shown.structured()["subscription"]
            .get("answered_by")
            .is_none()
    );

    assert_eq!(anna.step(&f, "DELETE", &sub_id).status, 204);
    let restored = anna.tool(&f, "restore_calendar", &json!({"calendar": sub_id}));
    assert_eq!(
        restored.structured()["subscription"]["state"],
        "waiting",
        "{}",
        restored.text
    );
    assert!(
        restored.structured()["subscription"]
            .get("server")
            .is_none()
    );
    assert!(
        restored.structured()["subscription"]
            .get("answered_by")
            .is_none()
    );
    let listed = anna
        .listed(&f)
        .into_iter()
        .find(|item| item["id"] == sub_id)
        .unwrap();
    assert_eq!(listed["subscription"]["server"], "school.example");
    assert_eq!(listed["subscription"]["answered_by"], "files.example.net");

    assert_absent(&f, &["school.example", "files.example.net", "feed.ics"]).await;
    f.stop().await;

    // Take-over is another change answer and names no server.
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let made = subscribe(
        &f,
        &anna,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let sub_id = made.body["id"].as_str().unwrap().to_owned();
    let sub_uuid = Uuid::parse_str(last(&sub_id)).unwrap();
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": sub_id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "editor",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    set_answered_by(&f, sub_uuid, "files.example.net").await;
    f.leave_home(anna.account).await;
    publish(&f, "account.deleted", anna.account).await;
    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE added AND account_id IS NULL",
        1,
    )
    .await;
    let input = json!({"calendar": sub_id, "idempotency_key": "take over"});
    let answer = ben.confirmed(&f, "take_over_calendar", &input);
    assert_eq!(
        answer.structured()["owner"],
        format!("stube:core:account:{}", ben.account.uuid()),
        "{}",
        answer.text
    );
    assert!(answer.structured()["subscription"].get("server").is_none());
    assert!(
        answer.structured()["subscription"]
            .get("answered_by")
            .is_none()
    );
    assert_absent(&f, &["school.example", "files.example.net", "feed.ics"]).await;
    f.stop().await;
}

fn raw_post(f: &Fixture, token: &str, body: &str, extra: &[(&str, &str)]) -> Reply {
    raw_request(
        f,
        "POST",
        "/api/calendar/v1/subscriptions",
        token,
        body,
        extra,
    )
}

fn raw_address(
    f: &Fixture,
    token: &str,
    calendar: Uuid,
    body: &str,
    extra: &[(&str, &str)],
) -> Reply {
    raw_request(
        f,
        "PUT",
        &format!("/api/calendar/v1/calendars/{calendar}/address"),
        token,
        body,
        extra,
    )
}

fn raw_request(
    f: &Fixture,
    method: &str,
    path: &str,
    token: &str,
    body: &str,
    extra: &[(&str, &str)],
) -> Reply {
    let mut headers = vec![
        ("Authorization".to_owned(), format!("Bearer {token}")),
        ("Content-Type".to_owned(), "application/json".to_owned()),
        (
            "Idempotency-Key".to_owned(),
            format!("\"{}\"", Uuid::now_v7()),
        ),
        ("Content-Length".to_owned(), body.len().to_string()),
    ];
    headers.extend(
        extra
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    );
    parity::request(&f.addr, method, path, &headers, Some(body))
}

async fn hub_session(f: &Fixture, account: AccountId) -> (String, String) {
    use stube_sdk::db::sqlx;
    let scopes = "core:read calendar:read calendar:write";
    let (token, sid) = f.session_token("stube-app", account, "user", scopes, "/api");
    let mut tx = f.db().instance_tx().await.unwrap();
    let list: Vec<&str> = scopes.split(' ').collect();
    let resource = format!("http://{}/api", f.addr);
    sqlx::query(
        "INSERT INTO core.refresh_families
         (id, client_id, account_id, household_id, resource, scopes, auth_time, created_at,
          absolute_expires_at)
         VALUES ($1,'stube-app',$2,$3,$4,$5,now(),now(),now()+interval '1 day')",
    )
    .bind(sid)
    .bind(account)
    .bind(f.home)
    .bind(resource)
    .bind(list)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let issued = f.rest(&token, "POST", "/bff/handoff", None);
    assert_eq!(issued.status, 201, "{}", issued.text);
    let code = issued.body["code"].as_str().unwrap();
    let headers = [
        ("Stube-Handoff-Code".to_owned(), code.to_owned()),
        ("Sec-Fetch-Site".to_owned(), "none".to_owned()),
    ];
    let redeem = parity::request(&f.addr, "GET", "/bff/handoff", &headers, None);
    assert_eq!(redeem.status, 303, "{}", redeem.text);
    let cookie = redeem.headers["set-cookie"]
        .split(';')
        .next()
        .unwrap()
        .strip_prefix("__Host-stube_web=")
        .unwrap()
        .to_owned();
    let headers = [("Cookie".to_owned(), format!("__Host-stube_web={cookie}"))];
    let session = parity::request(&f.addr, "GET", "/bff/session", &headers, None);
    assert_eq!(session.status, 200, "{}", session.text);
    (
        cookie,
        session.body["csrf_token"].as_str().unwrap().to_owned(),
    )
}

fn hub_request(
    f: &Fixture,
    session: &(String, String),
    method: &str,
    path: &str,
    body: &Value,
) -> Reply {
    let (cookie, csrf) = session;
    let text = body.to_string();
    let headers = [
        ("Cookie".to_owned(), format!("__Host-stube_web={cookie}")),
        ("Sec-Fetch-Site".to_owned(), "same-origin".to_owned()),
        ("X-Stube-CSRF".to_owned(), csrf.clone()),
        ("Content-Type".to_owned(), "application/json".to_owned()),
        (
            "Idempotency-Key".to_owned(),
            format!("\"{}\"", Uuid::now_v7()),
        ),
        ("Content-Length".to_owned(), text.len().to_string()),
    ];
    parity::request(&f.addr, method, path, &headers, Some(&text))
}

fn hub_post(f: &Fixture, session: &(String, String), body: &Value) -> Reply {
    hub_request(f, session, "POST", "/api/calendar/v1/subscriptions", body)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn web_and_hub_sessions_subscribe() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let web_token = web(&f, anna.account);
    let body = json!({"address": "https://school.example/one.ics", "name": "School"});
    let made = subscribe_with(&f, &web_token, &body, &keyed().0);
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().to_owned();

    let session = hub_session(&f, anna.account).await;
    let body = json!({"address": "https://club.example/two.ics", "name": "Club"});
    let made = hub_post(&f, &session, &body);
    assert_eq!(made.status, 201, "{}", made.text);
    assert_eq!(made.body["subscription"]["state"], "waiting");
    let club = made.body["id"]
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap();
    let web_change = put_address_with(
        &f,
        &web_token,
        Uuid::parse_str(id.rsplit(':').next().unwrap()).unwrap(),
        "https://new-school.example/feed.ics",
        &keyed().0,
    );
    assert_eq!(web_change.status, 200, "{}", web_change.text);
    let hub_change = hub_request(
        &f,
        &session,
        "PUT",
        &format!("/api/calendar/v1/calendars/{club}/address"),
        &json!({"address": "https://new-club.example/feed.ics"}),
    );
    assert_eq!(hub_change.status, 200, "{}", hub_change.text);
    assert_eq!(count(&f, SUBSCRIPTIONS).await, 2);
    assert_eq!(count(&f, ADDED).await, 2);
    f.stop().await;
}

fn registered_client(f: &Fixture) -> String {
    let body = json!({
        "client_name": "Agent",
        "redirect_uris": ["https://agent.example/cb"],
        "grant_types": ["authorization_code"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "application_type": "native",
    })
    .to_string();
    let headers = [
        ("Content-Type".to_owned(), "application/json".to_owned()),
        ("Content-Length".to_owned(), body.len().to_string()),
    ];
    let reply = parity::request(&f.addr, "POST", "/oauth/register", &headers, Some(&body));
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body["client_id"].as_str().unwrap().to_owned()
}

async fn metadata_client(f: &Fixture) -> String {
    use stube_sdk::db::sqlx;
    let id = "https://client.example/client.json";
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.oauth_clients
         (id,kind,name,redirect_uris,grant_types,auth_method,created_at)
         VALUES ($1,'cimd','Metadata client','{https://client.example/cb}',
                 '{authorization_code}','none',now())",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    id.to_owned()
}

async fn consent(f: &Fixture, account: AccountId, client: &str, scopes: &[&str]) {
    use stube_sdk::db::sqlx;
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.consent_grants
         (account_id,client_id,household_id,resource,scopes,updated_at)
         VALUES ($1,$2,$3,'api',$4,now())",
    )
    .bind(account)
    .bind(client)
    .bind(f.home)
    .bind(scopes)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
}

fn exchange(f: &Fixture, client: &str, subject: &str, scope: &str) -> String {
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair(
            "grant_type",
            "urn:ietf:params:oauth:grant-type:token-exchange",
        )
        .append_pair("client_id", client)
        .append_pair("subject_token", subject)
        .append_pair(
            "subject_token_type",
            "urn:ietf:params:oauth:token-type:access_token",
        )
        .append_pair("scope", scope)
        .finish();
    let headers = [
        (
            "Content-Type".to_owned(),
            "application/x-www-form-urlencoded".to_owned(),
        ),
        ("Content-Length".to_owned(), form.len().to_string()),
    ];
    let reply = parity::request(&f.addr, "POST", "/oauth/token", &headers, Some(&form));
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body["access_token"].as_str().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::too_many_lines, reason = "a table of delegated callers")]
async fn no_delegated_client_enters_an_address() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let scopes = "core:read calendar:read calendar:write";
    let scope_list: Vec<&str> = scopes.split(' ').collect();
    let pat = format!("pat:{}", Uuid::now_v7());
    let link_id = Uuid::now_v7();
    {
        use stube_sdk::db::sqlx;
        let pool = f.admin_pool().await;
        sqlx::query(
            "INSERT INTO core.share_links
             (id, household_id, object_type, object_id, relation, token_hash, expires_at, created_by)
             VALUES ($1,$2,'calendar/added',$3,'viewer',$4,now()+interval '1 hour',$5)",
        )
        .bind(link_id)
        .bind(f.home)
        .bind(Uuid::now_v7())
        .bind(vec![7_u8; 32])
        .bind(anna.account)
        .execute(&pool)
        .await
        .unwrap();
        pool.close().await;
    }
    let link = stube_sdk::GlobalId::from_parts("core", "link", link_id).unwrap();
    let link_token = f.link_token_with_scope(&link, scopes);
    let registered = registered_client(&f);
    let metadata = metadata_client(&f).await;
    consent(&f, anna.account, &registered, &scope_list).await;
    consent(&f, anna.account, &metadata, &scope_list).await;
    let registered_token = f.client_token(&registered, anna.account, "user", scopes, "/api");
    let metadata_token = f.client_token(&metadata, anna.account, "user", scopes, "/api");
    let exchanged_registered = exchange(&f, &registered, &registered_token, scopes);
    let exchanged_metadata = exchange(&f, &metadata, &metadata_token, scopes);
    let tokens: Vec<(&str, String)> = vec![
        ("registered client", registered_token),
        ("exchanged registered client", exchanged_registered),
        ("metadata client", metadata_token),
        ("exchanged metadata client", exchanged_metadata),
        (
            "personal access token",
            f.client_token(&pat, anna.account, "user", scopes, "/api"),
        ),
        (
            "service account",
            f.client_token("parity", anna.account, "service", scopes, "/api"),
        ),
        ("share link", link_token),
        (
            "stube-app",
            f.client_token("stube-app", anna.account, "user", scopes, "/api"),
        ),
        (
            "stube-tv",
            f.client_token("stube-tv", anna.account, "user", scopes, "/api"),
        ),
        (
            "service naming stube-web",
            f.client_token("stube-web", anna.account, "service", scopes, "/api"),
        ),
    ];
    let origin = format!("http://{}", f.addr);
    let body = json!({"address": "https://school.example/feed.ics", "name": "School"});
    let body = body.to_string();
    let web_headers = [
        ("Origin", origin.as_str()),
        ("Referer", origin.as_str()),
        ("Sec-Fetch-Site", "same-origin"),
        ("X-Stube-CSRF", "claims-the-web"),
    ];
    let jobs = feed_job_count(&f).await;
    let keys = count(&f, "SELECT count(*) FROM core.idempotency_keys").await;
    let unknown = Uuid::now_v7();
    let address = json!({"address": "https://school.example/feed.ics"}).to_string();
    for (label, token) in &tokens {
        for (variant, text, headers) in [
            ("valid", body.as_str(), &[][..]),
            ("malformed", "{", &[][..]),
            ("web headers", body.as_str(), &web_headers[..]),
        ] {
            let answer = raw_post(&f, token, text, headers);
            assert_eq!(
                (answer.status, answer.problem()),
                (403, FORBIDDEN),
                "{label} {variant}: {}",
                answer.text
            );
            assert!(!answer.text.contains("school.example"), "{}", answer.text);
        }
        for (variant, text, headers) in [
            ("valid", address.as_str(), &[][..]),
            ("malformed", "{", &[][..]),
            ("web headers", address.as_str(), &web_headers[..]),
        ] {
            let answer = raw_address(&f, token, unknown, text, headers);
            assert_eq!(
                (answer.status, answer.problem()),
                (403, FORBIDDEN),
                "{label} address {variant}: {}",
                answer.text
            );
            assert!(!answer.text.contains("school.example"), "{}", answer.text);
        }
    }
    assert_eq!(count(&f, SUBSCRIPTIONS).await, 0);
    assert_eq!(count(&f, ADDED).await, 0);
    assert_eq!(feed_job_count(&f).await, jobs);
    assert_eq!(
        count(&f, "SELECT count(*) FROM core.idempotency_keys").await,
        keys
    );
    let requests: i64 = {
        let pool = f.admin_pool().await;
        let found = stube_sdk::db::sqlx::query_scalar(
            "SELECT count(*) FROM m_calendar.subscription_requests",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        pool.close().await;
        found
    };
    assert_eq!(requests, 0);
    f.stop().await;
}

async fn expired_token(f: &Fixture, account: AccountId) -> String {
    use stube_identity::tokens::{jwt, keys};
    let ring = stube_db::master_key::open_key_ring(f.db(), &f.data_dir().join("master.key"))
        .await
        .unwrap();
    let signing = keys::SigningKeys::new(
        f.db().clone(),
        Arc::new(stube_db::sealer::PgSealer::new(ring)),
        Arc::new(stube_identity::clock::SystemClock),
    );
    let key = signing.active(keys::KeyAlg::EdDSA).await.unwrap();
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let claims = json!({
        "iss": format!("http://{}", f.addr), "sub": account.to_string(),
        "aud": format!("http://{}/api", f.addr), "exp": now - 60, "iat": now - 700,
        "jti": Uuid::now_v7(), "client_id": "stube-web",
        "scope": "core:read calendar:read calendar:write", "kind": "user",
        "sid": Uuid::now_v7(), "auth_time": now - 700,
        "hh": f.home.to_string(),
    });
    jwt::sign(&key, jwt::ACCESS_TYP, &claims).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gateway_refuses_other_credentials_as_before() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let scopes = "core:read calendar:read calendar:write";
    let mcp_token = f.client_token("parity", anna.account, "agent", scopes, "/mcp");
    let expired = expired_token(&f, anna.account).await;
    let body = json!({"address": "https://school.example/feed.ics", "name": "School"}).to_string();
    for token in [&mcp_token, &expired] {
        let answer = raw_post(&f, token, &body, &[]);
        assert_eq!(
            (answer.status, answer.problem()),
            (401, "urn:stube:problem:unauthenticated"),
            "{}",
            answer.text
        );
    }
    let headers = [
        ("Content-Type", "application/json"),
        ("Idempotency-Key", "\"phone\""),
    ];
    let answer = anna
        .phone
        .send("POST", "/api/calendar/v1/subscriptions", &headers, &body);
    assert_eq!(
        (answer.status, answer.problem()),
        (401, "urn:stube:problem:unauthenticated"),
        "{}",
        answer.text
    );
    let unknown = Uuid::now_v7();
    let address = json!({"address": "https://school.example/feed.ics"}).to_string();
    let path = format!("/api/calendar/v1/calendars/{unknown}/address");
    for token in [&mcp_token, &expired] {
        let answer = raw_address(&f, token, unknown, &address, &[]);
        assert_eq!(
            (answer.status, answer.problem()),
            (401, "urn:stube:problem:unauthenticated"),
            "{}",
            answer.text
        );
    }
    let answer = anna.phone.send("PUT", &path, &headers, &address);
    assert_eq!(
        (answer.status, answer.problem()),
        (401, "urn:stube:problem:unauthenticated"),
        "{}",
        answer.text
    );
    assert_eq!(count(&f, SUBSCRIPTIONS).await, 0);
    assert_eq!(count(&f, ADDED).await, 0);
    f.stop().await;
}

fn has_property(value: &Value, name: &str) -> bool {
    match value {
        Value::Object(members) => members.iter().any(|(key, value)| {
            (key == "properties"
                && value
                    .as_object()
                    .is_some_and(|props| props.contains_key(name)))
                || has_property(value, name)
        }),
        Value::Array(items) => items.iter().any(|item| has_property(item, name)),
        _ => false,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_tool_takes_an_address() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let listed = f.mcp_list(&anna.callers.1);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let tools = listed.body["result"]["tools"].as_array().unwrap();
    let calendar: Vec<_> = tools
        .iter()
        .filter(|tool| {
            tool["name"]
                .as_str()
                .is_some_and(|name| name.starts_with("calendar_"))
        })
        .collect();
    assert!(calendar.len() >= 10, "{}", listed.text);
    for tool in calendar {
        let schema = &tool["inputSchema"];
        assert!(!has_property(schema, "address"), "{tool}");
        assert!(!has_property(schema, "url"), "{tool}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tools_name_the_fixed_form() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let listed = f.mcp_list(&anna.callers.1);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let tools = listed.body["result"]["tools"].as_array().unwrap();
    for name in ["calendar_create_calendar", "calendar_list_calendars"] {
        let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
        let description = tool["description"].as_str().unwrap();
        assert!(
            description.contains("/app/calendar/subscribe"),
            "{name}: {description}"
        );
        assert!(
            !description.contains("/app/calendar/subscribe?"),
            "{name}: {description}"
        );
        assert!(
            description.contains("own Stube server"),
            "{name}: {description}"
        );
        assert!(
            description.contains("no name, address or query"),
            "{name}: {description}"
        );
        assert!(
            description.contains("do not ask for the address"),
            "{name}: {description}"
        );
    }
    f.stop().await;
}

const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");

async fn seed_event(f: &Fixture, calendar: Uuid) -> (Uuid, Uuid) {
    use stube_sdk::db::sqlx;
    let id = Uuid::now_v7();
    let tag = Uuid::now_v7();
    let ical = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:seeded@example\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270323T100000Z\r\nDTEND:20270323T110000Z\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nSUMMARY:Seeded\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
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

fn check_rest(reply: &Reply, status: u16, problem: &str, label: &str) {
    assert_eq!(
        (reply.status, reply.problem()),
        (status, problem),
        "{label}: {}",
        reply.text
    );
}

fn check_tool(reply: &Reply, status: u16, problem: &str, label: &str) {
    assert_eq!(
        reply.tool_problem()["status"],
        status,
        "{label}: {}",
        reply.text
    );
    assert_eq!(
        reply.tool_problem()["type"],
        problem,
        "{label}: {}",
        reply.text
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "the test names the target and the expected refusal once"
)]
#[expect(
    clippy::too_many_lines,
    reason = "every write path is tried in one place"
)]
fn attempt_writes(
    f: &Fixture,
    who: &Person,
    sub_id: &str,
    sub_uuid: Uuid,
    event_id: Uuid,
    tag: Uuid,
    status: u16,
    problem: &str,
) {
    let tag_header = format!("\"{tag}\"");
    let event_global = format!("stube:calendar:event:{event_id}");
    let fresh = Uuid::now_v7();
    let local = |path: &str| format!("/api/calendar/v1{path}");
    let private = who
        .listed(f)
        .into_iter()
        .find(|item| item["kind"] == "private")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (own_id, own_tag) = who.create(f, &private, "Own event");
    // REST routes that write events.
    let reply = who.rest(f, "POST", "/events", "", &people::event(sub_id, "Another"));
    check_rest(&reply, status, problem, "POST /events");
    let body = json!({"calendar": sub_id, "ical": PICKUP});
    let reply = who.rest(f, "PUT", &format!("/events/{fresh}"), "", &body);
    check_rest(&reply, status, problem, "PUT /events");
    let reply = who.rest(
        f,
        "PATCH",
        &format!("/events/{event_id}"),
        &tag_header,
        &json!({"title": "Changed"}),
    );
    check_rest(&reply, status, problem, "PATCH /events");
    let reply = who.rest(
        f,
        "DELETE",
        &format!("/events/{event_id}"),
        &tag_header,
        &Value::Null,
    );
    check_rest(&reply, status, problem, "DELETE /events");
    let reply = who.rest(
        f,
        "POST",
        &format!("/events/{event_id}/move"),
        &tag_header,
        &json!({"calendar": private}),
    );
    check_rest(&reply, status, problem, "POST /events/move out");
    let reply = who.rest(
        f,
        "POST",
        &format!("/events/{own_id}/move"),
        &own_tag,
        &json!({"calendar": sub_id}),
    );
    check_rest(&reply, status, problem, "POST /events/move in");
    let day = "2027-03-23";
    let reply = who.rest(
        f,
        "PATCH",
        &format!("/events/{event_id}"),
        &tag_header,
        &json!({"recurrence_id": day, "title": "One day"}),
    );
    check_rest(&reply, status, problem, "PATCH single day");
    let reply = who.rest(
        f,
        "DELETE",
        &format!("/events/{event_id}?recurrence_id={day}"),
        &tag_header,
        &Value::Null,
    );
    check_rest(&reply, status, problem, "DELETE single day");
    let reply = who.rest(
        f,
        "PATCH",
        &format!("/events/{event_id}"),
        &tag_header,
        &json!({"reminders": [{"minutes_before_start": 10}]}),
    );
    check_rest(&reply, status, problem, "PATCH reminder");
    let file = [("Content-Type", "text/calendar".to_owned())];
    let import = local(&format!("/calendars/{sub_uuid}/import?dry_run=false"));
    let reply = f.rest_with_headers(&who.callers.0, "POST", &import, &file, Some(PICKUP));
    check_rest(&reply, status, problem, "POST import");

    // MCP tools that write events.
    let reply = who.tool(f, "create_event", &people::event(sub_id, "Another"));
    check_tool(&reply, status, problem, "create_event");
    let reply = who.tool(
        f,
        "put_event",
        &json!({"id": format!("stube:calendar:event:{fresh}"), "calendar": sub_id, "ical": PICKUP}),
    );
    check_tool(&reply, status, problem, "put_event");
    let reply = who.tool(
        f,
        "update_event",
        &json!({"id": event_global, "if_match": tag_header, "title": "Changed"}),
    );
    check_tool(&reply, status, problem, "update_event");
    let reply = who.tool(
        f,
        "delete_event",
        &json!({"id": event_global, "if_match": tag_header}),
    );
    check_tool(&reply, status, problem, "delete_event");
    let reply = who.confirmed(
        f,
        "move_event",
        &json!({"id": event_global, "if_match": tag_header, "calendar": private}),
    );
    check_tool(&reply, status, problem, "move_event out");
    let reply = who.confirmed(
        f,
        "move_event",
        &json!({
            "id": format!("stube:calendar:event:{own_id}"),
            "if_match": own_tag,
            "calendar": sub_id,
        }),
    );
    check_tool(&reply, status, problem, "move_event in");
    let reply = who.tool(
        f,
        "update_event",
        &json!({"id": event_global, "if_match": tag_header, "recurrence_id": day, "title": "One day"}),
    );
    check_tool(&reply, status, problem, "update_event single day");
    let reply = who.tool(
        f,
        "delete_event",
        &json!({"id": event_global, "if_match": tag_header, "recurrence_id": day}),
    );
    check_tool(&reply, status, problem, "delete_event single day");
    let reply = who.confirmed(
        f,
        "update_event",
        &json!({"id": event_global, "if_match": tag_header, "reminders": [{"minutes_before_start": 10}]}),
    );
    check_tool(&reply, status, problem, "update_event reminder");
    let reply = who.confirmed(
        f,
        "import_events",
        &json!({"calendar": sub_id, "ical": PICKUP, "dry_run": false}),
    );
    check_tool(&reply, status, problem, "import_events");

    // CalDAV writes at the subscription's address.
    let put_path = format!("/dav/calendar/{sub_uuid}/new.ics");
    let put_headers = [("Content-Type", "text/calendar"), ("If-None-Match", "*")];
    let reply = who.phone.send("PUT", &put_path, &put_headers, PICKUP);
    let del_path = format!("/dav/calendar/{sub_uuid}/seeded.ics");
    let del_headers = [("If-Match", tag_header.as_str())];
    let gone = who.phone.send("DELETE", &del_path, &del_headers, "");
    for (label, reply) in [("CalDAV PUT", &reply), ("CalDAV DELETE", &gone)] {
        assert_eq!(reply.status, status, "{label}: {}", reply.text);
        if status == 403 {
            assert!(
                reply.text.contains("<D:need-privileges>"),
                "{label}: {}",
                reply.text
            );
            assert!(
                reply.text.contains("<D:write-content/>")
                    || reply.text.contains("<D:bind/>")
                    || reply.text.contains("<D:unbind/>"),
                "{label}: {}",
                reply.text
            );
        }
    }
}

async fn other_household_member(f: &Fixture) -> Person {
    f.join_other().await;
    enable(f, f.other).await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    let scopes = "core:read calendar:read calendar:write";
    Person {
        account: f.account,
        callers: (
            f.token("user", scopes, "/api", f.other),
            f.token("agent", scopes, "/mcp", f.other),
        ),
        phone: Phone::scoped_in(f, f.other, f.account, &["calendar:read", "calendar:write"]).await,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_write_reaches_a_subscription() {
    use stube_sdk::db::sqlx;
    let f = enabled_for_writes().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let carl = Person::new(&f, f.new_member().await).await;
    let other = other_household_member(&f).await;
    let made = subscribe(
        &f,
        &anna,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let sub_id = made.body["id"].as_str().unwrap().to_owned();
    let sub_uuid = Uuid::parse_str(last(&sub_id)).unwrap();
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": sub_id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "editor",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    let (event_id, tag) = seed_event(&f, sub_uuid).await;

    // The owner and the person who "can change" see the subscription, but read only.
    for (who, label) in [(&anna, "owner"), (&ben, "editor")] {
        let listed = who.listed(&f);
        let item = listed.iter().find(|item| item["id"] == sub_id).unwrap();
        assert_eq!(item["can_change"], false, "{label}: {item}");
        attempt_writes(&f, who, &sub_id, sub_uuid, event_id, tag, 403, FORBIDDEN);
    }
    for who in [&carl, &other] {
        attempt_writes(&f, who, &sub_id, sub_uuid, event_id, tag, 404, NOT_FOUND);
    }

    // A token that can write and cannot read finds no subscription at all.
    let write_only = f.token_for(anna.account, "user", "core:read calendar:write", "/api");
    let answer = f.rest_with_headers(
        &write_only,
        "POST",
        "/api/calendar/v1/events",
        &[("Content-Type", "application/json".to_owned())],
        Some(&people::event(&sub_id, "Another").to_string()),
    );
    assert_eq!(answer.status, 404, "{}", answer.text);
    assert!(
        !anna
            .listed(&f)
            .iter()
            .any(|item| item["id"] == sub_id && item["can_change"] == true)
    );

    // Nothing moved, changed or was added.
    let pool = f.admin_pool().await;
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id,payload FROM m_calendar.events
         WHERE household_id=$1 AND calendar_id=$2 ORDER BY id",
    )
    .bind(f.home)
    .bind(sub_uuid)
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, event_id);
    let read = anna.text(&f, &event_id.to_string());
    assert_eq!(read.status, 200, "{}", read.text);
    assert_eq!(read.body["event"]["title"], "Seeded");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_may_only_read_a_subscription() {
    use stube_sdk::db::sqlx;
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let made = subscribe(
        &f,
        &anna,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let sub_uuid = Uuid::parse_str(last(made.body["id"].as_str().unwrap())).unwrap();
    let (event_id, tag) = seed_event(&f, sub_uuid).await;
    let folder = format!("/dav/calendar/{sub_uuid}/");
    let properties = anna.phone.send("PROPFIND", &folder, &[("Depth", "0")], "");
    assert_eq!(properties.status, 207, "{}", properties.text);
    assert!(
        properties
            .text
            .contains("<D:privilege><D:read/></D:privilege>"),
        "{}",
        properties.text
    );
    for write in ["write-content", "write-properties", "bind", "unbind"] {
        assert!(
            !properties
                .text
                .contains(&format!("<D:privilege><D:{write}/></D:privilege>")),
            "{write}: {}",
            properties.text
        );
    }
    let file = format!("{folder}seeded.ics");
    let got = anna.phone.send("GET", &file, &[], "");
    assert_eq!(got.status, 200, "{}", got.text);
    assert!(got.text.contains("SUMMARY:Seeded"), "{}", got.text);

    let new = format!("{folder}new.ics");
    let saved = anna.phone.send(
        "PUT",
        &new,
        &[("Content-Type", "text/calendar"), ("If-None-Match", "*")],
        PICKUP,
    );
    assert_eq!(saved.status, 403, "{}", saved.text);
    assert!(saved.text.contains("<D:need-privileges>"), "{}", saved.text);
    let tag_header = format!("\"{tag}\"");
    let replaced = anna.phone.send(
        "PUT",
        &file,
        &[("Content-Type", "text/calendar"), ("If-Match", &tag_header)],
        PICKUP,
    );
    assert_eq!(replaced.status, 403, "{}", replaced.text);
    assert!(
        replaced.text.contains("<D:need-privileges>"),
        "{}",
        replaced.text
    );
    let deleted = anna
        .phone
        .send("DELETE", &file, &[("If-Match", &tag_header)], "");
    assert_eq!(deleted.status, 403, "{}", deleted.text);
    assert!(
        deleted.text.contains("<D:need-privileges>"),
        "{}",
        deleted.text
    );

    let pool = f.admin_pool().await;
    let rows: Vec<(Uuid, String, Uuid)> = sqlx::query_as(
        "SELECT id,href,etag FROM m_calendar.events
         WHERE household_id=$1 AND calendar_id=$2 ORDER BY id",
    )
    .bind(f.home)
    .bind(sub_uuid)
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    assert_eq!(rows, vec![(event_id, "seeded.ics".to_owned(), tag)]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_sees_who_a_subscription_is_shared_with() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let carl = Person::new(&f, f.new_member().await).await;
    let made = subscribe(
        &f,
        &anna,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let sub_id = made.body["id"].as_str().unwrap().to_owned();
    for (who, role) in [(&ben, "viewer"), (&carl, "editor")] {
        let shared = f.rest(
            &anna.callers.0,
            "POST",
            "/api/v1/shares",
            Some(json!({
                "object": sub_id,
                "subject": format!("stube:core:account:{}", who.account.uuid()),
                "role": role,
            })),
        );
        assert!(shared.status < 300, "{}", shared.text);
    }
    let question = |who: &Person| {
        let input = json!({"calendar": sub_id, "idempotency_key": Uuid::now_v7()});
        let asked = who.asks(&f, "delete_calendar", &input);
        asked.body["result"]["inputRequests"]["confirm"]["params"]["message"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let mut people = vec![
        format!("stube:core:account:{}", ben.account.uuid()),
        format!("stube:core:account:{}", carl.account.uuid()),
    ];
    people.sort();
    let listed = anna.listed(&f);
    let item = listed.iter().find(|item| item["id"] == sub_id).unwrap();
    assert_eq!(item["seen_by"], "people", "{item}");
    assert_eq!(item["people"], json!(people), "{item}");
    assert_eq!(item["can_change"], false, "{item}");
    let owner_question = question(&anna);
    let words = "Its 0 events go from Stube, for everyone who sees it. Stube stops reading it. \
                 The calendar it came from stays as it is.";
    assert!(
        owner_question.contains("Stop following") && owner_question.contains(words),
        "{owner_question}"
    );

    let listed = carl.listed(&f);
    let item = listed.iter().find(|item| item["id"] == sub_id).unwrap();
    assert_eq!(item["seen_by"], "people", "{item}");
    assert!(item.get("people").is_none(), "{item}");
    assert_eq!(item["can_change"], false, "{item}");
    let editor_question = question(&carl);
    assert_eq!(editor_question, owner_question);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscription_stays_read_only_after_rename_and_restore() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let made = subscribe(
        &f,
        &anna,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let sub_id = made.body["id"].as_str().unwrap().to_owned();
    let sub_uuid = Uuid::parse_str(last(&sub_id)).unwrap();
    let (event_id, tag) = seed_event(&f, sub_uuid).await;
    let tag_header = format!("\"{tag}\"");
    let path = format!("/calendars/{}", last(&sub_id));
    let renamed = anna.rest(&f, "PATCH", &path, "", &json!({"name": "Renamed"}));
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    check_rest(
        &anna.rest(&f, "POST", "/events", "", &people::event(&sub_id, "New")),
        403,
        FORBIDDEN,
        "after rename create",
    );
    check_rest(
        &anna.rest(
            &f,
            "PATCH",
            &format!("/events/{event_id}"),
            &tag_header,
            &json!({"title": "Changed"}),
        ),
        403,
        FORBIDDEN,
        "after rename change",
    );
    assert_eq!(anna.step(&f, "DELETE", &sub_id).status, 204);
    let restored = anna.step(&f, "POST", &sub_id);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(restored.body["subscription"]["state"], "waiting");
    assert_eq!(restored.body["can_change"], false);
    check_rest(
        &anna.rest(&f, "POST", "/events", "", &people::event(&sub_id, "New")),
        403,
        FORBIDDEN,
        "after restore create",
    );
    check_rest(
        &anna.rest(
            &f,
            "PATCH",
            &format!("/events/{event_id}"),
            &tag_header,
            &json!({"title": "Changed"}),
        ),
        403,
        FORBIDDEN,
        "after restore change",
    );
    check_tool(
        &anna.tool(&f, "create_event", &people::event(&sub_id, "New")),
        403,
        FORBIDDEN,
        "after restore create_event",
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscription_stays_read_only_after_take_over() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let made = subscribe(
        &f,
        &anna,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let sub_id = made.body["id"].as_str().unwrap().to_owned();
    let sub_uuid = Uuid::parse_str(last(&sub_id)).unwrap();
    let (_event_id, _tag) = seed_event(&f, sub_uuid).await;
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": sub_id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "editor",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    f.leave_home(anna.account).await;
    publish(&f, "account.deleted", anna.account).await;
    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE added AND account_id IS NULL",
        1,
    )
    .await;
    let path = format!("/calendars/{}/take-over", last(&sub_id));
    let taken = ben.rest(&f, "POST", &path, "", &Value::Null);
    assert_eq!(taken.status, 200, "{}", taken.text);
    assert_eq!(taken.body["can_change"], false, "{}", taken.text);
    check_rest(
        &ben.rest(&f, "POST", "/events", "", &people::event(&sub_id, "New")),
        403,
        FORBIDDEN,
        "after take-over create",
    );
    let renamed = ben.rest(
        &f,
        "PATCH",
        &format!("/calendars/{}", last(&sub_id)),
        "",
        &json!({"name": "Mine now"}),
    );
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    check_rest(
        &ben.rest(
            &f,
            "POST",
            &format!("/events/{}/move", Uuid::now_v7()),
            &format!("\"{}\"", Uuid::new_v4()),
            &json!({"calendar": sub_id}),
        ),
        403,
        FORBIDDEN,
        "after take-over move",
    );
    f.stop().await;
}

async fn seed_search_event(f: &Fixture, calendar: Uuid, title: &str) -> (Uuid, Uuid) {
    use stube_sdk::db::sqlx;
    let id = Uuid::now_v7();
    let tag = Uuid::now_v7();
    let ical = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:searched-{id}@example\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270323T100000Z\r\nDTEND:20270323T110000Z\r\nSUMMARY:{title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO m_calendar.events
         (household_id,id,href,uid,etag,payload,indexed,calendar_id,revision)
         VALUES ($1,$2,$3,$4,$5,$6,true,$7,1)",
    )
    .bind(f.home)
    .bind(id)
    .bind(format!("{id}.ics"))
    .bind(format!("searched-{id}@example"))
    .bind(tag)
    .bind(&ical)
    .bind(calendar)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.search_documents
         (household_id,object_id,kind,revision,title,body,lang,facets,created_at,updated_at,
          generation,tsv,fold,audience_kind,audience_id)
         VALUES ($1,$2,'calendar/event',1,$3,'Harbour school events','simple','{}'::jsonb,
                 now(),now(),1,core.search_tsv3('simple',$3,'Harbour school events'),$4,
                 'calendar/added',$5)",
    )
    .bind(f.home)
    .bind(id)
    .bind(title)
    .bind(stube_search::INDEX_FOLD)
    .bind(calendar)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    (id, tag)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[expect(
    clippy::too_many_lines,
    reason = "one loop covers every surface and every caller"
)]
async fn nobody_else_finds_a_subscription() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.new_member().await).await;
    let admin = Person::new(&f, f.new_member().await).await;
    let member = Person::new(&f, f.new_member().await).await;
    let guest = Person::new(&f, f.new_member().await).await;
    guest.listed(&f);
    set_role(&f, owner.account, "owner").await;
    set_role(&f, admin.account, "admin").await;
    set_role(&f, guest.account, "guest").await;
    let other = other_household_member(&f).await;

    let made = subscribe(
        &f,
        &anna,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let sub_id = made.body["id"].as_str().unwrap().to_owned();
    let sub_uuid = Uuid::parse_str(last(&sub_id)).unwrap();
    let (event_id, _) = seed_search_event(&f, sub_uuid, "Harbour school").await;
    let event_global = format!("stube:calendar:event:{event_id}");
    let known = |f: &Fixture, who: &Person, query: &str| {
        let path = format!("/api/v1/search?mode=lexical&query={query}");
        f.rest(&who.callers.0, "GET", &path, None)
    };
    assert!(
        known(&f, &anna, "harbour").text.contains("Harbour school"),
        "the owner finds the seeded event"
    );
    let resolved = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/objects/resolve",
        Some(json!({"ids": [sub_id]})),
    );
    assert_eq!(
        resolved.body["items"].as_array().unwrap().len(),
        1,
        "{}",
        resolved.text
    );

    for (who, label) in [
        (&owner, "household owner"),
        (&admin, "admin"),
        (&member, "member"),
        (&guest, "guest"),
        (&other, "other household"),
    ] {
        let listed = who.listed(&f);
        assert!(
            listed
                .iter()
                .all(|item| item["id"] != sub_id && item["name"] != "School"),
            "{label}: {listed:?}"
        );
        let replied = who.rest(&f, "GET", &format!("/events/{event_id}"), "", &Value::Null);
        check_rest(&replied, 404, NOT_FOUND, &format!("{label} GET event"));
        let exported = who.rest(
            &f,
            "GET",
            &format!("/calendars/{sub_uuid}/export"),
            "",
            &Value::Null,
        );
        check_rest(&exported, 404, NOT_FOUND, &format!("{label} export"));
        let mut query = household::MARCH.to_vec();
        query.push(("calendar", sub_id.as_str()));
        let days = household::occurrences(&f, &who.callers, &query);
        assert_eq!(days.problem(), NOT_FOUND, "{label}: {}", days.text);
        let args = json!({"calendar": sub_id, "from": "2027-03-01", "to": "2027-04-01", "time_zone": "Europe/Berlin"});
        let tool = who.tool(&f, "list_occurrences", &args);
        check_tool(&tool, 404, NOT_FOUND, &format!("{label} list_occurrences"));

        let got = who.rest(&f, "GET", &format!("/events/{event_id}"), "", &Value::Null);
        check_rest(&got, 404, NOT_FOUND, &format!("{label} event"));
        let tool = who.tool(&f, "get_event", &json!({"id": event_global}));
        check_tool(&tool, 404, NOT_FOUND, &format!("{label} get_event"));

        let search = known(&f, who, "harbour");
        assert!(
            search.body["items"].as_array().unwrap().is_empty(),
            "{label}: {}",
            search.text
        );
        assert!(
            !search.text.contains("Harbour school") && !search.text.contains("School"),
            "{label}: {}",
            search.text
        );
        let tool = f.mcp_call(
            &who.callers.1,
            "core_search",
            &json!({"query": "harbour", "mode": "lexical"}),
        );
        assert!(
            tool.structured()["items"]
                .as_array()
                .is_some_and(Vec::is_empty),
            "{label}: {}",
            tool.text
        );
        assert!(
            !tool.text.contains("Harbour school"),
            "{label}: {}",
            tool.text
        );

        let folder = format!("/dav/calendar/{sub_uuid}/");
        let file = format!("{folder}{event_id}.ics");
        for (method, path) in [
            ("PROPFIND", folder.as_str()),
            ("REPORT", folder.as_str()),
            ("GET", file.as_str()),
        ] {
            let answer = who.phone.send(method, path, &[("Depth", "1")], "");
            assert_eq!(answer.status, 404, "{label} {method}: {}", answer.text);
            assert!(
                !answer.text.contains("School") && !answer.text.contains(&sub_uuid.to_string()),
                "{label} {method}: {}",
                answer.text
            );
        }
        let home = who
            .phone
            .send("PROPFIND", "/dav/calendar/", &[("Depth", "1")], "");
        assert_eq!(home.status, 207, "{label}: {}", home.text);
        assert!(
            !home.text.contains(&sub_uuid.to_string()) && !home.text.contains("School"),
            "{label}: {}",
            home.text
        );

        for (kind, id) in [
            ("calendar", sub_id.as_str()),
            ("event", event_global.as_str()),
        ] {
            let resolve = f.rest(
                &who.callers.0,
                "POST",
                "/api/v1/objects/resolve",
                Some(json!({"ids": [id]})),
            );
            assert_eq!(resolve.status, 200, "{label} {kind}: {}", resolve.text);
            assert!(
                resolve.body["items"].as_array().is_some_and(Vec::is_empty),
                "{label} {kind}: {}",
                resolve.text
            );
            assert!(
                !resolve.text.contains("School") && !resolve.text.contains("Harbour school"),
                "{label} {kind}: {}",
                resolve.text
            );
        }
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_owner_learns_the_server() {
    use stube_sdk::db::sqlx;
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let made = subscribe(
        &f,
        &anna,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let sub_id = made.body["id"].as_str().unwrap().to_owned();
    let sub_uuid = Uuid::parse_str(last(&sub_id)).unwrap();
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": sub_id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "viewer",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_calendar.subscriptions
         SET skipped=2,withheld=3,problem='too_large'
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(f.home)
    .bind(sub_uuid)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    set_answered_by(&f, sub_uuid, "files.example.net").await;

    let anna_item = anna
        .listed(&f)
        .into_iter()
        .find(|item| item["id"] == sub_id)
        .unwrap();
    let owner = &anna_item["subscription"];
    assert_eq!(owner["server"], "school.example", "{owner}");
    assert_eq!(owner["answered_by"], "files.example.net", "{owner}");
    assert_eq!(owner["problem"], "too_large", "{owner}");
    assert_eq!(owner["skipped"], 2, "{owner}");
    assert_eq!(owner["private"], 3, "{owner}");
    assert_eq!(owner["state"], "failing", "{owner}");
    assert_eq!(owner["refreshed_at"], Value::Null, "{owner}");
    assert!(!anna_item.to_string().contains("feed.ics"));

    let ben_item = ben
        .listed(&f)
        .into_iter()
        .find(|item| item["id"] == sub_id)
        .unwrap();
    let viewer = &ben_item["subscription"];
    assert_eq!(viewer["state"], "failing", "{viewer}");
    assert_eq!(viewer["refreshed_at"], Value::Null, "{viewer}");
    for hidden in ["server", "answered_by", "problem", "skipped", "private"] {
        assert!(viewer.get(hidden).is_none(), "{hidden}: {viewer}");
    }
    let tool = f.mcp_call(&ben.callers.1, "calendar_list_calendars", &json!({}));
    let item = tool.structured()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == sub_id)
        .unwrap();
    assert_eq!(&item["subscription"], viewer);
    assert!(!ben_item.to_string().contains("school.example"));
    assert!(!ben_item.to_string().contains("files.example.net"));
    assert!(!tool.text.contains("school.example") && !tool.text.contains("feed.ics"));
    assert!(!tool.text.contains("files.example.net"));
    f.stop().await;
}

// ---------------------------------------------------------------------------
// Feed reads: one scripted outbound client, real jobs, real surfaces.
// ---------------------------------------------------------------------------

const FEED_JOB: &str = "calendar.feed";
const FEED_QUEUE: &str = "calendar-feeds";
const FEED_URL: &str = "https://school.example/feed.ics";

struct Held {
    entered: Arc<Semaphore>,
    release: Arc<Semaphore>,
}

impl Held {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            entered: Arc::new(Semaphore::new(0)),
            release: Arc::new(Semaphore::new(0)),
        })
    }

    async fn entered(&self) {
        let permit = tokio::time::timeout(Duration::from_secs(8), self.entered.acquire()).await;
        assert!(permit.is_ok(), "a held outbound request never began");
        permit.unwrap().unwrap().forget();
    }

    fn release(&self) {
        self.release.add_permits(1);
    }
}

struct Answer {
    result: Result<OutboundResponse, EgressError>,
    hold: Option<Arc<Held>>,
}

#[derive(Clone, Default)]
struct Outbound {
    inner: Arc<OutboundState>,
}

#[derive(Default)]
struct OutboundState {
    requests: AtomicUsize,
    urls: Mutex<Vec<String>>,
    answers: Mutex<VecDeque<Answer>>,
}

impl Outbound {
    fn push(&self, result: Result<OutboundResponse, EgressError>, hold: Option<Arc<Held>>) {
        self.inner
            .answers
            .lock()
            .unwrap()
            .push_back(Answer { result, hold });
    }

    fn ok(&self, body: impl Into<String>) {
        self.ok_from(body, "school.example");
    }

    fn ok_from(&self, body: impl Into<String>, host: &str) {
        self.push(Ok(OutboundResponse::new(200, body.into(), host)), None);
    }

    fn hold_ok(&self, body: impl Into<String>) -> Arc<Held> {
        self.hold_ok_from(body, "school.example")
    }

    fn hold_ok_from(&self, body: impl Into<String>, host: &str) -> Arc<Held> {
        let hold = Held::new();
        self.push(
            Ok(OutboundResponse::new(200, body.into(), host)),
            Some(Arc::clone(&hold)),
        );
        hold
    }

    fn hold_fail(&self, error: EgressError) -> Arc<Held> {
        let hold = Held::new();
        self.push(Err(error), Some(Arc::clone(&hold)));
        hold
    }

    fn response(&self, status: u16, body: impl Into<String>, host: &str) {
        self.push(Ok(OutboundResponse::new(status, body.into(), host)), None);
    }

    fn fail(&self, error: EgressError) {
        self.push(Err(error), None);
    }

    fn requests(&self) -> usize {
        self.inner.requests.load(Ordering::SeqCst)
    }

    fn urls(&self) -> Vec<String> {
        self.inner.urls.lock().unwrap().clone()
    }
}

impl HttpOutbound for Outbound {
    fn check(&self, _: &str) -> Result<(), EgressError> {
        Ok(())
    }

    fn send(
        &self,
        request: OutboundRequest,
    ) -> BoxFuture<'_, Result<OutboundResponse, EgressError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            inner.requests.fetch_add(1, Ordering::SeqCst);
            inner.urls.lock().unwrap().push(request.url);
            let next = inner.answers.lock().unwrap().pop_front();
            match next {
                Some(Answer {
                    result,
                    hold: Some(hold),
                }) => {
                    hold.entered.add_permits(1);
                    hold.release.acquire().await.unwrap().forget();
                    result
                }
                Some(Answer { result, hold: None }) => result,
                None => Err(EgressError::UpstreamFailed),
            }
        })
    }
}

async fn feeding(outbound: &Outbound) -> Fixture {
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
    stop_hourly_reads(&f).await;
    f
}

async fn feed_jobs(f: &Fixture) -> (i64, i64) {
    use stube_sdk::db::sqlx;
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
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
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
    use stube_sdk::db::sqlx;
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

async fn subscribe_feeding(
    f: &Fixture,
    who: &Person,
    outbound: &Outbound,
    feed: &str,
) -> (String, Uuid) {
    outbound.ok(feed);
    let token = web(f, who.account);
    let made = subscribe_with(
        f,
        &token,
        &json!({"address": FEED_URL, "name": "School"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let calendar = Uuid::parse_str(last(&id)).unwrap();
    wait_feed_jobs(f, 1).await;
    (id, calendar)
}

fn feed(parts: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//School//Feed//EN\r\n{parts}END:VCALENDAR\r\n"
    )
}

fn vevent(uid: &str, fields: &str) -> String {
    format!("BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20270101T000000Z\r\n{fields}END:VEVENT\r\n")
}

fn school(uid: &str, summary: &str, start: &str, end: &str, extra: &str) -> String {
    vevent(
        uid,
        &format!("DTSTART:{start}\r\nDTEND:{end}\r\nSUMMARY:{summary}\r\n{extra}"),
    )
}

const SPORTS: &str = "20270323T090000Z";
const SPORTS_END: &str = "20270323T100000Z";

fn sports_feed(start: &str, end: &str, extra: &str) -> String {
    feed(&school("school-1@example", "Sports day", start, end, extra))
}

fn restored_feed() -> String {
    feed(&school(
        "school-1@example",
        "Restored",
        SPORTS,
        SPORTS_END,
        "",
    ))
}

fn shown(f: &Fixture, who: &Person, calendar: &str) -> Vec<Value> {
    let query = [
        ("from", "2027-03-01"),
        ("to", "2027-04-01"),
        ("time_zone", "UTC"),
        ("calendar", calendar),
    ];
    let reply = household::occurrences(f, &who.callers, &query);
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body["items"].as_array().unwrap().clone()
}

fn event_uuid(item: &Value) -> String {
    last(item["id"].as_str().unwrap()).to_owned()
}

fn caldav_get(who: &Person, calendar: Uuid, event: &str) -> Reply {
    let path = format!("/dav/calendar/{calendar}/{event}.ics");
    who.phone.send("GET", &path, &[], "")
}

fn sub_item(f: &Fixture, who: &Person, id: &str) -> Value {
    who.listed(f)
        .into_iter()
        .find(|item| item["id"] == id)
        .unwrap()
}

fn tool_sub_item(f: &Fixture, who: &Person, id: &str) -> Value {
    let tool = who.tool(f, "list_calendars", &json!({}));
    assert_eq!(tool.status, 200, "{}", tool.text);
    tool.structured()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap()["subscription"]
        .clone()
}

fn search(f: &Fixture, who: &Person, query: &str) -> Reply {
    let path = format!("/api/v1/search?mode=lexical&query={query}");
    f.rest(&who.callers.0, "GET", &path, None)
}

async fn finds(f: &Fixture, who: &Person, query: &str, title: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let reply = search(f, who, query);
        if reply.text.contains(title) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "never found {title} for {query}: {}",
            reply.text
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn assert_nowhere(f: &Fixture, needles: &[&str]) {
    use stube_sdk::db::sqlx::{self, AssertSqlSafe};
    let pool = f.admin_pool().await;
    let tables: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_schema::text, table_name::text FROM information_schema.tables
         WHERE table_type='BASE TABLE'
           AND table_schema NOT IN ('pg_catalog','information_schema')
         ORDER BY 1,2",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for needle in needles {
        for (schema, table) in &tables {
            let query = format!(
                "SELECT count(*) FROM \"{schema}\".\"{table}\" AS t
                 WHERE position(convert_to($1,'UTF8') in
                       convert_to(row_to_json(t)::text,'UTF8')) > 0"
            );
            let found: i64 = sqlx::query_scalar(AssertSqlSafe(query))
                .bind(needle)
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(found, 0, "{schema}.{table} repeats {needle}");
        }
    }
    pool.close().await;
}

#[derive(Debug, PartialEq)]
struct SubSnapshot {
    address: Option<Vec<u8>>,
    attempt: Option<Uuid>,
    attempted_at: Option<OffsetDateTime>,
    refreshed_at: Option<OffsetDateTime>,
    problem: Option<String>,
    answered_by: Option<Vec<u8>>,
    skipped: i32,
    withheld: i32,
}

#[derive(Debug, PartialEq)]
struct FeedSnapshot {
    events: Vec<(Uuid, String, Uuid, i64, String)>,
    sub: SubSnapshot,
    listed: Value,
}

async fn snapshot(
    f: &Fixture,
    household: stube_sdk::HouseholdId,
    who: &Person,
    id: &str,
    calendar: Uuid,
) -> FeedSnapshot {
    use stube_sdk::db::sqlx;
    let pool = f.admin_pool().await;
    let events: Vec<(Uuid, String, Uuid, i64, String)> = sqlx::query_as(
        "SELECT id,uid,etag,revision,payload FROM m_calendar.events
         WHERE household_id=$1 AND calendar_id=$2 ORDER BY id",
    )
    .bind(household)
    .bind(calendar)
    .fetch_all(&pool)
    .await
    .unwrap();
    let sub = sqlx::query_as::<
        _,
        (
            Option<Vec<u8>>,
            Option<Uuid>,
            Option<OffsetDateTime>,
            Option<OffsetDateTime>,
            Option<String>,
            Option<Vec<u8>>,
            i32,
            i32,
        ),
    >(
        "SELECT address,attempt,attempted_at,refreshed_at,problem,answered_by,
                skipped,withheld
         FROM m_calendar.subscriptions WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(household)
    .bind(calendar)
    .fetch_one(&pool)
    .await
    .map(
        |(
            address,
            attempt,
            attempted_at,
            refreshed_at,
            problem,
            answered_by,
            skipped,
            withheld,
        )| SubSnapshot {
            address,
            attempt,
            attempted_at,
            refreshed_at,
            problem,
            answered_by,
            skipped,
            withheld,
        },
    )
    .unwrap();
    pool.close().await;
    let listed = who
        .listed(f)
        .into_iter()
        .find(|item| item["id"] == id)
        .map_or(Value::Null, |item| item["subscription"].clone());
    FeedSnapshot {
        events,
        sub,
        listed,
    }
}

fn start_subscription_job(f: &Fixture, who: &Person) -> (String, Uuid) {
    let token = web(f, who.account);
    let made = subscribe_with(
        f,
        &token,
        &json!({"address": FEED_URL, "name": "School"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let calendar = Uuid::parse_str(last(&id)).unwrap();
    (id, calendar)
}

async fn block_feed_queue(f: &Fixture, who: &Person, outbound: &Outbound) -> Vec<Arc<Held>> {
    let mut holds = Vec::new();
    let mut calendars = Vec::new();
    for _ in 0..4 {
        holds.push(outbound.hold_ok(sports_feed(SPORTS, SPORTS_END, "")));
        let (_, calendar) = start_subscription_job(f, who);
        calendars.push(calendar);
    }
    for hold in &holds {
        hold.entered().await;
    }
    let _ = calendars;
    holds
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeated_job_stores_once() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = shown(&f, &anna, &id);
    assert_eq!(before.len(), 1);
    let same = before[0]["id"].as_str().unwrap().to_owned();
    let tag = before[0]["etag"].as_str().unwrap().to_owned();

    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    read_again(&f, calendar).await;
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 3).await;
    let after = shown(&f, &anna, &id);
    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!(after[0]["id"], same);
    assert_eq!(after[0]["etag"], tag);
    let stored = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(stored.events.len(), 1);
    assert_eq!(stored.events[0].1, "school-1@example");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_read_never_wins() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let old_feed = feed(&format!(
        "{}{}",
        school("school-1@example", "Old sports", SPORTS, SPORTS_END, ""),
        school(
            "private@example",
            "Private",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
    ));
    let hold = outbound.hold_ok(old_feed);
    let (id, calendar) = start_subscription_job(&f, &anna);
    hold.entered().await;

    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 1).await;
    let after_new = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after_new.events.len(), 1);
    assert!(after_new.events[0].4.contains("SUMMARY:Sports day"));
    hold.release();
    wait_feed_jobs(&f, 2).await;
    let after_old = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(
        after_old, after_new,
        "the older read changed the stored feed"
    );
    assert_eq!(after_old.listed["private"], 0);
    assert_eq!(after_old.listed["state"], "current");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_during_deletion_stores_nothing() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let feed_text = feed(&school(
        "school-1@example",
        "Sports day",
        SPORTS,
        SPORTS_END,
        "CLASS:PUBLIC\r\n",
    ));
    let hold = outbound.hold_ok(feed_text);
    let (id, calendar) = start_subscription_job(&f, &anna);
    hold.entered().await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;

    assert_eq!(anna.step(&f, "DELETE", &id).status, 204);
    let deleted = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(deleted.events, Vec::new());
    assert_eq!(deleted.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(deleted.sub.problem, before.sub.problem);
    assert_eq!(deleted.sub.skipped, before.sub.skipped);
    assert_eq!(deleted.sub.withheld, before.sub.withheld);
    assert_eq!(deleted.sub.answered_by, before.sub.answered_by);

    hold.release();
    wait_feed_jobs(&f, 1).await;
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events, Vec::new());
    assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.sub.problem, before.sub.problem);
    assert_eq!(after.sub.skipped, before.sub.skipped);
    assert_eq!(after.sub.withheld, before.sub.withheld);
    assert_eq!(after.sub.answered_by, before.sub.answered_by);
    let listed = anna.rest(&f, "GET", "/calendars?deleted=true", "", &Value::Null);
    assert!(listed.body["items"].to_string().contains("School"));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replaced_read_changes_nothing() {
    for (older_fails, older_first) in [(false, true), (false, false), (true, true), (true, false)] {
        let outbound = Outbound::default();
        let f = feeding(&outbound).await;
        let anna = Person::new(&f, f.new_member().await).await;
        let base = feed(&format!(
            "{}{}",
            school("school-1@example", "Base", SPORTS, SPORTS_END, ""),
            school("other@example", "Other", SPORTS, SPORTS_END, ""),
        ));
        let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &base).await;
        set_answered_by(&f, calendar, "files.example.net").await;
        assert_eq!(outbound.requests(), 1);

        let old_feed = feed(&format!(
            "{}{}",
            school("school-1@example", "Old", SPORTS, SPORTS_END, ""),
            school(
                "private@example",
                "Private",
                SPORTS,
                SPORTS_END,
                "CLASS:PRIVATE\r\n"
            ),
        ));
        let old_hold = if older_fails {
            outbound.hold_fail(EgressError::UpstreamFailed)
        } else {
            outbound.hold_ok(old_feed)
        };
        read_again(&f, calendar).await;
        old_hold.entered().await;

        let new_feed = feed(&format!(
            "{}{}",
            school("school-1@example", "New", SPORTS, SPORTS_END, ""),
            vevent(
                "skipped@example",
                "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\u{feff}SUMMARY:Skip\r\n"
            ),
        ));
        let new_hold = outbound.hold_ok(new_feed);
        read_again(&f, calendar).await;
        new_hold.entered().await;
        let both = snapshot(&f, f.home, &anna, &id, calendar).await;
        assert_eq!(outbound.requests(), 3);

        let (first, second) = if older_first {
            (&old_hold, &new_hold)
        } else {
            (&new_hold, &old_hold)
        };
        first.release();
        wait_feed_jobs(&f, 2).await;
        if older_first {
            assert_eq!(
                snapshot(&f, f.home, &anna, &id, calendar).await,
                both,
                "older read changed something before the newer one"
            );
            assert_eq!(both.sub.problem, None);
            assert_eq!(both.listed["state"], "current");
            assert_eq!(both.listed["server"], "school.example");
            assert_eq!(both.listed["answered_by"], "files.example.net");
            assert_eq!(both.listed["skipped"], 0);
            second.release();
            wait_feed_jobs(&f, 3).await;
            let after = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(after.events.len(), 1);
            assert_eq!(after.events[0].1, "school-1@example");
            assert!(after.events[0].4.contains("SUMMARY:New"));
            assert_eq!(after.sub.attempt, both.sub.attempt);
            assert_eq!(after.sub.attempted_at, both.sub.attempted_at);
            assert_eq!(after.sub.problem, None);
            assert_eq!(after.sub.skipped, 1);
            assert_eq!(after.sub.withheld, 0);
            assert_eq!(after.sub.answered_by, None);
            assert_eq!(after.listed["state"], "current");
            assert_eq!(after.listed["server"], "school.example");
            assert!(after.listed.get("answered_by").is_none());
            assert_ne!(
                after.sub.refreshed_at, both.sub.refreshed_at,
                "the newer read is the one that stored its success"
            );
        } else {
            let after_new = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(after_new.events.len(), 1);
            assert!(after_new.events[0].4.contains("SUMMARY:New"));
            second.release();
            wait_feed_jobs(&f, 3).await;
            assert_eq!(
                snapshot(&f, f.home, &anna, &id, calendar).await,
                after_new,
                "older read changed something after the newer one"
            );
        }
        f.stop().await;
    }
}

async fn wait_kind_jobs(f: &Fixture, kind: &str, wanted: i64) {
    use stube_sdk::db::sqlx;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let pool = f.admin_pool().await;
        let succeeded: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.jobs WHERE kind=$1 AND state='succeeded'",
        )
        .bind(kind)
        .fetch_one(&pool)
        .await
        .unwrap();
        let dead: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.jobs WHERE kind=$1 AND state='dead'")
                .bind(kind)
                .fetch_one(&pool)
                .await
                .unwrap();
        pool.close().await;
        assert_eq!(dead, 0, "{kind} job died");
        if succeeded >= wanted {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "waited for {wanted} {kind} jobs, got {succeeded}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn run_hourly(f: &Fixture) {
    use stube_sdk::db::sqlx;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id,household_id,queue,kind,module,payload,state)
         VALUES ($1,$2,'default','calendar.feeds','calendar','{}'::jsonb,'pending')",
    )
    .bind(Uuid::now_v7())
    .bind(f.home)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs','default')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hourly_and_immediate_jobs_do_not_swallow_each_other() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let blockers = block_feed_queue(&f, &anna, &outbound).await;
    let (id, calendar) = start_subscription_job(&f, &anna);

    let scheduled: bool = {
        let pool = f.admin_pool().await;
        let found: Option<bool> = sqlx::query_scalar(
            "SELECT per_household FROM core.job_schedules
             WHERE kind='calendar.feeds' AND name='calendar.feeds' LIMIT 1",
        )
        .fetch_optional(&pool)
        .await
        .unwrap();
        pool.close().await;
        found.unwrap_or(false)
    };
    assert!(
        scheduled,
        "the hourly feed schedule is registered per household"
    );
    run_hourly(&f).await;
    wait_kind_jobs(&f, "calendar.feeds", 1).await;

    let pool = f.admin_pool().await;
    let jobs: Vec<(Option<String>, String, Value)> = sqlx::query_as(
        "SELECT dedup_key,state::text,payload FROM core.jobs
         WHERE kind='calendar.feed' AND payload->>'calendar'=$1 ORDER BY dedup_key",
    )
    .bind(calendar.to_string())
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    assert_eq!(jobs.len(), 2, "{jobs:?}");
    assert!(
        jobs.iter()
            .all(|(_, state, _)| state == "pending" || state == "scheduled")
    );
    let immediate = jobs
        .iter()
        .find(|(key, _, _)| key.as_deref() == Some(&format!("immediate:{calendar}")));
    let hourly = jobs
        .iter()
        .find(|(key, _, _)| key.as_deref() == Some(&format!("hourly:{calendar}")));
    assert!(immediate.is_some(), "{jobs:?}");
    assert!(hourly.is_some(), "{jobs:?}");
    for (_, _, payload) in &jobs {
        let object = payload.as_object().unwrap();
        assert_eq!(object.len(), 1);
        assert_eq!(payload["calendar"], calendar.to_string());
        assert!(!payload.to_string().contains("school.example"));
        assert!(!payload.to_string().contains("feed.ics"));
    }
    assert_eq!(id, format!("stube:calendar:added:{calendar}"));
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    for blocker in blockers {
        blocker.release();
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reads_are_spread_over_the_hour() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let carol = Person::new(&f, f.new_member().await).await;
    let blockers = block_feed_queue(&f, &anna, &outbound).await;
    let people = [&anna, &ben, &carol];

    let mut calendars = Vec::new();
    for n in 0..12 {
        let (_, calendar) = start_subscription_job(&f, people[n % people.len()]);
        calendars.push(calendar);
    }
    run_hourly(&f).await;
    wait_kind_jobs(&f, "calendar.feeds", 1).await;

    let mut minutes = std::collections::BTreeSet::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let pool = f.admin_pool().await;
        let jobs: Vec<(String, OffsetDateTime)> = sqlx::query_as(
            "SELECT payload->>'calendar',run_at FROM core.jobs
             WHERE kind='calendar.feed' AND dedup_key LIKE 'hourly:%'
               AND payload->>'calendar' = ANY($1)",
        )
        .bind(calendars.iter().map(Uuid::to_string).collect::<Vec<_>>())
        .fetch_all(&pool)
        .await
        .unwrap();
        pool.close().await;
        if jobs.len() == calendars.len() {
            for (calendar, run_at) in jobs {
                let calendar = Uuid::parse_str(&calendar).unwrap();
                let bytes = calendar.as_bytes();
                let expected = i32::from(u16::from_be_bytes([bytes[14], bytes[15]]) % 60);
                assert_eq!(run_at.minute(), u8::try_from(expected).unwrap());
                assert_eq!(run_at.second(), 0);
                assert_eq!(run_at.nanosecond(), 0);
                minutes.insert(run_at.minute());
            }
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "hourly jobs were not all queued: {}",
            jobs.len()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(minutes.len() >= 4, "minutes were not spread: {minutes:?}");

    run_hourly(&f).await;
    wait_kind_jobs(&f, "calendar.feeds", 2).await;
    let pool = f.admin_pool().await;
    let queued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs WHERE kind='calendar.feed'
           AND dedup_key LIKE 'hourly:%' AND payload->>'calendar' = ANY($1)",
    )
    .bind(calendars.iter().map(Uuid::to_string).collect::<Vec<_>>())
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    assert_eq!(queued, 12);
    for blocker in blockers {
        blocker.release();
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pages_and_phones_cause_no_request() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    assert_eq!(outbound.requests(), 1);
    let before: i64 = {
        let pool = f.admin_pool().await;
        let found: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.jobs WHERE kind='calendar.feed'")
                .fetch_one(&pool)
                .await
                .unwrap();
        pool.close().await;
        found
    };
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 1);
    let event = event_uuid(&days[0]);
    let got = anna.text(&f, &event);
    assert_eq!(got.status, 200, "{}", got.text);
    let tool = anna.tool(
        &f,
        "get_event",
        &json!({"id": format!("stube:calendar:event:{event}")}),
    );
    assert_eq!(tool.status, 200, "{}", tool.text);
    let listed = anna.listed(&f);
    assert!(listed.iter().any(|item| item["id"] == id));
    assert!(search(&f, &anna, "sports").text.contains("Sports day"));
    let folder = format!("/dav/calendar/{calendar}/");
    let props = anna.phone.send("PROPFIND", &folder, &[("Depth", "1")], "");
    assert_eq!(props.status, 207, "{}", props.text);
    assert_eq!(caldav_get(&anna, calendar, &event).status, 200);
    let report = r#"<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:getetag/><C:calendar-data/></D:prop><C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"/></C:comp-filter></C:filter></C:calendar-query>"#;
    let reported = anna
        .phone
        .send("REPORT", &folder, &[("Depth", "1")], report);
    assert_eq!(reported.status, 207, "{}", reported.text);
    assert_eq!(outbound.requests(), 1, "pages or phones asked the feed");
    let after: i64 = {
        let pool = f.admin_pool().await;
        let found: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.jobs WHERE kind='calendar.feed'")
                .fetch_one(&pool)
                .await
                .unwrap();
        pool.close().await;
        found
    };
    assert_eq!(after, before);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn feed_job_of_one_household_leaves_the_other() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    f.join_other().await;
    enable(&f, f.other).await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    let scopes = "core:read calendar:read calendar:write";
    let other = Person {
        account: f.account,
        callers: (
            f.token("user", scopes, "/api", f.other),
            f.token("agent", scopes, "/mcp", f.other),
        ),
        phone: Phone::scoped_in(&f, f.other, f.account, &["calendar:read", "calendar:write"]).await,
    };

    let (home_id, home_calendar) = subscribe_feeding(
        &f,
        &anna,
        &outbound,
        &feed(&school(
            "school-1@example",
            "Home event",
            SPORTS,
            SPORTS_END,
            "",
        )),
    )
    .await;
    outbound.ok(feed(&school(
        "school-1@example",
        "Other event",
        SPORTS,
        SPORTS_END,
        "",
    )));
    let other_token = f.web_token_in(f.other, f.account, scopes);
    let made = subscribe_with(
        &f,
        &other_token,
        &json!({"address": FEED_URL, "name": "School"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let other_id = made.body["id"].as_str().unwrap().to_owned();
    let other_calendar = Uuid::parse_str(last(&other_id)).unwrap();
    wait_feed_jobs(&f, 2).await;
    let other_before = snapshot(&f, f.other, &other, &other_id, other_calendar).await;
    assert_eq!(other_before.events.len(), 1);
    assert!(other_before.events[0].4.contains("SUMMARY:Other event"));

    outbound.ok(feed(&school(
        "school-1@example",
        "Home moved",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again(&f, home_calendar).await;
    wait_feed_jobs(&f, 3).await;
    let home_days = shown(&f, &anna, &home_id);
    assert_eq!(home_days.len(), 1, "{home_days:?}");
    assert_eq!(home_days[0]["title"], "Home moved");
    let other_days = shown(&f, &other, &other_id);
    assert_eq!(other_days.len(), 1, "{other_days:?}");
    assert_eq!(other_days[0]["title"], "Other event");
    assert_eq!(
        snapshot(&f, f.other, &other, &other_id, other_calendar).await,
        other_before,
        "a read in one household changed the other"
    );
    for households in [f.home, f.other] {
        let pool = f.admin_pool().await;
        let payloads: Vec<Value> = sqlx::query_scalar(
            "SELECT payload FROM core.jobs WHERE kind='calendar.feed' AND household_id=$1",
        )
        .bind(households)
        .fetch_all(&pool)
        .await
        .unwrap();
        pool.close().await;
        assert_ne!(payloads.len(), 0);
        for payload in payloads {
            assert_eq!(payload.as_object().unwrap().len(), 1, "{payload}");
            assert!(payload["calendar"].is_string(), "{payload}");
            assert!(!payload.to_string().contains("school.example"));
            assert!(!payload.to_string().contains("feed.ics"));
        }
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn school_event_appears_moves_and_is_cancelled() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    assert_eq!(outbound.requests(), 1);

    let first = shown(&f, &anna, &id);
    assert_eq!(first.len(), 1, "{first:?}");
    let same = first[0]["id"].as_str().unwrap().to_owned();
    let tag1 = first[0]["etag"].as_str().unwrap().to_owned();
    let event = event_uuid(&first[0]);
    assert_eq!(first[0]["title"], "Sports day");
    assert!(
        first[0]["start"]
            .as_str()
            .unwrap()
            .starts_with("2027-03-23T09:00")
    );
    assert!(first[0].get("cancelled").is_none());
    let dav = caldav_get(&anna, calendar, &event);
    assert_eq!(dav.status, 200, "{}", dav.text);
    assert!(dav.text.contains("SUMMARY:Sports day"));
    assert_eq!(dav.headers["etag"], tag1);

    outbound.ok(sports_feed("20270323T110000Z", "20270323T120000Z", ""));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    assert_eq!(outbound.requests(), 2);
    let moved = shown(&f, &anna, &id);
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert_eq!(moved[0]["id"], same);
    let tag2 = moved[0]["etag"].as_str().unwrap().to_owned();
    assert_ne!(tag2, tag1);
    assert!(
        moved[0]["start"]
            .as_str()
            .unwrap()
            .starts_with("2027-03-23T11:00")
    );
    let dav = caldav_get(&anna, calendar, &event);
    assert_eq!(dav.status, 200, "{}", dav.text);
    assert!(dav.text.contains("DTSTART:20270323T110000Z"));
    assert_eq!(dav.headers["etag"], tag2);

    outbound.ok(sports_feed(
        "20270323T110000Z",
        "20270323T120000Z",
        "STATUS:CANCELLED\r\n",
    ));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 3).await;
    assert_eq!(outbound.requests(), 3);
    let cancelled = shown(&f, &anna, &id);
    assert_eq!(cancelled.len(), 1, "{cancelled:?}");
    assert_eq!(cancelled[0]["id"], same);
    let tag3 = cancelled[0]["etag"].as_str().unwrap().to_owned();
    assert_ne!(tag3, tag2);
    assert_eq!(cancelled[0]["cancelled"], true);
    let dav = caldav_get(&anna, calendar, &event);
    assert_eq!(dav.status, 200, "{}", dav.text);
    assert!(dav.text.contains("STATUS:CANCELLED"));
    assert_eq!(dav.headers["etag"], tag3);
    let listed = sub_item(&f, &anna, &id);
    assert_eq!(listed["events"], 1);
    assert_eq!(listed["subscription"]["state"], "current");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn moved_day_of_a_series_moves_again() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let day = |start: &str, end: &str, title: &str| {
        vevent(
            "series@example",
            &format!(
                "RECURRENCE-ID:20270330T090000Z\r\nDTSTART:{start}\r\nDTEND:{end}\r\n\
                 SUMMARY:{title}\r\n"
            ),
        )
    };
    let series = |changed: &str| {
        feed(&format!(
            "{}{changed}",
            vevent(
                "series@example",
                "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\
                 RRULE:FREQ=WEEKLY;COUNT=2\r\nSUMMARY:Club\r\n"
            )
        ))
    };
    let (id, calendar) = subscribe_feeding(
        &f,
        &anna,
        &outbound,
        &series(&day("20270330T110000Z", "20270330T120000Z", "Club trip")),
    )
    .await;

    let first = shown(&f, &anna, &id);
    assert_eq!(first.len(), 2, "{first:?}");
    let same = first[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(first[1]["id"], same);
    assert_eq!(first[0]["title"], "Club");
    assert_eq!(first[1]["title"], "Club trip");
    assert!(
        first[0]["start"]
            .as_str()
            .unwrap()
            .starts_with("2027-03-23T09:00")
    );
    assert!(
        first[1]["start"]
            .as_str()
            .unwrap()
            .starts_with("2027-03-30T11:00")
    );

    outbound.ok(series(&day(
        "20270330T150000Z",
        "20270330T160000Z",
        "Club trip late",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let again = shown(&f, &anna, &id);
    assert_eq!(again.len(), 2, "{again:?}");
    assert_eq!(again[0]["id"], same);
    assert_eq!(again[1]["id"], same);
    assert_eq!(again[0]["title"], "Club");
    assert!(
        again[0]["start"]
            .as_str()
            .unwrap()
            .starts_with("2027-03-23T09:00")
    );
    assert_eq!(again[1]["title"], "Club trip late");
    assert!(
        again[1]["start"]
            .as_str()
            .unwrap()
            .starts_with("2027-03-30T15:00")
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_event_leaves_every_surface() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let two = feed(&format!(
        "{}{}",
        school("keep@example", "Keep me", SPORTS, SPORTS_END, ""),
        school("gone@example", "Gone club", SPORTS, SPORTS_END, ""),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &two).await;
    let before = shown(&f, &anna, &id);
    assert_eq!(before.len(), 2, "{before:?}");
    let gone = before
        .iter()
        .find(|item| item["title"] == "Gone club")
        .unwrap();
    let gone_id = event_uuid(gone);
    assert_eq!(caldav_get(&anna, calendar, &gone_id).status, 200);
    finds(&f, &anna, "gone", "Gone club").await;
    assert!(
        anna.rest(
            &f,
            "GET",
            &format!("/calendars/{calendar}/export"),
            "",
            &Value::Null,
        )
        .text
        .contains("Gone club")
    );

    outbound.ok(feed(&school(
        "keep@example",
        "Keep me",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = shown(&f, &anna, &id);
    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!(after[0]["title"], "Keep me");
    assert_eq!(caldav_get(&anna, calendar, &gone_id).status, 404);
    assert!(!search(&f, &anna, "gone").text.contains("Gone club"));
    assert!(
        !anna
            .rest(
                &f,
                "GET",
                &format!("/calendars/{calendar}/export"),
                "",
                &Value::Null,
            )
            .text
            .contains("Gone club")
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_feed_changes_no_etag() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = shown(&f, &anna, &id);
    assert_eq!(before.len(), 1);
    let tag = before[0]["etag"].as_str().unwrap().to_owned();
    let event = event_uuid(&before[0]);
    let revision = {
        use stube_sdk::db::sqlx;
        let pool = f.admin_pool().await;
        let found: i64 = sqlx::query_scalar("SELECT revision FROM m_calendar.events WHERE id=$1")
            .bind(Uuid::parse_str(&event).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
        pool.close().await;
        found
    };

    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = shown(&f, &anna, &id);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0]["etag"], tag);
    assert_eq!(caldav_get(&anna, calendar, &event).headers["etag"], tag);
    let again: i64 = {
        use stube_sdk::db::sqlx;
        let pool = f.admin_pool().await;
        let found: i64 = sqlx::query_scalar("SELECT revision FROM m_calendar.events WHERE id=$1")
            .bind(Uuid::parse_str(&event).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
        pool.close().await;
        found
    };
    assert_eq!(again, revision);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_uid_elsewhere_stays() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let private = anna
        .listed(&f)
        .into_iter()
        .find(|item| item["kind"] == "private")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let private_uuid = Uuid::parse_str(last(&private)).unwrap();
    let (other_id, other_tag) = {
        use stube_sdk::db::sqlx;
        let id = Uuid::now_v7();
        let tag = Uuid::now_v7();
        let ical = feed(&school("school-1@example", "Mine", SPORTS, SPORTS_END, ""));
        let pool = f.admin_pool().await;
        sqlx::query(
            "INSERT INTO m_calendar.events
             (household_id,id,href,uid,etag,payload,indexed,calendar_id)
             VALUES ($1,$2,$3,'school-1@example',$4,$5,true,$6)",
        )
        .bind(f.home)
        .bind(id)
        .bind(format!("{id}.ics"))
        .bind(tag)
        .bind(&ical)
        .bind(private_uuid)
        .execute(&pool)
        .await
        .unwrap();
        pool.close().await;
        (id, tag)
    };

    let (id, _) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let mine = anna.text(&f, &other_id.to_string());
    assert_eq!(mine.status, 200, "{}", mine.text);
    assert_eq!(mine.body["event"]["title"], "Mine");
    assert_eq!(mine.body["etag"], format!("\"{other_tag}\""));
    let feed_days = shown(&f, &anna, &id);
    assert_eq!(feed_days.len(), 1);
    assert_eq!(feed_days[0]["title"], "Sports day");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_events_are_never_stored() {
    let log = Log::start();
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let secret = "theraPysecret";
    let secret_uid = "secret-uid-7741@example";
    let feed_text = feed(&format!(
        "{}{}{}{}",
        school("public-1@example", "Visible", SPORTS, SPORTS_END, ""),
        school(
            secret_uid,
            secret,
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\nDESCRIPTION:secret body text\r\n",
        ),
        school(
            "secret-2@example",
            "Confidential club",
            SPORTS,
            SPORTS_END,
            "CLASS:CONFIDENTIAL\r\n",
        ),
        school(
            "secret-3@example",
            "Unknown class",
            SPORTS,
            SPORTS_END,
            "CLASS:X-SECRET\r\n",
        ),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &feed_text).await;
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 1, "{days:?}");
    assert_eq!(days[0]["title"], "Visible");
    let listed = sub_item(&f, &anna, &id);
    assert_eq!(listed["subscription"]["private"], 3, "{listed}");
    assert_eq!(listed["subscription"]["skipped"], 0, "{listed}");
    let export = anna.rest(
        &f,
        "GET",
        &format!("/calendars/{calendar}/export"),
        "",
        &Value::Null,
    );
    for hidden in [
        secret,
        "secret body text",
        secret_uid,
        "Confidential club",
        "Unknown class",
    ] {
        assert!(!export.text.contains(hidden), "{hidden}: {}", export.text);
        assert!(!listed.to_string().contains(hidden));
    }
    assert_nowhere(
        &f,
        &[
            secret,
            "secret body text",
            secret_uid,
            "Confidential club",
            "Unknown class",
        ],
    )
    .await;
    f.stop().await;
    log.holds_none_of(&[
        secret.to_lowercase().as_str(),
        "secret body text",
        secret_uid,
        "confidential club",
        "unknown class",
    ]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_private_day_leaves_out_the_series_and_counts_once() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let feed_text = feed(&format!(
        "{}{}{}",
        school("other@example", "Other", SPORTS, SPORTS_END, ""),
        vevent(
            "series@example",
            "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\
             RRULE:FREQ=WEEKLY;COUNT=2\r\nSUMMARY:Club\r\n"
        ),
        vevent(
            "series@example",
            "RECURRENCE-ID:20270330T090000Z\r\nDTSTART:20270330T110000Z\r\n\
             DTEND:20270330T120000Z\r\nSUMMARY:Club trip\r\nCLASS:PRIVATE\r\n"
        ),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &feed_text).await;
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 1, "{days:?}");
    assert_eq!(days[0]["title"], "Other");
    let listed = sub_item(&f, &anna, &id);
    assert_eq!(listed["subscription"]["private"], 1, "{listed}");
    assert_eq!(listed["subscription"]["skipped"], 0, "{listed}");
    assert_nowhere(&f, &["Club trip", "series@example"]).await;
    assert_eq!(calendar, Uuid::parse_str(last(&id)).unwrap());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_and_skipped_are_counted_apart() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let feed_text = feed(&format!(
        "{}{}{}",
        school("good@example", "Good", SPORTS, SPORTS_END, ""),
        school(
            "private@example",
            "Private",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
        vevent(
            "broken@example",
            "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\
             \u{feff}SUMMARY:Broken\r\n"
        ),
    ));
    let (id, _) = subscribe_feeding(&f, &anna, &outbound, &feed_text).await;
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 1, "{days:?}");
    assert_eq!(days[0]["title"], "Good");
    let listed = sub_item(&f, &anna, &id);
    assert_eq!(listed["subscription"]["private"], 1, "{listed}");
    assert_eq!(listed["subscription"]["skipped"], 1, "{listed}");
    assert_nowhere(
        &f,
        &["Private", "private@example", "Broken", "broken@example"],
    )
    .await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_owner_learns_the_private_count() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let feed_text = feed(&format!(
        "{}{}{}",
        school("public@example", "Public", SPORTS, SPORTS_END, ""),
        school(
            "private-1@example",
            "One",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
        school(
            "private-2@example",
            "Two",
            SPORTS,
            SPORTS_END,
            "CLASS:CONFIDENTIAL\r\n"
        ),
    ));
    let (id, _) = subscribe_feeding(&f, &anna, &outbound, &feed_text).await;
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "viewer",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    let owner = sub_item(&f, &anna, &id);
    assert_eq!(owner["subscription"]["private"], 2, "{owner}");
    assert_eq!(owner["subscription"]["skipped"], 0, "{owner}");
    let viewer = sub_item(&f, &ben, &id);
    assert_eq!(viewer["subscription"]["state"], "current", "{viewer}");
    assert_eq!(
        viewer["subscription"]["refreshed_at"],
        owner["subscription"]["refreshed_at"]
    );
    for hidden in ["server", "answered_by", "problem", "skipped", "private"] {
        assert!(
            viewer["subscription"].get(hidden).is_none(),
            "{hidden}: {viewer}"
        );
    }
    let tool = f.mcp_call(&ben.callers.1, "calendar_list_calendars", &json!({}));
    let item = tool.structured()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap();
    assert_eq!(&item["subscription"], &viewer["subscription"]);
    assert!(!tool.text.contains("private-1") && !tool.text.contains("private-2"));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn event_that_becomes_private_leaves_every_surface() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let feed_text = feed(&format!(
        "{}{}",
        school("school-1@example", "Sports day", SPORTS, SPORTS_END, ""),
        school("other@example", "Other", SPORTS, SPORTS_END, ""),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &feed_text).await;
    let days = shown(&f, &anna, &id);
    let sports = days
        .iter()
        .find(|item| item["title"] == "Sports day")
        .unwrap();
    let event = event_uuid(sports);
    let tag = sports["etag"].as_str().unwrap().to_owned();
    finds(&f, &anna, "sports", "Sports day").await;
    let dav = caldav_get(&anna, calendar, &event);
    assert_eq!(dav.status, 200, "{}", dav.text);
    assert_eq!(dav.headers["etag"], tag);
    let export = anna.rest(
        &f,
        "GET",
        &format!("/calendars/{calendar}/export"),
        "",
        &Value::Null,
    );
    assert!(export.text.contains("Sports day"));

    outbound.ok(feed(&format!(
        "{}{}",
        school(
            "school-1@example",
            "Sports day",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
        school("other@example", "Other", SPORTS, SPORTS_END, ""),
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 1, "{days:?}");
    assert_eq!(days[0]["title"], "Other");
    assert_eq!(caldav_get(&anna, calendar, &event).status, 404);
    assert!(!search(&f, &anna, "sports").text.contains("Sports day"));
    let export = anna.rest(
        &f,
        "GET",
        &format!("/calendars/{calendar}/export"),
        "",
        &Value::Null,
    );
    assert!(!export.text.contains("Sports day"));
    let listed = sub_item(&f, &anna, &id);
    assert_eq!(listed["subscription"]["private"], 1, "{listed}");
    assert_eq!(listed["subscription"]["skipped"], 0, "{listed}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_and_damaged_event_is_removed() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let two = feed(&format!(
        "{}{}",
        school("school-1@example", "Sports day", SPORTS, SPORTS_END, ""),
        school("other@example", "Other", SPORTS, SPORTS_END, ""),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &two).await;
    assert_eq!(shown(&f, &anna, &id).len(), 2);

    let huge = "x".repeat(1_100_000);
    outbound.ok(feed(&format!(
        "{}{}",
        school(
            "school-1@example",
            "Sports day",
            SPORTS,
            SPORTS_END,
            &format!("CLASS:PRIVATE\r\nX-BIG:{huge}\r\n")
        ),
        school("other@example", "Other", SPORTS, SPORTS_END, ""),
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 1, "{days:?}");
    assert_eq!(days[0]["title"], "Other");
    let listed = sub_item(&f, &anna, &id);
    assert_eq!(listed["subscription"]["private"], 1, "{listed}");
    assert_eq!(listed["subscription"]["skipped"], 0, "{listed}");
    assert_nowhere(&f, &["Sports day"]).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_private_events_left_is_a_success() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    assert_eq!(shown(&f, &anna, &id).len(), 1);
    let before = sub_item(&f, &anna, &id);
    assert_eq!(before["subscription"]["state"], "current");

    outbound.ok(feed(&school(
        "school-1@example",
        "Sports day",
        SPORTS,
        SPORTS_END,
        "CLASS:PRIVATE\r\n",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    assert_eq!(shown(&f, &anna, &id).len(), 0);
    let after = sub_item(&f, &anna, &id);
    assert_eq!(after["subscription"]["state"], "current", "{after}");
    assert_eq!(after["subscription"]["private"], 1, "{after}");
    assert_eq!(after["subscription"]["skipped"], 0, "{after}");
    assert_ne!(
        after["subscription"]["refreshed_at"],
        before["subscription"]["refreshed_at"]
    );
    assert!(after["subscription"].get("problem").is_none(), "{after}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn public_again_is_there_once() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    assert_eq!(shown(&f, &anna, &id).len(), 1);

    outbound.ok(feed(&school(
        "school-1@example",
        "Sports day",
        SPORTS,
        SPORTS_END,
        "CLASS:PRIVATE\r\n",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    assert_eq!(shown(&f, &anna, &id).len(), 0);

    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 3).await;
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 1, "{days:?}");
    assert_eq!(days[0]["title"], "Sports day");
    assert_eq!(sub_item(&f, &anna, &id)["subscription"]["private"], 0);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscription_has_no_alarm_anywhere() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let with_alarm = feed(&vevent(
        "alarm@example",
        "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\nSUMMARY:Ringing\r\n\
         X-KEEP:kept\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Alarm\r\n\
         TRIGGER:-PT10M\r\nEND:VALARM\r\n",
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &with_alarm).await;
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "viewer",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 1, "{days:?}");
    let event = event_uuid(&days[0]);
    let global = format!("stube:calendar:event:{event}");

    for (who, label) in [(&anna, "owner"), (&ben, "viewer")] {
        let read = who.text(&f, &event);
        assert_eq!(read.status, 200, "{label}: {}", read.text);
        let ical = read.body["ical"].as_str().unwrap();
        assert!(!ical.to_uppercase().contains("VALARM"), "{label}: {ical}");
        assert!(ical.contains("SUMMARY:Ringing"), "{label}: {ical}");
        assert!(ical.contains("X-KEEP:kept"), "{label}: {ical}");
        assert_eq!(read.body["has_reminder"], false, "{label}: {}", read.text);
        let tool = who.tool(&f, "get_event", &json!({"id": global}));
        assert_eq!(tool.status, 200, "{label}: {}", tool.text);
        assert_eq!(tool.structured()["ical"], ical, "{label}");
        assert_eq!(tool.structured()["has_reminder"], false, "{label}");
        assert!(!tool.text.to_uppercase().contains("VALARM"), "{label}");

        let dav = caldav_get(who, calendar, &event);
        assert_eq!(dav.status, 200, "{label}: {}", dav.text);
        assert!(
            !dav.text.to_uppercase().contains("VALARM"),
            "{label}: {}",
            dav.text
        );
        assert!(
            dav.text.contains("SUMMARY:Ringing"),
            "{label}: {}",
            dav.text
        );
        assert!(dav.text.contains("X-KEEP:kept"), "{label}: {}", dav.text);

        let export = who.rest(
            &f,
            "GET",
            &format!("/calendars/{calendar}/export"),
            "",
            &Value::Null,
        );
        assert_eq!(export.status, 200, "{label}: {}", export.text);
        assert!(
            !export.text.to_uppercase().contains("VALARM"),
            "{label}: {}",
            export.text
        );
    }
    assert_eq!(outbound.requests(), 1);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hourly_schedule_queues_recent_attempts_once() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    let (_, old) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    let (_, immediate) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 2).await;

    let blockers = block_feed_queue(&f, &anna, &outbound).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    for (calendar, minutes) in [(old, 21), (immediate, 10)] {
        sqlx::query(
            "UPDATE m_calendar.subscriptions
             SET attempted_at=now()-make_interval(mins => $3)
             WHERE household_id=$1 AND calendar_id=$2",
        )
        .bind(f.home)
        .bind(calendar)
        .bind(minutes)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    run_hourly(&f).await;
    wait_kind_jobs(&f, "calendar.feeds", 1).await;
    let hourly = |pool: sqlx::PgPool, calendars: Vec<String>| async move {
        let found: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.jobs
             WHERE kind='calendar.feed' AND dedup_key LIKE 'hourly:%'
               AND payload->>'calendar' = ANY($1)",
        )
        .bind(calendars)
        .fetch_one(&pool)
        .await
        .unwrap();
        found
    };
    let calendars = vec![old.to_string(), immediate.to_string()];
    let pool = f.admin_pool().await;
    assert_eq!(hourly(pool.clone(), calendars.clone()).await, 2);
    pool.close().await;

    run_hourly(&f).await;
    wait_kind_jobs(&f, "calendar.feeds", 2).await;
    let pool = f.admin_pool().await;
    assert_eq!(hourly(pool.clone(), calendars).await, 2);
    pool.close().await;
    for blocker in blockers {
        blocker.release();
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_owner_feed_rests_until_member_again() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    assert_eq!(outbound.requests(), 1);

    set_role(&f, anna.account, "guest").await;
    outbound.ok(feed(&school(
        "school-1@example",
        "Moved",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    assert_eq!(outbound.requests(), 1, "a guest's feed was requested");

    set_role(&f, anna.account, "member").await;
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Sports day");
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 3).await;
    assert_eq!(outbound.requests(), 2);
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Moved");
    f.stop().await;
}

async fn wait_advisory_waiters(f: &Fixture, wanted: i64) {
    use stube_sdk::db::sqlx;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let pool = f.admin_pool().await;
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_locks WHERE locktype='advisory' AND NOT granted
               AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        pool.close().await;
        if waiting >= wanted {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "waited for {wanted} advisory lock waiters, got {waiting}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn wait_requests(outbound: &Outbound, wanted: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while outbound.requests() < wanted {
        assert!(
            tokio::time::Instant::now() < deadline,
            "waited for {wanted} requests, got {}",
            outbound.requests()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_feed_is_parsed_at_a_time() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    let (_, first) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    let (_, second) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 2).await;

    let mut held = f.db().instance_tx().await.unwrap();
    let key = format!("calendar:events:{}:{first}", f.home.uuid());
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(&key)
        .execute(held.conn())
        .await
        .unwrap();
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    read_again(&f, first).await;
    wait_advisory_waiters(&f, 1).await;

    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    read_again(&f, second).await;
    wait_requests(&outbound, 4).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (succeeded, dead) = feed_jobs(&f).await;
    assert_eq!(dead, 0);
    assert_eq!(
        succeeded, 2,
        "a second feed was parsed while the first still held the slot"
    );

    held.rollback().await.unwrap();
    wait_feed_jobs(&f, 4).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn feed_write_waits_for_event_lock() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;

    let mut held = f.db().instance_tx().await.unwrap();
    let key = format!("calendar:events:{}:{calendar}", f.home.uuid());
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(&key)
        .execute(held.conn())
        .await
        .unwrap();
    outbound.ok(feed(&school(
        "school-1@example",
        "Moved",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again(&f, calendar).await;
    wait_advisory_waiters(&f, 1).await;
    let (succeeded, _) = feed_jobs(&f).await;
    assert_eq!(
        succeeded, 1,
        "the feed stored while another writer held the lock"
    );
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Sports day");

    held.rollback().await.unwrap();
    wait_feed_jobs(&f, 2).await;
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Moved");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failure_keeps_events_and_last_success() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(before.events.len(), 1);
    let good = sports_feed(SPORTS, SPORTS_END, "");
    let half = good.replace("END:VCALENDAR\r\n", "");
    let private_half =
        sports_feed(SPORTS, SPORTS_END, "CLASS:PRIVATE\r\n").replace("END:VCALENDAR\r\n", "");
    let damaged = feed(&school(
        "broken@example",
        "Broken",
        SPORTS,
        SPORTS_END,
        "Begin: 9am\r\n",
    ));
    let cases: Vec<(&str, Result<OutboundResponse, EgressError>, &str)> = vec![
        (
            "404",
            Ok(OutboundResponse::new(404, "missing", "school.example")),
            "answer",
        ),
        (
            "500",
            Ok(OutboundResponse::new(500, "broken", "school.example")),
            "answer",
        ),
        (
            "no answer",
            Err(EgressError::UpstreamTimeout),
            "unreachable",
        ),
        (
            "refused address",
            Err(EgressError::DestinationNotAllowed(Reason::Address)),
            "address",
        ),
        (
            "wrong certificate",
            Err(EgressError::UpstreamFailed),
            "unreachable",
        ),
        (
            "web page",
            Ok(OutboundResponse::new(
                200,
                "<html><body>Not a calendar</body></html>",
                "school.example",
            )),
            "not_calendar",
        ),
        (
            "half a file",
            Ok(OutboundResponse::new(200, half, "school.example")),
            "damaged",
        ),
        (
            "half a private file",
            Ok(OutboundResponse::new(200, private_half, "school.example")),
            "private",
        ),
        (
            "structure damage",
            Ok(OutboundResponse::new(200, damaged, "school.example")),
            "damaged",
        ),
    ];
    let mut jobs = 1;
    for (label, answer, problem) in cases {
        outbound.push(answer, None);
        read_again(&f, calendar).await;
        jobs += 1;
        wait_feed_jobs(&f, jobs).await;
        let after = snapshot(&f, f.home, &anna, &id, calendar).await;
        assert_eq!(after.events, before.events, "{label}");
        assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at, "{label}");
        assert_eq!(after.sub.skipped, before.sub.skipped, "{label}");
        assert_eq!(after.sub.withheld, before.sub.withheld, "{label}");
        assert_eq!(
            after.listed["state"], "failing",
            "{label}: {}",
            after.listed
        );
        assert_eq!(
            after.listed["problem"], problem,
            "{label}: {}",
            after.listed
        );
        assert_eq!(
            after.listed["refreshed_at"], before.listed["refreshed_at"],
            "{label}: {}",
            after.listed
        );
        assert_eq!(tool_sub_item(&f, &anna, &id), after.listed, "{label}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn works_again_after_a_failure() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = sub_item(&f, &anna, &id);
    outbound.fail(EgressError::UpstreamFailed);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let failed = sub_item(&f, &anna, &id);
    assert_eq!(failed["subscription"]["state"], "failing", "{failed}");
    assert_eq!(failed["subscription"]["problem"], "unreachable", "{failed}");
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Sports day");

    outbound.ok(feed(&school(
        "school-1@example",
        "Sports morning",
        "20270323T110000Z",
        "20270323T120000Z",
        "",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 3).await;
    let after = sub_item(&f, &anna, &id);
    assert_eq!(after["subscription"]["state"], "current", "{after}");
    assert!(after["subscription"].get("problem").is_none(), "{after}");
    assert_ne!(
        after["subscription"]["refreshed_at"],
        before["subscription"]["refreshed_at"]
    );
    assert_eq!(tool_sub_item(&f, &anna, &id), after["subscription"]);
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 1);
    assert_eq!(days[0]["title"], "Sports morning");
    assert!(days[0]["start"].as_str().unwrap().contains("11:00"));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_owner_learns_the_reason() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let carol = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "viewer",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    let before = sub_item(&f, &anna, &id);

    outbound.ok(feed(&school(
        "broken@example",
        "Broken",
        SPORTS,
        SPORTS_END,
        "Begin: 9am\r\n",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;

    let owner = sub_item(&f, &anna, &id)["subscription"].clone();
    assert_eq!(owner["state"], "failing", "{owner}");
    assert_eq!(owner["problem"], "damaged", "{owner}");
    assert_eq!(
        owner["refreshed_at"],
        before["subscription"]["refreshed_at"]
    );
    assert_eq!(tool_sub_item(&f, &anna, &id), owner);

    let viewer = sub_item(&f, &ben, &id)["subscription"].clone();
    assert_eq!(viewer["state"], "failing", "{viewer}");
    assert_eq!(viewer["refreshed_at"], owner["refreshed_at"], "{viewer}");
    for hidden in ["server", "answered_by", "problem", "skipped", "private"] {
        assert!(viewer.get(hidden).is_none(), "{hidden}: {viewer}");
    }
    assert_eq!(tool_sub_item(&f, &ben, &id), viewer);
    assert_eq!(shown(&f, &ben, &id)[0]["title"], "Sports day");
    assert!(!carol.listed(&f).iter().any(|item| item["id"] == id));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn key_that_is_gone_asks_for_the_address() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "viewer",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_calendar.subscriptions SET address=decode('deadbeef','hex')
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(f.home)
    .bind(calendar)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    assert_eq!(outbound.requests(), 1, "a sealed address asked the server");
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events, before.events);
    assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.sub.skipped, before.sub.skipped);
    assert_eq!(after.sub.withheld, before.sub.withheld);
    assert_eq!(after.listed["state"], "failing", "{}", after.listed);
    assert_eq!(after.listed["problem"], "sealed", "{}", after.listed);
    assert_eq!(tool_sub_item(&f, &anna, &id), after.listed);
    let viewer = sub_item(&f, &ben, &id);
    assert_eq!(viewer["subscription"]["state"], "failing", "{viewer}");
    assert_eq!(
        viewer["subscription"]["refreshed_at"],
        before.listed["refreshed_at"]
    );
    assert!(viewer["subscription"].get("problem").is_none(), "{viewer}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_empty_calendar_is_current() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, _) = subscribe_feeding(&f, &anna, &outbound, &feed("")).await;
    assert_eq!(shown(&f, &anna, &id).len(), 0);
    let item = sub_item(&f, &anna, &id);
    let subscription = &item["subscription"];
    assert_eq!(subscription["state"], "current", "{item}");
    assert!(subscription["refreshed_at"].is_string(), "{item}");
    assert_eq!(subscription["skipped"], 0, "{item}");
    assert_eq!(subscription["private"], 0, "{item}");
    assert!(subscription.get("problem").is_none(), "{item}");
    assert_eq!(tool_sub_item(&f, &anna, &id), *subscription);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sudden_emptiness_keeps_events() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "viewer",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;

    outbound.ok(feed(""));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events, before.events);
    assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.sub.skipped, before.sub.skipped);
    assert_eq!(after.sub.withheld, before.sub.withheld);
    assert_eq!(after.listed["state"], "failing", "{}", after.listed);
    assert_eq!(after.listed["problem"], "empty", "{}", after.listed);
    assert_eq!(
        after.listed["refreshed_at"], before.listed["refreshed_at"],
        "{}",
        after.listed
    );
    assert_eq!(tool_sub_item(&f, &anna, &id), after.listed);
    let viewer = sub_item(&f, &ben, &id)["subscription"].clone();
    assert_eq!(viewer["state"], "failing", "{viewer}");
    assert_eq!(viewer["refreshed_at"], before.listed["refreshed_at"]);
    assert!(viewer.get("problem").is_none(), "{viewer}");
    assert_eq!(shown(&f, &anna, &id).len(), 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failure_after_private_events_changes_nothing() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let initial = feed(&format!(
        "{}{}{}",
        school("public@example", "Public", SPORTS, SPORTS_END, ""),
        school(
            "private@example",
            "Private",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
        vevent(
            "broken@example",
            "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\
             \u{feff}SUMMARY:Broken\r\n"
        ),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &initial).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(before.sub.skipped, 1);
    assert_eq!(before.sub.withheld, 1);
    assert_eq!(before.events.len(), 1);

    outbound.fail(EgressError::UpstreamFailed);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events, before.events);
    assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.sub.skipped, before.sub.skipped);
    assert_eq!(after.sub.withheld, before.sub.withheld);
    assert_eq!(after.listed["state"], "failing", "{}", after.listed);
    assert_eq!(after.listed["problem"], "unreachable", "{}", after.listed);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn damaged_feed_changes_nothing() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let missing_end = sports_feed(SPORTS, SPORTS_END, "").replace("END:VEVENT\r\n", "");
    outbound.ok(missing_end);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events, before.events);
    assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.sub.skipped, before.sub.skipped);
    assert_eq!(after.sub.withheld, before.sub.withheld);
    assert_eq!(after.listed["state"], "failing", "{}", after.listed);
    assert_eq!(after.listed["problem"], "damaged", "{}", after.listed);
    assert_eq!(tool_sub_item(&f, &anna, &id)["problem"], "damaged");
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Sports day");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_bad_line_skips_only_its_event() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let initial = feed(&format!(
        "{}{}",
        school("good@example", "Sports day", SPORTS, SPORTS_END, ""),
        school("bad@example", "Old bad", SPORTS, SPORTS_END, ""),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &initial).await;
    assert_eq!(shown(&f, &anna, &id).len(), 2);
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;

    let next = feed(&format!(
        "{}{}",
        school(
            "good@example",
            "Sports moved",
            "20270323T110000Z",
            "20270323T120000Z",
            ""
        ),
        vevent(
            "bad@example",
            "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\
             SUMMARY:New bad\r\nDESCRIPTION:line one\r\nline two\r\n"
        ),
    ));
    outbound.ok(next);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let days = shown(&f, &anna, &id);
    let titles: Vec<_> = days
        .iter()
        .map(|day| day["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 2, "{days:?}");
    assert!(titles.contains(&"Sports moved"), "{titles:?}");
    assert!(titles.contains(&"Old bad"), "{titles:?}");
    assert!(!titles.contains(&"New bad"), "{titles:?}");
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events.len(), before.events.len());
    assert_eq!(after.listed["state"], "current", "{}", after.listed);
    assert_eq!(after.listed["skipped"], 1, "{}", after.listed);
    assert!(after.listed.get("problem").is_none(), "{}", after.listed);
    assert_ne!(after.sub.refreshed_at, before.sub.refreshed_at);
    f.stop().await;
}

fn no_uid_event(fields: &str) -> String {
    format!("BEGIN:VEVENT\r\nDTSTAMP:20270101T000000Z\r\n{fields}END:VEVENT\r\n")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn event_without_uid_fails_the_whole_refresh() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let initial = feed(&format!(
        "{}{}{}",
        school("moved@example", "Sports day", SPORTS, SPORTS_END, ""),
        school("missing@example", "Other", SPORTS, SPORTS_END, ""),
        school(
            "private@example",
            "Private",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &initial).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(before.events.len(), 2);
    assert_eq!(before.sub.withheld, 1);

    let broken = feed(&format!(
        "{}{}{}{}",
        school(
            "moved@example",
            "Moved",
            "20270323T110000Z",
            "20270323T120000Z",
            ""
        ),
        school("new@example", "New", SPORTS, SPORTS_END, ""),
        school(
            "private@example",
            "Private",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
        no_uid_event("DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\nSUMMARY:No label\r\n"),
    ));
    outbound.ok(broken);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events, before.events);
    assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.sub.skipped, before.sub.skipped);
    assert_eq!(after.sub.withheld, before.sub.withheld);
    assert_eq!(after.listed["state"], "failing", "{}", after.listed);
    assert_eq!(after.listed["problem"], "no_uid", "{}", after.listed);
    assert_eq!(tool_sub_item(&f, &anna, &id)["problem"], "no_uid");
    assert_eq!(shown(&f, &anna, &id).len(), 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_unusable_uid_fails() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let fields = "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\nSUMMARY:No id\r\n";
    let long_uid = format!("UID:{}\r\n", "a".repeat(300));
    let two = "BEGIN:VEVENT\r\nUID:one@example\r\nUID:two@example\r\n\
               DTSTAMP:20270101T000000Z\r\nDTSTART:20270323T090000Z\r\n\
               DTEND:20270323T100000Z\r\nSUMMARY:Two ids\r\nEND:VEVENT\r\n";
    let variants = [
        ("missing", no_uid_event(fields)),
        (
            "empty",
            format!("BEGIN:VEVENT\r\nUID:\r\n{fields}END:VEVENT\r\n"),
        ),
        (
            "unusable",
            format!("BEGIN:VEVENT\r\n{long_uid}{fields}END:VEVENT\r\n"),
        ),
        ("two", two.to_owned()),
    ];
    let mut jobs = 1;
    for (label, bad) in variants {
        let next = feed(&format!(
            "{}{}",
            school(
                "school-1@example",
                "Moved",
                "20270323T110000Z",
                "20270323T120000Z",
                ""
            ),
            bad
        ));
        outbound.ok(next);
        read_again(&f, calendar).await;
        jobs += 1;
        wait_feed_jobs(&f, jobs).await;
        let after = snapshot(&f, f.home, &anna, &id, calendar).await;
        assert_eq!(after.events, before.events, "{label}");
        assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at, "{label}");
        assert_eq!(
            after.listed["state"], "failing",
            "{label}: {}",
            after.listed
        );
        assert_eq!(
            after.listed["problem"], "no_uid",
            "{label}: {}",
            after.listed
        );
        assert_eq!(
            tool_sub_item(&f, &anna, &id)["problem"],
            "no_uid",
            "{label}"
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_event_without_an_end_is_damaged() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let variants = [
        (
            "without uid",
            feed(
                "BEGIN:VEVENT\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270323T090000Z\r\n\
                 SUMMARY:No end\r\n",
            ),
        ),
        (
            "with uid",
            feed(
                "BEGIN:VEVENT\r\nUID:open@example\r\nDTSTAMP:20270101T000000Z\r\n\
                 DTSTART:20270323T090000Z\r\nSUMMARY:No end\r\n",
            ),
        ),
    ];
    let mut jobs = 1;
    for (label, next) in variants {
        assert!(!next.contains("END:VEVENT"));
        outbound.ok(next);
        read_again(&f, calendar).await;
        jobs += 1;
        wait_feed_jobs(&f, jobs).await;
        let after = snapshot(&f, f.home, &anna, &id, calendar).await;
        assert_eq!(after.events, before.events, "{label}");
        assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at, "{label}");
        assert_eq!(
            after.listed["state"], "failing",
            "{label}: {}",
            after.listed
        );
        assert_eq!(
            after.listed["problem"], "damaged",
            "{label}: {}",
            after.listed
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn event_that_turns_unusable_keeps_its_last_copy() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let initial = feed(&format!(
        "{}{}",
        school(
            "bad@example",
            "Old bad",
            SPORTS,
            SPORTS_END,
            "X-KEEP:old\r\n"
        ),
        school("other@example", "Other", SPORTS, SPORTS_END, ""),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &initial).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let old_bad = before
        .events
        .iter()
        .find(|event| event.1 == "bad@example")
        .unwrap()
        .clone();

    let next = feed(&format!(
        "{}{}",
        vevent(
            "bad@example",
            "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\
             RR@LE:FREQ=WEEKLY\r\nSUMMARY:New bad\r\nX-KEEP:new\r\n"
        ),
        school(
            "other@example",
            "Other moved",
            "20270323T110000Z",
            "20270323T120000Z",
            ""
        ),
    ));
    outbound.ok(next);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    let new_bad = after
        .events
        .iter()
        .find(|event| event.1 == "bad@example")
        .unwrap();
    assert_eq!(new_bad, &old_bad, "the skipped event changed");
    assert_eq!(after.events.len(), before.events.len());
    assert_eq!(after.listed["state"], "current", "{}", after.listed);
    assert_eq!(after.listed["skipped"], 1, "{}", after.listed);
    assert!(after.listed.get("problem").is_none(), "{}", after.listed);
    assert_ne!(after.sub.refreshed_at, before.sub.refreshed_at);
    let titles: Vec<_> = shown(&f, &anna, &id)
        .iter()
        .map(|day| day["title"].as_str().unwrap().to_owned())
        .collect();
    assert!(titles.contains(&"Old bad".to_owned()), "{titles:?}");
    assert!(titles.contains(&"Other moved".to_owned()), "{titles:?}");
    assert!(!titles.contains(&"New bad".to_owned()), "{titles:?}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn absent_uid_is_removed_from_a_good_feed() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let initial = feed(&format!(
        "{}{}",
        school("first@example", "First", SPORTS, SPORTS_END, ""),
        school("second@example", "Second", SPORTS, SPORTS_END, ""),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &initial).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(before.events.len(), 2);

    outbound.ok(feed(&school(
        "first@example",
        "First",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events.len(), 1);
    assert_eq!(after.events[0].1, "first@example");
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 1);
    assert_eq!(days[0]["title"], "First");
    assert_eq!(after.listed["state"], "current", "{}", after.listed);
    assert_eq!(after.listed["skipped"], 0, "{}", after.listed);
    assert_ne!(after.sub.refreshed_at, before.sub.refreshed_at);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn first_read_without_uid_stores_nothing() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    outbound.ok(feed(&no_uid_event(
        "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\nSUMMARY:No label\r\n",
    )));
    let (id, calendar) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    let stored = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(stored.events.len(), 0);
    assert_eq!(stored.sub.refreshed_at, None);
    assert_eq!(stored.sub.problem.as_deref(), Some("no_uid"));
    assert_eq!(stored.sub.skipped, 0);
    assert_eq!(stored.sub.withheld, 0);
    assert_eq!(stored.listed["state"], "failing", "{}", stored.listed);
    assert_eq!(stored.listed["refreshed_at"], Value::Null);
    assert_eq!(shown(&f, &anna, &id).len(), 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repaired_feed_is_followed_again() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = sub_item(&f, &anna, &id);
    outbound.ok(feed(&no_uid_event(
        "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\nSUMMARY:Broken\r\n",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    assert_eq!(
        sub_item(&f, &anna, &id)["subscription"]["problem"],
        "no_uid"
    );

    outbound.ok(feed(&format!(
        "{}{}",
        school(
            "school-1@example",
            "Sports morning",
            "20270323T110000Z",
            "20270323T120000Z",
            ""
        ),
        school("new@example", "New", SPORTS, SPORTS_END, ""),
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 3).await;
    let after = sub_item(&f, &anna, &id);
    assert_eq!(after["subscription"]["state"], "current", "{after}");
    assert!(after["subscription"].get("problem").is_none(), "{after}");
    assert_ne!(
        after["subscription"]["refreshed_at"],
        before["subscription"]["refreshed_at"]
    );
    let titles: Vec<_> = shown(&f, &anna, &id)
        .iter()
        .map(|day| day["title"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(titles.len(), 2, "{titles:?}");
    assert!(titles.contains(&"Sports morning".to_owned()));
    assert!(titles.contains(&"New".to_owned()));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_uid_reason_shows_no_title() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let title = "Hidden no id";
    let body = "secret body text";
    outbound.ok(feed(&no_uid_event(&format!(
        "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\
         SUMMARY:{title}\r\nDESCRIPTION:{body}\r\n"
    ))));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let item = sub_item(&f, &anna, &id);
    assert_eq!(item["subscription"]["problem"], "no_uid", "{item}");
    assert_eq!(item["subscription"]["state"], "failing", "{item}");
    let tool = anna.tool(&f, "list_calendars", &json!({}));
    assert_eq!(tool.status, 200, "{}", tool.text);
    for text in [item.to_string(), tool.text.clone()] {
        assert!(!text.contains(title), "{text}");
        assert!(!text.contains(body), "{text}");
    }
    assert_nowhere(&f, &[title, body]).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_sees_the_server_that_answered() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    outbound.response(
        200,
        sports_feed(SPORTS, SPORTS_END, ""),
        "files.example.net",
    );
    let (id, calendar) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    let good = sub_item(&f, &anna, &id)["subscription"].clone();
    assert_eq!(good["server"], "school.example", "{good}");
    assert_eq!(good["answered_by"], "files.example.net", "{good}");
    assert_eq!(tool_sub_item(&f, &anna, &id), good);
    let refreshed = good["refreshed_at"].clone();

    outbound.response(404, "missing", "cdn.example.net");
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let failed = sub_item(&f, &anna, &id)["subscription"].clone();
    assert_eq!(failed["state"], "failing", "{failed}");
    assert_eq!(failed["problem"], "answer", "{failed}");
    assert_eq!(failed["refreshed_at"], refreshed, "{failed}");
    assert_eq!(failed["answered_by"], "cdn.example.net", "{failed}");
    assert_eq!(tool_sub_item(&f, &anna, &id), failed);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answer_from_the_first_server_clears_it() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    outbound.response(
        200,
        sports_feed(SPORTS, SPORTS_END, ""),
        "files.example.net",
    );
    let (id, calendar) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    assert_eq!(
        sub_item(&f, &anna, &id)["subscription"]["answered_by"],
        "files.example.net"
    );

    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = sub_item(&f, &anna, &id)["subscription"].clone();
    assert!(after.get("answered_by").is_none(), "{after}");
    assert_eq!(after["server"], "school.example", "{after}");
    assert_eq!(tool_sub_item(&f, &anna, &id), after);
    let stored = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(stored.sub.answered_by, None);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_answer_keeps_the_last_server() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    outbound.response(
        200,
        sports_feed(SPORTS, SPORTS_END, ""),
        "files.example.net",
    );
    let (id, calendar) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;

    outbound.fail(EgressError::UpstreamFailed);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.sub.answered_by, before.sub.answered_by);
    assert!(after.sub.answered_by.is_some());
    let listed = sub_item(&f, &anna, &id)["subscription"].clone();
    assert_eq!(listed["state"], "failing", "{listed}");
    assert_eq!(listed["answered_by"], "files.example.net", "{listed}");
    assert_eq!(tool_sub_item(&f, &anna, &id), listed);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn incomplete_answer_keeps_the_last_server() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    outbound.response(
        200,
        sports_feed(SPORTS, SPORTS_END, ""),
        "files.example.net",
    );
    let (id, calendar) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let cases = [
        ("aborted", EgressError::UpstreamFailed, "unreachable"),
        ("oversized", EgressError::ResponseTooLarge, "too_large"),
        ("timed out", EgressError::UpstreamTimeout, "unreachable"),
    ];
    let mut jobs = 1;
    for (label, error, problem) in cases {
        outbound.fail(error);
        read_again(&f, calendar).await;
        jobs += 1;
        wait_feed_jobs(&f, jobs).await;
        let after = snapshot(&f, f.home, &anna, &id, calendar).await;
        assert_eq!(after.sub.answered_by, before.sub.answered_by, "{label}");
        assert_eq!(after.events, before.events, "{label}");
        assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at, "{label}");
        let listed = sub_item(&f, &anna, &id)["subscription"].clone();
        assert_eq!(listed["problem"], problem, "{label}: {listed}");
        assert_eq!(listed["answered_by"], "files.example.net", "{label}");
        assert_eq!(tool_sub_item(&f, &anna, &id), listed, "{label}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_else_sees_the_server_that_answered() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let carol = Person::new(&f, f.new_member().await).await;
    outbound.response(
        200,
        sports_feed(SPORTS, SPORTS_END, ""),
        "files.example.net",
    );
    let (id, _) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "viewer",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    let owner = sub_item(&f, &anna, &id);
    assert_eq!(
        owner["subscription"]["answered_by"], "files.example.net",
        "{owner}"
    );
    let viewer = sub_item(&f, &ben, &id);
    assert!(
        viewer["subscription"].get("answered_by").is_none(),
        "{viewer}"
    );
    assert!(viewer["subscription"].get("server").is_none(), "{viewer}");
    assert!(!viewer.to_string().contains("files.example.net"));
    assert!(!viewer.to_string().contains("school.example"));
    let tool = ben.tool(&f, "list_calendars", &json!({}));
    assert_eq!(tool.status, 200, "{}", tool.text);
    assert!(!tool.text.contains("files.example.net"));
    assert!(!tool.text.contains("school.example"));
    let found = tool.structured()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap();
    assert_eq!(&found["subscription"], &viewer["subscription"]);
    assert!(!carol.listed(&f).iter().any(|item| item["id"] == id));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn feed_above_a_limit_changes_nothing() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;

    let oversized = feed(&format!(
        "X-PAD:{}\r\n{}",
        "x".repeat(5 << 20),
        school("school-1@example", "Too big", SPORTS, SPORTS_END, "")
    ));
    assert!(oversized.len() > (5 << 20));
    outbound.ok(oversized);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after_size = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after_size.events, before.events);
    assert_eq!(after_size.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after_size.sub.skipped, before.sub.skipped);
    assert_eq!(after_size.sub.withheld, before.sub.withheld);
    assert_eq!(
        after_size.listed["state"], "failing",
        "{}",
        after_size.listed
    );
    assert_eq!(
        after_size.listed["problem"], "too_large",
        "{}",
        after_size.listed
    );
    assert_eq!(tool_sub_item(&f, &anna, &id)["problem"], "too_large");

    let mut events = String::new();
    for n in 0..5_001 {
        events.push_str(&school(
            &format!("many-{n}@example"),
            "Many",
            SPORTS,
            SPORTS_END,
            "",
        ));
    }
    outbound.ok(feed(&events));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 3).await;
    let after_count = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(
        after_count.events.len(),
        before.events.len(),
        "{}",
        after_count.listed
    );
    assert_eq!(after_count.events, before.events);
    assert_eq!(after_count.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after_count.sub.skipped, before.sub.skipped);
    assert_eq!(after_count.sub.withheld, before.sub.withheld);
    assert_eq!(
        after_count.listed["state"], "failing",
        "{}",
        after_count.listed
    );
    assert_eq!(
        after_count.listed["problem"], "too_large",
        "{}",
        after_count.listed
    );

    let mut repeated = String::new();
    for n in 0..5_000 {
        repeated.push_str(&school(
            &format!("many-{n}@example"),
            "Many",
            SPORTS,
            SPORTS_END,
            "",
        ));
    }
    repeated.push_str(&school(
        "many-0@example",
        "Repeated",
        SPORTS,
        SPORTS_END,
        "",
    ));
    outbound.ok(feed(&repeated));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 4).await;
    let after_repeated = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after_repeated.events.len(), before.events.len());
    assert_eq!(after_repeated.events, before.events);
    assert_eq!(after_repeated.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(
        after_repeated.listed["problem"], "too_large",
        "{}",
        after_repeated.listed
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn endless_repetition_hides_no_other_event() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let feed_text = feed(&format!(
        "{}{}",
        vevent(
            "endless@example",
            "DTSTART:20270323T090000Z\r\nRRULE:FREQ=SECONDLY\r\nSUMMARY:Endless\r\n"
        ),
        school("other@example", "Other", SPORTS, SPORTS_END, "")
    ));
    let (id, _) = subscribe_feeding(&f, &anna, &outbound, &feed_text).await;
    let days = shown(&f, &anna, &id);
    assert_eq!(days.len(), 2, "{days:?}");
    let endless = days
        .iter()
        .find(|day| day["title"] == "Endless")
        .expect("endless event");
    assert_eq!(endless["too_often"], true, "{endless}");
    let other = days
        .iter()
        .find(|day| day["title"] == "Other")
        .expect("other event");
    assert_eq!(other["too_often"], false, "{other}");
    let listed = sub_item(&f, &anna, &id);
    assert_eq!(listed["subscription"]["state"], "current", "{listed}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn slow_feed_delays_no_other_job() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let hold = outbound.hold_ok(sports_feed(SPORTS, SPORTS_END, ""));
    let (_, first) = start_subscription_job(&f, &anna);
    hold.entered().await;
    assert_eq!(outbound.requests(), 1);

    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id,household_id,queue,kind,module,payload,state)
         VALUES ($1,$2,'default','calendar.search','calendar','{}'::jsonb,'pending')",
    )
    .bind(Uuid::now_v7())
    .bind(f.home)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs','default')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    wait_kind_jobs(&f, "calendar.search", 1).await;

    outbound.ok(feed(&school(
        "second@example",
        "Second",
        SPORTS,
        SPORTS_END,
        "",
    )));
    let (second_id, _) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    assert_eq!(shown(&f, &anna, &second_id).len(), 1);

    hold.release();
    wait_feed_jobs(&f, 2).await;
    let shown_first = sub_item(&f, &anna, &format!("stube:calendar:added:{first}"));
    assert_eq!(
        shown_first["subscription"]["state"], "current",
        "{shown_first}"
    );
    f.stop().await;
}

async fn age_attempt(f: &Fixture, calendar: Uuid) {
    use stube_sdk::db::sqlx;
    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_calendar.subscriptions SET attempted_at=now() - interval '2 minutes'
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(f.home)
    .bind(calendar)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
}

async fn feed_job_count(f: &Fixture) -> i64 {
    use stube_sdk::db::sqlx;
    let pool = f.admin_pool().await;
    let found: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.jobs WHERE kind='calendar.feed'")
            .fetch_one(&pool)
            .await
            .unwrap();
    pool.close().await;
    found
}

async fn pending_jobs_for(f: &Fixture, calendar: Uuid) -> i64 {
    use stube_sdk::db::sqlx;
    let pool = f.admin_pool().await;
    let found: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs WHERE kind='calendar.feed'
           AND payload->>'calendar' = $1
           AND state IN ('scheduled','pending')",
    )
    .bind(calendar.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    found
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_parity() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    age_attempt(&f, calendar).await;
    let hold = outbound.hold_ok(feed(&school(
        "school-1@example",
        "Sports moved",
        "20270323T110000Z",
        "20270323T120000Z",
        "",
    )));
    let path = format!("/calendars/{calendar}/refresh");
    let rest = anna.rest(&f, "POST", &path, "", &Value::Null);
    assert_eq!(rest.status, 202, "{}", rest.text);
    hold.entered().await;
    let tool = anna.tool(&f, "refresh_calendar", &json!({"calendar": id}));
    assert_eq!(tool.status, 200, "{}", tool.text);
    assert_eq!(tool.structured(), &rest.body, "{}", tool.text);
    assert!(
        rest.body["subscription"].get("server").is_none(),
        "{}",
        rest.text
    );
    assert!(
        rest.body["subscription"].get("answered_by").is_none(),
        "{}",
        rest.text
    );
    hold.release();
    wait_feed_jobs(&f, 2).await;
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Sports moved");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_refresh_reads_once() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let path = format!("/calendars/{calendar}/refresh");

    age_attempt(&f, calendar).await;
    outbound.ok(feed(&school(
        "school-1@example",
        "One",
        SPORTS,
        SPORTS_END,
        "",
    )));
    let (key, _) = keyed();
    let first = rest_with_key(
        &f,
        &anna.callers.0,
        "POST",
        &format!("/api/calendar/v1{path}"),
        &Value::Null,
        &key,
    );
    assert_eq!(first.status, 202, "{}", first.text);
    wait_feed_jobs(&f, 2).await;
    assert_eq!(outbound.requests(), 2);
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "One");
    age_attempt(&f, calendar).await;
    let again = rest_with_key(
        &f,
        &anna.callers.0,
        "POST",
        &format!("/api/calendar/v1{path}"),
        &Value::Null,
        &key,
    );
    assert_eq!(again.status, 202, "{}", again.text);
    assert_eq!(again.body, first.body);
    assert_eq!(outbound.requests(), 2);
    assert_eq!(feed_job_count(&f).await, 2);

    age_attempt(&f, calendar).await;
    outbound.ok(feed(&school(
        "school-1@example",
        "Two",
        SPORTS,
        SPORTS_END,
        "",
    )));
    let mcp_key = Uuid::now_v7().to_string();
    let args = json!({"calendar": id, "idempotency_key": mcp_key});
    let tool_first = f.mcp_call(&anna.callers.1, "calendar_refresh_calendar", &args);
    assert_eq!(tool_first.status, 200, "{}", tool_first.text);
    wait_feed_jobs(&f, 3).await;
    assert_eq!(outbound.requests(), 3);
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Two");
    age_attempt(&f, calendar).await;
    let tool_again = f.mcp_call(&anna.callers.1, "calendar_refresh_calendar", &args);
    assert_eq!(tool_again.status, 200, "{}", tool_again.text);
    assert_eq!(tool_again.structured(), tool_first.structured());
    assert_eq!(outbound.requests(), 3);
    assert_eq!(feed_job_count(&f).await, 3);

    assert_eq!(anna.step(&f, "DELETE", &id).status, 204);
    let lost = rest_with_key(
        &f,
        &anna.callers.0,
        "POST",
        &format!("/api/calendar/v1{path}"),
        &Value::Null,
        &key,
    );
    assert_eq!(
        (lost.status, lost.problem()),
        (404, NOT_FOUND),
        "{}",
        lost.text
    );
    let lost_tool = f.mcp_call(&anna.callers.1, "calendar_refresh_calendar", &args);
    assert_eq!(
        lost_tool.tool_problem()["type"],
        NOT_FOUND,
        "{}",
        lost_tool.text
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_within_a_minute_reads_nothing() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let path = format!("/calendars/{calendar}/refresh");
    let before_jobs = feed_job_count(&f).await;

    let recent = anna.rest(&f, "POST", &path, "", &Value::Null);
    assert_eq!(recent.status, 202, "{}", recent.text);
    assert_eq!(recent.body["subscription"]["state"], "current");
    assert_eq!(outbound.requests(), 1);
    assert_eq!(feed_job_count(&f).await, before_jobs);
    let tool = anna.tool(&f, "refresh_calendar", &json!({"calendar": id}));
    assert_eq!(tool.status, 200, "{}", tool.text);
    assert_eq!(outbound.requests(), 1);
    assert_eq!(feed_job_count(&f).await, before_jobs);

    age_attempt(&f, calendar).await;
    outbound.ok(feed(&school(
        "school-1@example",
        "After minute",
        SPORTS,
        SPORTS_END,
        "",
    )));
    let after_minute = anna.rest(&f, "POST", &path, "", &Value::Null);
    assert_eq!(after_minute.status, 202, "{}", after_minute.text);
    wait_feed_jobs(&f, 2).await;
    assert_eq!(outbound.requests(), 2);
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "After minute");

    let blockers = block_feed_queue(&f, &anna, &outbound).await;
    age_attempt(&f, calendar).await;
    let queued = anna.rest(&f, "POST", &path, "", &Value::Null);
    assert_eq!(queued.status, 202, "{}", queued.text);
    assert_eq!(pending_jobs_for(&f, calendar).await, 1);
    let repeated = anna.rest(&f, "POST", &path, "", &Value::Null);
    assert_eq!(repeated.status, 202, "{}", repeated.text);
    assert_eq!(pending_jobs_for(&f, calendar).await, 1);
    outbound.ok(feed(&school(
        "school-1@example",
        "After waiting",
        SPORTS,
        SPORTS_END,
        "",
    )));
    for blocker in blockers {
        blocker.release();
    }
    wait_feed_jobs(&f, 7).await;
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "After waiting");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_owner_refreshes() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let carol = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "viewer",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    let other = other_household_member(&f).await;
    age_attempt(&f, calendar).await;
    let path = format!("/calendars/{calendar}/refresh");
    let before_jobs = feed_job_count(&f).await;
    let before_requests = outbound.requests();

    check_rest(
        &ben.rest(&f, "POST", &path, "", &Value::Null),
        403,
        FORBIDDEN,
        "viewer rest",
    );
    check_tool(
        &ben.tool(&f, "refresh_calendar", &json!({"calendar": id})),
        403,
        FORBIDDEN,
        "viewer tool",
    );
    check_rest(
        &carol.rest(&f, "POST", &path, "", &Value::Null),
        404,
        NOT_FOUND,
        "stranger rest",
    );
    check_tool(
        &carol.tool(&f, "refresh_calendar", &json!({"calendar": id})),
        404,
        NOT_FOUND,
        "stranger tool",
    );
    check_rest(
        &other.rest(&f, "POST", &path, "", &Value::Null),
        404,
        NOT_FOUND,
        "other household rest",
    );
    check_tool(
        &other.tool(&f, "refresh_calendar", &json!({"calendar": id})),
        404,
        NOT_FOUND,
        "other household tool",
    );
    assert_eq!(outbound.requests(), before_requests);
    assert_eq!(feed_job_count(&f).await, before_jobs);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_of_a_normal_calendar_is_refused() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let made = anna.rest(&f, "POST", "/calendars", "", &json!({"name": "Club"}));
    assert_eq!(made.status, 201, "{}", made.text);
    let mut calendars = vec![made.body["id"].as_str().unwrap().to_owned()];
    for item in anna.listed(&f) {
        if item["kind"] != "added" {
            calendars.push(item["id"].as_str().unwrap().to_owned());
        }
    }
    let before_jobs = feed_job_count(&f).await;
    for id in calendars {
        let uuid = Uuid::parse_str(last(&id)).unwrap();
        let path = format!("/calendars/{uuid}/refresh");
        check_rest(
            &anna.rest(&f, "POST", &path, "", &Value::Null),
            400,
            INVALID,
            &id,
        );
        check_tool(
            &anna.tool(&f, "refresh_calendar", &json!({"calendar": id})),
            400,
            INVALID,
            &id,
        );
    }
    assert_eq!(outbound.requests(), 0);
    assert_eq!(feed_job_count(&f).await, before_jobs);
    f.stop().await;
}

async fn admin_run(f: &Fixture, sql: String) {
    use stube_sdk::db::sqlx::{self, AssertSqlSafe};
    let pool = f.admin_pool().await;
    sqlx::query(AssertSqlSafe(sql))
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
}

async fn read_again_once(f: &Fixture, calendar: Uuid) {
    use stube_sdk::db::sqlx;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id,household_id,queue,kind,module,payload,state,max_attempts)
         VALUES ($1,$2,$3,$4,'calendar',$5::jsonb,'pending',1)",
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

#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers the dead read, the recent read and a first read that never ended"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dead_read_is_not_current() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let share = |calendar: &str, who: &Person| {
        let shared = f.rest(
            &anna.callers.0,
            "POST",
            "/api/v1/shares",
            Some(json!({
                "object": calendar,
                "subject": format!("stube:core:account:{}", who.account.uuid()),
                "role": "viewer",
            })),
        );
        assert!(shared.status < 300, "{}", shared.text);
    };
    share(&id, &ben);
    let old = format!(
        "UPDATE m_calendar.subscriptions
         SET refreshed_at=now()-interval '21 days', asked_at=now()-interval '21 days'
         WHERE calendar_id='{calendar}'"
    );
    admin_run(&f, old).await;
    f.admin_sql(&[
        "CREATE OR REPLACE FUNCTION m_calendar.refuse_events() RETURNS trigger
         LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'events refused'; END $$",
        "CREATE TRIGGER refuse_events BEFORE INSERT OR UPDATE OR DELETE
         ON m_calendar.events FOR EACH ROW
         EXECUTE FUNCTION m_calendar.refuse_events()",
    ])
    .await;
    outbound.ok(feed(&school(
        "school-1@example",
        "Moved while broken",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again_once(&f, calendar).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let pool = f.admin_pool().await;
        let dead: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.jobs
             WHERE kind='calendar.feed' AND state='dead' AND payload->>'calendar'=$1",
        )
        .bind(calendar.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        pool.close().await;
        if dead == 1 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the feed job never died"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let stored = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(stored.sub.problem, None, "a problem was stored");
    assert_eq!(stored.listed["state"], "failing", "{}", stored.listed);
    assert_eq!(stored.listed["problem"], "delayed", "{}", stored.listed);
    assert_eq!(tool_sub_item(&f, &anna, &id), stored.listed);
    let viewer = sub_item(&f, &ben, &id)["subscription"].clone();
    assert_eq!(viewer["state"], "failing", "{viewer}");
    assert!(viewer.get("problem").is_none(), "{viewer}");
    assert_eq!(viewer["refreshed_at"], stored.listed["refreshed_at"]);
    assert_eq!(tool_sub_item(&f, &ben, &id), viewer);
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Sports day");

    let recent = format!(
        "UPDATE m_calendar.subscriptions
         SET refreshed_at=now()-interval '2 hours 59 minutes',
             asked_at=now()-interval '2 hours 59 minutes'
         WHERE calendar_id='{calendar}'"
    );
    admin_run(&f, recent).await;
    let recent = sub_item(&f, &anna, &id)["subscription"].clone();
    assert_eq!(recent["state"], "current", "{recent}");
    assert!(recent.get("problem").is_none(), "{recent}");
    let viewer = sub_item(&f, &ben, &id)["subscription"].clone();
    assert_eq!(viewer["state"], "current", "{viewer}");

    let late = format!(
        "UPDATE m_calendar.subscriptions
         SET refreshed_at=now()-interval '3 hours 1 minute',
             asked_at=now()-interval '3 hours 1 minute'
         WHERE calendar_id='{calendar}'"
    );
    admin_run(&f, late).await;
    let late = sub_item(&f, &anna, &id)["subscription"].clone();
    assert_eq!(late["state"], "failing", "{late}");
    assert_eq!(late["problem"], "delayed", "{late}");
    let viewer = sub_item(&f, &ben, &id)["subscription"].clone();
    assert_eq!(viewer["state"], "failing", "{viewer}");
    assert!(viewer.get("problem").is_none(), "{viewer}");

    f.admin_sql(&[
        "DROP TRIGGER refuse_events ON m_calendar.events",
        "DROP FUNCTION m_calendar.refuse_events()",
    ])
    .await;
    let hold = outbound.hold_ok(feed(&school(
        "school-2@example",
        "Second",
        SPORTS,
        SPORTS_END,
        "",
    )));
    let (second_id, second) = start_subscription_job(&f, &anna);
    hold.entered().await;
    share(&second_id, &ben);
    let stale = format!(
        "UPDATE m_calendar.subscriptions
         SET asked_at=now()-interval '4 hours'
         WHERE calendar_id='{second}'"
    );
    admin_run(&f, stale).await;
    let first = sub_item(&f, &anna, &second_id);
    assert_eq!(first["subscription"]["state"], "failing", "{first}");
    assert_eq!(first["subscription"]["problem"], "delayed", "{first}");
    assert_eq!(first["subscription"]["refreshed_at"], Value::Null);
    assert_eq!(tool_sub_item(&f, &anna, &second_id), first["subscription"]);
    let viewer = sub_item(&f, &ben, &second_id)["subscription"].clone();
    assert_eq!(viewer["state"], "failing", "{viewer}");
    assert!(viewer.get("problem").is_none(), "{viewer}");
    assert_eq!(viewer["refreshed_at"], Value::Null);
    assert_eq!(tool_sub_item(&f, &ben, &second_id), viewer);
    hold.release();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let pool = f.admin_pool().await;
        let done: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.jobs WHERE kind='calendar.feed' AND state='succeeded'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        pool.close().await;
        if done >= 2 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the first read never ended"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let read = sub_item(&f, &anna, &second_id);
    assert_eq!(read["subscription"]["state"], "current", "{read}");
    assert!(read["subscription"].get("problem").is_none(), "{read}");
    f.stop().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one scenario checks every table, answer, question, error and log line"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn feed_secret_is_nowhere() {
    let log = Log::start();
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let path_secret = "private-path-6b2f";
    let query_secret = "token-query-9d3e";
    let first_host = "school.example";
    let second_host = "files.example.net";
    let address = format!("https://{first_host}/{path_secret}/feed.ics?{query_secret}=1");
    outbound.response(200, sports_feed(SPORTS, SPORTS_END, ""), second_host);
    let token = web(&f, anna.account);
    let made = subscribe_with(
        &f,
        &token,
        &json!({"address": address, "name": "School"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let calendar = Uuid::parse_str(last(&id)).unwrap();
    wait_feed_jobs(&f, 1).await;
    let mut answers = vec![made.text.clone()];

    let listed = anna.rest(&f, "GET", "/calendars", "", &Value::Null);
    assert_eq!(listed.status, 200, "{}", listed.text);
    answers.push(listed.text.clone());
    let owner_tool = anna.tool(&f, "list_calendars", &json!({}));
    assert_eq!(owner_tool.status, 200, "{}", owner_tool.text);
    answers.push(owner_tool.text.clone());
    let occurrences = household::occurrences(
        &f,
        &anna.callers,
        &[
            ("from", "2027-03-01"),
            ("to", "2027-04-01"),
            ("time_zone", "UTC"),
        ],
    );
    assert_eq!(occurrences.status, 200, "{}", occurrences.text);
    answers.push(occurrences.text.clone());
    let export = anna.rest(
        &f,
        "GET",
        &format!("/calendars/{calendar}/export"),
        "",
        &Value::Null,
    );
    assert_eq!(export.status, 200, "{}", export.text);
    answers.push(export.text.clone());

    let bad = subscribe_with(
        &f,
        &token,
        &json!({
            "address": address,
            "name": "School",
            "unknown": query_secret,
        }),
        &keyed().0,
    );
    assert_eq!(bad.status, 400, "{}", bad.text);
    answers.push(bad.text.clone());

    outbound.fail(EgressError::UpstreamFailed);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let shared = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": id,
            "subject": format!("stube:core:account:{}", ben.account.uuid()),
            "role": "viewer",
        })),
    );
    assert!(shared.status < 300, "{}", shared.text);
    answers.push(shared.text.clone());
    for who in [&anna, &ben] {
        let listed = who.rest(&f, "GET", "/calendars", "", &Value::Null);
        assert_eq!(listed.status, 200, "{}", listed.text);
        answers.push(listed.text.clone());
        let tool = who.tool(&f, "list_calendars", &json!({}));
        assert_eq!(tool.status, 200, "{}", tool.text);
        answers.push(tool.text.clone());
    }
    let viewer_rest = ben.rest(&f, "GET", "/calendars", "", &Value::Null);
    let viewer_tool = ben.tool(&f, "list_calendars", &json!({}));
    for text in [&viewer_rest.text, &viewer_tool.text] {
        assert!(!text.contains(first_host), "{text}");
        assert!(!text.contains(second_host), "{text}");
    }
    let quoted = json!({"address": address}).to_string();
    let key = keyed().0;
    for (who, text, key, status) in [
        (&ben, quoted.as_str(), keyed().0, 403),
        (&anna, &quoted[..quoted.len() - 1], keyed().0, 400),
        (&anna, quoted.as_str(), key.clone(), 200),
        (&anna, quoted.as_str(), key, 200),
    ] {
        let reply = put_address_text(&f, &web(&f, who.account), calendar, text, &key);
        assert_eq!(reply.status, status, "{}", reply.text);
        answers.push(reply.text.clone());
    }
    wait_feed_jobs(&f, 3).await;
    let question = anna.asks(&f, "delete_calendar", &json!({"calendar": id}));
    answers.push(question.text.clone());
    let refused = ben.tool(&f, "refresh_calendar", &json!({"calendar": id}));
    answers.push(refused.text.clone());

    for text in &answers {
        assert!(!text.contains(path_secret), "{text}");
        assert!(!text.contains(query_secret), "{text}");
    }
    assert_nowhere(&f, &[path_secret, query_secret]).await;
    f.stop().await;
    log.holds_none_of(&[path_secret, query_secret, first_host, second_host]);
}

fn share_calendar(
    f: &Fixture,
    owner: &Person,
    calendar: &str,
    subject: &str,
    role: &str,
) -> String {
    let mut body = json!({"object": calendar, "subject": subject, "role": role});
    if subject.starts_with("stube:core:household:") {
        body["audience"] = "members".into();
    }
    let reply = f.rest(&owner.callers.0, "POST", "/api/v1/shares", Some(body));
    assert!(reply.status < 300, "{}", reply.text);
    reply.body["id"].as_str().unwrap().to_owned()
}

async fn export_files(
    f: &Fixture,
    token: &str,
    scope: &str,
) -> std::collections::BTreeMap<String, String> {
    let started = f.rest(
        token,
        "POST",
        "/api/v1/exports",
        Some(json!({"scope": scope})),
    );
    assert_eq!(started.status, 202, "{}", started.text);
    let export = started.body["id"].as_str().unwrap().to_owned();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let status = f.rest(token, "GET", &format!("/api/v1/exports/{export}"), None);
        assert_ne!(status.body["status"], "failed", "{}", status.text);
        if let Some(download) = status.body["download"].as_str() {
            let bytes = f.rest(token, "GET", download, None).bytes;
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            let mut files = std::collections::BTreeMap::new();
            for index in 0..archive.len() {
                let mut file = archive.by_index(index).unwrap();
                let name = file.name().unwrap().to_string();
                let mut text = Vec::new();
                std::io::Read::read_to_end(&mut file, &mut text).unwrap();
                files.insert(name, String::from_utf8_lossy(&text).into_owned());
            }
            return files;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the export never completed: {}",
            status.text
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn household_export(f: &Fixture) -> std::collections::BTreeMap<String, String> {
    role(f, f.account, "owner").await;
    let token = f.token_for(
        f.account,
        "user",
        "core:read core:write core:admin calendar:read calendar:write",
        "/api",
    );
    export_files(f, &token, "household").await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn share_and_its_end_reach_every_surface() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = shown(&f, &anna, &id);
    assert_eq!(before.len(), 1);
    let event = event_uuid(&before[0]);
    let query = [
        ("from", "2027-03-01"),
        ("to", "2027-04-01"),
        ("time_zone", "UTC"),
        ("calendar", id.as_str()),
    ];
    assert_eq!(household::occurrences(&f, &ben.callers, &query).status, 404);
    assert_eq!(caldav_get(&ben, calendar, &event).status, 404);
    assert!(!ben.listed(&f).iter().any(|item| item["id"] == id));

    let share = share_calendar(
        &f,
        &anna,
        &id,
        &format!("stube:core:account:{}", ben.account.uuid()),
        "viewer",
    );
    assert!(ben.listed(&f).iter().any(|item| item["id"] == id));
    let days = household::occurrences(&f, &ben.callers, &query);
    assert_eq!(days.status, 200, "{}", days.text);
    assert_eq!(days.body["items"][0]["title"], "Sports day");
    assert_eq!(ben.text(&f, &event).status, 200);
    let dav = caldav_get(&ben, calendar, &event);
    assert_eq!(dav.status, 200, "{}", dav.text);
    assert!(dav.text.contains("SUMMARY:Sports day"));
    let props = ben.phone.send(
        "PROPFIND",
        &format!("/dav/calendar/{calendar}/"),
        &[("Depth", "1")],
        "",
    );
    assert_eq!(props.status, 207, "{}", props.text);
    assert!(props.text.contains("sports") || props.text.contains(&event));

    outbound.ok(feed(&school(
        "school-1@example",
        "Sports moved",
        "20270323T110000Z",
        "20270323T120000Z",
        "",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let days = household::occurrences(&f, &ben.callers, &query);
    assert_eq!(
        days.body["items"][0]["title"], "Sports moved",
        "{}",
        days.text
    );
    let dav = caldav_get(&ben, calendar, &event);
    assert_eq!(dav.status, 200, "{}", dav.text);
    assert!(dav.text.contains("SUMMARY:Sports moved"));

    let ended = f.rest(
        &anna.callers.0,
        "DELETE",
        &format!("/api/v1/shares/{share}"),
        None,
    );
    assert_eq!(ended.status, 204, "{}", ended.text);
    assert!(!ben.listed(&f).iter().any(|item| item["id"] == id));
    let tool = ben.tool(&f, "list_calendars", &json!({}));
    assert!(
        !tool.structured()["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == id)
    );
    assert_eq!(household::occurrences(&f, &ben.callers, &query).status, 404);
    assert_eq!(ben.text(&f, &event).status, 404);
    assert_eq!(caldav_get(&ben, calendar, &event).status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn viewer_loses_an_event_that_becomes_private() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let initial = feed(&format!(
        "{}{}",
        school("school-1@example", "Sports day", SPORTS, SPORTS_END, ""),
        school("other@example", "Other", SPORTS, SPORTS_END, "")
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &initial).await;
    let share_calendar_subject = format!("stube:core:household:{}", f.home.uuid());
    share_calendar(&f, &anna, &id, &share_calendar_subject, "viewer");
    let days = shown(&f, &ben, &id);
    let sports = days
        .iter()
        .find(|day| day["title"] == "Sports day")
        .expect("sports day");
    let event = event_uuid(sports);
    let query = [
        ("from", "2027-03-01"),
        ("to", "2027-04-01"),
        ("time_zone", "UTC"),
        ("calendar", id.as_str()),
    ];
    finds(&f, &ben, "sports", "Sports day").await;
    assert_eq!(caldav_get(&ben, calendar, &event).status, 200);
    let before_export = household_export(&f).await;
    assert!(
        before_export
            .values()
            .any(|text| text.contains("Sports day")),
        "{before_export:?}"
    );

    outbound.ok(feed(&format!(
        "{}{}",
        school(
            "school-1@example",
            "Sports day",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
        school("other@example", "Other", SPORTS, SPORTS_END, "")
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let days = shown(&f, &ben, &id);
    assert_eq!(days.len(), 1, "{days:?}");
    assert_eq!(days[0]["title"], "Other");
    let tool = household::occurrences(&f, &ben.callers, &query);
    assert_eq!(tool.body["items"].as_array().unwrap().len(), 1);
    assert!(!tool.text.contains("Sports day"));
    assert_eq!(caldav_get(&ben, calendar, &event).status, 404);
    assert!(!search(&f, &ben, "sports").text.contains("Sports day"));
    let after_export = household_export(&f).await;
    assert!(
        !after_export
            .values()
            .any(|text| text.contains("Sports day")),
        "{after_export:?}"
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn viewer_learns_nothing_of_private_events() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let title = "Therapy session";
    let uid = "private-uid-7c41@example";
    let initial = feed(&format!(
        "{}{}",
        school("public@example", "Visible", SPORTS, SPORTS_END, ""),
        school(
            uid,
            title,
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\nDESCRIPTION:secret body\r\n"
        )
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &initial).await;
    let share_calendar_subject = format!("stube:core:household:{}", f.home.uuid());
    share_calendar(&f, &anna, &id, &share_calendar_subject, "viewer");
    let owner = sub_item(&f, &anna, &id);
    assert_eq!(owner["subscription"]["private"], 1, "{owner}");
    let viewer = sub_item(&f, &ben, &id)["subscription"].clone();
    assert_eq!(viewer["state"], "current", "{viewer}");
    for hidden in ["server", "answered_by", "problem", "skipped", "private"] {
        assert!(viewer.get(hidden).is_none(), "{hidden}: {viewer}");
    }
    assert_eq!(tool_sub_item(&f, &ben, &id), viewer);
    assert!(!sub_item(&f, &ben, &id).to_string().contains(title));
    assert!(!sub_item(&f, &ben, &id).to_string().contains(uid));
    let shown_ben = shown(&f, &ben, &id);
    assert_eq!(shown_ben.len(), 1);
    assert_eq!(shown_ben[0]["title"], "Visible");
    assert!(!search(&f, &ben, "therapy").text.contains(title));
    let export = household_export(&f).await;
    for text in export.values() {
        assert!(!text.contains(title), "{text}");
        assert!(!text.contains(uid), "{text}");
        assert!(!text.contains("secret body"), "{text}");
    }
    let all_private = feed(&school(
        uid,
        title,
        SPORTS,
        SPORTS_END,
        "CLASS:PRIVATE\r\nDESCRIPTION:secret body\r\n",
    ));
    outbound.ok(all_private);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let after = sub_item(&f, &ben, &id)["subscription"].clone();
    assert_eq!(after["state"], "current", "{after}");
    assert_ne!(after["refreshed_at"], viewer["refreshed_at"]);
    for hidden in ["server", "answered_by", "problem", "skipped", "private"] {
        assert!(after.get(hidden).is_none(), "{hidden}: {after}");
    }
    assert_eq!(shown(&f, &ben, &id).len(), 0);
    let query = [
        ("from", "2027-03-01"),
        ("to", "2027-04-01"),
        ("time_zone", "UTC"),
        ("calendar", id.as_str()),
    ];
    let none = household::occurrences(&f, &ben.callers, &query);
    assert_eq!(
        none.body["items"].as_array().unwrap().len(),
        0,
        "{}",
        none.text
    );
    let export = household_export(&f).await;
    for text in export.values() {
        assert!(!text.contains(title), "{text}");
        assert!(!text.contains(uid), "{text}");
        assert!(!text.contains("Visible"), "{text}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn share_question_tells_of_later_events_and_not_of_private_ones() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, _) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let person = format!("stube:core:account:{}", ben.account.uuid());
    let home = format!("stube:core:household:{}", f.home.uuid());
    let ask = |subject: &str, role: &str| {
        let mut input = json!({"object": id, "subject": subject, "role": role,
                               "idempotency_key": Uuid::now_v7().to_string()});
        if subject == home {
            input["audience"] = "members".into();
        }
        let asked = f.mcp_call_as(
            &anna.callers.1,
            "core_share",
            &input,
            &json!({"elicitation": {}}),
        );
        let message = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
        assert!(message.is_string(), "{}", asked.text);
        message.as_str().unwrap().to_owned()
    };
    let to_person = ask(&person, "viewer");
    assert!(
        to_person.starts_with("Its 1 event can be seen"),
        "{to_person}"
    );
    assert!(
        to_person.contains("events which the feed adds later are included"),
        "{to_person}"
    );
    assert!(!to_person.contains("private"), "{to_person}");
    let to_person_edit = ask(&person, "editor");
    assert!(
        to_person_edit.starts_with("Its 1 event can be seen,"),
        "{to_person_edit}"
    );
    assert!(!to_person_edit.contains("changed"), "{to_person_edit}");
    let to_home = ask(&home, "editor");
    assert!(to_home.starts_with("Its 1 event can be seen,"), "{to_home}");
    assert!(
        to_home.contains("events which the feed adds later are included"),
        "{to_home}"
    );
    assert!(to_home.contains("by people who join later"), "{to_home}");
    assert!(!to_home.contains("changed"), "{to_home}");
    assert!(!to_home.contains("private"), "{to_home}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ending_a_subscription_leaves_the_rest() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let listed = anna.listed(&f);
    let private = listed
        .iter()
        .find(|item| item["kind"] == "private")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let private_event = Uuid::now_v7();
    let put = anna.rest(
        &f,
        "PUT",
        &format!("/events/{private_event}"),
        "",
        &json!({"calendar": private, "ical": feed(&school("school-1@example", "Mine", SPORTS, SPORTS_END, ""))}),
    );
    assert_eq!(put.status, 200, "{}", put.text);
    let club = anna.rest(&f, "POST", "/calendars", "", &json!({"name": "Club"}));
    assert_eq!(club.status, 201, "{}", club.text);
    let club_id = club.body["id"].as_str().unwrap().to_owned();
    let (club_event, _) = anna.create(&f, &club_id, "Club event");
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(before.events.len(), 1);
    assert_eq!(outbound.requests(), 1);
    let asked = anna.asks(
        &f,
        "delete_calendar",
        &json!({"calendar": id, "idempotency_key": Uuid::now_v7().to_string()}),
    );
    let message = asked.body["result"]["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap();
    assert!(
        message.contains("Stop following")
            && message.contains(
                "Its 1 event goes from Stube, for everyone who sees it. Stube stops reading it. \
                 The calendar it came from stays as it is."
            ),
        "{message}"
    );

    assert_eq!(anna.step(&f, "DELETE", &id).status, 204);
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events, before.events, "deleting removed its events");
    assert_eq!(after.sub.address, before.sub.address);
    assert_eq!(after.sub.answered_by, before.sub.answered_by);
    assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.sub.attempt, None);
    assert_eq!(outbound.requests(), 1);
    assert!(
        anna.text(&f, &private_event.to_string())
            .text
            .contains("Mine")
    );
    assert!(anna.text(&f, &club_event).text.contains("Club event"));
    let deleted = anna.rest(&f, "GET", "/calendars?deleted=true", "", &Value::Null);
    assert_eq!(deleted.status, 200, "{}", deleted.text);
    assert!(deleted.body["items"].to_string().contains("School"));
    assert!(!anna.listed(&f).iter().any(|item| item["id"] == id));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn end_parity() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    let (id_a, cal_a) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    let (id_b, cal_b) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 2).await;
    let same_time = format!(
        "UPDATE m_calendar.subscriptions
         SET refreshed_at=now()-interval '1 hour', asked_at=now()-interval '1 hour'
         WHERE calendar_id IN ('{cal_a}','{cal_b}')"
    );
    admin_run(&f, same_time).await;
    let hold_a = outbound.hold_ok(restored_feed());
    let hold_b = outbound.hold_ok(restored_feed());

    let path_a = format!("/calendars/{cal_a}");
    assert_eq!(
        anna.rest(&f, "DELETE", &path_a, "", &Value::Null).status,
        204
    );
    let input_b = json!({"calendar": id_b});
    let gone_b = anna.confirmed(&f, "delete_calendar", &input_b);
    assert_eq!(
        gone_b.structured(),
        &json!({"deleted": true}),
        "{}",
        gone_b.text
    );
    let deleted = anna.rest(&f, "GET", "/calendars?deleted=true", "", &Value::Null);
    assert_eq!(deleted.status, 200, "{}", deleted.text);
    assert_eq!(deleted.body["items"].as_array().unwrap().len(), 2);
    let deleted_tool = anna.tool(&f, "list_calendars", &json!({"deleted": true}));
    assert_eq!(
        deleted_tool.structured(),
        &deleted.body,
        "{}",
        deleted_tool.text
    );

    let path_restore = format!("{path_a}/restore");
    let restored_a = anna.rest(&f, "POST", &path_restore, "", &Value::Null);
    assert_eq!(restored_a.status, 200, "{}", restored_a.text);
    let restored_b = anna.tool(&f, "restore_calendar", &json!({"calendar": id_b}));
    assert_eq!(restored_b.status, 200, "{}", restored_b.text);
    hold_a.entered().await;
    hold_b.entered().await;
    let look = |calendar: &Value| {
        json!({
            "kind": calendar["kind"], "name": calendar["name"],
            "events": calendar["events"], "can_change": calendar["can_change"],
            "seen_by": calendar["seen_by"], "subscription": calendar["subscription"],
        })
    };
    assert_eq!(look(&restored_a.body), look(restored_b.structured()));
    for answer in [&restored_a.body, restored_b.structured()] {
        assert!(answer["subscription"].get("server").is_none(), "{answer}");
        assert!(
            answer["subscription"].get("answered_by").is_none(),
            "{answer}"
        );
    }
    hold_a.release();
    hold_b.release();
    wait_feed_jobs(&f, 4).await;
    for id in [&id_a, &id_b] {
        let days = shown(&f, &anna, id);
        assert_eq!(days.len(), 1, "{id}: {days:?}");
        assert_eq!(days[0]["title"], "Restored");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_end_answers_once() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let path = format!("/api/calendar/v1/calendars/{calendar}");
    let send = |method: &str, step: &str, key: &str| {
        let headers = [("Idempotency-Key", format!("\"{key}\""))];
        f.rest_with_headers(
            &anna.callers.0,
            method,
            &format!("{path}{step}"),
            &headers,
            None,
        )
    };
    assert_eq!(send("DELETE", "", "delete").status, 204);
    let again = send("DELETE", "", "delete");
    assert_eq!((again.status, again.idempotency_replayed()), (204, true));
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    outbound.ok(feed(&school(
        "school-1@example",
        "Restored",
        SPORTS,
        SPORTS_END,
        "",
    )));
    let back = send("POST", "/restore", "restore");
    assert_eq!(back.status, 200, "{}", back.text);
    wait_feed_jobs(&f, 2).await;
    let again = send("POST", "/restore", "restore");
    assert_eq!((again.status, &again.body), (200, &back.body));
    assert!(again.idempotency_replayed());
    assert_eq!(outbound.requests(), 2);
    assert_eq!(feed_job_count(&f).await, 2);
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(before.sub.attempt, None);
    assert!(after.sub.attempt.is_some());

    let input = json!({"calendar": id, "idempotency_key": "mcp-delete"});
    let gone = anna.confirmed(&f, "delete_calendar", &input);
    assert_eq!(
        gone.structured(),
        &json!({"deleted": true}),
        "{}",
        gone.text
    );
    let twice = anna.confirmed(&f, "delete_calendar", &input);
    assert_eq!(twice.structured(), gone.structured(), "{}", twice.text);
    outbound.ok(feed(&school(
        "school-1@example",
        "Restored again",
        SPORTS,
        SPORTS_END,
        "",
    )));
    let input = json!({"calendar": id, "idempotency_key": "mcp-restore"});
    let back = anna.confirmed(&f, "restore_calendar", &input);
    assert_eq!(back.status, 200, "{}", back.text);
    wait_feed_jobs(&f, 3).await;
    let again = anna.confirmed(&f, "restore_calendar", &input);
    assert_eq!(again.structured(), back.structured(), "{}", again.text);
    assert_eq!(outbound.requests(), 3);
    assert_eq!(feed_job_count(&f).await, 3);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_owner_ends_it() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let carol = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "editor");
    let other = other_household_member(&f).await;
    let path = format!("/calendars/{calendar}");
    let before_jobs = feed_job_count(&f).await;
    for (who, status, problem, label) in [
        (&ben, 403, FORBIDDEN, "editor"),
        (&carol, 404, NOT_FOUND, "stranger"),
        (&other, 404, NOT_FOUND, "other household"),
    ] {
        check_rest(
            &who.rest(&f, "DELETE", &path, "", &Value::Null),
            status,
            problem,
            &format!("{label} rest"),
        );
        check_tool(
            &who.confirmed(&f, "delete_calendar", &json!({"calendar": id})),
            status,
            problem,
            &format!("{label} tool"),
        );
    }
    assert_eq!(outbound.requests(), 1);
    assert_eq!(feed_job_count(&f).await, before_jobs);
    assert_eq!(anna.step(&f, "DELETE", &id).status, 204);
    for (who, label) in [(&ben, "editor"), (&carol, "stranger"), (&other, "other")] {
        check_rest(
            &who.rest(&f, "POST", &format!("{path}/restore"), "", &Value::Null),
            404,
            NOT_FOUND,
            &format!("{label} restore rest"),
        );
        check_tool(
            &who.tool(&f, "restore_calendar", &json!({"calendar": id})),
            404,
            NOT_FOUND,
            &format!("{label} restore tool"),
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restored_subscription_is_read_again() {
    use stube_sdk::db::sqlx;
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "viewer");
    admin_run(
        &f,
        format!(
            "UPDATE m_calendar.subscriptions
             SET refreshed_at=now()-interval '4 days', asked_at=now()-interval '4 days'
             WHERE calendar_id='{calendar}'"
        ),
    )
    .await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let asked_sql = "SELECT asked_at FROM m_calendar.subscriptions
                     WHERE household_id=$1 AND calendar_id=$2";
    let before_asked: OffsetDateTime = {
        let pool = f.admin_pool().await;
        sqlx::query_scalar(asked_sql)
            .bind(f.home)
            .bind(calendar)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert_eq!(anna.step(&f, "DELETE", &id).status, 204);
    let hold = outbound.hold_ok(restored_feed());
    let restored = anna.step(&f, "POST", &id);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(restored.body["name"], "School");
    assert_eq!(restored.body["events"], 1);
    assert_eq!(restored.body["subscription"]["state"], "current");
    assert!(restored.body["subscription"].get("server").is_none());
    assert!(restored.body["subscription"].get("answered_by").is_none());
    assert!(!ben.listed(&f).iter().any(|item| item["id"] == id));
    hold.entered().await;
    hold.release();
    wait_feed_jobs(&f, 2).await;
    assert_eq!(outbound.requests(), 2);
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Restored");
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert!(after.sub.attempt.is_some());
    let after_asked: OffsetDateTime = {
        let pool = f.admin_pool().await;
        sqlx::query_scalar(asked_sql)
            .bind(f.home)
            .bind(calendar)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert!(after_asked > before_asked);
    assert_ne!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.sub.problem, None);
    assert_eq!(after.listed["state"], "current", "{}", after.listed);
    assert_eq!(after.listed["server"], "school.example");
    assert_eq!(outbound.requests(), 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_and_restore_end_a_read_under_way() {
    for (old_fails, before_restore_job) in
        [(false, true), (true, true), (false, false), (true, false)]
    {
        let label = format!("old_fails={old_fails} before_restore_job={before_restore_job}");
        let outbound = Outbound::default();
        let f = feeding(&outbound).await;
        let anna = Person::new(&f, f.new_member().await).await;
        let (id, calendar) =
            subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
        set_answered_by(&f, calendar, "files.example.net").await;
        let before = snapshot(&f, f.home, &anna, &id, calendar).await;
        let old_hold = if old_fails {
            outbound.hold_fail(EgressError::UpstreamFailed)
        } else {
            outbound.hold_ok(feed(&school(
                "school-1@example",
                "Old late",
                SPORTS,
                SPORTS_END,
                "",
            )))
        };
        read_again(&f, calendar).await;
        old_hold.entered().await;
        assert_eq!(anna.step(&f, "DELETE", &id).status, 204);
        let deleted = snapshot(&f, f.home, &anna, &id, calendar).await;
        assert_eq!(deleted.events, before.events, "{label}");
        assert_eq!(deleted.sub.attempt, None, "{label}");
        assert_eq!(deleted.sub.answered_by, before.sub.answered_by, "{label}");
        assert_eq!(deleted.sub.refreshed_at, before.sub.refreshed_at, "{label}");
        if before_restore_job {
            old_hold.release();
            wait_feed_jobs(&f, 2).await;
            assert_eq!(
                snapshot(&f, f.home, &anna, &id, calendar).await,
                deleted,
                "{label}: old read changed a deleted calendar"
            );
            let blockers = block_feed_queue(&f, &anna, &outbound).await;
            outbound.ok(restored_feed());
            assert_eq!(anna.step(&f, "POST", &id).status, 200);
            let held = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(
                held.sub.attempt, None,
                "{label}: restore did not clear attempt before its job began"
            );
            for blocker in blockers {
                blocker.release();
            }
            wait_feed_jobs(&f, 7).await;
            let after = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(after.events.len(), 1, "{label}");
            assert!(after.events[0].4.contains("SUMMARY:Restored"), "{label}");
            assert_eq!(
                after.listed["state"], "current",
                "{label}: {}",
                after.listed
            );
            assert_eq!(after.sub.problem, None, "{label}");
        } else {
            let new_hold = outbound.hold_ok(restored_feed());
            assert_eq!(anna.step(&f, "POST", &id).status, 200);
            new_hold.entered().await;
            let current_attempt = snapshot(&f, f.home, &anna, &id, calendar).await.sub.attempt;
            assert!(current_attempt.is_some(), "{label}");
            old_hold.release();
            wait_feed_jobs(&f, 2).await;
            let both = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(both.events, before.events, "{label}: old read won");
            assert_eq!(both.sub.attempt, current_attempt, "{label}");
            assert_eq!(both.sub.answered_by, before.sub.answered_by, "{label}");
            new_hold.release();
            wait_feed_jobs(&f, 3).await;
            let after = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(after.events.len(), 1, "{label}");
            assert!(after.events[0].4.contains("SUMMARY:Restored"), "{label}");
            assert_eq!(
                after.listed["state"], "current",
                "{label}: {}",
                after.listed
            );
            assert_eq!(after.sub.attempt, current_attempt, "{label}");
            assert_eq!(after.sub.answered_by, None, "{label}");
        }
        f.stop().await;
    }
}

async fn set_address(f: &Fixture, calendar: Uuid, address: &str) {
    use stube_sdk::db::sqlx;
    use stube_sdk::sealer::Sealer as _;
    let ring = stube_db::master_key::open_key_ring(f.db(), &f.data_dir().join("master.key"))
        .await
        .unwrap();
    let vault = stube_db::sealer::PgSealer::new(ring);
    let mut context = [0_u8; 32];
    context[..16].copy_from_slice(f.home.uuid().as_bytes());
    context[16..].copy_from_slice(calendar.as_bytes());
    let sealed = vault
        .seal(
            "stube/calendar/feed-address/v1",
            &context,
            address.as_bytes(),
        )
        .unwrap();
    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_calendar.subscriptions
         SET address=$3,answered_by=NULL,problem=NULL,asked_at=now()
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(f.home)
    .bind(calendar)
    .bind(sealed)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
}

async fn run_added(f: &Fixture) {
    use stube_sdk::db::sqlx;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id,household_id,queue,kind,module,payload,state)
         VALUES ($1,$2,'default','calendar.added','calendar','{}'::jsonb,'pending')",
    )
    .bind(Uuid::now_v7())
    .bind(f.home)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs','default')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    wait_kind_jobs(f, "calendar.added", 1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn taking_over_deletes_the_address() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let initial = feed(&format!(
        "{}{}{}",
        school("school-1@example", "Sports day", SPORTS, SPORTS_END, ""),
        school(
            "private@example",
            "Private",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
        vevent(
            "broken@example",
            "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\u{feff}SUMMARY:Broken\r\n"
        ),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &initial).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "editor");
    set_answered_by(&f, calendar, "files.example.net").await;
    outbound.fail(EgressError::UpstreamFailed);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert!(before.sub.address.is_some());
    assert!(before.sub.answered_by.is_some());
    assert_eq!(before.sub.problem.as_deref(), Some("unreachable"));
    assert_eq!(before.sub.skipped, 1);
    assert_eq!(before.sub.withheld, 1);
    f.leave_home(anna.account).await;
    publish(&f, "account.deleted", anna.account).await;
    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE added AND account_id IS NULL",
        1,
    )
    .await;
    let triggered = snapshot(&f, f.home, &ben, &id, calendar).await;
    assert_eq!(triggered.sub.address, None);
    assert_eq!(triggered.sub.answered_by, None);
    assert_eq!(triggered.sub.problem, None);
    assert_eq!(triggered.sub.skipped, 0);
    assert_eq!(triggered.sub.withheld, 0);
    set_address(&f, calendar, FEED_URL).await;
    set_answered_by(&f, calendar, "files.example.net").await;
    let attempt = Uuid::now_v7();
    admin_run(
        &f,
        format!(
            "UPDATE m_calendar.subscriptions
             SET attempt='{attempt}',problem='unreachable',skipped=1,withheld=1
             WHERE calendar_id='{calendar}'"
        ),
    )
    .await;
    let before_takeover = snapshot(&f, f.home, &ben, &id, calendar).await;
    assert!(before_takeover.sub.address.is_some());
    assert!(before_takeover.sub.answered_by.is_some());
    assert_eq!(before_takeover.sub.problem.as_deref(), Some("unreachable"));
    assert_eq!(before_takeover.sub.skipped, 1);
    assert_eq!(before_takeover.sub.withheld, 1);
    assert_eq!(sub_item(&f, &ben, &id)["can_take_over"], true);
    let taken = ben.rest(
        &f,
        "POST",
        &format!("/calendars/{calendar}/take-over"),
        "",
        &Value::Null,
    );
    assert_eq!(taken.status, 200, "{}", taken.text);
    assert_eq!(taken.body["owner"], subject);
    let after = snapshot(&f, f.home, &ben, &id, calendar).await;
    assert_eq!(after.events, before.events);
    assert_eq!(after.sub.address, None);
    assert_eq!(after.sub.answered_by, None);
    assert_eq!(after.sub.attempt, None);
    assert_eq!(after.sub.problem, None);
    assert_eq!(after.sub.skipped, 0, "the old feed's skipped count stayed");
    assert_eq!(after.sub.withheld, 0, "the old feed's private count stayed");
    let listed = sub_item(&f, &ben, &id);
    assert_eq!(listed["subscription"]["state"], "stopped", "{listed}");
    assert_eq!(listed["subscription"]["skipped"], 0, "{listed}");
    assert_eq!(listed["subscription"]["private"], 0, "{listed}");
    for hidden in ["server", "answered_by", "problem"] {
        assert!(
            listed["subscription"].get(hidden).is_none(),
            "{hidden}: {listed}"
        );
    }
    assert_eq!(tool_sub_item(&f, &ben, &id), listed["subscription"]);
    assert_eq!(outbound.requests(), 2);
    assert_eq!(shown(&f, &ben, &id)[0]["title"], "Sports day");
    f.stop().await;
}

type StrippedSubscription = (
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<String>,
    Option<Uuid>,
    i32,
    i32,
);

#[expect(
    clippy::too_many_lines,
    reason = "a feed with counts and a reason, a switched-off module and a deleted owner are one scenario"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calendar_without_owner_keeps_no_address() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let initial = feed(&format!(
        "{}{}{}",
        school("school-1@example", "Sports day", SPORTS, SPORTS_END, ""),
        school(
            "private@example",
            "Private",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
        vevent(
            "broken@example",
            "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\u{feff}SUMMARY:Broken\r\n"
        ),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &initial).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "viewer");
    set_answered_by(&f, calendar, "files.example.net").await;
    outbound.fail(EgressError::UpstreamFailed);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert!(before.sub.problem.is_some());
    assert_eq!(before.sub.skipped, 1);
    assert_eq!(before.sub.withheld, 1);
    role(&f, f.account, "owner").await;
    let owner = f.token_for(
        f.account,
        "user",
        "core:read core:write core:admin calendar:read calendar:write",
        "/api",
    );
    let off = f.rest(
        &owner,
        "PUT",
        "/api/v1/household/modules/calendar",
        Some(json!({"enabled": false})),
    );
    assert_eq!(off.status, 200, "{}", off.text);
    f.leave_home(anna.account).await;
    publish(&f, "account.deleted", anna.account).await;
    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE added AND account_id IS NULL",
        1,
    )
    .await;
    let jobs = feed_job_count(&f).await;
    let row: StrippedSubscription = {
        use stube_sdk::db::sqlx;
        let pool = f.admin_pool().await;
        let row = sqlx::query_as(
            "SELECT address,answered_by,problem,attempt,skipped,withheld
             FROM m_calendar.subscriptions WHERE household_id=$1 AND calendar_id=$2",
        )
        .bind(f.home)
        .bind(calendar)
        .fetch_one(&pool)
        .await
        .unwrap();
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_calendar.events
             WHERE household_id=$1 AND calendar_id=$2",
        )
        .bind(f.home)
        .bind(calendar)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(events, i64::try_from(before.events.len()).unwrap());
        pool.close().await;
        row
    };
    assert_eq!(row, (None, None, None, None, 0, 0));
    assert_eq!(outbound.requests(), 2);
    assert_eq!(feed_job_count(&f).await, jobs);
    let on = f.rest(
        &owner,
        "PUT",
        "/api/v1/household/modules/calendar",
        Some(json!({"enabled": true})),
    );
    assert_eq!(on.status, 200, "{}", on.text);
    let after = snapshot(&f, f.home, &ben, &id, calendar).await;
    assert_eq!(after.events, before.events);
    assert_eq!(after.sub.address, None);
    assert_eq!(after.sub.answered_by, None);
    assert_eq!(after.sub.attempt, None);
    assert_eq!(after.sub.problem, None);
    assert_eq!(after.sub.skipped, 0);
    assert_eq!(after.sub.withheld, 0);
    assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at);
    let listed = sub_item(&f, &ben, &id);
    assert_eq!(listed["subscription"]["state"], "stopped", "{listed}");
    for hidden in ["server", "answered_by", "problem"] {
        assert!(
            listed["subscription"].get(hidden).is_none(),
            "{hidden}: {listed}"
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_account_leaves_no_address_in_any_household() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = f.new_member().await;
    f.join_other().await;
    enable(&f, f.other).await;
    let accounts = stube_identity::accounts::Accounts::new(f.db().clone());
    accounts
        .add_member(f.other, anna, stube_sdk::Role::Member)
        .await
        .unwrap();
    let scopes = "core:read core:write calendar:read calendar:write";
    let friend = format!("stube:core:account:{}", f.account.uuid());
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    for household in [f.home, f.other] {
        let token = f.web_token_in(household, anna, scopes);
        let body = json!({"address": FEED_URL, "name": "School"});
        let made = subscribe_with(&f, &token, &body, &keyed().0);
        assert_eq!(made.status, 201, "{}", made.text);
        let share = json!({"object": made.body["id"], "subject": friend, "role": "viewer"});
        let shared = f.rest(&token, "POST", "/api/v1/shares", Some(share));
        assert!(shared.status < 300, "{}", shared.text);
    }
    wait_feed_jobs(&f, 2).await;
    let kept = "SELECT count(*) FROM m_calendar.subscriptions WHERE address IS NOT NULL";
    assert_eq!(count(&f, kept).await, 2);

    accounts.delete(anna).await.unwrap();

    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE added AND account_id IS NULL",
        2,
    )
    .await;
    assert_eq!(count(&f, SUBSCRIPTIONS).await, 2);
    assert_eq!(count(&f, kept).await, 0, "an address outlived its owner");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn address_is_gone_after_30_days() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    let (ended_id, ended) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    assert_eq!(anna.step(&f, "DELETE", &ended_id).status, 204);
    outbound.ok(sports_feed(SPORTS, SPORTS_END, ""));
    let (kept_id, kept) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 2).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &kept_id, &subject, "viewer");
    let aged = format!(
        "UPDATE m_calendar.calendars
         SET deleted_at=CASE WHEN id='{ended}' THEN now()-interval '31 days' ELSE deleted_at END
         WHERE id IN ('{ended}','{kept}')"
    );
    admin_run(&f, aged).await;
    f.leave_home(anna.account).await;
    publish(&f, "membership.removed", anna.account).await;
    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE added AND left_at IS NOT NULL",
        2,
    )
    .await;
    admin_run(
        &f,
        "UPDATE m_calendar.calendars SET left_at=now()-interval '31 days' WHERE left_at IS NOT NULL"
            .to_owned(),
    )
    .await;
    let before_purge = snapshot(&f, f.home, &ben, &kept_id, kept).await;
    assert!(
        before_purge.sub.address.is_some(),
        "the kept calendar lost its address while its owner could return"
    );
    run_added(&f).await;
    let pool = f.admin_pool().await;
    let rows: Vec<(Uuid, Option<Uuid>)> = stube_sdk::db::sqlx::query_as(
        "SELECT id,account_id FROM m_calendar.calendars WHERE id IN ($1,$2) ORDER BY id",
    )
    .bind(ended)
    .bind(kept)
    .fetch_all(&pool)
    .await
    .unwrap();
    let left: i64 = stube_sdk::db::sqlx::query_scalar(
        "SELECT count(*) FROM m_calendar.subscriptions WHERE calendar_id=$1",
    )
    .bind(ended)
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    assert_eq!(rows, vec![(kept, None)]);
    assert_eq!(left, 0, "the deleted subscription kept its address");
    let after = snapshot(&f, f.home, &ben, &kept_id, kept).await;
    assert_eq!(after.sub.address, None);
    assert_eq!(after.sub.answered_by, None);
    assert_eq!(after.sub.attempt, None);
    assert_eq!(after.sub.problem, None);
    assert_eq!(after.sub.skipped, 0);
    assert_eq!(after.sub.withheld, 0);
    assert_eq!(after.events, before_purge.events);
    assert_eq!(
        sub_item(&f, &ben, &kept_id)["subscription"]["state"],
        "stopped"
    );
    f.stop().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "both the new address and the deleted owner's clearing are raced by a late read"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn taking_over_ends_a_read_under_way() {
    for old_fails in [false, true] {
        let outbound = Outbound::default();
        let f = feeding(&outbound).await;
        let anna = Person::new(&f, f.new_member().await).await;
        let ben = Person::new(&f, f.new_member().await).await;
        let (id, calendar) =
            subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
        let subject = format!("stube:core:account:{}", ben.account.uuid());
        share_calendar(&f, &anna, &id, &subject, "editor");
        set_answered_by(&f, calendar, "files.example.net").await;
        let old_hold = if old_fails {
            outbound.hold_fail(EgressError::UpstreamFailed)
        } else {
            outbound.hold_ok(feed(&school(
                "school-1@example",
                "Old late",
                SPORTS,
                SPORTS_END,
                "",
            )))
        };
        read_again(&f, calendar).await;
        old_hold.entered().await;
        f.leave_home(anna.account).await;
        publish(&f, "account.deleted", anna.account).await;
        reaches(
            &f,
            "SELECT count(*) FROM m_calendar.calendars WHERE added AND account_id IS NULL",
            1,
        )
        .await;
        let taken = ben.rest(
            &f,
            "POST",
            &format!("/calendars/{calendar}/take-over"),
            "",
            &Value::Null,
        );
        assert_eq!(taken.status, 200, "{}", taken.text);
        set_address(&f, calendar, FEED_URL).await;
        let before = snapshot(&f, f.home, &ben, &id, calendar).await;
        old_hold.release();
        wait_feed_jobs(&f, 2).await;
        let after = snapshot(&f, f.home, &ben, &id, calendar).await;
        assert_eq!(
            after, before,
            "old_fails={old_fails}: a late read changed the calendar"
        );
        assert_eq!(after.events.len(), 1, "old_fails={old_fails}");
        assert!(
            after.events[0].4.contains("SUMMARY:Sports day"),
            "old_fails={old_fails}"
        );
        assert_eq!(after.sub.answered_by, None, "old_fails={old_fails}");
        assert_eq!(after.sub.problem, None, "old_fails={old_fails}");
        f.stop().await;
    }
    for old_fails in [false, true] {
        let outbound = Outbound::default();
        let f = feeding(&outbound).await;
        let anna = Person::new(&f, f.new_member().await).await;
        let ben = Person::new(&f, f.new_member().await).await;
        let (id, calendar) =
            subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
        let subject = format!("stube:core:account:{}", ben.account.uuid());
        share_calendar(&f, &anna, &id, &subject, "viewer");
        set_answered_by(&f, calendar, "files.example.net").await;
        let old_hold = if old_fails {
            outbound.hold_fail(EgressError::UpstreamFailed)
        } else {
            outbound.hold_ok(feed(&school(
                "school-1@example",
                "Old late",
                SPORTS,
                SPORTS_END,
                "",
            )))
        };
        read_again(&f, calendar).await;
        old_hold.entered().await;
        f.leave_home(anna.account).await;
        publish(&f, "account.deleted", anna.account).await;
        reaches(
            &f,
            "SELECT count(*) FROM m_calendar.calendars WHERE added AND account_id IS NULL",
            1,
        )
        .await;
        let before = snapshot(&f, f.home, &ben, &id, calendar).await;
        old_hold.release();
        wait_feed_jobs(&f, 2).await;
        let after = snapshot(&f, f.home, &ben, &id, calendar).await;
        assert_eq!(
            after, before,
            "old_fails={old_fails}: a late read changed the deleted owner's address"
        );
        assert_eq!(after.sub.address, None);
        assert_eq!(after.sub.answered_by, None);
        assert_eq!(after.sub.attempt, None);
        assert_eq!(after.sub.problem, None);
        assert_eq!(after.events.len(), 1);
        assert!(after.events[0].4.contains("SUMMARY:Sports day"));
        assert_eq!(outbound.requests(), 2, "old_fails={old_fails}");
        f.stop().await;
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one scenario checks the owner, another account, household before and after a share and a guest"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn export_has_events_and_no_address() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let path_secret = "export-path-secret-4a9c";
    let query_secret = "export-query-secret-7b2d";
    let address = format!("https://school.example/{path_secret}/feed.ics?{query_secret}=1");
    outbound.response(
        200,
        sports_feed(SPORTS, SPORTS_END, ""),
        "files.example.net",
    );
    let token = web(&f, anna.account);
    let made = subscribe_with(
        &f,
        &token,
        &json!({"address": address, "name": "School"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let calendar = Uuid::parse_str(last(&id)).unwrap();
    wait_feed_jobs(&f, 1).await;
    let refreshed = sub_item(&f, &anna, &id)["subscription"]["refreshed_at"]
        .as_str()
        .unwrap()
        .to_owned();
    let folder = format!("calendar/added/{calendar}");
    let about_path = format!("{folder}/calendar.json");
    let secrets = [
        "school.example",
        "files.example.net",
        path_secret,
        query_secret,
    ];
    let check_no_secrets = |files: &std::collections::BTreeMap<String, String>| {
        for (name, text) in files {
            for secret in secrets {
                assert!(!name.contains(secret), "{name}");
                assert!(!text.contains(secret), "{name}: {text}");
            }
        }
    };
    let check_about = |files: &std::collections::BTreeMap<String, String>| {
        let about: Value =
            serde_json::from_str(files.get(&about_path).expect("calendar.json")).unwrap();
        assert_eq!(about["name"], "School", "{about}");
        assert_eq!(about["subscribed"], true, "{about}");
        assert_eq!(about["refreshed_at"], refreshed, "{about}");
        assert!(about.get("address").is_none(), "{about}");
    };

    let mine = export_files(&f, &anna.callers.0, "account").await;
    check_no_secrets(&mine);
    check_about(&mine);
    assert!(
        mine.iter().any(|(name, text)| {
            name.starts_with(&format!("{folder}/"))
                && name.contains(".ics")
                && text.contains("Sports day")
        }),
        "{mine:?}"
    );

    let theirs = export_files(&f, &ben.callers.0, "account").await;
    check_no_secrets(&theirs);
    assert!(
        !theirs
            .keys()
            .any(|name| name.starts_with(&format!("{folder}/")) || name == &about_path),
        "{theirs:?}"
    );
    assert!(!theirs.values().any(|text| text.contains("Sports day")));

    let before = household_export(&f).await;
    check_no_secrets(&before);
    assert!(
        !before
            .keys()
            .any(|name| name.starts_with(&format!("{folder}/")) || name == &about_path),
        "{before:?}"
    );

    let home = format!("stube:core:household:{}", f.home.uuid());
    share_calendar(&f, &anna, &id, &home, "viewer");
    let after = household_export(&f).await;
    check_no_secrets(&after);
    check_about(&after);
    assert!(
        after.values().any(|text| text.contains("Sports day")),
        "{after:?}"
    );

    outbound.ok(feed(&school(
        "solo@example",
        "Solo event",
        SPORTS,
        SPORTS_END,
        "",
    )));
    let made = subscribe_with(
        &f,
        &token,
        &json!({"address": FEED_URL, "name": "Solo"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let solo = Uuid::parse_str(last(made.body["id"].as_str().unwrap())).unwrap();
    wait_feed_jobs(&f, 2).await;
    let solo_folder = format!("calendar/added/{solo}");
    let solo_about = format!("{solo_folder}/calendar.json");
    set_role(&f, anna.account, "guest").await;
    let guest = export_files(&f, &anna.callers.0, "account").await;
    check_no_secrets(&guest);
    assert!(
        !guest
            .keys()
            .any(|name| name.starts_with(&format!("{folder}/")) || name == &about_path),
        "{guest:?}"
    );
    assert!(
        !guest
            .values()
            .any(|text| { text.contains("\"name\":\"School\"") || text.contains("Sports day") }),
        "{guest:?}"
    );
    assert!(
        guest.values().any(|text| text.contains("Solo event")),
        "{guest:?}"
    );
    let solo_json: Value = serde_json::from_str(&guest[&solo_about]).unwrap();
    assert_eq!(solo_json["name"], "Solo", "{solo_json}");
    assert_eq!(solo_json["subscribed"], true, "{solo_json}");
    assert!(solo_json["refreshed_at"].is_string(), "{solo_json}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn export_of_never_read_subscription_keeps_null_refreshed_at() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let hold = outbound.hold_ok(sports_feed(SPORTS, SPORTS_END, ""));
    let (id, calendar) = start_subscription_job(&f, &anna);
    hold.entered().await;
    let stored = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(stored.sub.refreshed_at, None);
    let files = export_files(&f, &anna.callers.0, "account").await;
    let about_path = format!("calendar/added/{calendar}/calendar.json");
    let about: Value = serde_json::from_str(&files[&about_path]).unwrap();
    assert_eq!(about["name"], "School", "{about}");
    assert_eq!(about["subscribed"], true, "{about}");
    assert!(about.get("refreshed_at").is_some(), "{about}");
    assert_eq!(about["refreshed_at"], Value::Null, "{about}");
    hold.release();
    wait_feed_jobs(&f, 1).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn feed_rests_while_the_owner_is_a_guest() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "viewer");
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(outbound.requests(), 1);

    set_role(&f, anna.account, "guest").await;
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;

    assert_eq!(outbound.requests(), 1, "a guest's feed was requested");
    let after = snapshot(&f, f.home, &ben, &id, calendar).await;
    assert_eq!(after.events, before.events);
    assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.listed["state"], "stopped", "{}", after.listed);
    assert!(after.listed.get("problem").is_none(), "{}", after.listed);
    assert_eq!(tool_sub_item(&f, &ben, &id), after.listed);

    set_role(&f, anna.account, "member").await;
    let hold = outbound.hold_ok(feed(&school(
        "school-1@example",
        "Late",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again(&f, calendar).await;

    hold.entered().await;

    set_role(&f, anna.account, "guest").await;
    hold.release();
    wait_feed_jobs(&f, 3).await;

    assert_eq!(outbound.requests(), 2, "the in-flight request was not new");
    let after_guest = snapshot(&f, f.home, &ben, &id, calendar).await;
    assert_eq!(
        after_guest.events, before.events,
        "result stored after guest"
    );
    assert_eq!(after_guest.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after_guest.sub.problem, None);
    assert_eq!(
        after_guest.listed["state"], "stopped",
        "{}",
        after_guest.listed
    );

    let stale = format!(
        "UPDATE m_calendar.subscriptions
         SET refreshed_at=now()-interval '4 hours', asked_at=now()-interval '4 hours'
         WHERE calendar_id='{calendar}'"
    );
    admin_run(&f, stale).await;

    let old = sub_item(&f, &ben, &id);
    assert_eq!(old["subscription"]["state"], "stopped", "{old}");
    assert!(old["subscription"].get("problem").is_none(), "{old}");
    let stored = snapshot(&f, f.home, &ben, &id, calendar).await;
    assert_eq!(stored.sub.problem, None);
    let written = format!(
        "UPDATE m_calendar.subscriptions
         SET problem='unreachable'
         WHERE calendar_id='{calendar}'"
    );
    admin_run(&f, written).await;
    let viewer = sub_item(&f, &ben, &id);
    assert_eq!(viewer["subscription"]["state"], "stopped", "{viewer}");
    assert!(viewer["subscription"].get("problem").is_none(), "{viewer}");
    let stored = snapshot(&f, f.home, &ben, &id, calendar).await;
    assert_eq!(stored.sub.problem.as_deref(), Some("unreachable"));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn feed_rests_after_the_owner_left() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "viewer");
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let hold = outbound.hold_ok(feed(&school(
        "school-1@example",
        "Late",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again(&f, calendar).await;
    hold.entered().await;
    f.leave_home(anna.account).await;
    publish(&f, "membership.removed", anna.account).await;
    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE added AND left_at IS NOT NULL",
        1,
    )
    .await;
    hold.release();
    wait_feed_jobs(&f, 2).await;
    assert_eq!(outbound.requests(), 2);
    let after = snapshot(&f, f.home, &ben, &id, calendar).await;
    assert_eq!(
        after.events, before.events,
        "result stored after owner left"
    );
    assert_eq!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.sub.problem, None);
    assert_eq!(after.listed["state"], "stopped", "{}", after.listed);
    assert_eq!(tool_sub_item(&f, &ben, &id), after.listed);

    outbound.ok(feed(&school(
        "school-1@example",
        "Moved",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 3).await;
    assert_eq!(outbound.requests(), 2, "a leaver's feed was requested");
    assert_eq!(snapshot(&f, f.home, &ben, &id, calendar).await, after);
    let stale = format!(
        "UPDATE m_calendar.subscriptions
         SET refreshed_at=now()-interval '4 hours', asked_at=now()-interval '4 hours',
             problem='unreachable'
         WHERE calendar_id='{calendar}'"
    );
    admin_run(&f, stale).await;
    let left = sub_item(&f, &ben, &id);
    assert_eq!(left["subscription"]["state"], "stopped", "{left}");
    assert!(left["subscription"].get("problem").is_none(), "{left}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn returning_owner_is_read_again() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "viewer");
    let before = sub_item(&f, &anna, &id);
    f.leave_home(anna.account).await;
    publish(&f, "membership.removed", anna.account).await;
    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE added AND left_at IS NOT NULL",
        1,
    )
    .await;
    assert_eq!(sub_item(&f, &ben, &id)["subscription"]["state"], "stopped");

    outbound.ok(feed(&school(
        "school-1@example",
        "Back",
        SPORTS,
        SPORTS_END,
        "",
    )));
    people::join(&f, anna.account, "member").await;
    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE added AND left_at IS NOT NULL",
        0,
    )
    .await;
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    assert_eq!(outbound.requests(), 2);
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Back");
    assert_eq!(shown(&f, &ben, &id)[0]["title"], "Back");
    let after = sub_item(&f, &anna, &id);
    assert_eq!(after["subscription"]["state"], "current", "{after}");
    assert_ne!(
        after["subscription"]["refreshed_at"],
        before["subscription"]["refreshed_at"]
    );
    assert_eq!(sub_item(&f, &ben, &id)["subscription"]["state"], "current");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switched_off_calendar_reads_nothing() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    role(&f, f.account, "owner").await;
    let owner = f.token_for(
        f.account,
        "user",
        "core:read core:write core:admin calendar:read calendar:write",
        "/api",
    );
    let toggle = |enabled: bool| {
        f.rest(
            &owner,
            "PUT",
            "/api/v1/household/modules/calendar",
            Some(json!({"enabled": enabled})),
        )
    };
    let hold = outbound.hold_ok(feed(&school(
        "school-1@example",
        "Late",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again(&f, calendar).await;
    hold.entered().await;
    let off = toggle(false);
    assert_eq!(off.status, 200, "{}", off.text);
    assert_eq!(off.body["enabled"], false);
    hold.release();
    wait_feed_jobs(&f, 2).await;
    assert_eq!(outbound.requests(), 2);
    let pool = f.admin_pool().await;
    let events: i64 = stube_sdk::db::sqlx::query_scalar(
        "SELECT count(*) FROM m_calendar.events WHERE calendar_id=$1",
    )
    .bind(calendar)
    .fetch_one(&pool)
    .await
    .unwrap();
    let stored: (Option<OffsetDateTime>, Option<String>) = stube_sdk::db::sqlx::query_as(
        "SELECT refreshed_at,problem FROM m_calendar.subscriptions WHERE calendar_id=$1",
    )
    .bind(calendar)
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    assert_eq!(
        events,
        i64::try_from(before.events.len()).unwrap(),
        "result stored after switch off"
    );
    assert_eq!(stored.0, before.sub.refreshed_at);
    assert_eq!(stored.1, None);

    outbound.ok(feed(&school(
        "school-1@example",
        "Back",
        SPORTS,
        SPORTS_END,
        "",
    )));
    read_again(&f, calendar).await;
    let pool = f.admin_pool().await;
    let pending: i64 = stube_sdk::db::sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs
         WHERE kind='calendar.feed' AND state IN ('scheduled','pending')
           AND payload->>'calendar'=$1",
    )
    .bind(calendar.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    assert_eq!(pending, 1);
    assert_eq!(outbound.requests(), 2);
    let on = toggle(true);
    assert_eq!(on.status, 200, "{}", on.text);
    assert_eq!(on.body["enabled"], true);
    wait_feed_jobs(&f, 3).await;
    assert_eq!(outbound.requests(), 3);
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Back");
    assert_eq!(sub_item(&f, &anna, &id)["subscription"]["state"], "current");
    f.stop().await;
}

const NEW_ADDRESS: &str = "https://new.example/feed.ics";

fn address_path(calendar: Uuid) -> String {
    format!("/api/calendar/v1/calendars/{calendar}/address")
}

fn put_address_text(f: &Fixture, token: &str, calendar: Uuid, text: &str, key: &str) -> Reply {
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", key.to_owned()),
    ];
    f.rest_with_headers(token, "PUT", &address_path(calendar), &headers, Some(text))
}

fn put_address_with(f: &Fixture, token: &str, calendar: Uuid, address: &str, key: &str) -> Reply {
    put_address_text(
        f,
        token,
        calendar,
        &json!({"address": address}).to_string(),
        key,
    )
}

fn put_address(f: &Fixture, who: &Person, calendar: Uuid, address: &str) -> Reply {
    let token = web(f, who.account);
    let (key, _) = keyed();
    put_address_with(f, &token, calendar, address, &key)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_address_shows_in_both_lists() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);
    let made = subscribe_with(
        &f,
        &token,
        &json!({"address": "https://old.example/feed.ics", "name": "School"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap();
    let calendar = Uuid::parse_str(last(id)).unwrap();
    let before_asked = asked_at(&f, calendar).await;
    let changed = put_address(&f, &anna, calendar, "webcal://new.example/feed.ics");
    assert_eq!(changed.status, 200, "{}", changed.text);
    assert!(
        asked_at(&f, calendar).await > before_asked,
        "the new address was not asked to be read"
    );
    assert_eq!(changed.body["id"], id);
    assert_eq!(changed.body["name"], "School");
    let subscription = &changed.body["subscription"];
    assert_eq!(subscription["state"], "waiting", "{}", changed.text);
    assert_eq!(subscription["refreshed_at"], Value::Null);
    assert!(subscription.get("server").is_none(), "{}", changed.text);
    assert!(
        subscription.get("answered_by").is_none(),
        "{}",
        changed.text
    );
    assert!(!changed.text.contains("new.example"), "{}", changed.text);
    assert!(!changed.text.contains("feed.ics"), "{}", changed.text);

    for listed in [anna.listed(&f), {
        let tool = anna.tool(&f, "list_calendars", &json!({}));
        assert_eq!(tool.status, 200, "{}", tool.text);
        tool.structured()["items"].as_array().unwrap().clone()
    }] {
        let item = listed.iter().find(|item| item["id"] == id).unwrap();
        assert_eq!(item["subscription"]["state"], "waiting", "{item}");
        assert_eq!(item["subscription"]["server"], "new.example", "{item}");
        assert_eq!(item["subscription"]["refreshed_at"], Value::Null);
        assert!(item["subscription"].get("problem").is_none(), "{item}");
        assert!(item["subscription"].get("answered_by").is_none(), "{item}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_address_keeps_events_and_shares() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "viewer");
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let before_item = sub_item(&f, &anna, &id);
    assert_eq!(before.events.len(), 1);

    outbound.ok_from(sports_feed(SPORTS, SPORTS_END, ""), "new.example");
    let changed = put_address(&f, &anna, calendar, NEW_ADDRESS);
    assert_eq!(changed.status, 200, "{}", changed.text);
    assert_eq!(changed.body["events"], 1);
    assert_eq!(changed.body["name"], before_item["name"]);
    assert_eq!(changed.body["colour"], before_item["colour"]);
    assert!(changed.body["subscription"].get("server").is_none());
    assert!(changed.body["subscription"].get("answered_by").is_none());
    wait_feed_jobs(&f, 2).await;

    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events, before.events, "events changed their IDs");
    assert_ne!(after.sub.address, before.sub.address);
    assert_eq!(after.sub.skipped, before.sub.skipped);
    assert_eq!(after.sub.withheld, before.sub.withheld);
    assert_eq!(after.listed["state"], "current", "{}", after.listed);
    assert_ne!(after.sub.refreshed_at, before.sub.refreshed_at);
    let after_item = sub_item(&f, &anna, &id);
    assert_eq!(after_item["name"], before_item["name"]);
    assert_eq!(after_item["colour"], before_item["colour"]);
    assert_eq!(after_item["subscription"]["server"], "new.example");
    let shared = sub_item(&f, &ben, &id);
    assert_eq!(shared["id"], id);
    assert_eq!(shared["subscription"]["state"], "current", "{shared}");
    assert!(shared["subscription"].get("server").is_none(), "{shared}");
    assert_eq!(shown(&f, &anna, &id).len(), 1);
    assert_eq!(shown(&f, &ben, &id).len(), 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_address_gets_no_request() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    outbound.ok_from(
        feed(&school(
            "school-1@example",
            "From new",
            SPORTS,
            SPORTS_END,
            "",
        )),
        "new.example",
    );
    let changed = put_address(&f, &anna, calendar, NEW_ADDRESS);
    assert_eq!(changed.status, 200, "{}", changed.text);
    wait_feed_jobs(&f, 2).await;
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "From new");
    assert_eq!(
        outbound.urls(),
        vec![FEED_URL.to_owned(), NEW_ADDRESS.to_owned()]
    );

    outbound.ok_from(
        feed(&school("school-1@example", "Again", SPORTS, SPORTS_END, "")),
        "new.example",
    );
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 3).await;
    let urls = outbound.urls();
    assert_eq!(urls.len(), 3, "{urls:?}");
    assert_eq!(urls[2], NEW_ADDRESS);
    assert!(
        urls[1..].iter().all(|url| !url.contains("school.example")),
        "{urls:?}"
    );
    assert_eq!(shown(&f, &anna, &id)[0]["title"], "Again");
    assert_eq!(
        sub_item(&f, &anna, &id)["subscription"]["server"],
        "new.example"
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_address_reads_once() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    assert_eq!(outbound.requests(), 1);
    outbound.ok_from(sports_feed(SPORTS, SPORTS_END, ""), "new.example");
    let token = web(&f, anna.account);
    let (key, _) = keyed();
    let first = put_address_with(&f, &token, calendar, NEW_ADDRESS, &key);
    assert_eq!(first.status, 200, "{}", first.text);
    wait_feed_jobs(&f, 2).await;
    assert_eq!(outbound.requests(), 2);
    let again = put_address_with(&f, &token, calendar, NEW_ADDRESS, &key);
    assert_eq!(again.status, 200, "{}", again.text);
    assert_eq!(again.body, first.body);
    assert_eq!(outbound.requests(), 2);
    assert_eq!(feed_job_count(&f).await, 2);

    assert_eq!(anna.step(&f, "DELETE", &id).status, 204);
    let lost = put_address_with(&f, &token, calendar, NEW_ADDRESS, &key);
    assert_eq!(
        (lost.status, lost.problem()),
        (404, NOT_FOUND),
        "{}",
        lost.text
    );
    assert_eq!(outbound.requests(), 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_owner_sets_an_address() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let carol = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "viewer");
    f.join_other().await;
    enable(&f, f.other).await;
    let scopes = "core:read calendar:read calendar:write";
    let other = f.web_token_in(f.other, f.account, scopes);
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let jobs = feed_job_count(&f).await;
    let requests = outbound.requests();
    let counted = count(&f, "SELECT count(*) FROM m_calendar.subscription_requests").await;
    let secret = "https://secret.example/private-path";
    let malformed = r#"{"address":"https://secret.example/private-path"#.to_owned();
    let tokens = [
        ("viewer", web(&f, ben.account), 403, FORBIDDEN),
        ("stranger", web(&f, carol.account), 404, NOT_FOUND),
        ("other household", other, 404, NOT_FOUND),
    ];
    for (label, token, status, problem) in &tokens {
        let (key, _) = keyed();
        let valid = put_address_with(&f, token, calendar, secret, &key);
        check_rest(&valid, *status, problem, &format!("{label} valid"));
        let bad = put_address_text(&f, token, calendar, &malformed, &keyed().0);
        check_rest(&bad, *status, problem, &format!("{label} malformed"));
        for reply in [&valid, &bad] {
            assert!(!reply.text.contains("secret.example"), "{}", reply.text);
            assert!(!reply.text.contains("private-path"), "{}", reply.text);
        }
    }
    let token = web(&f, anna.account);
    set_role(&f, anna.account, "guest").await;
    let guest = put_address_with(&f, &token, calendar, secret, &keyed().0);
    check_rest(&guest, 403, FORBIDDEN, "owner who is a guest");
    set_role(&f, anna.account, "member").await;
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.sub.address, before.sub.address);
    assert_eq!(outbound.requests(), requests);
    assert_eq!(feed_job_count(&f).await, jobs);
    assert_eq!(
        count(&f, "SELECT count(*) FROM m_calendar.subscription_requests").await,
        counted
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn address_of_a_normal_calendar_is_refused() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let made = anna.rest(&f, "POST", "/calendars", "", &json!({"name": "Club"}));
    assert_eq!(made.status, 201, "{}", made.text);
    let mut calendars = vec![made.body["id"].as_str().unwrap().to_owned()];
    for item in anna.listed(&f) {
        if item["kind"] != "added" {
            calendars.push(item["id"].as_str().unwrap().to_owned());
        }
    }
    let before_jobs = feed_job_count(&f).await;
    let before_requests = outbound.requests();
    for id in calendars {
        let calendar = Uuid::parse_str(last(&id)).unwrap();
        let reply = put_address(&f, &anna, calendar, NEW_ADDRESS);
        check_rest(&reply, 400, INVALID, &id);
        assert!(!reply.text.contains("new.example"), "{}", reply.text);
    }
    assert_eq!(count(&f, SUBSCRIPTIONS).await, 0);
    assert_eq!(outbound.requests(), before_requests);
    assert_eq!(feed_job_count(&f).await, before_jobs);
    assert_eq!(
        count(&f, "SELECT count(*) FROM m_calendar.subscription_requests").await,
        0
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_address_for_a_new_address_is_refused_without_repeating_it() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);
    let made = subscribe_with(
        &f,
        &token,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let calendar = Uuid::parse_str(last(&id)).unwrap();
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let secret = "secret-path-token";
    let long = format!("https://school.example/{}", "a".repeat(2050));
    let wrong = [
        "http://school.example/feed.ics?token=secret-path-token",
        "https://user:secret-path-token@school.example/feed.ics",
        "https://school.example:8443/feed.ics?token=secret-path-token",
        "https://127.0.0.1/feed.ics?token=secret-path-token",
        "https://[::1]/feed.ics?token=secret-path-token",
        long.as_str(),
        "not a url secret-path-token",
    ];
    let jobs = feed_job_count(&f).await;
    for address in wrong {
        let reply = put_address_with(&f, &token, calendar, address, &keyed().0);
        assert_eq!(
            (reply.status, reply.problem()),
            (400, INVALID),
            "{address}: {}",
            reply.text
        );
        assert_eq!(reply.body["errors"][0]["pointer"], "/address");
        assert!(
            !reply.text.contains(secret) && !reply.text.contains("school.example"),
            "{}",
            reply.text
        );
    }
    for (text, wrong_secret) in [
        ("\"https://school.example/strsecret\"", "strsecret"),
        (r#"{"https://school.example/keysecret":1}"#, "keysecret"),
        (r#"{"address": 5}"#, "secret-path-token"),
    ] {
        let reply = put_address_text(&f, &token, calendar, text, &keyed().0);
        assert_eq!(
            (reply.status, reply.problem()),
            (400, INVALID),
            "{}",
            reply.text
        );
        assert_eq!(
            reply.body["errors"][0]["detail"], "Send a JSON object with an address.",
            "{}",
            reply.text
        );
        assert!(
            !reply.text.contains(wrong_secret)
                && !reply.text.contains("school.example")
                && !reply.text.contains("https://"),
            "{}",
            reply.text
        );
    }
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.sub.address, before.sub.address);
    assert_eq!(feed_job_count(&f).await, jobs);
    assert_absent(
        &f,
        &[
            "secret-path-token",
            "strsecret",
            "keysecret",
            "school.example",
        ],
    )
    .await;
    f.stop().await;
}

async fn block_feeds_until(
    f: &Fixture,
    who: &Person,
    outbound: &Outbound,
    feeds: usize,
) -> Vec<Arc<Held>> {
    let mut holds = Vec::new();
    for _ in 0..feeds {
        let hold = outbound.hold_ok(sports_feed(SPORTS, SPORTS_END, ""));
        let _ = start_subscription_job(f, who);
        hold.entered().await;
        holds.push(hold);
    }
    holds
}

#[expect(
    clippy::too_many_lines,
    reason = "old reads ending well or failing before and after the new job are one table"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_address_ends_a_read_under_way() {
    for (old_fails, before_new_job) in [(false, true), (true, true), (false, false), (true, false)]
    {
        let label = format!("old_fails={old_fails} before_new_job={before_new_job}");
        let outbound = Outbound::default();
        let f = feeding(&outbound).await;
        let anna = Person::new(&f, f.new_member().await).await;
        let (id, calendar) =
            subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
        set_answered_by(&f, calendar, "files.example.net").await;
        let before = snapshot(&f, f.home, &anna, &id, calendar).await;
        let old_hold = if old_fails {
            outbound.hold_fail(EgressError::UpstreamFailed)
        } else {
            outbound.hold_ok(feed(&school(
                "school-1@example",
                "Old late",
                SPORTS,
                SPORTS_END,
                "",
            )))
        };
        read_again(&f, calendar).await;
        old_hold.entered().await;
        let new_feed = feed(&school("school-1@example", "New", SPORTS, SPORTS_END, ""));
        let token = web(&f, anna.account);
        if before_new_job {
            let blockers = block_feeds_until(&f, &anna, &outbound, 3).await;
            let new_hold = outbound.hold_ok_from(new_feed, "new.example");
            let changed = put_address_with(&f, &token, calendar, NEW_ADDRESS, &keyed().0);
            assert_eq!(changed.status, 200, "{label}: {}", changed.text);
            assert!(changed.body["subscription"].get("server").is_none());
            assert!(changed.body["subscription"].get("answered_by").is_none());
            let held = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(held.events, before.events, "{label}");
            assert_eq!(held.sub.attempt, None, "{label}");
            assert_eq!(held.sub.answered_by, None, "{label}");
            assert_eq!(held.sub.problem, None, "{label}");
            assert_eq!(held.sub.refreshed_at, before.sub.refreshed_at, "{label}");
            assert_ne!(held.sub.address, before.sub.address, "{label}");
            assert_eq!(held.listed["state"], "current", "{label}: {}", held.listed);
            assert_eq!(pending_jobs_for(&f, calendar).await, 1, "{label}");
            old_hold.release();
            wait_feed_jobs(&f, 2).await;
            let after_old = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(
                after_old.events, held.events,
                "{label}: old read changed events"
            );
            assert_eq!(
                after_old.sub.refreshed_at, held.sub.refreshed_at,
                "{label}: old read changed refreshed_at"
            );
            assert_eq!(after_old.sub.problem, None, "{label}");
            assert_eq!(after_old.sub.answered_by, None, "{label}");
            for blocker in blockers {
                blocker.release();
            }
            new_hold.entered().await;
            new_hold.release();
            wait_feed_jobs(&f, 6).await;
            let after = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(after.events.len(), 1, "{label}");
            assert!(after.events[0].4.contains("SUMMARY:New"), "{label}");
            assert_eq!(after.sub.problem, None, "{label}");
            assert_eq!(after.sub.answered_by, None, "{label}");
            assert_ne!(after.sub.refreshed_at, before.sub.refreshed_at, "{label}");
            assert_eq!(
                after.listed["state"], "current",
                "{label}: {}",
                after.listed
            );
            assert_eq!(after.listed["server"], "new.example", "{label}");
        } else {
            let new_hold = outbound.hold_ok_from(
                feed(&school("school-1@example", "New", SPORTS, SPORTS_END, "")),
                "new.example",
            );
            let changed = put_address_with(&f, &token, calendar, NEW_ADDRESS, &keyed().0);
            assert_eq!(changed.status, 200, "{label}: {}", changed.text);
            assert!(changed.body["subscription"].get("server").is_none());
            assert!(changed.body["subscription"].get("answered_by").is_none());
            new_hold.entered().await;
            let current = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(current.events, before.events, "{label}");
            assert!(current.sub.attempt.is_some(), "{label}");
            assert_eq!(current.sub.answered_by, None, "{label}");
            assert_eq!(current.sub.problem, None, "{label}");
            assert_eq!(current.sub.refreshed_at, before.sub.refreshed_at, "{label}");
            old_hold.release();
            wait_feed_jobs(&f, 2).await;
            let both = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(both.events, before.events, "{label}: old read won");
            assert_eq!(both.sub.attempt, current.sub.attempt, "{label}");
            assert_eq!(both.sub.answered_by, None, "{label}");
            assert_eq!(both.sub.problem, None, "{label}");
            new_hold.release();
            wait_feed_jobs(&f, 3).await;
            let after = snapshot(&f, f.home, &anna, &id, calendar).await;
            assert_eq!(after.events.len(), 1, "{label}");
            assert!(after.events[0].4.contains("SUMMARY:New"), "{label}");
            assert_eq!(after.sub.attempt, current.sub.attempt, "{label}");
            assert_eq!(after.sub.problem, None, "{label}");
            assert_eq!(after.sub.answered_by, None, "{label}");
            assert_eq!(
                after.listed["state"], "current",
                "{label}: {}",
                after.listed
            );
            assert_eq!(after.listed["server"], "new.example", "{label}");
        }
        f.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_address_clears_the_reason_and_the_server() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let initial = feed(&format!(
        "{}{}{}",
        school("school-1@example", "Sports day", SPORTS, SPORTS_END, ""),
        school(
            "private@example",
            "Private",
            SPORTS,
            SPORTS_END,
            "CLASS:PRIVATE\r\n"
        ),
        vevent(
            "broken@example",
            "DTSTART:20270323T090000Z\r\nDTEND:20270323T100000Z\r\n\u{feff}SUMMARY:Broken\r\n"
        ),
    ));
    let (id, calendar) = subscribe_feeding(&f, &anna, &outbound, &initial).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "viewer");
    set_answered_by(&f, calendar, "files.example.net").await;
    outbound.fail(EgressError::UpstreamFailed);
    read_again(&f, calendar).await;
    wait_feed_jobs(&f, 2).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(before.sub.problem.as_deref(), Some("unreachable"));
    assert!(before.sub.answered_by.is_some());
    assert_eq!(before.sub.skipped, 1);
    assert_eq!(before.sub.withheld, 1);
    assert_eq!(before.events.len(), 1);

    let hold = outbound.hold_ok_from(initial.clone(), "new.example");
    let changed = put_address(&f, &anna, calendar, NEW_ADDRESS);
    assert_eq!(changed.status, 200, "{}", changed.text);
    assert_eq!(
        changed.body["subscription"]["state"], "current",
        "{}",
        changed.text
    );
    assert!(changed.body["subscription"].get("server").is_none());
    assert!(changed.body["subscription"].get("answered_by").is_none());
    assert!(changed.body["subscription"].get("problem").is_none());
    hold.entered().await;
    let mid = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(mid.events, before.events);
    assert_ne!(mid.sub.address, before.sub.address);
    assert_eq!(mid.sub.problem, None);
    assert_eq!(mid.sub.answered_by, None);
    assert_eq!(mid.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(mid.sub.skipped, before.sub.skipped);
    assert_eq!(mid.sub.withheld, before.sub.withheld);
    assert_eq!(mid.listed["state"], "current", "{}", mid.listed);
    assert_eq!(mid.listed["server"], "new.example");
    assert!(mid.listed.get("problem").is_none(), "{}", mid.listed);
    assert!(mid.listed.get("answered_by").is_none(), "{}", mid.listed);
    assert_eq!(tool_sub_item(&f, &anna, &id), mid.listed);
    let viewer = sub_item(&f, &ben, &id);
    assert_eq!(viewer["subscription"]["state"], "current", "{viewer}");
    assert!(viewer["subscription"].get("server").is_none(), "{viewer}");
    assert!(viewer["subscription"].get("problem").is_none(), "{viewer}");

    hold.release();
    wait_feed_jobs(&f, 3).await;
    let after = snapshot(&f, f.home, &anna, &id, calendar).await;
    assert_eq!(after.events, before.events);
    assert_eq!(after.sub.problem, None);
    assert_eq!(after.sub.answered_by, None);
    assert_ne!(after.sub.refreshed_at, before.sub.refreshed_at);
    assert_eq!(after.sub.skipped, before.sub.skipped);
    assert_eq!(after.sub.withheld, before.sub.withheld);
    assert_eq!(after.listed["state"], "current", "{}", after.listed);
    assert_eq!(after.listed["server"], "new.example");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_address_after_take_over_ends_stopped() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "editor");
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    f.leave_home(anna.account).await;
    publish(&f, "account.deleted", anna.account).await;
    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE added AND account_id IS NULL",
        1,
    )
    .await;
    let taken = ben.rest(
        &f,
        "POST",
        &format!("/calendars/{calendar}/take-over"),
        "",
        &Value::Null,
    );
    assert_eq!(taken.status, 200, "{}", taken.text);
    assert_eq!(taken.body["subscription"]["state"], "stopped");
    outbound.ok_from(sports_feed(SPORTS, SPORTS_END, ""), "new.example");
    let changed = put_address(&f, &ben, calendar, NEW_ADDRESS);
    assert_eq!(changed.status, 200, "{}", changed.text);
    assert_eq!(changed.body["events"], 1);
    assert_eq!(
        changed.body["subscription"]["state"], "current",
        "{}",
        changed.text
    );
    assert!(changed.body["subscription"].get("server").is_none());
    wait_feed_jobs(&f, 2).await;
    let after = snapshot(&f, f.home, &ben, &id, calendar).await;
    assert_eq!(after.events, before.events);
    assert_eq!(after.listed["state"], "current", "{}", after.listed);
    assert_eq!(after.listed["server"], "new.example");
    assert_eq!(after.sub.problem, None);
    assert_eq!(after.sub.answered_by, None);
    f.stop().await;
}

async fn asked_at(f: &Fixture, calendar: Uuid) -> OffsetDateTime {
    use stube_sdk::db::sqlx;
    let pool = f.admin_pool().await;
    let time: OffsetDateTime = sqlx::query_scalar(
        "SELECT asked_at FROM m_calendar.subscriptions
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(f.home)
    .bind(calendar)
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    time
}

const RATE_LIMITED: &str = "urn:stube:problem:rate-limited";

async fn private_calendar(
    f: &Fixture,
    household: stube_sdk::HouseholdId,
    account: AccountId,
) -> Uuid {
    use stube_sdk::db::sqlx;
    let pool = f.admin_pool().await;
    let id: Uuid = sqlx::query_scalar(
        "SELECT id FROM m_calendar.calendars
         WHERE household_id=$1 AND account_id=$2 AND NOT added",
    )
    .bind(household)
    .bind(account)
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    id
}

async fn request_count(f: &Fixture, household: stube_sdk::HouseholdId, account: AccountId) -> i64 {
    use stube_sdk::db::sqlx;
    let private = private_calendar(f, household, account).await;
    let pool = f.admin_pool().await;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_calendar.subscription_requests
         WHERE household_id=$1 AND private_id=$2",
    )
    .bind(household)
    .bind(private)
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    count
}

async fn oldest_wait(f: &Fixture, household: stube_sdk::HouseholdId, account: AccountId) -> i64 {
    use stube_sdk::db::sqlx;
    let private = private_calendar(f, household, account).await;
    let pool = f.admin_pool().await;
    let wait: Option<i64> = sqlx::query_scalar(
        "SELECT ceil(extract(epoch from (min(asked_at) + interval '60 minutes'
                                          - clock_timestamp())))::bigint
         FROM m_calendar.subscription_requests
         WHERE household_id=$1 AND private_id=$2",
    )
    .bind(household)
    .bind(private)
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    wait.unwrap_or(0)
}

async fn seed_requests(
    f: &Fixture,
    household: stube_sdk::HouseholdId,
    account: AccountId,
    count: usize,
    age_seconds: i32,
) -> Vec<Uuid> {
    use stube_sdk::db::sqlx;
    let private = private_calendar(f, household, account).await;
    let pool = f.admin_pool().await;
    let mut ids = Vec::new();
    for _ in 0..count {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_calendar.subscription_requests
             (household_id,id,private_id,asked_at)
             VALUES ($1,$2,$3,clock_timestamp() - make_interval(secs => $4::double precision))",
        )
        .bind(household)
        .bind(id)
        .bind(private)
        .bind(f64::from(age_seconds))
        .execute(&pool)
        .await
        .unwrap();
        ids.push(id);
    }
    pool.close().await;
    ids
}

fn rest_limited(reply: &Reply, label: &str) -> i64 {
    assert_eq!(
        (reply.status, reply.problem()),
        (429, RATE_LIMITED),
        "{label}: {}",
        reply.text
    );
    assert!(
        reply.headers.contains_key("retry-after"),
        "no Retry-After for {label}: {}",
        reply.text
    );
    let seconds: i64 = reply.headers["retry-after"].parse().unwrap();
    assert!((1..=3600).contains(&seconds), "{label}: {seconds}");
    assert!(
        reply.body["detail"]
            .as_str()
            .unwrap_or_default()
            .contains(&format!("Try again in {seconds} seconds")),
        "{label}: {}",
        reply.text
    );
    seconds
}

fn tool_limited(reply: &Reply, label: &str) -> i64 {
    check_tool(reply, 429, RATE_LIMITED, label);
    let detail = reply.tool_problem()["detail"].as_str().unwrap_or_default();
    assert!(
        detail.contains("Try again in "),
        "{label}: no wait in {detail}"
    );
    let seconds: i64 = detail
        .split("Try again in ")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .and_then(|number| number.parse().ok())
        .unwrap();
    assert!((1..=3600).contains(&seconds), "{label}: {seconds}");
    seconds
}

fn wait_near(wait: i64, expected: i64, label: &str) {
    assert!(
        (wait - expected).abs() <= 3,
        "{label}: wait {wait}, expected about {expected}"
    );
}

const REFRESH_SCOPES: &str = "core:read calendar:read calendar:write";

fn refresh_path(calendar: Uuid) -> String {
    format!("/api/calendar/v1/calendars/{calendar}/refresh")
}

#[expect(
    clippy::too_many_lines,
    reason = "the four requests over several calendars and both surfaces are one table"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn eleventh_request_changes_and_queues_nothing() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);

    let (id_a, cal_a) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    let changed = put_address(&f, &anna, cal_a, "https://a2.example/feed.ics");
    assert_eq!(changed.status, 200, "{}", changed.text);
    wait_feed_jobs(&f, 2).await;
    age_attempt(&f, cal_a).await;
    let refreshed = anna.rest(
        &f,
        "POST",
        &format!("/calendars/{cal_a}/refresh"),
        "",
        &Value::Null,
    );
    assert_eq!(refreshed.status, 202, "{}", refreshed.text);
    wait_feed_jobs(&f, 3).await;

    let (_id_b, cal_b) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 4).await;
    assert_eq!(
        put_address(&f, &anna, cal_b, "https://b2.example/feed.ics").status,
        200
    );
    wait_feed_jobs(&f, 5).await;
    age_attempt(&f, cal_b).await;
    let refreshed = anna.rest(
        &f,
        "POST",
        &format!("/calendars/{cal_b}/refresh"),
        "",
        &Value::Null,
    );
    assert_eq!(refreshed.status, 202, "{}", refreshed.text);
    wait_feed_jobs(&f, 6).await;

    let (id_c, cal_c) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 7).await;
    assert_eq!(
        put_address(&f, &anna, cal_c, "https://c2.example/feed.ics").status,
        200
    );
    wait_feed_jobs(&f, 8).await;
    age_attempt(&f, cal_c).await;
    let refreshed = anna.rest(
        &f,
        "POST",
        &format!("/calendars/{cal_c}/refresh"),
        "",
        &Value::Null,
    );
    assert_eq!(refreshed.status, 202, "{}", refreshed.text);
    wait_feed_jobs(&f, 9).await;
    assert_eq!(anna.step(&f, "DELETE", &id_c).status, 204);
    let restored = anna.step(&f, "POST", &id_c);
    assert_eq!(restored.status, 200, "{}", restored.text);
    wait_feed_jobs(&f, 10).await;
    assert_eq!(anna.step(&f, "DELETE", &id_c).status, 204);

    assert_eq!(request_count(&f, f.home, anna.account).await, 10);
    let before_a = snapshot(&f, f.home, &anna, &id_a, cal_a).await;
    let before_added = count(&f, ADDED).await;
    let jobs = feed_job_count(&f).await;
    assert_eq!(jobs, 10);
    let requests = outbound.requests();
    assert_eq!(requests, 10);

    let extra = subscribe_with(
        &f,
        &token,
        &json!({"address": "https://extra.example/feed.ics", "name": "Extra"}),
        &keyed().0,
    );
    let wait = rest_limited(&extra, "subscribe");
    wait_near(
        wait,
        oldest_wait(&f, f.home, anna.account).await,
        "subscribe",
    );

    let changed = put_address_with(
        &f,
        &token,
        cal_a,
        "https://changed.example/feed.ics",
        &keyed().0,
    );
    let wait = rest_limited(&changed, "new address");
    wait_near(
        wait,
        oldest_wait(&f, f.home, anna.account).await,
        "new address",
    );

    let restored = anna.rest(
        &f,
        "POST",
        &format!("/calendars/{cal_c}/restore"),
        "",
        &Value::Null,
    );
    let wait = rest_limited(&restored, "restore rest");
    wait_near(
        wait,
        oldest_wait(&f, f.home, anna.account).await,
        "restore rest",
    );
    let restored = anna.tool(&f, "restore_calendar", &json!({"calendar": id_c}));
    let wait = tool_limited(&restored, "restore tool");
    wait_near(
        wait,
        oldest_wait(&f, f.home, anna.account).await,
        "restore tool",
    );

    age_attempt(&f, cal_a).await;
    let refreshed = anna.rest(
        &f,
        "POST",
        &format!("/calendars/{cal_a}/refresh"),
        "",
        &Value::Null,
    );
    let wait = rest_limited(&refreshed, "refresh rest");
    wait_near(
        wait,
        oldest_wait(&f, f.home, anna.account).await,
        "refresh rest",
    );
    let refreshed = anna.tool(&f, "refresh_calendar", &json!({"calendar": id_a}));
    let wait = tool_limited(&refreshed, "refresh tool");
    wait_near(
        wait,
        oldest_wait(&f, f.home, anna.account).await,
        "refresh tool",
    );

    assert_eq!(request_count(&f, f.home, anna.account).await, 10);
    assert_eq!(count(&f, ADDED).await, before_added);
    assert_eq!(feed_job_count(&f).await, jobs);
    assert_eq!(outbound.requests(), requests);
    let after_a = snapshot(&f, f.home, &anna, &id_a, cal_a).await;
    assert_eq!(after_a.sub.address, before_a.sub.address);
    assert_eq!(after_a.sub.refreshed_at, before_a.sub.refreshed_at);
    assert_eq!(after_a.sub.attempt, before_a.sub.attempt);
    let deleted = anna.rest(&f, "GET", "/calendars?deleted=true", "", &Value::Null);
    assert!(
        deleted.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == id_c),
        "{}",
        deleted.text
    );
    assert!(!anna.listed(&f).iter().any(|item| item["id"] == id_c));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleting_gives_no_request_back() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let _ = anna.listed(&f);
    let private = private_calendar(&f, f.home, anna.account).await;
    seed_requests(&f, f.home, anna.account, 9, 0).await;
    let token = web(&f, anna.account);
    let made = subscribe_with(
        &f,
        &token,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().to_owned();
    wait_feed_jobs(&f, 1).await;
    assert_eq!(request_count(&f, f.home, anna.account).await, 10);

    let ended = anna.rest(
        &f,
        "DELETE",
        &format!("/calendars/{}", last(&id)),
        "",
        &Value::Null,
    );
    assert_eq!(ended.status, 204, "{}", ended.text);
    assert_eq!(request_count(&f, f.home, anna.account).await, 10);
    let again = subscribe_with(
        &f,
        &token,
        &json!({"address": "https://other.example/feed.ics", "name": "Other"}),
        &keyed().0,
    );
    rest_limited(&again, "after delete");
    assert_eq!(request_count(&f, f.home, anna.account).await, 10);
    let still: i64 = {
        use stube_sdk::db::sqlx;
        let pool = f.admin_pool().await;
        let found: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_calendar.subscription_requests
             WHERE household_id=$1 AND private_id=$2",
        )
        .bind(f.home)
        .bind(private)
        .fetch_one(&pool)
        .await
        .unwrap();
        pool.close().await;
        found
    };
    assert_eq!(still, 10);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn limit_rolls_with_the_oldest_request() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let _ = anna.listed(&f);
    seed_requests(&f, f.home, anna.account, 9, 1800).await;
    let one = seed_requests(&f, f.home, anna.account, 1, 3601).await;
    let two = seed_requests(&f, f.home, anna.account, 1, 7200).await;
    assert_eq!(request_count(&f, f.home, anna.account).await, 11);

    let token = web(&f, anna.account);
    let made = subscribe_with(
        &f,
        &token,
        &json!({"address": "https://school.example/feed.ics", "name": "School"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let calendar = Uuid::parse_str(last(&id)).unwrap();
    wait_feed_jobs(&f, 1).await;
    assert_eq!(request_count(&f, f.home, anna.account).await, 10);
    {
        use stube_sdk::db::sqlx;
        let pool = f.admin_pool().await;
        let remaining: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_calendar.subscription_requests
             WHERE household_id=$1 AND id = ANY($2)",
        )
        .bind(f.home)
        .bind(one.into_iter().chain(two).collect::<Vec<_>>())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(remaining, 0, "rows older than an hour stayed");
    }
    let refused = put_address_with(
        &f,
        &token,
        calendar,
        "https://next.example/feed.ics",
        &keyed().0,
    );
    let wait = rest_limited(&refused, "after the hour rolls");
    let expected = oldest_wait(&f, f.home, anna.account).await;
    wait_near(wait, expected, "after the hour rolls");
    assert!(wait > 1700 && wait < 1900, "wait {wait}");

    let private = private_calendar(&f, f.home, anna.account).await;
    admin_run(
        &f,
        format!(
            "UPDATE m_calendar.subscription_requests
             SET asked_at=now()-interval '61 minutes'
             WHERE private_id='{private}'"
        ),
    )
    .await;
    run_hourly(&f).await;
    wait_kind_jobs(&f, "calendar.feeds", 1).await;
    assert_eq!(request_count(&f, f.home, anna.account).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn limited_request_works_later_with_the_same_key() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let _ = anna.listed(&f);
    let private = private_calendar(&f, f.home, anna.account).await;
    seed_requests(&f, f.home, anna.account, 10, 0).await;
    let token = web(&f, anna.account);
    let (key, _) = keyed();
    let body = json!({"address": "https://school.example/feed.ics", "name": "School"});
    let first = subscribe_with(&f, &token, &body, &key);
    rest_limited(&first, "limited request");
    assert!(!first.idempotency_replayed());
    admin_run(
        &f,
        format!(
            "UPDATE m_calendar.subscription_requests
             SET asked_at=now()-interval '61 minutes'
             WHERE private_id='{private}'"
        ),
    )
    .await;
    let later = subscribe_with(&f, &token, &body, &key);
    assert_eq!(later.status, 201, "{}", later.text);
    assert!(!later.idempotency_replayed());
    assert_eq!(count(&f, ADDED).await, 1);
    assert_eq!(request_count(&f, f.home, anna.account).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_request_counts_once() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);
    let (key, _) = keyed();
    let body = json!({"address": "https://school.example/feed.ics", "name": "School"});
    let made = subscribe_with(&f, &token, &body, &key);
    assert_eq!(made.status, 201, "{}", made.text);
    let again = subscribe_with(&f, &token, &body, &key);
    assert_eq!(again.status, 201, "{}", again.text);
    assert_eq!(again.body, made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let calendar = Uuid::parse_str(last(&id)).unwrap();
    wait_feed_jobs(&f, 1).await;
    assert_eq!(request_count(&f, f.home, anna.account).await, 1);
    assert_eq!(feed_job_count(&f).await, 1);

    let (key, _) = keyed();
    let address = "https://next.example/feed.ics";
    let changed = put_address_with(&f, &token, calendar, address, &key);
    assert_eq!(changed.status, 200, "{}", changed.text);
    let again = put_address_with(&f, &token, calendar, address, &key);
    assert_eq!(again.status, 200, "{}", again.text);
    assert_eq!(again.body, changed.body);
    wait_feed_jobs(&f, 2).await;
    assert_eq!(request_count(&f, f.home, anna.account).await, 2);
    assert_eq!(feed_job_count(&f).await, 2);

    age_attempt(&f, calendar).await;
    let path = refresh_path(calendar);
    let (key, _) = keyed();
    let refreshed = rest_with_key(&f, &anna.callers.0, "POST", &path, &Value::Null, &key);
    assert_eq!(refreshed.status, 202, "{}", refreshed.text);
    wait_feed_jobs(&f, 3).await;
    let again = rest_with_key(&f, &anna.callers.0, "POST", &path, &Value::Null, &key);
    assert_eq!(again.status, 202, "{}", again.text);
    assert_eq!(again.body, refreshed.body);
    assert_eq!(request_count(&f, f.home, anna.account).await, 3);
    assert_eq!(feed_job_count(&f).await, 3);

    assert_eq!(anna.step(&f, "DELETE", &id).status, 204);
    let (key, _) = keyed();
    let restore = format!("/calendars/{calendar}/restore");
    let restored = rest_with_key(
        &f,
        &anna.callers.0,
        "POST",
        &format!("/api/calendar/v1{restore}"),
        &Value::Null,
        &key,
    );
    assert_eq!(restored.status, 200, "{}", restored.text);
    wait_feed_jobs(&f, 4).await;
    let again = rest_with_key(
        &f,
        &anna.callers.0,
        "POST",
        &format!("/api/calendar/v1{restore}"),
        &Value::Null,
        &key,
    );
    assert_eq!(again.status, 200, "{}", again.text);
    assert_eq!(again.body, restored.body);
    assert_eq!(request_count(&f, f.home, anna.account).await, 4);
    assert_eq!(feed_job_count(&f).await, 4);

    age_attempt(&f, calendar).await;
    let mcp_key = Uuid::now_v7().to_string();
    let args = json!({"calendar": id, "idempotency_key": mcp_key});
    let refreshed = f.mcp_call(&anna.callers.1, "calendar_refresh_calendar", &args);
    assert_eq!(refreshed.status, 200, "{}", refreshed.text);
    wait_feed_jobs(&f, 5).await;
    let again = f.mcp_call(&anna.callers.1, "calendar_refresh_calendar", &args);
    assert_eq!(again.status, 200, "{}", again.text);
    assert_eq!(again.structured(), refreshed.structured());
    assert_eq!(request_count(&f, f.home, anna.account).await, 5);
    assert_eq!(feed_job_count(&f).await, 5);
    f.stop().await;
}

async fn hold_reads(
    f: &Fixture,
    outbound: &Outbound,
    calendar: Uuid,
    reads: usize,
) -> Vec<Arc<Held>> {
    let mut holds = Vec::new();
    for _ in 0..reads {
        holds.push(outbound.hold_ok(sports_feed(SPORTS, SPORTS_END, "")));
        read_again(f, calendar).await;
    }
    for hold in &holds {
        hold.entered().await;
    }
    holds
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refused_and_needless_requests_count_nothing() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);
    let (id_a, cal_a) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    let reads = hold_reads(&f, &outbound, cal_a, 4).await;
    let made = subscribe_with(
        &f,
        &token,
        &json!({"address": "https://b.example/feed.ics", "name": "B"}),
        &keyed().0,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id_b = made.body["id"].as_str().unwrap().to_owned();
    let _ = anna.listed(&f);
    seed_requests(&f, f.home, anna.account, 8, 0).await;
    assert_eq!(request_count(&f, f.home, anna.account).await, 10);
    assert_eq!(pending_jobs_for(&f, cal_a).await, 0);
    let calendar_b = Uuid::parse_str(last(&id_b)).unwrap();
    assert_eq!(pending_jobs_for(&f, calendar_b).await, 1);
    let before = snapshot(&f, f.home, &anna, &id_a, cal_a).await;
    let before_added = count(&f, ADDED).await;
    let jobs = feed_job_count(&f).await;
    let requests = outbound.requests();

    let wrong = subscribe_with(
        &f,
        &token,
        &json!({"address": "https://school.example/bad.ics", "name": ""}),
        &keyed().0,
    );
    check_rest(&wrong, 400, INVALID, "wrong subscribe");
    let wrong = put_address_with(&f, &token, cal_a, "", &keyed().0);
    check_rest(&wrong, 400, INVALID, "wrong address");

    let delegated = f.client_token("stube-app", anna.account, "user", REFRESH_SCOPES, "/api");
    let delegated_sub = subscribe_with(
        &f,
        &delegated,
        &json!({"address": "https://school.example/ok.ics", "name": "Delegated"}),
        &keyed().0,
    );
    check_rest(&delegated_sub, 403, FORBIDDEN, "delegated subscribe");
    let delegated_address = put_address_with(
        &f,
        &delegated,
        cal_a,
        "https://school.example/ok.ics",
        &keyed().0,
    );
    check_rest(&delegated_address, 403, FORBIDDEN, "delegated address");

    let waiting = anna.rest(
        &f,
        "POST",
        &format!("/calendars/{calendar_b}/refresh"),
        "",
        &Value::Null,
    );
    assert_eq!(waiting.status, 202, "{}", waiting.text);
    let waiting = anna.tool(&f, "refresh_calendar", &json!({"calendar": id_b}));
    assert_eq!(waiting.status, 200, "{}", waiting.text);
    assert_eq!(pending_jobs_for(&f, calendar_b).await, 1);

    assert_eq!(request_count(&f, f.home, anna.account).await, 10);
    assert_eq!(count(&f, ADDED).await, before_added);
    assert_eq!(feed_job_count(&f).await, jobs);
    assert_eq!(outbound.requests(), requests);
    let after = snapshot(&f, f.home, &anna, &id_a, cal_a).await;
    assert_eq!(after.sub.address, before.sub.address);
    assert_eq!(after.sub.attempted_at, before.sub.attempted_at);
    for hold in reads {
        hold.release();
    }
    wait_feed_jobs(&f, 6).await;
    f.stop().await;
}

async fn put_address_concurrently(
    addr: String,
    token: String,
    calendar: Uuid,
    address: &'static str,
    key: String,
) -> Reply {
    let path = address_path(calendar);
    let text = json!({"address": address}).to_string();
    tokio::task::spawn_blocking(move || {
        let headers = [
            ("Content-Type".to_owned(), "application/json".to_owned()),
            ("Idempotency-Key".to_owned(), key),
            ("Content-Length".to_owned(), text.len().to_string()),
        ];
        parity::request(
            &addr,
            "PUT",
            &path,
            &[("Authorization", format!("Bearer {token}"))]
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .chain(headers)
                .collect::<Vec<_>>(),
            Some(&text),
        )
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restore_without_an_address_counts_nothing() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    admin_run(
        &f,
        format!("UPDATE m_calendar.subscriptions SET address=NULL WHERE calendar_id='{calendar}'"),
    )
    .await;
    seed_requests(&f, f.home, anna.account, 9, 0).await;
    let jobs = feed_job_count(&f).await;
    let path = format!("/calendars/{calendar}");
    let gone = anna.rest(&f, "DELETE", &path, "", &Value::Null);
    assert_eq!(gone.status, 204, "{}", gone.text);

    let back = anna.rest(&f, "POST", &format!("{path}/restore"), "", &Value::Null);

    assert_eq!(back.status, 200, "{}", back.text);
    assert_eq!(sub_item(&f, &anna, &id)["subscription"]["state"], "stopped");
    assert_eq!(request_count(&f, f.home, anna.account).await, 10);
    assert_eq!(feed_job_count(&f).await, jobs);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_requests_at_once_share_the_last_place() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let token = web(&f, anna.account);
    let (id_a, cal_a) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    let (id_b, cal_b) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 2).await;
    let _ = anna.listed(&f);
    seed_requests(&f, f.home, anna.account, 7, 0).await;
    assert_eq!(request_count(&f, f.home, anna.account).await, 9);
    let before_a = snapshot(&f, f.home, &anna, &id_a, cal_a).await;
    let before_b = snapshot(&f, f.home, &anna, &id_b, cal_b).await;
    let jobs = feed_job_count(&f).await;

    let (key_a, _) = keyed();
    let (key_b, _) = keyed();
    let (first, second) = tokio::join!(
        put_address_concurrently(
            f.addr.clone(),
            token.clone(),
            cal_a,
            "https://first.example/feed.ics",
            key_a
        ),
        put_address_concurrently(
            f.addr.clone(),
            token,
            cal_b,
            "https://second.example/feed.ics",
            key_b
        )
    );
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 429], "{}\n{}", first.text, second.text);
    let refused = if first.status == 429 {
        rest_limited(&first, "first refused")
    } else {
        rest_limited(&second, "second refused")
    };
    assert!((1..=3600).contains(&refused));
    wait_feed_jobs(&f, 3).await;
    assert_eq!(request_count(&f, f.home, anna.account).await, 10);
    assert_eq!(feed_job_count(&f).await, jobs + 1);
    assert_eq!(outbound.requests(), 3);
    let after_a = snapshot(&f, f.home, &anna, &id_a, cal_a).await;
    let after_b = snapshot(&f, f.home, &anna, &id_b, cal_b).await;
    assert_eq!(
        after_a.sub.address != before_a.sub.address,
        first.status == 200
    );
    assert_eq!(
        after_b.sub.address != before_b.sub.address,
        second.status == 200
    );
    f.stop().await;
}

async fn run_members(f: &Fixture) {
    use stube_sdk::db::sqlx;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id,household_id,queue,kind,module,payload,state)
         VALUES ($1,$2,'default','calendar.members','calendar','{}'::jsonb,'pending')",
    )
    .bind(Uuid::now_v7())
    .bind(f.home)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs','default')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    wait_kind_jobs(f, "calendar.members", 1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn limit_of_one_person_leaves_others_and_the_hourly_read() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, calendar) = start_subscription_job(&f, &anna);
    wait_feed_jobs(&f, 1).await;
    let _ = anna.listed(&f);
    seed_requests(&f, f.home, anna.account, 9, 0).await;
    assert_eq!(request_count(&f, f.home, anna.account).await, 10);

    let token_b = web(&f, ben.account);
    let ben_made = subscribe_with(
        &f,
        &token_b,
        &json!({"address": "https://ben.example/feed.ics", "name": "Ben"}),
        &keyed().0,
    );
    assert_eq!(ben_made.status, 201, "{}", ben_made.text);
    wait_feed_jobs(&f, 2).await;
    assert_eq!(request_count(&f, f.home, ben.account).await, 1);

    f.join_other().await;
    enable(&f, f.other).await;
    let other_token = f.web_token_in(f.other, f.account, REFRESH_SCOPES);
    let other_made = subscribe_with(
        &f,
        &other_token,
        &json!({"address": "https://other.example/feed.ics", "name": "Other"}),
        &keyed().0,
    );
    assert_eq!(other_made.status, 201, "{}", other_made.text);
    wait_feed_jobs(&f, 3).await;
    assert_eq!(request_count(&f, f.other, f.account).await, 1);

    let still = put_address(&f, &anna, calendar, "https://still.example/feed.ics");
    rest_limited(&still, "anna stays limited");
    assert_eq!(request_count(&f, f.home, anna.account).await, 10);

    run_hourly(&f).await;
    wait_kind_jobs(&f, "calendar.feeds", 1).await;
    {
        use stube_sdk::db::sqlx;
        let pool = f.admin_pool().await;
        let hourly: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.jobs
             WHERE kind='calendar.feed' AND dedup_key=$1",
        )
        .bind(format!("hourly:{calendar}"))
        .fetch_one(&pool)
        .await
        .unwrap();
        pool.close().await;
        assert_eq!(hourly, 1, "the hourly read of a limited person was stopped");
    }
    assert_eq!(request_count(&f, f.home, anna.account).await, 10);

    let private = private_calendar(&f, f.home, anna.account).await;
    f.leave_home(anna.account).await;
    publish(&f, "membership.removed", anna.account).await;
    reaches(
        &f,
        "SELECT count(*) FROM m_calendar.calendars WHERE NOT added AND left_at IS NOT NULL",
        1,
    )
    .await;
    admin_run(
        &f,
        "UPDATE m_calendar.calendars SET left_at=now()-interval '31 days'
         WHERE left_at IS NOT NULL"
            .to_owned(),
    )
    .await;
    run_members(&f).await;
    {
        use stube_sdk::db::sqlx;
        let pool = f.admin_pool().await;
        let left: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_calendar.subscription_requests
             WHERE household_id=$1 AND private_id=$2",
        )
        .bind(f.home)
        .bind(private)
        .fetch_one(&pool)
        .await
        .unwrap();
        let all: i64 = sqlx::query_scalar("SELECT count(*) FROM m_calendar.subscription_requests")
            .fetch_one(&pool)
            .await
            .unwrap();
        pool.close().await;
        assert_eq!(left, 0, "a leaver's requests stayed");
        assert_eq!(all, 2, "others' requests were removed");
    }
    let _ = id;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn who_may_not_refresh_never_learns_the_limit() {
    let outbound = Outbound::default();
    let f = feeding(&outbound).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let carol = Person::new(&f, f.new_member().await).await;
    let (id, calendar) =
        subscribe_feeding(&f, &anna, &outbound, &sports_feed(SPORTS, SPORTS_END, "")).await;
    let subject = format!("stube:core:account:{}", ben.account.uuid());
    share_calendar(&f, &anna, &id, &subject, "viewer");
    let other = other_household_member(&f).await;
    for who in [&ben, &carol, &other] {
        let _ = who.listed(&f);
    }
    seed_requests(&f, f.home, ben.account, 10, 0).await;
    seed_requests(&f, f.home, carol.account, 10, 0).await;
    seed_requests(&f, f.other, other.account, 10, 0).await;
    age_attempt(&f, calendar).await;
    let before = snapshot(&f, f.home, &anna, &id, calendar).await;
    let jobs = feed_job_count(&f).await;
    let requests = outbound.requests();

    check_rest(
        &ben.rest(
            &f,
            "POST",
            &format!("/calendars/{calendar}/refresh"),
            "",
            &Value::Null,
        ),
        403,
        FORBIDDEN,
        "viewer rest",
    );
    check_tool(
        &ben.tool(&f, "refresh_calendar", &json!({"calendar": id})),
        403,
        FORBIDDEN,
        "viewer tool",
    );
    check_rest(
        &carol.rest(
            &f,
            "POST",
            &format!("/calendars/{calendar}/refresh"),
            "",
            &Value::Null,
        ),
        404,
        NOT_FOUND,
        "stranger rest",
    );
    check_tool(
        &carol.tool(&f, "refresh_calendar", &json!({"calendar": id})),
        404,
        NOT_FOUND,
        "stranger tool",
    );
    check_rest(
        &other.rest(
            &f,
            "POST",
            &format!("/calendars/{calendar}/refresh"),
            "",
            &Value::Null,
        ),
        404,
        NOT_FOUND,
        "other household rest",
    );
    check_tool(
        &other.tool(&f, "refresh_calendar", &json!({"calendar": id})),
        404,
        NOT_FOUND,
        "other household tool",
    );
    assert_eq!(outbound.requests(), requests);
    assert_eq!(feed_job_count(&f).await, jobs);
    assert_eq!(snapshot(&f, f.home, &anna, &id, calendar).await, before);
    assert_eq!(request_count(&f, f.home, ben.account).await, 10);
    assert_eq!(request_count(&f, f.home, carol.account).await, 10);
    assert_eq!(request_count(&f, f.other, other.account).await, 10);
    f.stop().await;
}
