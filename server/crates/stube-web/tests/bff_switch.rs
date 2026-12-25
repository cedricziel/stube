//! `POST /bff/household` (design D16, household switch): the session's
//! household family is rebound through identity's token exchange, a retry
//! exchanges nothing, and a household the account does not belong to is 404
//! with the binding kept.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::api::{api, call};
use common::{Harness, ORIGIN};
use http::StatusCode;
use stube_sdk::HouseholdId;
use uuid::Uuid;

/// The stored session's `(sid, household_id, refresh_sealed)`.
async fn row(h: &Harness) -> (Uuid, Option<HouseholdId>, Vec<u8>) {
    let mut tx = h.db().instance_tx().await.unwrap();
    let row = sqlx::query_as("SELECT sid, household_id, refresh_sealed FROM core.web_sessions")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    row
}

/// The session's CSRF token, from `GET /bff/session`.
async fn csrf(h: &Harness, browser: &mut common::Browser) -> String {
    let answer = h.get(browser, "/bff/session").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    answer.json()["csrf_token"].as_str().unwrap().to_owned()
}

/// `POST /bff/household` for `household`, with the session's CSRF token.
async fn switch(
    h: &Harness,
    browser: &mut common::Browser,
    household: HouseholdId,
) -> common::Answer {
    let token = csrf(h, browser).await;
    let body = serde_json::json!({ "household_id": household.to_string() }).to_string();
    h.post_json(
        browser,
        "/bff/household",
        &body,
        &[("origin", ORIGIN), ("x-stube-csrf", &token)],
    )
    .await
}

#[tokio::test]
async fn switch_to_member_household() {
    let h = Harness::new().await;
    let (mut browser, home, account) = h.web_member().await;
    let other = h.household("Ziel").await;
    h.member(other, account, "admin").await;
    let (sid, bound, sealed) = row(&h).await;
    assert_eq!(bound, Some(home));

    let answer = switch(&h, &mut browser, other).await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.json()["household_id"], other.to_string());
    // The family keeps its id and its stored refresh token rotated.
    let (same_sid, bound, rotated) = row(&h).await;
    assert_eq!(same_sid, sid);
    assert_eq!(bound, Some(other));
    assert_ne!(rotated, sealed);

    // The session reports the new household and the role there, and API
    // requests are bound to it from now on.
    let session = h.get(&mut browser, "/bff/session").await;
    assert_eq!(session.status, StatusCode::OK, "{}", session.body);
    let session = session.json();
    assert_eq!(session["household_id"], other.to_string());
    assert_eq!(session["role"], "admin");
    let api = api(&h);
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{sid}|{account}|{other}"));
}

#[tokio::test]
async fn foreign_household_is_404_and_binding_kept() {
    let h = Harness::new().await;
    let (mut browser, home, account) = h.web_member().await;
    let foreign = h.household("Other").await;
    let (sid, bound, sealed) = row(&h).await;
    assert_eq!(bound, Some(home));

    let answer = switch(&h, &mut browser, foreign).await;

    assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
    assert_eq!(answer.json()["type"], "urn:stube:problem:not-found");
    // The binding and the refresh token are untouched: the exchange refused
    // before consuming it.
    let (_, bound, kept) = row(&h).await;
    assert_eq!(bound, Some(home));
    assert_eq!(kept, sealed);
    let api = api(&h);
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{sid}|{account}|{home}"));

    // Because the token was never presented to identity usefully, a switch
    // to a household the account does belong to still works afterwards.
    h.member(foreign, account, "member").await;
    let answer = switch(&h, &mut browser, foreign).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(row(&h).await.1, Some(foreign));
}

#[tokio::test]
async fn refused_switch_asks_for_a_sign_in() {
    let h = Harness::new().await;
    let (mut browser, home, account) = h.web_member().await;
    let other = h.household("Ziel").await;
    h.member(other, account, "member").await;
    let mut tx = h.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET signed_out_at = '2100-01-01' WHERE household_id = $1")
        .bind(other)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let before = row(&h).await;

    let answer = switch(&h, &mut browser, other).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{}", answer.body);
    assert_eq!(answer.json()["type"], "urn:stube:problem:step-up-required");
    assert_eq!(row(&h).await, before);
    // The household that was open still is.
    let (status, body) = call(&api(&h), &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.ends_with(&home.to_string()), "{body}");
}

#[tokio::test]
async fn retry_does_not_exchange_twice() {
    let h = Harness::new().await;
    let (mut browser, _home, account) = h.web_member().await;
    let other = h.household("Ziel").await;
    h.member(other, account, "member").await;

    let first = switch(&h, &mut browser, other).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let after_first = row(&h).await;

    // The response was lost and the client retries: the session is bound to
    // the target already, so the stored family is not exchanged again.
    let retry = switch(&h, &mut browser, other).await;
    assert_eq!(retry.status, StatusCode::OK, "{}", retry.body);
    assert_eq!(retry.json()["household_id"], other.to_string());
    assert_eq!(row(&h).await, after_first);
}

#[tokio::test]
async fn missing_csrf_is_403() {
    let h = Harness::new().await;
    let (mut browser, home, account) = h.web_member().await;
    let other = h.household("Ziel").await;
    h.member(other, account, "member").await;
    let (_, bound, sealed) = row(&h).await;
    assert_eq!(bound, Some(home));
    let body = serde_json::json!({ "household_id": other.to_string() }).to_string();

    let answer = h
        .post_json(&mut browser, "/bff/household", &body, &[("origin", ORIGIN)])
        .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.json()["type"], "urn:stube:problem:web:csrf-failed");
    // Nothing changed.
    let (_, bound, kept) = row(&h).await;
    assert_eq!(bound, Some(home));
    assert_eq!(kept, sealed);
}
