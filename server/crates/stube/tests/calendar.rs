//! Two independent app passwords against a real gateway and household database.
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
#[path = "common/phone.rs"]
mod phone;

use household::{MARCH, callers, demote, enable, enabled, occurrences, shared_id};
use parity::Fixture;
use phone::Phone;
use stube_sdk::db::sqlx;

const COLLECTION: &str = "/dav/calendar/household/";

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
    let calendar = shared_id(&f);
    let put = || {
        f.rest_with_idempotency(
            &token,
            "PUT",
            &path,
            Some(serde_json::json!({"calendar":calendar,"ical":PICKUP})),
            "calendar-retry",
        )
    };
    let created = put();
    assert_eq!(created.status, 200, "{}", created.text);
    assert!(put().idempotency_replayed());
    demote(&f, f.account).await;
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
        Some(serde_json::json!({"calendar":shared_id(&f),"ical":PICKUP})),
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
    let same = a.send("PUT", path, &[("Content-Type", "text/calendar")], MOVED);
    assert_eq!(same.status, 204, "{}", same.text);
    assert_eq!(same.headers["etag"], changed.headers["etag"]);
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
        let input = serde_json::json!({"calendar":shared_id(&f),"ical":refused});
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
async fn retried_delete_answers_once() {
    let f = enabled().await;
    let token = f.token(
        "user",
        "core:read calendar:read calendar:write",
        "/api",
        f.home,
    );
    let path = format!("/api/calendar/v1/events/{}", uuid::Uuid::now_v7());
    let input = serde_json::json!({"calendar":shared_id(&f),"ical":ONE_OFF});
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
    let input = serde_json::json!({"calendar":shared_id(&f),"ical":ONE_OFF});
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

fn sample(name: &str) -> String {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/calendar/samples"
    );
    std::fs::read_to_string(format!("{folder}/{name}.ics")).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn occurrences_parity() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let callers = callers(&f);
    for name in ["moved-across", "all-day", "weekly-changed"] {
        let saved = phone.send(
            "PUT",
            &format!("{COLLECTION}{name}.ics"),
            &CREATE,
            &sample(name),
        );
        assert_eq!(saved.status, 201);
    }
    let pickup = phone.send("PUT", &format!("{COLLECTION}pickup.ics"), &CREATE, PICKUP);

    let month = occurrences(&f, &callers, &MARCH);
    assert_eq!(month.status, 200, "{}", month.text);
    assert_eq!(month.body["incomplete"], false);
    let items = month.body["items"].as_array().unwrap();
    let days = |title: &str| -> Vec<_> {
        items
            .iter()
            .filter(|item| item["title"] == title)
            .map(|item| item["start"].as_str().unwrap().to_owned())
            .collect()
    };
    // 09:00 in Berlin on each day, also after the clocks changed.
    assert_eq!(
        days("Practice pickup"),
        ["2027-03-21T09:00:00+01:00", "2027-03-28T09:00:00+02:00"]
    );
    let holiday = items.iter().find(|item| item["all_day"] == true).unwrap();
    assert_eq!(holiday["start"], "2027-03-26");
    assert_eq!(holiday["end"], "2027-03-30");
    let moved = items
        .iter()
        .find(|item| item["title"] == "Swimming (other pool)")
        .unwrap();
    assert_eq!(moved["start"], "2027-03-17T17:30:00+01:00");
    assert_eq!(moved["recurrence_id"], "2027-03-16T16:00:00Z");
    assert!(moved["changed"] == true && moved["repeats"] == true);
    let first = items
        .iter()
        .find(|item| item["title"] == "Practice pickup")
        .unwrap();
    assert_eq!(first["etag"], pickup.headers["etag"].as_str());
    assert!(
        first["id"]
            .as_str()
            .unwrap()
            .starts_with("stube:calendar:event:")
    );

    // The same instants elsewhere, and all pages together are the whole answer.
    let mut away = MARCH;
    away[2].1 = "America/New_York";
    let away = occurrences(&f, &callers, &away);
    assert!(
        away.text.contains("2027-03-28T03:00:00-04:00"),
        "{}",
        away.text
    );
    let mut pages = Vec::new();
    let mut cursor = None;
    loop {
        let mut query = [&MARCH[..], &[("limit", "3")]].concat();
        let last: Option<String> = cursor.take();
        if let Some(cursor) = &last {
            query.push(("cursor", cursor));
        }
        let page = occurrences(&f, &callers, &query);
        assert_eq!(page.status, 200, "{}", page.text);
        pages.extend(page.body["items"].as_array().unwrap().clone());
        match page.body["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(&pages, items);

    for (name, value) in [
        ("to", "2028-04-06"),
        ("to", "2027-03-01"),
        ("from", "yesterday"),
        ("time_zone", "Mars/Base"),
        ("cursor", "made-up"),
    ] {
        let mut query: Vec<_> = MARCH.into_iter().filter(|(key, _)| *key != name).collect();
        query.push((name, value));
        let refused = occurrences(&f, &callers, &query);
        assert_eq!(refused.status, 400, "{name} {}", refused.text);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_gets_no_occurrences() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let path = format!("{COLLECTION}pickup.ics");
    assert_eq!(phone.send("PUT", &path, &CREATE, PICKUP).status, 201);
    let member = callers(&f);
    assert!(
        occurrences(&f, &member, &MARCH)
            .text
            .contains("Practice pickup")
    );

    let unscoped = "core:read calendar:write";
    let path = "/api/calendar/v1/occurrences?from=2027-03-01&to=2027-04-01&time_zone=UTC";
    let token = f.token("user", unscoped, "/api", f.home);
    assert_eq!(f.rest(&token, "GET", path, None).status, 403);
    // The same person sees nothing of it from another household, and a stranger is refused.
    f.join_other().await;
    enable(&f, f.other).await;
    let away = f.token("user", "core:read calendar:read", "/api", f.other);
    let foreign = f.rest(&away, "GET", path, None);
    assert_eq!(foreign.status, 200, "{}", foreign.text);
    assert_eq!(foreign.body["items"], serde_json::json!([]));
    assert_eq!(foreign.body["incomplete"], false);
    let stranger = f.token_for(
        f.stranger().await,
        "user",
        "core:read calendar:read",
        "/api",
    );
    assert_eq!(f.rest(&stranger, "GET", path, None).status, 401);

    demote(&f, f.account).await;
    let refused = occurrences(&f, &member, &MARCH);
    assert_eq!(refused.status, 403);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    // Access is decided before the question is read.
    let unreadable = f.rest(
        &member.0,
        "GET",
        "/api/calendar/v1/occurrences?from=x",
        None,
    );
    assert_eq!(unreadable.status, 403);
    let report = phone.send(
        "REPORT",
        COLLECTION,
        &[("Depth", "1")],
        &between("20270301T000000Z"),
    );
    assert!(matches!(report.status, 401 | 403), "{}", report.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hostile_event_does_not_hide_the_others() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let hostile = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:hostile\r\nDTSTART:19700101T000000Z\r\nRRULE:FREQ=SECONDLY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    for (name, source) in [("hostile", hostile), ("pickup", PICKUP)] {
        let saved = phone.send("PUT", &format!("{COLLECTION}{name}.ics"), &CREATE, source);
        assert_eq!(saved.status, 201, "{}", saved.text);
    }
    let asked = std::time::Instant::now();
    let month = occurrences(&f, &callers(&f), &MARCH);
    assert!(asked.elapsed().as_secs() < 3);
    let items = month.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{}", month.text);
    assert_eq!(items[0]["too_often"], true);
    assert!(
        items[0]["start"]
            .as_str()
            .unwrap()
            .starts_with("1970-01-01")
    );
    assert!(
        items[1..]
            .iter()
            .all(|item| item["title"] == "Practice pickup")
    );
    let report = phone.send(
        "REPORT",
        COLLECTION,
        &[("Depth", "1")],
        &between("20270301T000000Z"),
    );
    assert!(report.text.contains("hostile.ics") && report.text.contains("pickup.ics"));
    f.stop().await;
}

/// A question for events from this instant on.
fn between(start: &str) -> String {
    QUERY.replace(
        "VEVENT\"/>",
        &format!("VEVENT\"><C:time-range start=\"{start}\"/></C:comp-filter>"),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_asks_for_a_time_range() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    for (name, source) in [("pickup", PICKUP.to_owned()), ("daily", sample("birthday"))] {
        let path = format!("{COLLECTION}{name}.ics");
        assert_eq!(phone.send("PUT", &path, &CREATE, &source).status, 201);
    }
    let range = |start: &str, end: &str| {
        let body = between(start).replace("\"/></C:comp", &format!("\" end=\"{end}\"/></C:comp"));
        let report = phone.send("REPORT", COLLECTION, &[("Depth", "1")], &body);
        assert_eq!(report.status, 207, "{}", report.text);
        report.text
    };
    let march = range("20270320T000000Z", "20270322T000000Z");
    assert!(march.contains("pickup.ics") && march.contains("Practice pickup"));
    assert!(!march.contains("daily.ics"));
    assert!(!range("20270322T000000Z", "20270328T000000Z").contains("pickup.ics"));
    // An open question reaches further than 400 days.
    let later = phone.send("REPORT", COLLECTION, &[], &between("20270501T000000Z"));
    assert!(later.text.contains("daily.ics") && !later.text.contains("pickup.ics"));

    // 200 names fit into one request, and a missing one is answered.
    let names = (0..199)
        .map(|n| format!("<D:href>{COLLECTION}{}-{n}.ics</D:href>", "n".repeat(100)))
        .collect::<Vec<_>>()
        .concat();
    let many = multiget(&format!("{COLLECTION}pickup.ics")).replace(
        "</C:calendar-multiget>",
        &format!("{names}</C:calendar-multiget>"),
    );
    let answer = phone.send("REPORT", COLLECTION, &[], &many);
    assert_eq!(answer.status, 207, "{}", answer.text);
    assert_eq!(answer.text.matches("404 Not Found").count(), 199);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_filter_is_refused() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let inside =
        |filter: &str| QUERY.replace("VEVENT\"/>", &format!("VEVENT\">{filter}</C:comp-filter>"));
    for filter in [
        QUERY.replace("VEVENT", "VTODO"),
        inside("<C:is-not-defined/>"),
        inside(r#"<C:prop-filter name="UID"><C:text-match>one</C:text-match></C:prop-filter>"#),
        inside(r#"<C:comp-filter name="VALARM"/>"#),
    ] {
        let refused = phone.send("REPORT", COLLECTION, &[], &filter);
        assert_eq!(refused.status, 403, "{filter}");
        assert!(
            refused.text.contains("supported-filter"),
            "{}",
            refused.text
        );
    }
    for unreadable in [
        inside("<C:time-range/>"),
        inside(r#"<C:time-range start="2027-03-01"/>"#),
        inside(r#"<C:time-range start="20270302T000000Z" end="20270301T000000Z"/>"#),
    ] {
        let refused = phone.send("REPORT", COLLECTION, &[], &unreadable);
        assert_eq!(refused.status, 400, "{unreadable}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_costly_event_does_not_hide_later_ones() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let part = "BEGIN:STANDARD\r\nDTSTART:00010101T000000\r\nTZOFFSETFROM:+0000\r\nTZOFFSETTO:+0100\r\nRRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30\r\nEND:STANDARD\r\n";
    let costly = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:Own\r\n{}END:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:costly\r\nSUMMARY:Costly\r\nDTSTART;TZID=Own:20270305T080000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        // Two parts are more than the limit. Without it, a hundred take longer than an answer may.
        part.repeat(100)
    );
    // IDs are in order of time, so the costly event is read first.
    for (name, source) in [("costly", &*costly), ("pickup", PICKUP)] {
        let saved = phone.send("PUT", &format!("{COLLECTION}{name}.ics"), &CREATE, source);
        assert_eq!(saved.status, 201, "{}", saved.text);
    }
    let callers = callers(&f);
    // An answer that takes too long says that it is incomplete.
    let month = occurrences(&f, &callers, &MARCH);
    assert_eq!(month.body["incomplete"], false, "{}", month.text);
    let items = month.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{}", month.text);
    assert_eq!(items[0]["title"], "Costly");
    assert_eq!(items[0]["too_often"], true);
    // What the answer says is enough to delete it.
    let id = items[0]["id"].as_str().unwrap().rsplit(':').next().unwrap();
    let headers = [
        ("Authorization".into(), format!("Bearer {}", callers.0)),
        ("If-Match".into(), items[0]["etag"].as_str().unwrap().into()),
        ("Idempotency-Key".into(), "\"delete-costly\"".into()),
    ];
    let path = format!("/api/calendar/v1/events/{id}");
    let deleted = parity::request(&f.addr, "DELETE", &path, &headers, None);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_large_multiget_says_which_events_did_not_fit() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let path = |n: usize| format!("{COLLECTION}large-{n}.ics");
    let names: Vec<_> = (0..11).map(path).collect();
    for (n, name) in names.iter().enumerate() {
        let source = PICKUP.replace("pickup@", &format!("large-{n}@")).replace(
            "SUMMARY:",
            &format!("X-A:{}\r\nSUMMARY:", "a".repeat(900_000)),
        );
        assert_eq!(phone.send("PUT", name, &CREATE, &source).status, 201);
    }
    let ask = |names: &[String]| {
        let more = names[1..]
            .iter()
            .map(|name| format!("<D:href>{name}</D:href>"))
            .collect::<Vec<_>>()
            .concat();
        let end = "</C:calendar-multiget>";
        let body = multiget(&names[0]).replace(end, &(more + end));
        let answer = phone.send("REPORT", COLLECTION, &[], &body);
        assert_eq!(answer.status, 207);
        answer.text
    };
    let mut wanted = names;
    let mut rounds = 0;
    while !wanted.is_empty() {
        let answer = ask(&wanted);
        let left: Vec<_> = answer
            .split("<D:response>")
            .filter(|part| part.contains("507 Insufficient Storage"))
            .map(|part| wanted.iter().find(|name| part.contains(*name)).unwrap())
            .cloned()
            .collect();
        assert_eq!(
            answer.matches("END:VCALENDAR").count(),
            wanted.len() - left.len()
        );
        assert!(left.len() < wanted.len());
        wanted = left;
        rounds += 1;
    }
    assert_eq!(rounds, 2);
    f.stop().await;
}

fn put_ical(phone: &Phone, name: &str, source: &str) {
    let path = format!("{COLLECTION}{name}.ics");
    let create = [
        ("If-None-Match", "*"),
        ("Content-Type", "text/calendar; charset=utf-8"),
    ];
    let saved = phone.send("PUT", &path, &create, source);
    assert_eq!(saved.status, 201, "{}", saved.text);
}

fn documented_calendar() -> &'static stube_testkit::documented::Documented {
    static DOCUMENTED: std::sync::OnceLock<stube_testkit::documented::Documented> =
        std::sync::OnceLock::new();
    DOCUMENTED.get_or_init(|| {
        let contributions =
            stube::server::contributions_for(vec![Box::new(stube_calendar::Calendar::default())])
                .unwrap();
        stube_testkit::documented::Documented::new(
            contributions
                .get::<stube_sdk::RouteSpec>()
                .filter(|(module, _)| *module == "calendar")
                .map(|(_, route)| route),
        )
    })
}

fn answers_documented_occurrences(reply: &parity::Reply) {
    let headers = axum::http::HeaderMap::new();
    assert_eq!(reply.status, 200, "{}", reply.text);
    documented_calendar().check(stube_testkit::documented::Exchange {
        method: &axum::http::Method::GET,
        path: "/occurrences",
        request: &serde_json::Value::Null,
        status: axum::http::StatusCode::OK,
        headers: &headers,
        answer: &reply.body,
    });
}

const CANCELLED_SERIES: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Stube//Test//EN\r\n\
BEGIN:VEVENT\r\nUID:cancelled-series\r\nDTSTAMP:20270301T080000Z\r\n\
DTSTART:20270323T140000Z\r\nDTEND:20270323T150000Z\r\nRRULE:FREQ=DAILY;COUNT=2\r\n\
SUMMARY:School sports\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

const CANCELLED_DAY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Stube//Test//EN\r\n\
BEGIN:VEVENT\r\nUID:cancelled-day\r\nDTSTAMP:20270301T080000Z\r\n\
DTSTART:20270310T160000Z\r\nDTEND:20270310T170000Z\r\nRRULE:FREQ=DAILY;COUNT=3\r\n\
SUMMARY:Choir\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:cancelled-day\r\nDTSTAMP:20270301T080000Z\r\n\
RECURRENCE-ID:20270311T160000Z\r\nDTSTART:20270311T160000Z\r\nDTEND:20270311T170000Z\r\n\
SUMMARY:Choir\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

const ORDINARY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Stube//Test//EN\r\n\
BEGIN:VEVENT\r\nUID:ordinary\r\nDTSTAMP:20270301T080000Z\r\n\
DTSTART:20270315T100000Z\r\nDTEND:20270315T110000Z\r\nSUMMARY:Dentist\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelled_parity() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    put_ical(&phone, "cancelled-series", CANCELLED_SERIES);
    put_ical(&phone, "cancelled-day", CANCELLED_DAY);
    put_ical(&phone, "ordinary", ORDINARY);
    let members = callers(&f);
    let month = occurrences(&f, &members, &MARCH);
    answers_documented_occurrences(&month);
    let items = month.body["items"].as_array().unwrap();
    let series: Vec<_> = items
        .iter()
        .filter(|item| item["title"] == "School sports")
        .collect();
    assert_eq!(series.len(), 2, "{}", month.text);
    assert!(series.iter().all(|item| item["cancelled"] == true));
    let choir: Vec<_> = items
        .iter()
        .filter(|item| item["title"] == "Choir")
        .collect();
    assert_eq!(choir.len(), 3, "{}", month.text);
    for item in choir {
        if item["changed"] == true {
            assert_eq!(item["cancelled"], true, "{item}");
        } else {
            assert!(item.get("cancelled").is_none(), "{item}");
        }
    }
    let ordinary = items
        .iter()
        .find(|item| item["title"] == "Dentist")
        .unwrap();
    assert!(ordinary.get("cancelled").is_none());

    // A caller without access never sees the cancelled day.
    let unscoped = f.token("user", "core:read calendar:write", "/api", f.home);
    let refused = f.rest(
        &unscoped,
        "GET",
        "/api/calendar/v1/occurrences?from=2027-03-01&to=2027-04-01&time_zone=Europe/Berlin",
        None,
    );
    assert_eq!(refused.status, 403, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    assert!(!refused.text.contains("School sports"));
    let guest = f.new_member().await;
    demote(&f, guest).await;
    let guest = f.token_for(guest, "user", "core:read calendar:read", "/api");
    let refused = f.rest(
        &guest,
        "GET",
        "/api/calendar/v1/occurrences?from=2027-03-01&to=2027-04-01&time_zone=Europe/Berlin",
        None,
    );
    assert_eq!(refused.status, 403, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    assert!(!refused.text.contains("School sports"));

    // Another household gets no day of it.
    f.join_other().await;
    f.approve_client_in(f.account, "parity", f.other).await;
    enable(&f, f.other).await;
    let away = (
        f.token(
            "user",
            "core:read calendar:read calendar:write",
            "/api",
            f.other,
        ),
        f.token(
            "agent",
            "core:read calendar:read calendar:write",
            "/mcp",
            f.other,
        ),
    );
    let foreign = occurrences(&f, &away, &MARCH);
    answers_documented_occurrences(&foreign);
    assert_eq!(
        foreign.body["items"],
        serde_json::json!([]),
        "{}",
        foreign.text
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn other_days_answer_as_before() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    put_ical(&phone, "ordinary", ORDINARY);
    let month = occurrences(&f, &callers(&f), &MARCH);
    answers_documented_occurrences(&month);
    let items = month.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", month.text);
    let item = items[0].as_object().unwrap();
    let mut keys: Vec<_> = item.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "all_day",
            "calendar",
            "changed",
            "end",
            "etag",
            "first",
            "id",
            "place",
            "recurrence_id",
            "repeats",
            "start",
            "title",
            "too_often"
        ]
    );
    assert!(month.text.contains("\"title\":\"Dentist\""));
    f.stop().await;
}
