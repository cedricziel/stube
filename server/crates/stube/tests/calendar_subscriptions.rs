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
use people::{Person, count, set_role};
use serde_json::{Value, json};
use stube_sdk::AccountId;
use uuid::Uuid;

const SUBSCRIPTIONS: &str = "SELECT count(*) FROM m_calendar.subscriptions";
const ADDED: &str = "SELECT count(*) FROM m_calendar.calendars WHERE added";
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
