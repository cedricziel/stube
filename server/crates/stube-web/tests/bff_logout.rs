//! `POST /bff/logout` (design D16, sign-out): revokes the session's token
//! families, ends identity's login session, deletes the web session and
//! clears its cookie; 204 whether or not there was a session.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{Browser, Harness, ORIGIN};
use http::StatusCode;

use stube_gateway::WEB_SESSION_COOKIE as WEB_COOKIE;
use stube_identity::authn::session::SESSION_COOKIE as LOGIN_COOKIE;

/// The CSRF token `GET /bff/session` hands the shell.
async fn csrf(h: &Harness, browser: &mut Browser) -> String {
    let session = h.get(browser, "/bff/session").await;
    assert_eq!(session.status, StatusCode::OK, "{}", session.body);
    session.json()["csrf_token"].as_str().unwrap().to_owned()
}

/// `(live refresh families, identity login sessions)`.
async fn counts(h: &Harness) -> (i64, i64) {
    let mut tx = h.db().instance_tx().await.unwrap();
    let families =
        sqlx::query_scalar("SELECT count(*) FROM core.refresh_families WHERE revoked_at IS NULL")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    let logins = sqlx::query_scalar("SELECT count(*) FROM core.sessions")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    (families, logins)
}

/// The sign-out request the shell sends.
async fn logout(h: &Harness, browser: &mut Browser, csrf: &str) -> common::Answer {
    h.post(
        browser,
        "/bff/logout",
        &[("sec-fetch-site", "same-origin"), ("x-stube-csrf", csrf)],
    )
    .await
}

#[tokio::test]
async fn logout_revokes_families_and_ends_login_session() {
    let h = Harness::new().await;
    let (mut browser, _, account) = h.web_member().await;
    h.make_instance_admin(account).await;
    h.add_admin_family(&mut browser).await;
    let token = csrf(&h, &mut browser).await;
    assert_eq!(counts(&h).await, (2, 1));

    // Without the CSRF token, or from another origin: refused, and nothing
    // changes.
    for headers in [
        [("sec-fetch-site", "same-origin"), ("x-stube-csrf", "")],
        [("sec-fetch-site", "same-site"), ("x-stube-csrf", &token)],
        [("origin", "https://evil.example"), ("x-stube-csrf", &token)],
    ] {
        let refused = h.post(&mut browser.clone(), "/bff/logout", &headers).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{headers:?}");
        assert!(
            refused.body.contains("urn:stube:problem:web:csrf-failed"),
            "{}",
            refused.body
        );
    }
    assert_eq!(h.web_sessions().await, 1);
    assert_eq!(counts(&h).await, (2, 1));

    // From a browser without fetch metadata, the `Origin` header counts.
    let answer = h
        .post(
            &mut browser,
            "/bff/logout",
            &[("origin", ORIGIN), ("x-stube-csrf", &token)],
        )
        .await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT, "{}", answer.body);
    assert_eq!(answer.headers["cache-control"], "no-store");
    // Both cookies are cleared, the web session is gone, both families are
    // revoked and identity's login session has ended.
    let cleared = answer.set_cookies();
    for name in [WEB_COOKIE, LOGIN_COOKIE] {
        assert!(
            cleared
                .iter()
                .any(|c| c.starts_with(&format!("{name}=;")) && c.contains("Max-Age=0")),
            "{cleared:?}"
        );
    }
    assert!(browser.jar.is_empty(), "{:?}", browser.jar);
    assert_eq!(h.web_sessions().await, 0);
    assert_eq!(counts(&h).await, (0, 0));
    let session = h.get(&mut browser, "/bff/session").await;
    assert_eq!(session.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn retried_logout_is_204() {
    let h = Harness::new().await;
    let (mut browser, _, _) = h.web_member().await;
    let token = csrf(&h, &mut browser).await;
    // The response to the first request is lost: the browser keeps its
    // cookies and sends the same request again.
    let mut retry = browser.clone();

    let first = logout(&h, &mut browser, &token).await;
    assert_eq!(first.status, StatusCode::NO_CONTENT, "{}", first.body);
    let again = logout(&h, &mut retry, &token).await;
    assert_eq!(again.status, StatusCode::NO_CONTENT, "{}", again.body);
    assert!(retry.jar.is_empty(), "{:?}", retry.jar);
    // Without any cookie, too: nothing to end, no CSRF token needed.
    let none = h.post(&mut Browser::default(), "/bff/logout", &[]).await;
    assert_eq!(none.status, StatusCode::NO_CONTENT, "{}", none.body);
    assert_eq!(h.web_sessions().await, 0);
    assert_eq!(counts(&h).await, (0, 0));
}

/// A web session that is already gone, swept or revoked elsewhere, still
/// ends identity's login session, so the next sign-in asks again.
#[tokio::test]
async fn logout_without_web_session_ends_login_session() {
    let h = Harness::new().await;
    let (mut browser, _, _) = h.web_member().await;
    let mut tx = h.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.web_sessions")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // From another origin: refused, before anything is looked up.
    let refused = h
        .post(
            &mut browser.clone(),
            "/bff/logout",
            &[("sec-fetch-site", "same-site")],
        )
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    assert_eq!(counts(&h).await.1, 1);

    let answer = h
        .post(
            &mut browser,
            "/bff/logout",
            &[("sec-fetch-site", "same-origin")],
        )
        .await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT, "{}", answer.body);
    assert!(browser.jar.is_empty(), "{:?}", browser.jar);
    assert_eq!(counts(&h).await.1, 0);
}

/// A stored refresh token that no longer opens (a corrupt row, say) cannot
/// be revoked, but sign-out still ends the session.
#[tokio::test]
async fn unopenable_refresh_token_still_signs_out() {
    let h = Harness::new().await;
    let (mut browser, _, _) = h.web_member().await;
    let token = csrf(&h, &mut browser).await;
    let mut tx = h.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.web_sessions SET refresh_sealed = '\\x00'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let answer = logout(&h, &mut browser, &token).await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT, "{}", answer.body);
    assert_eq!(h.web_sessions().await, 0);
    assert!(browser.jar.is_empty(), "{:?}", browser.jar);
}
