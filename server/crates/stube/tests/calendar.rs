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
                    scopes: &["calendar:read", "calendar:write"],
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
