//! The recovery link issued on the server host.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use axum::body::Body;
use http::{Method, Request, StatusCode, header};
use stube_identity::accounts::{Accounts, NewAccount};
use stube_identity::clock::Clock;
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;
use tower::ServiceExt;

use common::Fixture;

fn request(method: Method, uri: &str) -> http::request::Builder {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::ORIGIN, "https://home.example")
        .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [192, 0, 2, 10],
            40000,
        ))))
}

async fn alice(fx: &Fixture) -> AccountId {
    Accounts::new(fx.db().clone())
        .create(NewAccount::person("alice", "Alice"))
        .await
        .unwrap()
        .id
}

/// The path of a new link for `alice`.
async fn link(fx: &Fixture) -> String {
    let url = fx
        .bootstrap()
        .issue_recovery_link("alice", fx.clock.now())
        .await
        .unwrap();
    url.strip_prefix("https://home.example").unwrap().to_owned()
}

async fn call(fx: &Fixture, method: Method, path: &str) -> axum::response::Response {
    fx.pages()
        .oneshot(request(method, path).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn count(fx: &Fixture, sql: &'static str, account: AccountId) -> i64 {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query_scalar(sql)
        .bind(account)
        .fetch_one(tx.conn())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_link_signs_in_once_to_add_a_method_and_ends_other_sessions() {
    let fx = Fixture::new().await;
    let alice = alice(&fx).await;
    let (_, _other) = fx
        .sessions()
        .create(stube_identity::authn::session::NewSession {
            account: alice,
            restricted: false,
            amr: Vec::new(),
            auth_time: fx.clock.now(),
            ip: None,
            user_agent: None,
        })
        .await
        .unwrap();
    let path = link(&fx).await;

    // Opening it, as a link preview does, uses nothing up.
    assert_eq!(call(&fx, Method::GET, &path).await.status(), StatusCode::OK);

    let used = call(&fx, Method::POST, &path).await;
    assert_eq!(used.status(), StatusCode::SEE_OTHER);
    assert_eq!(used.headers()[header::LOCATION], "/account/security");
    assert!(used.headers().contains_key(header::SET_COOKIE));
    let sessions = "SELECT count(*) FROM core.sessions WHERE account_id = $1";
    let restricted = "SELECT count(*) FROM core.sessions WHERE account_id = $1 AND restricted";
    assert_eq!(count(&fx, sessions, alice).await, 1);
    assert_eq!(count(&fx, restricted, alice).await, 1);
    let audited = "SELECT count(*) FROM core.recovery_audit \
                   WHERE account_id = $1 AND issued_by IS NULL AND used_at IS NOT NULL";
    assert_eq!(count(&fx, audited, alice).await, 1);

    for method in [Method::GET, Method::POST] {
        let again = call(&fx, method, &path).await;
        assert_eq!(again.status(), StatusCode::NOT_FOUND);
        assert!(!again.headers().contains_key(header::SET_COOKIE));
    }
}

#[tokio::test]
async fn an_old_or_replaced_link_does_nothing() {
    let fx = Fixture::new().await;
    alice(&fx).await;
    let first = link(&fx).await;
    let second = link(&fx).await;
    assert_eq!(
        call(&fx, Method::POST, &first).await.status(),
        StatusCode::NOT_FOUND
    );

    fx.clock.advance_secs(3601);
    assert_eq!(
        call(&fx, Method::POST, &second).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn there_is_no_link_for_an_unknown_name() {
    let fx = Fixture::new().await;
    let refused = fx
        .bootstrap()
        .issue_recovery_link("nobody", fx.clock.now())
        .await;
    assert!(refused.is_err());
}

/// Whether each audit entry of the account was used, in the order the links were made.
async fn used_entries(fx: &Fixture, account: AccountId) -> Vec<bool> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query_scalar(
        "SELECT used_at IS NOT NULL FROM core.recovery_audit WHERE account_id = $1 ORDER BY id",
    )
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .unwrap()
}

#[tokio::test]
async fn a_used_link_marks_its_own_audit_entry() {
    let fx = Fixture::new().await;
    let alice = alice(&fx).await;
    link(&fx).await;
    // The second link comes from a host whose clock is behind.
    let url = fx
        .bootstrap()
        .issue_recovery_link("alice", fx.clock.now() - time::Duration::minutes(5))
        .await
        .unwrap();
    let path = url.strip_prefix("https://home.example").unwrap();
    let used = call(&fx, Method::POST, path).await;
    assert_eq!(used.status(), StatusCode::SEE_OTHER);
    assert_eq!(used_entries(&fx, alice).await, [false, true]);
}

#[tokio::test]
async fn a_link_from_before_the_update_still_marks_its_audit_entry() {
    let fx = Fixture::new().await;
    let alice = alice(&fx).await;
    let path = link(&fx).await;
    // Until then the entry had an ID of its own.
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.recovery_audit SET id = $2 WHERE account_id = $1")
        .bind(alice)
        .bind(uuid::Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    call(&fx, Method::POST, &path).await;
    assert_eq!(used_entries(&fx, alice).await, [true]);
}

#[tokio::test]
async fn a_recovery_link_is_german_for_a_german_browser() {
    let fx = Fixture::new().await;
    alice(&fx).await;
    let path = link(&fx).await;
    let request = request(Method::GET, &path)
        .header(header::ACCEPT_LANGUAGE, "de")
        .body(Body::empty())
        .unwrap();
    let response = fx.pages().oneshot(request).await.unwrap();
    let bytes = http_body_util::BodyExt::collect(response.into_body())
        .await
        .unwrap()
        .to_bytes();
    let html = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(
        html.contains("<h1>Neuen Weg zum Anmelden hinzufügen</h1>"),
        "{html}"
    );
}
