//! What a person searches for stays with them: neither the server's log nor a table of the
//! core or of Photos holds it, also when the photo worker fails. The log is the whole
//! process's, so this file has one test.
#![cfg(unix)]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/dav.rs"]
mod dav;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photo_worker.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod photo_worker;

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use photo_worker::{VECTORS, fake_worker, photo_of, server, upload, wait_for};
use stube_ml_proto::testing::TOKEN;
use stube_ml_proto::wire::WorkerProblem;
use stube_sdk::db::sqlx;

/// A word of nobody's photo, and of no other test.
const SECRET: &str = "Xylophonarzt";

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The tables of the core and of Photos with a row that holds `value`, as text or bytes.
async fn tables_holding(pool: &sqlx::PgPool, value: &str) -> Vec<String> {
    let mut pattern = format!("{value}|");
    for byte in value.bytes() {
        write!(pattern, "{byte:02x}").unwrap();
    }
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_schema || '.' || table_name FROM information_schema.tables \
         WHERE table_schema IN ('core', 'm_photos') AND table_type = 'BASE TABLE' ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut holding = Vec::new();
    for table in tables {
        let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} t WHERE t::text ~* $1)");
        let holds: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(&pattern)
            .fetch_one(pool)
            .await
            .unwrap();
        if holds {
            holding.push(table);
        }
    }
    holding
}

#[tokio::test(flavor = "multi_thread")]
async fn search_text_is_not_logged() {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || writer.clone())
        .init();
    let fake = fake_worker().await;
    let f = server(fake.url(), TOKEN).await;
    let admin = f.admin_pool().await;
    upload(&f, photo_of("Hund")).await;
    wait_for(&admin, VECTORS).await;
    let person = f.token("user", "core:read photos:read", "/api", f.home);
    let assistant = f.token("agent", "core:read photos:read", "/mcp", f.home);
    let path = format!("/api/v1/search?query={SECRET}&type=photos/asset");
    let args = serde_json::json!({"query": SECRET, "type": ["photos/asset"]});

    for problem in [None, Some(WorkerProblem::Internal)] {
        fake.fail_with(problem);
        let found = f.rest(&person, "GET", &path, None);
        assert_eq!(found.status, 200, "{}", found.text);
        assert_eq!(found.body["semantic"], problem.is_none());
        let found = f.mcp_call(&assistant, "core_search", &args);
        assert_eq!(found.structured()["semantic"], problem.is_none());
    }
    assert_eq!(fake.requests("/v1/text-embeddings"), 3, "it was asked");

    assert_eq!(tables_holding(&admin, SECRET).await, Vec::<String>::new());
    f.stop().await;
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("ml-unavailable"), "the failure is in the log");
    let line = log
        .lines()
        .find(|line| line.to_lowercase().contains(&SECRET.to_lowercase()));
    assert_eq!(line, None);
}
