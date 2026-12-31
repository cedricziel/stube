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

use household::enabled;
use parity::{Fixture, Reply};
use people::{Person, count, publish, reaches, set_role};
use serde_json::{Value, json};
use stube_sdk::AccountId;
use uuid::Uuid;

const SUBSCRIPTIONS: &str = "SELECT count(*) FROM m_calendar.subscriptions";
const ADDED: &str = "SELECT count(*) FROM m_calendar.calendars WHERE added";
const INVALID: &str = "urn:stube:problem:validation";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const FULL: &str = "urn:stube:problem:insufficient-storage";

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
    let listed = ben
        .listed(&f)
        .into_iter()
        .find(|item| item["id"] == sub_id)
        .unwrap();
    assert_eq!(listed["subscription"]["server"], "school.example");
    assert_eq!(listed["subscription"]["answered_by"], "files.example.net");
    assert_absent(&f, &["school.example", "files.example.net", "feed.ics"]).await;
    f.stop().await;
}
