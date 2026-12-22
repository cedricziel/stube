//! The web session on the API (design D16, API authentication): the gateway
//! resolves `__Host-stube_web` through the BFF's `WebSessionAuthenticator`
//! into a `stube-web` access token and verifies it like any bearer token.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::Harness;
use common::api::{api, call};
use http::StatusCode;
use stube_identity::clock::Clock as _;
use time::Duration;
use uuid::Uuid;

/// The stored session's `(sid, admin_sid, refresh_sealed, last_seen_at)`.
async fn row(h: &Harness) -> (Uuid, Option<Uuid>, Vec<u8>, time::OffsetDateTime) {
    let mut tx = h.db().instance_tx().await.unwrap();
    let row = sqlx::query_as(
        "SELECT sid, admin_sid, refresh_sealed, last_seen_at FROM core.web_sessions",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row
}

#[tokio::test]
async fn cookie_request_has_stube_web_principal() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, household, account) = h.web_member().await;
    let (sid, _, sealed, seen) = row(&h).await;

    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{sid}|{account}|{household}"));

    // The access token from the sign-in is cached: nothing is refreshed, and
    // use within 5 minutes of the last recorded one is not written.
    h.clock.advance(Duration::minutes(4));
    let (status, _) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(row(&h).await, (sid, None, sealed.clone(), seen));

    // 60 s before it expires, the token is refreshed in the same family and
    // the rotated refresh token stored; the use is recorded.
    h.clock.advance(Duration::minutes(5));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{sid}|{account}|{household}"));
    let (same_sid, _, rotated, last_seen) = row(&h).await;
    assert_eq!(same_sid, sid);
    assert_ne!(rotated, sealed);
    assert_eq!(last_seen, h.clock.now());

    // The refreshed token is cached in turn.
    let (status, _) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(row(&h).await.2, rotated);
}

#[tokio::test]
async fn admin_path_uses_admin_family() {
    let h = Harness::new().await;
    let api = api(&h);
    let (mut browser, household, account) = h.web_member().await;
    let (sid, _, _, _) = row(&h).await;
    h.make_instance_admin(account).await;

    // Without an admin family, an admin path gets the household family,
    // which lacks `instance:admin`.
    let (status, body) = call(&api, &browser, "/api/v1/admin/accounts").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // An admin sign-in stores the admin family beside the household family.
    let admin_sid = h.add_admin_family(&mut browser).await;

    let (status, body) = call(&api, &browser, "/api/v1/admin/accounts").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{admin_sid}|{account}|"));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{sid}|{account}|{household}"));
}

#[tokio::test]
async fn expired_session_is_401_and_row_deleted() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = h.web_member().await;
    assert_eq!(h.web_sessions().await, 1);

    h.clock.advance(Duration::days(14));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body.contains("urn:stube:problem:unauthenticated"), "{body}");
    assert_eq!(h.web_sessions().await, 0);
}

#[tokio::test]
async fn mcp_ignores_cookie() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = h.web_member().await;
    let (_, _, _, seen) = row(&h).await;
    h.clock.advance(Duration::minutes(10));

    let (status, body) = call(&api, &browser, "/api/v1/mcp").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    // The session was never consulted: its use is not recorded.
    assert_eq!(row(&h).await.3, seen);
}

#[tokio::test]
async fn refresh_token_that_does_not_open_signs_out() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = h.web_member().await;
    let mut tx = h.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.web_sessions SET refresh_sealed = '\\x00'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Once the cached token is stale, the refresh fails for good: the
    // session ends rather than answering 503 until it expires.
    h.clock.advance(Duration::minutes(10));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(h.web_sessions().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_requests_after_expiry_share_one_refresh() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = h.web_member().await;
    let (sid, _, sealed, _) = row(&h).await;

    h.clock.advance(Duration::minutes(10));
    let path = "/api/v1/household";
    let answers = tokio::join!(
        call(&api, &browser, path),
        call(&api, &browser, path),
        call(&api, &browser, path),
        call(&api, &browser, path),
        call(&api, &browser, path),
    );
    for (status, body) in [answers.0, answers.1, answers.2, answers.3, answers.4] {
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // No refresh token was presented twice: the family is intact and its
    // token was rotated once, so the next refresh works too.
    let (same_sid, _, rotated, _) = row(&h).await;
    assert_eq!(same_sid, sid);
    assert_ne!(rotated, sealed);
    h.clock.advance(Duration::minutes(10));
    let (status, body) = call(&api, &browser, path).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Identity's refresh tokens: one per sign-in, one more per rotation.
async fn refresh_tokens(h: &Harness) -> i64 {
    let mut tx = h.db().instance_tx().await.unwrap();
    let count = sqlx::query_scalar("SELECT count(*) FROM core.refresh_tokens")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    count
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn burst_of_20_refreshes_once() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = h.web_member().await;
    assert_eq!(refresh_tokens(&h).await, 1);

    h.clock.advance(Duration::minutes(10));
    let mut calls = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let (api, browser) = (api.clone(), browser.clone());
        calls.spawn(async move { call(&api, &browser, "/api/v1/household").await });
    }
    for (status, body) in calls.join_all().await {
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // One rotation for the whole burst, and the family is still live.
    assert_eq!(refresh_tokens(&h).await, 2);
    let mut tx = h.db().instance_tx().await.unwrap();
    let revoked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.refresh_families WHERE revoked_at IS NOT NULL",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(revoked, 0);
}

#[tokio::test]
async fn invalid_grant_deletes_session() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = h.web_member().await;
    // Identity ends the family, as a sign-out elsewhere or a reuse would.
    let mut tx = h.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.refresh_families SET revoked_at = now()")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    h.clock.advance(Duration::minutes(10));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert!(body.contains("urn:stube:problem:unauthenticated"), "{body}");
    assert_eq!(h.web_sessions().await, 0);
    // The next request does not try again.
    let (status, _) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// Deleting the web session's grant in `/me/sessions` signs the browser out:
/// identity's verifier refuses the cached access token of the revoked family
/// at once, well within 30 s, and the next refresh deletes the session.
#[tokio::test]
async fn revoked_grant_signs_browser_out_within_30s() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = h.web_member().await;
    let (sid, _, _, _) = row(&h).await;
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // What `DELETE /api/v1/me/sessions/{sid}` does to the grant.
    let mut tx = h.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.refresh_families SET revoked_at = now() WHERE id = $1")
        .bind(sid)
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) \
         VALUES ($1, $2, $2 + interval '1 day')",
    )
    .bind(sid)
    // The harness clock, not `now()`: identity's sweep deletes what expired by that clock.
    .bind(h.clock.now())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    h.clock.advance(Duration::seconds(30));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    // Once the cached token is due for refresh, identity refuses the family
    // and the session is deleted.
    h.clock.advance(Duration::minutes(10));
    let (status, _) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.web_sessions().await, 0);
}
