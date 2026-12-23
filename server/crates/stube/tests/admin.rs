//! The admin listener and metrics: served only there, from the start, labelled by route
//! template, with module metrics prefixed and unique.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::net::TcpListener;
use std::time::Duration;

use axum::Router;
use axum::routing::get as route_get;
use prometheus_client::metrics::counter::Counter;
use stube::server;
use stube_db::testing::TestDb;
use stube_sdk::{BoxFuture, Manifest, Module, ModuleCtx, ModuleError};
use tempfile::TempDir;

use inprocess::{base_env, serve, sources};
use net::{closed_port, get, wait_for};

/// Registers one counter at start.
struct Counting(&'static str, &'static str);

impl Module for Counting {
    fn manifest(&self) -> Manifest {
        Manifest::new(self.0, "0.1.0").contract("^1")
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        ctx.metrics()
            .register(self.1, "A test counter", Counter::<u64>::default());
        Box::pin(async { Ok(()) })
    }
}

fn admin_env(db: &TestDb, addr: &str, admin: &str) -> Vec<(&'static str, String)> {
    let mut env = base_env(db, addr);
    env.push(("STUBE_OBSERVABILITY__ADMIN_ENABLED", "true".into()));
    env.push(("STUBE_OBSERVABILITY__ADMIN_LISTEN", admin.into()));
    env
}

async fn fetch(addr: &str, path: &str) -> String {
    let (addr, path) = (addr.to_owned(), path.to_owned());
    tokio::task::spawn_blocking(move || get(&addr, &path).unwrap())
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn metrics_served_on_admin_listener() {
    let db = TestDb::new().await.unwrap();
    let (addr, admin) = (
        format!("127.0.0.1:{}", closed_port()),
        format!("127.0.0.1:{}", closed_port()),
    );
    let dir = TempDir::new().unwrap();
    let loaded = server::load(&sources(&admin_env(&db, &addr, &admin), &dir), Vec::new()).unwrap();
    let running = serve(loaded, Router::new());
    running.wait_ready(&addr).await;

    let metrics = fetch(&admin, "/metrics").await;
    let readyz = fetch(&admin, "/readyz").await;
    let healthz = fetch(&admin, "/healthz").await;

    assert!(metrics.starts_with("HTTP/1.1 200"), "{metrics}");
    assert!(
        metrics
            .to_ascii_lowercase()
            .contains("content-type: application/openmetrics-text; version=1.0.0"),
        "{metrics}"
    );
    assert!(metrics.contains("stube_build_info{version=\""), "{metrics}");
    assert!(
        metrics.contains("stube_db_pool_connections{state=\"idle\"}"),
        "{metrics}"
    );
    assert!(readyz.starts_with("HTTP/1.1 200"), "{readyz}");
    assert!(healthz.starts_with("HTTP/1.1 200"), "{healthz}");
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn metrics_not_on_public_listener() {
    let db = TestDb::new().await.unwrap();
    let (addr, admin) = (
        format!("127.0.0.1:{}", closed_port()),
        format!("127.0.0.1:{}", closed_port()),
    );
    let dir = TempDir::new().unwrap();
    let loaded = server::load(&sources(&admin_env(&db, &addr, &admin), &dir), Vec::new()).unwrap();
    let running = serve(loaded, Router::new());
    running.wait_ready(&addr).await;

    let response = fetch(&addr, "/metrics").await;

    assert!(response.starts_with("HTTP/1.1 404"), "{response}");
    assert!(
        response.contains("urn:stube:problem:not-found"),
        "{response}"
    );
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn metrics_answer_during_startup() {
    let (addr, admin) = (
        format!("127.0.0.1:{}", closed_port()),
        format!("127.0.0.1:{}", closed_port()),
    );
    let dir = TempDir::new().unwrap();
    let env = [
        ("STUBE_SERVER__LISTEN", addr.clone()),
        (
            "STUBE_DATABASE__URL",
            format!("postgres://u:p@127.0.0.1:{}/db", closed_port()),
        ),
        ("STUBE_DATABASE__CONNECT_TIMEOUT", "60s".into()),
        ("STUBE_OBSERVABILITY__ADMIN_ENABLED", "true".into()),
        ("STUBE_OBSERVABILITY__ADMIN_LISTEN", admin.clone()),
    ];
    let loaded = server::load(&sources(&env, &dir), Vec::new()).unwrap();
    let running = serve(loaded, Router::new());

    let metrics = {
        let admin = admin.clone();
        tokio::task::spawn_blocking(move || {
            wait_for(&admin, "/metrics", Duration::from_secs(30), |_| true)
        })
        .await
        .unwrap()
    };
    let public = fetch(&addr, "/.well-known/stube").await;

    assert!(metrics.starts_with("HTTP/1.1 200"), "{metrics}");
    assert!(metrics.contains("stube_build_info"), "{metrics}");
    assert!(public.starts_with("HTTP/1.1 503"), "{public}");
    assert!(fetch(&addr, "/metrics").await.starts_with("HTTP/1.1 404"));
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_disabled_binds_no_port() {
    let db = TestDb::new().await.unwrap();
    let (addr, admin) = (
        format!("127.0.0.1:{}", closed_port()),
        format!("127.0.0.1:{}", closed_port()),
    );
    let dir = TempDir::new().unwrap();
    let mut env = base_env(&db, &addr);
    env.push(("STUBE_OBSERVABILITY__ADMIN_ENABLED", "false".into()));
    env.push(("STUBE_OBSERVABILITY__ADMIN_LISTEN", admin.clone()));
    let loaded = server::load(&sources(&env, &dir), Vec::new()).unwrap();
    let running = serve(loaded, Router::new());
    running.wait_ready(&addr).await;

    assert!(
        TcpListener::bind(&admin).is_ok(),
        "the admin port was bound"
    );
    assert!(fetch(&addr, "/healthz").await.starts_with("HTTP/1.1 200"));
    assert!(fetch(&addr, "/readyz").await.starts_with("HTTP/1.1 200"));
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn metrics_use_route_template_without_ids() {
    let db = TestDb::new().await.unwrap();
    let (addr, admin) = (
        format!("127.0.0.1:{}", closed_port()),
        format!("127.0.0.1:{}", closed_port()),
    );
    let dir = TempDir::new().unwrap();
    let loaded = server::load(&sources(&admin_env(&db, &addr, &admin), &dir), Vec::new()).unwrap();
    let routes = Router::new().route("/api/files/v1/items/{id}", route_get(|| async { "item" }));
    let running = serve(loaded, routes);
    running.wait_ready(&addr).await;
    let id = "stube:files:item:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";

    let item = fetch(&addr, &format!("/api/files/v1/items/{id}")).await;
    let metrics = fetch(&admin, "/metrics").await;

    assert!(item.starts_with("HTTP/1.1 200"), "{item}");
    assert!(
        metrics.contains(r#"route="/api/files/v1/items/{id}""#),
        "{metrics}"
    );
    assert!(metrics.contains(r#"method="GET""#), "{metrics}");
    assert!(metrics.contains(r#"status="200""#), "{metrics}");
    assert!(!metrics.contains("0193a4f2"), "{metrics}");
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn unmatched_route_label() {
    let db = TestDb::new().await.unwrap();
    let (addr, admin) = (
        format!("127.0.0.1:{}", closed_port()),
        format!("127.0.0.1:{}", closed_port()),
    );
    let dir = TempDir::new().unwrap();
    let loaded = server::load(&sources(&admin_env(&db, &addr, &admin), &dir), Vec::new()).unwrap();
    let running = serve(loaded, Router::new());
    running.wait_ready(&addr).await;

    let missing = fetch(&addr, "/no/such/path-0193a4f2").await;
    // A made-up method: counted, but not as a new label value.
    let odd = {
        let addr = addr.clone();
        tokio::task::spawn_blocking(move || {
            use std::io::{Read as _, Write as _};
            let mut stream = std::net::TcpStream::connect(&addr).unwrap();
            write!(
                stream,
                "BREW / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            response
        })
        .await
        .unwrap()
    };
    let metrics = fetch(&admin, "/metrics").await;

    assert!(missing.starts_with("HTTP/1.1 404"), "{missing}");
    assert!(metrics.contains(r#"route="unmatched""#), "{metrics}");
    assert!(!metrics.contains("no/such"), "{metrics}");
    assert!(odd.starts_with("HTTP/1.1 4"), "{odd}");
    assert!(metrics.contains(r#"method="OTHER""#), "{metrics}");
    assert!(!metrics.contains("BREW"), "{metrics}");
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn module_counter_is_prefixed() {
    let db = TestDb::new().await.unwrap();
    let (addr, admin) = (
        format!("127.0.0.1:{}", closed_port()),
        format!("127.0.0.1:{}", closed_port()),
    );
    let dir = TempDir::new().unwrap();
    let modules: Vec<Box<dyn Module>> = vec![Box::new(Counting("files", "uploads"))];
    let loaded = server::load(&sources(&admin_env(&db, &addr, &admin), &dir), modules).unwrap();
    let running = serve(loaded, Router::new());
    running.wait_ready(&addr).await;

    let metrics = fetch(&admin, "/metrics").await;

    assert!(metrics.contains("stube_files_uploads_total"), "{metrics}");
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn colliding_exposed_names_fail_startup() {
    let db = TestDb::new().await.unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let dir = TempDir::new().unwrap();
    let modules: Vec<Box<dyn Module>> = vec![
        Box::new(Counting("a", "b_x")),
        Box::new(Counting("a-b", "x")),
    ];
    let loaded = server::load(&sources(&base_env(&db, &addr), &dir), modules).unwrap();

    let error = server::serve(loaded, Router::new(), std::future::pending())
        .await
        .unwrap_err();

    let message = error.to_string();
    for part in ["`a`", "`a-b`", "stube_a_b_x_total"] {
        assert!(message.contains(part), "{message}");
    }
}
