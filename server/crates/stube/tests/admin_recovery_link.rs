//! A recovery link an instance admin makes, on a running server: the link is a credential,
//! so nothing but the one answer may hold it.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use parity::Fixture;
use stube_sdk::db::sqlx;

/// Everything the server logs.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The tables in which a row holds `text`, as text or as the bytes of a `bytea`.
async fn tables_holding(f: &Fixture, text: &str) -> Vec<String> {
    let hex = text
        .bytes()
        .fold(String::new(), |hex, byte| format!("{hex}{byte:02x}"));
    let admin = sqlx::PgPool::connect(f.admin_url()).await.unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT format('%I.%I', schemaname, tablename) FROM pg_tables \
         WHERE schemaname NOT IN ('pg_catalog', 'information_schema')",
    )
    .fetch_all(&admin)
    .await
    .unwrap();
    assert!(tables.contains(&"core.one_time_links".to_owned()));
    let mut holding = Vec::new();
    for table in tables {
        let found: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM {table} t \
             WHERE strpos(t::text, $1) > 0 OR strpos(t::text, $2) > 0)"
        )))
        .bind(text)
        .bind(&hex)
        .fetch_one(&admin)
        .await
        .unwrap();
        if found {
            holding.push(table);
        }
    }
    holding
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_is_never_stored_or_replayed_and_has_no_tool() {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || writer.clone())
        .init();
    let f = Fixture::new().await;
    let person = f.new_member().await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin = true WHERE id = $1")
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let path = format!("/api/v1/admin/accounts/{person}/recovery-link");

    let stale = f.instance_admin_token(Duration::from_secs(11 * 60));
    let refused = f.rest_with_idempotency(&stale, "POST", &path, None, "one");
    assert_eq!(refused.status, 401, "{}", refused.text);
    assert_eq!(refused.body["type"], "urn:stube:problem:step-up-required");

    let admin = f.instance_admin_token(Duration::ZERO);
    let make = || {
        let made = f.rest_with_idempotency(&admin, "POST", &path, None, "one");
        assert_eq!(made.status, 201, "{}", made.text);
        let url = made.body["url"].as_str().unwrap().to_owned();
        let (page, token) = url.rsplit_once('/').unwrap();
        assert_eq!(page, format!("http://{}/recover", f.addr));
        token.to_owned()
    };
    let (first, second) = (make(), make());
    assert_ne!(first, second, "a retry makes a new link");
    let open = |token: &str| f.rest_anonymous("GET", &format!("/recover/{token}"), None);
    assert_eq!(open(&first).status, 404);
    assert_eq!(open(&second).status, 200);

    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("an instance admin made a recovery link"));
    for token in [&first, &second] {
        assert_eq!(tables_holding(&f, token).await, Vec::<String>::new());
        assert!(!log.contains(token.as_str()), "the log holds a link");
    }

    // No model can ask for one: there is no tool, and `/mcp` takes no admin token.
    let agent = f.token("agent", "core:read core:write core:admin", "/mcp", f.home);
    let tools = f.mcp_list(&agent);
    assert_eq!(tools.status, 200, "{}", tools.text);
    assert!(tools.text.contains("core_whoami"), "{}", tools.text);
    assert!(!tools.text.contains("recovery"), "{}", tools.text);
    assert_eq!(f.mcp_list(&admin).status, 401);
    f.stop().await;
}
