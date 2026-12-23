//! The web shell through the whole server: served at `/` and under `/app/` to anyone,
//! with its headers intact after the server's own layers.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use axum::Router;
use stube::server;
use stube_db::testing::TestDb;
use tempfile::TempDir;

use inprocess::{base_env, serve, sources};
use net::{closed_port, get};

/// The value of `name` in a raw response, lowercased header names.
fn header<'a>(response: &'a str, name: &str) -> Option<&'a str> {
    let head = response.split("\r\n\r\n").next()?;
    head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn shell_served_at_root_without_auth() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let loaded = server::load(&sources(&base_env(&db, &addr), &dir), Vec::new()).unwrap();
    let running = serve(loaded, Router::new());
    running.wait_ready(&addr).await;

    let shell = stube_web::Shell::embedded().unwrap();
    for path in [
        "/",
        "/app/files/folder/stube:files:folder:0190aa00-0000-7000-8000-000000000001",
    ] {
        let addr = addr.clone();
        let path = path.to_owned();
        let response = tokio::task::spawn_blocking(move || get(&addr, &path).unwrap())
            .await
            .unwrap();
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert_eq!(header(&response, "cache-control"), Some("no-cache"));
        let csp = header(&response, "content-security-policy").unwrap_or_default();
        assert!(
            csp.starts_with("default-src 'none'; script-src 'self'"),
            "{csp}"
        );
        assert_eq!(
            header(&response, "cross-origin-opener-policy"),
            Some("same-origin")
        );
        assert!(response.contains("<!doctype html>"), "{response}");
        if let Some(map) = shell.import_map() {
            assert!(
                response.contains(map),
                "the document carries its import map"
            );
        }
    }
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn bff_session_without_cookie_is_signed_out() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let loaded = server::load(&sources(&base_env(&db, &addr), &dir), Vec::new()).unwrap();
    let running = serve(loaded, Router::new());
    running.wait_ready(&addr).await;

    let response = {
        let addr = addr.clone();
        tokio::task::spawn_blocking(move || get(&addr, "/bff/session").unwrap())
            .await
            .unwrap()
    };
    assert!(response.starts_with("HTTP/1.1 401"), "{response}");
    assert_eq!(header(&response, "cache-control"), Some("no-store"));
    assert!(
        response.contains("urn:stube:problem:unauthenticated"),
        "{response}"
    );
    // The shell's redirect target starts a sign-in at identity as `stube-web`.
    let login = tokio::task::spawn_blocking(move || {
        get(&addr, "/bff/login?return_to=%2Fapp%2Ffiles").unwrap()
    })
    .await
    .unwrap();
    assert!(login.starts_with("HTTP/1.1 303"), "{login}");
    let location = header(&login, "location").unwrap();
    assert!(location.starts_with("/oauth/authorize?"), "{location}");
    assert!(location.contains("client_id=stube-web"), "{location}");
    assert!(
        header(&login, "set-cookie").is_some_and(|c| c.starts_with("__Host-stube_web_flow_")),
        "{login}"
    );
    running.shutdown().await.unwrap();
}
