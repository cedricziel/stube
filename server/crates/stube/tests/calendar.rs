//! Two independent app passwords against a real gateway and household database.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use base64::Engine as _;
use parity::{Fixture, Reply};
use std::sync::Arc;
use stube_identity::{
    clock::SystemClock,
    tokens::app_passwords::{AppPasswords, NewAppPassword},
};
use stube_sdk::{AccountId, db::sqlx};

const COLLECTION: &str = "/dav/calendar/household/";

struct Phone {
    address: String,
    auth: String,
}

impl Phone {
    async fn new(f: &Fixture, account: AccountId) -> Self {
        Self::scoped(f, account, &["calendar:read", "calendar:write"]).await
    }

    async fn scoped(f: &Fixture, account: AccountId, scopes: &[&str]) -> Self {
        let mut tx = f.db().instance_tx().await.unwrap();
        let name: String = sqlx::query_scalar("SELECT username FROM core.accounts WHERE id=$1")
            .bind(account)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let password = AppPasswords::new(f.db().clone(), Arc::new(SystemClock))
            .create(
                account,
                f.home,
                &NewAppPassword {
                    name: "test phone",
                    scopes,
                },
            )
            .await
            .unwrap();
        let encoded = base64::engine::general_purpose::STANDARD
            .encode(format!("{name}:{}", password.value.as_str()));
        Self {
            address: f.addr.clone(),
            auth: format!("Basic {encoded}"),
        }
    }

    fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Reply {
        let mut all = vec![
            ("Authorization".into(), self.auth.clone()),
            ("Content-Length".into(), body.len().to_string()),
        ];
        all.extend(
            headers
                .iter()
                .map(|(k, v)| (String::from(*k), String::from(*v))),
        );
        parity::request(&self.address, method, path, &all, Some(body))
    }
}

async fn enabled() -> Fixture {
    use stube_sdk::{TxScope, TxSource};
    let f = Fixture::with_modules(vec![Box::new(stube_calendar::Calendar::default())]).await;
    let mut tx = stube_db::ModuleTxSource::new(f.db().clone(), "calendar")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "calendar.test"))
        .await
        .unwrap();
    sqlx::query("INSERT INTO core.household_modules(household_id,module_id,enabled,updated_by) VALUES($1,'calendar',true,$2)").bind(f.home).bind(f.account).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    f
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calendar_discovery_requires_bound_member() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let redirect = parity::request(&f.addr, "PROPFIND", "/.well-known/caldav", &[], None);
    assert_eq!(redirect.status, 301);
    assert_eq!(redirect.headers["location"], "/dav/calendar/");
    let home = "/dav/calendar/";
    assert_eq!(
        parity::request(&f.addr, "PROPFIND", home, &[], None).status,
        401
    );
    let root = phone.send("PROPFIND", home, &[("Depth", "1")], "");
    assert_eq!(root.status, 207, "{}", root.text);
    assert!(root.text.contains(COLLECTION));
    assert!(root.text.contains("calendar-home-set"));
    assert!(root.text.contains("current-user-principal"));
    let info = phone.send("PROPFIND", COLLECTION, &[("Depth", "0")], "");
    assert!(info.text.contains("VEVENT"));
    assert!(!info.text.contains("VTODO"));
    let token = f.token("user", "calendar:read calendar:write", "/api", f.home);
    let path = format!("/api/calendar/v1/events/{}", uuid::Uuid::now_v7());
    let put = || {
        f.rest_with_idempotency(
            &token,
            "PUT",
            &path,
            Some(serde_json::json!({"ical":include_str!("../../../../docs/calendar/pickup.ics")})),
            "calendar-retry",
        )
    };
    let created = put();
    assert_eq!(created.status, 200, "{}", created.text);
    assert!(put().idempotency_replayed());
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let denied = phone.send("PROPFIND", home, &[("Depth", "1")], "");
    assert!(matches!(denied.status, 401 | 403));
    assert!(!denied.text.contains(COLLECTION));
    let retry = put();
    assert_eq!(retry.status, 403);
    assert!(!retry.idempotency_replayed());
    f.stop().await;
}

const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");
const QUERY: &str = r#"<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:getetag/><C:calendar-data/></D:prop><C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"/></C:comp-filter></C:filter></C:calendar-query>"#;

fn multiget(path: &str) -> String {
    format!(
        r#"<C:calendar-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:getetag/><C:calendar-data/></D:prop><D:href>{path}</D:href></C:calendar-multiget>"#
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calendar_report_hides_revoked_series() {
    let f = enabled().await;
    let second = f.new_member().await;
    let reader = Phone::new(&f, second).await;
    let id = uuid::Uuid::now_v7();
    let path = format!("{COLLECTION}{id}.ics");
    let token = f.token("user", "calendar:write", "/api", f.home);
    let created = f.rest(
        &token,
        "PUT",
        &format!("/api/calendar/v1/events/{id}"),
        Some(serde_json::json!({"ical":PICKUP})),
    );
    assert_eq!(created.status, 200);
    let tag = &created.headers["etag"];
    let listing = reader.send("PROPFIND", COLLECTION, &[("Depth", "1")], "");
    assert!(listing.text.contains(&path));
    for body in [QUERY, &multiget(&path)] {
        let report = reader.send("REPORT", COLLECTION, &[("Depth", "1")], body);
        assert_eq!(report.status, 207, "{}", report.text);
        assert!(report.text.contains(&path));
        assert!(report.text.contains("Practice pickup"));
    }
    for invalid in [
        multiget("/dav/calendar/other/secret.ics"),
        QUERY.replace("VEVENT", "VTODO"),
        QUERY.replace("VEVENT\"/>", "VEVENT\"><C:time-range/></C:comp-filter>"),
    ] {
        assert_eq!(reader.send("REPORT", COLLECTION, &[], &invalid).status, 400);
    }
    let exported = reader.send("GET", &path, &[], "");
    assert_eq!(exported.text, PICKUP);
    assert_eq!(exported.headers["etag"], *tag);
    assert_eq!(reader.send("HEAD", &path, &[], "").headers["etag"], *tag);
    assert_eq!(
        reader
            .send("GET", &path, &[("If-None-Match", tag)], "")
            .status,
        304
    );
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(second)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for (method, href, body) in [
        ("GET", path.as_str(), ""),
        ("REPORT", COLLECTION, QUERY),
        ("REPORT", COLLECTION, &multiget(&path)),
    ] {
        let denied = reader.send(method, href, &[("If-None-Match", tag)], body);
        assert!(matches!(denied.status, 401 | 403));
        assert!(!denied.headers.contains_key("etag"));
        assert!(!denied.text.contains("Practice pickup"));
    }
    f.stop().await;
}

const MOVED: &str = include_str!("../../../../docs/calendar/pickup-moved.ics");

fn check_shared_listing(f: &Fixture) {
    let list = "/api/calendar/v1/events";
    let token = f.token("user", "core:read calendar:read", "/api", f.home);
    let agent = f.token("agent", "core:read calendar:read", "/mcp", f.home);
    let shared = f.rest(&token, "GET", list, None);
    assert_eq!(shared.status, 200);
    let tool = f.mcp_call(&agent, "calendar_list_events", &serde_json::json!({}));
    assert_eq!(tool.structured(), &shared.body, "{}", tool.text);
    let ids = shared.body["ids"].as_array().unwrap();
    assert_eq!(ids.len(), 1);
    let id = ids[0]
        .as_str()
        .unwrap()
        .strip_prefix("stube:calendar:event:")
        .unwrap();
    assert_eq!(
        f.rest(&token, "GET", &format!("{list}/{id}"), None).body["ical"],
        PICKUP
    );
    let restricted = f.token("user", "core:read calendar:write", "/api", f.home);
    let denied = f.rest(&restricted, "GET", list, None);
    assert_eq!(denied.status, 403);
    assert_eq!(denied.problem(), "urn:stube:problem:forbidden");
    assert!(!denied.text.contains(id));
    let limited = f.token("agent", "core:read", "/mcp", f.home);
    let hidden = f.mcp_call(&limited, "calendar_list_events", &serde_json::json!({}));
    assert_eq!(hidden.status, 403);
    assert_eq!(hidden.problem(), "urn:stube:problem:forbidden");
    assert!(!hidden.text.contains(id));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_put_moves_one_occurrence() {
    let f = enabled().await;
    let a = Phone::new(&f, f.account).await;
    let second = f.new_member().await;
    let b = Phone::new(&f, second).await;
    let path = "/dav/calendar/household/pickup.ics";
    let create = [
        ("If-None-Match", "*"),
        ("Content-Type", "text/calendar; charset=utf-8"),
    ];
    let personal = PICKUP
        .replace("Practice pickup", "Private appointment")
        .replace("pickup@example", "private@example");
    let reader = Phone::scoped(&f, second, &["calendar:read"]).await;
    assert_eq!(reader.send("PUT", path, &create, PICKUP).status, 403);
    let (_, private_event) = personal.split_once("BEGIN:VEVENT").unwrap();
    let mixed = PICKUP.replace("END:VCALENDAR\r\n", &format!("BEGIN:VEVENT{private_event}"));
    assert_eq!(a.send("PUT", path, &create, &mixed).status, 403);
    assert_eq!(b.send("GET", path, &[], "").status, 404);
    let created = a.send("PUT", path, &create, PICKUP);
    assert_eq!(created.status, 201, "{}", created.text);
    assert_eq!(a.send("PUT", path, &create, PICKUP).status, 412);
    check_shared_listing(&f);
    let before = b.send("GET", path, &[], "");
    assert_eq!(before.text, PICKUP);
    assert_eq!(before.headers["etag"], created.headers["etag"]);
    let edit = [
        ("If-Match", before.headers["etag"].as_str()),
        ("Content-Type", "text/calendar"),
    ];
    let writer = Phone::scoped(&f, second, &["calendar:write"]).await;
    let denied = writer.send("PUT", &format!("{COLLECTION}other.ics"), &create, PICKUP);
    assert_eq!(denied.status, 403);
    assert!(!denied.text.contains(path));
    let replacement = a.send("PUT", path, &edit, &personal);
    let duplicate = a.send("PUT", &format!("{COLLECTION}other.ics"), &create, PICKUP);
    for failure in [replacement, duplicate] {
        assert_eq!(failure.status, 403);
        assert!(failure.text.contains("no-uid-conflict"));
        assert!(failure.text.contains(path));
        assert!(!failure.text.contains("Private appointment"));
    }
    assert_eq!(b.send("GET", path, &[], "").text, PICKUP);
    let changed = a.send("PUT", path, &edit, MOVED);
    assert_eq!(changed.status, 204);
    assert_ne!(changed.headers["etag"], before.headers["etag"]);
    assert_eq!(a.send("PUT", path, &edit, MOVED).status, 412);
    assert_eq!(b.send("PUT", path, &edit, PICKUP).status, 412);
    assert_eq!(
        a.send("PUT", path, &[("Content-Type", "text/calendar")], PICKUP)
            .status,
        428
    );
    assert_refreshed(&b, path);
    let export = b.send(
        "GET",
        path,
        &[("If-None-Match", &before.headers["etag"])],
        "",
    );
    assert_eq!(export.text, MOVED);
    assert_eq!(export.headers["etag"], changed.headers["etag"]);
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(second)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let revoked = b.send(
        "PUT",
        path,
        &[
            ("If-Match", &export.headers["etag"]),
            ("Content-Type", "text/calendar"),
        ],
        PICKUP,
    );
    assert!(matches!(revoked.status, 401 | 403));
    assert_eq!(a.send("GET", path, &[], "").text, MOVED);
    f.stop().await;
    let fresh = enabled().await;
    let importer = Phone::new(&fresh, fresh.account).await;
    assert_eq!(
        importer.send("PUT", path, &create, &export.text).status,
        201
    );
    assert_eq!(importer.send("GET", path, &[], "").text, MOVED);
    fresh.stop().await;
}

fn assert_refreshed(phone: &Phone, path: &str) {
    for query in [QUERY, &multiget(path)] {
        let refreshed = phone.send("REPORT", COLLECTION, &[("Depth", "1")], query);
        assert_eq!(refreshed.status, 207);
        assert_eq!(
            refreshed
                .text
                .matches("RECURRENCE-ID;TZID=Europe/Berlin:20270328T090000")
                .count(),
            1
        );
        assert!(
            refreshed
                .text
                .contains("DTSTART;TZID=Europe/Berlin:20270328T110000")
        );
        assert!(!refreshed.text.contains("Private appointment"));
    }
}

const ONE_OFF: &str = include_str!("../../../../docs/calendar/samples/one-off.ics");
const CREATE: [(&str, &str); 2] = [("If-None-Match", "*"), ("Content-Type", "text/calendar")];

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_saves_a_one_off_event() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let second = f.new_member().await;
    let other = Phone::new(&f, second).await;
    let path = format!("{COLLECTION}one-off.ics");
    assert_eq!(phone.send("PUT", &path, &CREATE, ONE_OFF).status, 201);
    let read = other.send("GET", &path, &[], "");
    assert_eq!(read.text, ONE_OFF);
    let token = f.token(
        "user",
        "core:read calendar:read calendar:write",
        "/api",
        f.home,
    );
    let agent = f.token(
        "agent",
        "core:read calendar:read calendar:write",
        "/mcp",
        f.home,
    );
    let listed = f.rest(&token, "GET", "/api/calendar/v1/events", None);
    let id = listed.body["ids"][0].as_str().unwrap();
    let event = format!("/api/calendar/v1/events/{}", id.rsplit(':').next().unwrap());
    let shown = f.rest(&token, "GET", &event, None);
    assert_eq!(shown.body["ical"], ONE_OFF);
    let tool = f.mcp_call(&agent, "calendar_get_event", &serde_json::json!({"id":id}));
    assert_eq!(tool.structured(), &shown.body, "{}", tool.text);

    let edit = [CREATE[1], ("If-Match", read.headers["etag"].as_str())];
    let task = ONE_OFF.replace("VEVENT", "VTODO");
    let invitation = ONE_OFF.replace("VERSION:2.0", "VERSION:2.0\r\nMETHOD:REQUEST");
    for refused in [task, invitation] {
        let phone = phone.send("PUT", &path, &edit, &refused);
        assert_eq!(phone.status, 403);
        assert!(phone.text.contains("valid-calendar-object-resource"));
        let input = serde_json::json!({"ical":refused});
        let rest = f.rest(&token, "PUT", &event, Some(input.clone()));
        assert_eq!(rest.status, 400);
        assert_eq!(rest.problem(), "urn:stube:problem:validation");
        let mut input = input;
        input["id"] = id.into();
        input["idempotency_key"] = "refused".into();
        let tool = f.mcp_call(&agent, "calendar_put_event", &input);
        assert!(
            tool.text.contains("urn:stube:problem:validation") && !tool.text.contains("pointer"),
            "{}",
            tool.text
        );
    }
    assert_eq!(other.send("GET", &path, &[], "").text, ONE_OFF);
    f.stop().await;
}

async fn demote(f: &Fixture, account: AccountId) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_cannot_save_any_event() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let token = f.token(
        "user",
        "core:read calendar:read calendar:write",
        "/api",
        f.home,
    );
    let agent = f.token(
        "agent",
        "core:read calendar:read calendar:write",
        "/mcp",
        f.home,
    );
    demote(&f, f.account).await;
    let id = uuid::Uuid::now_v7();
    // An unreadable event gets the same answer: access is decided first.
    for source in [ONE_OFF, "unreadable"] {
        let saved = phone.send("PUT", &format!("{COLLECTION}one-off.ics"), &CREATE, source);
        assert!(matches!(saved.status, 401 | 403), "{}", saved.text);
        assert!(!saved.text.contains("valid-calendar-object-resource"));
        let input = serde_json::json!({"ical":source});
        let rest = f.rest(
            &token,
            "PUT",
            &format!("/api/calendar/v1/events/{id}"),
            Some(input),
        );
        assert_eq!(rest.status, 403);
        assert_eq!(rest.problem(), "urn:stube:problem:forbidden");
        let input = serde_json::json!({"id":format!("stube:calendar:event:{id}"),"ical":source,"idempotency_key":"refused"});
        let tool = f.mcp_call(&agent, "calendar_put_event", &input);
        // The host asks before a guest writes at all; the module itself refuses too.
        assert!(tool.text.contains("\"status\":403"), "{}", tool.text);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_deletes_with_the_current_etag() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let second = f.new_member().await;
    let other = Phone::new(&f, second).await;
    let path = format!("{COLLECTION}one-off.ics");
    let options = phone.send("OPTIONS", COLLECTION, &[], "");
    assert!(options.headers["allow"].contains("DELETE"));
    assert_eq!(phone.send("PUT", &path, &CREATE, ONE_OFF).status, 201);
    let tag = &other.send("GET", &path, &[], "").headers["etag"];
    let gone = other.send("DELETE", &path, &[("If-Match", tag)], "");
    assert_eq!(gone.status, 204, "{}", gone.text);
    assert_eq!(phone.send("GET", &path, &[], "").status, 404);
    let listing = phone.send("PROPFIND", COLLECTION, &[("Depth", "1")], "");
    assert!(!listing.text.contains(&path));
    let again = other.send("DELETE", &path, &[("If-Match", tag)], "");
    assert_eq!(again.status, 404);
    // The UID and the name are free again.
    assert_eq!(phone.send("PUT", &path, &CREATE, ONE_OFF).status, 201);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stale_or_denied_delete_keeps_the_event() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let second = f.new_member().await;
    let reader = Phone::scoped(&f, second, &["calendar:read"]).await;
    let guest = Phone::new(&f, second).await;
    let path = format!("{COLLECTION}pickup.ics");
    let old = phone.send("PUT", &path, &CREATE, PICKUP).headers["etag"].clone();
    let edit = [CREATE[1], ("If-Match", old.as_str())];
    let new = phone.send("PUT", &path, &edit, MOVED).headers["etag"].clone();
    let current = [("If-Match", new.as_str())];
    for (who, target, condition, status) in [
        (
            &phone,
            path.as_str(),
            &[("If-Match", old.as_str())][..],
            412,
        ),
        (&phone, &path, &[], 428),
        (&phone, &path, &[("If-Match", "*")], 428),
        (&phone, COLLECTION, &current, 403),
        (&reader, &path, &current, 403),
    ] {
        let refused = who.send("DELETE", target, condition, "");
        assert_eq!(refused.status, status, "{target} {condition:?}");
    }
    demote(&f, second).await;
    let refused = guest.send("DELETE", &path, &current, "");
    assert!(matches!(refused.status, 401 | 403));
    assert_eq!(phone.send("GET", &path, &[], "").text, MOVED);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn writing_phone_cannot_tell_a_missing_event_from_a_stale_etag() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let writer = Phone::scoped(&f, f.account, &["calendar:write"]).await;
    let path = format!("{COLLECTION}pickup.ics");
    let missing = format!("{COLLECTION}missing.ics");
    let tag = phone.send("PUT", &path, &CREATE, PICKUP).headers["etag"].clone();
    let stale = format!("\"{}\"", uuid::Uuid::now_v7());
    let edit = [CREATE[1], ("If-Match", stale.as_str())];
    for (method, body) in [("DELETE", ""), ("PUT", PICKUP), ("PUT", "no calendar")] {
        let [here, nowhere] = [&path, &missing].map(|path| writer.send(method, path, &edit, body));
        assert_eq!(here.status, 412, "{method}");
        assert_eq!((nowhere.status, nowhere.text), (here.status, here.text));
    }
    // Someone who may read is told which of the two it was.
    assert_eq!(phone.send("DELETE", &missing, &edit, "").status, 404);
    assert_eq!(phone.send("GET", &path, &[], "").text, PICKUP);
    let gone = writer.send("DELETE", &path, &[("If-Match", &tag)], "");
    assert_eq!(gone.status, 204, "{}", gone.text);
    assert_eq!(phone.send("GET", &path, &[], "").status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn writer_cannot_tell_a_missing_event_from_a_stale_revision() {
    let f = enabled().await;
    let token = f.token("user", "core:read calendar:write", "/api", f.home);
    let agent = f.token("agent", "core:read calendar:write", "/mcp", f.home);
    let ids = [uuid::Uuid::now_v7(), uuid::Uuid::now_v7()];
    let path = |id| format!("/api/calendar/v1/events/{id}");
    let input = serde_json::json!({"ical":ONE_OFF});
    let tag = f.rest(&token, "PUT", &path(ids[0]), Some(input)).headers["etag"].clone();
    let stale = format!("\"{}\"", uuid::Uuid::now_v7());
    let delete = |id, tag: &str| {
        let headers = [
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("If-Match".to_owned(), tag.to_owned()),
        ];
        parity::request(&f.addr, "DELETE", &path(id), &headers, None)
    };
    let [here, nowhere] = ids.map(|id| delete(id, &stale));
    assert_eq!(here.status, 412);
    assert_eq!((nowhere.status, nowhere.text), (here.status, here.text));
    let [here, nowhere] = ids.map(|id| {
        let id = format!("stube:calendar:event:{id}");
        let key = uuid::Uuid::now_v7();
        let args = serde_json::json!({"id":id,"if_match":stale,"idempotency_key":key});
        f.mcp_call(&agent, "calendar_delete_event", &args)
    });
    assert!(here.text.contains("precondition-failed"), "{}", here.text);
    assert_eq!(nowhere.text, here.text);
    assert_eq!(delete(ids[0], &tag).status, 204);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_delete_answers_once() {
    let f = enabled().await;
    let token = f.token(
        "user",
        "core:read calendar:read calendar:write",
        "/api",
        f.home,
    );
    let path = format!("/api/calendar/v1/events/{}", uuid::Uuid::now_v7());
    let input = serde_json::json!({"ical":ONE_OFF});
    let tag = f.rest(&token, "PUT", &path, Some(input)).headers["etag"].clone();
    let delete = |tag: Option<&str>, key: Option<&str>| {
        let mut headers = vec![("Authorization".to_owned(), format!("Bearer {token}"))];
        headers.extend(tag.map(|tag| ("If-Match".to_owned(), tag.to_owned())));
        headers.extend(key.map(|key| ("Idempotency-Key".to_owned(), format!("\"{key}\""))));
        parity::request(&f.addr, "DELETE", &path, &headers, None)
    };
    let missing = delete(None, None);
    assert_eq!(missing.status, 400);
    assert_eq!(missing.problem(), "urn:stube:problem:validation");
    let first = delete(Some(&tag), Some("delete-once"));
    assert_eq!(first.status, 204, "{}", first.text);
    let again = delete(Some(&tag), Some("delete-once"));
    assert_eq!(again.status, 204);
    assert!(again.idempotency_replayed());
    let unkeyed = delete(Some(&tag), None);
    assert_eq!(unkeyed.status, 404);
    assert_eq!(unkeyed.problem(), "urn:stube:problem:not-found");
    demote(&f, f.account).await;
    let denied = delete(Some(&tag), Some("delete-once"));
    assert_eq!(denied.status, 403);
    assert!(!denied.idempotency_replayed());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_event_parity() {
    let f = enabled().await;
    let token = f.token(
        "user",
        "core:read calendar:read calendar:write",
        "/api",
        f.home,
    );
    let agent = f.token(
        "agent",
        "core:read calendar:read calendar:write",
        "/mcp",
        f.home,
    );
    let read_only = f.token("agent", "core:read calendar:read", "/mcp", f.home);
    let id = uuid::Uuid::now_v7();
    let path = format!("/api/calendar/v1/events/{id}");
    let input = serde_json::json!({"ical":ONE_OFF});
    let tag = f.rest(&token, "PUT", &path, Some(input)).headers["etag"].clone();
    let stale = format!("\"{}\"", uuid::Uuid::now_v7());
    let call = |who: &str, tag: &str, key: &str| {
        let id = format!("stube:calendar:event:{id}");
        let args = serde_json::json!({"id":id,"if_match":tag,"idempotency_key":key});
        f.mcp_call(who, "calendar_delete_event", &args)
    };
    assert_eq!(call(&read_only, &tag, "scope").status, 403);
    let refused = call(&agent, &stale, "stale");
    assert!(
        refused
            .text
            .contains("urn:stube:problem:precondition-failed"),
        "{}",
        refused.text
    );
    let headers = [
        ("Authorization".to_owned(), format!("Bearer {token}")),
        ("If-Match".to_owned(), stale),
    ];
    let refused = parity::request(&f.addr, "DELETE", &path, &headers, None);
    assert_eq!(refused.status, 412);
    assert_eq!(f.rest(&token, "GET", &path, None).status, 200);
    let gone = call(&agent, &tag, "once");
    assert_eq!(gone.structured()["deleted"], true, "{}", gone.text);
    assert_eq!(call(&agent, &tag, "once").structured()["deleted"], true);
    assert!(
        call(&agent, &tag, "twice")
            .text
            .contains("urn:stube:problem:not-found")
    );
    assert_eq!(f.rest(&token, "GET", &path, None).status, 404);
    demote(&f, f.account).await;
    let denied = call(&agent, &tag, "once");
    assert!(denied.text.contains("\"status\":403"), "{}", denied.text);
    f.stop().await;
}
